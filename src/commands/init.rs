//! `shipper init` — create or extend `shipper.toml`.
//!
//! Detection and file generation take an explicit project root and return
//! plain data so the interactive CLI and the web UI share one code path.

use anyhow::{Context, Result};
use console::style;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const VALID_TRACKS: &[&str] = &["internal", "alpha", "beta", "production"];

// ─── Data shared with the web UI ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IosInputs {
    pub workspace: Option<String>,
    pub scheme: String,
    pub bundle_id: String,
    pub asc_app_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AndroidInputs {
    pub project_dir: String,
    pub package_name: String,
    pub track: String,
    /// `bundle` (AAB) or `apk`. `aab` is accepted as an alias of `bundle`.
    pub build_type: String,
    pub keystore_path: String,
    pub keystore_alias: String,
    pub keystore_password_path: String,
}

/// What `init` writes: the project name plus the platforms to add.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitRequest {
    pub project_name: String,
    pub ios: Option<IosInputs>,
    pub android: Option<AndroidInputs>,
}

/// Values detected in a project directory, used as form defaults.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Detected {
    pub is_expo: bool,
    /// shipper.toml already exists — only missing platforms can be added.
    pub existing: bool,
    pub existing_ios: bool,
    pub existing_android: bool,
    pub project_name: Option<String>,
    pub ios: Option<IosInputs>,
    pub android: Option<AndroidInputs>,
    pub apple_team_id: Option<String>,
    pub google_service_account: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct InitOutcome {
    /// Human-readable lines describing what was written.
    pub messages: Vec<String>,
    pub next_steps: Vec<String>,
}

// ─── CLI ──────────────────────────────────────────────────────────────────────

pub async fn run() -> Result<()> {
    println!("{}", style("Initializing shipper").bold());
    println!();

    let root = PathBuf::from(".");
    let detected = detect(&root);

    if detected.existing && detected.existing_ios && detected.existing_android {
        println!(
            "  {} shipper.toml already has both [ios] and [android] configured.",
            style("i").dim()
        );
        println!("  Nothing to add.");
        return Ok(());
    }

    if detected.existing {
        let already: Vec<&str> = [
            detected.existing_ios.then_some("ios"),
            detected.existing_android.then_some("android"),
        ]
        .into_iter()
        .flatten()
        .collect();
        println!(
            "  {} shipper.toml found — {} already configured.",
            style("i").dim(),
            if already.is_empty() {
                "no platform".to_string()
            } else {
                already.join(", ")
            }
        );
    }
    if detected.is_expo {
        println!(
            "  {} Expo project detected — reading app.json, eas.json, build.gradle",
            style("✓").bold().green()
        );
    }
    println!();

    let project_name = match (&detected.existing, &detected.project_name) {
        (true, Some(name)) => name.clone(),
        _ => prompt("Project name", detected.project_name.as_deref())?,
    };

    let (add_ios, add_android) = if detected.existing {
        let ios = !detected.existing_ios && confirm("Add [ios] configuration?")?;
        let android = !detected.existing_android && confirm("Add [android] configuration?")?;
        (ios, android)
    } else {
        println!();
        prompt_platforms()?
    };

    if !add_ios && !add_android {
        println!("  Nothing added.");
        return Ok(());
    }

    let ios = if add_ios {
        println!();
        println!("  {}", style("iOS").bold());
        Some(prompt_ios_inputs(detected.ios.as_ref())?)
    } else {
        None
    };
    let android = if add_android {
        println!();
        println!("  {}", style("Android").bold());
        Some(prompt_android_inputs(detected.android.as_ref())?)
    } else {
        None
    };

    let outcome = apply(
        &root,
        &InitRequest {
            project_name,
            ios,
            android,
        },
    )?;

    println!();
    for line in &outcome.messages {
        println!("  {} {}", style("✓").bold().green(), line);
    }
    if !outcome.next_steps.is_empty() {
        println!();
        println!("  {} Next steps:", style("→").bold().cyan());
        println!();
        for line in &outcome.next_steps {
            println!("     {line}");
        }
    }
    println!();
    Ok(())
}

