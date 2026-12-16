use anyhow::Result;
use console::style;
use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::config::{self, GlobalConfig, ProjectConfig};

/// Severity of one validation finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub level: Level,
    pub message: String,
}

/// Structured result of `shipper validate`, shared by the CLI and the web UI.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub checks: Vec<Check>,
    pub ios_configured: bool,
    pub android_configured: bool,
}

impl Report {
    pub fn is_ok(&self) -> bool {
        !self.checks.iter().any(|c| c.level == Level::Error)
    }

    fn push(&mut self, level: Level, message: impl Into<String>) {
        self.checks.push(Check {
            level,
            message: message.into(),
        });
    }
}

/// Resolve a path from shipper.toml: `~` is expanded, relative paths are
/// relative to the project directory (that is where deploys run).
fn resolve(project_dir: &Path, raw: &str) -> PathBuf {
    let p = config::expand_path(raw);
    if p.is_absolute() {
        p
    } else {
        project_dir.join(p)
    }
}

/// Validate `~/.shipper/config.toml` and `<project_dir>/shipper.toml`.
pub fn report(project_dir: &Path) -> Report {
    let mut r = Report {
        checks: Vec::new(),
        ios_configured: false,
        android_configured: false,
    };

    // ── Global config ───────────────────────────────────────────────────
    let global_path = config::global_config_path();
    let global: Option<GlobalConfig> = if global_path.exists() {
        // Previously a malformed global config was silently replaced by the
        // default and reported as "parsed OK".
        match config::load_global_config() {
            Ok(cfg) => {
                r.push(Level::Ok, format!("{} — parsed OK", global_path.display()));
                Some(cfg)
            }
            Err(e) => {
                r.push(Level::Error, format!("{} — {:#}", global_path.display(), e));
                None
            }
        }
    } else {
        r.push(
            Level::Info,
            format!("{} — not found (optional)", global_path.display()),
        );
        Some(GlobalConfig::default())
    };

    if let Some(cfg) = &global {
        check_global_files(cfg, &mut r);
    }

    // ── Project config ──────────────────────────────────────────────────
    match config::load_project_config_at(project_dir) {
        Ok(project) => {
            r.push(Level::Ok, "shipper.toml — parsed OK");
            r.ios_configured = project.ios.is_some();
            r.android_configured = project.android.is_some();
            check_project(project_dir, &project, global.as_ref(), &mut r);
        }
        Err(e) => {
            r.push(Level::Error, format!("shipper.toml — {e:#}"));
        }
    }

    r
}

fn check_owner_only(path: &Path, what: &str, r: &mut Report) {
    if let Some(mode) = crate::utils::secret::file_mode(path) {
        if mode & 0o077 != 0 {
            r.push(
                Level::Warn,
                format!(
                    "{what} {} is readable by other users (mode {:o}) — run chmod 600",
                    path.display(),
                    mode & 0o777
                ),
            );
        }
    }
}

fn check_global_files(cfg: &GlobalConfig, r: &mut Report) {
    if let Some(apple) = cfg.credentials.as_ref().and_then(|c| c.apple.as_ref()) {
        let key = config::expand_path(&apple.key_path);
        if key.exists() {
            check_owner_only(&key, "Apple API key", r);
        } else {
            r.push(
                Level::Warn,
                format!("Apple key_path not found: {}", key.display()),
            );
        }
    }
    if let Some(google) = cfg.credentials.as_ref().and_then(|c| c.google.as_ref()) {
        let sa = config::expand_path(&google.service_account);
        if sa.exists() {
            check_owner_only(&sa, "Google service account", r);
        } else {
            r.push(
                Level::Warn,
                format!("Google service_account not found: {}", sa.display()),
            );
        }
    }
    let telegram = cfg.notifications.as_ref().and_then(|n| n.telegram.as_ref());
    if let Some(tg) = telegram {
        let token = config::expand_path(&tg.bot_token_path);
        if token.exists() {
            check_owner_only(&token, "Telegram bot token", r);
        } else {
            r.push(
                Level::Warn,
                format!("Telegram bot_token_path not found: {}", token.display()),
            );
        }
    }
    for channel in &cfg.global.notify {
        match channel.as_str() {
            "telegram" if telegram.is_none() => r.push(
                Level::Warn,
                "notify lists \"telegram\" but [notifications.telegram] is missing",
            ),
            "telegram" => {}
            other => r.push(
                Level::Warn,
                format!("notify channel \"{other}\" is not supported (supported: telegram)"),
            ),
        }
    }
}

