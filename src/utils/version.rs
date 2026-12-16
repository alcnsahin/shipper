use anyhow::{Context, Result};
use regex::Regex;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppVersion {
    pub version_name: String, // e.g. "1.0.1"
    pub build_number: u32,    // e.g. 42
}

impl AppVersion {
    pub fn bump_build(&mut self) {
        self.build_number += 1;
    }
}

// ─── Expo (app.json) ──────────────────────────────────────────────────────────

/// Reads the iOS build number from app.json (expo.ios.buildNumber).
pub fn read_expo_version(app_json_path: &Path) -> Result<AppVersion> {
    let content = std::fs::read_to_string(app_json_path)
        .with_context(|| format!("Failed to read {}", app_json_path.display()))?;
    let json: serde_json::Value =
        serde_json::from_str(&content).context("Failed to parse app.json")?;

    let version_name = json["expo"]["version"]
        .as_str()
        .unwrap_or("1.0.0")
        .to_string();

    let ios_build = json["expo"]["ios"]["buildNumber"]
        .as_str()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);

    Ok(AppVersion {
        version_name,
        build_number: ios_build,
    })
}

/// Reads the Android version code from app.json (expo.android.versionCode).
pub fn read_expo_version_android(app_json_path: &Path) -> Result<AppVersion> {
    let content = std::fs::read_to_string(app_json_path)
        .with_context(|| format!("Failed to read {}", app_json_path.display()))?;
    let json: serde_json::Value =
        serde_json::from_str(&content).context("Failed to parse app.json")?;

    let version_name = json["expo"]["version"]
        .as_str()
        .unwrap_or("1.0.0")
        .to_string();

    // versionCode is stored as an integer in app.json
    let version_code = json["expo"]["android"]["versionCode"]
        .as_u64()
        .map(|v| v as u32)
        .unwrap_or(1);

    Ok(AppVersion {
        version_name,
        build_number: version_code,
    })
}

pub fn write_expo_version_ios(app_json_path: &Path, version: &AppVersion) -> Result<()> {
    let content = std::fs::read_to_string(app_json_path)?;
    let mut json: serde_json::Value = serde_json::from_str(&content)?;

    json["expo"]["version"] = serde_json::json!(version.version_name);
    json["expo"]["ios"]["buildNumber"] = serde_json::json!(version.build_number.to_string());

    let updated = serde_json::to_string_pretty(&json)?;
    std::fs::write(app_json_path, updated)?;
    Ok(())
}

pub fn write_expo_version_android(app_json_path: &Path, version: &AppVersion) -> Result<()> {
    let content = std::fs::read_to_string(app_json_path)?;
    let mut json: serde_json::Value = serde_json::from_str(&content)?;

    json["expo"]["version"] = serde_json::json!(version.version_name);
    json["expo"]["android"]["versionCode"] = serde_json::json!(version.build_number);

    let updated = serde_json::to_string_pretty(&json)?;
    std::fs::write(app_json_path, updated)?;
    Ok(())
}

// ─── iOS native (Info.plist) ──────────────────────────────────────────────────

pub fn read_info_plist_version(plist_path: &Path) -> Result<AppVersion> {
    let content = std::fs::read_to_string(plist_path)
        .with_context(|| format!("Failed to read {}", plist_path.display()))?;

    let version_name = extract_plist_string(&content, "CFBundleShortVersionString")
        .unwrap_or_else(|| "1.0.0".to_string());
    let build_str =
        extract_plist_string(&content, "CFBundleVersion").unwrap_or_else(|| "1".to_string());
    let build_number = build_str.parse::<u32>().unwrap_or(1);

    Ok(AppVersion {
        version_name,
        build_number,
    })
}

