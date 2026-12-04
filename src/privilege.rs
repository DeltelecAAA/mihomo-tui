//! Elevation checks.
//!
//! TUN mode needs a privileged process: on Windows an elevated token so mihomo
//! can create the virtual adapter, on Unix root or — the usual non-root setup on
//! Linux — `CAP_NET_ADMIN` on the core binary. Knowing this *before* touching
//! the core lets the UI say what to do instead of surfacing a confusing
//! device-creation failure.

/// `true` when the current process can create a TUN device.
pub fn is_elevated() -> bool {
    imp::is_elevated()
}

/// Phrase for the UI: `administrator` or `standard user`.
pub fn describe() -> &'static str {
    if is_elevated() {
        "administrator"
    } else {
        "standard user"
    }
}

/// What the user can do about a missing TUN permission on this platform.
pub fn tun_hint() -> &'static str {
    if cfg!(windows) {
        "restart mihomo-tui as administrator"
    } else if cfg!(target_os = "macos") {
        "run mihomo-tui with sudo"
    } else {
        "run mihomo-tui as root, or give the core CAP_NET_ADMIN: \
         sudo setcap cap_net_admin,cap_net_raw+ep <path to mihomo>"
    }
}

/// Whether switching TUN on is worth attempting.
///
/// On Linux the capability belongs to whichever process creates the device: the
/// TUI when it runs as root, or the core binary when it was given `setcap`. So
/// a running core is asked directly, and a not-yet-started core is given the
/// benefit of the doubt — the API call and its read-back are the real test.
pub fn tun_allowed(core_pid: Option<u32>) -> bool {
    if is_elevated() {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        // Nothing to inspect yet: let the attempt decide.
        core_pid.is_none_or(|pid| imp::process_has_net_admin(pid).unwrap_or(true))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = core_pid;
        false
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    pub fn is_elevated() -> bool {
        // SAFETY: the token handle is owned by this function and closed below;
        // `GetTokenInformation` writes at most `size_of::<TOKEN_ELEVATION>()`
        // bytes into `elevation`, which is the size passed to it.
        unsafe {
            let mut token = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut size = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut elevation as *mut TOKEN_ELEVATION as *mut c_void,
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut size,
            );
            CloseHandle(token);
            ok != 0 && elevation.TokenIsElevated != 0
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    /// `CAP_NET_ADMIN` — what mihomo needs for TUN and for `auto-route`.
    const CAP_NET_ADMIN: u32 = 12;

    pub fn is_elevated() -> bool {
        // Root holds every capability; everything else is decided by the
        // effective set, which is how `setcap …+ep` grants the one that matters.
        if effective_uid() == Some(0) {
            return true;
        }
        effective_caps().is_some_and(|caps| caps & (1 << CAP_NET_ADMIN) != 0)
    }

    /// Whether the *core* process holds `CAP_NET_ADMIN`.
    ///
    /// `setcap cap_net_admin+ep /path/mihomo` grants the capability to the core
    /// (the process that actually creates the device), not to this TUI, so the
    /// check has to look at the child. `None` means "cannot tell".
    pub fn process_has_net_admin(pid: u32) -> Option<bool> {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let line = status.lines().find(|line| line.starts_with("CapEff:"))?;
        let caps = u64::from_str_radix(line["CapEff:".len()..].trim(), 16).ok()?;
        Some(caps & (1 << CAP_NET_ADMIN) != 0)
    }

    /// Effective uid from `/proc/self/status`, so no process is spawned.
    fn effective_uid() -> Option<u32> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|line| line.starts_with("Uid:"))?;
        // real, effective, saved, filesystem
        line["Uid:".len()..].split_whitespace().nth(1)?.parse().ok()
    }

    fn effective_caps() -> Option<u32> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|line| line.starts_with("CapEff:"))?;
        let caps = u64::from_str_radix(line["CapEff:".len()..].trim(), 16).ok()?;
        u32::try_from(caps & u64::from(u32::MAX)).ok()
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
mod imp {
    pub fn is_elevated() -> bool {
        // macOS and the BSDs need real root for a utun/tap device.
        std::process::Command::new("id")
            .arg("-u")
            .output()
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|uid| uid.trim() == "0")
            .unwrap_or(false)
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    pub fn is_elevated() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_is_consistent() {
        // The value depends on how the test runner was started; what matters is
        // that the probe answers and that the description follows it.
        let elevated = is_elevated();
        assert_eq!(describe() == "administrator", elevated);
        assert_eq!(
            describe(),
            if elevated {
                "administrator"
            } else {
                "standard user"
            }
        );
    }

    #[test]
    fn every_platform_explains_the_tun_requirement() {
        let hint = tun_hint();
        assert!(!hint.is_empty());
        if cfg!(target_os = "linux") {
            assert!(hint.contains("setcap"), "{hint}");
        }
        if cfg!(windows) {
            assert!(hint.contains("administrator"), "{hint}");
        }
    }

    /// Only meaningful on Linux: the probe must not ignore granted capabilities,
    /// and it must agree with `CapEff`.
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_reads_the_effective_capability_set() {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let read = |key: &str| {
            status
                .lines()
                .find(|line| line.starts_with(key))
                .map(|line| line[key.len()..].trim().to_string())
                .unwrap_or_default()
        };
        let caps = u64::from_str_radix(&read("CapEff:"), 16).expect("CapEff is hex");
        let net_admin = caps & (1 << 12) != 0;
        let uid: u32 = read("Uid:")
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse().ok())
            .expect("effective uid");
        assert_eq!(
            is_elevated(),
            uid == 0 || net_admin,
            "the probe must follow root-or-CAP_NET_ADMIN (uid {uid}, net_admin {net_admin})"
        );
    }
}
