//! Small JSON-file persistence layer shared by the CLI and the web UI.
//!
//! Everything lives under [`crate::config::shipper_home`] (`~/.shipper`):
//!
//! ```text
//! ~/.shipper/
//! ├── history/
//! │   ├── <run-id>.json          run metadata (status, versions, timings)
//! │   ├── <run-id>.log           raw console output (web runs only)
//! │   └── <run-id>.results.json  per-platform results written by the child
//! └── web/
//!     ├── projects.json          projects registered in the web UI
//!     ├── token                  web UI access token (0600)
//!     ├── service.json           background service state (pid, port)
//!     └── server.log             background service output
//! ```
//!
//! There is deliberately no database: the data set is tiny (a handful of
//! projects, a few hundred runs), every file is human-readable, and writes
//! go through [`write_json_atomic`] (temp file + rename) so a crash never
//! leaves a half-written file behind.

use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::config::shipper_home;

/// Environment variable through which the web UI tells a child
/// `shipper deploy` process which history record it belongs to.
pub const RUN_ID_ENV: &str = "SHIPPER_RUN_ID";

// ─── Paths ────────────────────────────────────────────────────────────────────

pub fn history_dir() -> PathBuf {
    shipper_home().join("history")
}

pub fn web_dir() -> PathBuf {
    shipper_home().join("web")
}

pub fn run_meta_path(id: &str) -> PathBuf {
    history_dir().join(format!("{id}.json"))
}

pub fn run_log_path(id: &str) -> PathBuf {
    history_dir().join(format!("{id}.log"))
}

pub fn run_results_path(id: &str) -> PathBuf {
    history_dir().join(format!("{id}.results.json"))
}

fn projects_path() -> PathBuf {
    web_dir().join("projects.json")
}

// ─── Generic JSON helpers ─────────────────────────────────────────────────────

/// Serialize `value` as pretty JSON and atomically replace `path` with it.
pub fn write_json_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)
        .with_context(|| format!("Failed to create {}", parent.display()))?;
    let tmp = parent.join(format!(
        ".{}.tmp-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("data"),
        std::process::id()
    ));
    let json = serde_json::to_vec_pretty(value)?;
    std::fs::write(&tmp, json).with_context(|| format!("Failed to write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("Failed to replace {}", path.display()))?;
    Ok(())
}

/// Read JSON from `path`; `Ok(None)` when the file does not exist.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match std::fs::read(path) {
        Ok(bytes) => {
            Ok(Some(serde_json::from_slice(&bytes).with_context(|| {
                format!("Failed to parse {}", path.display())
            })?))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("Failed to read {}", path.display())),
    }
}

/// Current time as an RFC 3339 string (UTC).
pub fn now_rfc3339() -> String {
    let now = time::OffsetDateTime::now_utc();
    now.replace_nanosecond(0)
        .unwrap_or(now)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// A sortable, unique-enough id: `20261216T193012Z-1a2b3c`.
pub fn new_id() -> String {
    let now = time::OffsetDateTime::now_utc();
    let salt = (now.nanosecond() ^ std::process::id().rotate_left(16)) & 0x00ff_ffff;
    let stamp = now
        .format(time::macros::format_description!(
            "[year][month][day]T[hour][minute][second]Z"
        ))
        .unwrap_or_default();
    format!("{stamp}-{salt:06x}")
}

/// True when `id` is safe to use as a file name inside our directories.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

// ─── Run history ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Running,
    Success,
    Failed,
    Cancelled,
    /// The web server stopped while the run was in progress.
    Interrupted,
}

/// Outcome for one platform of a deploy.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlatformResult {
    pub platform: String,
    pub success: bool,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub build_number: String,
    #[serde(default)]
    pub destination: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub elapsed_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunMeta {
    pub id: String,
    /// `"web"` for runs started from the browser, `"cli"` for terminal runs.
    pub source: String,
    pub project_name: String,
    pub project_path: String,
    /// The shipper command, e.g. `["deploy", "ios", "--dry-run"]`.
    pub args: Vec<String>,
    pub status: RunStatus,
    pub started_at: String,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub results: Vec<PlatformResult>,
}

