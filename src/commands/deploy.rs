use anyhow::{Context, Result};
use console::style;
use std::path::Path;
use std::time::Instant;
use tracing::{error, info};

use crate::config::{Config, GlobalConfig, ProjectConfig};
use crate::platforms::{android, ios};
use crate::store::PlatformResult;
use crate::utils::credentials::migrate_stray_credentials;
use crate::utils::lock::DeployLock;
use crate::utils::notifier::{notify, DeployResult};
use crate::utils::version::{self, AppVersion};
use crate::DeployTarget;

/// Platforms a target resolves to. `all` means "every platform configured in
/// shipper.toml" — a project with only `[android]` no longer fails (and no
/// longer bumps the iOS build number) when run with `deploy all`.
fn resolve_platforms(target: &DeployTarget, config: &Config) -> Result<Vec<&'static str>> {
    match target {
        DeployTarget::Ios => Ok(vec!["ios"]),
        DeployTarget::Android => Ok(vec!["android"]),
        DeployTarget::All => {
            let mut platforms = Vec::new();
            if config.project.ios.is_some() {
                platforms.push("ios");
            }
            if config.project.android.is_some() {
                platforms.push("android");
            }
            if platforms.is_empty() {
                anyhow::bail!("shipper.toml has neither an [ios] nor an [android] section");
            }
            if platforms.len() == 1 {
                println!(
                    "  {} Only [{}] is configured — deploying {} only",
                    style("i").dim(),
                    platforms[0],
                    platforms[0]
                );
                println!();
            }
            Ok(platforms)
        }
    }
}

/// Show what a deploy would do without executing anything.
pub fn dry_run(target: DeployTarget, global: GlobalConfig) -> Result<()> {
    let config = Config::with_global(global)?;
    let app_name = &config.project.project.name;

    println!(
        "  {} Dry run for {}",
        style("▸").cyan().bold(),
        style(app_name).bold()
    );
    println!();

    let platforms = resolve_platforms(&target, &config)?;

    for platform in &platforms {
        match *platform {
            "ios" => {
                let ios = config.ios_config()?;
                let _apple = config.apple_credentials()?;
                let version = read_current_version(Path::new("."), &config.project, "ios")?;
                println!("  iOS:");
                println!("    App:       {}", ios.bundle_id);
                println!(
                    "    Version:   {} ({}) → next build: {}",
                    version.version_name,
                    version.build_number,
                    version.build_number + 1
                );
                println!("    Scheme:    {}", ios.scheme);
                println!("    Export:    {}", ios.export_method);
                println!("    Upload:    xcrun altool → App Store Connect");
                if ios.asc_app_id.is_some() {
                    println!("    Poll:      yes (asc_app_id configured)");
                }
                if !ios.testflight_groups.is_empty() {
                    println!("    TestFlight: {}", ios.testflight_groups.join(", "));
                }
                println!();
            }
            "android" => {
                let android = config.android_config()?;
                let _google = config.google_credentials()?;
                let version = read_current_version(Path::new("."), &config.project, "android")?;
                println!("  Android:");
                println!("    Package:   {}", android.package_name);
                println!(
                    "    Version:   {} ({}) → next build: {}",
                    version.version_name,
                    version.build_number,
                    version.build_number + 1
                );
                println!("    Build:     {}", android.build_type);
                println!("    Track:     {}", android.track);
                if android.draft {
                    println!("    Release:   draft (staged, publish manually in Play Console)");
                } else if let Some(fraction) = android.rollout_fraction {
                    if android.track == "production" && fraction < 1.0 {
                        println!("    Rollout:   {:.0}% staged", fraction * 100.0);
                    }
                }
                println!("    Upload:    Play Store Developer API v3");
                println!();
            }
            _ => {}
        }
    }

    println!("  {} No changes made (dry run)", style("i").dim());

    Ok(())
}

/// Read the current version of `platform` ("ios" / "android") for the project
/// rooted at `root` — app.json for Expo, Info.plist / build.gradle otherwise.
/// Shared by `--dry-run` and the web UI.
pub fn read_current_version(
    root: &Path,
    project: &ProjectConfig,
    platform: &str,
) -> Result<AppVersion> {
    let expo = version::is_expo_project_at(root);
    match platform {
        "ios" => {
            let ios = project
                .ios
                .as_ref()
                .context("Missing [ios] section in shipper.toml")?;
            if expo {
                version::read_expo_version(&root.join("app.json"))
            } else {
                let ios_dir = ios
                    .workspace
                    .as_deref()
                    .or(ios.project.as_deref())
                    .and_then(|w| Path::new(w).parent())
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("ios"));
                find_and_read_ios_version(&root.join(ios_dir))
            }
        }
        "android" => {
            let android = project
                .android
                .as_ref()
                .context("Missing [android] section in shipper.toml")?;
            if expo {
                version::read_expo_version_android(&root.join("app.json"))
            } else {
                let gradle = version::gradle_build_file(&root.join(&android.project_dir));
                version::read_gradle_version(&gradle)
            }
        }
        other => anyhow::bail!("unknown platform {other}"),
    }
}

