//! Deploys started from the web UI.
//!
//! Each run is a child `shipper deploy ...` process (the same binary), started
//! in the project directory with `SHIPPER_RUN_ID` set. Its stdout and stderr
//! are appended to `~/.shipper/history/<id>.log`; the UI follows the log via
//! a streaming endpoint and can answer interactive prompts (keystore
//! password, "upload existing artifact?" ...) through the child's stdin.

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{ChildStdin, Command};
use tokio::sync::watch;

use crate::store::{self, PlatformResult, RunMeta, RunStatus};

/// Why a run is being stopped (decides the final status).
const STOP_NONE: u8 = 0;
const STOP_CANCELLED: u8 = 1;
const STOP_INTERRUPTED: u8 = 2;

/// Progress of a live run: bytes written to the log and whether it ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub log_len: u64,
    pub finished: bool,
}

pub struct ActiveRun {
    pub id: String,
    pub project_path: String,
    meta: Mutex<RunMeta>,
    stdin: tokio::sync::Mutex<Option<ChildStdin>>,
    log: tokio::sync::Mutex<tokio::fs::File>,
    progress: watch::Sender<Progress>,
    stop: AtomicU8,
}

impl ActiveRun {
    pub fn meta(&self) -> RunMeta {
        self.meta.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Progress> {
        self.progress.subscribe()
    }

    async fn append(&self, bytes: &[u8]) {
        let mut file = self.log.lock().await;
        if file.write_all(bytes).await.is_ok() {
            let _ = file.flush().await;
            self.progress
                .send_modify(|p| p.log_len += bytes.len() as u64);
        }
    }
}

#[derive(Default)]
pub struct RunManager {
    active: Mutex<HashMap<String, Arc<ActiveRun>>>,
    /// Project paths whose run is being started (check-and-reserve, so two
    /// quick clicks cannot start two deploys of the same project).
    starting: Mutex<std::collections::HashSet<String>>,
}

/// Releases a `starting` reservation when the start attempt ends.
struct Reservation<'a> {
    manager: &'a RunManager,
    path: String,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.manager
            .starting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.path);
    }
}

impl RunManager {
    pub fn get(&self, id: &str) -> Option<Arc<ActiveRun>> {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    /// The active run for a project directory, if any.
    pub fn active_for(&self, project_path: &str) -> Option<Arc<ActiveRun>> {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .find(|r| r.project_path == project_path)
            .cloned()
    }

    fn remove(&self, id: &str) {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
    }

    /// Start `shipper <args>` in `project_path`.
    pub async fn start(
        self: &Arc<Self>,
        exe: &Path,
        project_path: &str,
        project_name: &str,
        args: Vec<String>,
    ) -> Result<RunMeta> {
        let _reservation = {
            let mut starting = self.starting.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(run) = self.active_for(project_path) {
                anyhow::bail!(
                    "A deploy is already running for this project (run {})",
                    run.id
                );
            }
            if !starting.insert(project_path.to_string()) {
                anyhow::bail!("A deploy of this project is just starting");
            }
            Reservation {
                manager: self,
                path: project_path.to_string(),
            }
        };

        let id = store::new_id();
        std::fs::create_dir_all(store::history_dir())?;
        let log_path = store::run_log_path(&id);
        let mut log_file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .await
            .with_context(|| format!("Failed to create {}", log_path.display()))?;
        let header = format!("$ shipper {}\n", args.join(" "));
        log_file.write_all(header.as_bytes()).await?;

        let mut cmd = Command::new(exe);
        cmd.args(&args)
            .current_dir(project_path)
            .env(store::RUN_ID_ENV, &id)
            // Keep colours although stdout is a pipe; the UI renders ANSI.
            .env("CLICOLOR_FORCE", "1")
            .env_remove("NO_COLOR")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(false);
        // Own process group, so cancelling also stops xcodebuild / gradle.
        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to start {}", exe.display()))?;

        let meta = RunMeta {
            id: id.clone(),
            source: "web".into(),
            project_name: project_name.to_string(),
            project_path: project_path.to_string(),
            args,
            status: RunStatus::Running,
            started_at: store::now_rfc3339(),
            finished_at: None,
            exit_code: None,
            pid: child.id(),
            results: Vec::new(),
        };
        meta.save()?;

        let (progress, _) = watch::channel(Progress {
            log_len: header.len() as u64,
            finished: false,
        });
        let run = Arc::new(ActiveRun {
            id: id.clone(),
            project_path: project_path.to_string(),
            meta: Mutex::new(meta.clone()),
            stdin: tokio::sync::Mutex::new(child.stdin.take()),
            log: tokio::sync::Mutex::new(log_file),
            progress,
            stop: AtomicU8::new(STOP_NONE),
        });
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone(), run.clone());

        let out = child.stdout.take();
        let err = child.stderr.take();
        let manager = Arc::clone(self);
        tokio::spawn(async move {
            // Read both pipes while the child runs (futures are lazy, so they
            // must be polled together with `wait`, or output would only appear
            // at exit and a chatty child could block on a full pipe).
            let (_, _, status) =
                tokio::join!(pump(out, run.clone()), pump(err, run.clone()), child.wait());
            finalize(&run, status.ok().and_then(|s| s.code())).await;
            manager.remove(&run.id);
        });

        Ok(meta)
    }

