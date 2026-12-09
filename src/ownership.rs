//! Ownership record for a core that outlives the TUI.
//!
//! The core is spawned detached and its pid is written to
//! `<config>/runtime/core.json`. A later TUI start reads that file, checks the
//! pid is still the same process (the recorded start time guards against pid
//! reuse), and then simply attaches to the API instead of spawning a second
//! core. Stopping also goes through the record, because a detached process is
//! nobody's child any more.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// How the recorded core was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Started {
    /// Spawned by this application, detached from the terminal.
    Detached,
    /// Found already listening when the application started.
    Adopted,
}

/// Persisted facts about the running core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreLock {
    pub pid: u32,
    /// Unix seconds when the process was created; used to detect pid reuse.
    pub started_at: u64,
    pub api: String,
    pub secret: String,
    pub started: Started,
    /// Hash of `runtime/config.yaml` when the core was started, so a later TUI
    /// can tell whether the core runs an older config than the one on disk.
    #[serde(default)]
    pub config_sha: String,
    /// The session that started this core also turned the system proxy on.
    ///
    /// Recorded on disk because the proxy outlives the session that enabled it:
    /// a later session that stops the core has to turn it off again, or every
    /// request on the machine dies with the listener.
    #[serde(default)]
    pub sysproxy_owned: bool,
}

impl CoreLock {
    pub fn path(config_root: &Path) -> PathBuf {
        config_root.join("runtime").join("core.json")
    }

    /// Read a record, returning `None` for a missing or unreadable file.
    pub fn load(config_root: &Path) -> Option<Self> {
        let path = Self::path(config_root);
        let text = std::fs::read_to_string(&path).ok()?;
        match serde_json::from_str::<Self>(&text) {
            Ok(lock) => Some(lock),
            Err(err) => {
                tracing::warn!(path = %path.display(), error = %err, "ignoring a corrupt core lock");
                None
            }
        }
    }

    /// Write the record atomically.
    pub fn save(&self, config_root: &Path) -> Result<()> {
        let path = Self::path(config_root);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self).context("cannot encode the core lock")?;
        crate::paths::write_atomic_private(&path, &text)
    }

    /// Remove the record, ignoring a missing file.
    pub fn remove(config_root: &Path) {
        let path = Self::path(config_root);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                tracing::warn!(path = %path.display(), error = %err, "cannot remove the core lock")
            }
        }
    }

    /// Whether the recorded process is still the one we wrote down.
    pub fn alive(&self) -> bool {
        is_alive(self.pid, self.started_at)
    }

    /// Whether the core was started from the config currently on disk.
    pub fn matches_config(&self, sha: &str) -> bool {
        self.config_sha.is_empty() || self.config_sha == sha
    }
}

/// Hash used to compare the config a core was started with against the file.
pub fn config_sha(path: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Seconds since the unix epoch.
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Is `pid` alive and (when `started_at` is known) still the same process?
pub fn is_alive(pid: u32, started_at: u64) -> bool {
    match process_start_time(pid) {
        Some(start) => started_at == 0 || start.abs_diff(started_at) <= 2,
        None => false,
    }
}

/// Terminate a process that this application no longer owns as a child.
pub fn terminate(pid: u32) -> Result<()> {
    if pid == 0 {
        bail!("no pid to terminate");
    }
    imp::terminate(pid)
}

/// Creation time of a process, in unix seconds.
pub fn process_start_time(pid: u32) -> Option<u64> {
    imp::process_start_time(pid)
}

/// Wait until the process is gone, or the timeout expires.
///
/// Async on purpose: the controller awaits this after a stop request, and a
/// blocking sleep would stall the whole command loop for up to `timeout`.
pub async fn wait_gone(pid: u32, started_at: u64, timeout: std::time::Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if !is_alive(pid, started_at) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }
    !is_alive(pid, started_at)
}

