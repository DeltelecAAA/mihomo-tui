//! Spawning and supervising the mihomo core process.
//!
//! The core is deliberately spawned **detached**: stdin is null, stdout and
//! stderr go to a file, and on Windows it gets its own console-less process
//! group. Two things follow from that:
//!
//! * closing the terminal window does not kill the kernel, because it is not in
//!   the console's process group and nobody is waiting on a pipe;
//! * the log survives the UI, so a later start can tail the same file.
//!
//! The pid goes into `runtime/core.json` (see [`crate::ownership`]) so the next
//! start can adopt the process instead of spawning a second one.

use std::fs::OpenOptions;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use tokio::process::Command as TokioCommand;

/// Rotate the core log once it grows past this size.
const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

/// Ask the binary for its version. mihomo prints `Mihomo Meta v1.19.34 ...`.
pub async fn version(binary: &Path) -> Result<String> {
    let mut command = TokioCommand::new(binary);
    command
        .arg("-v")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let output = tokio::time::timeout(Duration::from_secs(8), command.output())
        .await
        .map_err(|_| anyhow!("`{} -v` timed out", binary.display()))?
        .with_context(|| format!("cannot run {}", binary.display()))?;
    let text = if output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stderr).to_string()
    } else {
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if line.is_empty() {
        bail!("`{} -v` printed nothing", binary.display());
    }
    Ok(line.to_string())
}

/// A running core process: pid, start time and the (detached) child handle.
pub struct CoreProcess {
    child: Child,
    pub pid: u32,
    /// Unix seconds when the process was created, for the ownership record.
    pub started_at: u64,
}

impl CoreProcess {
    /// Start the core with `-d <runtime dir>`; it reads `config.yaml` there.
    ///
    /// `log_path` receives both output streams. The process is detached, so it
    /// keeps running after this application exits.
    pub fn spawn(binary: &Path, runtime_dir: &Path, log_path: &Path) -> Result<Self> {
        if !binary.is_file() {
            bail!("core binary not found at {}", binary.display());
        }
        check_executable(binary)?;
        std::fs::create_dir_all(runtime_dir)
            .with_context(|| format!("cannot create {}", runtime_dir.display()))?;
        if let Some(parent) = log_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        rotate(log_path);
        let stdout = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .with_context(|| format!("cannot open {}", log_path.display()))?;
        let stderr = stdout
            .try_clone()
            .context("cannot duplicate the core log handle")?;

        let mut command = Command::new(binary);
        command
            .arg("-d")
            .arg(runtime_dir)
            .current_dir(runtime_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        detach(&mut command);
        let child = command
            .spawn()
            .with_context(|| format!("cannot start {}", binary.display()))?;
        let pid = child.id();
        let started_at =
            crate::ownership::process_start_time(pid).unwrap_or_else(crate::ownership::unix_now);
        tracing::info!(
            pid,
            binary = %binary.display(),
            log = %log_path.display(),
            "core started (detached)"
        );
        Ok(Self {
            child,
            pid,
            started_at,
        })
    }

    /// The raw process handle, for a lifetime guard the OS understands
    /// ([`crate::win_job::CoreJob`] puts the core in a job object).
    #[cfg(windows)]
    pub fn raw_handle(&self) -> std::os::windows::io::RawHandle {
        use std::os::windows::io::AsRawHandle as _;
        self.child.as_raw_handle()
    }

    /// `Some(status)` once the process has exited.
    pub fn try_wait(&mut self) -> Option<ExitStatus> {
        match self.child.try_wait() {
            Ok(status) => status,
            Err(err) => {
                tracing::warn!(error = %err, "cannot query the core process");
                None
            }
        }
    }

    /// Stop the process and wait briefly for it to disappear.
    pub async fn stop(&mut self) -> Result<()> {
        let _ = self.child.kill();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
        loop {
            if let Some(status) = self.try_wait() {
                tracing::info!(?status, "core stopped");
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                tracing::warn!("core did not exit in time; abandoning it");
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

fn rotate(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() <= MAX_LOG_BYTES {
        return;
    }
    let backup = path.with_file_name("core.log.1");
    let _ = std::fs::remove_file(&backup);
    if std::fs::rename(path, &backup).is_ok() {
        tracing::info!(path = %path.display(), "rotated the core log");
    }
}

/// Make sure the child neither owns the console nor dies with it.
fn detach(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A new process group: closing the terminal's foreground group with
        // SIGHUP no longer reaches the core.
        command.process_group(0);
    }
}

/// Poll the API until the core answers, or the process dies.
pub async fn wait_ready(
    api: &crate::api::Api,
    core: &mut CoreProcess,
    timeout: Duration,
) -> Result<()> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if api.probe().await {
            return Ok(());
        }
        if core.try_wait().is_some() {
            bail!("the core exited before its API became reachable");
        }
        if tokio::time::Instant::now() >= deadline {
            bail!(
                "the core did not open its API within {}s",
                timeout.as_secs()
            );
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[cfg(windows)]
fn hide_console(command: &mut TokioCommand) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut TokioCommand) {}

/// A core that lost its execute bit (a `cp` from Windows, an unzipped archive)
/// fails deep inside `spawn` with a bare "permission denied"; catch it here so
/// the message says what to run.
fn check_executable(binary: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(binary)
            .with_context(|| format!("cannot stat {}", binary.display()))?
            .permissions()
            .mode();
        if mode & 0o111 == 0 {
            bail!(
                "{} is not executable — run `chmod +x {}`",
                binary.display(),
                binary.display()
            );
        }
    }
    #[cfg(not(unix))]
    let _ = binary;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_binary_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let err = CoreProcess::spawn(
            Path::new("/nonexistent/mihomo"),
            dir.path(),
            &dir.path().join("core.log"),
        )
        .err()
        .expect("spawn must fail");
        assert!(err.to_string().contains("not found"));
    }

    #[cfg(unix)]
    #[test]
    fn a_core_without_the_execute_bit_is_explained() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("mihomo");
        std::fs::write(&binary, b"#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o644)).unwrap();
        let err = CoreProcess::spawn(&binary, dir.path(), &dir.path().join("core.log"))
            .err()
            .expect("a non-executable core must fail early");
        let text = err.to_string();
        assert!(text.contains("not executable"), "{text}");
        assert!(text.contains("chmod +x"), "{text}");

        // With the bit set the check passes (the real spawn then fails because
        // the script is not mihomo, which is a different error).
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        let err = CoreProcess::spawn(&binary, dir.path(), &dir.path().join("core.log")).err();
        assert!(
            !err.as_ref()
                .map(|err| err.to_string().contains("not executable"))
                .unwrap_or(false),
            "an executable core must get past the check"
        );
    }

    #[test]
    fn a_large_log_is_rotated_before_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("core.log");
        std::fs::write(&log, vec![b'x'; (MAX_LOG_BYTES + 1) as usize]).unwrap();
        rotate(&log);
        assert!(!log.exists(), "the old log is moved aside");
        assert!(dir.path().join("core.log.1").exists());
        // A small log is left alone.
        std::fs::write(&log, b"one line\n").unwrap();
        rotate(&log);
        assert!(log.exists());
    }
}
