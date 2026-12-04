//! Enabling and disabling the operating system's HTTP proxy.
//!
//! Windows and macOS each have one privileged place that the whole system
//! honours. Linux has none, so this module writes up to two layers:
//!
//! * **desktop** — the desktop environment's own settings (GNOME `gsettings`,
//!   KDE's `kioslaverc` through `kwriteconfig`), which GUI applications pick up
//!   immediately;
//! * **session** — a marked block in `~/.config/environment.d/`, plus a
//!   `runtime/proxy.env` that can be sourced, which covers terminals, servers
//!   and anything started after login.
//!
//! Everything is best effort and reports a readable error, because a failed
//! system proxy write must never take the TUI down.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::paths::Paths;

/// Name of the mechanism(s) used on this platform, for the UI.
pub const BACKEND: &str = if cfg!(windows) {
    "registry"
} else if cfg!(target_os = "macos") {
    "networksetup"
} else {
    "desktop + environment.d"
};

/// Where the proxy is currently pointed, and which layers say so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyState {
    /// `host:port` the system sends traffic to.
    pub server: String,
    /// The desktop environment's settings hold this proxy.
    pub desktop: bool,
    /// The per-user environment block holds this proxy.
    pub session: bool,
}

impl ProxyState {
    pub fn layer_label(&self) -> &'static str {
        match (self.desktop, self.session) {
            (true, true) => crate::i18n::t("layer.both"),
            (true, false) => crate::i18n::t("layer.desktop"),
            (false, true) => crate::i18n::t("layer.session"),
            (false, false) => crate::i18n::t("home.off"),
        }
    }
}

/// `Some(state)` when a proxy is currently enabled, `None` when disabled.
pub async fn query(paths: &Paths) -> Result<Option<ProxyState>> {
    imp::query(paths).await
}

/// Enable the system proxy for `host:port`, returning what actually took.
pub async fn enable(host: &str, port: u16, paths: &Paths) -> Result<ProxyState> {
    imp::enable(host, port, paths).await
}

pub async fn disable(paths: &Paths) -> Result<()> {
    imp::disable(paths).await
}

/// Extra bypass entries from the settings page, applied on the next enable.
static EXTRA_BYPASS: std::sync::OnceLock<std::sync::RwLock<Vec<String>>> =
    std::sync::OnceLock::new();

pub fn set_extra_bypass(items: &[String]) {
    let lock = EXTRA_BYPASS.get_or_init(|| std::sync::RwLock::new(Vec::new()));
    if let Ok(mut guard) = lock.write() {
        *guard = items.to_vec();
    }
}

fn extra_bypass() -> Vec<String> {
    EXTRA_BYPASS
        .get()
        .and_then(|lock| lock.read().ok().map(|items| items.clone()))
        .unwrap_or_default()
}

/// Hosts that must never be proxied, plus whatever the settings page added.
pub fn bypass_list() -> String {
    let separator = if cfg!(windows) { ';' } else { ',' };
    let mut items: Vec<String> = if cfg!(windows) {
        DEFAULT_BYPASS_WINDOWS
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        DEFAULT_BYPASS_UNIX.split(',').map(str::to_string).collect()
    };
    for extra in extra_bypass() {
        let entry = extra.trim();
        if !entry.is_empty() && !items.iter().any(|item| item == entry) {
            items.push(entry.to_string());
        }
    }
    items.join(&separator.to_string())
}

const DEFAULT_BYPASS_UNIX: &str = "localhost,127.0.0.1,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16";
const DEFAULT_BYPASS_WINDOWS: &str = "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;*.<local>";

/// The per-user environment file that holds the session-layer block.
///
/// `environment.d` is read by systemd's user manager at login, so the variables
/// reach every application a desktop session starts — without touching
/// `/etc/environment`, which needs root and would change the proxy for every
/// user of the machine.
pub fn environment_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })?;
    Some(base.join("environment.d").join("90-mihomo-tui-proxy.conf"))
}

const BLOCK_BEGIN: &str = "# >>> mihomo-tui proxy >>>";
const BLOCK_END: &str = "# <<< mihomo-tui proxy <<<";

