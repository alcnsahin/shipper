//! Credential files under `~/.shipper`: list, upload, fix permissions.
//!
//! File *contents* are never returned by the API — only names, sizes and
//! permission bits. Uploads are written with mode 0600.

use axum::{body::Bytes, extract::Query, Json};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use super::api::{ApiError, ApiResult};
use crate::config::shipper_home;

/// Upper bound for request bodies (key files and configs are tiny).
pub const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct KeyFile {
    pub name: String,
    pub size: u64,
    /// Octal permission bits (`"600"`), `None` on non-Unix systems.
    pub mode: Option<String>,
    /// True when group/other users cannot read the file.
    pub private: bool,
    pub modified: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct KeyDir {
    /// Directory relative to `~/.shipper` (e.g. `keys`, `myapp/ios/keys`).
    pub dir: String,
    pub path: String,
    pub files: Vec<KeyFile>,
}

/// All key directories: the shared `keys/` plus `<project>/{ios,android}/keys`.
fn key_dirs() -> Vec<String> {
    let home = shipper_home();
    let mut dirs = vec!["keys".to_string()];
    let mut projects: Vec<String> = std::fs::read_dir(&home)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| {
                    !matches!(n.as_str(), "keys" | "history" | "web") && !n.starts_with('.')
                })
                .collect()
        })
        .unwrap_or_default();
    projects.sort();
    for p in projects {
        for platform in ["ios", "android"] {
            let rel = format!("{p}/{platform}/keys");
            if home.join(&rel).is_dir() {
                dirs.push(rel);
            }
        }
    }
    dirs
}

fn safe_component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('.')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
}

/// Validate a key directory given by the client and resolve it.
fn resolve_dir(rel: &str) -> Result<PathBuf, ApiError> {
    let parts: Vec<&str> = rel.split('/').collect();
    let ok = match parts.as_slice() {
        ["keys"] => true,
        [project, platform, "keys"] => {
            safe_component(project) && matches!(*platform, "ios" | "android")
        }
        _ => false,
    };
    if !ok {
        return Err(ApiError::bad(
            "dir must be \"keys\" or \"<project>/ios/keys\" / \"<project>/android/keys\"",
        ));
    }
    Ok(shipper_home().join(rel))
}

fn describe(path: &Path) -> Option<KeyFile> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mode = crate::utils::secret::file_mode(path);
    let modified = meta.modified().ok().and_then(|t| {
        time::OffsetDateTime::from(t)
            .format(&time::format_description::well_known::Rfc3339)
            .ok()
    });
    Some(KeyFile {
        name: path.file_name()?.to_string_lossy().to_string(),
        size: meta.len(),
        mode: mode.map(|m| format!("{m:o}")),
        private: mode.is_none_or(|m| m & 0o077 == 0),
        modified,
    })
}

pub async fn list() -> ApiResult<Vec<KeyDir>> {
    let home = shipper_home();
    let mut out = Vec::new();
    for rel in key_dirs() {
        let path = home.join(&rel);
        let mut files: Vec<KeyFile> = std::fs::read_dir(&path)
            .map(|rd| rd.flatten().filter_map(|e| describe(&e.path())).collect())
            .unwrap_or_default();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        out.push(KeyDir {
            dir: rel,
            path: path.display().to_string(),
            files,
        });
    }
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
pub struct UploadQuery {
    pub dir: String,
    pub name: String,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Serialize)]
pub struct UploadResult {
    pub path: String,
    pub backup: Option<String>,
}

pub async fn upload(Query(q): Query<UploadQuery>, body: Bytes) -> ApiResult<UploadResult> {
    let dir = resolve_dir(&q.dir)?;
    if !safe_component(&q.name) {
        return Err(ApiError::bad("Invalid file name"));
    }
    if body.is_empty() {
        return Err(ApiError::bad("The file is empty"));
    }
    let target = dir.join(&q.name);
    let mut backup = None;
    if target.exists() {
        if !q.overwrite {
            return Err(ApiError::conflict(format!(
                "{} already exists",
                target.display()
            )));
        }
        // Never lose a signing key: keep the previous file next to it.
        let stamp = crate::store::new_id();
        let bak = dir.join(format!("{}.bak-{}", q.name, stamp));
        std::fs::copy(&target, &bak).map_err(|e| ApiError::internal(e.to_string()))?;
        backup = Some(bak.display().to_string());
    }
    crate::utils::secret::write_owner_only(&target, &body)?;
    Ok(Json(UploadResult {
        path: target.display().to_string(),
        backup,
    }))
}

#[derive(Debug, Serialize)]
pub struct FixResult {
    pub changed: Vec<String>,
}

/// `chmod 600` every file in the key directories that others can read.
pub async fn fix_permissions() -> ApiResult<FixResult> {
    let mut changed = Vec::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let home = shipper_home();
        for rel in key_dirs() {
            let Ok(rd) = std::fs::read_dir(home.join(&rel)) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                if let Some(mode) = crate::utils::secret::file_mode(&p) {
                    if mode & 0o077 != 0
                        && std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))
                            .is_ok()
                    {
                        changed.push(p.display().to_string());
                    }
                }
            }
        }
    }
    Ok(Json(FixResult { changed }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_validation() {
        let _home = crate::store::test_support::temp_home();
        assert!(resolve_dir("keys").is_ok());
        assert!(resolve_dir("my-app/ios/keys").is_ok());
        assert!(resolve_dir("../keys").is_err());
        assert!(resolve_dir("a/web/keys").is_err());
        assert!(resolve_dir("../../etc/ios/keys").is_err());
        assert!(resolve_dir("/etc").is_err());
        assert!(!safe_component(".."));
        assert!(!safe_component("a/b"));
    }

    #[tokio::test]
    async fn upload_writes_private_file_and_backs_up() {
        let home = crate::store::test_support::temp_home();
        let q = || UploadQuery {
            dir: "keys".into(),
            name: "AuthKey_X.p8".into(),
            overwrite: false,
        };
        let _ = upload(Query(q()), Bytes::from_static(b"one"))
            .await
            .unwrap();
        let path = home.dir.path().join("keys/AuthKey_X.p8");
        #[cfg(unix)]
        assert_eq!(crate::utils::secret::file_mode(&path), Some(0o600));
        assert!(upload(Query(q()), Bytes::from_static(b"two"))
            .await
            .is_err());
        let res = upload(
            Query(UploadQuery {
                overwrite: true,
                ..q()
            }),
            Bytes::from_static(b"two"),
        )
        .await
        .unwrap();
        assert!(res.0.backup.is_some());
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        let listed = list().await.unwrap().0;
        assert_eq!(listed[0].files.len(), 2);
    }
}
