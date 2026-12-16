use anyhow::{Context, Result};
use console::style;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

use crate::config::{AndroidConfig, Config};
use crate::error::ShipperError;
use crate::stores::playstore;

/// Timeout for expo prebuild.
const PREP_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Timeout for Gradle builds (bundleRelease / assembleRelease).
const BUILD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
use crate::utils::progress;
use crate::utils::version::{self, AppVersion};

const TOTAL_STEPS: usize = 6;

/// Run the full Android deploy pipeline.
///
/// When `pre_bumped` is `Some`, the version bump step is skipped — used by
/// `deploy all` to avoid a race on `app.json` when both platforms run in
/// parallel.
pub async fn deploy(config: &Config, pre_bumped: Option<AppVersion>) -> Result<AppVersion> {
    let android = config.android_config()?;
    let google = config.google_credentials()?;

    println!("{}", style("Android Pipeline").bold().underlined());
    println!();

    // Check for a previously built signed artifact and offer to skip the build
    if pre_bumped.is_none() {
        if let Some(existing) = find_existing_signed_artifact(android) {
            if prompt_reuse_artifact(&existing)? {
                let version = read_current_version(android)?;
                progress::step(5, TOTAL_STEPS, "Uploading to Play Store");
                let version_code = playstore::upload_aab(
                    google,
                    &android.package_name,
                    &android.track,
                    &existing,
                    android.rollout_fraction,
                    android.draft,
                )
                .await?;
                progress::success(&format!("Uploaded (versionCode: {})", version_code));
                std::fs::remove_file(&existing).ok();
                progress::step(6, TOTAL_STEPS, "Complete");
                let rollout_hint = format_rollout_hint(android.rollout_fraction, &android.track);
                progress::success(&format!(
                    "{} v{} ({}) → {} track{}",
                    android.package_name,
                    version.version_name,
                    version.build_number,
                    android.track,
                    rollout_hint
                ));
                return Ok(version);
            }
        }
    }

    // Native projects: check the toolchain before touching the version, so a
    // missing gradlew or build tool does not leave a bumped, unused build number.
    // (Expo projects only get android/ from prebuild, so they are checked later.)
    let is_expo = version::is_expo_project();
    if !is_expo {
        preflight_checks(android)?;
    }

    // Step 1: Version bump
    let app_version = match pre_bumped {
        Some(v) => {
            progress::step(1, TOTAL_STEPS, "Version (pre-bumped)");
            progress::success(&format!("{} ({})", v.version_name, v.build_number));
            v
        }
        None => {
            progress::step(1, TOTAL_STEPS, "Bumping version");
            let v = bump_version(config, android)?;
            progress::success(&format!("{} ({})", v.version_name, v.build_number));
            v
        }
    };

    // Step 2: Expo prebuild (if applicable)
    let eas_env = read_eas_env_vars(&android.build_profile);
    if !eas_env.is_empty() {
        println!(
            "  {} Using eas.json env vars from profile \"{}\" ({} vars)",
            style("i").dim(),
            android.build_profile,
            eas_env.len()
        );
    }
    if is_expo {
        progress::step(2, TOTAL_STEPS, "Running expo prebuild");
        expo_prebuild(&eas_env).await?;
        progress::success("Expo prebuild complete");
    } else {
        progress::step(
            2,
            TOTAL_STEPS,
            "Expo prebuild — skipped (not an Expo project)",
        );
    }

    // Preflight and keystore after prebuild so android/ directory exists
    if is_expo {
        preflight_checks(android)?;
    }
    ensure_keystore_setup(android).await?;

    // Step 3: Build
    let artifact_path = if android.build_type == "apk" {
        progress::step(3, TOTAL_STEPS, "Building APK with Gradle");
        let path = build_apk(android).await?;
        progress::success(&format!("APK: {}", path.display()));
        path
    } else {
        progress::step(3, TOTAL_STEPS, "Building AAB with Gradle");
        let path = build_aab(android).await?;
        progress::success(&format!("AAB: {}", path.display()));
        path
    };

    // Step 4: Sign
    progress::step(4, TOTAL_STEPS, "Signing artifact");
    let signed_path = sign_artifact(android, &artifact_path).await?;
    progress::success(&format!("Signed: {}", signed_path.display()));

    // Step 5: Upload to Play Store
    progress::step(5, TOTAL_STEPS, "Uploading to Play Store");
    let version_code = playstore::upload_aab(
        google,
        &android.package_name,
        &android.track,
        &signed_path,
        android.rollout_fraction,
        android.draft,
    )
    .await?;
    progress::success(&format!("Uploaded (versionCode: {})", version_code));
    // The signed artifact is only kept around so a *failed* upload can be
    // retried without rebuilding. Once Play has it, remove it — otherwise the
    // next deploy offers to re-upload a versionCode the store already has.
    std::fs::remove_file(&signed_path).ok();

    // Step 6: Done
    progress::step(6, TOTAL_STEPS, "Complete");
    let rollout_hint = format_rollout_hint(android.rollout_fraction, &android.track);
    progress::success(&format!(
        "{} v{} ({}) → {} track{}",
        android.package_name,
        app_version.version_name,
        app_version.build_number,
        android.track,
        rollout_hint
    ));

    Ok(app_version)
}