    /// Write one line to the run's stdin (answers an interactive prompt).
    pub async fn send_input(&self, id: &str, text: &str) -> Result<()> {
        let run = self.get(id).context("This run is not active")?;
        let mut guard = run.stdin.lock().await;
        let stdin = guard.as_mut().context("This run does not accept input")?;
        let mut line = text.replace(['\r', '\n'], "");
        line.push('\n');
        stdin.write_all(line.as_bytes()).await?;
        stdin.flush().await?;
        // The answer itself is never written to the log (it may be a password).
        run.append("\u{21b5}\n".as_bytes()).await;
        Ok(())
    }

    pub async fn cancel(&self, id: &str) -> Result<()> {
        let run = self.get(id).context("This run is not active")?;
        stop_run(&run, STOP_CANCELLED).await;
        Ok(())
    }

    /// Stop every active run (server shutdown) and wait for them to finish.
    pub async fn shutdown(&self) {
        let runs: Vec<Arc<ActiveRun>> = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        for run in &runs {
            stop_run(run, STOP_INTERRUPTED).await;
        }
        for run in runs {
            let mut rx = run.subscribe();
            let _ =
                tokio::time::timeout(Duration::from_secs(15), rx.wait_for(|p| p.finished)).await;
        }
    }
}

async fn pump<R: AsyncRead + Unpin>(reader: Option<R>, run: Arc<ActiveRun>) {
    let Some(mut reader) = reader else { return };
    let mut buf = vec![0u8; 8192];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => run.append(&buf[..n]).await,
        }
    }
}

async fn stop_run(run: &Arc<ActiveRun>, reason: u8) {
    let _ = run
        .stop
        .compare_exchange(STOP_NONE, reason, Ordering::SeqCst, Ordering::SeqCst);
    let Some(pid) = run.meta().pid else { return };
    run.append(b"\n--- stopping ---\n").await;
    // Close stdin so a process blocked on a prompt notices.
    run.stdin.lock().await.take();
    signal_group(pid, false);

    // Escalate if it is still alive after a grace period.
    let run = run.clone();
    tokio::spawn(async move {
        let mut rx = run.subscribe();
        if tokio::time::timeout(Duration::from_secs(10), rx.wait_for(|p| p.finished))
            .await
            .is_err()
        {
            signal_group(pid, true);
        }
    });
}

