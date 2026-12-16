//! `shipper web` — a local web UI with the same capabilities as the CLI.
//!
//! The server is embedded in the shipper binary (no Node, no database). It
//! binds to `127.0.0.1` by default and every API call needs the access token
//! stored in `~/.shipper/web/token`. Deploys run as child `shipper deploy`
//! processes, so the web UI and the terminal share exactly the same code
//! path, lock files and history.

mod api;
mod assets;
mod auth;
mod doctor;
mod keys;
pub mod runs;
pub mod service;

use anyhow::{Context, Result};
use axum::{
    extract::DefaultBodyLimit,
    http::{header, HeaderValue},
    middleware,
    routing::{delete, get, post},
    Router,
};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;

pub const DEFAULT_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 7878;

#[derive(Debug, Clone)]
pub struct ServeOptions {
    pub host: String,
    pub port: u16,
    /// Open the UI in the default browser once the server is listening.
    pub open: bool,
    /// Running as the background service (`shipper service start`).
    pub background: bool,
}

pub struct AppState {
    pub token: String,
    pub runs: Arc<runs::RunManager>,
    pub started_at: String,
    pub base_url: String,
}

pub type SharedState = Arc<AppState>;

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host
            .trim_matches(|c| c == '[' || c == ']')
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// URL clients should open (with the token in the fragment, which browsers
/// never send to the server or put in Referer headers).
pub fn ui_url(host: &str, port: u16, token: &str) -> String {
    let display_host = match host {
        "0.0.0.0" | "::" | "[::]" => "127.0.0.1".to_string(),
        h if h.contains(':') && !h.starts_with('[') => format!("[{h}]"),
        h => h.to_string(),
    };
    format!("http://{display_host}:{port}/#token={token}")
}

pub async fn serve(opts: ServeOptions) -> Result<()> {
    let token = auth::load_or_create_token()?;
    runs::sweep_interrupted_runs();

    if !is_loopback(&opts.host) {
        eprintln!(
            "  ! Listening on {} — the UI is reachable from other machines on your network.\n    \
             Every request still needs the access token, but traffic is plain HTTP.",
            opts.host
        );
    }

    let bind_host = opts.host.trim_matches(|c| c == '[' || c == ']').to_string();
    let listener = tokio::net::TcpListener::bind((bind_host.as_str(), opts.port))
        .await
        .with_context(|| {
            format!(
                "Could not listen on {}:{} — is another shipper web already running? \
                 Try `shipper service status` or pass --port",
                opts.host, opts.port
            )
        })?;
    let port = listener.local_addr()?.port();
    let url = ui_url(&opts.host, port, &token);

    let state: SharedState = Arc::new(AppState {
        token: token.clone(),
        runs: Arc::new(runs::RunManager::default()),
        started_at: crate::store::now_rfc3339(),
        base_url: url.split('#').next().unwrap_or_default().to_string(),
    });

    if opts.background {
        service::write_state(&service::ServiceState {
            pid: std::process::id(),
            host: opts.host.clone(),
            port,
            started_at: state.started_at.clone(),
        })?;
    }

    println!("  Shipper web UI is running:");
    println!();
    println!("    {url}");
    println!();
    println!("  Press Ctrl+C to stop.");

    if opts.open {
        open_in_browser(&url);
    }

    let app = router(state.clone());
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(opts.background))
        .await
        .context("web server failed")?;

    state.runs.shutdown().await;
    if opts.background {
        service::clear_state_if_owned(std::process::id());
    }
    println!("  Shipper web UI stopped.");
    Ok(())
}