/// Human-readable rollout suffix, e.g. " (10% staged rollout)".
fn format_rollout_hint(fraction: Option<f64>, track: &str) -> String {
    match fraction {
        Some(f) if f < 1.0 && track == "production" => {
            format!(" ({:.0}% staged rollout)", f * 100.0)
        }
        _ => String::new(),
    }
}

// ─── Expo prebuild ────────────────────────────────────────────────────────────

async fn expo_prebuild(env_vars: &std::collections::HashMap<String, String>) -> Result<()> {
    let output = tokio::time::timeout(
        PREP_TIMEOUT,
        tokio::process::Command::new("npx")
            .args(["expo", "prebuild", "--platform", "android", "--clean"])
            .envs(env_vars)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| {
        ShipperError::BuildFailed("expo prebuild (android): timed out after 10 minutes".into())
    })?
    .context("Failed to run 'npx expo prebuild'")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ShipperError::BuildFailed(format!(
            "expo prebuild (android) exited {}:\n{}",
            exit_code_str(&output.status),
            tail_lines(&stderr, 30)
        ))
        .into());
    }
    Ok(())
}

fn read_eas_env_vars(build_profile: &str) -> std::collections::HashMap<String, String> {
    let content = match std::fs::read_to_string("eas.json") {
        Ok(c) => c,
        Err(_) => return std::collections::HashMap::new(),
    };
    let json: serde_json::Value = match serde_json::from_str(&content) {
        Ok(v) => v,
        Err(_) => return std::collections::HashMap::new(),
    };
    let env = &json["build"][build_profile]["env"];
    match env.as_object() {
        Some(obj) => obj
            .iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
            .collect(),
        None => std::collections::HashMap::new(),
    }
}

// ─── Preflight ────────────────────────────────────────────────────────────────

fn preflight_checks(android: &AndroidConfig) -> Result<()> {
    let spinner = progress::spinner("Running preflight checks...");

    let project_dir = Path::new(&android.project_dir);
    if !project_dir.exists() {
        anyhow::bail!(
            "Android project directory not found: {}",
            android.project_dir
        );
    }

    // Check gradlew
    let gradlew = project_dir.join("gradlew");
    if !gradlew.exists() {
        anyhow::bail!(
            "gradlew not found in {}. Run from project root.",
            android.project_dir
        );
    }

    // Check apksigner (part of Android Build Tools); fall back to jarsigner.
    if which::which("apksigner").is_err() && which::which("jarsigner").is_err() {
        return Err(crate::error::ShipperError::ToolNotFound {
            tool: "apksigner",
            hint: "install Android SDK Build Tools (or ensure a JDK's jarsigner is on PATH)",
        }
        .into());
    }

    spinner.finish_and_clear();

    // Ensure local.properties has sdk.dir so Gradle can find the Android SDK.
    ensure_local_properties(project_dir)?;

    Ok(())
}