/// Find and read iOS version from Info.plist in the given directory.
fn find_and_read_ios_version(ios_dir: &std::path::Path) -> Result<AppVersion> {
    // Check common locations
    for candidate in &[
        ios_dir.join("Info.plist"),
        ios_dir.join("Resources/Info.plist"),
    ] {
        if candidate.exists() {
            return version::read_info_plist_version(candidate);
        }
    }
    // Walk one level deep
    if let Ok(entries) = std::fs::read_dir(ios_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let candidate = path.join("Info.plist");
                if candidate.exists() {
                    return version::read_info_plist_version(&candidate);
                }
            }
        }
    }
    anyhow::bail!("Could not find Info.plist for version info")
}

pub async fn run(target: DeployTarget, global: GlobalConfig) -> Result<()> {
    let config = Config::with_global(global)?;
    let platforms = resolve_platforms(&target, &config)?;
    let started_at = crate::store::now_rfc3339();

    // Prevent concurrent deploys for the same project.
    let _lock = DeployLock::acquire(&config.project.project.name)?;

    // Move any stray *.keystore / credentials.json files from the project root
    // into ~/.shipper/keys/{project_name}/ before the build starts.
    // Pass the configured keystore_path so migration can update shipper.toml if needed.
    let android_ks_path = config
        .project
        .android
        .as_ref()
        .map(|a| a.keystore_path.as_str());
    migrate_stray_credentials(&config.project.project.name, android_ks_path)?;

    let (outcome, results) = match platforms.as_slice() {
        ["ios"] => {
            let (res, rec) = deploy_ios(&config, None).await;
            (res, vec![rec])
        }
        ["android"] => {
            let (res, rec) = deploy_android(&config, None).await;
            (res, vec![rec])
        }
        _ => deploy_all(&config).await,
    };

    let mut args = vec!["deploy".to_string(), target_name(&target).to_string()];
    if tracing::enabled!(tracing::Level::DEBUG) {
        args.push("--verbose".into());
    }
    crate::store::record_deploy_results(&config.project.project.name, args, &started_at, &results);
    outcome
}

fn target_name(target: &DeployTarget) -> &'static str {
    match target {
        DeployTarget::Ios => "ios",
        DeployTarget::Android => "android",
        DeployTarget::All => "all",
    }
}

/// Bump versions for both platforms, then run iOS and Android in parallel.
async fn deploy_all(config: &Config) -> (Result<()>, Vec<PlatformResult>) {
    match bump_for_parallel(config) {
        Ok((ios_version, android_version)) => {
            println!(
                "  {} Running iOS and Android pipelines in parallel",
                style("⇉").cyan().bold()
            );
            println!();

            let ((ios_result, ios_rec), (android_result, android_rec)) = tokio::join!(
                deploy_ios(config, ios_version),
                deploy_android(config, android_version),
            );
            let records = vec![ios_rec, android_rec];

            // Report both results. If either failed, return an error.
            let outcome = match (ios_result, android_result) {
                (Ok(()), Ok(())) => Ok(()),
                (Err(e), Ok(())) | (Ok(()), Err(e)) => Err(e),
                (Err(ie), Err(ae)) => Err(anyhow::anyhow!(
                    "Both platforms failed:\n  iOS: {ie}\n  Android: {ae}"
                )),
            };
            (outcome, records)
        }
        Err(e) => (Err(e), Vec::new()),
    }
}

/// For Expo projects both platforms share app.json, so bump both build
/// numbers up-front (sequentially) before the pipelines run in parallel.
fn bump_for_parallel(config: &Config) -> Result<(Option<AppVersion>, Option<AppVersion>)> {
    // Bump versions sequentially to avoid race on shared app.json (Expo)
    // or just to have clean version state before parallel builds.
    let auto_increment = config
        .project
        .versioning
        .as_ref()
        .map(|v| v.auto_increment)
        .unwrap_or(true);

    let (ios_version, android_version) = if version::is_expo_project() {
        let app_json = Path::new("app.json");
        let mut iv = version::read_expo_version(app_json)?;
        let mut av = version::read_expo_version_android(app_json)?;
        if auto_increment {
            iv.bump_build();
            av.bump_build();
        }
        // Write both to app.json sequentially — no race.
        version::write_expo_version_ios(app_json, &iv)?;
        version::write_expo_version_android(app_json, &av)?;
        (Some(iv), Some(av))
    } else {
        // Native projects: each platform bumps its own file (Info.plist / build.gradle).
        // No shared state, so let each deploy handle its own bump.
        (None, None)
    };
    Ok((ios_version, android_version))
}

fn to_record(result: &DeployResult, elapsed: std::time::Duration) -> PlatformResult {
    PlatformResult {
        platform: result.platform.clone(),
        success: result.success,
        version: result.version.clone(),
        build_number: result.build_number.clone(),
        destination: result.destination.clone(),
        error: result.error.clone(),
        elapsed_secs: elapsed.as_secs(),
    }
}

