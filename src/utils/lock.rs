//! File-based deploy lock to prevent concurrent `shipper deploy` runs
//! for the same project.
//!
//! The lock file lives at `~/.shipper/<project>/deploy.lock` and contains
//! the PID of the holder. On acquisition the PID is checked — if the
//! process is gone the stale lock is replaced. The lock is released on
//! [`Drop`] so it is cleaned up even on early `?` returns.

use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

/// RAII deploy lock. Removing the file on [`Drop`] releases the lock.
pub(crate) struct DeployLock {
    path: PathBuf,
}

impl DeployLock {
    /// Try to acquire the deploy lock for `project_name`.
    ///
    /// Returns `Ok(lock)` if the lock was acquired, or an error if another
    /// `shipper deploy` process is already running for this project.
    pub(crate) fn acquire(project_name: &str) -> Result<Self> {
        let dir = crate::config::shipper_home().join(project_name);
        fs::create_dir_all(&dir)?;

        let path = dir.join("deploy.lock");
        let my_pid = std::process::id();

        // `create_new` makes acquisition atomic: two deploys started at the
        // same moment can no longer both see "no lock" and both proceed.
        for _ in 0..2 {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    use std::io::Write as _;
                    file.write_all(my_pid.to_string().as_bytes())
                        .with_context(|| {
                            format!("Failed to write deploy lock: {}", path.display())
                        })?;
                    return Ok(Self { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let holder = fs::read_to_string(&path)
                        .ok()
                        .and_then(|c| c.trim().parse::<u32>().ok());
                    if let Some(pid) = holder {
                        if pid != my_pid && is_process_alive(pid) {
                            anyhow::bail!(
                                "Another shipper deploy is already running for this project (PID {pid}).\n\
                                 If you're sure no other deploy is running, remove:\n  {}",
                                path.display()
                            );
                        }
                        if pid == my_pid {
                            anyhow::bail!(
                                "A deploy for this project is already running in this process"
                            );
                        }
                    }
                    // Stale (dead PID) or unreadable lock — remove and retry once.
                    tracing::debug!(?holder, "removing stale deploy lock");
                    fs::remove_file(&path).ok();
                }
                Err(e) => {
                    return Err(e).with_context(|| {
                        format!("Failed to create deploy lock: {}", path.display())
                    })
                }
            }
        }
        anyhow::bail!("Could not acquire deploy lock at {}", path.display())
    }

    /// Path of the lock file for `project_name` (may not exist).
    pub(crate) fn path_for(project_name: &str) -> PathBuf {
        crate::config::shipper_home()
            .join(project_name)
            .join("deploy.lock")
    }

    /// PID of the live process holding the lock for `project_name`, if any.
    pub(crate) fn holder(project_name: &str) -> Option<u32> {
        let pid = fs::read_to_string(Self::path_for(project_name))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()?;
        is_process_alive(pid).then_some(pid)
    }

    /// Remove the lock left behind by `pid` once that process is gone (e.g. a
    /// deploy that was killed and could not run its own cleanup).
    pub(crate) fn release_stale(project_name: &str, pid: u32) -> bool {
        let path = Self::path_for(project_name);
        let owner = fs::read_to_string(&path)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok());
        if owner == Some(pid) && !is_process_alive(pid) {
            return fs::remove_file(&path).is_ok();
        }
        false
    }
}

impl Drop for DeployLock {
    fn drop(&mut self) {
        fs::remove_file(&self.path).ok();
    }
}

pub(crate) fn is_process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        return std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
            .unwrap_or(false);
    }
    // `kill -0 <pid>` checks existence without sending a signal.
    #[cfg(not(windows))]
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquire_and_release() {
        let _home = crate::store::test_support::temp_home();
        let lock = DeployLock::acquire("_test_lock_project").unwrap();
        assert!(lock.path.exists());
        let content = fs::read_to_string(&lock.path).unwrap();
        assert_eq!(content.trim(), std::process::id().to_string());

        let path = lock.path.clone();
        drop(lock);
        assert!(!path.exists());
    }

    #[test]
    fn double_acquire_fails() {
        let _home = crate::store::test_support::temp_home();
        let lock = DeployLock::acquire("_test_lock_double").unwrap();
        let result = DeployLock::acquire("_test_lock_double");
        assert!(result.is_err());
        drop(lock);
    }

    #[test]
    fn stale_lock_is_replaced() {
        let _home = crate::store::test_support::temp_home();
        // Write a lock file with a PID that doesn't exist.
        let dir = crate::config::shipper_home().join("_test_lock_stale");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("deploy.lock");
        fs::write(&path, "999999999").unwrap(); // Very unlikely to be alive.

        let lock = DeployLock::acquire("_test_lock_stale").unwrap();
        assert!(lock.path.exists());
        drop(lock);
    }

    #[test]
    fn release_stale_only_removes_dead_owner() {
        let _home = crate::store::test_support::temp_home();
        let dir = crate::config::shipper_home().join("_test_lock_release");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("deploy.lock");

        // A live owner (this process) keeps its lock.
        fs::write(&path, std::process::id().to_string()).unwrap();
        assert!(!DeployLock::release_stale(
            "_test_lock_release",
            std::process::id()
        ));
        assert!(path.exists());

        // A lock owned by someone else is never touched.
        fs::write(&path, "999999998").unwrap();
        assert!(!DeployLock::release_stale("_test_lock_release", 999999997));
        assert!(path.exists());

        // The dead owner's lock is removed.
        assert!(DeployLock::release_stale("_test_lock_release", 999999998));
        assert!(!path.exists());
    }
}