/// Send SIGTERM (or SIGKILL) to the child's process group.
fn signal_group(pid: u32, force: bool) {
    #[cfg(unix)]
    {
        let sig = if force { "-KILL" } else { "-TERM" };
        let _ = std::process::Command::new("kill")
            .args([sig, "--", &format!("-{pid}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = force;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

async fn finalize(run: &Arc<ActiveRun>, exit_code: Option<i32>) {
    let results: Vec<PlatformResult> = store::read_json(&store::run_results_path(&run.id))
        .ok()
        .flatten()
        .unwrap_or_default();
    std::fs::remove_file(store::run_results_path(&run.id)).ok();

    let status = match run.stop.load(Ordering::SeqCst) {
        STOP_CANCELLED => RunStatus::Cancelled,
        STOP_INTERRUPTED => RunStatus::Interrupted,
        _ if exit_code == Some(0) => RunStatus::Success,
        _ => RunStatus::Failed,
    };
    let footer = match status {
        RunStatus::Success => "\n--- finished successfully ---\n".to_string(),
        RunStatus::Cancelled => "\n--- cancelled ---\n".to_string(),
        RunStatus::Interrupted => "\n--- interrupted (web server stopped) ---\n".to_string(),
        _ => format!(
            "\n--- failed (exit code {}) ---\n",
            exit_code.map_or("?".into(), |c| c.to_string())
        ),
    };
    run.append(footer.as_bytes()).await;

    let meta = {
        let mut meta = run.meta.lock().unwrap_or_else(|e| e.into_inner());
        meta.status = status;
        meta.exit_code = exit_code;
        meta.finished_at = Some(store::now_rfc3339());
        meta.results = results;
        meta.clone()
    };
    if let Some(pid) = meta.pid {
        crate::utils::lock::DeployLock::release_stale(&meta.project_name, pid);
    }
    if let Err(e) = meta.save() {
        tracing::warn!(error = %e, run = %run.id, "could not save run");
    }
    run.progress.send_modify(|p| p.finished = true);
}

/// On startup: web runs left as "running" by a server that died are marked
/// interrupted (their process is gone or no longer ours to follow).
pub fn sweep_interrupted_runs() {
    for mut meta in store::list_runs(usize::MAX) {
        if meta.status != RunStatus::Running {
            continue;
        }
        let alive = meta.pid.is_some_and(crate::utils::lock::is_process_alive);
        if meta.source == "web" || !alive {
            if alive {
                if let Some(pid) = meta.pid {
                    signal_group(pid, false);
                }
            }
            meta.status = RunStatus::Interrupted;
            meta.finished_at = Some(store::now_rfc3339());
            let _ = meta.save();
        }
    }
}

/// Read the log of run `id` from byte `offset`. Returns text and new offset;
/// stops before an incomplete UTF-8 sequence at the end.
pub fn read_log_from(id: &str, offset: u64) -> Result<(String, u64)> {
    use std::io::{Read, Seek, SeekFrom};
    let path: PathBuf = store::run_log_path(id);
    let mut file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((String::new(), 0)),
        Err(e) => return Err(e.into()),
    };
    let len = file.metadata()?.len();
    if offset >= len {
        return Ok((String::new(), offset.min(len)));
    }
    file.seek(SeekFrom::Start(offset))?;
    // Cap a single read at 1 MiB; callers loop.
    let mut bytes = Vec::new();
    file.take((len - offset).min(1 << 20))
        .read_to_end(&mut bytes)?;
    let usable = match std::str::from_utf8(&bytes) {
        Ok(_) => bytes.len(),
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        Err(_) => bytes.len(),
    };
    let text = String::from_utf8_lossy(&bytes[..usable]).into_owned();
    Ok((text, offset + usable as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_log_handles_split_utf8() {
        let _home = crate::store::test_support::temp_home();
        std::fs::create_dir_all(store::history_dir()).unwrap();
        let id = "20260101T000000Z-aaaaaa";
        let mut bytes = b"ok \xe2\x9c".to_vec(); // "✓" cut in half
        std::fs::write(store::run_log_path(id), &bytes).unwrap();
        let (text, next) = read_log_from(id, 0).unwrap();
        assert_eq!(text, "ok ");
        assert_eq!(next, 3);
        bytes.push(0x93);
        std::fs::write(store::run_log_path(id), &bytes).unwrap();
        let (text, next) = read_log_from(id, next).unwrap();
        assert_eq!(text, "✓");
        assert_eq!(next, 6);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn run_captures_output_and_status() {
        let _home = crate::store::test_support::temp_home();
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho \"args: $*\"\nread answer\necho \"got $answer\"\nexit 3\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let manager = Arc::new(RunManager::default());
        let path = dir.path().display().to_string();
        let meta = manager
            .start(&script, &path, "demo", vec!["deploy".into(), "ios".into()])
            .await
            .unwrap();
        assert!(manager
            .start(&script, &path, "demo", vec!["x".into()])
            .await
            .is_err());

        let run = manager.get(&meta.id).unwrap();
        let mut rx = run.subscribe();
        // Output must stream while the child is still waiting for input.
        let header_len = rx.borrow().log_len;
        tokio::time::timeout(
            Duration::from_secs(10),
            rx.wait_for(|p| p.log_len > header_len),
        )
        .await
        .expect("output arrives before the process exits")
        .unwrap();
        let (live, _) = read_log_from(&meta.id, 0).unwrap();
        assert!(live.contains("args: deploy ios"));
        assert!(!run.subscribe().borrow().finished);

        manager.send_input(&meta.id, "secret").await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), rx.wait_for(|p| p.finished))
            .await
            .unwrap()
            .unwrap();

        let saved = RunMeta::load(&meta.id).unwrap().unwrap();
        assert_eq!(saved.status, RunStatus::Failed);
        assert_eq!(saved.exit_code, Some(3));
        let (log, _) = read_log_from(&meta.id, 0).unwrap();
        assert!(log.contains("args: deploy ios"));
        assert!(log.contains("got secret"));
        assert!(log.contains("failed (exit code 3)"));
    }
}