/// The marked block written into `environment.d`, or into a sourceable file.
///
/// `export` is accepted by `environment.d`? No — the file is `KEY=VALUE` only,
/// so the same text works for both when the shell snippet is read with `.`
/// (POSIX shells accept `KEY=VALUE` assignments in a sourced file).
pub fn session_block(server: &str, no_proxy: &str) -> String {
    let http = format!("http://{server}");
    let socks = format!("socks5://{server}");
    let mut out = String::new();
    out.push_str(BLOCK_BEGIN);
    out.push('\n');
    out.push_str("# Written by mihomo-tui. Delete this block to stop using the proxy.\n");
    for key in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"] {
        out.push_str(&format!("{key}=\"{http}\"\n"));
    }
    for key in ["all_proxy", "ALL_PROXY"] {
        out.push_str(&format!("{key}=\"{socks}\"\n"));
    }
    for key in ["no_proxy", "NO_PROXY"] {
        out.push_str(&format!("{key}=\"{no_proxy}\"\n"));
    }
    out.push_str(BLOCK_END);
    out.push('\n');
    out
}

/// Replace (or remove) the marked block in `existing`, leaving every other line
/// exactly as it was.
///
/// This is what makes the session layer safe to re-apply: the file belongs to
/// the user, and only the lines between our sentinels are ours.
fn rewrite_block(existing: &str, block: Option<&str>) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in existing.lines() {
        if line.trim() == BLOCK_BEGIN {
            inside = true;
            continue;
        }
        if line.trim() == BLOCK_END {
            inside = false;
            continue;
        }
        if !inside {
            kept.push(line);
        }
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    if let Some(block) = block {
        out.push_str(block);
    }
    out
}

/// The `host:port` a block points at, if it has one.
pub fn server_from_block(text: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line == BLOCK_BEGIN {
            inside = true;
            continue;
        }
        if line == BLOCK_END {
            break;
        }
        if !inside {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "http_proxy" {
            continue;
        }
        let value = value.trim().trim_matches('"');
        let value = value
            .strip_prefix("http://")
            .or_else(|| value.strip_prefix("https://"))
            .unwrap_or(value);
        return (!value.is_empty()).then(|| value.to_string());
    }
    None
}

/// Write (or remove) our block in `path`, creating the directory if needed.
///
/// A file that ends up empty because our block was the only thing in it is
/// removed, so `disable` leaves no trace behind.
pub fn write_block_at(path: &Path, block: Option<&str>) -> Result<()> {
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let updated = rewrite_block(&existing, block);
    if updated.trim().is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    if updated == existing {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    std::fs::write(path, updated).with_context(|| format!("cannot write {}", path.display()))
}

/// Which desktop environment's settings to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Desktop {
    Gnome,
    Kde,
    /// No usable desktop: only the session layer applies.
    None,
}

/// Classify `XDG_CURRENT_DESKTOP` / `DESKTOP_SESSION` (colon separated, any
/// case) into a backend. Pure so the mapping is testable without a desktop.
pub fn desktop_from(value: &str) -> Desktop {
    let lower = value.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split(&[':', ';', ','][..]).map(str::trim).collect();
    if parts
        .iter()
        .any(|part| part.contains("kde") || part.contains("plasma"))
    {
        return Desktop::Kde;
    }
    if parts.iter().any(|part| {
        part.contains("gnome")
            || part.contains("unity")
            || part.contains("cinnamon")
            || part.contains("mate")
            || part.contains("budgie")
            || part.contains("pop")
    }) {
        return Desktop::Gnome;
    }
    Desktop::None
}

