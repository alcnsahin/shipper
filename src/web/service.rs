//! `shipper service ...` — run the web UI in the background.
//!
//! * `start` / `stop` / `restart` / `status` manage a detached
//!   `shipper web --background` process whose state is kept in
//!   `~/.shipper/web/service.json` and output in `~/.shipper/web/server.log`.
//! * `install` / `uninstall` register it as a login service (launchd on
//!   macOS, a systemd user unit on Linux) so it starts automatically.

use anyhow::{Context, Result};
use console::style;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

use crate::store;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceState {
    pub pid: u32,
    pub host: String,
    pub port: u16,
    pub started_at: String,
}

pub fn state_path() -> PathBuf {
    store::web_dir().join("service.json")
}

pub fn log_path() -> PathBuf {
    store::web_dir().join("server.log")
}

pub fn write_state(state: &ServiceState) -> Result<()> {
    store::write_json_atomic(&state_path(), state)
}

pub fn read_state() -> Option<ServiceState> {
    store::read_json(&state_path()).ok().flatten()
}

/// Remove the state file if it still describes process `pid`.
pub fn clear_state_if_owned(pid: u32) {
    if read_state().is_some_and(|s| s.pid == pid) {
        std::fs::remove_file(state_path()).ok();
    }
}

/// The background service, if its process is alive.
pub fn running() -> Option<ServiceState> {
    let state = read_state()?;
    if crate::utils::lock::is_process_alive(state.pid) {
        Some(state)
    } else {
        std::fs::remove_file(state_path()).ok();
        None
    }
}

fn health_url(host: &str, port: u16) -> String {
    let host = match host {
        "0.0.0.0" | "::" | "[::]" => "127.0.0.1".to_string(),
        h if h.contains(':') && !h.starts_with('[') => format!("[{h}]"),
        h => h.to_string(),
    };
    format!("http://{host}:{port}/api/health")
}

async fn is_healthy(host: &str, port: u16) -> bool {
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .no_proxy()
        .build()
    else {
        return false;
    };
    client
        .get(health_url(host, port))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

fn print_url(state: &ServiceState) -> Result<()> {
    let token = super::auth::load_or_create_token()?;
    println!(
        "    {}",
        style(super::ui_url(&state.host, state.port, &token)).cyan()
    );
    Ok(())
}

pub async fn start(host: &str, port: u16, open: bool) -> Result<()> {
    if let Some(state) = running() {
        println!(
            "  {} Shipper web UI is already running (PID {}):",
            style("✓").green().bold(),
            state.pid
        );
        print_url(&state)?;
        return Ok(());
    }

    std::fs::create_dir_all(store::web_dir())?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
        .with_context(|| format!("Failed to open {}", log_path().display()))?;
    let log_err = log.try_clone()?;

    let exe = super::current_exe()?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.args([
        "web",
        "--host",
        host,
        "--port",
        &port.to_string(),
        "--no-open",
        "--background",
    ])
    .stdin(std::process::Stdio::null())
    .stdout(log)
    .stderr(log_err);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Detach from the terminal's process group.
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    let child = cmd
        .spawn()
        .with_context(|| format!("Failed to start {}", exe.display()))?;
    let pid = child.id();
    drop(child);

    // Wait until it answers (or dies).
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if !crate::utils::lock::is_process_alive(pid) {
            anyhow::bail!(
                "The web service exited right away. See {} for details.",
                log_path().display()
            );
        }
        if is_healthy(host, port).await {
            let state = read_state().unwrap_or(ServiceState {
                pid,
                host: host.to_string(),
                port,
                started_at: store::now_rfc3339(),
            });
            println!(
                "  {} Shipper web UI started in the background (PID {}):",
                style("✓").green().bold(),
                state.pid
            );
            print_url(&state)?;
            println!();
            println!("  Logs: {}", log_path().display());
            println!("  Stop: shipper service stop");
            if open {
                let token = super::auth::load_or_create_token()?;
                super::open_in_browser(&super::ui_url(host, port, &token));
            }
            return Ok(());
        }
    }
    anyhow::bail!(
        "The web service did not answer within 10 seconds. See {}",
        log_path().display()
    )
}