fn check_project(
    project_dir: &Path,
    project: &ProjectConfig,
    global: Option<&GlobalConfig>,
    r: &mut Report,
) {
    let creds = global.and_then(|g| g.credentials.as_ref());

    if let Some(ios) = &project.ios {
        r.push(Level::Info, format!("iOS: configured ({})", ios.bundle_id));
        if creds.and_then(|c| c.apple.as_ref()).is_none() && global.is_some() {
            r.push(
                Level::Warn,
                "[ios] is configured but [credentials.apple] is missing in ~/.shipper/config.toml",
            );
        }
        for (field, value) in [("workspace", &ios.workspace), ("project", &ios.project)] {
            if let Some(v) = value {
                if !resolve(project_dir, v).exists() {
                    r.push(
                        Level::Warn,
                        format!("[ios] {field} \"{v}\" not found (fine for Expo before prebuild)"),
                    );
                }
            }
        }
    }

    if let Some(android) = &project.android {
        r.push(
            Level::Info,
            format!(
                "Android: configured ({}, track {})",
                android.package_name, android.track
            ),
        );
        if creds.and_then(|c| c.google.as_ref()).is_none() && global.is_some() {
            r.push(
                Level::Warn,
                "[android] is configured but [credentials.google] is missing in ~/.shipper/config.toml",
            );
        }
        if !resolve(project_dir, &android.project_dir).exists() {
            r.push(
                Level::Warn,
                format!(
                    "[android] project_dir \"{}\" not found (fine for Expo before prebuild)",
                    android.project_dir
                ),
            );
        }
        let ks = resolve(project_dir, &android.keystore_path);
        if !ks.exists() {
            r.push(
                Level::Info,
                format!(
                    "Keystore {} does not exist yet — the first deploy offers to generate it",
                    ks.display()
                ),
            );
        }
        for (what, raw) in [
            (
                "Keystore password file",
                Some(&android.keystore_password_path),
            ),
            ("Key password file", android.key_password_path.as_ref()),
        ] {
            if let Some(raw) = raw {
                let p = resolve(project_dir, raw);
                if p.exists() {
                    check_owner_only(&p, what, r);
                }
            }
        }
    }

    if project.ios.is_none() && project.android.is_none() {
        r.push(
            Level::Warn,
            "No [ios] or [android] section — nothing to deploy",
        );
    }
}

pub fn run() -> Result<()> {
    let r = report(Path::new("."));

    for check in &r.checks {
        let mark = match check.level {
            Level::Ok => style("✓").green().bold(),
            Level::Info => style("·").dim(),
            Level::Warn => style("!").yellow().bold(),
            Level::Error => style("✗").red().bold(),
        };
        println!("  {} {}", mark, check.message);
    }

    println!();
    if r.is_ok() {
        println!("  {} Configuration is valid", style("✓").green().bold());
        Ok(())
    } else {
        anyhow::bail!("Configuration has errors — see above");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_global_config_is_an_error() {
        let home = crate::store::test_support::temp_home();
        std::fs::write(home.dir.path().join("config.toml"), "this is = = not toml").unwrap();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("shipper.toml"),
            "[project]\nname = \"x\"\n",
        )
        .unwrap();
        let r = report(project.path());
        assert!(!r.is_ok());
        assert!(r
            .checks
            .iter()
            .any(|c| c.level == Level::Error && c.message.contains("config.toml")));
    }

    #[test]
    fn missing_credentials_warn() {
        let home = crate::store::test_support::temp_home();
        std::fs::write(home.dir.path().join("config.toml"), "[global]\n").unwrap();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("shipper.toml"),
            "[project]\nname = \"x\"\n\n[android]\nproject_dir = \"android\"\npackage_name = \"com.x\"\nkeystore_path = \"k.jks\"\nkeystore_alias = \"a\"\nkeystore_password_path = \"p\"\n",
        )
        .unwrap();
        let r = report(project.path());
        assert!(r.is_ok());
        assert!(r.android_configured);
        assert!(r
            .checks
            .iter()
            .any(|c| c.level == Level::Warn && c.message.contains("credentials.google")));
    }
}