#[tracing::instrument(
    name = "deploy",
    skip_all,
    fields(platform = "ios", app = %config.project.project.name),
)]
async fn deploy_ios(
    config: &Config,
    pre_bumped: Option<AppVersion>,
) -> (Result<()>, PlatformResult) {
    let app_name = &config.project.project.name;
    let started = Instant::now();

    match ios::deploy(config, pre_bumped).await {
        Ok(version) => {
            let elapsed = started.elapsed();
            info!(
                elapsed_ms = elapsed.as_millis() as u64,
                version = %version.version_name,
                build = version.build_number,
                "deploy succeeded"
            );

            println!();
            print_summary(
                app_name,
                "iOS",
                &version.version_name,
                version.build_number,
                "TestFlight",
                elapsed,
            );
            println!();

            let result = DeployResult {
                app_name: app_name.clone(),
                platform: "ios".to_string(),
                version: version.version_name,
                build_number: version.build_number.to_string(),
                destination: "TestFlight".to_string(),
                success: true,
                error: None,
            };
            notify_best_effort(config, &result).await;
            (Ok(()), to_record(&result, elapsed))
        }
        Err(e) => {
            error!(
                elapsed_ms = started.elapsed().as_millis() as u64,
                error = %e,
                "deploy failed"
            );

            println!();
            println!("  {} iOS deploy failed: {}", style("✗").bold().red(), e);

            let result = DeployResult {
                app_name: app_name.clone(),
                platform: "ios".to_string(),
                version: String::new(),
                build_number: String::new(),
                destination: "TestFlight".to_string(),
                success: false,
                error: Some(e.to_string()),
            };
            notify_best_effort(config, &result).await;
            (Err(e), to_record(&result, started.elapsed()))
        }
    }
}

#[tracing::instrument(
    name = "deploy",
    skip_all,
    fields(platform = "android", app = %config.project.project.name),
)]
async fn deploy_android(
    config: &Config,
    pre_bumped: Option<AppVersion>,
) -> (Result<()>, PlatformResult) {
    let app_name = &config.project.project.name;
    let track = config
        .project
        .android
        .as_ref()
        .map(|a| a.track.clone())
        .unwrap_or_else(|| "internal".to_string());
    let started = Instant::now();

    match android::deploy(config, pre_bumped).await {
        Ok(version) => {
            let elapsed = started.elapsed();
            info!(
                elapsed_ms = elapsed.as_millis() as u64,
                version = %version.version_name,
                build = version.build_number,
                track = %track,
                "deploy succeeded"
            );

            println!();
            let rollout_fraction = config
                .project
                .android
                .as_ref()
                .and_then(|a| a.rollout_fraction);
            let destination = match rollout_fraction {
                Some(f) if f < 1.0 && track == "production" => {
                    format!("Play Store ({}, {:.0}% staged rollout)", track, f * 100.0)
                }
                _ => format!("Play Store ({})", track),
            };
            print_summary(
                app_name,
                "Android",
                &version.version_name,
                version.build_number,
                &destination,
                elapsed,
            );
            println!();

            let result = DeployResult {
                app_name: app_name.clone(),
                platform: "android".to_string(),
                version: version.version_name,
                build_number: version.build_number.to_string(),
                destination,
                success: true,
                error: None,
            };
            notify_best_effort(config, &result).await;
            (Ok(()), to_record(&result, elapsed))
        }
        Err(e) => {
            error!(
                elapsed_ms = started.elapsed().as_millis() as u64,
                track = %track,
                error = %e,
                "deploy failed"
            );

            println!();
            println!("  {} Android deploy failed: {}", style("✗").bold().red(), e);

            let result = DeployResult {
                app_name: app_name.clone(),
                platform: "android".to_string(),
                version: String::new(),
                build_number: String::new(),
                destination: format!("Play Store ({})", track),
                success: false,
                error: Some(e.to_string()),
            };
            notify_best_effort(config, &result).await;
            (Err(e), to_record(&result, started.elapsed()))
        }
    }
}

/// Notifications never fail a deploy, but a failure is worth a warning.
async fn notify_best_effort(config: &Config, result: &DeployResult) {
    if let Err(e) = notify(config, result).await {
        println!(
            "  {} Notification failed: {}",
            style("!").yellow().bold(),
            e
        );
    }
}

// ─── Summary ─────────────────────────────────────────────────────────────────

fn print_summary(
    app: &str,
    platform: &str,
    version: &str,
    build: u32,
    destination: &str,
    elapsed: std::time::Duration,
) {
    println!(
        "  {} {} deployed successfully",
        style("✓").bold().green(),
        style(app).bold()
    );
    println!("  ┌──────────────┬─────────────────────────────────");
    println!("  │ {} │ {}", style("Platform     ").dim(), platform);
    println!(
        "  │ {} │ {} ({})",
        style("Version      ").dim(),
        version,
        build
    );
    println!("  │ {} │ {}", style("Destination  ").dim(), destination);
    println!(
        "  │ {} │ {}",
        style("Elapsed      ").dim(),
        format_duration(elapsed)
    );
    println!("  └──────────────┴─────────────────────────────────");
}

fn format_duration(d: std::time::Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{}s", secs)
    } else {
        format!("{}m {}s", secs / 60, secs % 60)
    }
}