impl RunMeta {
    pub fn save(&self) -> Result<()> {
        write_json_atomic(&run_meta_path(&self.id), self)
    }

    pub fn load(id: &str) -> Result<Option<Self>> {
        if !is_valid_id(id) {
            return Ok(None);
        }
        read_json(&run_meta_path(id))
    }
}

/// List runs newest first. Unreadable files are skipped.
pub fn list_runs(limit: usize) -> Vec<RunMeta> {
    let Ok(entries) = std::fs::read_dir(history_dir()) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let id = name.strip_suffix(".json")?;
            (!id.ends_with(".results") && is_valid_id(id)).then(|| id.to_string())
        })
        .collect();
    // Ids start with a UTC timestamp, so lexical order is chronological.
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids.into_iter()
        .filter_map(|id| RunMeta::load(&id).ok().flatten())
        .take(limit)
        .collect()
}

/// Delete a finished run's files. Running runs are left alone.
pub fn delete_run(id: &str) -> Result<bool> {
    let Some(meta) = RunMeta::load(id)? else {
        return Ok(false);
    };
    if meta.status == RunStatus::Running {
        anyhow::bail!("run {id} is still running");
    }
    for p in [run_meta_path(id), run_log_path(id), run_results_path(id)] {
        std::fs::remove_file(p).ok();
    }
    Ok(true)
}

/// Record the per-platform results of a `shipper deploy` invocation.
///
/// When the deploy was launched by the web UI (`SHIPPER_RUN_ID` is set), the
/// results are handed to that run via `<id>.results.json` and the web server
/// merges them when the process exits. A deploy started from a terminal gets
/// its own `source: "cli"` history entry, so the web UI shows every deploy.
/// History is best-effort: failures here never fail the deploy.
pub fn record_deploy_results(
    project_name: &str,
    args: Vec<String>,
    started_at: &str,
    results: &[PlatformResult],
) {
    let outcome = (|| -> Result<()> {
        if let Some(run_id) = std::env::var(RUN_ID_ENV).ok().filter(|v| is_valid_id(v)) {
            return write_json_atomic(&run_results_path(&run_id), results);
        }
        let project_path = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let success = !results.is_empty() && results.iter().all(|r| r.success);
        let meta = RunMeta {
            id: new_id(),
            source: "cli".into(),
            project_name: project_name.to_string(),
            project_path,
            args,
            status: if success {
                RunStatus::Success
            } else {
                RunStatus::Failed
            },
            started_at: started_at.to_string(),
            finished_at: Some(now_rfc3339()),
            exit_code: Some(if success { 0 } else { 1 }),
            pid: Some(std::process::id()),
            results: results.to_vec(),
        };
        meta.save()
    })();
    if let Err(e) = outcome {
        tracing::debug!(error = %e, "could not record deploy history");
    }
}

// ─── Projects registry (web UI) ───────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub id: String,
    pub path: String,
    pub added_at: String,
}

pub fn load_projects() -> Result<Vec<Project>> {
    Ok(read_json(&projects_path())?.unwrap_or_default())
}

fn save_projects(projects: &[Project]) -> Result<()> {
    write_json_atomic(&projects_path(), projects)
}

/// Register `path` (canonicalized). Returns the existing entry if the
/// directory is already registered.
pub fn add_project(path: &Path) -> Result<Project> {
    let canonical = path
        .canonicalize()
        .with_context(|| format!("Directory not found: {}", path.display()))?;
    if !canonical.is_dir() {
        anyhow::bail!("Not a directory: {}", canonical.display());
    }
    let path_str = canonical.display().to_string();
    let mut projects = load_projects()?;
    if let Some(existing) = projects.iter().find(|p| p.path == path_str) {
        return Ok(existing.clone());
    }
    let project = Project {
        id: new_id(),
        path: path_str,
        added_at: now_rfc3339(),
    };
    projects.push(project.clone());
    save_projects(&projects)?;
    Ok(project)
}