fn prompt_ios_inputs(defaults: Option<&IosInputs>) -> Result<IosInputs> {
    let workspace = prompt_optional(
        "  Workspace path",
        defaults.and_then(|d| d.workspace.as_deref()),
    )?;
    let scheme = prompt("  Scheme", defaults.map(|d| d.scheme.as_str()))?;
    let bundle_id = prompt("  Bundle ID", defaults.map(|d| d.bundle_id.as_str()))?;
    let asc_app_id = prompt_optional(
        "  App Store Connect App ID (leave empty if app doesn't exist yet)",
        defaults.and_then(|d| d.asc_app_id.as_deref()),
    )?;
    Ok(IosInputs {
        workspace,
        scheme,
        bundle_id,
        asc_app_id,
    })
}

fn prompt_android_inputs(defaults: Option<&AndroidInputs>) -> Result<AndroidInputs> {
    let d = defaults
        .cloned()
        .unwrap_or_else(|| default_android("app", None));
    let project_dir = prompt("  Project dir", Some(&d.project_dir))?;
    let package_name = prompt(
        "  Package name",
        Some(d.package_name.as_str()).filter(|s| !s.is_empty()),
    )?;
    // Re-ask instead of writing a value `deploy` would reject later.
    let track = loop {
        let t = prompt(
            "  Release track (internal/alpha/beta/production)",
            Some(&d.track),
        )?;
        if VALID_TRACKS.contains(&t.as_str()) {
            break t;
        }
        println!("  {} Unknown track \"{t}\"", style("!").yellow().bold());
    };
    let build_type = loop {
        let default = if d.build_type == "apk" { "apk" } else { "aab" };
        let t = prompt("  Build type (aab / apk)", Some(default))?;
        match normalize_build_type(&t) {
            Some(bt) => break bt.to_string(),
            None => println!("  {} Use \"aab\" or \"apk\"", style("!").yellow().bold()),
        }
    };
    Ok(AndroidInputs {
        project_dir,
        package_name,
        track,
        build_type,
        ..d
    })
}

/// Returns (ios, android).
fn prompt_platforms() -> Result<(bool, bool)> {
    loop {
        println!(
            "  {} Platform (ios / android / all):",
            style("?").bold().cyan()
        );
        print!("  [all]: ");
        io::stdout().flush()?;
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        match input.trim().to_lowercase().as_str() {
            "ios" => return Ok((true, false)),
            "android" => return Ok((false, true)),
            "" | "all" | "both" => return Ok((true, true)),
            other => println!(
                "  {} Unknown platform '{}'. Use: ios, android, or all",
                style("!").yellow().bold(),
                other
            ),
        }
    }
}

fn confirm(label: &str) -> Result<bool> {
    print!("  {label} [Y/n] ");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(!input.trim().eq_ignore_ascii_case("n"))
}

fn prompt(label: &str, default: Option<&str>) -> Result<String> {
    loop {
        let display = match default {
            Some(d) => format!("  {} [{}]: ", label, style(d).dim()),
            None => format!("  {}: ", label),
        };
        print!("{}", display);
        io::stdout().flush()?;

        let mut input = String::new();
        if io::stdin().read_line(&mut input)? == 0 {
            anyhow::bail!("{} is required (stdin closed)", label.trim());
        }
        let trimmed = input.trim().to_string();

        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
        if let Some(d) = default {
            return Ok(d.to_string());
        }
        println!(
            "  {} {} is required",
            style("!").yellow().bold(),
            label.trim()
        );
    }
}

fn prompt_optional(label: &str, default: Option<&str>) -> Result<Option<String>> {
    let display = match default {
        Some(d) => format!("{} [{}]: ", label, style(d).dim()),
        None => format!("{} (optional): ", label),
    };
    print!("{}", display);
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let trimmed = input.trim().to_string();

    if trimmed.is_empty() {
        Ok(default.map(str::to_string))
    } else {
        Ok(Some(trimmed))
    }
}

// ─── Detection ────────────────────────────────────────────────────────────────

fn default_android(project_name: &str, package: Option<String>) -> AndroidInputs {
    // Project-scoped paths: ~/.shipper/{project_name}/android/keys/
    let keys = format!("~/.shipper/{}/android/keys", project_name);
    AndroidInputs {
        project_dir: "android".into(),
        package_name: package.unwrap_or_default(),
        track: "internal".into(),
        build_type: "bundle".into(),
        keystore_path: format!("{keys}/release.keystore"),
        keystore_alias: "release".into(),
        keystore_password_path: format!("{keys}/keystore-password"),
    }
}