/// Writes android/local.properties with sdk.dir if it is missing or incomplete.
/// Resolution order:
///   1. $ANDROID_HOME env var
///   2. $ANDROID_SDK_ROOT env var
///   3. ~/Library/Android/sdk  (macOS Android Studio default)
///   4. ~/Android/Sdk          (Linux Android Studio default)
fn ensure_local_properties(project_dir: &Path) -> Result<()> {
    let props_path = project_dir.join("local.properties");

    // If the file already has sdk.dir, nothing to do.
    if let Ok(content) = std::fs::read_to_string(&props_path) {
        if content
            .lines()
            .any(|l| l.trim_start().starts_with("sdk.dir"))
        {
            return Ok(());
        }
    }

    let sdk_path = std::env::var("ANDROID_HOME")
        .ok()
        .or_else(|| std::env::var("ANDROID_SDK_ROOT").ok())
        .map(PathBuf::from)
        .or_else(|| {
            dirs::home_dir().and_then(|h| {
                let candidates = [
                    h.join("Library/Android/sdk"), // macOS
                    h.join("Android/Sdk"),         // Linux
                ];
                candidates.into_iter().find(|p| p.exists())
            })
        });

    match sdk_path {
        Some(path) => {
            // Append or create local.properties
            let line = format!("sdk.dir={}\n", path.to_string_lossy().replace('\\', "\\\\"));
            let existing = std::fs::read_to_string(&props_path).unwrap_or_default();
            std::fs::write(&props_path, format!("{}{}", existing, line))?;
            println!(
                "  {} Android SDK: {} (written to local.properties)",
                style("i").dim(),
                path.display()
            );
            Ok(())
        }
        None => anyhow::bail!(
            "Android SDK not found. Set ANDROID_HOME or install Android Studio.\n\
             Then re-run: shipper deploy android"
        ),
    }
}

// ─── Keystore setup ───────────────────────────────────────────────────────────

/// Ensures a release keystore exists before signing. If not found, generates one
/// with keytool and saves the password to the configured keystore_password_path.
///
/// ⚠ The generated keystore must be backed up — losing it means you can never
/// update the app on Play Store.
async fn ensure_keystore_setup(android: &AndroidConfig) -> Result<()> {
    let ks_path = crate::config::expand_path(&android.keystore_path);

    if ks_path.exists() {
        return Ok(());
    }

    println!(
        "  {} Keystore not found at {}",
        style("!").yellow().bold(),
        ks_path.display()
    );
    println!();
    println!(
        "  {} {}",
        style("WARNING:").red().bold(),
        style("Generating a NEW keystore will produce a different signing fingerprint.").bold()
    );
    println!(
        "  {}",
        style("If your app is already published on Play Store, uploading a build signed").dim()
    );
    println!("  {}", style("with a new keystore will be REJECTED.").dim());
    println!();
    print!("  Continue and generate a new keystore? [y/N] ");
    io::stdout().flush()?;
    let mut confirm = String::new();
    io::stdin().read_line(&mut confirm)?;
    match confirm.trim().to_lowercase().as_str() {
        "y" | "yes" => {}
        _ => {
            anyhow::bail!(
                "Keystore generation cancelled. \
                Place the correct keystore at {} and re-run.",
                ks_path.display()
            );
        }
    }
    println!();

    // Prompt for password
    print!("  Keystore password (min 6 chars): ");
    io::stdout().flush()?;
    let mut password = String::new();
    io::stdin().read_line(&mut password)?;
    let password = password.trim().to_string();
    if password.len() < 6 {
        anyhow::bail!("Keystore password must be at least 6 characters");
    }

    // Create parent directory
    if let Some(parent) = ks_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let spinner = progress::spinner("Generating keystore with keytool...");

    let status = Command::new("keytool")
        .args([
            "-genkeypair",
            "-v",
            "-keystore",
            &ks_path.to_string_lossy(),
            "-alias",
            &android.keystore_alias,
            "-keyalg",
            "RSA",
            "-keysize",
            "2048",
            "-validity",
            "10000",
            // Passed via env (not argv) so the password never shows up in `ps`.
            "-storepass:env",
            "SHIPPER_KS_PASS",
            "-keypass:env",
            "SHIPPER_KS_PASS",
            "-dname",
            &format!(
                "CN={}, OU=Android, O=Android, L=Android, ST=Android, C=US",
                android.package_name
            ),
        ])
        .env("SHIPPER_KS_PASS", &password)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        // Captured with `output()`: a piped stderr that nobody reads makes
        // keytool -v fail with a broken pipe.
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .context("Failed to run keytool — is JDK installed?")?;

    spinner.finish_and_clear();

    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        anyhow::bail!("keytool failed to generate keystore: {}", stderr.trim());
    }
    // The keystore is the app's signing identity: owner-only, like other keys.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&ks_path, std::fs::Permissions::from_mode(0o600))?;
    }

    // Save password to the configured password file
    let pw_path = crate::config::expand_path(&android.keystore_password_path);
    if let Some(parent) = pw_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Created owner-only from the start (no window where it is world-readable).
    crate::utils::secret::write_owner_only(&pw_path, password.as_bytes())?;

    println!(
        "  {} Keystore generated: {}",
        style("✓").green().bold(),
        ks_path.display()
    );
    println!(
        "  {} Password saved to: {}",
        style("✓").green().bold(),
        pw_path.display()
    );
    println!(
        "  {} Back up {} now!",
        style("!").yellow().bold(),
        ks_path.display()
    );
    println!();

    Ok(())
}

