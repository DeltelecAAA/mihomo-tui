//! Registering the daemon with the platform's "start at login" mechanism.
//!
//! Three pieces, deliberately small: where the entry lives, what it says, and
//! the handful of commands needed to install or remove it. The daemon itself is
//! `mihomo-tui daemon` — the init system owns supervision, we only own the
//! registration.
//!
//! Linux writes a systemd *user* unit, which is the only variant that needs no
//! root and still survives logout with `loginctl enable-linger`.
//!
//! Windows registers a Task Scheduler task. A `Run` key would be shorter, but it
//! cannot restart a crashed daemon, cannot be told to wait for the network, and
//! leaves no record we could find and delete later.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

/// What the platform says about our entry right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// The unit/plist/task is registered.
    pub installed: bool,
    /// It exists *and* is set to start at login.
    pub enabled: bool,
    /// It is running right now.
    pub active: bool,
    /// Path of the entry, for the settings row and `doctor`.
    pub path: Option<PathBuf>,
}

impl Status {
    /// One-line summary for the settings row.
    pub fn label(&self) -> &'static str {
        match (self.installed, self.enabled, self.active) {
            (_, _, true) => "on · running",
            (true, true, false) => "on",
            (true, false, _) => "on · disabled",
            (false, _, _) => "off",
        }
    }
}

/// Where the entry lives on this platform. `None` means "not supported yet", or
/// "the platform keeps it somewhere that is not a file" (Task Scheduler).
pub fn entry_path() -> Option<PathBuf> {
    imp::entry_path()
}

/// The unit / plist / task definition, given the binary and the config directory.
///
/// Kept separate from installation so the content can be asserted in tests and
/// rewritten by later versions (paths change when the app moves).
pub fn entry_contents(binary: &Path, config_dir: &Path) -> String {
    imp::entry_contents(binary, config_dir)
}

pub async fn status() -> Status {
    imp::status().await
}

/// Write the entry and enable it. Returns a short description of where it went.
pub async fn install(binary: &Path, config_dir: &Path) -> Result<String> {
    imp::install(binary, config_dir).await
}

pub async fn uninstall() -> Result<()> {
    imp::uninstall().await
}