/// Expo derives the native project / scheme name from `expo.name` by
/// dropping everything that is not an ASCII letter or digit (falling back to
/// `app`). Using the raw name produced wrong workspace paths for names like
/// "My App".
fn expo_sanitized_name(name: &str) -> String {
    let s: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if s.is_empty() {
        "app".into()
    } else {
        s
    }
}

/// Inspect `root` (app.json, eas.json, ios/, android/, package.json and an
/// existing shipper.toml) and return form defaults.
pub fn detect(root: &Path) -> Detected {
    let mut d = Detected::default();

    // Existing config: parse it rather than grepping for "[ios]", which also
    // matched commented-out sections.
    if let Ok(text) = std::fs::read_to_string(root.join("shipper.toml")) {
        d.existing = true;
        if let Ok(value) = text.parse::<toml::Table>() {
            d.existing_ios = value.contains_key("ios");
            d.existing_android = value.contains_key("android");
            d.project_name = value
                .get("project")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
                .map(str::to_string);
        } else {
            let header = |name: &str| {
                text.lines()
                    .any(|l| l.trim_start().starts_with(&format!("[{name}]")))
            };
            d.existing_ios = header("ios");
            d.existing_android = header("android");
        }
    }

    let app_json = read_json(&root.join("app.json")).filter(|j| j.get("expo").is_some());
    let mut ios_bundle_id = None;
    let mut ios_scheme = None;
    let mut android_package = None;
    if let Some(app_json) = &app_json {
        d.is_expo = true;
        let expo = &app_json["expo"];
        if d.project_name.is_none() {
            d.project_name = expo["name"].as_str().map(str::to_string);
        }
        ios_bundle_id = expo["ios"]["bundleIdentifier"].as_str().map(str::to_string);
        // Expo uses (a sanitized) expo.name for the Xcode scheme — not
        // expo.scheme, which is the deep-link URL scheme.
        ios_scheme = expo["name"]
            .as_str()
            .or_else(|| expo["slug"].as_str())
            .map(expo_sanitized_name);
        android_package = expo["android"]["package"].as_str().map(str::to_string);
    }
    if d.project_name.is_none() {
        d.project_name = detect_dir_name(root);
    }

    let mut workspace = find_xcworkspace(root);
    // For Expo projects, ios/ doesn't exist until after prebuild: predict it.
    if d.is_expo && workspace.is_none() {
        if let Some(scheme) = &ios_scheme {
            workspace = Some(format!("ios/{scheme}.xcworkspace"));
        }
    }
    if ios_scheme.is_none() {
        ios_scheme = workspace.as_deref().and_then(|ws| {
            Path::new(ws)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
        });
    }

    let mut asc_app_id = None;
    let mut android_track = None;
    let mut android_build_type = None;
    if let Some(eas) = read_json(&root.join("eas.json")) {
        asc_app_id = find_eas_submit_field(&eas, "ios", "ascAppId");
        d.apple_team_id = find_eas_submit_field(&eas, "ios", "appleTeamId");
        d.google_service_account = find_eas_submit_field(&eas, "android", "serviceAccountKeyPath");
        android_track = find_eas_submit_field(&eas, "android", "track")
            .filter(|t| VALID_TRACKS.contains(&t.as_str()));
        android_build_type = find_eas_android_build_type(&eas);
    }

    d.ios = Some(IosInputs {
        workspace,
        scheme: ios_scheme.unwrap_or_default(),
        bundle_id: ios_bundle_id.unwrap_or_default(),
        asc_app_id,
    });

    let name = d.project_name.clone().unwrap_or_else(|| "app".into());
    let mut android = default_android(&name, android_package);
    if let Some(t) = android_track {
        android.track = t;
    }
    if let Some(bt) = android_build_type {
        android.build_type = bt;
    }
    if let Some((alias, path)) = read_gradle_signing(&root.join("android")) {
        android.keystore_alias = alias;
        if let Some(p) = path {
            android.keystore_path = p;
        }
    }
    d.android = Some(android);

    d
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

fn find_eas_submit_field(eas: &serde_json::Value, platform: &str, field: &str) -> Option<String> {
    let profiles = eas["submit"].as_object()?;
    // Prefer the production profile when several define the field.
    if let Some(v) = profiles
        .get("production")
        .and_then(|p| p[platform][field].as_str())
    {
        return Some(v.to_string());
    }
    profiles
        .values()
        .find_map(|p| p[platform][field].as_str().map(str::to_string))
}

fn find_eas_android_build_type(eas: &serde_json::Value) -> Option<String> {
    let profiles = eas["build"].as_object()?;
    let ordered = ["production", "preview", "release"]
        .iter()
        .filter_map(|n| profiles.get(*n))
        .chain(profiles.values());
    for profile in ordered {
        if let Some(val) = profile["android"]["buildType"].as_str() {
            return normalize_build_type(val).map(str::to_string);
        }
    }
    None
}

fn normalize_build_type(raw: &str) -> Option<&'static str> {
    match raw.trim().to_lowercase().as_str() {
        "aab" | "bundle" | "app-bundle" => Some("bundle"),
        "apk" => Some("apk"),
        _ => None,
    }
}

