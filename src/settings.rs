//! User settings, persisted as `<root>/settings.yaml`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::Mode;
use crate::paths::{Paths, read_optional, write_atomic_private};

pub const DEFAULT_MIXED_PORT: u16 = 7890;
pub const DEFAULT_API_PORT: u16 = 9090;
pub const DEFAULT_TEST_URL: &str = "https://www.gstatic.com/generate_204";
pub const DEFAULT_UA: &str = "clash.meta/v1.19.34";
pub const DEFAULT_IP_URL: &str = "https://ipinfo.io/json";
pub const SETTINGS_HEADER: &str = "\
# mihomo-tui settings
# Ports, the API secret and the core path are applied the next time the core starts.
";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Path to the mihomo binary. `None` means "search PATH and <root>/bin".
    pub core_path: Option<PathBuf>,
    /// Local port for the mixed (HTTP + SOCKS) inbound.
    pub mixed_port: u16,
    /// Address and port of the core's REST API. The controller always binds
    /// loopback; a remote host is accepted for an already-running core.
    pub api_host: String,
    pub api_port: u16,
    /// Bearer token for the REST API.
    pub secret: String,
    /// Mode applied when the core starts.
    pub mode: Mode,
    /// One of `debug`, `info`, `warning`, `error`.
    pub log_level: String,
    /// Expose the inbound on the LAN.
    pub allow_lan: bool,
    /// URL used for latency tests.
    pub test_url: String,
    /// Per-test timeout in milliseconds.
    pub test_timeout_ms: u64,
    /// `User-Agent` sent when downloading subscriptions.
    pub subscription_ua: String,
    /// Route subscription downloads through the local core (useful when the
    /// provider is unreachable directly).
    pub download_via_core: bool,
    /// Start the core as soon as the TUI opens.
    pub auto_start_core: bool,
    /// Stop the core when the TUI exits.
    /// Stop the core when the interface exits. Off by default: the core is
    /// spawned detached so it keeps serving after the window is closed.
    pub stop_core_on_exit: bool,
    /// Settings applied to the generated runtime config.
    pub unified_delay: bool,
    /// TUN mode. This switch is authoritative: it is written into the generated
    /// config on every apply, so the home page never lies about the state.
    pub tun: bool,
    /// Look up the egress IP for the home page (the request goes through the
    /// local core, so it shows the current node's address).
    pub ip_lookup: bool,
    /// Service used for that lookup; `ipinfo.io` and `ipapi.co` shapes are read.
    pub ip_lookup_url: String,
    /// Replace the subscription's `dns:` block with our own.
    pub dns: DnsSettings,
    /// Resolve AAAA records and allow IPv6 outbound. `None` follows the
    /// profile: writing `false` unconditionally used to switch IPv6 off for
    /// subscriptions that had deliberately enabled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipv6: Option<bool>,
    /// Parameters of the TUN device (behind the `tun mode` row).
    pub tun_detail: TunDetail,
    /// System proxy bypass list and guard.
    pub proxy: ProxyDetail,
    /// Extra inbound listeners (behind the `mixed port` row).
    pub ports: Ports,
    /// Tab the interface opens on: a `Tab` id such as `home` or `proxies`.
    pub start_tab: String,
    /// Mouse reporting. Off by default: enabling it takes the terminal's own
    /// text selection and scrollback away, which many people rely on.
    pub mouse: bool,
    /// Interface language tag; empty means "follow the system".
    #[serde(default)]
    pub language: String,
    /// Delete app log lines older than this many days; `0` keeps everything.
    pub log_retention_days: u64,
    /// Display mirror of the live system proxy state, filled in by the app.
    /// Never written to `settings.yaml`.
    #[serde(skip)]
    pub system_proxy: bool,
    /// The user asked for the daemon to start at login.
    pub autostart: bool,
    /// Colour preset (`default`, `light`, `high-contrast`).
    #[serde(default)]
    pub theme: ThemePreset,
    /// Configured remote mihomo controller endpoints.
    #[serde(default)]
    pub endpoints: Vec<RemoteEndpoint>,
    /// Active remote endpoint name (`None` means the local managed core).
    #[serde(default)]
    pub active_endpoint: Option<String>,
    /// Whether the login entry is actually installed and enabled. Filled in by
    /// the app, never written to `settings.yaml`.
    #[serde(skip)]
    pub autostart_active: bool,
}

/// Catalog key for a mode id. The id is what is stored and sent to the core.
fn mode_key(id: &str) -> &'static str {
    match id {
        "global" => "mode.global",
        "direct" => "mode.direct",
        _ => "mode.rule",
    }
}

/// Catalog key for a log level id; the id itself is the core's own vocabulary.
fn level_key(id: &str) -> &'static str {
    match id {
        "silent" => "level.silent",
        "error" => "level.error",
        "warning" => "level.warning",
        "debug" => "level.debug",
        _ => "level.info",
    }
}

/// The `dns:` block written into the generated config when the override is on.
///
/// Off by default: the subscription author chose those resolvers, and swapping
/// them changes how every domain behind the proxy resolves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DnsSettings {
    pub enabled: bool,
    /// `fake-ip` or `redir-host`.
    pub enhanced_mode: String,
    pub nameserver: Vec<String>,
    pub fallback: Vec<String>,
    pub fake_ip_range: String,
    pub fake_ip_filter: Vec<String>,
}

impl Default for DnsSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            enhanced_mode: "fake-ip".to_string(),
            // Domestic DoH first, overseas as fallback: a plain UDP resolver is
            // the first thing a captive portal or a hotel network breaks.
            nameserver: vec![
                "https://doh.pub/dns-query".to_string(),
                "https://dns.alidns.com/dns-query".to_string(),
            ],
            fallback: vec![
                "https://1.1.1.1/dns-query".to_string(),
                "tls://8.8.4.4".to_string(),
            ],
            fake_ip_range: "198.18.0.1/16".to_string(),
            fake_ip_filter: vec![
                "+.lan".to_string(),
                "+.local".to_string(),
                "+.msftconnecttest.com".to_string(),
                "+.msftncsi.com".to_string(),
                "localhost.zone".to_string(),
            ],
        }
    }
}

