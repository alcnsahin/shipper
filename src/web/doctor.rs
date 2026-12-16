//! `shipper doctor` / `GET /api/doctor`: which build tools are available.

use axum::Json;
use console::style;
use serde::Serialize;
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct ToolCheck {
    pub name: String,
    pub purpose: String,
    /// "ios", "android", "expo" or "optional".
    pub needed_for: String,
    pub found: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// The tool cannot exist on this operating system (e.g. Xcode on Linux).
    pub unsupported_os: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub os: String,
    pub arch: String,
    pub shipper_version: String,
    pub shipper_home: String,
    pub java_home: Option<String>,
    pub java_major: Option<String>,
    pub android_home: Option<String>,
    pub checks: Vec<ToolCheck>,
}

const TOOLS: &[(&str, &str, &str, &[&str])] = &[
    (
        "xcodebuild",
        "Build and export iOS archives",
        "ios",
        &["-version"],
    ),
    ("xcrun", "Upload to App Store Connect (altool)", "ios", &[]),
    ("security", "Import iOS signing certificates", "ios", &[]),
    ("pod", "CocoaPods dependencies", "ios", &["--version"]),
    ("keytool", "Create Android keystores", "android", &[]),
    (
        "apksigner",
        "Sign APKs (Android build-tools)",
        "android",
        &["--version"],
    ),
    ("jarsigner", "Sign AABs", "android", &[]),
    ("node", "Expo projects", "expo", &["--version"]),
    ("npx", "expo prebuild", "expo", &["--version"]),
    (
        "eas",
        "Download EAS signing credentials",
        "optional",
        &["--version"],
    ),
    ("git", "Version control", "optional", &["--version"]),
];

async fn tool_version(path: &std::path::Path, args: &[&str]) -> Option<String> {
    if args.is_empty() {
        return None;
    }
    let out = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::process::Command::new(path)
            .args(args)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    let text = if out.stdout.is_empty() {
        out.stderr
    } else {
        out.stdout
    };
    String::from_utf8_lossy(&text)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(80).collect())
}

pub async fn collect() -> DoctorReport {
    let is_mac = cfg!(target_os = "macos");
    let mut checks = Vec::new();
    for (name, purpose, needed_for, version_args) in TOOLS {
        let unsupported_os = *needed_for == "ios" && !is_mac;
        let path = which::which(name).ok();
        let version = match &path {
            Some(p) => tool_version(p, version_args).await,
            None => None,
        };
        checks.push(ToolCheck {
            name: name.to_string(),
            purpose: purpose.to_string(),
            needed_for: needed_for.to_string(),
            found: path.is_some(),
            path: path.map(|p| p.display().to_string()),
            version,
            unsupported_os,
        });
    }

    let java_home = tokio::task::spawn_blocking(crate::platforms::android::find_compat_java_home)
        .await
        .ok()
        .flatten();
    let java_major = java_home
        .as_deref()
        .and_then(crate::platforms::android::java_major_version);
    let android_home = std::env::var("ANDROID_HOME")
        .or_else(|_| std::env::var("ANDROID_SDK_ROOT"))
        .ok();

    DoctorReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        shipper_version: env!("CARGO_PKG_VERSION").to_string(),
        shipper_home: crate::config::shipper_home().display().to_string(),
        java_home,
        java_major,
        android_home,
        checks,
    }
}

pub async fn doctor() -> Json<DoctorReport> {
    Json(collect().await)
}

/// `shipper doctor` in the terminal.
pub async fn run_cli() -> anyhow::Result<()> {
    let r = collect().await;
    println!(
        "  {} shipper {} on {}/{}",
        style("▸").cyan().bold(),
        r.shipper_version,
        r.os,
        r.arch
    );
    println!("    home: {}", r.shipper_home);
    println!();
    for c in &r.checks {
        let mark = if c.found {
            style("✓").green().bold()
        } else if c.unsupported_os || c.needed_for == "optional" {
            style("-").dim()
        } else {
            style("✗").red().bold()
        };
        let detail = if c.found {
            c.version.clone().or(c.path.clone()).unwrap_or_default()
        } else if c.unsupported_os {
            "not available on this OS".into()
        } else {
            "not found".into()
        };
        println!(
            "  {} {:<11} {:<9} {}  {}",
            mark,
            c.name,
            c.needed_for,
            style(&c.purpose).dim(),
            detail
        );
    }
    println!();
    match (&r.java_home, &r.java_major) {
        (Some(home), Some(major)) => println!(
            "  {} JDK {} for Android builds: {}",
            style("✓").green().bold(),
            major,
            home
        ),
        _ => println!(
            "  {} No JDK 17/21 found (needed for Android builds)",
            style("!").yellow().bold()
        ),
    }
    match &r.android_home {
        Some(h) => println!("  {} ANDROID_HOME: {}", style("✓").green().bold(), h),
        None => println!(
            "  {} ANDROID_HOME is not set (Gradle may still find the SDK via local.properties)",
            style("-").dim()
        ),
    }
    Ok(())
}