/// The desktop the current process is running under.
pub fn current_desktop() -> Desktop {
    let value = std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| std::env::var("DESKTOP_SESSION").ok())
        .unwrap_or_default();
    desktop_from(&value)
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use anyhow::{Context, Result, anyhow};
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

    use super::ProxyState;
    use crate::paths::Paths;

    const SETTINGS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

    pub async fn query(_paths: &Paths) -> Result<Option<ProxyState>> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(SETTINGS_KEY, KEY_READ)
            .context("cannot read the internet settings")?;
        let enabled: u32 = key.get_value("ProxyEnable").unwrap_or(0);
        let server: String = key.get_value("ProxyServer").unwrap_or_default();
        Ok(
            (enabled == 1 && !server.trim().is_empty()).then_some(ProxyState {
                server,
                desktop: true,
                session: false,
            }),
        )
    }

    pub async fn enable(host: &str, port: u16, _paths: &Paths) -> Result<ProxyState> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(SETTINGS_KEY, KEY_READ | KEY_WRITE)
            .context("cannot write the internet settings (is another tool locking them?)")?;
        let server = format!("{host}:{port}");
        key.set_value("ProxyEnable", &1u32)
            .context("cannot enable the system proxy")?;
        key.set_value("ProxyServer", &server)
            .context("cannot set the proxy server")?;
        key.set_value("ProxyOverride", &super::bypass_list())
            .context("cannot set the bypass list")?;
        notify_windows();
        // Read back: some policies silently ignore the write.
        match query(_paths).await? {
            Some(state) if state.server == server => Ok(state),
            Some(state) => Err(anyhow!(
                "the system kept a different proxy ({})",
                state.server
            )),
            None => Err(anyhow!("the system proxy could not be enabled")),
        }
    }

    pub async fn disable(_paths: &Paths) -> Result<()> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(SETTINGS_KEY, KEY_READ | KEY_WRITE)
            .context("cannot write the internet settings")?;
        key.set_value("ProxyEnable", &0u32)
            .context("cannot disable the system proxy")?;
        notify_windows();
        Ok(())
    }

    /// Tell WinINET (and therefore every Win32 app) to re-read the settings.
    fn notify_windows() {
        use windows_sys::Win32::Networking::WinInet::{
            INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, InternetSetOptionW,
        };
        // SAFETY: both calls take null buffers with length 0, which WinINET
        // documents as the way to broadcast a settings change.
        unsafe {
            InternetSetOptionW(
                std::ptr::null_mut::<c_void>(),
                INTERNET_OPTION_SETTINGS_CHANGED,
                std::ptr::null_mut::<c_void>(),
                0,
            );
            InternetSetOptionW(
                std::ptr::null_mut::<c_void>(),
                INTERNET_OPTION_REFRESH,
                std::ptr::null_mut::<c_void>(),
                0,
            );
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use anyhow::{Context, Result, anyhow, bail};
    use tokio::process::Command;

    use super::ProxyState;
    use crate::paths::Paths;

    async fn services() -> Result<Vec<String>> {
        let output = Command::new("networksetup")
            .arg("-listallnetworkservices")
            .output()
            .await
            .context("cannot run networksetup")?;
        if !output.status.success() {
            bail!("networksetup failed");
        }
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(text
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('*'))
            .map(str::to_string)
            .collect())
    }

    async fn run(args: &[&str]) -> Result<String> {
        let output = Command::new("networksetup")
            .args(args)
            .output()
            .await
            .with_context(|| format!("networksetup {}", args.join(" ")))?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub async fn query(_paths: &Paths) -> Result<Option<ProxyState>> {
        // A laptop can have Wi-Fi and Ethernet configured differently; report
        // the first service that actually has a proxy turned on.
        for service in services().await? {
            let text = run(&["-getwebproxy", &service]).await?;
            let mut enabled = false;
            let mut server = String::new();
            let mut port = String::new();
            for line in text.lines() {
                if let Some((key, value)) = line.split_once(':') {
                    match key.trim() {
                        "Enabled" => enabled = value.trim().eq_ignore_ascii_case("yes"),
                        "Server" => server = value.trim().to_string(),
                        "Port" => port = value.trim().to_string(),
                        _ => {}
                    }
                }
            }
            if enabled && !server.is_empty() {
                return Ok(Some(ProxyState {
                    server: format!("{server}:{port}"),
                    desktop: true,
                    session: false,
                }));
            }
        }
        Ok(None)
    }

    pub async fn enable(host: &str, port: u16, _paths: &Paths) -> Result<ProxyState> {
        let port_text = port.to_string();
        let services = services().await?;
        if services.is_empty() {
            return Err(anyhow!("no network service found"));
        }
        // The same bypass list the other platforms get; networksetup takes one
        // argument per domain. The `String` is bound first: `split` borrows from
        // it, so collecting straight out of a temporary does not compile.
        let bypass_list = super::bypass_list();
        let bypass: Vec<&str> = bypass_list.split(',').collect();
        for service in &services {
            run(&["-setwebproxy", service, host, &port_text]).await?;
            run(&["-setsecurewebproxy", service, host, &port_text]).await?;
            run(&["-setwebproxystate", service, "on"]).await?;
            run(&["-setsecurewebproxystate", service, "on"]).await?;
            let mut args = vec!["-setproxybypassdomains", service.as_str()];
            args.extend(bypass.iter().copied());
            run(&args).await?;
        }
        Ok(ProxyState {
            server: format!("{host}:{port}"),
            desktop: true,
            session: false,
        })
    }

    pub async fn disable(_paths: &Paths) -> Result<()> {
        let services = services().await?;
        for service in &services {
            run(&["-setwebproxystate", service, "off"]).await?;
            run(&["-setsecurewebproxystate", service, "off"]).await?;
        }
        Ok(())
    }
}
#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use anyhow::{Context, Result, anyhow, bail};
    use tokio::process::Command;

    use super::{Desktop, ProxyState};
    use crate::paths::Paths;

    // ----- session layer ---------------------------------------------------

    fn environment_path() -> Option<std::path::PathBuf> {
        super::environment_file()
    }

    /// `Some(server)` when the per-user environment block currently sets one.
    fn session_server() -> Option<String> {
        let path = environment_path()?;
        let text = std::fs::read_to_string(path).ok()?;
        super::server_from_block(&text)
    }

    /// Apply (or remove) our block. Returns whether a block is in place.
    fn apply_session(server: Option<&str>) -> Result<bool> {
        let Some(path) = environment_path() else {
            return Ok(false);
        };
        let block = server.map(|server| super::session_block(server, &super::bypass_list()));
        super::write_block_at(&path, block.as_deref())?;
        Ok(block.is_some())
    }

    /// A file the user can `source` from an already running shell.
    fn write_snippet(paths: &Paths, server: Option<&str>) -> Result<()> {
        let path = paths.runtime.join("proxy.env");
        match server {
            Some(server) => super::write_block_at(
                &path,
                Some(&super::session_block(server, &super::bypass_list())),
            ),
            None => {
                let _ = std::fs::remove_file(&path);
                Ok(())
            }
        }
    }

    // ----- desktop layer ---------------------------------------------------

    fn tool(name: &str) -> Option<std::path::PathBuf> {
        crate::settings::which(name)
    }

    fn kde_write_tool() -> Option<&'static str> {
        if tool("kwriteconfig6").is_some() {
            Some("kwriteconfig6")
        } else if tool("kwriteconfig5").is_some() {
            Some("kwriteconfig5")
        } else {
            None
        }
    }

    fn kde_read_tool() -> Option<&'static str> {
        if tool("kreadconfig6").is_some() {
            Some("kreadconfig6")
        } else if tool("kreadconfig5").is_some() {
            Some("kreadconfig5")
        } else {
            None
        }
    }

    /// Which desktop backends are worth trying, most likely first.
    fn desktop_order() -> Vec<Desktop> {
        match super::current_desktop() {
            Desktop::Gnome => vec![Desktop::Gnome],
            Desktop::Kde => vec![Desktop::Kde],
            // No desktop in the environment (ssh, a bare tty, a WM that does
            // not set the variable): fall back to whichever tool exists.
            Desktop::None => {
                let mut order = Vec::new();
                if kde_write_tool().is_some() {
                    order.push(Desktop::Kde);
                }
                if tool("gsettings").is_some() {
                    order.push(Desktop::Gnome);
                }
                order
            }
        }
    }

    async fn run(program: &str, args: &[&str]) -> Result<String> {
        let output = Command::new(program)
            .args(args)
            .output()
            .await
            .with_context(|| format!("cannot run {program} {}", args.join(" ")))?;
        if !output.status.success() {
            bail!("{} {} failed", program, args.join(" "));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    fn unquote(value: &str) -> String {
        value
            .trim()
            .trim_matches('\'')
            .trim_matches('"')
            .to_string()
    }

    fn strip_scheme(value: &str) -> String {
        let value = unquote(value);
        value
            .strip_prefix("http://")
            .or_else(|| value.strip_prefix("https://"))
            .or_else(|| value.strip_prefix("socks5://"))
            .unwrap_or(&value)
            .trim_end_matches('/')
            .to_string()
    }

    // GNOME / GTK desktops read org.gnome.system.proxy through GIO.
    async fn gnome_query() -> Result<Option<String>> {
        let mode = unquote(&run("gsettings", &["get", "org.gnome.system.proxy", "mode"]).await?);
        if mode != "manual" {
            return Ok(None);
        }
        let host =
            unquote(&run("gsettings", &["get", "org.gnome.system.proxy.http", "host"]).await?);
        let port = run("gsettings", &["get", "org.gnome.system.proxy.http", "port"]).await?;
        if host.is_empty() || port == "0" {
            return Ok(None);
        }
        Ok(Some(format!("{host}:{port}")))
    }

    async fn gnome_enable(host: &str, port: u16) -> Result<()> {
        if host == "0.0.0.0" {
            return Err(anyhow!("cannot point the system proxy at 0.0.0.0"));
        }
        let port = port.to_string();
        for (schema, key, value) in [
            ("org.gnome.system.proxy.http", "host", host),
            ("org.gnome.system.proxy.http", "port", port.as_str()),
            ("org.gnome.system.proxy.https", "host", host),
            ("org.gnome.system.proxy.https", "port", port.as_str()),
        ] {
            run("gsettings", &["set", schema, key, value]).await?;
        }
        let ignore = format!("['{}']", super::bypass_list().replace(',', "','"));
        run(
            "gsettings",
            &["set", "org.gnome.system.proxy", "ignore-hosts", &ignore],
        )
        .await?;
        run(
            "gsettings",
            &["set", "org.gnome.system.proxy", "mode", "manual"],
        )
        .await?;
        Ok(())
    }

    async fn gnome_disable() -> Result<()> {
        run(
            "gsettings",
            &["set", "org.gnome.system.proxy", "mode", "none"],
        )
        .await?;
        Ok(())
    }

    // KDE applications read ~/.config/kioslaverc through KIO.
    async fn kde_key(read: bool, key: &str, value: Option<&str>) -> Result<String> {
        let program = if read {
            kde_read_tool().ok_or_else(|| anyhow!("kreadconfig is not installed"))?
        } else {
            kde_write_tool().ok_or_else(|| anyhow!("kwriteconfig is not installed"))?
        };
        let mut args = vec![
            "--file",
            "kioslaverc",
            "--group",
            "Proxy Settings",
            "--key",
            key,
        ];
        if let Some(value) = value {
            args.push(value);
        }
        run(program, &args).await
    }

    async fn kde_query() -> Result<Option<String>> {
        if kde_key(true, "ProxyType", None).await?.trim() != "1" {
            return Ok(None);
        }
        let host = strip_scheme(&kde_key(true, "httpProxy", None).await?);
        if host.is_empty() {
            return Ok(None);
        }
        Ok(Some(host))
    }

    async fn kde_enable(host: &str, port: u16) -> Result<()> {
        let url = format!("http://{host}:{port}");
        kde_key(false, "ProxyType", Some("1")).await?;
        kde_key(false, "httpProxy", Some(&url)).await?;
        kde_key(false, "httpsProxy", Some(&url)).await?;
        kde_key(false, "socksProxy", Some(&url)).await?;
        kde_key(false, "NoProxyFor", Some(super::bypass_list().as_str())).await?;
        // kded's proxy scout rewrites its cache on this signal; it also polls
        // the file, so a failure here is not fatal.
        let _ = run(
            "dbus-send",
            &[
                "--session",
                "--type=signal",
                "/KIO/Scheduler",
                "org.kde.KIO.Scheduler.reparseSlaveConfiguration",
                "string:",
            ],
        )
        .await;
        Ok(())
    }

    async fn kde_disable() -> Result<()> {
        if kde_write_tool().is_none() {
            return Ok(());
        }
        kde_key(false, "ProxyType", Some("0")).await?;
        let _ = run(
            "dbus-send",
            &[
                "--session",
                "--type=signal",
                "/KIO/Scheduler",
                "org.kde.KIO.Scheduler.reparseSlaveConfiguration",
                "string:",
            ],
        )
        .await;
        Ok(())
    }

    // ----- public ----------------------------------------------------------

    pub async fn query(_paths: &Paths) -> Result<Option<ProxyState>> {
        let mut desktop = None;
        for candidate in desktop_order() {
            let found = match candidate {
                Desktop::Gnome => gnome_query().await.unwrap_or(None),
                Desktop::Kde => kde_query().await.unwrap_or(None),
                Desktop::None => None,
            };
            if found.is_some() {
                desktop = found;
                break;
            }
        }
        let session = session_server();
        Ok(match (desktop, session) {
            (Some(server), session) => Some(ProxyState {
                server,
                desktop: true,
                session: session.is_some(),
            }),
            (None, Some(server)) => Some(ProxyState {
                server,
                desktop: false,
                session: true,
            }),
            (None, None) => None,
        })
    }

    pub async fn enable(host: &str, port: u16, paths: &Paths) -> Result<ProxyState> {
        if host == "0.0.0.0" {
            bail!("cannot point the system proxy at 0.0.0.0");
        }
        let server = format!("{host}:{port}");
        let mut desktop = false;
        let mut last_error = None;
        for candidate in desktop_order() {
            let result = match candidate {
                Desktop::Gnome => gnome_enable(host, port).await,
                Desktop::Kde => kde_enable(host, port).await,
                Desktop::None => continue,
            };
            match result {
                Ok(()) => {
                    desktop = true;
                    break;
                }
                Err(err) => last_error = Some(err),
            }
        }
        let session = apply_session(Some(&server)).unwrap_or(false);
        // Best effort: the snippet is a convenience for already-open shells.
        let _ = write_snippet(paths, Some(&server));

        if !desktop && !session {
            let detail = last_error
                .map(|err| format!(" ({err})"))
                .unwrap_or_default();
            bail!(
                "no proxy layer accepted the change{detail}; \
                 set http_proxy=http://{server} yourself"
            );
        }
        Ok(ProxyState {
            server,
            desktop,
            session,
        })
    }

    pub async fn disable(paths: &Paths) -> Result<()> {
        for candidate in desktop_order() {
            let _ = match candidate {
                Desktop::Gnome => gnome_disable().await,
                Desktop::Kde => kde_disable().await,
                Desktop::None => Ok(()),
            };
        }
        let _ = apply_session(None);
        let _ = write_snippet(paths, None);
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos", unix)))]
mod imp {
    use anyhow::{Result, bail};

    use super::ProxyState;
    use crate::paths::Paths;

    pub async fn query(_paths: &Paths) -> Result<Option<ProxyState>> {
        Ok(None)
    }

    pub async fn enable(_host: &str, _port: u16, _paths: &Paths) -> Result<ProxyState> {
        bail!("setting the system proxy is not supported on this platform")
    }

    pub async fn disable(_paths: &Paths) -> Result<()> {
        bail!("setting the system proxy is not supported on this platform")
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = "# >>> mihomo-tui proxy >>>\nhttp_proxy=\"http://127.0.0.1:7899\"\n# <<< mihomo-tui proxy <<<\n";

    #[test]
    fn the_session_block_sets_every_variable_curl_and_git_look_at() {
        let block = session_block("127.0.0.1:7899", "localhost,127.0.0.1");
        for key in [
            "http_proxy=",
            "https_proxy=",
            "HTTP_PROXY=",
            "HTTPS_PROXY=",
            "all_proxy=",
            "ALL_PROXY=",
            "no_proxy=",
            "NO_PROXY=",
        ] {
            assert!(block.contains(key), "missing {key}:\n{block}");
        }
        assert!(block.starts_with(BLOCK_BEGIN));
        assert!(block.trim_end().ends_with(BLOCK_END));
        assert_eq!(server_from_block(&block).as_deref(), Some("127.0.0.1:7899"));
    }

    #[test]
    fn a_block_is_replaced_in_place_and_foreign_lines_survive() {
        let existing = "PATH=/usr/bin\nhttp_proxy=http://old:1\n";
        let once = rewrite_block(
            existing,
            Some(&session_block("127.0.0.1:7899", "localhost")),
        );
        assert!(once.contains("PATH=/usr/bin"), "{once}");
        assert!(once.contains("http_proxy=http://old:1"), "{once}");
        // Re-applying is idempotent: no duplicated block, no growth.
        let twice = rewrite_block(&once, Some(&session_block("127.0.0.1:7899", "localhost")));
        assert_eq!(once, twice);
        assert_eq!(once.matches(BLOCK_BEGIN).count(), 1, "{once}");
        // A new port replaces the old value...
        let moved = rewrite_block(&twice, Some(&session_block("127.0.0.1:9999", "localhost")));
        assert!(moved.contains("127.0.0.1:9999"), "{moved}");
        assert!(!moved.contains("7899"), "{moved}");
        // ...and removing the block leaves the user's own line untouched.
        let cleared = rewrite_block(&moved, None);
        assert_eq!(cleared, "PATH=/usr/bin\nhttp_proxy=http://old:1\n");
    }

    #[test]
    fn removing_a_block_from_an_empty_file_leaves_nothing() {
        assert!(rewrite_block(BLOCK, None).trim().is_empty());
        assert!(rewrite_block("", None).is_empty());
        assert_eq!(rewrite_block("", Some(BLOCK)), BLOCK);
    }

    #[test]
    fn a_file_without_a_trailing_newline_still_gets_a_clean_block() {
        let out = rewrite_block("PATH=/usr/bin", Some(BLOCK));
        assert_eq!(out, format!("PATH=/usr/bin\n{BLOCK}"));
    }

    #[test]
    fn the_server_is_read_back_from_our_block_only() {
        let text = "\
http_proxy=\"http://10.0.0.9:1\"
# >>> mihomo-tui proxy >>>
https_proxy=\"http://127.0.0.1:7899\"
http_proxy=\"http://127.0.0.1:7899\"
# <<< mihomo-tui proxy <<<
";
        assert_eq!(server_from_block(text).as_deref(), Some("127.0.0.1:7899"));
        assert_eq!(server_from_block("http_proxy=http://x:1\n"), None);
        assert_eq!(server_from_block(BLOCK_BEGIN), None);
    }

    #[test]
    fn writing_and_clearing_a_block_on_disk_is_reversible() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join("environment.d")
            .join("90-mihomo-tui-proxy.conf");
        write_block_at(&path, Some(BLOCK)).unwrap();
        assert!(path.is_file());
        assert_eq!(
            server_from_block(&std::fs::read_to_string(&path).unwrap()).as_deref(),
            Some("127.0.0.1:7899")
        );
        write_block_at(&path, None).unwrap();
        assert!(!path.exists(), "an emptied file is removed");
    }

    #[test]
    fn desktops_are_recognised_from_the_session_variables() {
        assert_eq!(desktop_from("GNOME"), Desktop::Gnome);
        assert_eq!(desktop_from("ubuntu:GNOME"), Desktop::Gnome);
        assert_eq!(desktop_from("pop:GNOME"), Desktop::Gnome);
        assert_eq!(desktop_from("KDE"), Desktop::Kde);
        assert_eq!(desktop_from("KDE:Plasma"), Desktop::Kde);
        assert_eq!(desktop_from("plasmawayland"), Desktop::Kde);
        assert_eq!(desktop_from("cinnamon"), Desktop::Gnome);
        assert_eq!(desktop_from("sway"), Desktop::None);
        assert_eq!(desktop_from(""), Desktop::None);
    }

    #[test]
    fn the_layer_label_says_what_actually_took() {
        let both = ProxyState {
            server: "127.0.0.1:7899".into(),
            desktop: true,
            session: true,
        };
        assert_eq!(both.layer_label(), "desktop+session");
        assert_eq!(
            ProxyState {
                desktop: true,
                session: false,
                ..both.clone()
            }
            .layer_label(),
            "desktop"
        );
        assert_eq!(
            ProxyState {
                desktop: false,
                session: true,
                ..both
            }
            .layer_label(),
            "session"
        );
    }
}