// ─── Existing artifact detection ─────────────────────────────────────────────

fn find_existing_signed_artifact(android: &AndroidConfig) -> Option<PathBuf> {
    let ext = if android.build_type == "apk" {
        "apk"
    } else {
        "aab"
    };
    let path = Path::new(&android.project_dir)
        .join("app/build/outputs")
        .join(if ext == "aab" {
            "bundle/release"
        } else {
            "apk/release"
        })
        .join(format!("app-release-signed.{}", ext));
    if path.exists() {
        Some(path)
    } else {
        None
    }
}

fn prompt_reuse_artifact(path: &Path) -> Result<bool> {
    println!(
        "  {} Found existing signed artifact: {}",
        style("?").cyan().bold(),
        path.display()
    );
    print!(
        "  {} Skip rebuild and upload this? [Y/n] ",
        style("→").cyan()
    );
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let answer = input.trim().to_lowercase();
    Ok(answer.is_empty() || answer == "y" || answer == "yes")
}

fn read_current_version(android: &AndroidConfig) -> Result<AppVersion> {
    if version::is_expo_project() {
        return version::read_expo_version_android(Path::new("app.json"));
    }
    let gradle_path = version::gradle_build_file(Path::new(&android.project_dir));
    version::read_gradle_version(&gradle_path)
}

// ─── Version ─────────────────────────────────────────────────────────────────

fn bump_version(config: &Config, android: &AndroidConfig) -> Result<AppVersion> {
    let auto_increment = config
        .project
        .versioning
        .as_ref()
        .map(|v| v.auto_increment)
        .unwrap_or(true);

    if version::is_expo_project() {
        let app_json = Path::new("app.json");
        let mut v = version::read_expo_version_android(app_json)?;
        if auto_increment {
            v.bump_build();
        }
        version::write_expo_version_android(app_json, &v)?;
        return Ok(v);
    }

    let gradle_path = version::gradle_build_file(Path::new(&android.project_dir));

    if !gradle_path.exists() {
        anyhow::bail!(
            "build.gradle / build.gradle.kts not found at {}",
            gradle_path.display()
        );
    }

    let mut v = version::read_gradle_version(&gradle_path)?;
    if auto_increment {
        v.bump_build();
    }
    version::write_gradle_version(&gradle_path, &v)?;
    Ok(v)
}

// ─── JDK detection ────────────────────────────────────────────────────────────
// React Native requires JDK 17 or 21. JDK 22+ is not compatible with the Gradle
// versions that work with RN's native CMake builds.