pub fn write_info_plist_version(plist_path: &Path, version: &AppVersion) -> Result<()> {
    let content = std::fs::read_to_string(plist_path)?;

    let updated = replace_plist_string(
        &content,
        "CFBundleShortVersionString",
        &version.version_name,
    );
    let updated = replace_plist_string(
        &updated,
        "CFBundleVersion",
        &version.build_number.to_string(),
    );

    std::fs::write(plist_path, updated)?;
    Ok(())
}

fn extract_plist_string(content: &str, key: &str) -> Option<String> {
    let re = Regex::new(&format!(
        r"<key>{}</key>\s*<string>([^<]+)</string>",
        regex::escape(key)
    ))
    .ok()?;
    re.captures(content)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

fn replace_plist_string(content: &str, key: &str, value: &str) -> String {
    let re = Regex::new(&format!(
        r"(<key>{}</key>\s*<string>)[^<]+(</string>)",
        regex::escape(key)
    ))
    .unwrap();
    re.replace(content, format!("${{1}}{}${{2}}", value))
        .to_string()
}

// ─── Android native (build.gradle) ───────────────────────────────────────────

/// The app module's Gradle build file under `project_dir` — `app/build.gradle`
/// (Groovy) or `app/build.gradle.kts` (Kotlin DSL). Returns the Groovy path
/// when neither exists so error messages point at the conventional file.
pub fn gradle_build_file(project_dir: &Path) -> PathBuf {
    let groovy = project_dir.join("app").join("build.gradle");
    let kts = project_dir.join("app").join("build.gradle.kts");
    if !groovy.exists() && kts.exists() {
        kts
    } else {
        groovy
    }
}

// Matches both Groovy (`versionCode 42`) and Kotlin DSL (`versionCode = 42`).
const VERSION_CODE_RE: &str = r"(versionCode\s*=?\s*)(\d+)";
const VERSION_NAME_RE: &str = r#"(versionName\s*=?\s*)"([^"]+)""#;

pub fn read_gradle_version(gradle_path: &Path) -> Result<AppVersion> {
    let content = std::fs::read_to_string(gradle_path)
        .with_context(|| format!("Failed to read {}", gradle_path.display()))?;

    let version_code_re = Regex::new(VERSION_CODE_RE).unwrap();
    let version_name_re = Regex::new(VERSION_NAME_RE).unwrap();

    let build_number = version_code_re
        .captures(&content)
        .and_then(|c| c.get(2))
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(1);

    let version_name = version_name_re
        .captures(&content)
        .and_then(|c| c.get(2))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| "1.0.0".to_string());

    Ok(AppVersion {
        version_name,
        build_number,
    })
}

pub fn write_gradle_version(gradle_path: &Path, version: &AppVersion) -> Result<()> {
    let content = std::fs::read_to_string(gradle_path)?;

    let code_re = Regex::new(VERSION_CODE_RE).unwrap();
    let name_re = Regex::new(VERSION_NAME_RE).unwrap();

    let updated = code_re
        .replace(&content, format!("${{1}}{}", version.build_number))
        .to_string();
    let updated = name_re
        .replace(&updated, format!("${{1}}\"{}\"", version.version_name))
        .to_string();

    std::fs::write(gradle_path, updated)?;
    Ok(())
}

// ─── Project type detection ───────────────────────────────────────────────────

pub fn is_expo_project() -> bool {
    is_expo_project_at(Path::new("."))
}