/// TUN parameters behind the toggle.
/// Everything unset by default: a profile that already configures TUN keeps its
/// own values, which is why the desktop client hides these behind a dialog.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TunDetail {
    /// `None` keeps whatever the profile asked for.
    pub stack: Option<String>,
    pub device: Option<String>,
    pub mtu: Option<u16>,
    pub auto_route: Option<bool>,
}

impl TunDetail {
    /// One-line summary for the card row.
    pub fn summary(&self) -> String {
        let stack = self.stack.as_deref().unwrap_or("profile");
        let mut parts = vec![stack.to_string()];
        if let Some(mtu) = self.mtu {
            parts.push(format!("mtu {mtu}"));
        }
        if let Some(route) = self.auto_route {
            parts.push(format!("route {}", if route { "on" } else { "off" }));
        }
        parts.join(" · ")
    }
}

/// System proxy parameters: bypass list and the guard that puts the proxy back
/// when another application changes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxyDetail {
    /// Extra bypass entries on top of the built-in loopback/LAN defaults.
    pub bypass: Vec<String>,
    pub guard: bool,
    pub guard_seconds: u64,
}

impl Default for ProxyDetail {
    fn default() -> Self {
        Self {
            bypass: Vec::new(),
            guard: false,
            guard_seconds: 30,
        }
    }
}

/// Extra inbound listeners. `0` means off.
/// `0` means "leave the profile alone" for that listener.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ports {
    pub socks: u16,
    pub http: u16,
    pub redir: u16,
    pub tproxy: u16,
}

impl DnsSettings {
    /// One-line summary for the settings row.
    pub fn summary(&self) -> String {
        if !self.enabled {
            return "off".to_string();
        }
        format!(
            "{} · {} + {} servers",
            self.enhanced_mode,
            self.nameserver.len(),
            self.fallback.len()
        )
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            core_path: None,
            mixed_port: DEFAULT_MIXED_PORT,
            api_host: "127.0.0.1".to_string(),
            api_port: DEFAULT_API_PORT,
            secret: new_secret(),
            mode: Mode::Rule,
            log_level: "info".to_string(),
            allow_lan: false,
            test_url: DEFAULT_TEST_URL.to_string(),
            test_timeout_ms: 5000,
            subscription_ua: DEFAULT_UA.to_string(),
            download_via_core: false,
            auto_start_core: true,
            stop_core_on_exit: false,
            unified_delay: true,
            tun: false,
            ip_lookup: true,
            ip_lookup_url: DEFAULT_IP_URL.to_string(),
            dns: DnsSettings::default(),
            ipv6: None,
            tun_detail: TunDetail::default(),
            proxy: ProxyDetail::default(),
            ports: Ports::default(),
            // A tab id, not its title: titles are translated now.
            start_tab: "home".to_string(),
            mouse: false,
            language: String::new(),
            log_retention_days: 7,
            system_proxy: false,
            autostart: false,
            theme: ThemePreset::Default,
            endpoints: Vec::new(),
            active_endpoint: None,
            autostart_active: false,
        }
    }
}

impl Settings {
    /// Load settings, creating a default file on first run.
    pub fn load(paths: &Paths) -> Result<Self> {
        let Some(text) = read_optional(&paths.settings_file)? else {
            let settings = Self::default();
            settings.save(&paths.settings_file)?;
            return Ok(settings);
        };
        let mut settings: Self = serde_yaml_ng::from_str(&text)
            .with_context(|| format!("cannot parse {}", paths.settings_file.display()))?;
        if settings.secret.trim().is_empty() {
            settings.secret = new_secret();
        }
        settings.normalize();
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let body = serde_yaml_ng::to_string(self).context("cannot serialize settings")?;
        write_atomic_private(path, &format!("{SETTINGS_HEADER}\n{body}"))
    }

    /// Clamp values that would make the core refuse to start.
    pub fn normalize(&mut self) {
        self.api_host = self.api_host.trim().to_string();
        if self.api_host.is_empty() {
            self.api_host = "127.0.0.1".to_string();
        }
        if self.mixed_port == 0 {
            self.mixed_port = DEFAULT_MIXED_PORT;
        }
        if self.api_port == 0 || self.api_port == self.mixed_port {
            self.api_port = DEFAULT_API_PORT;
            if self.api_port == self.mixed_port {
                self.api_port = self.mixed_port.saturating_add(1);
            }
        }
        if self.test_timeout_ms < 500 {
            self.test_timeout_ms = 500;
        }
        if self.test_url.trim().is_empty() {
            self.test_url = DEFAULT_TEST_URL.to_string();
        }
        if self.subscription_ua.trim().is_empty() {
            self.subscription_ua = DEFAULT_UA.to_string();
        }
        self.secret = self.secret.trim().to_string();
        if self.secret.is_empty() {
            self.secret = new_secret();
        }
        if !matches!(
            self.log_level.as_str(),
            "debug" | "info" | "warning" | "error"
        ) {
            self.log_level = "info".to_string();
        }
    }

    pub fn api_base(&self) -> String {
        if let Some(ep) = self.current_endpoint() {
            let addr = ep.api_address.trim();
            if addr.starts_with("http://") || addr.starts_with("https://") {
                return addr.trim_end_matches('/').to_string();
            }
            return format!("http://{addr}");
        }
        format!("http://{}:{}", self.api_host, self.api_port)
    }

    pub fn current_endpoint(&self) -> Option<&RemoteEndpoint> {
        let name = self.active_endpoint.as_deref()?;
        self.endpoints.iter().find(|ep| ep.name == name)
    }

    pub fn effective_secret(&self) -> &str {
        self.current_endpoint()
            .map(|ep| ep.secret.as_str())
            .unwrap_or(self.secret.as_str())
    }

    pub fn api_timeout(&self) -> Duration {
        Duration::from_millis(4000)
    }

    /// Resolve the core binary: explicit setting, bundled location, then PATH.
    pub fn resolve_core(&self, paths: &Paths) -> Option<PathBuf> {
        if let Some(path) = &self.core_path {
            return Some(path.clone()).filter(|path| path.is_file());
        }
        crate::paths::bundled_core_candidates(&paths.root)
            .into_iter()
            .find(|path| path.is_file())
            .or_else(|| which(crate::paths::core_binary_name()))
    }

