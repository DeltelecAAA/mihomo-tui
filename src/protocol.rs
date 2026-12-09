//! Messages exchanged between the terminal UI and the backend controller.
//!
//! The UI never touches the network, the disk, or the core process: it sends
//! [`Command`]s and renders the [`Event`]s it gets back. That boundary is what
//! keeps the UI loop responsive and makes the state machine testable without a
//! terminal.

use std::sync::Arc;

use crate::model::{Catalog, Connection, LogLine, Mode, RuleEntry};
use crate::profile::Profile;
use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    Home,
    Proxies,
    Profiles,
    Connections,
    Logs,
    Settings,
    Rules,
}

impl Tab {
    pub const ALL: [Self; 7] = [
        Self::Home,
        Self::Proxies,
        Self::Profiles,
        Self::Connections,
        Self::Logs,
        Self::Settings,
        Self::Rules,
    ];

    /// Stable identifier, written to `settings.yaml`; never translated.
    pub fn id(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Proxies => "proxies",
            Self::Profiles => "profiles",
            Self::Connections => "connections",
            Self::Rules => "rules",
            Self::Logs => "logs",
            Self::Settings => "settings",
        }
    }

    /// The English title. Kept so a `start page` written before the language
    /// support (which stored the title) still reads.
    pub fn english_title(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Proxies => "Proxies",
            Self::Profiles => "Profiles",
            Self::Connections => "Connections",
            Self::Rules => "Rules",
            Self::Logs => "Logs",
            Self::Settings => "Settings",
        }
    }

    /// Catalog key for the title shown in the tab bar.
    pub fn title_key(self) -> &'static str {
        match self {
            Self::Home => "tab.home",
            Self::Proxies => "tab.proxies",
            Self::Profiles => "tab.profiles",
            Self::Connections => "tab.connections",
            Self::Rules => "tab.rules",
            Self::Logs => "tab.logs",
            Self::Settings => "tab.settings",
        }
    }

    /// The title in the active interface language.
    pub fn title(self) -> &'static str {
        crate::i18n::t(self.title_key())
    }

    /// Any name a user may type for this tab: the id, the English title, or the
    /// title in the active language.
    pub fn matches_name(self, raw: &str) -> bool {
        let raw = raw.trim();
        raw.eq_ignore_ascii_case(self.id())
            || raw.eq_ignore_ascii_case(self.english_title())
            || raw == self.title()
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0)
    }

    /// The digit that jumps to this tab, for hints.
    ///
    /// Derived rather than written into each message: the numbers moved once
    /// when `Home` became the first tab, and every hard-coded mention of them
    /// in the controller pointed at the wrong page afterwards.
    pub fn jump_key(self) -> usize {
        self.index() + 1
    }

    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Intent sent from the UI to the controller.
#[derive(Debug, Clone)]
pub enum Command {
    StartCore,
    StopCore,
    RestartCore,
    /// Make `uid` the selected profile and, when the core runs, hot-reload it.
    ApplyProfile {
        uid: String,
    },
    AddSubscription {
        url: String,
        name: Option<String>,
    },
    UpdateProfile {
        uid: String,
    },
    UpdateAllProfiles,
    DeleteProfile {
        uid: String,
    },
    RenameProfile {
        uid: String,
        name: String,
    },
    RefreshProxies,
    SelectNode {
        group: String,
        node: String,
    },
    TestGroup {
        group: String,
    },
    TestNode {
        name: String,
        provider: Option<String>,
    },
    SetMode(Mode),
    RefreshConnections,
    CloseConnection {
        id: String,
    },
    CloseConnections(Vec<String>),
    CloseAllConnections,
    RefreshRules,
    ExportLogs(String),
    RotateSecret,
    SwitchEndpoint(Option<String>),
    SetSystemProxy(bool),
    RefreshSystemProxy,
    /// Turn TUN mode on or off (persisted and applied to the running core).
    SetTun(bool),
    /// Look up the egress IP shown on the home page.
    RefreshIp,
    SaveSettings(Box<Settings>),
    /// Load the generated runtime config for the read-only viewer.
    ShowRuntimeConfig,
    /// Write a diagnostics report next to the config and report the path.
    ExportDiagnostics,
    /// Copy plain text to the system clipboard (OSC 52 + platform fallback).
    CopyText(String),
    /// Extract chrome-free plain text from the current terminal buffer selection and copy it.
    CopySelection {
        start: (u16, u16),
        end: (u16, u16),
    },
    /// Install (`true`) or remove the login entry that runs the daemon.
    SetAutostart(bool),
    TabChanged(Tab),
    RefreshAll,
    Quit {
        stop_core: bool,
    },
}

/// Runtime state of the core process as far as the UI is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreState {
    Stopped,
    Starting,
    Running,
    /// A core was already listening when the app started; the app did not spawn it.
    External,
    Error(String),
}