fn resolve_java_home() -> Result<String> {
    if let Some(home) = find_compat_java_home() {
        progress::info(&format!("Java: {}", home));
        return Ok(home);
    }
    anyhow::bail!(
        "JDK 17 or 21 not found. React Native requires JDK 17 or 21.\n\
         Install with: brew install --cask temurin@21\n\
         Then retry."
    )
}

pub(crate) fn find_compat_java_home() -> Option<String> {
    // An explicit JAVA_HOME wins when it points at a supported JDK.
    if let Ok(home) = std::env::var("JAVA_HOME") {
        if let Some(major) = java_major_version(&home) {
            if major == "21" || major == "17" {
                return Some(home);
            }
        }
    }
    // Prefer JDK 21, fall back to 17
    for version in ["21", "17"] {
        if let Some(home) = try_java_home(version) {
            return Some(home);
        }
    }
    None
}

fn try_java_home(major: &str) -> Option<String> {
    // macOS: /usr/libexec/java_home -v <major> returns "major or higher",
    // so we must verify the actual major version of the returned path.
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/libexec/java_home")
            .arg("-v")
            .arg(major)
            .output()
            .ok()?;
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !path.is_empty() && java_major_version(&path).as_deref() == Some(major) {
                return Some(path);
            }
        }
    }

    // Linux: check common paths
    #[cfg(target_os = "linux")]
    {
        let candidates = [
            format!("/usr/lib/jvm/java-{}-openjdk-amd64", major),
            format!("/usr/lib/jvm/java-{}-openjdk-arm64", major),
            format!("/usr/lib/jvm/java-{}-openjdk", major),
            format!("/usr/lib/jvm/temurin-{}", major),
            format!("/usr/lib/jvm/java-{}", major),
        ];
        for path in &candidates {
            if std::path::Path::new(path).join("bin/java").exists() {
                return Some(path.clone());
            }
        }
    }

    None
}

/// Read the major Java version from `$JAVA_HOME/release` (e.g. "21" from JAVA_VERSION="21.0.4").
pub(crate) fn java_major_version(java_home: &str) -> Option<String> {
    let release = std::fs::read_to_string(std::path::Path::new(java_home).join("release")).ok()?;
    for line in release.lines() {
        if line.starts_with("JAVA_VERSION=") {
            // JAVA_VERSION="21.0.4"  or  JAVA_VERSION=17
            let val = line.trim_start_matches("JAVA_VERSION=").trim_matches('"');
            let major = val.split('.').next()?;
            return Some(major.to_string());
        }
    }
    None
}

// ─── Gradle build ─────────────────────────────────────────────────────────────

async fn build_aab(android: &AndroidConfig) -> Result<PathBuf> {
    let project_dir = Path::new(&android.project_dir);

    let java_home = resolve_java_home()?;

    let spinner = progress::timed_spinner("./gradlew bundleRelease");

    let mut cmd = Command::new("./gradlew");
    cmd.arg("bundleRelease")
        .current_dir(project_dir)
        .env("JAVA_HOME", &java_home)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let output = tokio::time::timeout(BUILD_TIMEOUT, cmd.output())
        .await
        .map_err(|_| {
            ShipperError::BuildFailed("gradlew bundleRelease: timed out after 30 minutes".into())
        })?
        .context("Failed to run gradlew bundleRelease")?;

    spinner.finish_and_clear();

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let combined = format!("{}\n{}", stdout, stderr);
        return Err(ShipperError::BuildFailed(format!(
            "gradlew bundleRelease exited {}:\n{}",
            exit_code_str(&output.status),
            tail_lines(&combined, 60)
        ))
        .into());
    }

    // Find the generated AAB
    let aab_path = project_dir
        .join("app")
        .join("build")
        .join("outputs")
        .join("bundle")
        .join("release")
        .join("app-release.aab");

    if !aab_path.exists() {
        anyhow::bail!("AAB not found at expected location: {}", aab_path.display());
    }

    Ok(aab_path)
}

