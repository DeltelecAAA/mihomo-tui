//! Application state and the update function.
//!
//! The UI is a pure-ish state machine: [`App::update`] takes an [`Event`] and
//! returns the [`Command`]s to send to the controller. Rendering lives in
//! [`crate::ui`] and only reads this state.
use crate::input::{InputOutcome, TextInput};
use crate::model::{Catalog, Connection, Group, LogLevel, LogLine, Mode, RuleEntry, Traffic};
use crate::profile::Profile;
use crate::protocol::{Command, CoreState, CoreStatus, Event, Tab, ToastLevel, TrafficSample};
use crate::settings::{FieldKind, PanelRows, SettingCard, SettingField, Settings};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::widgets::{ListState, TableState};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
/// Below this the layout cannot be honest any more.
pub const MIN_WIDTH: u16 = 60;
pub const MIN_HEIGHT: u16 = 16;
/// Width from which the proxies tab shows two panes.
pub const WIDE_PROXIES: u16 = 92;
/// Rows of context kept above and below the cursor in a scrolling view.
///
/// A cursor on the last visible row tells the user nothing about what comes
/// next; four rows is enough to read ahead without wasting the viewport. The
/// margin gives way at the top and bottom of the data, where there is simply
/// nothing more to show.
pub const SCROLL_MARGIN: usize = 4;
/// Log lines kept in memory.
pub const LOG_CAPACITY: usize = 2000;
/// Traffic samples kept for the overview chart (one per second).
pub const RATE_HISTORY: usize = 120;
/// How long a transient message stays on screen.
const TOAST_INFO: Duration = Duration::from_secs(5);
const TOAST_ERROR: Duration = Duration::from_secs(12);
/// Entrance and exit animation lengths; both are short enough to finish well
/// inside the shortest lifetime.
pub const TOAST_ENTER: Duration = Duration::from_millis(220);
pub const TOAST_LEAVE: Duration = Duration::from_millis(180);
#[derive(Debug, Clone)]
pub struct Toast {
    pub level: ToastLevel,
    pub text: String,
    pub at: Instant,
}
/// How far a popup is through its entrance and exit animation, both in 0..=1.
///
/// Purely a function of the clock, so a redraw never has to carry extra state
/// and a stalled frame simply lands on the next step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub enter: f32,
    pub leave: f32,
}
impl Motion {
    /// A popup that is already in place and not leaving.
    pub const SETTLED: Self = Self {
        enter: 1.0,
        leave: 0.0,
    };

    pub fn animating(&self) -> bool {
        self.enter < 1.0 || self.leave > 0.0
    }

    /// How visible the popup is: 0 at the first entrance frame and 0 again at
    /// the last exit frame.
    pub fn alpha(&self) -> f32 {
        (self.enter * (1.0 - self.leave)).clamp(0.0, 1.0)
    }
}
impl Toast {
    /// How long this message stays on screen before it expires.
    pub fn life(&self) -> Duration {
        match self.level {
            ToastLevel::Error | ToastLevel::Warn => TOAST_ERROR,
            _ => TOAST_INFO,
        }
    }
    fn is_expired(&self, now: Instant) -> bool {
        now.duration_since(self.at) > self.life()
    }
    pub fn motion(&self, now: Instant) -> Motion {
        let age = now.saturating_duration_since(self.at);
        let enter = (age.as_secs_f32() / TOAST_ENTER.as_secs_f32()).clamp(0.0, 1.0);
        let left = self.life().saturating_sub(age);
        let leave = 1.0 - (left.as_secs_f32() / TOAST_LEAVE.as_secs_f32()).clamp(0.0, 1.0);
        Motion { enter, leave }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pane {
    #[default]
    Groups,
    Nodes,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnSort {
    Newest,
    Download,
    Upload,
}
impl ConnSort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Newest => "time",
            Self::Download => "download",
            Self::Upload => "upload",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Newest => Self::Download,
            Self::Download => Self::Upload,
            Self::Upload => Self::Newest,
        }
    }
}
/// Order of the node list. Sorting only reorders the displayed rows: the
/// catalog keeps the core's own order, so nothing is written back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NodeSort {
    /// The order the group reports (usually manual / url-test ranking).
    #[default]
    Listed,
    /// Fastest first; untested nodes and timeouts sink to the bottom.
    Delay,
    /// Alphabetical, case-insensitive.
    Name,
}
impl NodeSort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Listed => "listed",
            Self::Delay => "delay",
            Self::Name => "name",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Listed => Self::Delay,
            Self::Delay => Self::Name,
            Self::Name => Self::Listed,
        }
    }
}
#[derive(Default)]
pub struct ProfilesState {
    pub items: Vec<Profile>,
    pub selected: Option<String>,
    pub state: TableState,
    pub pending: BTreeSet<String>,
    /// When the tick handler last looked for a profile to update. Auto-updates
    /// are housekeeping: a minute of latency costs nothing, and checking on every
    /// tick (five times a second) would only add noise.
    pub last_auto_check: Option<Instant>,
    /// When each profile was last auto-updated on its own schedule, so a failing
    /// provider is retried at the next interval instead of every minute.
    pub auto_attempts: BTreeMap<String, Instant>,
}
impl ProfilesState {
    pub fn cursor(&self) -> usize {
        self.state.selected().unwrap_or(0)
    }
    pub fn current(&self) -> Option<&Profile> {
        self.items.get(self.cursor())
    }
    pub fn clamp(&mut self) {
        if self.items.is_empty() {
            self.state.select(None);
            return;
        }
        let cursor = self.cursor().min(self.items.len() - 1);
        self.state.select(Some(cursor));
    }
}
#[derive(Default)]
pub struct ProxiesState {
    pub catalog: Option<Arc<Catalog>>,
    pub groups: ListState,
    pub nodes: ListState,
    pub focus: Pane,
    pub filter: TextInput,
    pub filter_editing: bool,
    pub wide: bool,
    pub pending: BTreeSet<String>,
    pub error: Option<String>,
    /// A cached catalog stays available for cursor restoration, but must not
    /// appear live after the core/API has gone away until a new catalog arrives.
    pub catalog_fresh: bool,
    pub loaded_at: Option<Instant>,
    /// Order of the node list; `o` cycles it.
    pub sort: NodeSort,
    /// When true (`a` key), hide untested/timed-out nodes except the active one.
    pub only_alive: bool,
}
impl ProxiesState {
    pub fn group_cursor(&self) -> usize {
        self.groups.selected().unwrap_or(0)
    }
    pub fn node_cursor(&self) -> usize {
        self.nodes.selected().unwrap_or(0)
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ConnectionsGroupBy {
    #[default]
    None,
    Process,
    Host,
    Node,
}

impl ConnectionsGroupBy {
    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Process,
            Self::Process => Self::Host,
            Self::Host => Self::Node,
            Self::Node => Self::None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::None => "conn.group.none",
            Self::Process => "conn.group.process",
            Self::Host => "conn.group.host",
            Self::Node => "conn.group.node",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConnectionGroupRow {
    pub key: String,
    pub count: usize,
    pub upload: u64,
    pub download: u64,
    pub ids: Vec<String>,
}

#[derive(Default)]
pub struct ConnectionsState {
    pub items: Vec<Connection>,
    pub state: TableState,
    pub filter: TextInput,
    pub filter_editing: bool,
    pub sort: Option<ConnSort>,
    pub group_by: ConnectionsGroupBy,
    pub loaded: bool,
}

#[derive(Default)]
pub struct RulesState {
    pub items: Vec<RuleEntry>,
    pub state: TableState,
    pub filter: TextInput,
    pub filter_editing: bool,
    pub last_match: Option<String>,
}
impl ConnectionsState {
    pub fn sort(&self) -> ConnSort {
        self.sort.unwrap_or(ConnSort::Newest)
    }
    pub fn cursor(&self) -> usize {
        self.state.selected().unwrap_or(0)
    }
}
pub struct LogsState {
    pub lines: VecDeque<LogLine>,
    pub filter: TextInput,
    pub filter_editing: bool,
    pub follow: bool,
    /// Monotonic identities distinguish even otherwise identical log lines.
    pub first_seq: u64,
    pub next_seq: u64,
    pub selected_seq: Option<u64>,
    /// Index of the first displayed line in the filtered, retained buffer.
    pub top: usize,
    /// Rows the list currently shows; written by the renderer, because it is a
    /// measurement of the layout rather than of the data.
    pub viewport_height: usize,
    pub new_count: usize,
    /// Per-level visibility toggles: `[debug, info, warning, error]`.
    pub levels: [bool; 4],
}
impl Default for LogsState {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            filter: TextInput::new(""),
            filter_editing: false,
            follow: true,
            first_seq: 0,
            next_seq: 0,
            selected_seq: None,
            top: 0,
            viewport_height: 1,
            new_count: 0,
            levels: [true, true, true, true],
        }
    }
}
impl LogsState {
    pub fn allows(&self, level: LogLevel) -> bool {
        match level {
            LogLevel::Debug => self.levels[0],
            LogLevel::Info => self.levels[1],
            LogLevel::Warning => self.levels[2],
            LogLevel::Error => self.levels[3],
        }
    }

    pub fn toggle_level(&mut self, idx: usize) {
        if let Some(slot) = self.levels.get_mut(idx) {
            *slot = !*slot;
        }
    }
}
impl LogsState {
    pub fn selected_index(&self, ids: &[u64]) -> Option<usize> {
        self.selected_seq.and_then(|id| ids.binary_search(&id).ok())
    }

    /// Restore the same log identity when possible; otherwise pick the closest
    /// newer retained/matching row, or the last older row when none exists.
    ///
    /// `cursor_moved` says whether the user just moved the selection. Only then
    /// does the viewport follow far enough to leave [`SCROLL_MARGIN`] rows of
    /// context around the cursor; a paused reader whose new lines arrive gets the
    /// viewport left alone, so the page does not slide under them.
    pub fn reconcile(&mut self, ids: &[u64], previous_top: Option<u64>, cursor_moved: bool) {
        if ids.is_empty() {
            self.selected_seq = None;
            self.top = 0;
            return;
        }
        let height = self.viewport_height.max(1);
        if self.follow {
            self.selected_seq = ids.last().copied();
            self.top = ids.len().saturating_sub(height);
            return;
        }
        if let Some(previous_top) = previous_top {
            self.top = ids
                .binary_search(&previous_top)
                .unwrap_or_else(|index| index);
        }
        let selected = self
            .selected_seq
            .map(|id| ids.binary_search(&id).unwrap_or_else(|index| index))
            .unwrap_or_else(|| ids.len() - 1)
            .min(ids.len() - 1);
        self.selected_seq = Some(ids[selected]);
        // Without `SCROLL_MARGIN` this reduces to "scroll only when the cursor
        // would leave the view", which is what a frozen viewport needs.
        let margin = if cursor_moved {
            SCROLL_MARGIN.min(height.saturating_sub(1) / 2)
        } else {
            0
        };
        let lowest_top = ids.len().saturating_sub(height);
        self.top = self.top.min(lowest_top);
        if selected < self.top.saturating_add(margin) {
            self.top = selected.saturating_sub(margin);
        } else if selected.saturating_add(margin) >= self.top.saturating_add(height) {
            self.top = (selected + margin + 1).saturating_sub(height);
        }
        self.top = self.top.min(lowest_top);
    }
}
/// Settings keyboard state. One focus: `h/l` picks the card, `j/k` walks its
/// rows, `Enter` opens the row's popup. Nothing is edited on the card itself.
pub struct SettingsState {
    pub card: SettingCard,
    /// Index inside `card.fields()`.
    pub item: usize,
    /// Page scroll offset in rows, kept in sync by the renderer and the keys.
    pub scroll: u16,
    /// Cursor of the open option list of a `Choice` row.
    pub choosing: Option<usize>,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            card: SettingCard::ALL[0],
            item: 0,
            scroll: 0,
            choosing: None,
        }
    }
}

impl SettingsState {
    pub fn field(&self) -> Option<SettingField> {
        self.card.fields().get(self.item).copied()
    }

    /// Change the selected card and start at its first row: carrying the row
    /// index across cards lands on an unrelated setting.
    pub fn select_card(&mut self, card: SettingCard) {
        if self.card != card {
            self.card = card;
            self.item = 0;
        }
    }

    /// Cards are a single column: `h/l` walk the list.
    pub fn move_card(&mut self, delta: i32) -> bool {
        let last = SettingCard::ALL.len() as i32 - 1;
        let index = (self.card.index() as i32 + delta).clamp(0, last);
        let target = SettingCard::ALL[index as usize];
        if target == self.card {
            return false;
        }
        self.select_card(target);
        true
    }

    /// `j`/`k`. Running off the end of a card continues into the next one: the
    /// cards read as a single column, and stopping dead leaves the user hunting
    /// for `h`/`l` to reach a setting that is one row further down the page.
    pub fn move_item(&mut self, delta: i32) -> bool {
        let count = self.card.fields().len();
        let next = self.item as i32 + delta;
        if next >= 0 && (next as usize) < count {
            self.item = next as usize;
            return true;
        }
        let step = delta.signum();
        if step == 0 {
            return false;
        }
        let last = SettingCard::ALL.len() as i32 - 1;
        let mut index = self.card.index() as i32 + step;
        while (0..=last).contains(&index) {
            let card = SettingCard::ALL[index as usize];
            let rows = card.fields().len();
            if rows > 0 {
                self.card = card;
                // Entering from below lands on the last row, from above on the
                // first, so `k`/`j` keep moving in the direction pressed.
                self.item = if step > 0 { 0 } else { rows - 1 };
                return true;
            }
            index += step;
        }
        false
    }
}
/// A node row in the right-hand proxies list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRow {
    pub name: String,
    pub kind: String,
    pub delay: Option<u64>,
    pub history: Vec<u64>,
    pub is_group: bool,
    pub current: bool,
    pub pending: bool,
}
#[derive(Debug, Clone)]
pub enum Overlay {
    Input(InputDialog),
    Confirm(ConfirmDialog),
    ModePicker {
        cursor: usize,
    },
    Help {
        scroll: usize,
    },
    Info {
        title: String,
        body: String,
        scroll: usize,
    },
    /// The details popup of a settings row: a few knobs behind one toggle.
    Panel(PanelDialog),
    /// Fuzzy-searchable command palette (`Ctrl+P` / `:`).
    Palette {
        input: TextInput,
        cursor: usize,
    },
    /// Switch between the local core and saved remote controllers.
    EndpointPicker {
        cursor: usize,
    },
}

/// One materialised row of a popup, so `Single` and `Detail` share the same
/// draw and key code.
#[derive(Debug, Clone)]
pub struct PanelRowView {
    pub label: &'static str,
    pub kind: FieldKind,
    pub value: String,
    pub options: &'static [&'static str],
}