impl CoreState {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Running | Self::External)
    }

    /// The state as a word, in the active interface language.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Stopped => crate::i18n::t("core.stopped"),
            Self::Starting => crate::i18n::t("core.starting"),
            Self::Running => crate::i18n::t("core.running"),
            Self::External => crate::i18n::t("core.external"),
            Self::Error(_) => crate::i18n::t("core.error"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreStatus {
    pub state: CoreState,
    pub pid: Option<u32>,
    pub version: Option<String>,
    pub api: Option<String>,
    pub api_ready: bool,
    pub error: Option<String>,
    /// When the running core became usable, for the uptime in the overview.
    pub started_at: Option<std::time::Instant>,
    /// Number of rules in the config the core was started with.
    pub rules: usize,
}

impl CoreStatus {
    pub fn stopped() -> Self {
        Self {
            state: CoreState::Stopped,
            pid: None,
            version: None,
            api: None,
            api_ready: false,
            error: None,
            started_at: None,
            rules: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrafficSample {
    /// Bytes per second.
    pub up: u64,
    /// Bytes per second.
    pub down: u64,
    pub total_up: u64,
    pub total_down: u64,
    pub connections: usize,
    /// Resident memory of the core, as reported by `/connections`.
    pub memory: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Success,
    Warn,
    Error,
}

/// What a running core reports about itself, pushed after attaching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeState {
    pub mode: Mode,
    pub tun: bool,
    pub mixed_port: u16,
    /// The core runs an older `runtime/config.yaml` than the one on disk.
    pub stale_config: bool,
}

/// What the mouse did, reduced to the cases the interface reacts to.
///
/// The reader thread turns raw crossterm events into these: presses of other
/// buttons, releases and plain movement are dropped there, so nothing downstream
/// has to care about them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAction {
    /// Left button pressed.
    Click,
    /// A second left press on the same cell inside the double-click window.
    DoubleClick,
    /// Right button pressed (select item under cursor and copy plain text).
    RightClick,
    /// Middle button pressed (quick action: test node / close connection).
    MiddleClick,
    /// Left button dragged across cells (chrome-free text selection).
    Drag,
    /// Left button released (commits an active drag selection).
    Up,
    ScrollUp,
    ScrollDown,
}

/// A mouse action at a terminal cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseEvent {
    pub action: MouseAction,
    pub column: u16,
    pub row: u16,
}

pub enum Event {
    /// A key press from the terminal.
    Key(ratatui::crossterm::event::KeyEvent),
    /// A mouse action; only sent while mouse reporting is enabled.
    Mouse(MouseEvent),
    /// The terminal changed size.
    ///
    /// The size arrives as an event rather than being read back out of a
    /// rendered frame: key handling sometimes needs it before the next frame
    /// (scrolling a popup, deciding whether the proxies tab has two panes), and
    /// a renderer that only reports what it drew leaves that state stale.
    Resize {
        width: u16,
        height: u16,
    },
    Tick,
    Toast {
        level: ToastLevel,
        text: String,
    },
    /// A long operation started (`Some`) or finished (`None`).
    Busy(Option<String>),
    Core(CoreStatus),
    Catalog(Arc<Catalog>),
    Profiles {
        items: Vec<Profile>,
        selected: Option<String>,
    },
    Connections(Vec<Connection>),
    Rules(Vec<RuleEntry>),
    Traffic(TrafficSample),
    Mode(Mode),
    Settings(Box<Settings>),
    /// `Some(state)` when the system proxy is on, and on which layers.
    SystemProxy(Option<crate::system_proxy::ProxyState>),
    Log(LogLine),
    /// Latency of one node, merged into the current catalog by the UI.
    NodeDelay {
        name: String,
        delay: u64,
    },
    /// Latency of every member of a group.
    GroupDelay {
        group: String,
        delays: Vec<(String, u64)>,
    },
    /// Egress IP lookup result, for the home page.
    Ip(Result<crate::ipinfo::IpInfo, String>),
    /// The core's own view of mode, TUN and ports (read from `/configs`).
    Runtime(RuntimeState),
    /// Whether the login entry is installed and enabled right now.
    Autostart(bool),
    /// Read-only text for the info overlay (runtime config, diagnostics).
    Info {
        title: String,
        body: String,
    },
    /// A profile download started (`Some(uid)`) or finished.
    ProfileBusy {
        uid: String,
        busy: bool,
    },
    /// Text pasted into the terminal. Arrives as one event instead of a stream of
    /// key presses, so a multi-line payload cannot trigger dozens of actions.
    Paste(String),
}

impl Event {
    pub fn info(text: impl Into<String>) -> Self {
        Self::Toast {
            level: ToastLevel::Info,
            text: text.into(),
        }
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self::Toast {
            level: ToastLevel::Success,
            text: text.into(),
        }
    }

    pub fn warn(text: impl Into<String>) -> Self {
        Self::Toast {
            level: ToastLevel::Warn,
            text: text.into(),
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self::Toast {
            level: ToastLevel::Error,
            text: text.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_cycling_wraps() {
        assert_eq!(Tab::ALL.len(), 7);
        assert_eq!(Tab::Home.next(), Tab::Proxies);
        assert_eq!(Tab::Settings.next(), Tab::Rules);
        assert_eq!(Tab::Rules.next(), Tab::Home);
        assert_eq!(Tab::Home.prev(), Tab::Rules);
        assert_eq!(Tab::ALL[0], Tab::Home);
    }

    #[test]
    fn jump_keys_match_the_rendered_tab_order() {
        // The labels the tab row draws are `index + 1`, so every hint that
        // tells the user to press a digit has to come from here.
        for (position, tab) in Tab::ALL.iter().enumerate() {
            assert_eq!(tab.jump_key(), position + 1, "{tab:?}");
        }
        assert_eq!(Tab::Profiles.jump_key(), 3);
        assert_eq!(Tab::Logs.jump_key(), 5);
        assert_eq!(Tab::Settings.jump_key(), 6);
    }

    #[test]
    fn core_state_labels() {
        assert!(CoreState::Running.is_active());
        assert!(CoreState::External.is_active());
        assert!(!CoreState::Stopped.is_active());
        assert_eq!(CoreState::Error("x".into()).label(), "error");
    }
}