    /// Values worth showing in the status/header line.
    pub fn summary(&self) -> String {
        format!(
            "mixed :{} · api {}:{}",
            self.mixed_port, self.api_host, self.api_port
        )
    }
}

/// Visual colour preset for dark, light, or high-contrast terminals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreset {
    #[default]
    Default,
    Light,
    HighContrast,
}

impl ThemePreset {
    pub const ALL: [&'static str; 3] = ["default", "light", "high-contrast"];

    pub fn id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Light => "light",
            Self::HighContrast => "high-contrast",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "high-contrast" | "high_contrast" => Self::HighContrast,
            _ => Self::Default,
        }
    }

    pub fn label_key(id: &str) -> &'static str {
        match id {
            "light" => "theme.light",
            "high-contrast" => "theme.high_contrast",
            _ => "theme.default",
        }
    }
}

/// A saved remote mihomo external-controller endpoint (e.g. OpenWrt / Docker).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteEndpoint {
    pub name: String,
    pub api_address: String,
    pub secret: String,
}

/// Which card a setting belongs to. Cards are the first navigation level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingCard {
    System,
    Kernel,
    App,
    Advanced,
}

impl SettingCard {
    pub const ALL: [Self; 4] = [Self::System, Self::Kernel, Self::App, Self::Advanced];

    pub fn title(self) -> &'static str {
        let key = match self {
            Self::System => "card.system",
            Self::Kernel => "card.kernel",
            Self::App => "card.app",
            Self::Advanced => "card.advanced",
        };
        crate::i18n::t(key)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|card| *card == self).unwrap_or(0)
    }

    /// The fields of this card, in display order.
    pub fn fields(self) -> &'static [SettingField] {
        match self {
            // What takes over the machine.
            Self::System => &[SettingField::Tun, SettingField::SystemProxy],
            // What the core runs with.
            Self::Kernel => &[
                SettingField::CorePath,
                SettingField::MixedPort,
                SettingField::ApiAddress,
                SettingField::Secret,
                SettingField::RotateSecret,
                SettingField::RemoteEndpoints,
                SettingField::AllowLan,
                SettingField::IpV6,
                SettingField::UnifiedDelay,
                SettingField::LogLevel,
                SettingField::Mode,
                SettingField::DnsOverride,
            ],
            // How this interface behaves.
            Self::App => &[
                SettingField::Language,
                SettingField::Theme,
                SettingField::Mouse,
                SettingField::AutoStartCore,
                SettingField::StopCoreOnExit,
                SettingField::DownloadViaCore,
                SettingField::StartPage,
                SettingField::TestUrl,
                SettingField::TestTimeout,
                SettingField::IpLookup,
                SettingField::IpLookupUrl,
                SettingField::SubscriptionUa,
            ],
            // Diagnostics and the version.
            Self::Advanced => &[
                SettingField::EffectiveConfig,
                SettingField::ExportDiagnostics,
                SettingField::Autostart,
                SettingField::LogRetention,
                SettingField::Version,
            ],
        }
    }
}

/// How a setting is edited once the cursor is on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// `Enter` flips it in place.
    Toggle,
    /// `Enter` opens a small list of options.
    Choice,
    /// `Enter` opens the text dialog.
    Text,
    /// `Enter` runs a command instead of editing a value.
    Action,
    /// Read-only; shows a value and does nothing on `Enter`.
    Static,
}

/// Shown in a details popup for "do not override the profile".
pub const PROFILE_VALUE: &str = "(profile)";

/// Split a comma separated list, dropping blanks.
fn split_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

fn port_or_off(port: u16) -> String {
    if port == 0 {
        PROFILE_VALUE.to_string()
    } else {
        port.to_string()
    }
}

fn parse_port_or_off(raw: &str) -> Result<u16, String> {
    let raw = raw.trim();
    if raw.is_empty() || raw == PROFILE_VALUE || raw.eq_ignore_ascii_case("off") {
        return Ok(0);
    }
    raw.parse::<u16>()
        .map_err(|_| crate::i18n::t("error.port_or_profile").to_string())
}