/// Read the release signing config from `android/app/build.gradle(.kts)`.
/// Returns (alias, storeFile) — storeFile is made relative to the project
/// root, since Gradle resolves it relative to the `app` module.
fn read_gradle_signing(android_dir: &Path) -> Option<(String, Option<String>)> {
    let gradle = crate::utils::version::gradle_build_file(android_dir);
    let content = std::fs::read_to_string(&gradle).ok()?;

    // Groovy `keyAlias 'x'` and Kotlin `keyAlias = "x"`; only quoted literals
    // (ignore dynamic lookups like project.findProperty(...)).
    let alias_re = Regex::new(r#"keyAlias\s*=?\s*["']([^"']+)["']"#).unwrap();
    let store_re = Regex::new(r#"storeFile\s*=?\s*file\(\s*["']([^"']+)["']\s*\)"#).unwrap();

    let alias = alias_re
        .captures(&content)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())?;
    let store_path = store_re.captures(&content).and_then(|c| c.get(1)).map(|m| {
        let raw = m.as_str();
        if raw.starts_with('/') || raw.starts_with('~') {
            raw.to_string()
        } else {
            let dir = android_dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "android".into());
            format!("{dir}/app/{raw}")
        }
    });
    Some((alias, store_path))
}

fn find_xcworkspace(root: &Path) -> Option<String> {
    let mut found: Vec<String> = std::fs::read_dir(root.join("ios"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("xcworkspace"))
        .filter_map(|p| {
            p.file_name()
                .map(|n| format!("ios/{}", n.to_string_lossy()))
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

fn detect_dir_name(root: &Path) -> Option<String> {
    if let Some(json) = read_json(&root.join("package.json")) {
        if let Some(name) = json["name"].as_str() {
            return Some(name.to_string());
        }
    }
    std::fs::canonicalize(root)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
}

// ─── Applying ─────────────────────────────────────────────────────────────────

fn check_request(req: &InitRequest) -> Result<()> {
    if req.project_name.trim().is_empty() {
        anyhow::bail!("Project name is required");
    }
    if let Some(ios) = &req.ios {
        if ios.scheme.trim().is_empty() || ios.bundle_id.trim().is_empty() {
            anyhow::bail!("iOS scheme and bundle ID are required");
        }
    }
    if let Some(a) = &req.android {
        if a.package_name.trim().is_empty() || a.project_dir.trim().is_empty() {
            anyhow::bail!("Android project dir and package name are required");
        }
        if !VALID_TRACKS.contains(&a.track.as_str()) {
            anyhow::bail!(
                "Unknown track \"{}\" (expected {})",
                a.track,
                VALID_TRACKS.join(", ")
            );
        }
        if normalize_build_type(&a.build_type).is_none() {
            anyhow::bail!("Unknown build type \"{}\" (use aab or apk)", a.build_type);
        }
        if a.keystore_path.trim().is_empty()
            || a.keystore_alias.trim().is_empty()
            || a.keystore_password_path.trim().is_empty()
        {
            anyhow::bail!("Keystore path, alias and password path are required");
        }
    }
    if req.ios.is_none() && req.android.is_none() {
        anyhow::bail!("Choose at least one platform");
    }
    Ok(())
}

/// Write (or extend) `<root>/shipper.toml`, add .gitignore guards and make
/// sure `~/.shipper/config.toml` has the credential sections the chosen
/// platforms need.
pub fn apply(root: &Path, req: &InitRequest) -> Result<InitOutcome> {
    check_request(req)?;
    let mut outcome = InitOutcome::default();
    let toml_path = root.join("shipper.toml");
    let existing = detect(root);
    let project_name = if existing.existing {
        existing
            .project_name
            .clone()
            .unwrap_or_else(|| req.project_name.clone())
    } else {
        req.project_name.trim().to_string()
    };

    if existing.existing {
        if req.ios.is_some() && existing.existing_ios {
            anyhow::bail!("shipper.toml already has an [ios] section");
        }
        if req.android.is_some() && existing.existing_android {
            anyhow::bail!("shipper.toml already has an [android] section");
        }
        let mut content = std::fs::read_to_string(&toml_path)
            .with_context(|| format!("Failed to read {}", toml_path.display()))?;
        if !content.ends_with('\n') {
            content.push('\n');
        }
        if let Some(ios) = &req.ios {
            content.push_str(&generate_ios_section(ios));
        }
        if let Some(android) = &req.android {
            content.push_str(&generate_android_section(android));
        }
        crate::config::parse_project_config(&content)
            .context("The updated shipper.toml would not be valid")?;
        std::fs::write(&toml_path, &content)?;
        outcome.messages.push("Updated shipper.toml".into());
    } else {
        let content =
            generate_project_config(&project_name, req.ios.as_ref(), req.android.as_ref());
        crate::config::parse_project_config(&content)
            .context("The generated shipper.toml would not be valid")?;
        std::fs::write(&toml_path, &content)?;
        outcome.messages.push("Created shipper.toml".into());
    }

    if let Some(added) = ensure_gitignore_guards(root)? {
        outcome.messages.push(format!(
            "Added {} credential pattern{} to .gitignore",
            added,
            if added == 1 { "" } else { "s" }
        ));
    }

    let sa_hint = existing.google_service_account.clone();
    outcome.messages.extend(ensure_global_config(
        existing.apple_team_id.as_deref(),
        sa_hint.as_deref(),
        req.ios.is_some(),
        req.android.is_some(),
        &project_name,
    )?);

    outcome.next_steps = next_steps(
        req.ios.is_some(),
        req.android.is_some(),
        req.ios.as_ref().is_some_and(|i| i.asc_app_id.is_none()),
        sa_hint.is_none(),
        &project_name,
    );
    Ok(outcome)
}

fn next_steps(
    ios: bool,
    android: bool,
    ios_needs_asc_app: bool,
    needs_service_account: bool,
    project_name: &str,
) -> Vec<String> {
    let mut out = vec!["Fill in credentials in ~/.shipper/config.toml".to_string()];
    if ios {
        out.push("Place the .p8 key at ~/.shipper/keys/AuthKey_<KEY_ID>.p8 (shared)".into());
        out.push(format!(
            "iOS signing credentials go in ~/.shipper/{project_name}/ios/keys/"
        ));
        if ios_needs_asc_app {
            out.push(
                "Create the app at appstoreconnect.apple.com, then add asc_app_id to shipper.toml"
                    .into(),
            );
        }
    }
    if android {
        if needs_service_account {
            out.push(
                "Place the Google service account at ~/.shipper/keys/play-store-sa.json (shared)"
                    .into(),
            );
        }
        out.push(format!(
            "Android keystore goes in ~/.shipper/{project_name}/android/keys/"
        ));
    }
    if ios {
        out.push("→ shipper deploy ios".into());
    }
    if android {
        out.push("→ shipper deploy android".into());
    }
    out
}

// ─── Config generation ────────────────────────────────────────────────────────

/// Quote a value as a TOML basic string. The old code interpolated raw
/// input between quotes, so a `"` or `\` produced an invalid file.
fn q(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

fn generate_ios_section(ios: &IosInputs) -> String {
    let workspace_line = match ios.workspace.as_deref().filter(|w| !w.trim().is_empty()) {
        Some(ws) => format!("workspace = {}\n", q(ws.trim())),
        None => "# workspace = \"ios/MyApp.xcworkspace\"\n".to_string(),
    };
    let asc_line = match ios.asc_app_id.as_deref().filter(|w| !w.trim().is_empty()) {
        Some(id) => format!("asc_app_id = {}\n", q(id.trim())),
        None => "# asc_app_id = \"\"  # Add after creating app in App Store Connect\n".to_string(),
    };
    format!(
        "\n[ios]\n{workspace_line}scheme = {scheme}\nbundle_id = {bundle_id}\n{asc_line}export_method = \"app-store-connect\"\n# provisioning_profile = \"MyApp AppStore\"\n# code_sign_identity = \"Apple Distribution: Company Name (TEAMID)\"\nconfiguration = \"Release\"\n",
        scheme = q(ios.scheme.trim()),
        bundle_id = q(ios.bundle_id.trim()),
    )
}

fn generate_android_section(android: &AndroidInputs) -> String {
    // Derive the key_password_path from the same directory as keystore_password_path
    let key_password_path = android
        .keystore_password_path
        .rsplit_once('/')
        .map(|(dir, _)| format!("{}/key-password", dir))
        .unwrap_or_else(|| "~/.shipper/keys/key-password".to_string());
    let build_type = normalize_build_type(&android.build_type).unwrap_or("bundle");

    format!(
        "\n[android]\nproject_dir = {}\npackage_name = {}\ntrack = {}\nkeystore_path = {}\nkeystore_alias = {}\nkeystore_password_path = {}\n# key_password_path = {}\nbuild_type = {}\n",
        q(android.project_dir.trim()),
        q(android.package_name.trim()),
        q(&android.track),
        q(android.keystore_path.trim()),
        q(android.keystore_alias.trim()),
        q(android.keystore_password_path.trim()),
        q(&key_password_path),
        q(build_type),
    )
}

fn generate_project_config(
    name: &str,
    ios: Option<&IosInputs>,
    android: Option<&AndroidInputs>,
) -> String {
    let mut out = format!("[project]\nname = {}\n", q(name));

    if let Some(ios) = ios {
        out.push_str(&generate_ios_section(ios));
    }
    if let Some(android) = android {
        out.push_str(&generate_android_section(android));
    }

    out.push_str("\n[versioning]\nstrategy = \"semver\"\nauto_increment = true\n");
    out
}

fn apple_section(team_id: Option<&str>) -> String {
    format!(
        "\n[credentials.apple]\nteam_id = {}\nkey_id = \"YOUR_KEY_ID\"\nissuer_id = \"your-issuer-id\"\nkey_path = \"~/.shipper/keys/AuthKey_YOUR_KEY_ID.p8\"\n",
        q(team_id.unwrap_or("YOUR_TEAM_ID"))
    )
}

fn google_section(sa_path: Option<&str>) -> String {
    format!(
        "\n[credentials.google]\nservice_account = {}\n",
        q(sa_path.unwrap_or("~/.shipper/keys/play-store-sa.json"))
    )
}

/// Create `~/.shipper/config.toml` (or add missing credential sections) and
/// the key directories. Returns messages describing what changed.
fn ensure_global_config(
    apple_team_id: Option<&str>,
    service_account_hint: Option<&str>,
    include_apple: bool,
    include_google: bool,
    project_name: &str,
) -> Result<Vec<String>> {
    let mut messages = Vec::new();
    let config_path = crate::config::global_config_path();
    let config_dir = config_path
        .parent()
        .context("global config path has no parent")?;

    // Shared keys directory (Apple .p8, Google service account)
    std::fs::create_dir_all(config_dir.join("keys"))?;

    // Project-scoped directories
    std::fs::create_dir_all(config_dir.join(project_name).join("android").join("keys"))?;
    std::fs::create_dir_all(config_dir.join(project_name).join("ios").join("keys"))?;

    if !config_path.exists() {
        let mut content = "[global]\nnotify = []\nlog_level = \"info\"\n".to_string();
        if include_apple {
            content.push_str(&apple_section(apple_team_id));
        }
        if include_google {
            content.push_str(&google_section(service_account_hint));
        }
        content.push_str(
            "\n# [notifications.telegram]\n# bot_token_path = \"~/.shipper/keys/telegram-bot-token\"\n# chat_id = \"-100xxxxxxxxxx\"\n",
        );
        std::fs::write(&config_path, &content)?;
        messages.push("Created ~/.shipper/config.toml".into());
        return Ok(messages);
    }

    // File exists — add only the credential sections that are missing. The
    // old code handled Google only, so adding iOS later left [credentials.apple]
    // out and the first iOS deploy failed.
    let existing = std::fs::read_to_string(&config_path)?;
    let parsed = existing.parse::<toml::Table>().ok();
    let has = |name: &str| match &parsed {
        Some(t) => t.get("credentials").and_then(|c| c.get(name)).is_some(),
        None => existing.contains(&format!("[credentials.{name}]")),
    };

    let mut append = String::new();
    if include_apple && !has("apple") {
        append.push_str(&apple_section(apple_team_id));
        messages.push("Updated ~/.shipper/config.toml (added [credentials.apple])".into());
    }
    if include_google && !has("google") {
        append.push_str(&google_section(service_account_hint));
        messages.push("Updated ~/.shipper/config.toml (added [credentials.google])".into());
    }
    if !append.is_empty() {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&config_path)?;
        if !existing.ends_with('\n') {
            file.write_all(b"\n")?;
        }
        file.write_all(append.as_bytes())?;
    }
    Ok(messages)
}

// ─── .gitignore credential guards ────────────────────────────────────────────

/// Credential patterns that must never reach git history. If a repo-root
/// `.gitignore` exists, any missing patterns are appended under a clearly
/// labelled block so the next `git status` surfaces the change for review.
/// If no `.gitignore` exists the step is skipped silently — the user may
/// not use git at all.
const GITIGNORE_CREDENTIAL_PATTERNS: &[&str] = &[
    "*.keystore",
    "*.jks",
    "*.p8",
    "*.p12",
    "credentials.json",
    "google-services.json",
    "GoogleService-Info.plist",
    "play-store-sa.json",
    "*-service-account.json",
];

const GITIGNORE_GUARD_HEADER: &str = "# shipper: credential guards";

/// Returns the number of patterns added, if any.
fn ensure_gitignore_guards(root: &Path) -> Result<Option<usize>> {
    let path = root.join(".gitignore");
    if !path.exists() {
        return Ok(None);
    }

    let existing = std::fs::read_to_string(&path)?;
    let Some(block) = build_gitignore_append_block(&existing, GITIGNORE_CREDENTIAL_PATTERNS) else {
        return Ok(None);
    };

    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    file.write_all(block.text.as_bytes())?;
    Ok(Some(block.added))
}

struct GitignoreAppend {
    text: String,
    added: usize,
}

/// Pure helper: given the existing `.gitignore` content and the patterns we
/// want present, returns the text to append (already starting with the
/// separator + guard header) and the count added. Returns `None` if every
/// pattern is already present as an exact top-level line.
fn build_gitignore_append_block(
    existing: &str,
    patterns: &[&'static str],
) -> Option<GitignoreAppend> {
    let present: std::collections::HashSet<&str> = existing
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();

    let missing: Vec<&'static str> = patterns
        .iter()
        .filter(|p| !present.contains(*p as &str))
        .copied()
        .collect();
    if missing.is_empty() {
        return None;
    }

    let mut text = String::new();
    if !existing.is_empty() && !existing.ends_with('\n') {
        text.push('\n');
    }
    text.push('\n');
    text.push_str(GITIGNORE_GUARD_HEADER);
    text.push('\n');
    for p in &missing {
        text.push_str(p);
        text.push('\n');
    }
    Some(GitignoreAppend {
        text,
        added: missing.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gitignore_append_adds_only_missing_patterns() {
        let existing = "node_modules/\n*.keystore\n";
        let block = build_gitignore_append_block(existing, &["*.keystore", "credentials.json"])
            .expect("should need an append");
        assert_eq!(block.added, 1);
        assert!(block.text.contains("credentials.json"));
        assert!(!block.text.contains("*.keystore"));
        assert!(block.text.contains(GITIGNORE_GUARD_HEADER));
    }

    #[test]
    fn gitignore_append_returns_none_when_all_present() {
        let existing = "*.keystore\ncredentials.json\n";
        assert!(
            build_gitignore_append_block(existing, &["*.keystore", "credentials.json"]).is_none()
        );
    }

    #[test]
    fn gitignore_append_inserts_leading_newline_when_missing() {
        let existing = "node_modules/"; // no trailing newline
        let block = build_gitignore_append_block(existing, &["*.keystore"]).unwrap();
        assert!(
            block.text.starts_with("\n\n# shipper"),
            "got: {:?}",
            block.text
        );
    }

    #[test]
    fn gitignore_append_ignores_comment_only_matches() {
        // A commented-out pattern must not be considered "present".
        let existing = "# *.keystore\n";
        let block = build_gitignore_append_block(existing, &["*.keystore"]).unwrap();
        assert_eq!(block.added, 1);
    }

    #[test]
    fn expo_name_is_sanitized_like_prebuild() {
        assert_eq!(expo_sanitized_name("My App!"), "MyApp");
        assert_eq!(expo_sanitized_name("Şeker-2"), "eker2");
        assert_eq!(expo_sanitized_name("!!"), "app");
    }

    #[test]
    fn generated_toml_escapes_quotes_and_parses() {
        let req = InitRequest {
            project_name: "my \"quoted\" app".into(),
            ios: Some(IosInputs {
                workspace: None,
                scheme: "App".into(),
                bundle_id: "com.example.app".into(),
                asc_app_id: None,
            }),
            android: Some(default_android("x", Some("com.example.app".into()))),
        };
        let text =
            generate_project_config(&req.project_name, req.ios.as_ref(), req.android.as_ref());
        let cfg = crate::config::parse_project_config(&text).unwrap();
        assert_eq!(cfg.project.name, "my \"quoted\" app");
        assert_eq!(cfg.android.unwrap().build_type, "bundle");
    }

    #[test]
    fn apply_creates_then_adds_missing_platform() {
        let home = crate::store::test_support::temp_home();
        let root = tempfile::tempdir().unwrap();
        let mut req = InitRequest {
            project_name: "demo".into(),
            ios: None,
            android: Some(default_android("demo", Some("com.demo".into()))),
        };
        let out = apply(root.path(), &req).unwrap();
        assert!(out
            .messages
            .iter()
            .any(|m| m.contains("Created shipper.toml")));
        let global = std::fs::read_to_string(home.dir.path().join("config.toml")).unwrap();
        assert!(global.contains("[credentials.google]"));
        assert!(!global.contains("[credentials.apple]"));

        // Second run adds iOS and the missing Apple credentials section.
        req.android = None;
        req.ios = Some(IosInputs {
            workspace: Some("ios/Demo.xcworkspace".into()),
            scheme: "Demo".into(),
            bundle_id: "com.demo".into(),
            asc_app_id: Some("123".into()),
        });
        apply(root.path(), &req).unwrap();
        let d = detect(root.path());
        assert!(d.existing_ios && d.existing_android);
        let global = std::fs::read_to_string(home.dir.path().join("config.toml")).unwrap();
        assert!(global.contains("[credentials.apple]"));
        assert!(crate::config::parse_global_config(&global).is_ok());

        // Adding a platform twice is refused.
        assert!(apply(root.path(), &req).is_err());
    }

    #[test]
    fn commented_section_is_not_existing() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("shipper.toml"),
            "[project]\nname = \"a\"\n# [ios]\n",
        )
        .unwrap();
        let d = detect(root.path());
        assert!(d.existing && !d.existing_ios);
        assert_eq!(d.project_name.as_deref(), Some("a"));
    }

    #[test]
    fn kts_signing_config_is_read() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("android/app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            app.join("build.gradle.kts"),
            "signingConfigs { create(\"release\") { keyAlias = \"upload\"\n storeFile = file(\"upload.jks\") } }",
        )
        .unwrap();
        let (alias, store) = read_gradle_signing(&root.path().join("android")).unwrap();
        assert_eq!(alias, "upload");
        assert_eq!(store.as_deref(), Some("android/app/upload.jks"));
    }
}