/// Unregister a project. Files on disk are never touched.
pub fn remove_project(id: &str) -> Result<bool> {
    let mut projects = load_projects()?;
    let before = projects.len();
    projects.retain(|p| p.id != id);
    if projects.len() == before {
        return Ok(false);
    }
    save_projects(&projects)?;
    Ok(true)
}

pub fn find_project(id: &str) -> Result<Option<Project>> {
    Ok(load_projects()?.into_iter().find(|p| p.id == id))
}

#[cfg(test)]
pub(crate) mod test_support {
    /// Serializes tests that point `SHIPPER_HOME` at a temp dir: the env var
    /// is process-wide, and cargo runs tests on parallel threads.
    pub(crate) static HOME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    pub(crate) struct TempHome {
        pub dir: tempfile::TempDir,
        _guard: std::sync::MutexGuard<'static, ()>,
    }

    pub(crate) fn temp_home() -> TempHome {
        let guard = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("SHIPPER_HOME", dir.path());
        TempHome { dir, _guard: guard }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            std::env::remove_var("SHIPPER_HOME");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::temp_home;
    use super::*;

    #[test]
    fn ids_are_valid_and_sortable() {
        let a = new_id();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let b = new_id();
        assert!(is_valid_id(&a) && is_valid_id(&b));
        assert!(b > a);
        assert!(!is_valid_id("../etc/passwd"));
        assert!(!is_valid_id(""));
    }

    #[test]
    fn projects_add_is_idempotent_and_remove_works() {
        let home = temp_home();
        let proj = home.dir.path().join("app");
        std::fs::create_dir_all(&proj).unwrap();

        let a = add_project(&proj).unwrap();
        let b = add_project(&proj).unwrap();
        assert_eq!(a, b);
        assert_eq!(load_projects().unwrap().len(), 1);
        assert!(find_project(&a.id).unwrap().is_some());

        assert!(remove_project(&a.id).unwrap());
        assert!(!remove_project(&a.id).unwrap());
        assert!(load_projects().unwrap().is_empty());
        assert!(proj.exists(), "removing a project must not touch its files");
    }

    #[test]
    fn add_project_rejects_missing_dir() {
        let home = temp_home();
        assert!(add_project(&home.dir.path().join("nope")).is_err());
    }

    #[test]
    fn run_meta_round_trip_and_listing() {
        let _home = temp_home();
        let mut meta = RunMeta {
            id: "20260101T000000Z-000001".into(),
            source: "web".into(),
            project_name: "demo".into(),
            project_path: "/tmp/demo".into(),
            args: vec!["deploy".into(), "ios".into()],
            status: RunStatus::Running,
            started_at: now_rfc3339(),
            finished_at: None,
            exit_code: None,
            pid: None,
            results: vec![],
        };
        meta.save().unwrap();
        let mut newer = meta.clone();
        newer.id = "20260102T000000Z-000001".into();
        newer.status = RunStatus::Success;
        newer.save().unwrap();

        let runs = list_runs(10);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].id, newer.id, "newest first");

        assert!(delete_run(&meta.id).is_err(), "running runs are kept");
        meta.status = RunStatus::Failed;
        meta.save().unwrap();
        assert!(delete_run(&meta.id).unwrap());
        assert_eq!(list_runs(10).len(), 1);
    }

    #[test]
    fn cli_results_create_history_entry() {
        let _home = temp_home();
        std::env::remove_var(RUN_ID_ENV);
        let results = vec![PlatformResult {
            platform: "android".into(),
            success: true,
            version: "1.0.0".into(),
            build_number: "5".into(),
            destination: "Play Store (internal)".into(),
            error: None,
            elapsed_secs: 12,
        }];
        record_deploy_results(
            "demo",
            vec!["deploy".into(), "android".into()],
            &now_rfc3339(),
            &results,
        );
        let runs = list_runs(10);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].source, "cli");
        assert_eq!(runs[0].status, RunStatus::Success);
        assert_eq!(runs[0].results, results);
    }
}