async fn build_apk(android: &AndroidConfig) -> Result<PathBuf> {
    let project_dir = Path::new(&android.project_dir);

    let java_home = resolve_java_home()?;

    let spinner = progress::timed_spinner("./gradlew assembleRelease");

    let output = tokio::time::timeout(
        BUILD_TIMEOUT,
        Command::new("./gradlew")
            .arg("assembleRelease")
            .current_dir(project_dir)
            .env("JAVA_HOME", &java_home)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| {
        ShipperError::BuildFailed("gradlew assembleRelease: timed out after 30 minutes".into())
    })?
    .context("Failed to run gradlew assembleRelease")?;

    spinner.finish_and_clear();

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let combined = format!("{}\n{}", stdout, stderr);
        return Err(ShipperError::BuildFailed(format!(
            "gradlew assembleRelease exited {}:\n{}",
            exit_code_str(&output.status),
            tail_lines(&combined, 60)
        ))
        .into());
    }

    // Gradle names the output `app-release-unsigned.apk` when the release
    // build type has no signingConfig, and `app-release.apk` when it does.
    let release_dir = project_dir
        .join("app")
        .join("build")
        .join("outputs")
        .join("apk")
        .join("release");
    let candidates = [
        release_dir.join("app-release-unsigned.apk"),
        release_dir.join("app-release.apk"),
    ];
    match candidates.iter().find(|p| p.exists()) {
        Some(p) => Ok(p.clone()),
        None => anyhow::bail!("APK not found in: {}", release_dir.display()),
    }
}

// ─── Signing ─────────────────────────────────────────────────────────────────

async fn sign_artifact(android: &AndroidConfig, artifact_path: &Path) -> Result<PathBuf> {
    let ks_path = crate::config::expand_path(&android.keystore_path);
    let ks_secret = crate::config::read_secret(&android.keystore_password_path)?;
    let key_secret = if let Some(kp) = &android.key_password_path {
        crate::config::read_secret(kp)?
    } else {
        ks_secret.clone()
    };
    let ks_password = ks_secret.expose();
    let key_password = key_secret.expose();

    let ext = artifact_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("aab");

    let signed_path = artifact_path
        .parent()
        .unwrap_or(Path::new("."))
        .join(format!("app-release-signed.{}", ext));

    let is_aab = ext == "aab";

    if is_aab {
        // apksigner does not support AAB files.
        // Gradle's bundleRelease may have already signed the AAB (debug or release key).
        // Strip any existing JAR signatures first so we end up with exactly one
        // certificate chain signed by the correct release keystore.
        sign_aab_release(
            &ks_path,
            ks_password,
            key_password,
            &android.keystore_alias,
            artifact_path,
            &signed_path,
        )
        .await?;
        return Ok(signed_path);
    }

    // APK: try apksigner first (preferred), fall back to jarsigner
    if which::which("apksigner").is_ok() {
        sign_with_apksigner(
            &ks_path,
            ks_password,
            key_password,
            &android.keystore_alias,
            artifact_path,
            &signed_path,
        )
        .await?;
    } else {
        sign_with_jarsigner(
            &ks_path,
            ks_password,
            key_password,
            &android.keystore_alias,
            artifact_path,
            &signed_path,
        )
        .await?;
    }

    Ok(signed_path)
}