/// Whether `dir` holds an Expo project (an `app.json` with an `expo` key).
pub fn is_expo_project_at(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("app.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .map(|v| v.get("expo").is_some())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bump_build_increments_by_one() {
        let mut v = AppVersion {
            version_name: "1.2.3".to_string(),
            build_number: 41,
        };
        v.bump_build();
        assert_eq!(v.build_number, 42);
        assert_eq!(v.version_name, "1.2.3");
    }

    #[test]
    fn extract_plist_string_basic() {
        let xml = r#"<key>CFBundleShortVersionString</key><string>1.4.2</string>"#;
        assert_eq!(
            extract_plist_string(xml, "CFBundleShortVersionString"),
            Some("1.4.2".to_string())
        );
    }

    #[test]
    fn extract_plist_string_missing_key_returns_none() {
        let xml = r#"<key>OtherKey</key><string>x</string>"#;
        assert!(extract_plist_string(xml, "CFBundleVersion").is_none());
    }

    #[test]
    fn replace_plist_string_updates_only_target() {
        let xml = "\
<key>CFBundleShortVersionString</key><string>1.0.0</string>
<key>CFBundleVersion</key><string>10</string>";
        let out = replace_plist_string(xml, "CFBundleVersion", "11");
        assert!(out.contains("<string>11</string>"));
        assert!(out.contains("<string>1.0.0</string>"));
    }

    #[test]
    fn gradle_round_trip_preserves_unrelated_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("build.gradle");
        std::fs::write(
            &path,
            "android {\n    defaultConfig {\n        versionCode 42\n        versionName \"1.2.3\"\n        applicationId \"com.example\"\n    }\n}\n",
        )
        .unwrap();

        let mut v = read_gradle_version(&path).unwrap();
        assert_eq!(v.build_number, 42);
        assert_eq!(v.version_name, "1.2.3");

        v.bump_build();
        v.version_name = "1.2.4".to_string();
        write_gradle_version(&path, &v).unwrap();

        let reread = read_gradle_version(&path).unwrap();
        assert_eq!(reread.build_number, 43);
        assert_eq!(reread.version_name, "1.2.4");

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("applicationId \"com.example\""));
    }

    #[test]
    fn gradle_kts_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        std::fs::create_dir_all(&app).unwrap();
        let path = app.join("build.gradle.kts");
        std::fs::write(
            &path,
            "android {\n    defaultConfig {\n        versionCode = 7\n        versionName = \"2.1.0\"\n    }\n}\n",
        )
        .unwrap();
        assert_eq!(gradle_build_file(dir.path()), path);

        let mut v = read_gradle_version(&path).unwrap();
        assert_eq!((v.build_number, v.version_name.as_str()), (7, "2.1.0"));
        v.bump_build();
        write_gradle_version(&path, &v).unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("versionCode = 8"), "{content}");
        assert!(content.contains("versionName = \"2.1.0\""), "{content}");
    }

    #[test]
    fn expo_detection_requires_expo_key() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_expo_project_at(dir.path()));
        std::fs::write(dir.path().join("app.json"), r#"{"name":"plain"}"#).unwrap();
        assert!(!is_expo_project_at(dir.path()));
        std::fs::write(dir.path().join("app.json"), r#"{"expo":{"name":"x"}}"#).unwrap();
        assert!(is_expo_project_at(dir.path()));
    }

    #[test]
    fn expo_ios_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.json");
        std::fs::write(
            &path,
            r#"{ "expo": { "name": "demo", "version": "1.0.0", "ios": { "buildNumber": "7" } } }"#,
        )
        .unwrap();

        let v = read_expo_version(&path).unwrap();
        assert_eq!(v.version_name, "1.0.0");
        assert_eq!(v.build_number, 7);

        let bumped = AppVersion {
            version_name: "1.0.1".to_string(),
            build_number: 8,
        };
        write_expo_version_ios(&path, &bumped).unwrap();

        let reread = read_expo_version(&path).unwrap();
        assert_eq!(reread.version_name, "1.0.1");
        assert_eq!(reread.build_number, 8);
    }

    #[test]
    fn expo_android_uses_integer_version_code() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.json");
        std::fs::write(
            &path,
            r#"{ "expo": { "version": "2.0.0", "android": { "versionCode": 15 } } }"#,
        )
        .unwrap();

        let v = read_expo_version_android(&path).unwrap();
        assert_eq!(v.build_number, 15);

        let bumped = AppVersion {
            version_name: "2.0.0".to_string(),
            build_number: 16,
        };
        write_expo_version_android(&path, &bumped).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"versionCode\": 16"));
    }
}