pub fn router(state: SharedState) -> Router {
    let api = Router::new()
        .route("/info", get(api::info))
        .route("/projects", get(api::list_projects).post(api::add_project))
        .route(
            "/projects/{id}",
            get(api::get_project).delete(api::remove_project),
        )
        .route("/projects/{id}/validate", get(api::validate_project))
        .route(
            "/projects/{id}/init",
            get(api::init_defaults).post(api::init_apply),
        )
        .route(
            "/projects/{id}/config",
            get(api::get_project_config).put(api::put_project_config),
        )
        .route("/projects/{id}/deploy", post(api::start_deploy))
        .route("/projects/{id}/lock", delete(api::clear_lock))
        .route("/runs", get(api::list_runs))
        .route("/runs/{id}", get(api::get_run).delete(api::delete_run))
        .route("/runs/{id}/log", get(api::run_log))
        .route("/runs/{id}/stream", get(api::run_stream))
        .route("/runs/{id}/input", post(api::run_input))
        .route("/runs/{id}/cancel", post(api::run_cancel))
        .route(
            "/global-config",
            get(api::get_global_config).put(api::put_global_config),
        )
        .route("/keys", get(keys::list))
        .route("/keys/upload", post(keys::upload))
        .route("/keys/fix-permissions", post(keys::fix_permissions))
        .route("/notify/test", post(api::notify_test))
        .route("/doctor", get(doctor::doctor))
        .route("/fs/list", get(api::fs_list))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_token,
        ));

    Router::new()
        .route("/", get(assets::index))
        .route("/app.js", get(assets::js))
        .route("/app.css", get(assets::css))
        .route("/favicon.svg", get(assets::favicon))
        .route("/api/health", get(api::health))
        .nest("/api", api)
        .layer(DefaultBodyLimit::max(keys::MAX_UPLOAD_BYTES))
        .layer(middleware::map_response(security_headers))
        .with_state(state)
}

async fn security_headers(mut res: axum::response::Response) -> axum::response::Response {
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; \
             connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

async fn shutdown_signal(background: bool) {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };

    #[cfg(unix)]
    let term = async {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        // The background service ignores SIGHUP so closing the terminal that
        // started it does not take it down.
        let mut hup = signal(SignalKind::hangup()).expect("SIGHUP handler");
        loop {
            tokio::select! {
                _ = term.recv() => break,
                _ = hup.recv() => {
                    if !background {
                        break;
                    }
                }
            }
        }
    };
    #[cfg(not(unix))]
    let term = {
        let _ = background;
        std::future::pending::<()>()
    };

    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
}

/// Best-effort "open this URL in the default browser".
pub fn open_in_browser(url: &str) {
    let (cmd, args): (&str, Vec<&str>) = if cfg!(target_os = "macos") {
        ("open", vec![url])
    } else if cfg!(windows) {
        ("cmd", vec!["/C", "start", "", url])
    } else {
        ("xdg-open", vec![url])
    };
    let _ = std::process::Command::new(cmd)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// `shipper doctor`.
pub async fn doctor_cli() -> Result<()> {
    doctor::run_cli().await
}

/// Path of the running shipper executable (used to spawn child deploys and
/// the background service).
/// The `shipper` binary used for deploys started from the web UI.
///
/// When the binary is upgraded while the server runs, Linux reports the old
/// path with a ` (deleted)` suffix; the new binary at the same path is used.
pub fn current_exe() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("Cannot determine the shipper executable path")?;
    Ok(strip_deleted_suffix(exe))
}

fn strip_deleted_suffix(exe: PathBuf) -> PathBuf {
    let text = exe.to_string_lossy();
    match text.strip_suffix(" (deleted)") {
        Some(original) if !exe.exists() => PathBuf::from(original),
        _ => exe,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaced_binary_path_is_resolved() {
        let p = strip_deleted_suffix(PathBuf::from("/nonexistent/bin/shipper (deleted)"));
        assert_eq!(p, PathBuf::from("/nonexistent/bin/shipper"));
        let p = strip_deleted_suffix(PathBuf::from("/usr/bin/shipper"));
        assert_eq!(p, PathBuf::from("/usr/bin/shipper"));
    }

    #[test]
    fn loopback_detection() {
        assert!(is_loopback("127.0.0.1"));
        assert!(is_loopback("localhost"));
        assert!(is_loopback("::1"));
        assert!(is_loopback("[::1]"));
        assert!(!is_loopback("0.0.0.0"));
        assert!(!is_loopback("192.168.1.5"));
    }

    #[test]
    fn ui_url_puts_token_in_fragment() {
        assert_eq!(
            ui_url("127.0.0.1", 7878, "abc"),
            "http://127.0.0.1:7878/#token=abc"
        );
        assert_eq!(ui_url("0.0.0.0", 1, "t"), "http://127.0.0.1:1/#token=t");
        assert_eq!(ui_url("::1", 1, "t"), "http://[::1]:1/#token=t");
    }
}