/// Signs an AAB with the release keystore using jarsigner.
///
/// Any existing JAR signatures (e.g. Gradle debug key, prior release key) are
/// stripped before signing so Play Store sees exactly one certificate chain.
async fn sign_aab_release(
    ks_path: &Path,
    ks_password: &str,
    key_password: &str,
    alias: &str,
    input: &Path,
    output: &Path,
) -> Result<()> {
    std::fs::copy(input, output).context("Failed to copy AAB for signing")?;

    // Strip any META-INF signature files to avoid multiple certificate chains.
    // Errors are intentionally ignored — the AAB may already be unsigned.
    let _ = Command::new("zip")
        .args([
            "-d",
            &output.to_string_lossy(),
            "META-INF/*.SF",
            "META-INF/*.RSA",
            "META-INF/*.DSA",
            "META-INF/*.EC",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await;

    let spinner = progress::spinner("Signing AAB with jarsigner...");

    // Passwords injected via env vars (not argv) to avoid leaking in `ps`.
    let output_cmd = Command::new("jarsigner")
        .args([
            "-sigalg",
            "SHA256withRSA",
            "-digestalg",
            "SHA-256",
            "-keystore",
            &ks_path.to_string_lossy(),
            "-storepass:env",
            "SHIPPER_KS_PASS",
            "-keypass:env",
            "SHIPPER_KEY_PASS",
            &output.to_string_lossy(),
            alias,
        ])
        .env("SHIPPER_KS_PASS", ks_password)
        .env("SHIPPER_KEY_PASS", key_password)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .context("Failed to run jarsigner")?;

    spinner.finish_and_clear();

    if !output_cmd.status.success() {
        let stderr = String::from_utf8_lossy(&output_cmd.stderr);
        anyhow::bail!(
            "jarsigner failed to sign AAB (exit {}):\n{}",
            exit_code_str(&output_cmd.status),
            tail_lines(&stderr, 20)
        );
    }

    Ok(())
}

async fn sign_with_apksigner(
    ks_path: &Path,
    ks_password: &str,
    key_password: &str,
    alias: &str,
    input: &Path,
    output: &Path,
) -> Result<()> {
    let spinner = progress::spinner("Signing with apksigner...");

    // Passwords injected via env vars (not argv) to avoid leaking in `ps`.
    let output_cmd = Command::new("apksigner")
        .args([
            "sign",
            "--ks",
            &ks_path.to_string_lossy(),
            "--ks-key-alias",
            alias,
            "--ks-pass",
            "env:SHIPPER_KS_PASS",
            "--key-pass",
            "env:SHIPPER_KEY_PASS",
            "--out",
            &output.to_string_lossy(),
            &input.to_string_lossy(),
        ])
        .env("SHIPPER_KS_PASS", ks_password)
        .env("SHIPPER_KEY_PASS", key_password)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .context("Failed to run apksigner")?;

    spinner.finish_and_clear();

    if !output_cmd.status.success() {
        let stderr = String::from_utf8_lossy(&output_cmd.stderr);
        anyhow::bail!(
            "apksigner failed (exit {}):\n{}",
            exit_code_str(&output_cmd.status),
            tail_lines(&stderr, 20)
        );
    }

    Ok(())
}

async fn sign_with_jarsigner(
    ks_path: &Path,
    ks_password: &str,
    key_password: &str,
    alias: &str,
    input: &Path,
    output: &Path,
) -> Result<()> {
    // jarsigner signs in-place, so copy first
    std::fs::copy(input, output).context("Failed to copy artifact for signing")?;

    let spinner = progress::spinner("Signing with jarsigner...");

    // Passwords injected via env vars (not argv) to avoid leaking in `ps`.
    let output_cmd = Command::new("jarsigner")
        .args([
            "-verbose",
            "-sigalg",
            "SHA256withRSA",
            "-digestalg",
            "SHA-256",
            "-keystore",
            &ks_path.to_string_lossy(),
            "-storepass:env",
            "SHIPPER_KS_PASS",
            "-keypass:env",
            "SHIPPER_KEY_PASS",
            &output.to_string_lossy(),
            alias,
        ])
        .env("SHIPPER_KS_PASS", ks_password)
        .env("SHIPPER_KEY_PASS", key_password)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .context("Failed to run jarsigner")?;

    spinner.finish_and_clear();

    if !output_cmd.status.success() {
        let stderr = String::from_utf8_lossy(&output_cmd.stderr);
        anyhow::bail!(
            "jarsigner failed (exit {}):\n{}",
            exit_code_str(&output_cmd.status),
            tail_lines(&stderr, 20)
        );
    }

    Ok(())
}

/// Return the last `n` lines of `text`.
fn tail_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().rev().take(n).collect();
    lines.into_iter().rev().collect::<Vec<_>>().join("\n")
}

/// Format an exit status as a human-readable string.
fn exit_code_str(status: &std::process::ExitStatus) -> String {
    match status.code() {
        Some(code) => code.to_string(),
        None => "signal".to_string(),
    }
}