/// Static description of the DNS override popup.
pub static DNS_PANEL: [PanelRow; 6] = [
    PanelRow {
        label: "enabled",
        kind: FieldKind::Toggle,
        get: |settings| yes_no(settings.dns.enabled),
        set: |settings, raw| {
            settings.dns.enabled = parse_bool(raw)?;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "mode",
        kind: FieldKind::Choice,
        get: |settings| settings.dns.enhanced_mode.clone(),
        set: |settings, raw| {
            if !["fake-ip", "redir-host"].contains(&raw) {
                return Err(crate::i18n::t("error.enhanced_mode").to_string());
            }
            settings.dns.enhanced_mode = raw.to_string();
            Ok(())
        },
        options: &["fake-ip", "redir-host"],
    },
    PanelRow {
        label: "nameserver",
        kind: FieldKind::Text,
        get: |settings| settings.dns.nameserver.join(", "),
        set: |settings, raw| {
            let list = split_list(raw);
            if list.is_empty() {
                return Err(crate::i18n::t("error.nameserver").to_string());
            }
            settings.dns.nameserver = list;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "fallback",
        kind: FieldKind::Text,
        get: |settings| settings.dns.fallback.join(", "),
        set: |settings, raw| {
            settings.dns.fallback = split_list(raw);
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "fake-ip range",
        kind: FieldKind::Text,
        get: |settings| settings.dns.fake_ip_range.clone(),
        set: |settings, raw| {
            if !raw.contains('/') {
                return Err(crate::i18n::t("error.cidr").to_string());
            }
            settings.dns.fake_ip_range = raw.to_string();
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "fake-ip filter",
        kind: FieldKind::Text,
        get: |settings| settings.dns.fake_ip_filter.join(", "),
        set: |settings, raw| {
            settings.dns.fake_ip_filter = split_list(raw);
            Ok(())
        },
        options: &[],
    },
];

/// Static description of the TUN popup.
pub static TUN_PANEL: [PanelRow; 5] = [
    PanelRow {
        label: "enabled",
        kind: FieldKind::Toggle,
        get: |settings| yes_no(settings.tun),
        set: |settings, raw| {
            settings.tun = parse_bool(raw)?;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "stack",
        kind: FieldKind::Choice,
        get: |settings| {
            settings
                .tun_detail
                .stack
                .clone()
                .unwrap_or_else(|| PROFILE_VALUE.to_string())
        },
        set: |settings, raw| {
            settings.tun_detail.stack = match raw {
                PROFILE_VALUE => None,
                "mixed" | "gvisor" | "system" => Some(raw.to_string()),
                _ => return Err(crate::i18n::t("error.stack").to_string()),
            };
            Ok(())
        },
        options: &[PROFILE_VALUE, "mixed", "gvisor", "system"],
    },
    PanelRow {
        label: "device",
        kind: FieldKind::Text,
        get: |settings| {
            settings
                .tun_detail
                .device
                .clone()
                .unwrap_or_else(|| PROFILE_VALUE.to_string())
        },
        set: |settings, raw| {
            settings.tun_detail.device = match raw {
                "" | PROFILE_VALUE => None,
                other => Some(other.to_string()),
            };
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "mtu",
        kind: FieldKind::Text,
        get: |settings| match settings.tun_detail.mtu {
            Some(mtu) => mtu.to_string(),
            None => PROFILE_VALUE.to_string(),
        },
        set: |settings, raw| {
            settings.tun_detail.mtu = if raw.is_empty() || raw == PROFILE_VALUE {
                None
            } else {
                Some(
                    raw.parse::<u16>()
                        .map_err(|_| crate::i18n::t("error.mtu").to_string())?,
                )
            };
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "auto route",
        kind: FieldKind::Choice,
        get: |settings| match settings.tun_detail.auto_route {
            Some(true) => "on".to_string(),
            Some(false) => "off".to_string(),
            None => PROFILE_VALUE.to_string(),
        },
        set: |settings, raw| {
            settings.tun_detail.auto_route = match raw {
                PROFILE_VALUE => None,
                "on" => Some(true),
                "off" => Some(false),
                _ => return Err(crate::i18n::t("error.follow").to_string()),
            };
            Ok(())
        },
        options: &[PROFILE_VALUE, "on", "off"],
    },
];

/// Static description of the system proxy popup.
pub static PROXY_PANEL: [PanelRow; 4] = [
    PanelRow {
        label: "enabled",
        kind: FieldKind::Toggle,
        get: |settings| yes_no(settings.system_proxy),
        set: |settings, raw| {
            settings.system_proxy = parse_bool(raw)?;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "bypass",
        kind: FieldKind::Text,
        get: |settings| settings.proxy.bypass.join(", "),
        set: |settings, raw| {
            settings.proxy.bypass = split_list(raw);
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "proxy guard",
        kind: FieldKind::Toggle,
        get: |settings| yes_no(settings.proxy.guard),
        set: |settings, raw| {
            settings.proxy.guard = parse_bool(raw)?;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "guard interval",
        kind: FieldKind::Text,
        get: |settings| format!("{}s", settings.proxy.guard_seconds),
        set: |settings, raw| {
            let seconds = raw
                .trim_end_matches('s')
                .trim()
                .parse::<u64>()
                .map_err(|_| crate::i18n::t("error.seconds").to_string())?;
            if seconds < 5 {
                return Err(crate::i18n::t("error.min_seconds").to_string());
            }
            settings.proxy.guard_seconds = seconds;
            Ok(())
        },
        options: &[],
    },
];

/// Static description of the port popup (0 turns a listener off).
pub static PORTS_PANEL: [PanelRow; 5] = [
    PanelRow {
        label: "mixed port",
        kind: FieldKind::Text,
        get: |settings| settings.mixed_port.to_string(),
        set: |settings, raw| {
            settings.mixed_port = parse_port(raw)?;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "socks port",
        kind: FieldKind::Text,
        get: |settings| port_or_off(settings.ports.socks),
        set: |settings, raw| {
            settings.ports.socks = parse_port_or_off(raw)?;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "http port",
        kind: FieldKind::Text,
        get: |settings| port_or_off(settings.ports.http),
        set: |settings, raw| {
            settings.ports.http = parse_port_or_off(raw)?;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "redir port",
        kind: FieldKind::Text,
        get: |settings| port_or_off(settings.ports.redir),
        set: |settings, raw| {
            settings.ports.redir = parse_port_or_off(raw)?;
            Ok(())
        },
        options: &[],
    },
    PanelRow {
        label: "tproxy port",
        kind: FieldKind::Text,
        get: |settings| port_or_off(settings.ports.tproxy),
        set: |settings, raw| {
            settings.ports.tproxy = parse_port_or_off(raw)?;
            Ok(())
        },
        options: &[],
    },
];

/// What a details popup shows.
#[derive(Clone, Copy)]
pub enum PanelRows {
    /// A fixed table of rows.
    Detail(&'static [PanelRow]),
    /// No popup: the row is adjusted in place.
    None,
}

/// One row of a details popup.
///
/// Panels are data, not an enum: adding a knob means adding one entry to a
/// static array here, and the popup, the editor and the persistence all follow.
pub struct PanelRow {
    pub label: &'static str,
    pub kind: FieldKind,
    pub get: fn(&Settings) -> String,
    pub set: fn(&mut Settings, &str) -> Result<(), String>,
    /// Non-empty for `Choice` rows.
    pub options: &'static [&'static str],
}

/// One editable row in the settings tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingField {
    CorePath,
    MixedPort,
    ApiAddress,
    Secret,
    Mode,
    LogLevel,
    AllowLan,
    TestUrl,
    TestTimeout,
    UnifiedDelay,
    Tun,
    IpLookup,
    IpLookupUrl,
    SubscriptionUa,
    DownloadViaCore,
    AutoStartCore,
    StopCoreOnExit,
    /// Replace the subscription's DNS block with the one configured in the
    /// (toggle + details) popup.
    DnsOverride,
    /// Toggle for `ipv6`.
    IpV6,
    /// Runtime state of the system proxy; `Enter` toggles it like `p`.
    SystemProxy,
    /// Which tab the interface opens on.
    StartPage,
    /// How long app logs are kept.
    LogRetention,
    /// Show the generated runtime config.
    EffectiveConfig,
    /// Write a diagnostics report next to the config.
    ExportDiagnostics,
    /// Interface language tag (`en`, `zh-CN`, `ja`).
    Language,
    /// Mouse reporting on/off.
    Mouse,
    /// Version of the interface and of the core on disk.
    Version,
    /// Install or remove the login entry that runs `mihomo-tui daemon`.
    Autostart,
    /// Visual colour preset (`default`, `light`, `high-contrast`).
    Theme,
    /// Switch between the local core and saved remote controllers.
    RemoteEndpoints,
    /// Regenerate the API secret with OS CSPRNG and reload the core.
    RotateSecret,
}

impl SettingField {
    /// What `Enter` opens on this row.
    ///
    /// A `Toggle` flips where it stands and a `Choice` opens its list under the
    /// row; the four grouped settings open a details popup with their knobs;
    /// `Text` opens the input dialog; `Action` runs a command. The card itself
    /// only ever displays state.
    pub fn panel(self) -> PanelRows {
        match self {
            Self::DnsOverride => PanelRows::Detail(&DNS_PANEL),
            Self::Tun => PanelRows::Detail(&TUN_PANEL),
            Self::SystemProxy => PanelRows::Detail(&PROXY_PANEL),
            Self::MixedPort => PanelRows::Detail(&PORTS_PANEL),
            _ => PanelRows::None,
        }
    }

    /// The card this field is shown on.
    pub fn card(self) -> SettingCard {
        SettingCard::ALL
            .iter()
            .copied()
            .find(|card| card.fields().contains(&self))
            .unwrap_or(SettingCard::Kernel)
    }

    pub fn kind(self) -> FieldKind {
        match self {
            Self::Mode | Self::LogLevel | Self::Language | Self::Theme => FieldKind::Choice,
            Self::AllowLan
            | Self::UnifiedDelay
            | Self::Tun
            | Self::IpLookup
            | Self::DownloadViaCore
            | Self::AutoStartCore
            | Self::StopCoreOnExit
            | Self::DnsOverride
            | Self::IpV6
            | Self::SystemProxy
            | Self::Mouse => FieldKind::Toggle,
            Self::EffectiveConfig
            | Self::ExportDiagnostics
            | Self::Autostart
            | Self::RemoteEndpoints
            | Self::RotateSecret => FieldKind::Action,
            Self::Version => FieldKind::Static,
            _ => FieldKind::Text,
        }
    }

    /// The values a `Choice` field can take, in cycle order.
    pub fn options(self) -> &'static [&'static str] {
        match self {
            Self::Mode => &["rule", "global", "direct"],
            Self::LogLevel => &["silent", "error", "warning", "info", "debug"],
            Self::Language => crate::i18n::TAGS,
            Self::Theme => &ThemePreset::ALL,
            _ => &[],
        }
    }

    /// The labels shown in the option list, in the same order as
    /// [`Self::options`]. The stored value is always the id, never this text.
    pub fn option_labels(self) -> Vec<&'static str> {
        self.options()
            .iter()
            .map(|option| match self {
                Self::Mode => crate::i18n::t(mode_key(option)),
                Self::LogLevel => crate::i18n::t(level_key(option)),
                // The list shows the language's own name, never its tag.
                Self::Language => crate::i18n::display_name(option),
                Self::Theme => crate::i18n::t(ThemePreset::label_key(option)),
                _ => crate::i18n::t("hint.confirm"),
            })
            .collect()
    }

    /// Where the current value sits in [`Self::options`].
    pub fn choice_index(self, settings: &Settings) -> usize {
        let current = match self {
            Self::Mode => settings.mode.id(),
            Self::LogLevel => settings.log_level.as_str(),
            Self::Language => settings.language.as_str(),
            Self::Theme => settings.theme.id(),
            _ => return 0,
        };
        self.options()
            .iter()
            .position(|option| *option == current)
            .unwrap_or(0)
    }

    /// Apply the option at `index`. Returns whether anything changed.
    pub fn apply_choice(self, settings: &mut Settings, index: usize) -> bool {
        let Some(option) = self.options().get(index).copied() else {
            return false;
        };
        match self {
            Self::Mode => match Mode::parse(option) {
                Some(mode) if mode != settings.mode => {
                    settings.mode = mode;
                    true
                }
                _ => false,
            },
            Self::LogLevel => {
                if settings.log_level == option {
                    false
                } else {
                    settings.log_level = option.to_string();
                    true
                }
            }
            Self::Language => {
                if settings.language == option {
                    false
                } else {
                    settings.language = option.to_string();
                    true
                }
            }
            Self::Theme => {
                let next = ThemePreset::parse(option);
                if settings.theme == next {
                    false
                } else {
                    settings.theme = next;
                    true
                }
            }
            _ => false,
        }
    }

    /// The row label, in the active language. Kept short: the card gives it a
    /// fixed column, so every language ships a `.short` key.
    pub fn label(self) -> &'static str {
        crate::i18n::t(self.short_key())
    }

    /// Catalog key for the short label.
    pub fn short_key(self) -> &'static str {
        match self {
            Self::CorePath => "field.core_path.short",
            Self::MixedPort => "field.mixed_port.short",
            Self::ApiAddress => "field.api_address.short",
            Self::Secret => "field.secret.short",
            Self::Mode => "field.mode.short",
            Self::LogLevel => "field.log_level.short",
            Self::AllowLan => "field.allow_lan.short",
            Self::TestUrl => "field.test_url.short",
            Self::TestTimeout => "field.timeout_ms.short",
            Self::UnifiedDelay => "field.delay.short",
            Self::Tun => "field.tun_mode.short",
            Self::IpLookup => "field.ip_lookup.short",
            Self::IpLookupUrl => "field.lookup_url.short",
            Self::SubscriptionUa => "field.user_agent.short",
            Self::DownloadViaCore => "field.via_core.short",
            Self::AutoStartCore => "field.start_with_tui.short",
            Self::StopCoreOnExit => "field.stop_on_exit.short",
            Self::DnsOverride => "field.dns_override.short",
            Self::IpV6 => "field.ipv6.short",
            Self::SystemProxy => "field.system_proxy.short",
            Self::StartPage => "field.start_page.short",
            Self::LogRetention => "field.log_retention.short",
            Self::EffectiveConfig => "field.runtime_config.short",
            Self::ExportDiagnostics => "field.diagnostics.short",
            Self::Autostart => "field.start_at_login.short",
            Self::Theme => "field.theme.short",
            Self::RemoteEndpoints => "field.endpoints.short",
            Self::RotateSecret => "field.rotate_secret.short",
            Self::Language => "field.language.short",
            Self::Mouse => "field.mouse.short",
            Self::Version => "field.version.short",
        }
    }

    /// The full name, for dialog titles where there is room to be explicit.
    pub fn name(self) -> &'static str {
        crate::i18n::t(self.name_key())
    }

    /// Catalog key for the full name.
    pub fn name_key(self) -> &'static str {
        match self {
            Self::CorePath => "field.core_path.name",
            Self::MixedPort => "field.mixed_port.name",
            Self::ApiAddress => "field.api_address.name",
            Self::Secret => "field.secret.name",
            Self::Mode => "field.mode.name",
            Self::LogLevel => "field.log_level.name",
            Self::AllowLan => "field.allow_lan.name",
            Self::TestUrl => "field.test_url.name",
            Self::TestTimeout => "field.timeout_ms.name",
            Self::UnifiedDelay => "field.delay.name",
            Self::Tun => "field.tun_mode.name",
            Self::IpLookup => "field.ip_lookup.name",
            Self::IpLookupUrl => "field.lookup_url.name",
            Self::SubscriptionUa => "field.user_agent.name",
            Self::DownloadViaCore => "field.via_core.name",
            Self::AutoStartCore => "field.start_with_tui.name",
            Self::StopCoreOnExit => "field.stop_on_exit.name",
            Self::DnsOverride => "field.dns_override.name",
            Self::IpV6 => "field.ipv6.name",
            Self::SystemProxy => "field.system_proxy.name",
            Self::StartPage => "field.start_page.name",
            Self::LogRetention => "field.log_retention.name",
            Self::EffectiveConfig => "field.runtime_config.name",
            Self::ExportDiagnostics => "field.diagnostics.name",
            Self::Autostart => "field.start_at_login.name",
            Self::Theme => "field.theme.name",
            Self::RemoteEndpoints => "field.endpoints.name",
            Self::RotateSecret => "field.rotate_secret.name",
            Self::Language => "field.language.name",
            Self::Mouse => "field.mouse.name",
            Self::Version => "field.version.name",
        }
    }
    pub fn is_toggle(self) -> bool {
        self.kind() == FieldKind::Toggle
    }

    /// The longer explanation behind `i`, or `None` where the label says it all.
    ///
    /// The text lives in the language catalogs; this only names the key. Rows
    /// without a key keep the card quiet and `i` does nothing.
    pub fn explain(self) -> Option<&'static str> {
        self.explain_key().map(crate::i18n::t)
    }

    /// Catalog key for [`Self::explain`].
    pub fn explain_key(self) -> Option<&'static str> {
        let key = match self {
            Self::CorePath => "field.core_path.explain",
            Self::MixedPort => "field.mixed_port.explain",
            Self::ApiAddress => "field.api_address.explain",
            Self::Secret => "field.secret.explain",
            Self::Mode => "field.mode.explain",
            Self::LogLevel => "field.log_level.explain",
            Self::AllowLan => "field.allow_lan.explain",
            Self::TestUrl => "field.test_url.explain",
            Self::TestTimeout => "field.timeout_ms.explain",
            Self::UnifiedDelay => "field.delay.explain",
            Self::Tun => "field.tun_mode.explain",
            Self::IpLookup => "field.ip_lookup.explain",
            Self::IpLookupUrl => "field.lookup_url.explain",
            Self::SubscriptionUa => "field.user_agent.explain",
            Self::DownloadViaCore => "field.via_core.explain",
            Self::AutoStartCore => "field.start_with_tui.explain",
            Self::StopCoreOnExit => "field.stop_on_exit.explain",
            Self::DnsOverride => "field.dns_override.explain",
            Self::IpV6 => "field.ipv6.explain",
            Self::SystemProxy => "field.system_proxy.explain",
            Self::StartPage => "field.start_page.explain",
            Self::LogRetention => "field.log_retention.explain",
            Self::EffectiveConfig => "field.runtime_config.explain",
            Self::ExportDiagnostics => "field.diagnostics.explain",
            Self::Autostart => "field.start_at_login.explain",
            Self::Theme => "field.theme.explain",
            Self::RemoteEndpoints => "field.endpoints.explain",
            Self::RotateSecret => "field.rotate_secret.explain",
            Self::Language => "field.language.explain",
            Self::Mouse => "field.mouse.explain",
            // The version is self-evident.
            Self::Version => return None,
        };
        Some(key)
    }
    pub fn value(self, settings: &Settings) -> String {
        match self {
            Self::CorePath => settings
                .core_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "(auto)".to_string()),
            Self::MixedPort => settings.mixed_port.to_string(),
            Self::ApiAddress => format!("{}:{}", settings.api_host, settings.api_port),
            Self::Secret => mask_secret(&settings.secret),
            Self::Mode => settings.mode.label().to_string(),
            Self::LogLevel => crate::i18n::t(level_key(&settings.log_level)).to_string(),
            Self::Language => crate::i18n::display_name(&settings.language).to_string(),
            Self::Theme => crate::i18n::t(ThemePreset::label_key(settings.theme.id())).to_string(),
            Self::RemoteEndpoints => settings
                .active_endpoint
                .clone()
                .unwrap_or_else(|| crate::i18n::t("endpoint.local").to_string()),
            Self::RotateSecret => crate::i18n::t("field.rotate_secret.action").to_string(),
            Self::Mouse => yes_no(settings.mouse),
            Self::AllowLan => yes_no(settings.allow_lan),
            Self::TestUrl => settings.test_url.clone(),
            Self::TestTimeout => settings.test_timeout_ms.to_string(),
            Self::UnifiedDelay => yes_no(settings.unified_delay),
            Self::Tun => yes_no(settings.tun),
            Self::IpLookup => yes_no(settings.ip_lookup),
            Self::IpLookupUrl => settings.ip_lookup_url.clone(),
            Self::SubscriptionUa => settings.subscription_ua.clone(),
            Self::DownloadViaCore => yes_no(settings.download_via_core),
            Self::AutoStartCore => yes_no(settings.auto_start_core),
            Self::StopCoreOnExit => yes_no(settings.stop_core_on_exit),
            Self::DnsOverride => settings.dns.summary(),
            Self::IpV6 => match settings.ipv6 {
                None => "follow".to_string(),
                Some(value) => yes_no(value),
            },
            // Filled in by the controller from the live proxy state; the model
            // has no opinion about it.
            Self::SystemProxy => yes_no(settings.system_proxy),
            // The stored value is a tab id; show the title in the current language.
            Self::StartPage => crate::protocol::Tab::ALL
                .iter()
                .find(|tab| tab.matches_name(&settings.start_tab))
                .map(|tab| tab.title().to_string())
                .unwrap_or_else(|| settings.start_tab.clone()),
            Self::EffectiveConfig => "press Enter".to_string(),
            Self::ExportDiagnostics => "press Enter".to_string(),
            Self::Autostart => match (settings.autostart_active, settings.autostart) {
                (true, _) => "on".to_string(),
                (false, true) => "on · not installed".to_string(),
                (false, false) => "off".to_string(),
            },
            Self::Version => format!("v{}", env!("CARGO_PKG_VERSION")),
            Self::LogRetention => match settings.log_retention_days {
                0 => "forever".to_string(),
                days => crate::i18n::t_count("count.day", days as usize),
            },
        }
    }

    /// Apply a text value. Returns an error message when the value is invalid.
    pub fn apply_text(self, settings: &mut Settings, raw: &str) -> Result<(), String> {
        let raw = raw.trim();
        match self {
            Self::CorePath => {
                if raw.is_empty() || raw == "(auto)" {
                    settings.core_path = None;
                } else {
                    let path = PathBuf::from(raw);
                    if !path.is_file() {
                        return Err(format!("{} is not a file", path.display()));
                    }
                    settings.core_path = Some(path);
                }
            }
            Self::MixedPort => settings.mixed_port = parse_port(raw)?,
            Self::ApiAddress => {
                let (host, port) = raw
                    .rsplit_once(':')
                    .ok_or_else(|| "expected host:port".to_string())?;
                if host.trim().is_empty() {
                    return Err(crate::i18n::t("error.host").to_string());
                }
                settings.api_host = host.trim().to_string();
                settings.api_port = parse_port(port)?;
                if settings.api_port == settings.mixed_port {
                    return Err(crate::i18n::t("error.api_port").to_string());
                }
            }
            Self::Secret => {
                if raw.is_empty() {
                    return Err(crate::i18n::t("error.secret").to_string());
                }
                settings.secret = raw.to_string();
            }
            Self::Mode => {
                settings.mode =
                    Mode::parse(raw).ok_or_else(|| "use rule, global or direct".to_string())?;
            }
            Self::LogLevel => {
                let level = raw.to_ascii_lowercase();
                if !matches!(level.as_str(), "debug" | "info" | "warning" | "error") {
                    return Err(crate::i18n::t("error.level").to_string());
                }
                settings.log_level = level;
            }
            Self::AllowLan => settings.allow_lan = parse_bool(raw)?,
            Self::TestUrl => {
                if !(raw.starts_with("http://") || raw.starts_with("https://")) {
                    return Err(crate::i18n::t("error.url").to_string());
                }
                settings.test_url = raw.to_string();
            }
            Self::TestTimeout => {
                let millis: u64 = raw
                    .parse()
                    .map_err(|_| crate::i18n::t("error.number").to_string())?;
                if !(500..=60_000).contains(&millis) {
                    return Err(crate::i18n::t("error.timeout").to_string());
                }
                settings.test_timeout_ms = millis;
            }
            Self::UnifiedDelay => settings.unified_delay = parse_bool(raw)?,
            Self::Tun => settings.tun = parse_bool(raw)?,
            Self::IpLookup => settings.ip_lookup = parse_bool(raw)?,
            Self::IpLookupUrl => {
                if !(raw.starts_with("http://") || raw.starts_with("https://")) {
                    return Err(crate::i18n::t("error.url").to_string());
                }
                settings.ip_lookup_url = raw.to_string();
            }
            Self::SubscriptionUa => settings.subscription_ua = raw.to_string(),
            Self::DownloadViaCore => settings.download_via_core = parse_bool(raw)?,
            Self::AutoStartCore => settings.auto_start_core = parse_bool(raw)?,
            Self::StopCoreOnExit => settings.stop_core_on_exit = parse_bool(raw)?,
            Self::DnsOverride => settings.dns.enabled = parse_bool(raw)?,
            Self::IpV6 => settings.ipv6 = parse_optional_bool(raw)?,
            Self::Mouse => settings.mouse = parse_bool(raw)?,
            Self::SystemProxy => settings.system_proxy = parse_bool(raw)?,
            Self::StartPage => {
                let tab = crate::protocol::Tab::ALL
                    .iter()
                    .find(|tab| tab.matches_name(raw))
                    .ok_or_else(|| {
                        crate::i18n::t_args(
                            "error.start_page",
                            &[(
                                "tabs",
                                &crate::protocol::Tab::ALL
                                    .iter()
                                    .map(|tab| tab.id())
                                    .collect::<Vec<_>>()
                                    .join(", "),
                            )],
                        )
                    })?;
                // The id is the stable form; the title changes with the language.
                settings.start_tab = tab.id().to_string();
            }
            // The language is picked from a list, never typed.
            Self::Language => {
                return Err(crate::i18n::t("error.pick_from_list").to_string());
            }
            Self::EffectiveConfig
            | Self::ExportDiagnostics
            | Self::Version
            | Self::Autostart
            | Self::Theme
            | Self::RemoteEndpoints
            | Self::RotateSecret => {
                return Err(crate::i18n::t("error.read_only").to_string());
            }
            Self::LogRetention => {
                let days = raw
                    .trim_end_matches("days")
                    .trim()
                    .trim_end_matches('d')
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| crate::i18n::t("error.days").to_string())?;
                settings.log_retention_days = days;
            }
        }
        Ok(())
    }

    /// Flip a boolean field; returns false when the field is not a toggle.
    pub fn toggle(self, settings: &mut Settings) -> bool {
        // `ipv6` has three states: the profile decides, or we do.
        if self == Self::IpV6 {
            settings.ipv6 = match settings.ipv6 {
                None => Some(true),
                Some(true) => Some(false),
                Some(false) => None,
            };
            return true;
        }
        let target = match self {
            Self::AllowLan => &mut settings.allow_lan,
            Self::UnifiedDelay => &mut settings.unified_delay,
            Self::Tun => &mut settings.tun,
            Self::Mouse => &mut settings.mouse,
            Self::IpLookup => &mut settings.ip_lookup,
            Self::DownloadViaCore => &mut settings.download_via_core,
            Self::AutoStartCore => &mut settings.auto_start_core,
            Self::StopCoreOnExit => &mut settings.stop_core_on_exit,
            Self::DnsOverride => &mut settings.dns.enabled,
            Self::SystemProxy => &mut settings.system_proxy,
            Self::StartPage => return false,
            Self::LogRetention => return false,
            _ => return false,
        };
        *target = !*target;
        true
    }
}

fn parse_port(raw: &str) -> Result<u16, String> {
    let port: u16 = raw
        .parse()
        .map_err(|_| crate::i18n::t("error.port").to_string())?;
    if port == 0 {
        return Err(crate::i18n::t("error.zero_port").to_string());
    }
    Ok(port)
}

fn parse_bool(raw: &str) -> Result<bool, String> {
    match raw.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err(crate::i18n::t("error.bool").to_string()),
    }
}

/// `true`/`false`, or one of the words that mean "leave it to the profile".
fn parse_optional_bool(raw: &str) -> Result<Option<bool>, String> {
    match raw.to_ascii_lowercase().as_str() {
        "" | "follow" | "profile" | "auto" | "-" => Ok(None),
        other => parse_bool(other).map(Some),
    }
}

fn yes_no(value: bool) -> String {
    if value { "on".into() } else { "off".into() }
}

/// Show only the first three characters of a secret.
pub fn mask_secret(secret: &str) -> String {
    let visible: String = secret.chars().take(3).collect();
    format!("{visible}{}", "•".repeat(6))
}

pub fn new_secret() -> String {
    let mut bytes = [0u8; 8];
    if !fill_os_random(&mut bytes) {
        for byte in &mut bytes {
            *byte = fastrand::u8(..);
        }
    }
    let mut out = String::with_capacity(16);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[cfg(unix)]
fn fill_os_random(buf: &mut [u8]) -> bool {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(buf))
        .is_ok()
}

#[cfg(not(unix))]
fn fill_os_random(_buf: &mut [u8]) -> bool {
    false
}

/// `which`-like PATH lookup without pulling in a crate.
pub fn which(binary: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Validate the whole settings object, returning human readable problems.
pub fn validate(settings: &Settings) -> Vec<String> {
    let mut problems = Vec::new();
    if settings.mixed_port == settings.api_port {
        problems.push("mixed port and api port must differ".to_string());
    }
    if settings.api_host.is_empty() {
        problems.push("api host cannot be empty".to_string());
    }
    if let Some(path) = &settings.core_path
        && !path.is_file()
    {
        problems.push(format!("core path {} does not exist", path.display()));
    }
    problems
}

impl std::fmt::Debug for PanelRows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Detail(rows) => write!(f, "Detail({} rows)", rows.len()),
            Self::None => f.write_str("None"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let settings = Settings::default();
        assert!(validate(&settings).is_empty());
        assert_eq!(settings.mixed_port, DEFAULT_MIXED_PORT);
        assert_eq!(settings.secret.len(), 16);
    }

    #[test]
    fn first_run_creates_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::with_root(dir.path());
        paths.ensure_dirs().unwrap();
        let settings = Settings::load(&paths).unwrap();
        assert!(paths.settings_file.is_file());
        let text = std::fs::read_to_string(&paths.settings_file).unwrap();
        assert!(text.starts_with("# mihomo-tui settings"));
        assert!(text.contains(&settings.secret));
    }

    #[test]
    fn round_trip_preserves_values() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::with_root(dir.path());
        paths.ensure_dirs().unwrap();
        let settings = Settings {
            mixed_port: 7000,
            api_port: 7001,
            mode: Mode::Global,
            allow_lan: true,
            ..Settings::default()
        };
        settings.save(&paths.settings_file).unwrap();
        let loaded = Settings::load(&paths).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn empty_secret_is_repaired_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::with_root(dir.path());
        paths.ensure_dirs().unwrap();
        std::fs::write(&paths.settings_file, "secret: ''\napi_port: 9090\n").unwrap();
        let loaded = Settings::load(&paths).unwrap();
        assert_eq!(loaded.secret.len(), 16);
    }

    #[test]
    fn port_collision_is_repaired() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::with_root(dir.path());
        paths.ensure_dirs().unwrap();
        std::fs::write(&paths.settings_file, "mixed_port: 9090\napi_port: 9090\n").unwrap();
        let loaded = Settings::load(&paths).unwrap();
        assert_ne!(loaded.mixed_port, loaded.api_port);
    }

    #[test]
    fn field_validation_rejects_bad_input() {
        let mut settings = Settings::default();
        assert!(
            SettingField::MixedPort
                .apply_text(&mut settings, "0")
                .is_err()
        );
        assert!(
            SettingField::MixedPort
                .apply_text(&mut settings, "abc")
                .is_err()
        );
        assert!(
            SettingField::MixedPort
                .apply_text(&mut settings, "7891")
                .is_ok()
        );
        assert_eq!(settings.mixed_port, 7891);
        assert!(
            SettingField::TestUrl
                .apply_text(&mut settings, "ftp://x")
                .is_err()
        );
        assert!(
            SettingField::LogLevel
                .apply_text(&mut settings, "trace")
                .is_err()
        );
        assert!(
            SettingField::ApiAddress
                .apply_text(&mut settings, "no-port")
                .is_err()
        );
    }

    #[test]
    fn api_address_must_not_collide_with_mixed_port() {
        let mut settings = Settings {
            mixed_port: 7890,
            ..Settings::default()
        };
        assert!(
            SettingField::ApiAddress
                .apply_text(&mut settings, "127.0.0.1:7890")
                .is_err()
        );
        assert!(
            SettingField::ApiAddress
                .apply_text(&mut settings, "127.0.0.1:9091")
                .is_ok()
        );
        assert_eq!(settings.api_port, 9091);
    }

    #[test]
    fn secret_is_masked() {
        assert_eq!(mask_secret("abcdefghij"), "abc••••••");
    }
}