/// State of the details popup. Values live in `App::settings`; this only tracks
/// where the cursor is and whether a row is being edited.
#[derive(Debug, Clone)]
pub struct PanelDialog {
    pub owner: SettingField,
    /// The rows this popup shows.
    pub rows: PanelRows,
    pub cursor: usize,
    /// Set while a text row is being edited in place.
    pub editing: Option<TextInput>,
    /// Cursor of the open option list of a choice row.
    pub choosing: Option<usize>,
}
#[derive(Debug, Clone)]
pub struct InputDialog {
    pub title: String,
    pub hint: String,
    pub input: TextInput,
    pub purpose: InputPurpose,
    pub secret: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputPurpose {
    AddSubscription,
    RenameProfile(String),
    EditSetting(SettingField),
    TestRule,
    AddEndpoint,
}
#[derive(Debug, Clone)]
pub struct ConfirmDialog {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub action: ConfirmAction,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmAction {
    DeleteProfile(String),
    CloseAllConnections,
    Quit,
}
/// What sits under a mouse click.
///
/// Registered while drawing rather than recomputed on the event: the drawing
/// code already knows where every row went, and a second copy of that geometry
/// would drift the first time a layout changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteAction {
    SwitchTab(Tab),
    ToggleSystemProxy,
    ToggleTun,
    CycleMode,
    TestGroup,
    ToggleAliveOnly,
    CycleConnGroup,
    TestRule,
    SwitchEndpoint,
    RotateSecret,
    CycleTheme,
    ExportDiagnostics,
    ExportLogs,
    Help,
}

fn fuzzy_matches(haystack: &str, needle: &str) -> bool {
    if haystack.contains(needle) {
        return true;
    }
    let mut chars = needle.chars();
    let Some(mut target) = chars.next() else {
        return true;
    };
    for ch in haystack.chars() {
        if ch == target {
            match chars.next() {
                Some(next) => target = next,
                None => return true,
            }
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(Tab),
    Group(usize),
    Node(usize),
    Profile(usize),
    Connection(usize),
    LogLine(u64),
    SettingCard(SettingCard),
    SettingRow(SettingCard, usize),
    ChoiceOption(usize),
    PanelRow(usize),
    ModeOption(usize),
    Rule(usize),
    PaletteItem(usize),
    EndpointOption(usize),
    FooterHint(&'static str),
    ConfirmAccept,
    ConfirmCancel,
    ModalFrame,
}

pub struct App {
    pub tab: Tab,
    /// Cells that react to the mouse, rebuilt on every frame.
    pub hits: Vec<(ratatui::layout::Rect, Hit)>,
    /// Starting cell of an active left-button drag selection.
    pub drag_anchor: Option<(u16, u16)>,
    /// Active chrome-free drag selection range `((x0, y0), (x1, y1))`.
    pub selection: Option<((u16, u16), (u16, u16))>,
    pub overlay: Option<Overlay>,
    pub toast: Option<Toast>,
    pub busy: Option<String>,
    pub core: CoreStatus,
    pub traffic: TrafficSample,
    pub mode: Mode,
    pub sysproxy: Option<crate::system_proxy::ProxyState>,
    pub settings: Settings,
    pub profiles: ProfilesState,
    pub proxies: ProxiesState,
    pub connections: ConnectionsState,
    pub rules: RulesState,
    pub logs: LogsState,
    pub settings_tab: SettingsState,
    pub should_quit: bool,
    pub spinner: usize,
    pub unicode: bool,
    pub color: bool,

    /// Profile traffic from the last download, for the status line.
    pub selected_traffic: Option<Traffic>,

    /// Shown in the overview so the user can find the files.
    pub data_root: String,

    /// Shown on the profiles tab bottom border.
    pub profiles_dir: String,

    /// Shown on the logs tab bottom border.
    pub app_log: String,

    /// Recent (down, up) rates in bytes per second, one entry per second.
    pub rates: VecDeque<(u64, u64)>,

    /// Scroll position of the home page, in rows.
    pub home_scroll: u16,

    /// Size of the whole terminal, as last reported by [`Event::Resize`].
    ///
    /// Popups measure their own wrapping against it, and the proxies tab decides
    /// whether it has room for two panes. Keeping it here means that logic never
    /// depends on a frame having been drawn first.
    pub viewport: (u16, u16),

    /// Egress IP shown on the home page.
    pub ip: IpState,
    /// The running core was started from an older config than the one on disk.
    pub runtime_stale: bool,
}
/// The egress IP lookup shown on the home page.
#[derive(Debug, Default)]
pub struct IpState {
    pub info: Option<crate::ipinfo::IpInfo>,
    pub error: Option<String>,
    pub fetched_at: Option<std::time::Instant>,
    pub pending: bool,
}
impl App {
    pub fn new(
        settings: Settings,
        profiles: Vec<Profile>,
        selected: Option<String>,
        unicode: bool,
        color: bool,
    ) -> Self {
        let mut profiles_state = ProfilesState {
            items: profiles,
            selected,
            ..ProfilesState::default()
        };
        if !profiles_state.items.is_empty() {
            profiles_state.state.select(Some(0));
        }
        profiles_state.clamp();
        let mode = settings.mode;
        let settings_tab = SettingsState::default();
        Self {
            tab: Tab::Home,
            hits: Vec::new(),
            drag_anchor: None,
            selection: None,
            overlay: None,
            toast: None,
            busy: None,
            core: CoreStatus::stopped(),
            traffic: TrafficSample::default(),
            mode,
            sysproxy: None,
            settings,
            profiles: profiles_state,
            proxies: ProxiesState {
                focus: Pane::Groups,
                filter: TextInput::new(""),
                wide: true,
                ..ProxiesState::default()
            },
            connections: ConnectionsState {
                filter: TextInput::new(""),
                ..ConnectionsState::default()
            },
            rules: RulesState::default(),
            logs: LogsState::default(),
            settings_tab,
            should_quit: false,
            spinner: 0,
            unicode,
            color,
            selected_traffic: None,
            data_root: String::new(),
            profiles_dir: String::new(),
            app_log: String::new(),
            rates: VecDeque::new(),
            home_scroll: 0,
            viewport: (80, 24),
            ip: IpState::default(),
            runtime_stale: false,
        }
    }

    /// Record where profiles live, for display in the profiles tab.
    pub fn set_data_root(&mut self, dir: impl Into<String>) {
        self.data_root = dir.into();
    }

    /// Record where profiles live, for display in the profiles tab.
    pub fn set_profiles_dir(&mut self, dir: impl Into<String>) {
        self.profiles_dir = dir.into();
    }

    /// Record where the application log lives, for display in the logs tab.
    pub fn set_app_log(&mut self, path: impl Into<String>) {
        self.app_log = path.into();
    }

    // ----- derived state ----------------------------------------------------
    pub fn current_group(&self) -> Option<&Group> {
        let catalog = self.proxies.catalog.as_ref()?;
        catalog.groups.get(self.proxies.group_cursor())
    }
    pub fn current_group_name(&self) -> Option<String> {
        self.current_group().map(|group| group.name.clone())
    }

    /// Nodes of the current group, filtered by the current text and ordered by
    /// [`ProxiesState::sort`].
    pub fn visible_nodes(&self) -> Vec<NodeRow> {
        let Some(catalog) = self.proxies.catalog.as_ref() else {
            return Vec::new();
        };
        let now = self
            .current_group()
            .and_then(|group| group.now.clone())
            .unwrap_or_default();
        let filter = self.proxies.filter.value().to_lowercase();
        let mut rows: Vec<NodeRow> = self
            .current_group()
            .map(|group| {
                group
                    .members
                    .iter()
                    .filter(|name| filter.is_empty() || name.to_lowercase().contains(&filter))
                    .map(|name| NodeRow {
                        name: name.clone(),
                        kind: catalog.kind_of(name).to_string(),
                        delay: catalog.delay_of(name),
                        history: catalog
                            .node(name)
                            .map(|node| node.history.clone())
                            .unwrap_or_default(),
                        is_group: catalog.node(name).is_some_and(|node| node.is_group),
                        current: *name == now,
                        pending: self.proxies.pending.contains(name),
                    })
                    .filter(|row| {
                        !self.proxies.only_alive || row.current || row.delay.is_some_and(|d| d > 0)
                    })
                    .collect()
            })
            .unwrap_or_default();
        match self.proxies.sort {
            NodeSort::Listed => {}
            // Untested (`None`) and timed out (`0`) nodes belong at the end: they
            // say nothing about speed, and putting them first hides the usable
            // ones behind a scroll.
            NodeSort::Delay => rows.sort_by(|a, b| {
                let rank = |row: &NodeRow| match row.delay {
                    Some(delay) if delay > 0 => delay,
                    _ => u64::MAX,
                };
                rank(a)
                    .cmp(&rank(b))
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
            NodeSort::Name => rows.sort_by_key(|row| row.name.to_lowercase()),
        }
        rows
    }

    /// Connections after filtering and sorting.
    pub fn visible_connections(&self) -> Vec<&Connection> {
        let filter = self.connections.filter.value().to_lowercase();
        let mut items: Vec<&Connection> = self
            .connections
            .items
            .iter()
            .filter(|connection| {
                filter.is_empty()
                    || connection.target().to_lowercase().contains(&filter)
                    || connection.node().to_lowercase().contains(&filter)
                    || connection.rule.to_lowercase().contains(&filter)
                    || connection.process().to_lowercase().contains(&filter)
            })
            .collect();
        match self.connections.sort() {
            ConnSort::Newest => items.sort_by(|a, b| b.start.cmp(&a.start)),
            ConnSort::Download => {
                items.sort_by_key(|connection| std::cmp::Reverse(connection.download));
            }
            ConnSort::Upload => {
                items.sort_by_key(|connection| std::cmp::Reverse(connection.upload));
            }
        }
        items
    }

    /// Connections aggregated by process, host, or outbound node.
    pub fn grouped_connections(&self) -> Vec<ConnectionGroupRow> {
        let mut buckets: std::collections::BTreeMap<String, ConnectionGroupRow> =
            std::collections::BTreeMap::new();
        for conn in self.visible_connections() {
            let key = match self.connections.group_by {
                ConnectionsGroupBy::None => conn.target(),
                ConnectionsGroupBy::Process => {
                    let p = conn.process();
                    if p.is_empty() {
                        "-".to_string()
                    } else {
                        p.to_string()
                    }
                }
                ConnectionsGroupBy::Host => {
                    if conn.metadata.host.is_empty() {
                        conn.metadata.destination_ip.clone()
                    } else {
                        conn.metadata.host.clone()
                    }
                }
                ConnectionsGroupBy::Node => conn.node().to_string(),
            };
            let entry = buckets
                .entry(key.clone())
                .or_insert_with(|| ConnectionGroupRow {
                    key,
                    count: 0,
                    upload: 0,
                    download: 0,
                    ids: Vec::new(),
                });
            entry.count += 1;
            entry.upload = entry.upload.saturating_add(conn.upload);
            entry.download = entry.download.saturating_add(conn.download);
            entry.ids.push(conn.id.clone());
        }
        let mut rows: Vec<ConnectionGroupRow> = buckets.into_values().collect();
        match self.connections.sort() {
            ConnSort::Newest => rows.sort_by_key(|r| std::cmp::Reverse(r.count)),
            ConnSort::Download => rows.sort_by_key(|r| std::cmp::Reverse(r.download)),
            ConnSort::Upload => rows.sort_by_key(|r| std::cmp::Reverse(r.upload)),
        }
        rows
    }

    /// Rules after applying the active text filter, preserving 0-based original index.
    pub fn visible_rules(&self) -> Vec<(usize, &RuleEntry)> {
        let needle = self.rules.filter.value().trim().to_lowercase();
        self.rules
            .items
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                needle.is_empty()
                    || r.rule_type.to_lowercase().contains(&needle)
                    || r.payload.to_lowercase().contains(&needle)
                    || r.proxy.to_lowercase().contains(&needle)
            })
            .collect()
    }

    /// Log lines after filtering by level mask and text query.
    pub fn visible_logs(&self) -> Vec<&LogLine> {
        let needle = self.logs.filter.value();
        self.logs
            .lines
            .iter()
            .filter(|line| self.logs.allows(line.level) && line.matches(needle))
            .collect()
    }
    pub fn visible_log_ids(&self) -> Vec<u64> {
        self.logs
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                self.logs.allows(line.level) && line.matches(self.logs.filter.value())
            })
            .map(|(index, _)| self.logs.first_seq + index as u64)
            .collect()
    }
    fn sync_logs(&mut self, previous_top: Option<u64>) {
        let ids = self.visible_log_ids();
        self.logs.reconcile(&ids, previous_top, false);
    }
    fn log_at_top(&self) -> Option<u64> {
        self.visible_log_ids().get(self.logs.top).copied()
    }
    pub fn searching(&self) -> bool {
        match self.tab {
            Tab::Home => false,
            Tab::Proxies => self.proxies.filter_editing,
            Tab::Connections => self.connections.filter_editing,
            Tab::Rules => self.rules.filter_editing,
            Tab::Logs => self.logs.filter_editing,
            _ => false,
        }
    }
    pub fn core_active(&self) -> bool {
        self.core.state.is_active()
    }

    /// Whether something on screen changes without new events (spinner, toast).
    pub fn needs_animation(&self) -> bool {
        self.busy.is_some()
            || matches!(self.core.state, CoreState::Starting)
            || !self.profiles.pending.is_empty()
            || !self.proxies.pending.is_empty()
    }

    /// Update the subscription whose declared interval has elapsed.
    ///
    /// The interval comes from the provider (`profile-update-interval`), which is
    /// what the core itself honours. One profile per check keeps a provider that
    /// hosts several profiles from receiving a burst of downloads.
    fn auto_update_profiles(&mut self) -> Vec<Command> {
        /// How often the check runs; each profile decides when it is actually due.
        const CHECK_EVERY: Duration = Duration::from_secs(60);
        let now = Instant::now();
        if let Some(last) = self.profiles.last_auto_check
            && now.duration_since(last) < CHECK_EVERY
        {
            return Vec::new();
        }
        self.profiles.last_auto_check = Some(now);
        let unix_now = crate::model::unix_now();
        let due = self
            .profiles
            .items
            .iter()
            .find(|profile| {
                if !profile.is_due(unix_now) || self.profiles.pending.contains(&profile.uid) {
                    return false;
                }
                // Retry no sooner than the interval the provider asked for, so a
                // provider that is down does not produce a notification a minute.
                match self.profiles.auto_attempts.get(&profile.uid) {
                    Some(at) => {
                        at.elapsed()
                            >= Duration::from_secs(
                                profile.interval_hours.unwrap_or(1).max(1) * 3600,
                            )
                    }
                    None => true,
                }
            })
            .map(|profile| profile.uid.clone());
        let Some(uid) = due else {
            return Vec::new();
        };
        self.profiles.auto_attempts.insert(uid.clone(), now);
        vec![Command::UpdateProfile { uid }]
    }

    // ----- update -----------------------------------------------------------
    pub fn update(&mut self, event: Event) -> Vec<Command> {
        match event {
            Event::Key(key) => self.on_key(key),
            Event::Paste(text) => self.on_paste(text),
            Event::Mouse(event) => self.on_mouse(event),
            Event::Resize { width, height } => {
                self.viewport = (width, height);
                // The renderer refines both of these from the real layout, but
                // setting them here means they are already right for a key that
                // arrives before the next frame.
                self.proxies.wide = width >= WIDE_PROXIES;
                Vec::new()
            }
            Event::Tick => {
                self.spinner = self.spinner.wrapping_add(1);
                if let Some(toast) = &self.toast
                    && toast.is_expired(Instant::now())
                {
                    self.toast = None;
                }
                self.auto_update_profiles()
            }
            Event::Toast { level, text } => {
                self.toast = Some(Toast {
                    level,
                    text,
                    at: Instant::now(),
                });
                Vec::new()
            }
            Event::Busy(label) => {
                self.busy = label;
                Vec::new()
            }
            Event::Core(status) => {
                let was_active = self.core.state.is_active();
                if !was_active || !status.state.is_active() || !status.api_ready {
                    self.proxies.catalog_fresh = false;
                    self.connections.loaded = false;
                }
                if !status.state.is_active() {
                    self.rates.clear();
                }
                if !status.state.is_active() {
                    self.proxies.pending.clear();
                    self.proxies.error = status.error.clone();
                    if self.proxies.catalog.is_some() {
                        self.proxies.nodes.select(None);
                        self.proxies.groups.select(None);
                    }
                } else if !status.api_ready {
                    self.proxies.error = status.error.clone();
                } else {
                    self.proxies.error = None;
                }
                if was_active && !status.state.is_active() {
                    self.traffic = TrafficSample::default();
                }
                self.core = status;
                Vec::new()
            }
            Event::Catalog(catalog) => {
                let previous_group = self.current_group_name();
                let previous_node = self
                    .visible_nodes()
                    .get(self.proxies.node_cursor())
                    .cloned();
                self.proxies.catalog = Some(catalog);
                self.proxies.catalog_fresh = self.core_active() && self.core.api_ready;
                if self.proxies.catalog_fresh {
                    self.proxies.error = None;
                    self.proxies.loaded_at = Some(Instant::now());
                }

                // Keep the cursor on the same group and node when possible.
                let group_index = previous_group
                    .as_deref()
                    .and_then(|name| self.proxies.catalog.as_ref()?.group_index(name))
                    .unwrap_or(0);
                self.proxies.groups.select(Some(group_index));
                let node_index = previous_node
                    .and_then(|row| {
                        self.visible_nodes()
                            .iter()
                            .position(|candidate| candidate.name == row.name)
                    })
                    .unwrap_or(0);
                if !self.visible_nodes().is_empty() {
                    self.proxies.nodes.select(Some(node_index));
                } else {
                    self.proxies.nodes.select(None);
                }
                Vec::new()
            }
            Event::Profiles { items, selected } => {
                let previous_uid = self.profiles.current().map(|profile| profile.uid.clone());
                self.profiles.items = items;
                self.profiles.selected = selected;
                self.profiles.pending.retain(|uid| {
                    self.profiles
                        .items
                        .iter()
                        .any(|profile| &profile.uid == uid)
                });
                let index = previous_uid
                    .and_then(|uid| {
                        self.profiles
                            .items
                            .iter()
                            .position(|profile| profile.uid == uid)
                    })
                    .unwrap_or(0);
                if !self.profiles.items.is_empty() {
                    self.profiles.state.select(Some(index));
                }
                self.profiles.clamp();
                self.selected_traffic = self
                    .profiles
                    .items
                    .iter()
                    .find(|profile| Some(profile.uid.as_str()) == self.profiles.selected.as_deref())
                    .map(|profile| profile.traffic);
                Vec::new()
            }
            Event::Rules(items) => {
                self.rules.items = items;
                let count = self.visible_rules().len();
                if count == 0 {
                    self.rules.state.select(None);
                } else if self.rules.state.selected().is_none_or(|i| i >= count) {
                    self.rules.state.select(Some(0));
                }
                Vec::new()
            }
            Event::Connections(items) => {
                let previous = self
                    .visible_connections()
                    .get(self.connections.cursor())
                    .map(|connection| connection.id.clone());
                self.connections.items = items;
                self.connections.loaded = self.core_active() && self.core.api_ready;
                let index = previous
                    .and_then(|id| {
                        self.visible_connections()
                            .iter()
                            .position(|connection| connection.id == id)
                    })
                    .unwrap_or(0);
                let total = self.visible_connections().len();
                if total > 0 {
                    self.connections.state.select(Some(index.min(total - 1)));
                } else {
                    self.connections.state.select(None);
                }
                Vec::new()
            }
            Event::Traffic(sample) => {
                self.traffic = sample;
                self.rates.push_back((sample.down, sample.up));
                while self.rates.len() > RATE_HISTORY {
                    self.rates.pop_front();
                }
                Vec::new()
            }
            Event::Mode(mode) => {
                self.mode = mode;
                Vec::new()
            }
            Event::Settings(settings) => {
                self.mode = settings.mode;
                let proxy = self.sysproxy.is_some();
                // Switching the language takes effect on the next frame; the
                // controller has already written it to `settings.yaml`.
                if !settings.language.is_empty() {
                    crate::i18n::set_lang(&settings.language);
                }
                self.settings = *settings;
                // The mirror is not persisted, so it has to be restored.
                self.settings.system_proxy = proxy;
                Vec::new()
            }
            Event::SystemProxy(server) => {
                self.settings.system_proxy = server.is_some();
                self.sysproxy = server;
                Vec::new()
            }
            Event::Log(line) => {
                // Preserve the first displayed identity as well as the selected
                // identity while a live stream appends or evicts old rows.
                let previous_top = (!self.logs.follow).then(|| self.log_at_top()).flatten();
                self.logs.lines.push_back(line);
                self.logs.next_seq += 1;
                while self.logs.lines.len() > LOG_CAPACITY {
                    self.logs.lines.pop_front();
                    self.logs.first_seq += 1;
                }
                if !self.logs.follow {
                    self.logs.new_count = self.logs.new_count.saturating_add(1);
                }
                self.sync_logs(previous_top);
                Vec::new()
            }
            Event::NodeDelay { name, delay } => {
                if let Some(catalog) = &self.proxies.catalog {
                    self.proxies.catalog = Some(Arc::new(catalog.with_delay(&name, delay)));
                }
                self.proxies.pending.remove(&name);
                Vec::new()
            }
            Event::GroupDelay { group, delays } => {
                if let Some(catalog) = &self.proxies.catalog {
                    self.proxies.catalog =
                        Some(Arc::new(catalog.with_group_delays(&group, &delays)));
                }

                // Clear every member of the tested group, not just the ones the

                // core reported, so no spinner is left behind.
                let members = self
                    .current_group()
                    .filter(|current| current.name == group)
                    .map(|current| current.members.clone())
                    .unwrap_or_default();
                for member in members {
                    self.proxies.pending.remove(&member);
                }
                for (name, _) in &delays {
                    self.proxies.pending.remove(name);
                }
                Vec::new()
            }
            Event::Runtime(state) => {
                // Trust the core over locally saved settings: this is what makes
                // a reattached session show the state that is actually running.
                self.mode = state.mode;
                self.settings.mode = state.mode;
                self.settings.tun = state.tun;
                self.settings.mixed_port = state.mixed_port;
                self.runtime_stale = state.stale_config;
                Vec::new()
            }
            Event::Autostart(active) => {
                self.settings.autostart_active = active;
                Vec::new()
            }
            Event::Info { title, body } => {
                self.overlay = Some(Overlay::Info {
                    title,
                    body,
                    scroll: 0,
                });
                Vec::new()
            }
            Event::Ip(result) => {
                self.ip.pending = false;
                match result {
                    Ok(info) => {
                        self.ip.info = Some(info);
                        self.ip.error = None;
                        self.ip.fetched_at = Some(Instant::now());
                    }
                    Err(err) => self.ip.error = Some(err),
                }
                Vec::new()
            }
            Event::ProfileBusy { uid, busy } => {
                if busy {
                    self.profiles.pending.insert(uid);
                } else {
                    self.profiles.pending.remove(&uid);
                }
                Vec::new()
            }
        }
    }

    // ----- key handling -----------------------------------------------------
    fn on_key(&mut self, key: KeyEvent) -> Vec<Command> {
        if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
            return Vec::new();
        }
        self.drag_anchor = None;
        self.selection = None;
        if self.overlay.is_some() {
            return self.on_overlay_key(key);
        }
        if self.searching() {
            return self.on_filter_key(key);
        }
        if let Some(commands) = self.on_global_key(key) {
            return commands;
        }
        match self.tab {
            Tab::Home => self.on_home_key(key),
            Tab::Proxies => self.on_proxies_key(key),
            Tab::Profiles => self.on_profiles_key(key),
            Tab::Connections => self.on_connections_key(key),
            Tab::Rules => self.on_rules_key(key),
            Tab::Logs => self.on_logs_key(key),
            Tab::Settings => self.on_settings_key(key),
        }
    }
    fn on_global_key(&mut self, key: KeyEvent) -> Option<Vec<Command>> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c') if ctrl => Some(self.request_quit()),
            KeyCode::Char('q') => Some(self.request_quit()),
            KeyCode::Char('?') => {
                self.overlay = Some(Overlay::Help { scroll: 0 });
                Some(Vec::new())
            }
            KeyCode::Char('y') => Some(self.copy_current()),
            KeyCode::Char('1') => Some(self.switch_tab(Tab::Home)),
            KeyCode::Char('2') => Some(self.switch_tab(Tab::Proxies)),
            KeyCode::Char('3') => Some(self.switch_tab(Tab::Profiles)),
            KeyCode::Char('4') => Some(self.switch_tab(Tab::Connections)),
            KeyCode::Char('5') => Some(self.switch_tab(Tab::Logs)),
            KeyCode::Char('6') => Some(self.switch_tab(Tab::Settings)),
            KeyCode::Char('7') => Some(self.switch_tab(Tab::Rules)),
            KeyCode::Char('p') if ctrl => {
                self.overlay = Some(Overlay::Palette {
                    input: TextInput::new(""),
                    cursor: 0,
                });
                Some(Vec::new())
            }
            KeyCode::Char(':') => {
                self.overlay = Some(Overlay::Palette {
                    input: TextInput::new(""),
                    cursor: 0,
                });
                Some(Vec::new())
            }
            KeyCode::Char(']') => Some(self.switch_tab(self.tab.next())),
            KeyCode::Char('[') => Some(self.switch_tab(self.tab.prev())),
            KeyCode::Char('r') => Some(self.refresh_current_tab()),
            KeyCode::Char('m') => Some(vec![Command::SetMode(self.mode.next())]),
            // `m` cycles; `M` opens the picker that was drawn but unreachable.
            // Cycling is fine for three values, but the picker shows which mode
            // is active and lets the user see all of them at once.
            KeyCode::Char('M') => {
                self.overlay = Some(Overlay::ModePicker {
                    cursor: self.mode.index(),
                });
                Some(Vec::new())
            }

            KeyCode::Char('p') => Some(vec![Command::SetSystemProxy(self.sysproxy.is_none())]),
            KeyCode::Char('s') => Some(self.toggle_core()),
            KeyCode::Char('S') => Some(vec![Command::RestartCore]),
            _ => None,
        }
    }
    fn toggle_core(&mut self) -> Vec<Command> {
        match self.core.state {
            CoreState::Stopped | CoreState::Error(_) => vec![Command::StartCore],
            CoreState::Starting => {
                self.toast = Some(Toast {
                    level: ToastLevel::Info,
                    text: crate::i18n::t("msg.core_starting").into(),
                    at: Instant::now(),
                });
                Vec::new()
            }
            CoreState::Running | CoreState::External => {
                if self.core.state == CoreState::External {
                    self.toast = Some(Toast {
                        level: ToastLevel::Warn,
                        text: crate::i18n::t("msg.external_state").into(),
                        at: Instant::now(),
                    });
                    return Vec::new();
                }
                vec![Command::StopCore]
            }
        }
    }
    fn switch_tab(&mut self, tab: Tab) -> Vec<Command> {
        self.tab = tab;
        if tab == Tab::Proxies {
            self.proxies.filter_editing = false;
        }
        vec![Command::TabChanged(tab)]
    }
    fn refresh_current_tab(&mut self) -> Vec<Command> {
        match self.tab {
            Tab::Home => vec![Command::RefreshAll, Command::RefreshIp],
            Tab::Proxies => vec![Command::RefreshProxies],
            Tab::Profiles => match self.profiles.current() {
                Some(profile) => vec![Command::UpdateProfile {
                    uid: profile.uid.clone(),
                }],
                None => vec![Command::RefreshAll],
            },
            Tab::Connections => vec![Command::RefreshConnections],
            Tab::Rules => vec![Command::RefreshRules],
            Tab::Logs => Vec::new(),
            Tab::Settings => vec![Command::RefreshSystemProxy],
        }
    }
    fn request_quit(&mut self) -> Vec<Command> {
        // Quitting always asks first: from the settings page a stray `q` should
        // not end the session.
        let body = if self.core_active() {
            if self.settings.stop_core_on_exit {
                // `stop core on exit` only applies to a core this window started.
                crate::i18n::t("dialog.quit.core_stops")
            } else {
                crate::i18n::t("dialog.quit.core_keeps")
            }
        } else {
            crate::i18n::t("dialog.quit.body")
        };
        self.overlay = Some(Overlay::Confirm(ConfirmDialog {
            title: crate::i18n::t("dialog.quit.title").into(),
            body: body.into(),
            confirm_label: crate::i18n::t("dialog.quit.label").into(),
            action: ConfirmAction::Quit,
        }));
        Vec::new()
    }

    // ----- mouse ------------------------------------------------------------
    /// The target under a cell, if any.
    ///
    /// Later registrations win, because they were drawn on top of the earlier
    /// ones — a dialog over a list, for instance.
    pub fn hit(&self, column: u16, row: u16) -> Option<Hit> {
        let point = ratatui::layout::Position { x: column, y: row };
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(point))
            .map(|(_, hit)| *hit)
    }

    fn on_mouse(&mut self, event: crate::protocol::MouseEvent) -> Vec<Command> {
        use crate::protocol::MouseAction;
        match event.action {
            MouseAction::Drag => {
                let pos = (event.column, event.row);
                let anchor = *self.drag_anchor.get_or_insert(pos);
                if anchor != pos {
                    self.selection = Some((anchor, pos));
                }
                return Vec::new();
            }
            MouseAction::Up => {
                self.drag_anchor = None;
                if let Some((start, end)) = self.selection.take()
                    && start != end
                {
                    return vec![Command::CopySelection { start, end }];
                }
                return Vec::new();
            }
            _ => {
                self.drag_anchor = None;
                self.selection = None;
            }
        }
        // A popup owns the mouse while it is open: background page hits are
        // cleared in `overlay::draw`, so clicks can only target the modal itself.
        if self.overlay.is_some() {
            return match event.action {
                MouseAction::ScrollUp => {
                    self.wheel_overlay(-3);
                    Vec::new()
                }
                MouseAction::ScrollDown => {
                    self.wheel_overlay(3);
                    Vec::new()
                }
                MouseAction::Click => {
                    self.drag_anchor = Some((event.column, event.row));
                    self.click_overlay(event.column, event.row, false)
                }
                MouseAction::DoubleClick => self.click_overlay(event.column, event.row, true),
                MouseAction::RightClick => {
                    if let Some(Overlay::Info { body, .. }) = &self.overlay
                        && !body.is_empty()
                    {
                        vec![Command::CopyText(body.clone())]
                    } else {
                        Vec::new()
                    }
                }
                MouseAction::MiddleClick | MouseAction::Drag | MouseAction::Up => Vec::new(),
            };
        }
        match event.action {
            MouseAction::ScrollUp => self.wheel(-3, event.column, event.row),
            MouseAction::ScrollDown => self.wheel(3, event.column, event.row),
            MouseAction::Click => {
                self.drag_anchor = Some((event.column, event.row));
                self.click(event.column, event.row)
            }
            MouseAction::DoubleClick => {
                if matches!(
                    self.hit(event.column, event.row),
                    Some(Hit::ChoiceOption(_))
                ) {
                    return self.click(event.column, event.row);
                }
                let mut commands = self.click(event.column, event.row);
                commands.extend(self.activate());
                commands
            }
            MouseAction::RightClick => {
                let mut commands = self.click(event.column, event.row);
                commands.extend(self.copy_current());
                commands
            }
            MouseAction::MiddleClick => self.middle_click(event.column, event.row),
            MouseAction::Drag | MouseAction::Up => Vec::new(),
        }
    }

    /// Plain text for the currently focused item on the active tab, omitting
    /// UI chrome and never exposing masked secrets.
    pub fn copy_current(&self) -> Vec<Command> {
        let text = match self.tab {
            Tab::Home => self
                .ip
                .info
                .as_ref()
                .map(|info| info.ip.clone())
                .filter(|ip| !ip.is_empty())
                .or_else(|| Some(self.settings.api_base())),
            Tab::Proxies => match self.proxies.focus {
                Pane::Groups => self.current_group_name(),
                Pane::Nodes => {
                    let nodes = self.visible_nodes();
                    self.proxies
                        .nodes
                        .selected()
                        .and_then(|idx| nodes.get(idx))
                        .map(|row| row.name.clone())
                }
            },
            Tab::Profiles => self
                .profiles
                .state
                .selected()
                .and_then(|idx| self.profiles.items.get(idx))
                .map(|p| p.url.clone().unwrap_or_else(|| p.name.clone())),
            Tab::Connections => {
                if self.connections.group_by != ConnectionsGroupBy::None {
                    let groups = self.grouped_connections();
                    self.connections
                        .state
                        .selected()
                        .and_then(|idx| groups.get(idx))
                        .map(|g| g.key.clone())
                } else {
                    let conns = self.visible_connections();
                    self.connections
                        .state
                        .selected()
                        .and_then(|idx| conns.get(idx))
                        .map(|c| c.target())
                }
            }
            Tab::Rules => {
                let rules = self.visible_rules();
                self.rules
                    .state
                    .selected()
                    .and_then(|idx| rules.get(idx))
                    .map(|(_, r)| format!("{},{},{}", r.rule_type, r.payload, r.proxy))
            }
            Tab::Logs => {
                let ids = self.visible_log_ids();
                let visible = self.visible_logs();
                self.logs
                    .selected_index(&ids)
                    .and_then(|idx| visible.get(idx))
                    .or_else(|| visible.last())
                    .map(|line| line.text.clone())
            }
            Tab::Settings => self
                .settings_tab
                .field()
                .filter(|field| *field != SettingField::Secret)
                .map(|field| field.value(&self.settings))
                .filter(|value| !value.is_empty()),
        };
        match text {
            Some(value) if !value.is_empty() => vec![Command::CopyText(value)],
            _ => Vec::new(),
        }
    }

    /// Middle-click quick actions: test node, close connection, or switch tab.
    fn middle_click(&mut self, column: u16, row: u16) -> Vec<Command> {
        match self.hit(column, row) {
            Some(Hit::Node(index)) => {
                self.proxies.focus = Pane::Nodes;
                self.proxies.nodes.select(Some(index));
                let nodes = self.visible_nodes();
                if let Some(node) = nodes.get(index) {
                    let provider = self
                        .proxies
                        .catalog
                        .as_ref()
                        .and_then(|c| c.node(&node.name))
                        .and_then(|n| n.provider.clone());
                    self.proxies.pending.insert(node.name.clone());
                    vec![Command::TestNode {
                        name: node.name.clone(),
                        provider,
                    }]
                } else {
                    Vec::new()
                }
            }
            Some(Hit::Connection(index)) => {
                self.connections.state.select(Some(index));
                if self.connections.group_by != ConnectionsGroupBy::None {
                    let groups = self.grouped_connections();
                    groups
                        .get(index)
                        .map(|g| vec![Command::CloseConnections(g.ids.clone())])
                        .unwrap_or_default()
                } else {
                    let list = self.visible_connections();
                    list.get(index)
                        .map(|c| vec![Command::CloseConnection { id: c.id.clone() }])
                        .unwrap_or_default()
                }
            }
            Some(Hit::Tab(tab)) => self.switch_tab(tab),
            _ => Vec::new(),
        }
    }

    /// Execute the action associated with a clicked footer hint chip.
    fn trigger_footer_hint(&mut self, keys: &'static str) -> Vec<Command> {
        let code = match keys {
            "?" => Some(KeyCode::Char('?')),
            "q" => Some(KeyCode::Char('q')),
            "/" => Some(KeyCode::Char('/')),
            "r" => Some(KeyCode::Char('r')),
            "t" => Some(KeyCode::Char('t')),
            "T" => Some(KeyCode::Char('T')),
            "o" => Some(KeyCode::Char('o')),
            "a" => Some(KeyCode::Char('a')),
            "v" => Some(KeyCode::Char('v')),
            "x" => Some(KeyCode::Char('x')),
            "X" => Some(KeyCode::Char('X')),
            "f" => Some(KeyCode::Char('f')),
            "E" => Some(KeyCode::Char('E')),
            "y" => Some(KeyCode::Char('y')),
            ":" | "Ctrl+P" => Some(KeyCode::Char(':')),
            "Enter" => Some(KeyCode::Enter),
            "Esc" => Some(KeyCode::Esc),
            _ => None,
        };
        match code {
            Some(c) => self.on_key(KeyEvent::new(c, KeyModifiers::NONE)),
            None => Vec::new(),
        }
    }

    fn move_rule_cursor(&mut self, delta: i32) {
        let count = self.visible_rules().len();
        if count == 0 {
            self.rules.state.select(None);
            return;
        }
        let current = self.rules.state.selected().unwrap_or(0) as i32;
        let next = (current + delta).clamp(0, count.saturating_sub(1) as i32) as usize;
        self.rules.state.select(Some(next));
    }

    fn on_rules_key(&mut self, key: KeyEvent) -> Vec<Command> {
        if self.rules.filter_editing {
            match self.rules.filter.handle(key) {
                InputOutcome::Submitted => {
                    self.rules.filter_editing = false;
                }
                InputOutcome::Cancelled => {
                    self.rules.filter_editing = false;
                    self.rules.filter.clear();
                }
                InputOutcome::Changed => {
                    let count = self.visible_rules().len();
                    self.rules
                        .state
                        .select(if count > 0 { Some(0) } else { None });
                }
                InputOutcome::Ignored => {}
            }
            return Vec::new();
        }
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.move_rule_cursor(1);
                Vec::new()
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.move_rule_cursor(-1);
                Vec::new()
            }
            KeyCode::Char('g') => {
                if !self.visible_rules().is_empty() {
                    self.rules.state.select(Some(0));
                }
                Vec::new()
            }
            KeyCode::Char('G') => {
                let count = self.visible_rules().len();
                if count > 0 {
                    self.rules.state.select(Some(count - 1));
                }
                Vec::new()
            }
            KeyCode::Char('/') => {
                self.rules.filter_editing = true;
                Vec::new()
            }
            KeyCode::Esc => {
                self.rules.filter.clear();
                self.rules.last_match = None;
                Vec::new()
            }
            KeyCode::Char('t') => {
                self.overlay = Some(Overlay::Input(InputDialog {
                    title: crate::i18n::t("rules.test_prompt").to_string(),
                    hint: String::new(),
                    input: TextInput::new(""),
                    purpose: InputPurpose::TestRule,
                    secret: false,
                }));
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn palette_matches(&self, query: &str) -> Vec<(PaletteAction, String)> {
        let q = query.trim().to_lowercase();
        let all = [
            (
                PaletteAction::SwitchTab(Tab::Home),
                format!("Tab: {}", Tab::Home.title()),
            ),
            (
                PaletteAction::SwitchTab(Tab::Proxies),
                format!("Tab: {}", Tab::Proxies.title()),
            ),
            (
                PaletteAction::SwitchTab(Tab::Profiles),
                format!("Tab: {}", Tab::Profiles.title()),
            ),
            (
                PaletteAction::SwitchTab(Tab::Connections),
                format!("Tab: {}", Tab::Connections.title()),
            ),
            (
                PaletteAction::SwitchTab(Tab::Logs),
                format!("Tab: {}", Tab::Logs.title()),
            ),
            (
                PaletteAction::SwitchTab(Tab::Settings),
                format!("Tab: {}", Tab::Settings.title()),
            ),
            (
                PaletteAction::SwitchTab(Tab::Rules),
                format!("Tab: {}", Tab::Rules.title()),
            ),
            (
                PaletteAction::ToggleSystemProxy,
                "Toggle System Proxy".to_string(),
            ),
            (PaletteAction::ToggleTun, "Toggle TUN Mode".to_string()),
            (
                PaletteAction::CycleMode,
                "Cycle Proxy Mode (Rule/Global/Direct)".to_string(),
            ),
            (
                PaletteAction::TestGroup,
                "Test Current Proxy Group Latency".to_string(),
            ),
            (
                PaletteAction::ToggleAliveOnly,
                "Toggle Alive-Only Proxy Filter".to_string(),
            ),
            (
                PaletteAction::CycleConnGroup,
                "Cycle Connections Grouping (Flat/Process/Host/Node)".to_string(),
            ),
            (
                PaletteAction::TestRule,
                "Simulate Route Match (Rules)".to_string(),
            ),
            (
                PaletteAction::SwitchEndpoint,
                "Switch Controller Endpoint (Local / Remote)".to_string(),
            ),
            (
                PaletteAction::RotateSecret,
                "Rotate API Secret (CSPRNG)".to_string(),
            ),
            (
                PaletteAction::CycleTheme,
                "Cycle Colour Theme (Default / Light / High Contrast)".to_string(),
            ),
            (
                PaletteAction::ExportDiagnostics,
                "Export Diagnostics Bundle".to_string(),
            ),
            (PaletteAction::ExportLogs, "Export Visible Logs".to_string()),
            (PaletteAction::Help, "Open Help".to_string()),
        ];
        if q.is_empty() {
            return all.into_iter().collect();
        }
        let mut exact = Vec::new();
        let mut fuzzy = Vec::new();
        for (action, label) in all {
            let lower = label.to_lowercase();
            if lower.contains(&q) {
                exact.push((action, label));
            } else if fuzzy_matches(&lower, &q) {
                fuzzy.push((action, label));
            }
        }
        exact.extend(fuzzy);
        exact
    }

    fn run_palette_action(&mut self, action: PaletteAction) -> Vec<Command> {
        match action {
            PaletteAction::SwitchTab(tab) => self.switch_tab(tab),
            PaletteAction::ToggleSystemProxy => {
                let on = self.sysproxy.is_some();
                vec![Command::SetSystemProxy(!on)]
            }
            PaletteAction::ToggleTun => vec![Command::SetTun(!self.settings.tun)],
            PaletteAction::CycleMode => vec![Command::SetMode(self.mode.next())],
            PaletteAction::TestGroup => self
                .current_group_name()
                .map(|group| vec![Command::TestGroup { group }])
                .unwrap_or_default(),
            PaletteAction::ToggleAliveOnly => {
                self.proxies.only_alive = !self.proxies.only_alive;
                Vec::new()
            }
            PaletteAction::CycleConnGroup => {
                self.connections.group_by = self.connections.group_by.next();
                self.connections.state.select(Some(0));
                Vec::new()
            }
            PaletteAction::TestRule => {
                self.tab = Tab::Rules;
                self.overlay = Some(Overlay::Input(InputDialog {
                    title: crate::i18n::t("rules.test_prompt").to_string(),
                    hint: String::new(),
                    input: TextInput::new(""),
                    purpose: InputPurpose::TestRule,
                    secret: false,
                }));
                Vec::new()
            }
            PaletteAction::SwitchEndpoint => {
                self.overlay = Some(Overlay::EndpointPicker { cursor: 0 });
                Vec::new()
            }
            PaletteAction::RotateSecret => vec![Command::RotateSecret],
            PaletteAction::CycleTheme => {
                let mut next = self.settings.clone();
                next.theme = match next.theme {
                    crate::settings::ThemePreset::Default => crate::settings::ThemePreset::Light,
                    crate::settings::ThemePreset::Light => {
                        crate::settings::ThemePreset::HighContrast
                    }
                    crate::settings::ThemePreset::HighContrast => {
                        crate::settings::ThemePreset::Default
                    }
                };
                self.settings.theme = next.theme;
                vec![Command::SaveSettings(Box::new(next))]
            }
            PaletteAction::ExportDiagnostics => vec![Command::ExportDiagnostics],
            PaletteAction::ExportLogs => {
                let body = self
                    .visible_logs()
                    .iter()
                    .map(|l| format!("{} [{}] {}", l.ts, l.level.label(), l.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                vec![Command::ExportLogs(body)]
            }
            PaletteAction::Help => {
                self.overlay = Some(Overlay::Help { scroll: 0 });
                Vec::new()
            }
        }
    }

    fn activate_endpoint_option(&mut self, index: usize) -> Vec<Command> {
        if index == 0 {
            return vec![Command::SwitchEndpoint(None)];
        }
        if let Some(ep) = self.settings.endpoints.get(index - 1) {
            return vec![Command::SwitchEndpoint(Some(ep.name.clone()))];
        }
        self.overlay = Some(Overlay::Input(InputDialog {
            title: crate::i18n::t("endpoint.add_prompt").to_string(),
            hint: "router|192.168.1.1:9090|secret".to_string(),
            input: TextInput::new(""),
            purpose: InputPurpose::AddEndpoint,
            secret: false,
        }));
        Vec::new()
    }

    /// Show a concise confirmation toast after a clipboard copy completes.
    pub fn notify_copied(&mut self, text: &str) {
        let first_line = text.lines().next().unwrap_or(text).trim();
        let preview = crate::ui::text::truncate(first_line, 36);
        self.toast = Some(Toast {
            level: ToastLevel::Info,
            text: crate::i18n::t_args("msg.copied", &[("value", &preview)]),
            at: Instant::now(),
        });
    }

    /// Move the cursor to what was clicked, without doing anything else.
    ///
    /// A single click never activates: switching a node or applying a profile by
    /// accident is far worse than having to click twice.
    fn click(&mut self, column: u16, row: u16) -> Vec<Command> {
        match self.hit(column, row) {
            Some(Hit::Tab(tab)) => self.switch_tab(tab),
            Some(Hit::Group(index)) => {
                self.proxies.focus = Pane::Groups;
                self.proxies.groups.select(Some(index));
                self.proxies.nodes.select(Some(0));
                Vec::new()
            }
            Some(Hit::Node(index)) => {
                self.proxies.focus = Pane::Nodes;
                self.proxies.nodes.select(Some(index));
                Vec::new()
            }
            Some(Hit::Profile(index)) => {
                self.profiles.state.select(Some(index));
                Vec::new()
            }
            Some(Hit::Connection(index)) => {
                self.connections.state.select(Some(index));
                Vec::new()
            }
            Some(Hit::Rule(index)) => {
                self.rules.state.select(Some(index));
                Vec::new()
            }
            Some(Hit::FooterHint(keys)) => self.trigger_footer_hint(keys),
            Some(Hit::LogLine(seq)) => {
                self.logs.selected_seq = Some(seq);
                self.logs.follow = false;
                Vec::new()
            }
            Some(Hit::SettingCard(card)) => {
                self.settings_tab.choosing = None;
                self.settings_tab.card = card;
                self.settings_tab.item = 0;
                Vec::new()
            }
            Some(Hit::SettingRow(card, item)) => {
                self.settings_tab.choosing = None;
                self.settings_tab.card = card;
                self.settings_tab.item = item;
                Vec::new()
            }
            Some(Hit::ChoiceOption(index)) => {
                if self.settings_tab.choosing.is_some() {
                    self.settings_tab.choosing = None;
                    if let Some(field) = self.settings_tab.field() {
                        let mut next = self.settings.clone();
                        if field.apply_choice(&mut next, index) {
                            return vec![Command::SaveSettings(Box::new(next))];
                        }
                    }
                }
                Vec::new()
            }
            Some(
                Hit::PanelRow(_)
                | Hit::ModeOption(_)
                | Hit::ConfirmAccept
                | Hit::ConfirmCancel
                | Hit::ModalFrame
                | Hit::PaletteItem(_)
                | Hit::EndpointOption(_),
            ) => Vec::new(),
            None => {
                self.settings_tab.choosing = None;
                Vec::new()
            }
        }
    }

    fn click_overlay(&mut self, column: u16, row: u16, double: bool) -> Vec<Command> {
        let hit = self.hit(column, row);
        match self.overlay.clone() {
            Some(Overlay::Confirm(dialog)) => match hit {
                Some(Hit::ConfirmAccept) => {
                    self.overlay = None;
                    self.confirm(dialog.action)
                }
                Some(Hit::ConfirmCancel) | None => {
                    self.overlay = None;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Some(Overlay::Palette { input, .. }) => match hit {
                Some(Hit::PaletteItem(index)) => {
                    let items = self.palette_matches(input.value());
                    self.overlay = None;
                    if let Some((action, _)) = items.get(index) {
                        let action = *action;
                        self.run_palette_action(action)
                    } else {
                        Vec::new()
                    }
                }
                None => {
                    self.overlay = None;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Some(Overlay::EndpointPicker { .. }) => match hit {
                Some(Hit::EndpointOption(index)) => {
                    self.overlay = None;
                    self.activate_endpoint_option(index)
                }
                None => {
                    self.overlay = None;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Some(Overlay::ModePicker { .. }) => match hit {
                Some(Hit::ModeOption(index)) if index < Mode::ALL.len() => {
                    if double {
                        self.overlay = None;
                        vec![Command::SetMode(Mode::ALL[index])]
                    } else {
                        self.overlay = Some(Overlay::ModePicker { cursor: index });
                        Vec::new()
                    }
                }
                None => {
                    self.overlay = None;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Some(Overlay::Panel(mut dialog)) => match hit {
                Some(Hit::ChoiceOption(index)) if dialog.choosing.is_some() => {
                    dialog.choosing = Some(index);
                    self.on_panel_key(dialog, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
                }
                Some(Hit::PanelRow(index)) => {
                    let count = self.panel_rows(dialog.rows).len();
                    if index < count {
                        dialog.choosing = None;
                        dialog.editing = None;
                        dialog.cursor = index;
                        if double {
                            return self.on_panel_key(
                                dialog,
                                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                            );
                        }
                        self.overlay = Some(Overlay::Panel(dialog));
                    }
                    Vec::new()
                }
                None if dialog.editing.is_none() => {
                    if dialog.choosing.is_some() {
                        dialog.choosing = None;
                        self.overlay = Some(Overlay::Panel(dialog));
                    } else {
                        self.overlay = None;
                    }
                    Vec::new()
                }
                _ => Vec::new(),
            },
            // Help / Info / Input ignore backdrop clicks so scrolling or stray
            // clicks never discard text or close a long reference popup.
            _ => Vec::new(),
        }
    }

    /// Do to the cursor what `Enter` would do where the click landed.
    ///
    /// Delegating to the key handlers keeps one implementation of "Enter" per
    /// page instead of a mouse-only copy that would drift away from it.
    fn activate(&mut self) -> Vec<Command> {
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        match self.tab {
            Tab::Proxies => self.on_proxies_enter(),
            Tab::Profiles => self.on_profiles_key(enter),
            Tab::Connections => self.on_connections_key(enter),
            Tab::Logs => self.on_logs_key(enter),
            Tab::Settings => self.open_setting_panel(),
            Tab::Home | Tab::Rules => Vec::new(),
        }
    }

    /// The wheel moves the cursor of the list the page is showing.
    ///
    /// Turning mouse reporting on takes the terminal's own scrollback away, so
    /// the wheel has to do something; three rows is a page-turn feel that does
    /// not overshoot a six-row list.
    fn wheel(&mut self, delta: i32, column: u16, row: u16) -> Vec<Command> {
        if matches!(self.hit(column, row), Some(Hit::Tab(_))) {
            let next = if delta < 0 {
                self.tab.prev()
            } else {
                self.tab.next()
            };
            return self.switch_tab(next);
        }
        match self.tab {
            Tab::Proxies => {
                match self.hit(column, row) {
                    Some(Hit::Group(_)) => self.proxies.focus = Pane::Groups,
                    Some(Hit::Node(_)) => self.proxies.focus = Pane::Nodes,
                    _ => {}
                }
                self.move_proxy_cursor(delta);
            }
            Tab::Profiles => self.move_profile_cursor(delta),
            Tab::Connections => self.move_connection_cursor(delta),
            Tab::Rules => self.move_rule_cursor(delta),
            Tab::Logs => self.move_log_cursor(delta.signum(), false),
            Tab::Settings => {
                if let Some(cursor) = self.settings_tab.choosing {
                    if let Some(field) = self.settings_tab.field() {
                        let count = field.options().len();
                        let next = if delta < 0 {
                            cursor.saturating_sub(1)
                        } else {
                            (cursor + 1).min(count.saturating_sub(1))
                        };
                        self.settings_tab.choosing = Some(next);
                    }
                } else {
                    self.settings_tab.move_item(delta.signum());
                }
            }
            Tab::Home => {
                if delta < 0 {
                    self.home_scroll = self.home_scroll.saturating_sub(delta.unsigned_abs() as u16);
                } else {
                    self.home_scroll = self.home_scroll.saturating_add(delta as u16);
                }
            }
        }
        Vec::new()
    }

    fn wheel_overlay(&mut self, delta: i32) {
        let (width, height) = self.viewport;
        let area = ratatui::layout::Rect::new(0, 0, width, height);
        match self.overlay.clone() {
            Some(Overlay::Help { scroll }) => {
                let (max_scroll, _) = crate::ui::overlay::help_scroll_metrics(area);
                let next = if delta < 0 {
                    scroll.saturating_sub(delta.unsigned_abs() as usize)
                } else {
                    scroll.saturating_add(delta as usize)
                };
                self.overlay = Some(Overlay::Help {
                    scroll: next.min(max_scroll),
                });
            }
            Some(Overlay::Info {
                title,
                body,
                scroll,
            }) => {
                let (max_scroll, _) = crate::ui::overlay::info_scroll_metrics(&body, area);
                let next = if delta < 0 {
                    scroll.saturating_sub(delta.unsigned_abs() as usize)
                } else {
                    scroll.saturating_add(delta as usize)
                };
                self.overlay = Some(Overlay::Info {
                    title,
                    body,
                    scroll: next.min(max_scroll),
                });
            }
            Some(Overlay::ModePicker { cursor }) => {
                let next = if delta < 0 {
                    (cursor + Mode::ALL.len() - 1) % Mode::ALL.len()
                } else {
                    (cursor + 1) % Mode::ALL.len()
                };
                self.overlay = Some(Overlay::ModePicker { cursor: next });
            }
            Some(Overlay::Panel(mut dialog)) => {
                if let Some(option) = dialog.choosing {
                    let count = self
                        .panel_rows(dialog.rows)
                        .get(dialog.cursor)
                        .map_or(0, |row| row.options.len());
                    dialog.choosing = Some(if delta < 0 {
                        option.saturating_sub(1)
                    } else {
                        (option + 1).min(count.saturating_sub(1))
                    });
                } else if dialog.editing.is_none() {
                    let count = self.panel_rows(dialog.rows).len();
                    dialog.cursor = if delta < 0 {
                        dialog.cursor.saturating_sub(1)
                    } else {
                        (dialog.cursor + 1).min(count.saturating_sub(1))
                    };
                }
                self.overlay = Some(Overlay::Panel(dialog));
            }
            _ => {}
        }
    }
    // ----- filter editing ---------------------------------------------------
    fn on_filter_key(&mut self, key: KeyEvent) -> Vec<Command> {
        let logs_previous_top = (self.tab == Tab::Logs).then(|| self.log_at_top()).flatten();
        let outcome = match self.tab {
            Tab::Proxies => self.proxies.filter.handle(key),
            Tab::Connections => self.connections.filter.handle(key),
            Tab::Logs => self.logs.filter.handle(key),
            _ => InputOutcome::Ignored,
        };
        match outcome {
            InputOutcome::Changed => self.clamp_filtered_selection(logs_previous_top),
            InputOutcome::Submitted => {
                self.end_filter_editing();
                self.clamp_filtered_selection(logs_previous_top);
            }
            InputOutcome::Cancelled => {
                match self.tab {
                    Tab::Proxies => self.proxies.filter.clear(),
                    Tab::Connections => self.connections.filter.clear(),
                    Tab::Logs => self.logs.filter.clear(),
                    _ => {}
                }
                self.end_filter_editing();
                self.clamp_filtered_selection(logs_previous_top);
            }
            InputOutcome::Ignored => {}
        }
        Vec::new()
    }
    fn end_filter_editing(&mut self) {
        self.proxies.filter_editing = false;
        self.connections.filter_editing = false;
        self.logs.filter_editing = false;
    }

    /// Pasted text goes to whatever input currently has the cursor.
    ///
    /// A paste is inserted as text, never replayed as keys: a newline inside a
    /// pasted block must not submit a dialog, and a pasted `j` must not scroll.
    fn on_paste(&mut self, text: String) -> Vec<Command> {
        let text = paste_text(&text);
        if text.is_empty() {
            return Vec::new();
        }
        match self.overlay.clone() {
            Some(Overlay::Input(mut dialog)) => {
                dialog.input.insert(&text);
                self.overlay = Some(Overlay::Input(dialog));
                Vec::new()
            }
            Some(Overlay::Panel(mut dialog)) => {
                // Only a row that is already being edited accepts text; opening
                // an editor for it would be a second, silent mode change.
                match dialog.editing.as_mut() {
                    Some(input) => input.insert(&text),
                    None => return Vec::new(),
                }
                self.overlay = Some(Overlay::Panel(dialog));
                Vec::new()
            }
            Some(_) => Vec::new(),
            None => {
                let logs_previous_top =
                    (self.tab == Tab::Logs).then(|| self.log_at_top()).flatten();
                let input = match self.tab {
                    Tab::Proxies if self.proxies.filter_editing => &mut self.proxies.filter,
                    Tab::Connections if self.connections.filter_editing => {
                        &mut self.connections.filter
                    }
                    Tab::Logs if self.logs.filter_editing => &mut self.logs.filter,
                    _ => return Vec::new(),
                };
                input.insert(&text);
                self.clamp_filtered_selection(logs_previous_top);
                Vec::new()
            }
        }
    }
    fn clamp_filtered_selection(&mut self, logs_previous_top: Option<u64>) {
        match self.tab {
            Tab::Proxies => {
                let total = self.visible_nodes().len();
                if total == 0 {
                    self.proxies.nodes.select(None);
                } else {
                    let index = self.proxies.node_cursor().min(total - 1);
                    self.proxies.nodes.select(Some(index));
                }
            }
            Tab::Connections => {
                let total = self.visible_connections().len();
                if total == 0 {
                    self.connections.state.select(None);
                } else {
                    let index = self.connections.cursor().min(total - 1);
                    self.connections.state.select(Some(index));
                }
            }
            Tab::Logs => self.sync_logs(logs_previous_top),
            _ => {}
        }
    }

    // ----- proxies tab ------------------------------------------------------

    /// Home page: scrolling plus the card actions whose keys are global (`s`,
    /// `S`, `p`, `m`, `r`) are handled before this point.
    fn on_home_key(&mut self, key: KeyEvent) -> Vec<Command> {
        const PAGE: u16 = 10;
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.home_scroll = self.home_scroll.saturating_add(1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.home_scroll = self.home_scroll.saturating_sub(1);
            }
            KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.home_scroll = self.home_scroll.saturating_add(PAGE);
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.home_scroll = self.home_scroll.saturating_sub(PAGE);
            }
            KeyCode::PageDown => {
                self.home_scroll = self.home_scroll.saturating_add(PAGE);
            }
            KeyCode::PageUp => {
                self.home_scroll = self.home_scroll.saturating_sub(PAGE);
            }
            KeyCode::Char('g') => self.home_scroll = 0,
            KeyCode::Char('G') => self.home_scroll = u16::MAX,
            KeyCode::Char('t') => return vec![Command::SetTun(!self.settings.tun)],
            KeyCode::Char('i') => {
                self.ip.pending = true;
                self.ip.error = None;
                return vec![Command::RefreshIp];
            }
            KeyCode::Char('u') => {
                if let Some(uid) = self.profiles.selected.clone() {
                    return vec![Command::UpdateProfile { uid }];
                }
            }
            KeyCode::Char('U') => return vec![Command::UpdateAllProfiles],
            _ => {}
        }
        Vec::new()
    }
    fn on_proxies_key(&mut self, key: KeyEvent) -> Vec<Command> {
        // A retained catalog preserves selection after reconnect, but must not
        // accept actions while the displayed list is unavailable or obsolete.
        if !self.core_active() || !self.core.api_ready || !self.proxies.catalog_fresh {
            return Vec::new();
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let page = 10usize;
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.move_proxy_cursor(1);
                Vec::new()
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.move_proxy_cursor(-1);
                Vec::new()
            }
            KeyCode::Char('d') if ctrl => {
                self.move_proxy_cursor(page as i32);
                Vec::new()
            }
            KeyCode::Char('u') if ctrl => {
                self.move_proxy_cursor(-(page as i32));
                Vec::new()
            }
            KeyCode::Char('g') => {
                self.select_first();
                Vec::new()
            }
            KeyCode::Char('G') => {
                self.select_last();
                Vec::new()
            }
            KeyCode::Tab => {
                self.toggle_pane();
                Vec::new()
            }
            KeyCode::Char('l') | KeyCode::Right => {
                self.proxies.focus = Pane::Nodes;
                Vec::new()
            }
            KeyCode::Char('h') | KeyCode::Left => {
                if self.proxies.filter_editing {
                    self.proxies.filter_editing = false;
                }
                self.proxies.focus = Pane::Groups;
                Vec::new()
            }
            KeyCode::Enter => self.on_proxies_enter(),
            KeyCode::Char('/') => {
                self.proxies.focus = Pane::Nodes;
                self.proxies.filter_editing = true;
                Vec::new()
            }
            KeyCode::Esc => {
                if !self.proxies.filter.is_empty() {
                    self.proxies.filter.clear();
                    self.clamp_filtered_selection(None);
                } else {
                    self.proxies.focus = Pane::Groups;
                }
                Vec::new()
            }
            KeyCode::Char('t') => self.test_current(),
            KeyCode::Char('T') => self.test_group(),
            // `o` cycles the order of the node list; `.` jumps back to the node
            // the group is actually using, which is where latency tests start.
            KeyCode::Char('a') => {
                self.proxies.only_alive = !self.proxies.only_alive;
                let count = self.visible_nodes().len();
                if count == 0 {
                    self.proxies.nodes.select(None);
                } else if self.proxies.nodes.selected().is_none_or(|i| i >= count) {
                    self.proxies.nodes.select(Some(0));
                }
                Vec::new()
            }
            KeyCode::Char('o') => {
                self.cycle_node_sort();
                Vec::new()
            }
            KeyCode::Char('.') | KeyCode::Char(' ') => {
                self.jump_to_current_node();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Cycle the node order, keeping the cursor on the same node.
    ///
    /// Reordering without moving the cursor would leave the highlight on a
    /// different node, which reads as a random selection change.
    fn cycle_node_sort(&mut self) {
        let anchor = self
            .visible_nodes()
            .get(self.proxies.node_cursor())
            .map(|row| row.name.clone());
        self.proxies.sort = self.proxies.sort.next();
        let rows = self.visible_nodes();
        let Some(index) = anchor
            .and_then(|name| rows.iter().position(|row| row.name == name))
            .or(if rows.is_empty() { None } else { Some(0) })
        else {
            return;
        };
        self.proxies.nodes.select(Some(index));
    }

    /// Put the cursor on the node the group is currently using.
    fn jump_to_current_node(&mut self) {
        let rows = self.visible_nodes();
        let Some(index) = rows.iter().position(|row| row.current) else {
            return;
        };
        self.proxies.focus = Pane::Nodes;
        self.proxies.nodes.select(Some(index));
    }
    fn on_proxies_enter(&mut self) -> Vec<Command> {
        match self.proxies.focus {
            Pane::Groups => {
                self.proxies.focus = Pane::Nodes;
                if self.proxies.nodes.selected().is_none() && !self.visible_nodes().is_empty() {
                    self.proxies.nodes.select(Some(0));
                }
                Vec::new()
            }
            Pane::Nodes => {
                let nodes = self.visible_nodes();
                let Some(row) = nodes.get(self.proxies.node_cursor()) else {
                    return Vec::new();
                };
                if row.is_group {
                    self.proxies.focus = Pane::Groups;
                    if let Some(index) = self
                        .proxies
                        .catalog
                        .as_ref()
                        .and_then(|catalog| catalog.group_index(&row.name))
                    {
                        self.proxies.groups.select(Some(index));
                    }
                    self.proxies.focus = Pane::Nodes;
                    return Vec::new();
                }
                let Some(group) = self.current_group_name() else {
                    return Vec::new();
                };
                let name = row.name.clone();
                self.proxies.pending.insert(name.clone());
                vec![Command::SelectNode { group, node: name }]
            }
        }
    }
    fn test_current(&mut self) -> Vec<Command> {
        match self.proxies.focus {
            Pane::Groups => self.test_group(),
            Pane::Nodes => {
                let nodes = self.visible_nodes();
                let Some(row) = nodes.get(self.proxies.node_cursor()) else {
                    return Vec::new();
                };
                let name = row.name.clone();
                let provider = self
                    .proxies
                    .catalog
                    .as_ref()
                    .and_then(|catalog| catalog.provider_of(&name).map(str::to_string));
                self.proxies.pending.insert(name.clone());
                vec![Command::TestNode { name, provider }]
            }
        }
    }
    fn test_group(&mut self) -> Vec<Command> {
        let Some(group) = self.current_group() else {
            return Vec::new();
        };
        let name = group.name.clone();
        let members: Vec<String> = group.members.clone();
        for member in members {
            self.proxies.pending.insert(member);
        }
        vec![Command::TestGroup { group: name }]
    }
    fn toggle_pane(&mut self) {
        self.proxies.focus = match self.proxies.focus {
            Pane::Groups => Pane::Nodes,
            Pane::Nodes => Pane::Groups,
        };
    }
    fn move_proxy_cursor(&mut self, delta: i32) {
        match self.proxies.focus {
            Pane::Groups => {
                let total = self
                    .proxies
                    .catalog
                    .as_ref()
                    .map(|catalog| catalog.groups.len())
                    .unwrap_or(0);
                if total == 0 {
                    return;
                }
                let current = self.proxies.group_cursor();
                let next = step(current, delta, total);
                self.proxies.groups.select(Some(next));
                self.proxies.nodes.select(Some(0));
            }
            Pane::Nodes => {
                let total = self.visible_nodes().len();
                if total == 0 {
                    return;
                }
                let next = step(self.proxies.node_cursor(), delta, total);
                self.proxies.nodes.select(Some(next));
            }
        }
    }
    fn select_first(&mut self) {
        match self.proxies.focus {
            Pane::Groups => self.proxies.groups.select(Some(0)),
            Pane::Nodes => {
                if !self.visible_nodes().is_empty() {
                    self.proxies.nodes.select(Some(0));
                }
            }
        }
    }
    fn select_last(&mut self) {
        match self.proxies.focus {
            Pane::Groups => {
                let total = self
                    .proxies
                    .catalog
                    .as_ref()
                    .map(|catalog| catalog.groups.len())
                    .unwrap_or(0);
                if total > 0 {
                    self.proxies.groups.select(Some(total - 1));
                }
            }
            Pane::Nodes => {
                let total = self.visible_nodes().len();
                if total > 0 {
                    self.proxies.nodes.select(Some(total - 1));
                }
            }
        }
    }

    // ----- profiles tab -----------------------------------------------------
    fn on_profiles_key(&mut self, key: KeyEvent) -> Vec<Command> {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.move_profile_cursor(1);
                Vec::new()
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.move_profile_cursor(-1);
                Vec::new()
            }
            KeyCode::Char('g') => {
                if !self.profiles.items.is_empty() {
                    self.profiles.state.select(Some(0));
                }
                Vec::new()
            }
            KeyCode::Char('G') => {
                if !self.profiles.items.is_empty() {
                    self.profiles
                        .state
                        .select(Some(self.profiles.items.len() - 1));
                }
                Vec::new()
            }
            KeyCode::Enter => match self.profiles.current() {
                Some(profile) => vec![Command::ApplyProfile {
                    uid: profile.uid.clone(),
                }],
                None => Vec::new(),
            },
            KeyCode::Char('a') => {
                self.overlay = Some(Overlay::Input(InputDialog {
                    title: crate::i18n::t("dialog.add.title").into(),
                    hint: crate::i18n::t("dialog.add.hint").into(),
                    input: TextInput::new(""),
                    purpose: InputPurpose::AddSubscription,
                    secret: false,
                }));
                Vec::new()
            }
            KeyCode::Char('u') => match self.profiles.current() {
                Some(profile) => vec![Command::UpdateProfile {
                    uid: profile.uid.clone(),
                }],
                None => Vec::new(),
            },
            KeyCode::Char('U') => vec![Command::UpdateAllProfiles],
            KeyCode::Char('d') => match self.profiles.current() {
                Some(profile) => {
                    self.overlay = Some(Overlay::Confirm(ConfirmDialog {
                        title: crate::i18n::t("dialog.delete.title").into(),
                        body: crate::i18n::t_args("dialog.delete.body", &[("name", &profile.name)]),
                        confirm_label: crate::i18n::t("dialog.delete.label").into(),
                        action: ConfirmAction::DeleteProfile(profile.uid.clone()),
                    }));
                    Vec::new()
                }
                None => Vec::new(),
            },
            KeyCode::Char('R') => match self.profiles.current() {
                Some(profile) => {
                    self.overlay = Some(Overlay::Input(InputDialog {
                        title: crate::i18n::t("dialog.rename.title").into(),
                        hint: crate::i18n::t("dialog.rename.hint").into(),
                        input: TextInput::new(profile.name.clone()),
                        purpose: InputPurpose::RenameProfile(profile.uid.clone()),
                        secret: false,
                    }));
                    Vec::new()
                }
                None => Vec::new(),
            },
            _ => Vec::new(),
        }
    }
    fn move_profile_cursor(&mut self, delta: i32) {
        let total = self.profiles.items.len();
        if total == 0 {
            return;
        }
        let next = step(self.profiles.cursor(), delta, total);
        self.profiles.state.select(Some(next));
    }

    // ----- connections tab --------------------------------------------------
    fn on_connections_key(&mut self, key: KeyEvent) -> Vec<Command> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.move_connection_cursor(1);
                Vec::new()
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.move_connection_cursor(-1);
                Vec::new()
            }
            KeyCode::Char('d') if ctrl => {
                self.move_connection_cursor(10);
                Vec::new()
            }
            KeyCode::Char('u') if ctrl => {
                self.move_connection_cursor(-10);
                Vec::new()
            }
            KeyCode::Char('g') => {
                if !self.visible_connections().is_empty() {
                    self.connections.state.select(Some(0));
                }
                Vec::new()
            }
            KeyCode::Char('G') => {
                let total = self.visible_connections().len();
                if total > 0 {
                    self.connections.state.select(Some(total - 1));
                }
                Vec::new()
            }
            KeyCode::Char('/') => {
                self.connections.filter_editing = true;
                Vec::new()
            }
            KeyCode::Char('v') => {
                self.connections.group_by = self.connections.group_by.next();
                self.connections.state.select(Some(0));
                Vec::new()
            }
            KeyCode::Char('x') => {
                if self.connections.group_by != ConnectionsGroupBy::None {
                    let groups = self.grouped_connections();
                    if let Some(group) = self
                        .connections
                        .state
                        .selected()
                        .and_then(|index| groups.get(index))
                    {
                        vec![Command::CloseConnections(group.ids.clone())]
                    } else {
                        Vec::new()
                    }
                } else {
                    let id = self
                        .visible_connections()
                        .get(self.connections.cursor())
                        .map(|connection| connection.id.clone());
                    match id {
                        Some(id) => vec![Command::CloseConnection { id }],
                        None => Vec::new(),
                    }
                }
            }
            KeyCode::Char('X') => {
                self.overlay = Some(Overlay::Confirm(ConfirmDialog {
                    title: crate::i18n::t("dialog.close_all.title").into(),
                    body: crate::i18n::t("dialog.close_all.body").into(),
                    confirm_label: crate::i18n::t("dialog.close_all.label").into(),
                    action: ConfirmAction::CloseAllConnections,
                }));
                Vec::new()
            }
            KeyCode::Char('o') => {
                self.connections.sort = Some(self.connections.sort().next());
                self.connections.state.select(Some(0));
                Vec::new()
            }
            KeyCode::Enter => {
                if let Some(connection) = self.visible_connections().get(self.connections.cursor())
                {
                    let process = if connection.process().is_empty() {
                        "-".to_string()
                    } else {
                        connection.process().to_string()
                    };
                    let rows = [
                        ("dialog.conn.target", connection.target()),
                        (
                            "dialog.conn.network",
                            format!(
                                "{} {}",
                                connection.metadata.network, connection.metadata.kind
                            ),
                        ),
                        (
                            "dialog.conn.source",
                            format!(
                                "{}:{}",
                                connection.metadata.source_ip, connection.metadata.source_port
                            ),
                        ),
                        ("dialog.conn.node", connection.node().to_string()),
                        ("dialog.conn.chain", connection.chain()),
                        (
                            "dialog.conn.rule",
                            format!("{} {}", connection.rule, connection.rule_payload),
                        ),
                        ("dialog.conn.process", process),
                        (
                            "dialog.conn.upload",
                            crate::model::humanize_bytes(connection.upload),
                        ),
                        (
                            "dialog.conn.download",
                            crate::model::humanize_bytes(connection.download),
                        ),
                        ("dialog.conn.started", connection.start.to_string()),
                        ("dialog.conn.id", connection.id.clone()),
                    ];
                    let body = rows
                        .iter()
                        .map(|(key, value)| info_line(crate::i18n::t(key), 12, value))
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.overlay = Some(Overlay::Info {
                        title: crate::i18n::t("dialog.connection.title").into(),
                        body,
                        scroll: 0,
                    });
                }
                Vec::new()
            }
            KeyCode::Esc => {
                if !self.connections.filter.is_empty() {
                    self.connections.filter.clear();
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
    fn move_connection_cursor(&mut self, delta: i32) {
        let total = self.visible_connections().len();
        if total == 0 {
            return;
        }
        let next = step(self.connections.cursor(), delta, total);
        self.connections.state.select(Some(next));
    }

    // ----- logs tab ---------------------------------------------------------
    fn on_logs_key(&mut self, key: KeyEvent) -> Vec<Command> {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.move_log_cursor(1, false),
            KeyCode::Char('k') | KeyCode::Up => self.move_log_cursor(-1, false),
            KeyCode::PageUp => self.move_log_cursor(-1, true),
            KeyCode::PageDown => self.move_log_cursor(1, true),
            KeyCode::Char('g') => {
                self.logs.follow = false;
                let ids = self.visible_log_ids();
                self.logs.selected_seq = ids.first().copied();
                self.logs.top = 0;
            }
            KeyCode::Char('G') => {
                self.logs.follow = true;
                self.logs.new_count = 0;
                self.sync_logs(None);
            }
            KeyCode::Char('f') => {
                self.logs.follow = !self.logs.follow;
                if self.logs.follow {
                    self.logs.new_count = 0;
                    self.sync_logs(None);
                } // Pausing retains both the current row and the visible range.
            }
            KeyCode::Char('d') => {
                self.logs.toggle_level(0);
                self.sync_logs(None);
            }
            KeyCode::Char('i') => {
                self.logs.toggle_level(1);
                self.sync_logs(None);
            }
            KeyCode::Char('w') => {
                self.logs.toggle_level(2);
                self.sync_logs(None);
            }
            KeyCode::Char('e') => {
                self.logs.toggle_level(3);
                self.sync_logs(None);
            }
            KeyCode::Char('E') => {
                let body = self
                    .visible_logs()
                    .iter()
                    .map(|l| format!("{} [{}] {}", l.ts, l.level.label(), l.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                return vec![Command::ExportLogs(body)];
            }
            KeyCode::Char('Y') => {
                let body = self
                    .visible_logs()
                    .iter()
                    .map(|l| format!("{} [{}] {}", l.ts, l.level.label(), l.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                if !body.is_empty() {
                    return vec![Command::CopyText(body)];
                }
            }
            KeyCode::Enter => {
                let ids = self.visible_log_ids();
                if let Some(index) = self.logs.selected_index(&ids)
                    && let Some(line) = self.visible_logs().get(index)
                {
                    self.overlay = Some(Overlay::Info {
                        title: crate::i18n::t("dialog.log.title").into(),
                        body: [
                            ("dialog.log.time", line.ts.to_string()),
                            ("dialog.log.level", line.level.label().to_string()),
                            ("dialog.log.source", line.source.tag().to_string()),
                            ("dialog.log.message", line.text.clone()),
                        ]
                        .iter()
                        .map(|(key, value)| info_line(crate::i18n::t(key), 10, value))
                        .collect::<Vec<_>>()
                        .join("\n"),
                        scroll: 0,
                    });
                }
            }
            KeyCode::Char('/') => self.logs.filter_editing = true,
            KeyCode::Char('c') => {
                self.logs.lines.clear();
                self.logs.first_seq = self.logs.next_seq;
                self.logs.selected_seq = None;
                self.logs.top = 0;
                self.logs.new_count = 0;
            }
            KeyCode::Esc if !self.logs.filter.is_empty() => {
                let previous_top = self.log_at_top();
                self.logs.filter.clear();
                self.sync_logs(previous_top);
            }
            _ => {}
        }
        Vec::new()
    }

    fn move_log_cursor(&mut self, direction: i32, page: bool) {
        let ids = self.visible_log_ids();
        let Some(selected) = self.logs.selected_index(&ids) else {
            return;
        };
        let step = if page {
            self.logs.viewport_height.saturating_sub(1).max(1)
        } else {
            1
        };
        let next = if direction < 0 {
            selected.saturating_sub(step)
        } else {
            selected.saturating_add(step).min(ids.len() - 1)
        };
        if next == selected {
            return;
        }
        self.logs.follow = false;
        self.logs.selected_seq = Some(ids[next]);
        let height = self.logs.viewport_height.max(1);
        if page {
            self.logs.top = if direction < 0 {
                self.logs.top.saturating_sub(step)
            } else {
                self.logs.top.saturating_add(step)
            };
        }
        self.logs.top = self.logs.top.min(ids.len().saturating_sub(height));
        self.logs.reconcile(&ids, None, true);
    }

    // ----- settings tab -----------------------------------------------------
    fn on_settings_key(&mut self, key: KeyEvent) -> Vec<Command> {
        // An open option list owns the keys: they mean "pick", not "move".
        if let Some(cursor) = self.settings_tab.choosing {
            return self.on_settings_choice_key(key, cursor);
        }
        match key.code {
            // `h`/`l` move between cards, `j`/`k` between rows.
            KeyCode::Char('h') | KeyCode::Left => {
                self.settings_tab.move_card(-1);
                Vec::new()
            }
            KeyCode::Char('l') | KeyCode::Right => {
                self.settings_tab.move_card(1);
                Vec::new()
            }
            KeyCode::Char('j') | KeyCode::Down => {
                self.settings_tab.move_item(1);
                Vec::new()
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.settings_tab.move_item(-1);
                Vec::new()
            }
            KeyCode::Char('g') => {
                self.settings_tab.item = 0;
                Vec::new()
            }
            KeyCode::Char('G') => {
                self.settings_tab.item = self.settings_tab.card.fields().len().saturating_sub(1);
                Vec::new()
            }
            KeyCode::Tab => {
                self.settings_tab.move_card(1);
                Vec::new()
            }
            KeyCode::BackTab => {
                self.settings_tab.move_card(-1);
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char(' ') => self.open_setting_panel(),
            // `i` explains the row under the cursor in the same popup the
            // generated config uses: long text needs a scrollable box, not a
            // footer line.
            KeyCode::Char('i') => self.explain_setting(),
            // `Esc` never quits: on every other page it cancels, clears or goes
            // back, and here there is simply nothing above the page to close.
            // Quitting from Settings is `q` (or Ctrl+C), like everywhere else.
            _ => Vec::new(),
        }
    }

    /// The option list of a `Choice` row, opened in place under the row.
    fn on_settings_choice_key(&mut self, key: KeyEvent, cursor: usize) -> Vec<Command> {
        let Some(field) = self.settings_tab.field() else {
            self.settings_tab.choosing = None;
            return Vec::new();
        };
        let count = field.options().len();
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.settings_tab.choosing = Some((cursor + 1).min(count.saturating_sub(1)));
                Vec::new()
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.settings_tab.choosing = Some(cursor.saturating_sub(1));
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.settings_tab.choosing = None;
                let mut next = self.settings.clone();
                if field.apply_choice(&mut next, cursor) {
                    vec![Command::SaveSettings(Box::new(next))]
                } else {
                    Vec::new()
                }
            }
            // Esc and `q` both mean "back one level" here.
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('h') | KeyCode::Left => {
                self.settings_tab.choosing = None;
                Vec::new()
            }
            _ => {
                self.settings_tab.choosing = None;
                Vec::new()
            }
        }
    }

    /// `i`: the explanation of the row under the cursor, in a scrollable box.
    ///
    /// The current value goes in first, because the question is almost always
    /// "what is this set to, and what does that mean".
    fn explain_setting(&mut self) -> Vec<Command> {
        let Some(field) = self.settings_tab.field() else {
            return Vec::new();
        };
        let Some(explain) = field.explain() else {
            return Vec::new();
        };
        let body = format!(
            "current: {}\n\n{explain}",
            field.value(&self.settings).trim()
        );
        self.overlay = Some(Overlay::Info {
            title: field.name().to_string(),
            body,
            scroll: 0,
        });
        Vec::new()
    }

    /// Open the second level of the row under the cursor.
    ///
    /// Toggles and choices get a one-row popup so the card only ever displays
    /// state; the grouped rows open their knobs; text still opens the dialog.
    fn open_setting_panel(&mut self) -> Vec<Command> {
        let Some(field) = self.settings_tab.field() else {
            return Vec::new();
        };
        match field.panel() {
            // Only the grouped rows get a popup; everything else is adjusted
            // where it stands.
            PanelRows::Detail(rows) => {
                self.overlay = Some(Overlay::Panel(PanelDialog {
                    owner: field,
                    rows: PanelRows::Detail(rows),
                    cursor: 0,
                    editing: None,
                    choosing: None,
                }));
                Vec::new()
            }
            PanelRows::None => match field.kind() {
                FieldKind::Toggle => {
                    let mut next = self.settings.clone();
                    field.toggle(&mut next);
                    vec![Command::SaveSettings(Box::new(next))]
                }
                FieldKind::Choice => {
                    self.settings_tab.choosing = Some(field.choice_index(&self.settings));
                    Vec::new()
                }
                FieldKind::Text => {
                    let value = if field == SettingField::CorePath {
                        self.settings
                            .core_path
                            .as_ref()
                            .filter(|path| path.is_file())
                            .map(|path| path.display().to_string())
                            .unwrap_or_default()
                    } else {
                        field.value(&self.settings)
                    };
                    self.overlay = Some(Overlay::Input(InputDialog {
                        title: crate::i18n::t_args("dialog.edit", &[("name", field.name())]),
                        hint: setting_hint(field),
                        input: TextInput::new(value),
                        purpose: InputPurpose::EditSetting(field),
                        secret: field == SettingField::Secret,
                    }));
                    Vec::new()
                }
                FieldKind::Action | FieldKind::Static => self.on_settings_field_action(),
            },
        }
    }
    /// Run the primary action of a row that has no popup of its own.
    fn on_settings_field_action(&mut self) -> Vec<Command> {
        let Some(field) = self.settings_tab.field() else {
            return Vec::new();
        };
        match field {
            SettingField::EffectiveConfig => {
                vec![Command::ShowRuntimeConfig]
            }
            SettingField::ExportDiagnostics => {
                vec![Command::ExportDiagnostics]
            }
            SettingField::Autostart => {
                vec![Command::SetAutostart(!self.settings.autostart_active)]
            }
            SettingField::RemoteEndpoints => {
                self.overlay = Some(Overlay::EndpointPicker { cursor: 0 });
                Vec::new()
            }
            SettingField::RotateSecret => {
                vec![Command::RotateSecret]
            }
            _ => Vec::new(),
        }
    }
    /// Keys inside the details popup: one level deeper than the settings row.
    fn on_panel_key(&mut self, mut dialog: PanelDialog, key: KeyEvent) -> Vec<Command> {
        let rows = self.panel_rows(dialog.rows);
        // A row being edited owns the keys first.
        if let Some(mut input) = dialog.editing.take() {
            return match input.handle(key) {
                InputOutcome::Submitted => {
                    let value = input.value().trim().to_string();
                    let mut next = self.settings.clone();
                    let set = self.panel_set(&dialog, rows, &mut next, &value);
                    match set {
                        Ok(()) => {
                            self.overlay = Some(Overlay::Panel(dialog));
                            if next == self.settings {
                                Vec::new()
                            } else {
                                vec![Command::SaveSettings(Box::new(next))]
                            }
                        }
                        // Keep the editor open so the value can be fixed.
                        Err(text) => {
                            dialog.editing = Some(TextInput::new(value));
                            self.toast = Some(Toast {
                                level: ToastLevel::Error,
                                text,
                                at: Instant::now(),
                            });
                            self.overlay = Some(Overlay::Panel(dialog));
                            Vec::new()
                        }
                    }
                }
                InputOutcome::Cancelled => {
                    self.overlay = Some(Overlay::Panel(dialog));
                    Vec::new()
                }
                InputOutcome::Changed => {
                    dialog.editing = Some(input);
                    self.overlay = Some(Overlay::Panel(dialog));
                    Vec::new()
                }
                InputOutcome::Ignored => {
                    dialog.editing = Some(input);
                    Vec::new()
                }
            };
        }
        if let Some(cursor) = dialog.choosing {
            let options = self
                .panel_rows(dialog.rows)
                .get(dialog.cursor)
                .map(|row| row.options)
                .unwrap_or(&[]);
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => {
                    dialog.choosing = Some((cursor + 1).min(options.len().saturating_sub(1)));
                    self.overlay = Some(Overlay::Panel(dialog));
                    Vec::new()
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    dialog.choosing = Some(cursor.saturating_sub(1));
                    self.overlay = Some(Overlay::Panel(dialog));
                    Vec::new()
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    dialog.choosing = None;
                    let Some(option) = options.get(cursor).copied() else {
                        self.overlay = Some(Overlay::Panel(dialog));
                        return Vec::new();
                    };
                    let mut next = self.settings.clone();
                    let set = self.panel_set(&dialog, rows, &mut next, option);
                    self.overlay = Some(Overlay::Panel(dialog));
                    match set {
                        Ok(()) if next != self.settings => {
                            vec![Command::SaveSettings(Box::new(next))]
                        }
                        Ok(()) => Vec::new(),
                        Err(text) => {
                            self.toast = Some(Toast {
                                level: ToastLevel::Error,
                                text,
                                at: Instant::now(),
                            });
                            Vec::new()
                        }
                    }
                }
                _ => {
                    dialog.choosing = None;
                    self.overlay = Some(Overlay::Panel(dialog));
                    Vec::new()
                }
            }
        } else {
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => {
                    dialog.cursor = (dialog.cursor + 1).min(rows.len().saturating_sub(1));
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    dialog.cursor = dialog.cursor.saturating_sub(1);
                }
                // Esc and `q` are the same "back one level" here.
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('h') | KeyCode::Left => {
                    self.overlay = None;
                    return Vec::new();
                }
                KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Char('l') | KeyCode::Right => {
                    let Some(row) = rows.get(dialog.cursor) else {
                        self.overlay = None;
                        return Vec::new();
                    };
                    match row.kind {
                        FieldKind::Toggle => {
                            let next_value = if row.value == "on" { "off" } else { "on" };
                            let mut next = self.settings.clone();
                            let set = self.panel_set(&dialog, rows, &mut next, next_value);
                            self.overlay = Some(Overlay::Panel(dialog));
                            match set {
                                Ok(()) if next != self.settings => {
                                    return vec![Command::SaveSettings(Box::new(next))];
                                }
                                Ok(()) => return Vec::new(),
                                Err(text) => {
                                    self.toast = Some(Toast {
                                        level: ToastLevel::Error,
                                        text,
                                        at: Instant::now(),
                                    });
                                    return Vec::new();
                                }
                            }
                        }
                        FieldKind::Choice => {
                            dialog.choosing = Some(
                                row.options
                                    .iter()
                                    .position(|option| *option == row.value)
                                    .unwrap_or(0),
                            );
                        }
                        FieldKind::Text => {
                            dialog.editing = Some(TextInput::new(row.value.clone()));
                        }
                        FieldKind::Action | FieldKind::Static => {}
                    }
                }
                _ => {}
            }
            self.overlay = Some(Overlay::Panel(dialog));
            Vec::new()
        }
    }

    /// The rows a popup shows.
    pub fn panel_rows(&self, kind: PanelRows) -> Vec<PanelRowView> {
        match kind {
            PanelRows::Detail(rows) => rows
                .iter()
                .map(|row| PanelRowView {
                    label: row.label,
                    kind: row.kind,
                    value: (row.get)(&self.settings),
                    options: row.options,
                })
                .collect(),
            PanelRows::None => Vec::new(),
        }
    }
    /// Write an edited value back into `settings`.
    fn panel_set(
        &self,
        dialog: &PanelDialog,
        rows: Vec<PanelRowView>,
        settings: &mut Settings,
        value: &str,
    ) -> Result<(), String> {
        let index = dialog.cursor.min(rows.len().saturating_sub(1));
        if let PanelRows::Detail(detail) = dialog.rows
            && let Some(row) = detail.get(index)
        {
            return (row.set)(settings, value);
        }
        dialog.owner.apply_text(settings, value)
    }
    // ----- overlays ---------------------------------------------------------
    fn on_overlay_key(&mut self, key: KeyEvent) -> Vec<Command> {
        let Some(overlay) = self.overlay.clone() else {
            return Vec::new();
        };
        match overlay {
            Overlay::Input(mut dialog) => match dialog.input.handle(key) {
                InputOutcome::Submitted => {
                    let value = dialog.input.value().trim().to_string();
                    match self.submit_input(&dialog, value) {
                        Some(commands) => {
                            self.overlay = None;
                            commands
                        }

                        // Invalid input keeps the dialog open so it can be fixed.
                        None => {
                            self.overlay = Some(Overlay::Input(dialog));
                            Vec::new()
                        }
                    }
                }
                InputOutcome::Cancelled => {
                    self.overlay = None;
                    Vec::new()
                }
                InputOutcome::Changed => {
                    self.overlay = Some(Overlay::Input(dialog));
                    Vec::new()
                }
                InputOutcome::Ignored => Vec::new(),
            },
            Overlay::Confirm(dialog) => match key.code {
                KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.overlay = None;
                    self.confirm(dialog.action)
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.overlay = None;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Overlay::ModePicker { cursor } => match key.code {
                KeyCode::Char('q') => {
                    self.overlay = None;
                    Vec::new()
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    self.overlay = Some(Overlay::ModePicker {
                        cursor: (cursor + 1) % Mode::ALL.len(),
                    });
                    Vec::new()
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    self.overlay = Some(Overlay::ModePicker {
                        cursor: (cursor + Mode::ALL.len() - 1) % Mode::ALL.len(),
                    });
                    Vec::new()
                }
                KeyCode::Enter => {
                    self.overlay = None;
                    vec![Command::SetMode(Mode::ALL[cursor])]
                }
                KeyCode::Esc => {
                    self.overlay = None;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Overlay::Panel(dialog) => self.on_panel_key(dialog, key),
            Overlay::Help { scroll } => {
                if matches!(
                    key.code,
                    KeyCode::Char('q') | KeyCode::Esc | KeyCode::Char('?') | KeyCode::Enter
                ) {
                    self.overlay = None;
                    return Vec::new();
                }
                let (width, height) = self.viewport;
                let area = ratatui::layout::Rect::new(0, 0, width, height);
                let (max_scroll, viewport) = crate::ui::overlay::help_scroll_metrics(area);
                let page = viewport.saturating_sub(1).max(1);
                let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                let next = match key.code {
                    KeyCode::Char('j') | KeyCode::Down => scroll.saturating_add(1),
                    KeyCode::Char('k') | KeyCode::Up => scroll.saturating_sub(1),
                    KeyCode::Char('d') if ctrl => scroll.saturating_add(page),
                    KeyCode::Char('u') if ctrl => scroll.saturating_sub(page),
                    KeyCode::PageDown => scroll.saturating_add(page),
                    KeyCode::PageUp => scroll.saturating_sub(page),
                    KeyCode::Char('g') => 0,
                    KeyCode::Char('G') => max_scroll,
                    _ => return Vec::new(),
                };
                self.overlay = Some(Overlay::Help {
                    scroll: next.min(max_scroll),
                });
                Vec::new()
            }
            Overlay::Info {
                title,
                body,
                scroll,
            } => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                    self.overlay = None;
                    return Vec::new();
                }
                if key.code == KeyCode::Char('y') {
                    let cmds = if body.is_empty() {
                        Vec::new()
                    } else {
                        vec![Command::CopyText(body.clone())]
                    };
                    self.overlay = Some(Overlay::Info {
                        title,
                        body,
                        scroll,
                    });
                    return cmds;
                }
                let (width, height) = self.viewport;
                let area = ratatui::layout::Rect::new(0, 0, width, height);
                let (max_scroll, viewport) = crate::ui::overlay::info_scroll_metrics(&body, area);
                let page = viewport.saturating_sub(1).max(1);
                let next = match key.code {
                    KeyCode::Char('j') | KeyCode::Down => scroll.saturating_add(1),
                    KeyCode::Char('k') | KeyCode::Up => scroll.saturating_sub(1),
                    KeyCode::PageDown => scroll.saturating_add(page),
                    KeyCode::PageUp => scroll.saturating_sub(page),
                    KeyCode::Char('g') => 0,
                    KeyCode::Char('G') => max_scroll,
                    _ => return Vec::new(),
                };
                self.overlay = Some(Overlay::Info {
                    title,
                    body,
                    scroll: next.min(max_scroll),
                });
                Vec::new()
            }
            Overlay::Palette { mut input, cursor } => match key.code {
                KeyCode::Esc => {
                    self.overlay = None;
                    Vec::new()
                }
                KeyCode::Down => {
                    let count = self.palette_matches(input.value()).len();
                    let next = if count == 0 { 0 } else { (cursor + 1) % count };
                    self.overlay = Some(Overlay::Palette {
                        input,
                        cursor: next,
                    });
                    Vec::new()
                }
                KeyCode::Up => {
                    let count = self.palette_matches(input.value()).len();
                    let next = if count == 0 {
                        0
                    } else if cursor == 0 {
                        count - 1
                    } else {
                        cursor - 1
                    };
                    self.overlay = Some(Overlay::Palette {
                        input,
                        cursor: next,
                    });
                    Vec::new()
                }
                KeyCode::Enter => {
                    let items = self.palette_matches(input.value());
                    self.overlay = None;
                    if let Some((action, _)) = items.get(cursor) {
                        let action = *action;
                        self.run_palette_action(action)
                    } else {
                        Vec::new()
                    }
                }
                _ => {
                    let _ = input.handle(key);
                    self.overlay = Some(Overlay::Palette { input, cursor: 0 });
                    Vec::new()
                }
            },
            Overlay::EndpointPicker { cursor } => {
                let total = self.settings.endpoints.len() + 2; // Local + saved + Add
                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {
                        self.overlay = None;
                        Vec::new()
                    }
                    KeyCode::Char('j') | KeyCode::Down => {
                        self.overlay = Some(Overlay::EndpointPicker {
                            cursor: (cursor + 1) % total,
                        });
                        Vec::new()
                    }
                    KeyCode::Char('k') | KeyCode::Up => {
                        self.overlay = Some(Overlay::EndpointPicker {
                            cursor: if cursor == 0 { total - 1 } else { cursor - 1 },
                        });
                        Vec::new()
                    }
                    KeyCode::Enter => {
                        self.overlay = None;
                        self.activate_endpoint_option(cursor)
                    }
                    _ => Vec::new(),
                }
            }
        }
    }
    fn submit_input(&mut self, dialog: &InputDialog, value: String) -> Option<Vec<Command>> {
        match &dialog.purpose {
            InputPurpose::AddSubscription => {
                let value = value.trim().to_string();
                if !(crate::subscription::is_url(&value) || looks_like_path(&value)) {
                    self.toast = Some(Toast {
                        level: ToastLevel::Error,
                        text: crate::i18n::t("msg.add_hint").into(),
                        at: Instant::now(),
                    });
                    return None;
                }
                Some(vec![Command::AddSubscription {
                    url: value,
                    name: None,
                }])
            }
            InputPurpose::RenameProfile(uid) => {
                if value.is_empty() {
                    return None;
                }
                Some(vec![Command::RenameProfile {
                    uid: uid.clone(),
                    name: value,
                }])
            }
            InputPurpose::TestRule => {
                if value.is_empty() {
                    self.rules.last_match = None;
                    return Some(Vec::new());
                }
                let banner = match crate::model::match_rule(&self.rules.items, &value) {
                    Some((idx, rule)) => crate::i18n::t_args(
                        "rules.match_result",
                        &[
                            ("index", &(idx + 1).to_string()),
                            ("rule_type", &rule.rule_type),
                            ("payload", &rule.payload),
                            ("proxy", &rule.proxy),
                        ],
                    ),
                    None => crate::i18n::t_args("rules.match_none", &[("query", &value)]),
                };
                self.rules.last_match = Some(banner);
                Some(Vec::new())
            }
            InputPurpose::AddEndpoint => {
                let parts: Vec<&str> = value.split('|').map(str::trim).collect();
                if parts.len() < 2 || parts[0].is_empty() || parts[1].is_empty() {
                    self.toast = Some(Toast {
                        level: ToastLevel::Error,
                        text: crate::i18n::t("msg.endpoint_invalid").into(),
                        at: Instant::now(),
                    });
                    return None;
                }
                let ep = crate::settings::RemoteEndpoint {
                    name: parts[0].to_string(),
                    api_address: parts[1].to_string(),
                    secret: parts.get(2).copied().unwrap_or("").to_string(),
                };
                let mut next = self.settings.clone();
                if let Some(existing) = next.endpoints.iter_mut().find(|e| e.name == ep.name) {
                    *existing = ep.clone();
                } else {
                    next.endpoints.push(ep.clone());
                }
                next.active_endpoint = Some(ep.name.clone());
                Some(vec![
                    Command::SaveSettings(Box::new(next)),
                    Command::SwitchEndpoint(Some(ep.name)),
                ])
            }
            InputPurpose::EditSetting(field) => {
                let mut next = self.settings.clone();
                match field.apply_text(&mut next, &value) {
                    Ok(()) => Some(vec![Command::SaveSettings(Box::new(next))]),
                    Err(err) => {
                        self.toast = Some(Toast {
                            level: ToastLevel::Error,
                            text: err,
                            at: Instant::now(),
                        });
                        None
                    }
                }
            }
        }
    }
    fn confirm(&mut self, action: ConfirmAction) -> Vec<Command> {
        match action {
            ConfirmAction::DeleteProfile(uid) => vec![Command::DeleteProfile { uid }],
            ConfirmAction::CloseAllConnections => vec![Command::CloseAllConnections],
            ConfirmAction::Quit => {
                self.should_quit = true;
                vec![Command::Quit {
                    stop_core: self.settings.stop_core_on_exit,
                }]
            }
        }
    }

    // ----- rendering entry point --------------------------------------------
    pub fn draw(&mut self, frame: &mut ratatui::Frame) {
        crate::ui::draw(frame, self);
    }
}
fn step(current: usize, delta: i32, total: usize) -> usize {
    if total == 0 {
        return 0;
    }
    let current = current.min(total - 1) as i64;
    let next = (current + delta as i64).clamp(0, total as i64 - 1);
    next as usize
}

/// Whether pasted or typed text names a file rather than a URL.
///
/// Deliberately loose: the file is checked by the controller, and a wrong guess
/// costs one error toast. A bare word is still rejected here so a typo'd URL is
/// not reported as a missing file.
fn looks_like_path(value: &str) -> bool {
    value.starts_with('~')
        || value.starts_with('.')
        || value.contains('/')
        || value.contains('\\')
        || value.ends_with(".yaml")
        || value.ends_with(".yml")
}

/// Pasted text, flattened to the single line every input in this interface is.
///
/// Control characters become spaces: a newline is invisible once inserted, and a
/// pasted `\t` would otherwise look like a word break that is not there.
/// One `label   value` row of an information popup.
///
/// The label column is measured in cells rather than characters, so a CJK label
/// lines up with an English one and the values stay in one column in every
/// language.
fn info_line(label: &str, width: usize, value: &str) -> String {
    format!("{}{}", crate::ui::text::pad(label, width), value)
}

fn paste_text(raw: &str) -> String {
    /// Long enough for any URL or path, short enough that a pasted file cannot
    /// bloat the state.
    const MAX_CHARS: usize = 1024;
    raw.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(MAX_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}
pub fn setting_hint(field: SettingField) -> String {
    // Short "what am I typing" line under an input dialog; the long form lives
    // behind `i` on the settings page.
    let key = match field {
        SettingField::CorePath => "hint.field.core_path",
        SettingField::MixedPort => "hint.field.mixed_port",
        SettingField::ApiAddress => "hint.field.api_address",
        SettingField::Secret => "hint.field.secret",
        SettingField::TestUrl => "hint.field.test_url",
        SettingField::TestTimeout => "hint.field.timeout_ms",
        SettingField::SubscriptionUa => "hint.field.user_agent",
        _ => return String::new(),
    };
    crate::i18n::t(key).to_string()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Catalog, Group, GroupKind, LogLevel, Mode};
    use crate::protocol::{CoreState, Event, Tab};
    use crate::settings::Settings;
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }
    fn ctrl(ch: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
    }

    /// A proxied-tab app: the client opens on the home page, but most of these
    /// tests are about the node list, so they start where the loop happens.
    fn app() -> App {
        let mut app = App::new(Settings::default(), Vec::new(), None, true, true);
        app.tab = Tab::Proxies;
        app
    }
    fn catalog() -> Arc<Catalog> {
        let value: serde_json::Value = serde_json::from_str(
            r#"{"proxies":{              "auto":{"name":"auto","type":"URLTest","all":["hk","jp"],"now":"hk"},              "manual":{"name":"manual","type":"Selector","all":["hk","jp","auto"],"now":"jp"},              "hk":{"name":"hk","type":"Vmess","history":[{"delay":40}]},              "jp":{"name":"jp","type":"Trojan"}            }}"#,
        )
        .unwrap();
        Arc::new(Catalog::parse(&value, None).unwrap())
    }
    fn app_with_catalog() -> App {
        let mut app = app();
        app.core.state = CoreState::Running;
        app.core.api_ready = true;
        app.update(Event::Catalog(catalog()));
        app
    }
    /// A group whose listed order differs from both the delay and the name
    /// order, so a sort test cannot pass by accident.
    fn app_with_sortable_catalog() -> App {
        let value: serde_json::Value = serde_json::from_str(
            r#"{"proxies":{
                "sel":{"name":"sel","type":"Selector","all":["charlie","dead","alpha","bravo"],"now":"charlie"},
                "alpha":{"name":"alpha","type":"Vmess","history":[{"delay":120}]},
                "bravo":{"name":"bravo","type":"Vmess","history":[{"delay":20}]},
                "charlie":{"name":"charlie","type":"Trojan"},
                "dead":{"name":"dead","type":"Vmess","history":[{"delay":0}]}
            }}"#,
        )
        .unwrap();
        let mut app = app();
        app.core.state = CoreState::Running;
        app.core.api_ready = true;
        app.update(Event::Catalog(Arc::new(
            Catalog::parse(&value, None).unwrap(),
        )));
        // Into the node list; sorting is a node-list action.
        app.update(Event::Key(key(KeyCode::Enter)));
        app
    }
    fn node_names(app: &App) -> Vec<String> {
        app.visible_nodes()
            .into_iter()
            .map(|row| row.name)
            .collect::<Vec<_>>()
    }

    #[test]
    fn tab_shortcuts_switch_tabs() {
        let mut app = app();
        app.update(Event::Key(key(KeyCode::Char('3'))));
        assert_eq!(app.tab, Tab::Profiles);
        app.update(Event::Key(key(KeyCode::Char(']'))));
        assert_eq!(app.tab, Tab::Connections);
        app.update(Event::Key(key(KeyCode::Char('['))));
        assert_eq!(app.tab, Tab::Profiles);
        app.update(Event::Key(key(KeyCode::Char('1'))));
        assert_eq!(app.tab, Tab::Home);
    }

    #[test]
    fn cursor_moves_and_clamps() {
        let mut app = app_with_catalog();
        assert_eq!(app.proxies.group_cursor(), 0);
        app.update(Event::Key(key(KeyCode::Char('j'))));
        assert_eq!(app.proxies.group_cursor(), 1);
        app.update(Event::Key(key(KeyCode::Char('G'))));
        assert_eq!(app.proxies.group_cursor(), 1);
        app.update(Event::Key(key(KeyCode::Char('g'))));
        assert_eq!(app.proxies.group_cursor(), 0);
        app.update(Event::Key(ctrl('d')));
        assert_eq!(app.proxies.group_cursor(), 1);
    }

    #[test]
    fn enter_drills_into_nodes_and_selects() {
        let mut app = app_with_catalog();
        app.update(Event::Key(key(KeyCode::Enter)));
        assert_eq!(app.proxies.focus, Pane::Nodes);
        assert_eq!(app.proxies.node_cursor(), 0);
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(
            commands.as_slice(),
            [Command::SelectNode { group, node }] if group == "auto" && node == "hk"
        ));

        // Selection shows as pending.
        assert!(app.proxies.pending.contains("hk"));
        app.update(Event::NodeDelay {
            name: "hk".into(),
            delay: 55,
        });
        assert!(app.proxies.pending.is_empty());
        assert_eq!(
            app.proxies.catalog.as_ref().unwrap().delay_of("hk"),
            Some(55)
        );
    }

    #[test]
    fn filter_narrows_nodes_and_cancels() {
        let mut app = app_with_catalog();
        app.update(Event::Key(key(KeyCode::Enter)));
        // into nodes
        app.update(Event::Key(key(KeyCode::Char('/'))));
        assert!(app.proxies.filter_editing);
        app.update(Event::Key(key(KeyCode::Char('j'))));
        app.update(Event::Key(key(KeyCode::Char('p'))));
        assert_eq!(app.proxies.filter.value(), "jp");
        assert_eq!(app.visible_nodes().len(), 1);
        assert_eq!(app.proxies.node_cursor(), 0);
        app.update(Event::Key(key(KeyCode::Esc)));
        assert!(!app.proxies.filter_editing);
        assert_eq!(app.visible_nodes().len(), 2);
        assert_eq!(app.proxies.filter.value(), "");
    }

    #[test]
    fn test_group_marks_members_pending() {
        let mut app = app_with_catalog();
        let commands = app.update(Event::Key(key(KeyCode::Char('T'))));
        assert!(matches!(commands.as_slice(), [Command::TestGroup { group }] if group == "auto"));
        assert!(app.proxies.pending.contains("hk"));
        assert!(app.proxies.pending.contains("jp"));
        app.update(Event::GroupDelay {
            group: "auto".into(),
            delays: vec![("hk".into(), 0), ("jp".into(), 120)],
        });
        assert!(app.proxies.pending.is_empty());
    }

    #[test]
    fn the_node_list_cycles_through_three_orders() {
        let mut app = app_with_sortable_catalog();
        assert_eq!(node_names(&app), ["charlie", "dead", "alpha", "bravo"]);

        app.update(Event::Key(key(KeyCode::Char('o'))));
        assert_eq!(app.proxies.sort, NodeSort::Delay);
        assert_eq!(
            node_names(&app),
            ["bravo", "alpha", "charlie", "dead"],
            "fastest first, untested and timed out last"
        );

        app.update(Event::Key(key(KeyCode::Char('o'))));
        assert_eq!(app.proxies.sort, NodeSort::Name);
        assert_eq!(node_names(&app), ["alpha", "bravo", "charlie", "dead"]);

        app.update(Event::Key(key(KeyCode::Char('o'))));
        assert_eq!(app.proxies.sort, NodeSort::Listed);
        assert_eq!(node_names(&app), ["charlie", "dead", "alpha", "bravo"]);
    }

    #[test]
    fn reordering_keeps_the_cursor_on_the_same_node() {
        let mut app = app_with_sortable_catalog();
        // The group is using `charlie`; the cursor starts on it.
        assert_eq!(node_names(&app)[app.proxies.node_cursor()], "charlie");
        app.update(Event::Key(key(KeyCode::Char('o'))));
        assert_eq!(
            node_names(&app)[app.proxies.node_cursor()],
            "charlie",
            "the highlight follows the node, not the row number"
        );
        assert_eq!(app.proxies.node_cursor(), 2);
    }

    #[test]
    fn dot_returns_to_the_node_in_use() {
        let mut app = app_with_sortable_catalog();
        app.update(Event::Key(key(KeyCode::Char('G'))));
        assert_eq!(app.proxies.node_cursor(), 3);
        app.update(Event::Key(key(KeyCode::Char('.'))));
        assert_eq!(node_names(&app)[app.proxies.node_cursor()], "charlie");
        // `Space` is the same action, for people who expect a "go to" key.
        app.update(Event::Key(key(KeyCode::Char('g'))));
        app.update(Event::Key(key(KeyCode::Char(' '))));
        assert_eq!(node_names(&app)[app.proxies.node_cursor()], "charlie");
    }

    #[test]
    fn quit_asks_when_core_runs() {
        let mut app = app_with_catalog();
        app.core.state = CoreState::Running;
        let commands = app.update(Event::Key(key(KeyCode::Char('q'))));
        assert!(commands.is_empty());
        assert!(!app.should_quit);
        assert!(matches!(app.overlay, Some(Overlay::Confirm(_))));
        // The default leaves the core running so the next session can adopt it.
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(app.should_quit);
        assert!(matches!(
            commands.as_slice(),
            [Command::Quit { stop_core: false }]
        ));
    }

    #[test]
    fn quit_stops_the_core_when_configured_to() {
        let mut app = app_with_catalog();
        app.core.state = CoreState::Running;
        app.settings.stop_core_on_exit = true;
        let _ = app.update(Event::Key(key(KeyCode::Char('q'))));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(
            commands.as_slice(),
            [Command::Quit { stop_core: true }]
        ));
    }

    #[test]
    fn quit_always_asks_first() {
        let mut app = app();
        let commands = app.update(Event::Key(key(KeyCode::Char('q'))));
        assert!(commands.is_empty());
        assert!(!app.should_quit);
        assert!(matches!(app.overlay, Some(Overlay::Confirm(_))));
        // Confirming is what actually quits.
        app.update(Event::Key(key(KeyCode::Enter)));
        assert!(app.should_quit);
    }

    #[test]
    fn mode_key_cycles() {
        let mut app = app();
        let commands = app.update(Event::Key(key(KeyCode::Char('m'))));
        assert!(matches!(
            commands.as_slice(),
            [Command::SetMode(Mode::Global)]
        ));
    }

    #[test]
    fn add_subscription_dialog_validates_url() {
        let mut app = app();
        app.update(Event::Key(key(KeyCode::Char('3'))));
        app.update(Event::Key(key(KeyCode::Char('a'))));
        assert!(matches!(app.overlay, Some(Overlay::Input(_))));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(commands.is_empty());
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|toast| toast.level == ToastLevel::Error)
        );
        for ch in "https://example.com/sub".chars() {
            app.update(Event::Key(key(KeyCode::Char(ch))));
        }
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(
            commands.as_slice(),
            [Command::AddSubscription { url, .. }] if url == "https://example.com/sub"
        ));
        assert!(app.overlay.is_none());
    }

    #[test]
    fn a_tick_updates_the_subscription_whose_interval_elapsed() {
        let mut app = app();
        let now = crate::model::unix_now();
        app.profiles.items = vec![
            subscriber("fresh", Some(24), Some(now)),
            subscriber("stale", Some(6), Some(now - 7 * 3600)),
            subscriber("manual", None, Some(now - 999 * 3600)),
        ];
        let commands = app.update(Event::Tick);
        assert!(
            matches!(commands.as_slice(), [Command::UpdateProfile { uid }] if uid == "stale"),
            "only the profile whose interval elapsed: {commands:?}"
        );
        // One profile per check, and the check itself runs once a minute.
        assert!(app.update(Event::Tick).is_empty());
    }

    #[test]
    fn an_in_flight_download_is_not_started_again() {
        let mut app = app();
        let now = crate::model::unix_now();
        app.profiles.items = vec![subscriber("stale", Some(6), Some(now - 7 * 3600))];
        app.profiles.pending.insert("stale".into());
        assert!(app.update(Event::Tick).is_empty());
    }

    /// A remote profile with a provider-declared interval.
    fn subscriber(uid: &str, interval_hours: Option<u64>, updated_at: Option<i64>) -> Profile {
        Profile {
            uid: uid.into(),
            name: uid.into(),
            kind: crate::profile::ProfileKind::Remote,
            url: Some(format!("https://example.com/{uid}")),
            source: None,
            file: format!("{uid}.yaml"),
            updated_at,
            interval_hours,
            home: None,
            traffic: Traffic::default(),
        }
    }

    #[test]
    fn pasting_a_url_fills_the_dialog_without_submitting_it() {
        let mut app = app();
        app.update(Event::Key(key(KeyCode::Char('3'))));
        app.update(Event::Key(key(KeyCode::Char('a'))));
        // A pasted block usually ends with a newline; it must land as text, not
        // as `Enter`, so the user still gets to check the URL before submitting.
        let commands = app.update(Event::Paste("https://example.com/sub\r\n".into()));
        assert!(commands.is_empty(), "a paste must not submit the dialog");
        assert!(app.toast.is_none());
        let Some(Overlay::Input(dialog)) = &app.overlay else {
            panic!("the dialog must stay open");
        };
        assert_eq!(dialog.input.value(), "https://example.com/sub");

        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(
            commands.as_slice(),
            [Command::AddSubscription { url, .. }] if url == "https://example.com/sub"
        ));
    }

    #[test]
    fn the_add_dialog_accepts_a_path_to_a_yaml_file() {
        let mut app = app();
        app.update(Event::Key(key(KeyCode::Char('3'))));
        app.update(Event::Key(key(KeyCode::Char('a'))));
        app.update(Event::Paste("/tmp/my-config.yaml".into()));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(
            commands.as_slice(),
            [Command::AddSubscription { url, .. }] if url == "/tmp/my-config.yaml"
        ));
    }

    #[test]
    fn a_bare_word_is_neither_a_url_nor_a_path() {
        // The message names both accepted forms instead of complaining about a
        // URL that was never meant to be one.
        let mut app = app();
        app.update(Event::Key(key(KeyCode::Char('3'))));
        app.update(Event::Key(key(KeyCode::Char('a'))));
        app.update(Event::Paste("example.com".into()));
        assert!(app.update(Event::Key(key(KeyCode::Enter))).is_empty());
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|toast| toast.level == ToastLevel::Error)
        );
        assert!(app.overlay.is_some(), "the dialog stays open to be fixed");
    }

    #[test]
    fn a_paste_needs_an_input_to_land_in() {
        let mut app = app_with_catalog();
        // Not editing anything: the paste has nowhere to go and is dropped.
        assert!(app.update(Event::Paste("jp".into())).is_empty());
        assert_eq!(app.proxies.filter.value(), "");

        app.update(Event::Key(key(KeyCode::Enter)));
        app.update(Event::Key(key(KeyCode::Char('/'))));
        app.update(Event::Paste(" jp\t".into()));
        assert_eq!(app.proxies.filter.value(), "jp");
        assert_eq!(app.visible_nodes().len(), 1);
        assert_eq!(app.proxies.node_cursor(), 0);
    }
    /// Put the settings cursor on `field`, whatever card it lives on.
    fn select_setting(app: &mut App, field: SettingField) {
        app.tab = crate::protocol::Tab::Settings;
        app.settings_tab.card = field.card();
        app.settings_tab.item = field
            .card()
            .fields()
            .iter()
            .position(|candidate| *candidate == field)
            .expect("the field belongs to a card");
    }

    #[test]
    fn h_and_l_move_between_cards_and_keep_the_row() {
        let mut app = app();
        app.tab = crate::protocol::Tab::Settings;
        app.settings_tab.item = 1;
        app.update(Event::Key(key(KeyCode::Char('l'))));
        assert_eq!(app.settings_tab.card, SettingCard::Kernel);
        app.update(Event::Key(key(KeyCode::Char('h'))));
        assert_eq!(app.settings_tab.card, SettingCard::System);
        // The row index is per card, so switching back starts at the top.
        assert_eq!(app.settings_tab.item, 0);
    }

    #[test]
    fn walking_past_the_last_row_enters_the_next_card() {
        // The cards read as one column: `j` on the last row of `System` must
        // continue with the first row of `Kernel` instead of stopping dead.
        let mut app = app();
        app.tab = crate::protocol::Tab::Settings;
        app.settings_tab.card = SettingCard::System;
        let rows = SettingCard::System.fields().len();
        app.settings_tab.item = rows - 1;
        app.update(Event::Key(key(KeyCode::Char('j'))));
        assert_eq!(app.settings_tab.card, SettingCard::Kernel);
        assert_eq!(app.settings_tab.item, 0);

        // Coming back up from the first row lands on the previous card's last
        // row, so `k` keeps moving in the direction pressed.
        app.update(Event::Key(key(KeyCode::Char('k'))));
        assert_eq!(app.settings_tab.card, SettingCard::System);
        assert_eq!(app.settings_tab.item, rows - 1);
    }

    #[test]
    fn the_first_and_last_row_are_the_ends_of_the_page() {
        let mut app = app();
        app.tab = crate::protocol::Tab::Settings;
        app.settings_tab.card = SettingCard::ALL[0];
        app.settings_tab.item = 0;
        app.update(Event::Key(key(KeyCode::Char('k'))));
        assert_eq!(app.settings_tab.card, SettingCard::ALL[0]);
        assert_eq!(app.settings_tab.item, 0);

        let last = *SettingCard::ALL.last().unwrap();
        app.settings_tab.card = last;
        app.settings_tab.item = last.fields().len() - 1;
        app.update(Event::Key(key(KeyCode::Char('j'))));
        assert_eq!(app.settings_tab.card, last);
        assert_eq!(app.settings_tab.item, last.fields().len() - 1);
    }

    #[test]
    fn a_plain_toggle_flips_where_it_stands() {
        let mut app = app();
        select_setting(&mut app, SettingField::IpV6);
        // No popup for a switch that needs no explanation.
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(app.overlay.is_none());
        match commands.as_slice() {
            [Command::SaveSettings(settings)] => assert_eq!(settings.ipv6, Some(true)),
            other => panic!("expected SaveSettings, got {other:?}"),
        }
    }

    #[test]
    fn the_wheel_moves_the_cursor_by_three_rows() {
        use crate::protocol::{MouseAction, MouseEvent};
        let mut app = app_with_catalog();
        let event = |action| {
            Event::Mouse(MouseEvent {
                action,
                column: 1,
                row: 1,
            })
        };
        app.update(event(MouseAction::ScrollDown));
        assert_eq!(app.proxies.group_cursor(), 1, "clamped to the last group");
        app.update(event(MouseAction::ScrollUp));
        assert_eq!(app.proxies.group_cursor(), 0);
    }

    #[test]
    fn the_mouse_is_ignored_while_a_popup_is_open() {
        use crate::protocol::{MouseAction, MouseEvent};
        let mut app = app_with_catalog();
        app.update(Event::Key(key(KeyCode::Char('?'))));
        assert!(app.overlay.is_some());
        let commands = app.update(Event::Mouse(MouseEvent {
            action: MouseAction::Click,
            column: 1,
            row: 1,
        }));
        assert!(commands.is_empty(), "the page behind a modal is inert");
    }

    #[test]
    fn i_explains_the_row_under_the_cursor() {
        let mut app = app();
        select_setting(&mut app, SettingField::DnsOverride);
        let commands = app.update(Event::Key(key(KeyCode::Char('i'))));
        assert!(commands.is_empty(), "explaining changes nothing");
        let Some(Overlay::Info {
            title,
            body,
            scroll,
        }) = &app.overlay
        else {
            panic!("the explanation opens in the info popup");
        };
        assert_eq!(title, "dns override");
        assert_eq!(*scroll, 0);
        assert!(
            body.starts_with("current: off"),
            "the value comes first: {body}"
        );
        assert!(body.contains("fake-ip"), "{body}");

        // Esc closes it and leaves the cursor where it was.
        app.update(Event::Key(key(KeyCode::Esc)));
        assert!(app.overlay.is_none());
        assert_eq!(app.settings_tab.field(), Some(SettingField::DnsOverride));
    }

    #[test]
    fn the_add_subscription_dialog_speaks_the_active_language() {
        // The dialog used to be hardcoded English while its footer was
        // translated, which is what made that screen look half-done.
        crate::i18n::set_lang("zh-CN");
        let mut app = app();
        app.tab = Tab::Profiles;
        app.update(Event::Key(key(KeyCode::Char('a'))));
        let Some(Overlay::Input(dialog)) = &app.overlay else {
            panic!("the dialog is open");
        };
        assert_eq!(dialog.title, "添加订阅");
        assert_eq!(dialog.hint, "订阅 URL，或本地 YAML 文件的路径");

        // Delete: the title, the button label, and the name inside the body.
        app.overlay = None;
        app.profiles.items = vec![crate::profile::Profile {
            uid: "R1".into(),
            name: "机场 A".into(),
            file: "R1.yaml".into(),
            ..crate::profile::Profile::default()
        }];
        app.profiles.state.select(Some(0));
        app.update(Event::Key(key(KeyCode::Char('d'))));
        let Some(Overlay::Confirm(dialog)) = &app.overlay else {
            panic!("the confirm is open");
        };
        assert_eq!(dialog.title, "删除订阅");
        assert!(dialog.body.contains("机场 A"), "{}", dialog.body);
        assert_eq!(dialog.confirm_label, "删除");

        // Quit: the body explains what happens to the core.
        app.overlay = None;
        app.update(Event::Key(key(KeyCode::Char('q'))));
        let Some(Overlay::Confirm(dialog)) = &app.overlay else {
            panic!("the quit confirm is open");
        };
        assert_eq!(dialog.title, "退出");
        assert_eq!(dialog.confirm_label, "退出");
        assert!(!dialog.body.is_empty());

        crate::i18n::set_lang("en");
    }

    #[test]
    fn info_rows_line_up_in_every_language() {
        // The label column is measured in cells, so a CJK label and an English
        // one put the value in the same column.
        for label in ["目标", "download", "宛先", "id"] {
            let line = info_line(label, 12, "value");
            assert_eq!(
                crate::ui::text::width(line.trim_end_matches("value")),
                12,
                "{label}"
            );
        }
    }

    #[test]
    fn a_row_without_an_explanation_keeps_i_silent() {
        let mut app = app();
        select_setting(&mut app, SettingField::Version);
        assert!(app.update(Event::Key(key(KeyCode::Char('i')))).is_empty());
        assert!(app.overlay.is_none(), "nothing to explain, nothing opens");
    }

    #[test]
    fn the_footer_advertises_i_only_for_explained_rows() {
        let mut app = app();
        select_setting(&mut app, SettingField::Tun);
        let hints = crate::ui::hints::footer_hints(&app);
        assert!(
            hints.iter().any(|hint| hint.keys == "i"),
            "tun mode is explained"
        );
        select_setting(&mut app, SettingField::Version);
        let hints = crate::ui::hints::footer_hints(&app);
        assert!(
            !hints.iter().any(|hint| hint.keys == "i"),
            "version is not explained"
        );
    }

    #[test]
    fn the_ipv6_switch_cycles_through_follow_on_off() {
        // Three states: the profile decides, we force it on, or we force it off.
        let mut app = app();
        select_setting(&mut app, SettingField::IpV6);
        let mut seen = Vec::new();
        for _ in 0..3 {
            match app.update(Event::Key(key(KeyCode::Enter))).as_slice() {
                [Command::SaveSettings(settings)] => {
                    app.settings = settings.as_ref().clone();
                    seen.push(settings.ipv6);
                }
                other => panic!("expected SaveSettings, got {other:?}"),
            }
        }
        assert_eq!(seen, vec![Some(true), Some(false), None]);
        assert_eq!(
            SettingField::IpV6.value(&app.settings),
            "follow",
            "the card says the profile decides"
        );
    }

    #[test]
    fn a_choice_field_opens_its_list_in_place() {
        let mut app = app();
        select_setting(&mut app, SettingField::Mode);
        app.update(Event::Key(key(KeyCode::Enter)));
        assert!(app.overlay.is_none());
        assert_eq!(app.settings_tab.choosing, Some(0));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert_eq!(app.settings_tab.choosing, None);
        match commands.as_slice() {
            [Command::SaveSettings(settings)] => assert_eq!(settings.mode, Mode::Direct),
            other => panic!("expected SaveSettings, got {other:?}"),
        }
    }

    #[test]
    fn a_row_with_details_opens_its_panel_and_edits_in_place() {
        let mut app = app();
        select_setting(&mut app, SettingField::DnsOverride);
        app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(app.overlay, Some(Overlay::Panel(_))));
        // Row 0 is the enable switch.
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        match commands.as_slice() {
            [Command::SaveSettings(settings)] => assert!(settings.dns.enabled),
            other => panic!("expected SaveSettings, got {other:?}"),
        }
        // Row 2 is the nameserver list: Enter edits it in place.
        app.update(Event::Key(key(KeyCode::Char('j'))));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(
            app.overlay,
            Some(Overlay::Panel(PanelDialog {
                editing: Some(_),
                ..
            }))
        ));
        let ctrl_u = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL);
        app.update(Event::Key(ctrl_u));
        for ch in "1.1.1.1, 8.8.8.8".chars() {
            app.update(Event::Key(key(KeyCode::Char(ch))));
        }
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        match commands.as_slice() {
            [Command::SaveSettings(settings)] => {
                assert_eq!(settings.dns.nameserver, vec!["1.1.1.1", "8.8.8.8"])
            }
            other => panic!("expected SaveSettings, got {other:?}"),
        }
        app.update(Event::Key(key(KeyCode::Esc)));
        assert!(app.overlay.is_none());
        assert_eq!(app.tab, crate::protocol::Tab::Settings);
    }

    #[test]
    fn q_quits_from_a_popup_but_esc_only_goes_back() {
        let mut app = app();
        select_setting(&mut app, SettingField::DnsOverride);
        app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(app.overlay, Some(Overlay::Panel(_))));
        // Esc closes the popup and keeps the app running.
        app.update(Event::Key(key(KeyCode::Esc)));
        assert!(app.overlay.is_none());
        assert!(!app.should_quit);
        // `q` asks first, then quits.
        app.update(Event::Key(key(KeyCode::Char('q'))));
        assert!(matches!(app.overlay, Some(Overlay::Confirm(_))));
        app.update(Event::Key(key(KeyCode::Enter)));
        assert!(app.should_quit);
    }

    #[test]
    fn esc_in_the_settings_root_never_quits() {
        // Esc means "cancel / close / clear / back" on every other page and
        // does nothing at the root; Settings has to behave the same way, or a
        // second stray Esc after closing a popup asks to quit.
        let mut app = app();
        app.tab = crate::protocol::Tab::Settings;
        let commands = app.update(Event::Key(key(KeyCode::Esc)));
        assert!(commands.is_empty());
        assert!(app.overlay.is_none());
        assert!(!app.should_quit);
        // `q` is still the quit key.
        app.update(Event::Key(key(KeyCode::Char('q'))));
        assert!(matches!(app.overlay, Some(Overlay::Confirm(_))));
    }

    #[test]
    fn shift_m_opens_the_mode_picker_and_keeps_m_cycling() {
        let mut app = app();
        app.mode = Mode::Global;
        let commands = app.update(Event::Key(key(KeyCode::Char('M'))));
        assert!(commands.is_empty());
        assert!(
            matches!(app.overlay, Some(Overlay::ModePicker { cursor: 1 })),
            "the picker starts on the active mode: {:?}",
            app.overlay
        );
        // Esc backs out without changing anything.
        app.update(Event::Key(key(KeyCode::Esc)));
        assert!(app.overlay.is_none());
        assert_eq!(app.mode, Mode::Global);
        // Choosing an entry produces the same command `m` would.
        app.update(Event::Key(key(KeyCode::Char('M'))));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(
            commands.as_slice(),
            [Command::SetMode(Mode::Direct)]
        ));
        // `m` still cycles. The chosen mode only becomes `app.mode` once the
        // controller echoes it back, so this steps from the current value.
        let commands = app.update(Event::Key(key(KeyCode::Char('m'))));
        assert!(matches!(
            commands.as_slice(),
            [Command::SetMode(Mode::Direct)]
        ));
    }

    #[test]
    fn the_diagnostics_row_asks_the_controller() {
        let mut app = app();
        select_setting(&mut app, SettingField::ExportDiagnostics);
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(commands.as_slice(), [Command::ExportDiagnostics]));
    }

    #[test]
    fn an_empty_nameserver_list_is_rejected_without_closing_the_editor() {
        let mut app = app();
        select_setting(&mut app, SettingField::DnsOverride);
        app.update(Event::Key(key(KeyCode::Enter)));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        app.update(Event::Key(key(KeyCode::Enter)));
        let ctrl_u = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL);
        app.update(Event::Key(ctrl_u));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(commands.is_empty());
        assert!(app.settings.dns.nameserver.len() == 2, "settings untouched");
        assert!(matches!(
            app.overlay,
            Some(Overlay::Panel(PanelDialog {
                editing: Some(_),
                ..
            }))
        ));
    }

    #[test]
    fn the_tun_panel_edits_its_knobs() {
        let mut app = app();
        select_setting(&mut app, SettingField::Tun);
        app.update(Event::Key(key(KeyCode::Enter)));
        // Row 1 is the stack; it starts at "(profile)", so two steps reach
        // gvisor.
        app.update(Event::Key(key(KeyCode::Char('j'))));
        app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(
            app.overlay,
            Some(Overlay::Panel(PanelDialog {
                choosing: Some(_),
                ..
            }))
        ));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        match commands.as_slice() {
            [Command::SaveSettings(settings)] => {
                assert_eq!(settings.tun_detail.stack.as_deref(), Some("gvisor"))
            }
            other => panic!("expected SaveSettings, got {other:?}"),
        }
    }

    #[test]
    fn settings_toggle_produces_save() {
        let mut app = app();
        select_setting(&mut app, SettingField::AllowLan);
        app.update(Event::Key(key(KeyCode::Enter)));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        match commands.as_slice() {
            [Command::SaveSettings(settings)] => assert!(settings.allow_lan),
            other => panic!("expected SaveSettings, got {other:?}"),
        }
    }

    #[test]
    fn the_system_proxy_row_opens_a_popup_with_the_switch_inside() {
        let mut app = app();
        select_setting(&mut app, SettingField::SystemProxy);
        app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(app.overlay, Some(Overlay::Panel(_))));
        // The first row is the switch; it writes the mirror, which the
        // controller turns into a real proxy change.
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        match commands.as_slice() {
            [Command::SaveSettings(settings)] => assert!(settings.system_proxy),
            other => panic!("expected SaveSettings, got {other:?}"),
        }
    }

    #[test]
    fn the_config_row_asks_the_controller_for_the_file() {
        let mut app = app();
        select_setting(&mut app, SettingField::EffectiveConfig);
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(commands.as_slice(), [Command::ShowRuntimeConfig]));
    }
    #[test]
    fn profiles_navigation_and_delete_confirmation() {
        let mut app = app();
        let profile = Profile {
            uid: "u1".into(),
            name: "sub".into(),
            file: "u1.yaml".into(),
            ..Profile::default()
        };
        app.update(Event::Profiles {
            items: vec![profile],
            selected: None,
        });
        app.update(Event::Key(key(KeyCode::Char('3'))));
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(commands.as_slice(), [Command::ApplyProfile { uid }] if uid == "u1"));
        let commands = app.update(Event::Key(key(KeyCode::Char('d'))));
        assert!(commands.is_empty());
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        assert!(matches!(commands.as_slice(), [Command::DeleteProfile { uid }] if uid == "u1"));
    }

    #[test]
    fn profile_busy_marks_rows() {
        let mut app = app();
        app.update(Event::Profiles {
            items: vec![Profile {
                uid: "u1".into(),
                name: "sub".into(),
                file: "u1.yaml".into(),
                ..Profile::default()
            }],
            selected: Some("u1".into()),
        });
        app.update(Event::ProfileBusy {
            uid: "u1".into(),
            busy: true,
        });
        assert!(app.profiles.pending.contains("u1"));
        app.update(Event::ProfileBusy {
            uid: "u1".into(),
            busy: false,
        });
        assert!(app.profiles.pending.is_empty());
    }

    #[test]
    fn connections_filter_and_sort() {
        let mut app = app();
        app.update(Event::Key(key(KeyCode::Char('4'))));
        let connection = |id: &str, host: &str, download: u64, start: &str| Connection {
            id: id.into(),
            metadata: crate::model::Metadata {
                host: host.into(),
                destination_port: "443".into(),
                ..crate::model::Metadata::default()
            },
            download,
            start: start.into(),
            chains: vec!["hk".into()],
            ..Connection::default()
        };
        app.update(Event::Connections(vec![
            connection("a", "a.example", 5, "2024-01-01T00:00:00Z"),
            connection("b", "b.example", 50, "2024-01-02T00:00:00Z"),
        ]));
        assert_eq!(app.visible_connections()[0].id, "b");
        app.update(Event::Key(key(KeyCode::Char('o'))));
        assert_eq!(app.connections.sort(), ConnSort::Download);
        assert_eq!(app.visible_connections()[0].id, "b");
        app.update(Event::Key(key(KeyCode::Char('/'))));
        for ch in "a.example".chars() {
            app.update(Event::Key(key(KeyCode::Char(ch))));
        }
        assert_eq!(app.visible_connections().len(), 1);
        assert_eq!(app.visible_connections()[0].id, "a");
    }

    #[test]
    fn logs_follow_and_filter() {
        let mut app = app();
        app.update(Event::Key(key(KeyCode::Char('5'))));
        app.update(Event::Log(LogLine::app(LogLevel::Info, "hello")));
        app.update(Event::Log(LogLine::app(LogLevel::Error, "boom")));
        assert_eq!(app.visible_logs().len(), 2);
        app.update(Event::Key(key(KeyCode::Char('k'))));
        assert!(!app.logs.follow);
        app.update(Event::Key(key(KeyCode::Char('G'))));
        assert!(app.logs.follow);
        app.update(Event::Key(key(KeyCode::Char('/'))));
        for ch in "boom".chars() {
            app.update(Event::Key(key(KeyCode::Char(ch))));
        }
        assert_eq!(app.visible_logs().len(), 1);

        // Escape leaves the filter, then `c` clears the buffer.
        app.update(Event::Key(key(KeyCode::Esc)));
        app.update(Event::Key(key(KeyCode::Char('c'))));
        assert!(app.logs.lines.is_empty());
    }

    #[test]
    fn paused_filtered_logs_keep_the_same_anchor_when_buffer_rolls_over() {
        let mut app = app();
        app.tab = Tab::Logs;
        app.logs.filter = TextInput::new("keep");
        for index in 0..LOG_CAPACITY {
            app.update(Event::Log(LogLine::app(
                LogLevel::Info,
                format!(
                    "{} {index:04}",
                    if index % 2 == 0 { "keep" } else { "skip" }
                ),
            )));
        }
        app.update(Event::Key(key(KeyCode::Char('k'))));
        let anchored = |app: &App| {
            let ids = app.visible_log_ids();
            app.visible_logs()[app.logs.selected_index(&ids).unwrap()]
                .text
                .clone()
        };
        let first = anchored(&app);
        assert_eq!(first, "keep 1996");
        for index in LOG_CAPACITY..LOG_CAPACITY + 50 {
            app.update(Event::Log(LogLine::app(
                LogLevel::Info,
                format!(
                    "{} {index:04}",
                    if index % 2 == 0 { "keep" } else { "skip" }
                ),
            )));
            assert_eq!(anchored(&app), first, "incoming logs moved the paused view");
        }
        assert_eq!(app.logs.lines.len(), LOG_CAPACITY);
        app.update(Event::Key(key(KeyCode::Char('G'))));
        assert!(app.logs.follow);
        assert_eq!(app.logs.selected_seq, app.visible_log_ids().last().copied());
    }

    #[test]
    fn core_status_clears_catalog_error() {
        let mut app = app_with_catalog();
        app.update(Event::Core(CoreStatus {
            state: CoreState::Running,
            api_ready: true,
            error: None,
            ..CoreStatus::stopped()
        }));
        assert!(app.core_active());
        assert!(app.proxies.error.is_none());
        app.update(Event::Core(CoreStatus {
            state: CoreState::Error("boom".into()),
            error: Some("boom".into()),
            ..CoreStatus::stopped()
        }));
        assert!(!app.core_active());
        assert_eq!(app.proxies.error.as_deref(), Some("boom"));
    }

    #[test]
    fn stop_key_is_ignored_for_external_core() {
        let mut app = app();
        app.core.state = CoreState::External;
        let commands = app.update(Event::Key(key(KeyCode::Char('s'))));
        assert!(commands.is_empty());
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|toast| toast.level == ToastLevel::Warn)
        );
    }

    #[test]
    fn help_overlay_toggles() {
        let mut app = app();
        app.update(Event::Key(key(KeyCode::Char('?'))));
        assert!(matches!(app.overlay, Some(Overlay::Help { .. })));
        app.update(Event::Key(key(KeyCode::Char('j'))));
        match &app.overlay {
            Some(Overlay::Help { scroll }) => assert_eq!(*scroll, 1),
            other => panic!("expected help, got {other:?}"),
        }
        app.update(Event::Key(key(KeyCode::Esc)));
        assert!(app.overlay.is_none());
    }

    #[test]
    fn selection_survives_catalog_refresh() {
        let mut app = app_with_catalog();
        app.proxies.groups.select(Some(1));
        app.update(Event::Catalog(catalog()));
        assert_eq!(app.proxies.group_cursor(), 1);
        assert_eq!(app.current_group_name().as_deref(), Some("manual"));
    }

    #[test]
    fn narrow_layout_enters_nodes_on_enter() {
        let mut app = app_with_catalog();
        app.proxies.wide = false;
        app.update(Event::Key(key(KeyCode::Enter)));
        assert_eq!(app.proxies.focus, Pane::Nodes);
        app.update(Event::Key(key(KeyCode::Tab)));
        assert_eq!(app.proxies.focus, Pane::Groups);
        app.update(Event::Key(key(KeyCode::Tab)));
        assert_eq!(app.proxies.focus, Pane::Nodes);
        app.update(Event::Key(key(KeyCode::Esc)));
        assert_eq!(app.proxies.focus, Pane::Groups);
    }

    #[test]
    fn the_viewport_comes_from_events_not_from_the_last_frame() {
        let mut app = app();
        assert_eq!(app.viewport, (80, 24), "a sane default before any resize");
        app.update(Event::Resize {
            width: 70,
            height: 24,
        });
        assert_eq!(app.viewport, (70, 24));
        assert!(!app.proxies.wide, "70 columns shows one pane");
        app.update(Event::Resize {
            width: 100,
            height: 20,
        });
        assert!(app.proxies.wide, "100 columns has room for both panes");
    }

    #[test]
    fn a_popup_pages_by_the_reported_viewport_before_any_frame() {
        // The bug this covers: the popup used to measure itself against the size
        // of the last drawn frame, so a `PageDown` arriving before a redraw
        // scrolled by the default 80x24 page instead of the real one.
        let mut app = app();
        app.update(Event::Resize {
            width: 80,
            height: 12,
        });
        let body = (0..100)
            .map(|index| format!("row {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        app.overlay = Some(Overlay::Info {
            title: "info".into(),
            body,
            scroll: 0,
        });
        app.update(Event::Key(key(KeyCode::PageDown)));
        // The popup is 10 rows tall at 80x12, so its text area is 8 rows and one
        // page is 7 rows; the key handler keeps one row of overlap.
        match &app.overlay {
            Some(Overlay::Info { scroll, .. }) => assert_eq!(*scroll, 6),
            other => panic!("expected the info popup, got {other:?}"),
        }
        // Scrolling stops at the last row rather than running past it.
        for _ in 0..100 {
            app.update(Event::Key(key(KeyCode::PageDown)));
        }
        match &app.overlay {
            Some(Overlay::Info { scroll, .. }) => assert_eq!(*scroll, 93),
            other => panic!("expected the info popup, got {other:?}"),
        }
    }

    #[test]
    fn unknown_profile_busy_is_dropped() {
        let mut app = app();
        app.update(Event::ProfileBusy {
            uid: "ghost".into(),
            busy: true,
        });
        assert!(app.profiles.pending.contains("ghost"));
        app.update(Event::Profiles {
            items: Vec::new(),
            selected: None,
        });
        assert!(app.profiles.pending.is_empty());
    }

    #[test]
    fn test_mode_picker_selects_mode() {
        let mut app = app();
        select_setting(&mut app, SettingField::Mode);
        // Mode is a `Choice` row: the list opens in place.
        app.update(Event::Key(key(KeyCode::Enter)));
        assert_eq!(app.settings_tab.choosing, Some(0));
        let commands = app.update(Event::Key(key(KeyCode::Char('j'))));
        assert!(commands.is_empty());
        let commands = app.update(Event::Key(key(KeyCode::Enter)));
        match commands.as_slice() {
            [Command::SaveSettings(settings)] => assert_eq!(settings.mode, Mode::Global),
            other => panic!("expected SaveSettings, got {other:?}"),
        }
    }

    #[test]
    fn group_kind_labels_are_short() {
        assert_eq!(GroupKind::Selector.short(), "select");
        assert_eq!(GroupKind::UrlTest.short(), "url-test");
        let group = Group {
            name: "g".into(),
            kind: GroupKind::Selector,
            now: None,
            members: vec![],
            delay: None,
        };
        assert_eq!(group.name, "g");
    }
}
