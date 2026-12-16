//! JSON API handlers for the web UI.

use axum::{
    body::Body,
    extract::{Path as UrlPath, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::runs::{self, ActiveRun, Progress};
use super::SharedState;
use crate::commands::{init, validate};
use crate::config::{self, ProjectConfig};
use crate::store::{self, Project, RunMeta, RunStatus};
use crate::utils::lock::DeployLock;

// ─── Errors ───────────────────────────────────────────────────────────────────

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
    pub fn bad(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        Self::bad(format!("{e:#}"))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

pub type ApiResult<T> = Result<Json<T>, ApiError>;

// ─── Info ─────────────────────────────────────────────────────────────────────

pub async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }))
}

pub async fn info(State(st): State<SharedState>) -> Json<Value> {
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "pid": std::process::id(),
        "started_at": st.started_at,
        "base_url": st.base_url,
        "shipper_home": config::shipper_home().display().to_string(),
        "global_config_path": config::global_config_path().display().to_string(),
        "service": super::service::read_state().is_some_and(|s| s.pid == std::process::id()),
    }))
}

// ─── Projects ─────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct VersionInfo {
    pub platform: String,
    pub version: Option<String>,
    pub build: Option<u32>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProjectSummary {
    pub id: String,
    pub path: String,
    pub exists: bool,
    pub has_config: bool,
    pub name: Option<String>,
    pub config_error: Option<String>,
    pub ios: bool,
    pub android: bool,
    pub is_expo: bool,
    pub versions: Vec<VersionInfo>,
    pub active_run: Option<String>,
    /// PID of a deploy holding the project lock (e.g. one started in a terminal).
    pub lock_pid: Option<u32>,
    pub lock_file_exists: bool,
    pub last_run: Option<RunMeta>,
}

fn find_project(id: &str) -> Result<Project, ApiError> {
    store::find_project(id)?.ok_or_else(|| ApiError::not_found("Project not found"))
}

fn load_config(path: &Path) -> Result<ProjectConfig, String> {
    config::load_project_config_at(path).map_err(|e| format!("{e:#}"))
}