#[cfg(windows)]
mod imp {
    use anyhow::{Result, bail};
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_TERMINATE, TerminateProcess,
    };

    /// Windows FILETIME epoch is 1601-01-01; unix seconds need this offset.
    const FILETIME_UNIX_OFFSET: u64 = 11_644_473_600;

    fn filetime_seconds(low: u32, high: u32) -> u64 {
        let ticks = (u64::from(high) << 32) | u64::from(low);
        ticks / 10_000_000
    }

    pub fn process_start_time(pid: u32) -> Option<u64> {
        // SAFETY: the handle is checked before use and closed on every path;
        // the out parameters point at initialized memory.
        unsafe {
            let handle: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut exit_code = 0u32;
            let still_active = u32::try_from(STILL_ACTIVE).unwrap_or(259);
            let alive =
                GetExitCodeProcess(handle, &mut exit_code) != 0 && exit_code == still_active;
            let mut creation = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let mut exit = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let mut kernel = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let mut user = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let times_ok =
                GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) != 0;
            CloseHandle(handle);
            if !alive || !times_ok {
                return None;
            }
            let seconds = filetime_seconds(creation.dwLowDateTime, creation.dwHighDateTime);
            Some(seconds.saturating_sub(FILETIME_UNIX_OFFSET))
        }
    }

    pub fn terminate(pid: u32) -> Result<()> {
        // SAFETY: as above; the handle is closed after the call.
        unsafe {
            let handle: HANDLE = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if handle.is_null() {
                bail!("cannot open pid {pid}");
            }
            let ok = TerminateProcess(handle, 1);
            CloseHandle(handle);
            if ok == 0 {
                bail!("TerminateProcess failed for pid {pid}");
            }
            Ok(())
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::process::Command;

    use anyhow::{Result, bail};

    /// Creation time of `pid`, in unix seconds.
    ///
    /// Linux answers from `/proc`, which is exact and costs no fork; this is the
    /// guard that stops a reused pid from being mistaken for our core. Other
    /// unices fall back to `ps` elapsed time, which is accurate to the second.
    /// A zombie counts as gone: it cannot be the core any more, and its pid is
    /// about to be reusable.
    pub fn process_start_time(pid: u32) -> Option<u64> {
        if pid == 0 {
            return None;
        }
        #[cfg(target_os = "linux")]
        {
            linux::start_time(pid)
        }
        #[cfg(not(target_os = "linux"))]
        {
            ps_start_time(pid)
        }
    }

    pub fn terminate(pid: u32) -> Result<()> {
        let status = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status()
            .map_err(|err| anyhow::anyhow!("cannot run kill (procps/psmisc missing?): {err}"))?;
        if !status.success() {
            bail!("kill -TERM {pid} failed");
        }
        Ok(())
    }

    /// `ps` reports how long the process has been running, so its start is
    /// `now - elapsed`. Used on unices without `/proc`.
    #[cfg(not(target_os = "linux"))]
    fn ps_start_time(pid: u32) -> Option<u64> {
        // `stat` and `etime` in one call: the state decides whether the elapsed
        // time is meaningful at all.
        let output = Command::new("ps")
            .args(["-o", "stat=,etime=", "-p", &pid.to_string()])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut fields = text.split_whitespace();
        let state = fields.next()?;
        if state.starts_with('Z') {
            return None;
        }
        let elapsed = parse_etime(fields.next()?)?;
        Some(super::unix_now().saturating_sub(elapsed))
    }

    /// Parse `ps -o etime=` — `[[dd-]hh:]mm:ss`, e.g. `3-04:05:06`, `04:05:06`
    /// or `05:06`.
    ///
    /// `pub(super)` so the test below can pin the parser on its own: it only
    /// exists on macOS, where the fallback path is otherwise hard to exercise.
    #[cfg(not(target_os = "linux"))]
    pub(super) fn parse_etime(text: &str) -> Option<u64> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let (days, rest) = match text.split_once('-') {
            Some((days, rest)) => (days.trim().parse::<u64>().ok()?, rest),
            None => (0, text),
        };
        let mut parts = rest.split(':').rev();
        let seconds = parts.next()?.trim().parse::<u64>().ok()?;
        let minutes = parts
            .next()
            .map(|m| m.trim().parse::<u64>())
            .transpose()
            .ok()?;
        let hours = parts
            .next()
            .map(|h| h.trim().parse::<u64>())
            .transpose()
            .ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(days * 86_400 + hours.unwrap_or(0) * 3_600 + minutes.unwrap_or(0) * 60 + seconds)
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use std::fs;

        /// USER_HZ is fixed at 100 for the `/proc` ABI, whatever the kernel's
        /// internal tick rate is.
        const USER_HZ: u64 = 100;

        pub fn start_time(pid: u32) -> Option<u64> {
            let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            // The command name is parenthesised and may contain spaces or
            // parentheses itself, so everything before the last ')' is skipped.
            let rest = stat.rsplit_once(')')?.1;
            let fields: Vec<&str> = rest.split_whitespace().collect();
            // Index 0 is field 3 (`state`); a zombie or dead process is gone.
            if matches!(fields.first(), Some(&"Z" | &"X" | &"x")) {
                return None;
            }
            // `starttime` is field 22, i.e. index 19.
            let ticks: u64 = fields.get(19)?.parse().ok()?;
            Some(boot_time()?.saturating_add(ticks / USER_HZ))
        }

        fn boot_time() -> Option<u64> {
            let stat = fs::read_to_string("/proc/stat").ok()?;
            stat.lines()
                .find_map(|line| line.strip_prefix("btime "))
                .and_then(|value| value.trim().parse().ok())
        }
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    use anyhow::{Result, bail};

    pub fn process_start_time(_pid: u32) -> Option<u64> {
        None
    }

    pub fn terminate(_pid: u32) -> Result<()> {
        bail!("terminating a process is not supported on this platform")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_round_trips_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let lock = CoreLock {
            pid: std::process::id(),
            started_at: 0,
            api: "127.0.0.1:9090".into(),
            secret: "s3cret".into(),
            started: Started::Detached,
            config_sha: "abc".into(),
            sysproxy_owned: true,
        };
        lock.save(dir.path()).unwrap();
        let loaded = CoreLock::load(dir.path()).unwrap();
        assert_eq!(loaded, lock);
        assert!(loaded.sysproxy_owned, "the proxy owner survives a reload");
        CoreLock::remove(dir.path());
        assert!(CoreLock::load(dir.path()).is_none());
    }

    #[test]
    fn an_older_record_without_the_proxy_flag_still_loads() {
        // `core.json` files written by earlier versions have no such field, and
        // refusing them would lose the pid of a core that is still running.
        let dir = tempfile::tempdir().unwrap();
        let path = CoreLock::path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{"pid":1,"started_at":0,"api":"127.0.0.1:9090","secret":"s","started":"detached","config_sha":"abc"}"#,
        )
        .unwrap();
        let loaded = CoreLock::load(dir.path()).expect("an older record must still parse");
        assert!(!loaded.sysproxy_owned);
        assert_eq!(loaded.config_sha, "abc");
    }

    #[test]
    fn our_own_process_is_alive_and_a_bogus_pid_is_not() {
        let me = std::process::id();
        let start = process_start_time(me).expect("the test process must have a start time");
        assert!(is_alive(me, 0), "a zero start time means 'do not check'");
        assert!(is_alive(me, start), "the recorded time matches");
        assert!(
            !is_alive(me, start + 1000),
            "a different time means pid reuse"
        );
        assert!(!is_alive(u32::MAX - 1, 0), "an impossible pid is not alive");
    }

    #[test]
    fn the_start_time_is_a_real_time_not_a_placeholder() {
        // Returning a placeholder here would silently disable the pid-reuse
        // guard: every live process would look like the recorded core.
        let start = process_start_time(std::process::id()).expect("own start time");
        assert_ne!(start, 0, "a zero start time disables the pid-reuse guard");
        let now = unix_now();
        assert!(start <= now + 1, "a process cannot start in the future");
        assert!(
            now.saturating_sub(start) < 3_600,
            "the test process started less than an hour ago, got {start} vs {now}"
        );
    }

    /// A long-lived child that exists on every platform we support.
    fn spawn_helper() -> std::process::Child {
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            ("cmd", &["/C", "ping 127.0.0.1 -n 20 >NUL"])
        } else {
            ("sleep", &["20"])
        };
        std::process::Command::new(program)
            .args(args)
            .spawn()
            .expect("spawn a helper")
    }

    #[test]
    fn a_child_has_its_own_start_time() {
        let mut child = spawn_helper();
        let mine = process_start_time(std::process::id()).expect("own start time");
        let child_start = process_start_time(child.id()).expect("child start time");
        assert_ne!(child_start, 0, "the child needs a real start time");
        assert!(
            child_start >= mine,
            "the child started after this test process ({child_start} < {mine})"
        );
        assert!(
            is_alive(child.id(), child_start),
            "the child is that process"
        );
        assert!(
            !is_alive(child.id(), child_start + 5),
            "a different creation time must never be accepted"
        );
        let _ = child.kill();
        let _ = child.wait();
        assert!(!is_alive(child.id(), child_start), "a reaped child is gone");
    }

    #[cfg(all(unix, not(target_os = "linux")))]
    #[test]
    fn ps_elapsed_times_are_parsed() {
        use super::imp::parse_etime;
        assert_eq!(parse_etime("05:06"), Some(5 * 60 + 6));
        assert_eq!(parse_etime("04:05:06"), Some(4 * 3600 + 5 * 60 + 6));
        assert_eq!(
            parse_etime("3-04:05:06"),
            Some(3 * 86_400 + 4 * 3600 + 5 * 60 + 6)
        );
        assert_eq!(parse_etime("  12:34  "), Some(12 * 60 + 34));
        assert_eq!(parse_etime(""), None);
        assert_eq!(parse_etime("nonsense"), None);
    }

    #[tokio::test]
    async fn terminates_a_process_we_started() {
        let mut child = spawn_helper();
        let pid = child.id();
        let started = process_start_time(pid).expect("helper start time");
        assert!(is_alive(pid, started));
        terminate(pid).expect("terminate");
        assert!(
            wait_gone(pid, started, std::time::Duration::from_secs(5)).await,
            "the helper should be gone"
        );
        let _ = child.wait();
    }

    #[test]
    fn config_hashes_change_with_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        std::fs::write(&path, b"rules: []\n").unwrap();
        let first = config_sha(&path);
        std::fs::write(&path, b"rules:\n  - MATCH,DIRECT\n").unwrap();
        let second = config_sha(&path);
        assert_ne!(first, second);
        assert_eq!(first.len(), 16);
        assert!(config_sha(&dir.path().join("missing.yaml")).is_empty());
    }

    #[test]
    fn a_fresh_record_matches_its_own_config() {
        let lock = CoreLock {
            pid: 1,
            started_at: 0,
            api: String::new(),
            secret: String::new(),
            started: Started::Adopted,
            config_sha: "deadbeef".into(),
            sysproxy_owned: false,
        };
        assert!(lock.matches_config("deadbeef"));
        assert!(!lock.matches_config("cafebabe"));
        let empty = CoreLock {
            config_sha: String::new(),
            ..lock
        };
        assert!(
            empty.matches_config("anything"),
            "an empty hash means unknown"
        );
    }
}