/// Human label for the mechanism, for the settings row and docs.
pub fn backend() -> &'static str {
    imp::backend()
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use anyhow::Context;
    use std::process::Command;

    const UNIT: &str = "mihomo-tui.service";

    pub fn backend() -> &'static str {
        "systemd --user"
    }

    pub fn entry_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(|home| PathBuf::from(home).join(".config"))
            })?;
        Some(base.join("systemd").join("user").join(UNIT))
    }

    /// systemd quoting: wrap in double quotes and escape `"` and `\`.
    fn quoted(path: &Path) -> String {
        let text = path.display().to_string();
        if !text
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '"' || ch == '\\' || ch == '\'')
        {
            return text;
        }
        let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }

    pub fn entry_contents(binary: &Path, config_dir: &Path) -> String {
        format!(
            "[Unit]\n\
             Description=mihomo-tui core\n\
             Documentation=file:///dev/null\n\
             After=network-online.target\n\
             Wants=network-online.target\n\
             \n\
             [Service]\n\
             Type=simple\n\
             ExecStart={} --config-dir {} daemon\n\
             Restart=on-failure\n\
             RestartPreventExitStatus=78\n\
             RestartSec=5\n\
             StartLimitBurst=3\n\
             \n\
             [Install]\n\
             WantedBy=default.target\n",
            quoted(binary),
            quoted(config_dir)
        )
    }

    fn systemctl(args: &[&str]) -> Result<(bool, String)> {
        let output = Command::new("systemctl")
            .arg("--user")
            .args(args)
            .output()
            .context("cannot run systemctl — is systemd installed?")?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok((output.status.success(), text.trim().to_string()))
    }

    pub async fn status() -> Status {
        let Some(path) = entry_path() else {
            return Status::default();
        };
        let installed = path.is_file();
        if !installed {
            return Status {
                path: Some(path),
                ..Status::default()
            };
        }
        // `is-enabled` prints the state and exits non-zero for "disabled".
        let (_, enabled_text) = systemctl(&["is-enabled", UNIT]).unwrap_or((false, String::new()));
        let (_, active_text) = systemctl(&["is-active", UNIT]).unwrap_or((false, String::new()));
        Status {
            installed,
            enabled: enabled_text.trim() == "enabled",
            active: active_text.trim() == "active",
            path: Some(path),
        }
    }

    pub async fn install(binary: &Path, config_dir: &Path) -> Result<String> {
        let path = entry_path().context("cannot find the user config directory")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let contents = entry_contents(binary, config_dir);
        crate::paths::write_atomic(&path, &contents)
            .with_context(|| format!("cannot write {}", path.display()))?;

        // `daemon-reload` is required before systemd notices a new unit.
        let (ok, text) = systemctl(&["daemon-reload"])?;
        if !ok {
            bail!("systemctl --user daemon-reload failed: {text}");
        }
        let (ok, text) = systemctl(&["enable", UNIT])?;
        if !ok {
            // A container or a session without a user manager lands here; the
            // unit file is on disk, so say so rather than pretending.
            bail!(
                "wrote {} but `systemctl --user enable` failed: {text}\n\
                 If this is a container or there is no user systemd, enable it by hand.",
                path.display()
            );
        }
        Ok(path.display().to_string())
    }

    pub async fn uninstall() -> Result<()> {
        let Some(path) = entry_path() else {
            return Ok(());
        };
        if !path.is_file() {
            return Ok(());
        }
        // Disable first so a stale symlink cannot resurrect the unit.
        let _ = systemctl(&["disable", UNIT]);
        std::fs::remove_file(&path).with_context(|| format!("cannot remove {}", path.display()))?;
        let _ = systemctl(&["daemon-reload"]);
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use anyhow::Context;
    use std::process::Command;
    use windows_sys::Win32::Globalization::{CP_OEMCP, MultiByteToWideChar};

    /// Task Scheduler folder/name shown in the Task Scheduler UI.
    const TASK: &str = "mihomo-tui";
    /// The windowless sibling binary, if the installation ships it.
    const DAEMON_EXE: &str = "mihomo-tui-daemon.exe";

    pub fn backend() -> &'static str {
        "task scheduler"
    }

    /// The definition is stored in the scheduler's own database, not in a file
    /// we could point at.
    pub fn entry_path() -> Option<PathBuf> {
        None
    }

    /// `DOMAIN\user` — what Task Scheduler expects in `<UserId>`.
    fn current_user() -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        match std::env::var("USERDOMAIN") {
            Ok(domain) if !domain.is_empty() && !user.is_empty() => format!("{domain}\\{user}"),
            _ => user,
        }
    }

    /// The executable to register.
    ///
    /// Prefers the GUI-subsystem sibling — a console binary started by the
    /// scheduler opens a console window at login. Development builds (`cargo
    /// run`) may not have it, so fall back to this binary plus the `daemon`
    /// subcommand, which is what the Linux unit runs too.
    fn daemon_command(binary: &Path) -> PathBuf {
        let sibling = binary.with_file_name(DAEMON_EXE);
        if sibling.is_file() {
            sibling
        } else {
            binary.to_path_buf()
        }
    }

    /// Windows command-line quoting: only quote when needed, and drop a trailing
    /// backslash that would escape the closing quote.
    fn quote_arg(text: &str) -> String {
        if !text.contains([' ', '\t']) {
            return text.to_string();
        }
        let trimmed = text.strip_suffix('\\').unwrap_or(text);
        format!("\"{trimmed}\"")
    }

    /// Task Scheduler parses XML, so `&`, `<` and `>` inside a path must be
    /// escaped — a config dir called `R&D` is legal.
    fn xml_escape(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    pub fn entry_contents(binary: &Path, config_dir: &Path) -> String {
        let command = daemon_command(binary);
        let arguments = format!(
            "--config-dir {} daemon",
            quote_arg(&config_dir.display().to_string())
        );
        let working_dir = command
            .parent()
            .map(|dir| dir.display().to_string())
            .unwrap_or_default();
        let user = xml_escape(&current_user());
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>mihomo-tui: start the mihomo core at login and supervise it</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <!-- No 3-day default limit: this process is meant to run until logout. -->
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>{arguments}</Arguments>
      <WorkingDirectory>{working_dir}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#,
            command = xml_escape(&command.display().to_string()),
            arguments = xml_escape(&arguments),
            working_dir = xml_escape(&working_dir),
        )
    }

    fn schtasks(args: &[&str]) -> Result<(bool, String)> {
        let output = Command::new("schtasks")
            .args(args)
            .output()
            .context("cannot run schtasks.exe")?;
        let mut text = decode_console(&output.stdout);
        text.push_str(&decode_console(&output.stderr));
        Ok((output.status.success(), text.trim().to_string()))
    }

    /// `schtasks` writes in the console code page (and some versions in UTF-16),
    /// so `from_utf8_lossy` would turn a Chinese error message into mojibake.
    pub(super) fn decode_console(bytes: &[u8]) -> String {
        if bytes.is_empty() {
            return String::new();
        }
        if bytes.starts_with(&[0xFF, 0xFE]) {
            return utf16(bytes, 2);
        }
        // UTF-16 without a BOM: every other byte is zero for latin text.
        let zeros = bytes.iter().filter(|byte| **byte == 0).count();
        if bytes.len() >= 4 && zeros * 3 > bytes.len() {
            return utf16(bytes, 0);
        }
        match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => oem(bytes),
        }
    }

    fn utf16(bytes: &[u8], skip: usize) -> String {
        let units: Vec<u16> = bytes[skip..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    }

    /// Decode bytes in the OEM code page, which is what the Windows console uses.
    fn oem(bytes: &[u8]) -> String {
        let len = bytes.len().min(i32::MAX as usize) as i32;
        unsafe {
            let needed =
                MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0);
            if needed <= 0 {
                return String::from_utf8_lossy(bytes).to_string();
            }
            let mut buffer = vec![0u16; needed as usize];
            let written = MultiByteToWideChar(
                CP_OEMCP,
                0,
                bytes.as_ptr(),
                len,
                buffer.as_mut_ptr(),
                needed,
            );
            if written <= 0 {
                return String::from_utf8_lossy(bytes).to_string();
            }
            buffer.truncate(written as usize);
            String::from_utf16_lossy(&buffer)
        }
    }

    /// Task Scheduler writes `<Enabled>` only when it is *false*: an enabled task
    /// has no such element at all, neither on its logon trigger nor on the task
    /// itself. So "enabled" means "nothing in the definition says disabled".
    pub(super) fn not_disabled(xml: &str) -> bool {
        !xml.split("<Enabled>").skip(1).any(|chunk| {
            chunk
                .split("</Enabled>")
                .next()
                .map(|value| value.trim().eq_ignore_ascii_case("false"))
                .unwrap_or(false)
        })
    }

    pub async fn status() -> Status {
        // The registered definition is the truth; our own file would drift.
        match schtasks(&["/Query", "/TN", TASK, "/XML"]) {
            Ok((true, text)) if text.contains("<Task") => Status {
                installed: true,
                enabled: not_disabled(&text),
                // Task Scheduler has no cheap, locale-independent "is running"
                // query. `doctor`'s `core process` line answers that instead.
                active: false,
                path: None,
            },
            _ => Status::default(),
        }
    }

    pub async fn install(binary: &Path, config_dir: &Path) -> Result<String> {
        let contents = entry_contents(binary, config_dir);
        // `schtasks /Create /XML` wants a Unicode file, not UTF-8.
        let mut bytes = Vec::with_capacity(2 + contents.len() * 2);
        bytes.extend_from_slice(&[0xFF, 0xFE]);
        for unit in contents.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let xml = std::env::temp_dir().join(format!("mihomo-tui-{}.xml", std::process::id()));
        std::fs::write(&xml, &bytes).with_context(|| format!("cannot write {}", xml.display()))?;
        let result = schtasks(&[
            "/Create",
            "/TN",
            TASK,
            "/XML",
            &xml.display().to_string(),
            "/F",
        ]);
        let _ = std::fs::remove_file(&xml);
        let (ok, text) = result?;
        if !ok {
            bail!(
                "`schtasks /Create` failed: {text}\n\
                 If this account may not create scheduled tasks, ask an administrator."
            );
        }
        // Trust the scheduler over our own exit code.
        let created = status().await;
        if !created.installed {
            bail!("the task was created but `schtasks /Query` cannot see it");
        }
        if !created.enabled {
            bail!("the task was created but it is disabled");
        }
        Ok(format!("scheduled task {TASK}"))
    }

    pub async fn uninstall() -> Result<()> {
        let (ok, text) = schtasks(&["/Delete", "/TN", TASK, "/F"])?;
        if ok {
            return Ok(());
        }
        // "Nothing to delete" is success: the entry a previous version left
        // behind may already be gone.
        if !status().await.installed {
            return Ok(());
        }
        bail!("`schtasks /Delete` failed: {text}");
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::*;

    pub fn backend() -> &'static str {
        "launchd (planned)"
    }

    pub fn entry_path() -> Option<PathBuf> {
        None
    }

    pub fn entry_contents(_binary: &Path, _config_dir: &Path) -> String {
        String::new()
    }

    pub async fn status() -> Status {
        Status::default()
    }

    pub async fn install(_binary: &Path, _config_dir: &Path) -> Result<String> {
        bail!("autostart is not implemented on this platform yet — see docs/AUTOSTART.md")
    }

    pub async fn uninstall() -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_describe_the_three_states() {
        assert_eq!(Status::default().label(), "off");
        assert_eq!(
            Status {
                installed: true,
                enabled: true,
                active: false,
                path: None
            }
            .label(),
            "on"
        );
        assert_eq!(
            Status {
                installed: true,
                enabled: false,
                active: false,
                path: None
            }
            .label(),
            "on · disabled"
        );
        assert_eq!(
            Status {
                installed: true,
                enabled: true,
                active: true,
                path: None
            }
            .label(),
            "on · running"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_unit_runs_the_daemon_with_the_given_paths() {
        let contents = entry_contents(
            Path::new("/usr/local/bin/mihomo-tui"),
            Path::new("/home/me/.config/mihomo-tui"),
        );
        assert!(
            contents.contains(
                "ExecStart=/usr/local/bin/mihomo-tui --config-dir /home/me/.config/mihomo-tui daemon"
            ),
            "{contents}"
        );
        // A config error must not be retried in a loop.
        assert!(
            contents.contains("RestartPreventExitStatus=78"),
            "{contents}"
        );
        assert!(contents.contains("Restart=on-failure"), "{contents}");
        assert!(contents.contains("WantedBy=default.target"), "{contents}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn paths_with_spaces_are_quoted() {
        let contents = entry_contents(
            Path::new("/opt/my apps/mihomo-tui"),
            Path::new("/home/me/.config/mihomo tui"),
        );
        assert!(
            contents.contains(
                "ExecStart=\"/opt/my apps/mihomo-tui\" --config-dir \"/home/me/.config/mihomo tui\" daemon"
            ),
            "{contents}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_task_runs_the_windowless_binary_when_it_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let console = dir.path().join("mihomo-tui.exe");
        std::fs::write(&console, b"stub").unwrap();
        std::fs::write(dir.path().join("mihomo-tui-daemon.exe"), b"stub").unwrap();

        let contents = entry_contents(&console, dir.path());
        let daemon = dir.path().join("mihomo-tui-daemon.exe");
        assert!(
            contents.contains(&format!("<Command>{}</Command>", daemon.display())),
            "{contents}"
        );
        // The windowless binary still takes the subcommand, so a hand-edited
        // task that points at `mihomo-tui.exe` keeps working.
        assert!(
            contents.contains(&format!(
                "<Arguments>--config-dir {} daemon</Arguments>",
                dir.path().display()
            )),
            "{contents}"
        );
        assert!(
            contents.contains(&format!(
                "<WorkingDirectory>{}</WorkingDirectory>",
                dir.path().display()
            )),
            "{contents}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_dev_build_without_the_sibling_runs_the_console_binary() {
        let dir = tempfile::tempdir().unwrap();
        let console = dir.path().join("mihomo-tui.exe");
        std::fs::write(&console, b"stub").unwrap();

        let contents = entry_contents(&console, dir.path());
        assert!(
            contents.contains(&format!("<Command>{}</Command>", console.display())),
            "{contents}"
        );
        assert!(
            contents.contains(&format!(
                "<Arguments>--config-dir {} daemon</Arguments>",
                dir.path().display()
            )),
            "{contents}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_task_is_built_for_a_desktop_session_that_survives_battery_and_idling() {
        let contents = entry_contents(
            Path::new(r"C:\Program Files\mihomo-tui\mihomo-tui.exe"),
            Path::new(r"C:\Users\me\AppData\Roaming\mihomo-tui"),
        );
        // Default is three days, which would kill a proxy after three days.
        assert!(
            contents.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"),
            "{contents}"
        );
        // Defaults stop the task when the machine goes on battery or idle.
        assert!(
            contents.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"),
            "{contents}"
        );
        assert!(
            contents.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"),
            "{contents}"
        );
        assert!(
            contents.contains("<StopOnIdleEnd>false</StopOnIdleEnd>"),
            "{contents}"
        );
        // Must run as the logged-on user (the proxy settings are per user).
        assert!(
            contents.contains("<LogonType>InteractiveToken</LogonType>"),
            "{contents}"
        );
        assert!(
            contents.contains("<LogonTrigger>") && contents.contains("<RestartOnFailure>"),
            "{contents}"
        );
        assert!(
            contents.contains("<WorkingDirectory>C:\\Program Files\\mihomo-tui</WorkingDirectory>"),
            "{contents}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_config_dir_with_spaces_and_ampersands_is_quoted_and_escaped() {
        let contents = entry_contents(
            Path::new(r"C:\tools\mihomo-tui.exe"),
            Path::new(r"C:\Users\me\R&D data\mihomo tui"),
        );
        assert!(
            contents.contains(
                "<Arguments>--config-dir \"C:\\Users\\me\\R&amp;D data\\mihomo tui\" daemon</Arguments>"
            ),
            "{contents}"
        );
        // A stray `&` would make the whole file unparseable.
        assert!(!contents.contains("R&D"), "{contents}");
    }

    #[cfg(windows)]
    #[test]
    fn a_task_is_enabled_unless_the_definition_says_otherwise() {
        // Verified against a real registration: Task Scheduler drops `<Enabled>`
        // when it is true and keeps it only when the task is disabled.
        assert!(imp::not_disabled("<Settings></Settings>"));
        assert!(!imp::not_disabled(
            "<Settings><Enabled>false</Enabled></Settings>"
        ));
        // A disabled logon trigger is just as fatal as a disabled task.
        assert!(!imp::not_disabled(
            "<LogonTrigger><Enabled>false</Enabled></LogonTrigger>"
        ));
    }

    #[cfg(windows)]
    #[test]
    fn schtasks_output_is_decoded_from_utf16_or_utf8() {
        let text = "ERROR: <Task> & co";
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(imp::decode_console(&utf16), text);
        let mut with_bom = vec![0xFF, 0xFE];
        with_bom.extend_from_slice(&utf16);
        assert_eq!(imp::decode_console(&with_bom), text);
        assert_eq!(imp::decode_console(b"ERROR: missing"), "ERROR: missing");
        assert_eq!(imp::decode_console(b""), "");
    }
}