fn summarize(st: &SharedState, p: &Project, runs: &[RunMeta]) -> ProjectSummary {
    let path = PathBuf::from(&p.path);
    let exists = path.is_dir();
    let has_config = path.join("shipper.toml").is_file();
    let parsed = if has_config {
        Some(load_config(&path))
    } else {
        None
    };
    let (cfg, config_error) = match parsed {
        Some(Ok(c)) => (Some(c), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };

    let mut versions = Vec::new();
    if let Some(cfg) = &cfg {
        for platform in ["ios", "android"] {
            let configured = match platform {
                "ios" => cfg.ios.is_some(),
                _ => cfg.android.is_some(),
            };
            if !configured {
                continue;
            }
            match crate::commands::deploy::read_current_version(&path, cfg, platform) {
                Ok(v) => versions.push(VersionInfo {
                    platform: platform.into(),
                    version: Some(v.version_name),
                    build: Some(v.build_number),
                    error: None,
                }),
                Err(e) => versions.push(VersionInfo {
                    platform: platform.into(),
                    version: None,
                    build: None,
                    error: Some(format!("{e:#}")),
                }),
            }
        }
    }

    let name = cfg.as_ref().map(|c| c.project.name.clone());
    let lock_pid = name.as_deref().and_then(DeployLock::holder);
    let lock_file_exists = name
        .as_deref()
        .is_some_and(|n| DeployLock::path_for(n).exists());

    ProjectSummary {
        id: p.id.clone(),
        path: p.path.clone(),
        exists,
        has_config,
        name,
        config_error,
        ios: cfg.as_ref().is_some_and(|c| c.ios.is_some()),
        android: cfg.as_ref().is_some_and(|c| c.android.is_some()),
        is_expo: crate::utils::version::is_expo_project_at(&path),
        versions,
        active_run: st.runs.active_for(&p.path).map(|r| r.id.clone()),
        lock_pid,
        lock_file_exists,
        last_run: runs.iter().find(|r| r.project_path == p.path).cloned(),
    }
}

pub async fn list_projects(State(st): State<SharedState>) -> ApiResult<Vec<ProjectSummary>> {
    let projects = store::load_projects()?;
    let runs = store::list_runs(500);
    Ok(Json(
        projects.iter().map(|p| summarize(&st, p, &runs)).collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct AddProjectBody {
    pub path: String,
}

pub async fn add_project(
    State(st): State<SharedState>,
    Json(body): Json<AddProjectBody>,
) -> ApiResult<ProjectSummary> {
    let raw = body.path.trim();
    if raw.is_empty() {
        return Err(ApiError::bad("Enter the project folder"));
    }
    let path = config::expand_path(raw);
    if !path.is_absolute() {
        return Err(ApiError::bad(
            "Use an absolute path (or one starting with ~/)",
        ));
    }
    let project = store::add_project(&path)?;
    Ok(Json(summarize(&st, &project, &store::list_runs(500))))
}

pub async fn remove_project(UrlPath(id): UrlPath<String>) -> ApiResult<Value> {
    if !store::remove_project(&id)? {
        return Err(ApiError::not_found("Project not found"));
    }
    Ok(Json(json!({ "removed": true })))
}

pub async fn get_project(
    State(st): State<SharedState>,
    UrlPath(id): UrlPath<String>,
) -> ApiResult<Value> {
    let p = find_project(&id)?;
    let path = PathBuf::from(&p.path);
    let summary = summarize(&st, &p, &store::list_runs(500));
    let config_text = std::fs::read_to_string(path.join("shipper.toml")).ok();
    let report = path.is_dir().then(|| validate::report(&path));
    Ok(Json(json!({
        "project": summary,
        "config_text": config_text,
        "validation": report,
    })))
}

pub async fn validate_project(UrlPath(id): UrlPath<String>) -> ApiResult<validate::Report> {
    let p = find_project(&id)?;
    Ok(Json(validate::report(Path::new(&p.path))))
}

pub async fn init_defaults(UrlPath(id): UrlPath<String>) -> ApiResult<init::Detected> {
    let p = find_project(&id)?;
    Ok(Json(init::detect(Path::new(&p.path))))
}

pub async fn init_apply(
    UrlPath(id): UrlPath<String>,
    Json(req): Json<init::InitRequest>,
) -> ApiResult<init::InitOutcome> {
    let p = find_project(&id)?;
    Ok(Json(init::apply(Path::new(&p.path), &req)?))
}

#[derive(Debug, Deserialize)]
pub struct TextBody {
    pub text: String,
}

pub async fn get_project_config(UrlPath(id): UrlPath<String>) -> ApiResult<Value> {
    let p = find_project(&id)?;
    let path = Path::new(&p.path).join("shipper.toml");
    let text = std::fs::read_to_string(&path).ok();
    Ok(Json(json!({
        "path": path.display().to_string(),
        "exists": text.is_some(),
        "text": text.unwrap_or_default(),
    })))
}

/// Write `text` to `path`, keeping the previous version as `<name>.bak`.
fn write_with_backup(path: &Path, text: &str) -> Result<Option<String>, ApiError> {
    let mut backup = None;
    if path.exists() {
        let bak = path.with_extension("toml.bak");
        std::fs::copy(path, &bak).map_err(|e| ApiError::internal(e.to_string()))?;
        backup = Some(bak.display().to_string());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ApiError::internal(e.to_string()))?;
    }
    std::fs::write(path, text).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(backup)
}

pub async fn put_project_config(
    UrlPath(id): UrlPath<String>,
    Json(body): Json<TextBody>,
) -> ApiResult<Value> {
    let p = find_project(&id)?;
    // Same parser + semantic checks as `deploy` — invalid text is never saved.
    config::parse_project_config(&body.text)?;
    let path = Path::new(&p.path).join("shipper.toml");
    let backup = write_with_backup(&path, &body.text)?;
    Ok(Json(json!({
        "saved": true,
        "backup": backup,
        "validation": validate::report(Path::new(&p.path)),
    })))
}

pub async fn get_global_config() -> ApiResult<Value> {
    let path = config::global_config_path();
    let text = std::fs::read_to_string(&path).ok();
    let error = config::load_global_config().err().map(|e| format!("{e:#}"));
    Ok(Json(json!({
        "path": path.display().to_string(),
        "exists": text.is_some(),
        "text": text.unwrap_or_default(),
        "error": error,
    })))
}

pub async fn put_global_config(Json(body): Json<TextBody>) -> ApiResult<Value> {
    config::parse_global_config(&body.text)?;
    let path = config::global_config_path();
    let backup = write_with_backup(&path, &body.text)?;
    Ok(Json(json!({ "saved": true, "backup": backup })))
}

// ─── Deploys ──────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct DeployBody {
    pub target: String,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub verbose: bool,
}

pub async fn start_deploy(
    State(st): State<SharedState>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<DeployBody>,
) -> ApiResult<RunMeta> {
    let p = find_project(&id)?;
    let cfg = load_config(Path::new(&p.path)).map_err(ApiError::bad)?;
    let ok = match body.target.as_str() {
        "ios" => cfg.ios.is_some(),
        "android" => cfg.android.is_some(),
        "all" => cfg.ios.is_some() || cfg.android.is_some(),
        _ => return Err(ApiError::bad("target must be ios, android or all")),
    };
    if !ok {
        return Err(ApiError::bad(format!(
            "shipper.toml has no [{}] section",
            body.target
        )));
    }
    if let Some(pid) = DeployLock::holder(&cfg.project.name) {
        return Err(ApiError::conflict(format!(
            "Another deploy of this project is running (PID {pid}), e.g. from a terminal"
        )));
    }

    let mut args = vec!["deploy".to_string(), body.target.clone()];
    if body.dry_run {
        args.push("--dry-run".into());
    }
    if body.verbose {
        args.push("--verbose".into());
    }
    let exe = super::current_exe()?;
    let meta = st
        .runs
        .start(&exe, &p.path, &cfg.project.name, args)
        .await
        .map_err(|e| ApiError::conflict(format!("{e:#}")))?;
    Ok(Json(meta))
}

pub async fn clear_lock(UrlPath(id): UrlPath<String>) -> ApiResult<Value> {
    let p = find_project(&id)?;
    let cfg = load_config(Path::new(&p.path)).map_err(ApiError::bad)?;
    let name = &cfg.project.name;
    if let Some(pid) = DeployLock::holder(name) {
        return Err(ApiError::conflict(format!(
            "The lock is held by a running process (PID {pid})"
        )));
    }
    let path = DeployLock::path_for(name);
    let removed = path.exists() && std::fs::remove_file(&path).is_ok();
    Ok(Json(json!({ "removed": removed })))
}

// ─── Runs ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct RunsQuery {
    pub limit: Option<usize>,
    pub project_id: Option<String>,
}

pub async fn list_runs(
    State(st): State<SharedState>,
    Query(q): Query<RunsQuery>,
) -> ApiResult<Vec<RunMeta>> {
    let limit = q.limit.unwrap_or(100).min(1000);
    let filter_path = match &q.project_id {
        Some(id) => Some(find_project(id)?.path),
        None => None,
    };
    let runs = store::list_runs(usize::MAX)
        .into_iter()
        .filter(|r| filter_path.as_ref().is_none_or(|p| &r.project_path == p))
        .take(limit)
        .map(|r| match st.runs.get(&r.id) {
            Some(active) => active.meta(),
            None => r,
        })
        .collect();
    Ok(Json(runs))
}

fn load_run(st: &SharedState, id: &str) -> Result<RunMeta, ApiError> {
    if let Some(active) = st.runs.get(id) {
        return Ok(active.meta());
    }
    RunMeta::load(id)?.ok_or_else(|| ApiError::not_found("Run not found"))
}

pub async fn get_run(
    State(st): State<SharedState>,
    UrlPath(id): UrlPath<String>,
) -> ApiResult<RunMeta> {
    Ok(Json(load_run(&st, &id)?))
}

pub async fn delete_run(
    State(st): State<SharedState>,
    UrlPath(id): UrlPath<String>,
) -> ApiResult<Value> {
    if st.runs.get(&id).is_some() {
        return Err(ApiError::conflict("The run is still active"));
    }
    if !store::delete_run(&id)? {
        return Err(ApiError::not_found("Run not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Debug, Deserialize)]
pub struct OffsetQuery {
    pub offset: Option<u64>,
}

pub async fn run_log(
    State(st): State<SharedState>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<OffsetQuery>,
) -> ApiResult<Value> {
    let meta = load_run(&st, &id)?;
    let (text, next) = runs::read_log_from(&id, q.offset.unwrap_or(0))?;
    Ok(Json(json!({
        "text": text,
        "next_offset": next,
        "finished": meta.status != RunStatus::Running,
        "run": meta,
    })))
}

struct StreamState {
    id: String,
    offset: u64,
    run: Option<std::sync::Arc<ActiveRun>>,
    rx: Option<tokio::sync::watch::Receiver<Progress>>,
    done: bool,
}

fn ndjson(v: Value) -> String {
    let mut s = v.to_string();
    s.push('\n');
    s
}

/// Follow a run's log as newline-delimited JSON:
/// `{"t":"log","d":"...","o":<offset>}` chunks, `{"t":"ping"}` keep-alives
/// and a final `{"t":"end","run":{...}}`.
pub async fn run_stream(
    State(st): State<SharedState>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<OffsetQuery>,
) -> Result<Response, ApiError> {
    load_run(&st, &id)?;
    let run = st.runs.get(&id);
    let state = StreamState {
        rx: run.as_ref().map(|r| r.subscribe()),
        run,
        id,
        offset: q.offset.unwrap_or(0),
        done: false,
    };

    let stream = futures_util::stream::unfold(state, |mut s| async move {
        if s.done {
            return None;
        }
        loop {
            // Mark the current progress as seen *before* reading, so an
            // append that races with the read still wakes `changed()`.
            let finished = match s.rx.as_mut() {
                Some(rx) => rx.borrow_and_update().finished,
                None => true,
            };
            let (text, next) = match runs::read_log_from(&s.id, s.offset) {
                Ok(v) => v,
                Err(_) => (String::new(), s.offset),
            };
            if !text.is_empty() {
                s.offset = next;
                let line = ndjson(json!({ "t": "log", "d": text, "o": next }));
                return Some((Ok::<_, Infallible>(line), s));
            }
            if finished {
                s.done = true;
                let meta = s
                    .run
                    .as_ref()
                    .map(|r| r.meta())
                    .or_else(|| RunMeta::load(&s.id).ok().flatten());
                return Some((Ok(ndjson(json!({ "t": "end", "run": meta }))), s));
            }
            let rx = s.rx.as_mut().expect("rx exists while not finished");
            match tokio::time::timeout(Duration::from_secs(15), rx.changed()).await {
                Ok(Ok(())) => continue,
                Ok(Err(_)) => {
                    s.rx = None;
                    continue;
                }
                Err(_) => return Some((Ok(ndjson(json!({ "t": "ping" }))), s)),
            }
        }
    });

    Response::builder()
        .header(header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Accel-Buffering", "no")
        .body(Body::from_stream(stream))
        .map_err(|e| ApiError::internal(e.to_string()))
}

pub async fn run_input(
    State(st): State<SharedState>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<TextBody>,
) -> ApiResult<Value> {
    st.runs.send_input(&id, &body.text).await?;
    Ok(Json(json!({ "sent": true })))
}

pub async fn run_cancel(
    State(st): State<SharedState>,
    UrlPath(id): UrlPath<String>,
) -> ApiResult<Value> {
    st.runs.cancel(&id).await?;
    Ok(Json(json!({ "cancelling": true })))
}

// ─── Notifications ────────────────────────────────────────────────────────────

pub async fn notify_test() -> ApiResult<Value> {
    let global = config::load_global_config()?;
    let tg = global
        .notifications
        .as_ref()
        .and_then(|n| n.telegram.as_ref())
        .ok_or_else(|| {
            ApiError::bad("No [notifications.telegram] section in ~/.shipper/config.toml")
        })?;
    crate::utils::notifier::send_test(tg, "shipper")
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    Ok(Json(json!({ "sent": true })))
}

// ─── Folder picker ────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct FsQuery {
    pub path: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

/// List sub-folders of a directory so the UI can offer a folder picker when
/// adding a project. Only directory names are returned, never file contents.
pub async fn fs_list(Query(q): Query<FsQuery>) -> ApiResult<Value> {
    let dir = match q.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => config::expand_path(p),
        None => dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
    };
    let dir = dir
        .canonicalize()
        .map_err(|_| ApiError::not_found(format!("Folder not found: {}", dir.display())))?;
    let rd = std::fs::read_dir(&dir).map_err(|e| ApiError::bad(e.to_string()))?;
    let mut entries: Vec<Value> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if !q.hidden && name.starts_with('.') {
                return None;
            }
            let p = e.path();
            Some(json!({
                "name": name,
                "path": p.display().to_string(),
                "has_shipper_toml": p.join("shipper.toml").is_file(),
                "is_app": p.join("app.json").is_file()
                    || p.join("ios").is_dir()
                    || p.join("android").is_dir(),
            }))
        })
        .collect();
    entries.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .cmp(&b["name"].as_str().unwrap_or("").to_lowercase())
    });
    Ok(Json(json!({
        "path": dir.display().to_string(),
        "parent": dir.parent().map(|p| p.display().to_string()),
        "has_shipper_toml": dir.join("shipper.toml").is_file(),
        "entries": entries,
    })))
}