pub async fn stop() -> Result<()> {
    let Some(state) = running() else {
        println!("  {} Shipper web UI is not running.", style("-").dim());
        return Ok(());
    };
    terminate(state.pid);
    for _ in 0..100 {
        if !crate::utils::lock::is_process_alive(state.pid) {
            clear_state_if_owned(state.pid);
            println!(
                "  {} Stopped the web UI (PID {}).",
                style("✓").green().bold(),
                state.pid
            );
            if autostart_installed() {
                println!(
                    "  {} It is installed as a login service and will start again at next login \
                     (`shipper service uninstall` removes that).",
                    style("i").dim()
                );
            }
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    anyhow::bail!(
        "The web UI (PID {}) did not stop within 20 seconds",
        state.pid
    )
}

fn terminate(pid: u32) {
    #[cfg(unix)]
    let _ = std::process::Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status();
    #[cfg(windows)]
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .status();
}

pub async fn status() -> Result<()> {
    match running() {
        Some(state) => {
            let healthy = is_healthy(&state.host, state.port).await;
            println!(
                "  {} Shipper web UI is running (PID {}, since {}){}:",
                style("✓").green().bold(),
                state.pid,
                state.started_at,
                if healthy { "" } else { " but does not answer" }
            );
            print_url(&state)?;
        }
        None => println!("  {} Shipper web UI is not running.", style("-").dim()),
    }
    println!("  Logs: {}", log_path().display());
    if let Some(path) = autostart_file() {
        println!(
            "  Login service: {}",
            if path.exists() {
                format!("installed ({})", path.display())
            } else {
                "not installed (`shipper service install`)".to_string()
            }
        );
    }
    Ok(())
}

/// `shipper web --new-token`.
pub fn rotate_token_cli() -> Result<()> {
    super::auth::rotate_token()?;
    println!(
        "  {} Created a new web access token; open the new URL in your browser.",
        style("✓").green().bold()
    );
    Ok(())
}

// ─── Login service (autostart) ────────────────────────────────────────────────

const LAUNCHD_LABEL: &str = "dev.shipper.web";
const SYSTEMD_UNIT: &str = "shipper-web.service";

fn autostart_file() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    if cfg!(target_os = "macos") {
        Some(
            home.join("Library/LaunchAgents")
                .join(format!("{LAUNCHD_LABEL}.plist")),
        )
    } else if cfg!(target_os = "linux") {
        Some(home.join(".config/systemd/user").join(SYSTEMD_UNIT))
    } else {
        None
    }
}

fn autostart_installed() -> bool {
    autostart_file().is_some_and(|p| p.exists())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn launchd_plist(exe: &str, host: &str, port: u16, path_env: &str, log: &str) -> String {
    let args = [
        exe,
        "web",
        "--host",
        host,
        "--port",
        &port.to_string(),
        "--no-open",
        "--background",
    ]
    .iter()
    .map(|a| format!("    <string>{}</string>", xml_escape(a)))
    .collect::<Vec<_>>()
    .join("\n");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
{args}
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>{path}</string>
  </dict>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
        label = LAUNCHD_LABEL,
        args = args,
        path = xml_escape(path_env),
        log = xml_escape(log),
    )
}

fn systemd_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn systemd_unit(exe: &str, host: &str, port: u16, path_env: &str) -> String {
    format!(
        "[Unit]\nDescription=Shipper web UI\nAfter=network.target\n\n[Service]\nExecStart={exe} web --host {host} --port {port} --no-open --background\nRestart=on-failure\nEnvironment={env}\n\n[Install]\nWantedBy=default.target\n",
        exe = systemd_quote(exe),
        host = systemd_quote(host),
        port = port,
        env = systemd_quote(&format!("PATH={path_env}")),
    )
}

fn run_quiet(cmd: &str, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new(cmd)
        .args(args)
        .status()
        .with_context(|| format!("Failed to run {cmd}"))?;
    if !status.success() {
        anyhow::bail!("`{} {}` failed", cmd, args.join(" "));
    }
    Ok(())
}

pub async fn install(host: &str, port: u16) -> Result<()> {
    let file = autostart_file()
        .context("Automatic start is supported on macOS (launchd) and Linux (systemd) only")?;
    // A manually started instance would hold the port.
    if running().is_some() {
        stop().await?;
    }
    let exe = super::current_exe()?.display().to_string();
    // Login services start with a minimal PATH; keep the current one so
    // xcodebuild, node, java and friends are found.
    let path_env = std::env::var("PATH").unwrap_or_default();
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir_all(store::web_dir())?;

    if cfg!(target_os = "macos") {
        let plist = launchd_plist(
            &exe,
            host,
            port,
            &path_env,
            &log_path().display().to_string(),
        );
        std::fs::write(&file, plist)?;
        let path = file.display().to_string();
        let _ = std::process::Command::new("launchctl")
            .args(["unload", &path])
            .stderr(std::process::Stdio::null())
            .status();
        run_quiet("launchctl", &["load", "-w", &path])?;
    } else {
        std::fs::write(&file, systemd_unit(&exe, host, port, &path_env))?;
        run_quiet("systemctl", &["--user", "daemon-reload"])?;
        run_quiet("systemctl", &["--user", "enable", "--now", SYSTEMD_UNIT])?;
    }
    println!(
        "  {} Installed the login service: {}",
        style("✓").green().bold(),
        file.display()
    );
    println!("  The web UI now starts automatically when you log in.");

    // Give it a moment, then show the URL.
    for _ in 0..25 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Some(state) = running() {
            if is_healthy(&state.host, state.port).await {
                print_url(&state)?;
                break;
            }
        }
    }
    Ok(())
}

pub async fn uninstall() -> Result<()> {
    let file = autostart_file()
        .context("Automatic start is supported on macOS (launchd) and Linux (systemd) only")?;
    if !file.exists() {
        println!("  {} The login service is not installed.", style("-").dim());
        return Ok(());
    }
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("launchctl")
            .args(["unload", "-w", &file.display().to_string()])
            .status();
    } else {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "disable", "--now", SYSTEMD_UNIT])
            .status();
    }
    std::fs::remove_file(&file)?;
    if !cfg!(target_os = "macos") {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .status();
    }
    if let Some(state) = running() {
        terminate(state.pid);
    }
    println!(
        "  {} Removed the login service ({}).",
        style("✓").green().bold(),
        file.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_escapes_values() {
        let p = launchd_plist(
            "/a&b/shipper",
            "127.0.0.1",
            7878,
            "/usr/bin:/bin",
            "/tmp/log",
        );
        assert!(p.contains("<string>/a&amp;b/shipper</string>"));
        assert!(p.contains("<string>7878</string>"));
        assert!(p.contains("<string>--background</string>"));
    }

    #[test]
    fn systemd_unit_quotes_paths() {
        let u = systemd_unit("/home/x y/shipper", "127.0.0.1", 1, "/usr/bin");
        assert!(u.contains("ExecStart=\"/home/x y/shipper\" web --host \"127.0.0.1\" --port 1"));
        assert!(u.contains("Environment=\"PATH=/usr/bin\""));
    }

    #[test]
    fn health_url_for_wildcard_host() {
        assert_eq!(health_url("0.0.0.0", 9), "http://127.0.0.1:9/api/health");
    }
}
