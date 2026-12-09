//! The backend controller: owns settings, profiles, the API client and the
//! core process. Everything asynchronous that is not rendering happens here.
//!
//! The UI loop and the controller run as separate tokio tasks and only talk
//! through [`Command`] and [`Event`] channels, so a slow network call can never
//! freeze the terminal.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use tokio::sync::mpsc;

use crate::api::Api;
use crate::core_process::{self, CoreProcess};
use crate::model::{LogLevel, LogLine, Mode, Traffic, VersionInfo};
use crate::ownership::{CoreLock, Started};
use crate::paths::Paths;
use crate::profile::ProfileStore;
use crate::protocol::{Command, CoreState, CoreStatus, Event, Tab, TrafficSample};
use crate::runtime_config;
use crate::settings::Settings;
use crate::subscription::{self, Fetch};

/// Tick period of the controller loop.
const TICK: Duration = Duration::from_millis(1000);
/// How long the core gets to open its API after being spawned.
const READY_TIMEOUT: Duration = Duration::from_secs(12);
/// Subscription download budget.
pub(crate) const FETCH_TIMEOUT: Duration = Duration::from_secs(60);

/// Results of background work, processed by the controller loop.
///
/// Public only because the controller's channels are created by `main`; no
/// other module constructs these values.
pub enum Work {
    Fetch {
        target: FetchTarget,
        result: Result<Fetch, String>,
    },
    DelayNode {
        name: String,
        result: Result<u64, String>,
    },
    DelayGroup {
        group: String,
        result: Result<Vec<(String, u64)>, String>,
    },
    CoreStarted {
        result: Result<(CoreProcess, Option<String>), String>,
    },
    Reloaded {
        result: Result<(), String>,
    },
    Ip {
        result: Result<crate::ipinfo::IpInfo, String>,
    },
    Selected {
        group: String,
        node: String,
        result: Result<(), String>,
    },
}

#[derive(Debug, Clone)]
pub enum FetchTarget {
    New { url: String, name: Option<String> },
    Existing { uid: String, name: String },
}

impl FetchTarget {
    fn label(&self) -> String {
        match self {
            Self::New {
                name: Some(name), ..
            } => name.clone(),
            Self::New { name: None, .. } => "new subscription".to_string(),
            Self::Existing { name, .. } => name.clone(),
        }
    }
}

pub struct Controller {
    paths: Paths,
    settings: Settings,
    store: ProfileStore,
    api: Option<Arc<Api>>,
    core: Option<CoreProcess>,
    status: CoreStatus,
    tx: mpsc::UnboundedSender<Event>,
    work_tx: mpsc::UnboundedSender<Work>,
    active_tab: Tab,
    last_totals: (u64, u64),
    last_sample_at: Option<Instant>,
    tick_count: u64,
    /// When the proxy guard last looked at the live state.
    last_guard: std::time::Instant,
    /// Rule count of the config currently written to disk.
    config_rules: usize,
    running: bool,
    /// Set when the user quit with "keep the core running".
    leave_core_running: bool,
    /// When the egress IP was last fetched, for the cache window.
    last_ip: Option<Instant>,
    /// Record of the core process, so a later session can adopt or stop it.
    lock: Option<CoreLock>,
    /// Task following `logs/core.log`.
    log_tail: Option<tokio::task::JoinHandle<()>>,
    /// This session enabled the system proxy; undo it if the core stops.
    ///
    /// Mirrored into [`CoreLock`] so the next session can still turn the proxy
    /// off when it is the one that stops the core.
    sysproxy_owned: bool,
    /// A saved setting that only a new core process can apply is outstanding.
    ///
    /// The REST listener address, the ports and the secret are arguments to the
    /// core's own startup; a hot reload rewrites the YAML but cannot move them.
    pending_restart: bool,
}

/// A session has a core when it owns the child process or holds the record of
/// one it adopted; both must survive a "keep the core" quit. (An adopted core
/// has no child handle, which is exactly what a `core.is_some()` check misses.)
fn has_core(owns_child: bool, recorded: bool) -> bool {
    owns_child || recorded
}

impl Controller {
    pub fn new(
        paths: Paths,
        settings: Settings,
        store: ProfileStore,
        tx: mpsc::UnboundedSender<Event>,
        work_tx: mpsc::UnboundedSender<Work>,
    ) -> Self {
        Self {
            paths,
            settings,
            store,
            api: None,
            core: None,
            status: CoreStatus::stopped(),
            tx,
            work_tx,
            active_tab: Tab::Proxies,
            last_totals: (0, 0),
            last_sample_at: None,
            tick_count: 0,
            last_guard: std::time::Instant::now(),
            config_rules: 0,
            running: true,
            leave_core_running: false,
            last_ip: None,
            lock: None,
            log_tail: None,
            sysproxy_owned: false,
            pending_restart: false,
        }
    }

    /// Run until a quit command (or the channel closing). Returns `true` when
    /// the core was deliberately left running.
    pub async fn run(
        mut self,
        mut commands: mpsc::UnboundedReceiver<Command>,
        mut work: mpsc::UnboundedReceiver<Work>,
    ) -> bool {
        self.bootstrap().await;
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while self.running {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => self.handle(command).await,
                    None => break,
                },
                job = work.recv() => match job {
                    Some(job) => self.handle_work(job).await,
                    None => break,
                },
                _ = ticker.tick() => self.on_tick().await,
            }
        }
        if let Some(tail) = self.log_tail.take() {
            tail.abort();
        }
        let has_core = has_core(self.core.is_some(), self.lock.is_some());
        if !self.leave_core_running && has_core {
            self.stop_core().await;
        }
        // The core is about to disappear: leaving the system proxy on would cut
        // the machine off the network. Only undo what this session turned on.
        if !self.leave_core_running && self.sysproxy_owned {
            if let Err(err) = crate::system_proxy::disable(&self.paths).await {
                tracing::warn!(error = %err, "cannot restore the system proxy");
            } else {
                tracing::info!("system proxy restored on exit");
                self.sysproxy_owned = false;
            }
        }
        tracing::info!("controller stopped");
        self.leave_core_running && has_core
    }

    /// Push the initial state and start the core when configured to.
    async fn bootstrap(&mut self) {
        self.push_settings();
        self.push_profiles();
        self.push_system_proxy().await;
        self.push_autostart().await;

        // The core writes to a file now, so its log survives the UI: follow it
        // from the start, whether this session spawns the core or adopts it.
        self.log_tail = Some(crate::core_log::tail(
            self.paths.core_log.clone(),
            self.tx.clone(),
        ));

        // A core left behind by an earlier session: adopt it, keeping its pid.
        if let Some(lock) = CoreLock::load(&self.paths.root) {
            if lock.alive() {
                let api = self
                    .build_api_with(&lock.secret)
                    .or_else(|| self.build_api());
                if let Some(api) = api {
                    if api.probe().await {
                        self.attach(api, Some(lock)).await;
                        return;
                    }
                }
                CoreLock::remove(&self.paths.root);
                self.warn(crate::i18n::t("msg.core_unreachable"));
            } else {
                CoreLock::remove(&self.paths.root);
            }
        }

        if let Some(api) = self.build_api() {
            if api.probe().await {
                self.attach(api, None).await;
                return;
            }
            if api.rejected_secret().await {
                let message = format!(
                    "another core is listening on {} but rejected the API secret",
                    api.address()
                );
                self.status = CoreStatus {
                    state: CoreState::Error(message.clone()),
                    api: Some(api.address()),
                    ..CoreStatus::stopped()
                };
                self.push_status();
                self.error(message);
                self.api = Some(api);
                return;
            }
            self.api = Some(api);
        }

        let has_profile = self.store.selected().is_some();
        if self.settings.auto_start_core && has_profile {
            self.start_core().await;
        } else {
            self.push_status();
            if self.store.is_empty() {
                self.warn(crate::i18n::t("msg.no_profile"));
            }
        }
    }

    /// Install or remove the login entry, then report the real state.
    async fn set_autostart(&mut self, enabled: bool) {
        let result = if enabled {
            let binary = std::env::current_exe()
                .context("cannot find this executable")
                .map(|binary| (binary, self.paths.root.clone()));
            match binary {
                Ok((binary, config_dir)) => crate::autostart::install(&binary, &config_dir)
                    .await
                    .map(|where_| format!("autostart → {where_}")),
                Err(err) => Err(err),
            }
        } else {
            crate::autostart::uninstall()
                .await
                .map(|()| format!("autostart removed ({})", crate::autostart::backend()))
        };
        match result {
            Ok(message) => {
                self.settings.autostart = enabled;
                if let Err(err) = self.settings.save(&self.paths.settings_file) {
                    tracing::warn!(error = %err, "cannot save the autostart flag");
                }
                self.ok(message);
            }
            Err(err) => {
                // The entry is unchanged, so the flag must not lie either.
                self.settings.autostart = crate::autostart::status().await.enabled;
                self.fail(crate::i18n::t("msg.autostart_failed"), err);
            }
        }
        self.push_settings();
        self.push_autostart().await;
    }

    async fn push_autostart(&mut self) {
        let status = crate::autostart::status().await;
        self.settings.autostart_active = status.enabled;
        self.send(Event::Autostart(status.enabled));
    }

    /// Hand the generated config to the read-only viewer.
    fn show_runtime_config(&mut self) {
        let body = match std::fs::read_to_string(&self.paths.runtime_config) {
            Ok(body) => body,
            Err(err) => format!(
                "cannot read {}: {err}\n\nStart the core once; the file is written when a profile is applied.",
                self.paths.runtime_config.display()
            ),
        };
        self.send(Event::Info {
            title: crate::i18n::t("dialog.runtime_config.title").into(),
            body,
        });
    }

    /// Write a diagnostics report next to the config.
    async fn export_diagnostics(&mut self) {
        let mut body = String::new();
        body.push_str(&format!("mihomo-tui {}\n", env!("CARGO_PKG_VERSION")));
        body.push_str(&format!("config dir: {}\n", self.paths.root.display()));
        body.push_str(&format!("core state: {:?}\n", self.status.state));
        if let Some(pid) = self.status.pid {
            body.push_str(&format!("core pid: {pid}\n"));
        }
        body.push_str(&format!(
            "settings: {}\n",
            self.paths.settings_file.display()
        ));
        body.push_str(&format!(
            "runtime config: {}\n\n",
            self.paths.runtime_config.display()
        ));
        if let Ok(settings) = std::fs::read_to_string(&self.paths.settings_file) {
            body.push_str("--- settings.yaml ---\n");
            body.push_str(&settings);
            body.push('\n');
        }
        if let Ok(config) = std::fs::read_to_string(&self.paths.runtime_config) {
            body.push_str("--- runtime config ---\n");
            body.push_str(&config);
        }
        let path = self.paths.root.join("diagnostics.txt");
        match crate::paths::write_atomic(&path, &body) {
            Ok(()) => self.info(crate::i18n::t_args(
                "msg.diagnostics",
                &[("path", &path.display().to_string())],
            )),
            Err(err) => self.error(crate::i18n::t_args(
                "msg.cannot_write",
                &[
                    ("path", &path.display().to_string()),
                    ("error", &err.to_string()),
                ],
            )),
        }
    }

    /// Put the system proxy back when something else turned it off.
    ///
    /// Only runs while the app believes the proxy should be on, so a user who
    /// switches it off with `p` is never fought.
    async fn guard_system_proxy(&mut self) {
        if !self.settings.proxy.guard || !self.sysproxy_owned {
            return;
        }
        let interval = self.settings.proxy.guard_seconds.max(5);
        if self.last_guard.elapsed() < Duration::from_secs(interval) {
            return;
        }
        self.last_guard = Instant::now();
        match crate::system_proxy::query(&self.paths).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                crate::system_proxy::set_extra_bypass(&self.settings.proxy.bypass);
                match crate::system_proxy::enable(
                    "127.0.0.1",
                    self.settings.mixed_port,
                    &self.paths,
                )
                .await
                {
                    Ok(_) => self.info(crate::i18n::t("msg.proxy_restored")),
                    Err(err) => self.warn(crate::i18n::t_args(
                        "msg.proxy_restore_failed",
                        &[("error", &err.to_string())],
                    )),
                }
            }
            Err(err) => tracing::debug!(error = %err, "proxy guard query failed"),
        }
    }

    // ----- command dispatch -------------------------------------------------

    async fn handle(&mut self, command: Command) {
        tracing::debug!(?command, "command");
        match command {
            Command::StartCore => self.start_core().await,
            Command::StopCore => {
                if self.status.state == CoreState::External {
                    self.warn(crate::i18n::t("msg.external_stop"));
                } else {
                    self.stop_core().await;
                }
            }
            Command::RestartCore => {
                if self.status.state == CoreState::External {
                    self.warn(crate::i18n::t("msg.external_restart"));
                } else {
                    self.stop_core().await;
                    self.start_core().await;
                }
            }
            Command::ShowRuntimeConfig => self.show_runtime_config(),
            Command::SetAutostart(enabled) => self.set_autostart(enabled).await,
            Command::ExportDiagnostics => self.export_diagnostics().await,
            Command::ApplyProfile { uid } => self.apply_profile(&uid).await,

            Command::AddSubscription { url, name } => self.add_subscription(url, name).await,
            Command::UpdateProfile { uid } => self.update_profile(uid).await,
            Command::UpdateAllProfiles => self.update_all_profiles().await,
            Command::DeleteProfile { uid } => self.delete_profile(&uid).await,
            Command::RenameProfile { uid, name } => match self.store.rename(&uid, &name) {
                Ok(()) => {
                    self.push_profiles();
                    self.ok(crate::i18n::t_args("msg.renamed", &[("name", &name)]));
                }
                Err(err) => self.fail(crate::i18n::t("msg.rename_failed"), err),
            },
            Command::RefreshProxies => self.refresh_catalog().await,
            Command::SelectNode { group, node } => self.select_node(&group, &node).await,
            Command::TestGroup { group } => self.test_group(group).await,
            Command::TestNode { name, provider } => self.test_node(name, provider).await,
            Command::SetMode(mode) => self.set_mode(mode).await,
            Command::RefreshConnections => self.refresh_connections(true).await,
            Command::CloseConnection { id } => self.close_connection(&id).await,
            Command::CloseConnections(ids) => self.close_connections(ids).await,
            Command::CloseAllConnections => self.close_all_connections().await,
            Command::RefreshRules => self.refresh_rules().await,
            Command::ExportLogs(body) => self.export_logs(&body),
            Command::RotateSecret => self.rotate_secret().await,
            Command::SwitchEndpoint(name) => self.switch_endpoint(name).await,
            Command::SetSystemProxy(enabled) => self.set_system_proxy(enabled).await,
            Command::RefreshSystemProxy => self.push_system_proxy().await,
            Command::SetTun(enabled) => self.set_tun(enabled).await,
            Command::RefreshIp => self.refresh_ip(true).await,
            Command::SaveSettings(settings) => self.save_settings(*settings).await,
            Command::TabChanged(tab) => {
                self.active_tab = tab;
                match tab {
                    Tab::Connections => self.refresh_connections(true).await,
                    Tab::Rules => self.refresh_rules().await,
                    Tab::Proxies => self.refresh_catalog().await,
                    Tab::Home => self.refresh_ip(false).await,
                    _ => {}
                }
            }
            Command::RefreshAll => {
                self.push_settings();
                self.push_profiles();
                self.push_system_proxy().await;
                self.push_autostart().await;
                self.refresh_connections(true).await;
                self.refresh_catalog().await;
            }
            Command::CopyText(_) | Command::CopySelection { .. } => {
                // Handled in the terminal frontend (`tui.rs`) where the
                // terminal writer and screen buffer live.
            }
            Command::Quit { stop_core } => {
                // Only a core this session started is ours to stop. One we
                // adopted belongs to whoever started it — the daemon, or the
                // session that left it behind — and must outlive this window.
                let owned = self.core.is_some();
                if stop_core && owned {
                    self.stop_core().await;
                } else {
                    self.leave_core_running = has_core(self.core.is_some(), self.lock.is_some());
                }
                self.running = false;
            }
        }
    }

    // ----- core lifecycle ---------------------------------------------------

    fn build_api(&self) -> Option<Arc<Api>> {
        self.build_api_with(&self.settings.secret)
    }

    fn build_api_with(&self, secret: &str) -> Option<Arc<Api>> {
        match Api::new(
            &self.settings.api_host,
            self.settings.api_port,
            secret,
            self.settings.api_timeout(),
        ) {
            Ok(api) => Some(Arc::new(api)),
            Err(err) => {
                self.fail(crate::i18n::t("msg.invalid_api"), err);
                None
            }
        }
    }

    /// Adopt a core this session did not spawn. With a lock we also know its
    /// pid, so it can be stopped or restarted like an owned one.
    async fn attach(&mut self, api: Arc<Api>, lock: Option<CoreLock>) {
        let version = api.version().await.ok();
        let owned = lock.is_some();
        // The rule count comes from the config the core is actually running.
        self.config_rules = std::fs::read_to_string(&self.paths.runtime_config)
            .map(|text| runtime_config::count_rules(&text))
            .unwrap_or(0);
        self.status = CoreStatus {
            state: if owned {
                CoreState::Running
            } else {
                CoreState::External
            },
            pid: lock.as_ref().map(|lock| lock.pid),
            version: version.as_ref().map(VersionInfo::display),
            api: Some(api.address()),
            api_ready: true,
            error: None,
            started_at: None,
            rules: self.config_rules,
        };
        // The proxy outlived the session that enabled it, so the record on disk
        // is the only evidence that this session is responsible for it.
        self.sysproxy_owned = self.lock.as_ref().is_some_and(|lock| lock.sysproxy_owned);
        self.lock = lock;
        self.api = Some(api.clone());
        self.push_status();
        self.hydrate(&api).await;
        if owned {
            self.info(crate::i18n::t("msg.attached_session"));
        } else {
            self.info(crate::i18n::t("msg.attached_port"));
        }
        self.refresh_catalog().await;
    }

    /// Pull the core's own view of mode, TUN and ports into the interface, and
    /// notice when the core runs an older config than the one on disk.
    async fn hydrate(&mut self, api: &Api) {
        let Ok(configs) = api.configs().await else {
            return;
        };
        let mode = configs
            .get("mode")
            .and_then(serde_json::Value::as_str)
            .and_then(Mode::parse)
            .unwrap_or(self.settings.mode);
        let tun = configs
            .get("tun")
            .and_then(|tun| tun.get("enable"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(self.settings.tun);
        let mixed_port = configs
            .get("mixed-port")
            .and_then(serde_json::Value::as_u64)
            .and_then(|port| u16::try_from(port).ok())
            .unwrap_or(self.settings.mixed_port);
        self.settings.mode = mode;
        self.settings.tun = tun;
        self.settings.mixed_port = mixed_port;
        let stale = self.lock.as_ref().is_some_and(|lock| {
            !lock.matches_config(&crate::ownership::config_sha(&self.paths.runtime_config))
        });
        self.send(Event::Runtime(crate::protocol::RuntimeState {
            mode,
            tun,
            mixed_port,
            stale_config: stale,
        }));
    }

    async fn start_core(&mut self) {
        if self.core.is_some() || self.status.state == CoreState::Starting {
            return;
        }
        if self.status.state == CoreState::External {
            self.warn(crate::i18n::t("msg.external_running"));
            return;
        }
        let Some(profile) = self.store.selected().cloned() else {
            self.fail_status(crate::i18n::t("msg.no_profile_selected").to_string());
            let profiles = Tab::Profiles.jump_key();
            self.warn(crate::i18n::t_args(
                "msg.select_profile_first",
                &[("key", &profiles.to_string())],
            ));

            return;
        };
        // Fail before spawning: a port already held by another proxy client is
        // the most common reason a core exits immediately after start.
        if !crate::ports::is_free(self.settings.mixed_port)
            && !crate::ports::wait_free(self.settings.mixed_port, Duration::from_secs(4)).await
        {
            let port = self.settings.mixed_port;
            let settings_tab = Tab::Settings.jump_key();
            self.fail_status(crate::i18n::t_args(
                "msg.port_in_use_detail",
                &[
                    ("port", &port.to_string()),
                    ("key", &settings_tab.to_string()),
                ],
            ));
            self.error(crate::i18n::t_args(
                "msg.port_in_use",
                &[
                    ("port", &port.to_string()),
                    ("key", &settings_tab.to_string()),
                ],
            ));
            return;
        }
        if !crate::ports::is_free(self.settings.api_port) {
            let port = self.settings.api_port;
            let settings_tab = Tab::Settings.jump_key();
            self.fail_status(crate::i18n::t_args(
                "msg.api_in_use_detail",
                &[
                    ("port", &port.to_string()),
                    ("key", &settings_tab.to_string()),
                ],
            ));
            self.error(crate::i18n::t_args(
                "msg.api_in_use",
                &[("port", &port.to_string())],
            ));
            return;
        }
        let body = match self.store.body_of(&profile) {
            Ok(body) => body,
            Err(err) => {
                let message = err.to_string();
                self.fail_status(message.clone());
                self.fail(crate::i18n::t("msg.cannot_read_profile"), message);
                return;
            }
        };
        if let Err(err) = runtime_config::write(&self.paths, &self.settings, &body, &profile.name) {
            let message = err.to_string();
            self.fail_status(message.clone());
            self.fail(crate::i18n::t("msg.cannot_generate"), message);
            return;
        }
        // Which geo databases does this config reference, and are they on disk?
        // mihomo would otherwise try to fetch them from GitHub during startup
        // and fail on networks where that is blocked.
        let config_text = std::fs::read_to_string(&self.paths.runtime_config).unwrap_or_default();
        self.config_rules = runtime_config::count_rules(&config_text);
        let missing_geo = crate::geodata::analyze(&config_text)
            .map(|needed| crate::geodata::missing(&self.paths.runtime, &needed))
            .unwrap_or_default();
        let Some(binary) = self.settings.resolve_core(&self.paths) else {
            let expected = self
                .paths
                .root
                .join("bin")
                .join(crate::paths::core_binary_name());
            self.fail_status(crate::i18n::t_args(
                "msg.binary_missing_detail",
                &[("path", &expected.display().to_string())],
            ));
            self.error(crate::i18n::t_args(
                "msg.binary_missing",
                &[("key", &Tab::Settings.jump_key().to_string())],
            ));

            return;
        };
        let Some(api) = self.build_api() else {
            return;
        };
        // Whatever the old record said, it no longer describes a live core.
        CoreLock::remove(&self.paths.root);
        self.lock = None;
        self.api = Some(api.clone());
        self.status = CoreStatus {
            state: CoreState::Starting,
            pid: None,
            version: None,
            api: Some(api.address()),
            api_ready: false,
            error: None,
            started_at: None,
            rules: self.config_rules,
        };
        self.push_status();
        self.send(Event::Busy(Some("starting core".into())));
        self.log(LogLevel::Info, format!("starting {}", binary.display()));

        let runtime = self.paths.runtime.clone();
        let core_log = self.paths.core_log.clone();
        let events = self.tx.clone();
        let work = self.work_tx.clone();
        tokio::spawn(async move {
            let result = async {
                if !missing_geo.is_empty() {
                    tracing::info!(files = ?missing_geo, "downloading geo data");
                    let _ = events.send(Event::info(format!(
                        "downloading geo data ({})",
                        missing_geo.join(", ")
                    )));
                    let outcomes =
                        crate::geodata::ensure(&runtime, &missing_geo, Duration::from_secs(120))
                            .await;
                    for outcome in outcomes {
                        match outcome.result {
                            Ok(bytes) => {
                                tracing::info!(file = outcome.file, bytes, "geo data downloaded");
                                let _ = events.send(Event::Log(LogLine::app(
                                    LogLevel::Info,
                                    format!(
                                        "geo data {} ready ({} MB)",
                                        outcome.file,
                                        bytes as f64 / 1_048_576.0
                                    ),
                                )));
                            }
                            Err(err) => {
                                tracing::warn!(file = outcome.file, error = %err, "geo data download failed");
                                let _ = events.send(Event::warn(format!(
                                    "geo data {} could not be downloaded ({err})",
                                    outcome.file
                                )));
                            }
                        }
                    }
                }
                let mut core = CoreProcess::spawn(&binary, &runtime, &core_log)?;
                if let Err(err) = core_process::wait_ready(&api, &mut core, READY_TIMEOUT).await {
                    let _ = core.stop().await;
                    return Err(err);
                }
                let version = api.version().await.ok().map(|info| info.display());
                Ok((core, version))
            }
            .await
            .map_err(|err: anyhow::Error| {
                tracing::error!(error = %err, "core failed to start");
                err.to_string()
            });
            let _ = work.send(Work::CoreStarted { result });
        });
    }

    /// Stop the core: our own child, or a detached process recorded on disk.
    async fn stop_core(&mut self) {
        let own = self.core.take();
        let lock = self.lock.take();
        if own.is_none() && lock.is_none() {
            if self.status.state != CoreState::Stopped {
                self.status = CoreStatus::stopped();
                self.push_status();
                self.send(Event::Traffic(TrafficSample::default()));
            }
            return;
        }
        // Before the listener disappears. A system proxy still pointing at it
        // turns every request on the machine into a connection error, and this
        // is the last moment the intent is still knowable.
        self.release_system_proxy().await;
        // Nothing left for a restart to apply: the next start reads settings.
        self.pending_restart = false;
        self.send(Event::Busy(Some("stopping core".into())));
        let mut pid = None;
        if let Some(mut core) = own {
            pid = Some(core.pid);
            match core.stop().await {
                Ok(()) => self.log(LogLevel::Info, format!("core stopped (pid {})", core.pid)),
                Err(err) => self.fail(crate::i18n::t("msg.stopping_failed"), err),
            }
        } else if let Some(lock) = lock {
            if lock.alive() {
                pid = Some(lock.pid);
                match crate::ownership::terminate(lock.pid) {
                    Ok(()) => {
                        let gone = crate::ownership::wait_gone(
                            lock.pid,
                            lock.started_at,
                            Duration::from_secs(6),
                        )
                        .await;
                        if gone {
                            self.log(LogLevel::Info, format!("core stopped (pid {})", lock.pid));
                        } else {
                            self.log(
                                LogLevel::Warning,
                                format!("pid {} is still alive", lock.pid),
                            );
                            self.warn(crate::i18n::t_args(
                                "msg.pid_exit_timeout",
                                &[("pid", &lock.pid.to_string())],
                            ));
                        }
                    }
                    Err(err) => self.fail(crate::i18n::t("msg.stopping_failed"), err),
                }
            }
        }
        CoreLock::remove(&self.paths.root);
        self.status = CoreStatus::stopped();
        self.last_sample_at = None;
        self.last_ip = None;
        self.push_status();
        self.send(Event::Busy(None));
        self.send(Event::Traffic(TrafficSample::default()));
        if let Some(pid) = pid {
            self.ok(crate::i18n::t_args(
                "msg.core_stopped",
                &[("pid", &pid.to_string())],
            ));
        }
    }

    /// Turn the system proxy off when it points at the inbound that is going
    /// away, and forget the ownership.
    ///
    /// A proxy pointing anywhere else is somebody else's and is left untouched:
    /// only the loopback endpoint we are about to close is ours to remove.
    async fn release_system_proxy(&mut self) -> bool {
        let state = match crate::system_proxy::query(&self.paths).await {
            Ok(state) => state,
            Err(err) => {
                tracing::debug!(error = %err, "cannot read the system proxy state");
                return false;
            }
        };
        let Some(state) = state else {
            self.record_sysproxy_owned(false);
            return false;
        };
        if !is_our_inbound(&state.server, self.settings.mixed_port) {
            return false;
        }
        match crate::system_proxy::disable(&self.paths).await {
            Ok(()) => {
                tracing::info!(server = %state.server, "system proxy disabled with the core");
                self.record_sysproxy_owned(false);
                self.push_system_proxy().await;
                self.info(crate::i18n::t("msg.proxy_off_with_core"));
                true
            }
            Err(err) => {
                self.warn(crate::i18n::t_args(
                    "msg.proxy_off_failed",
                    &[("error", &err.to_string())],
                ));
                false
            }
        }
    }

    /// Keep this session and the on-disk record in step about the proxy.
    ///
    /// The proxy outlives the session that enabled it, so the record is what
    /// lets a later session switch it off when it is the one stopping the core.
    fn record_sysproxy_owned(&mut self, owned: bool) {
        self.sysproxy_owned = owned;
        let root = self.paths.root.clone();
        let Some(lock) = self.lock.as_mut() else {
            return;
        };
        if lock.sysproxy_owned == owned {
            return;
        }
        lock.sysproxy_owned = owned;
        if let Err(err) = lock.save(&root) {
            tracing::warn!(error = %err, "cannot update the core lock");
        }
    }

    // ----- profiles ---------------------------------------------------------

    async fn apply_profile(&mut self, uid: &str) {
        let Some(profile) = self.store.get(uid).cloned() else {
            self.warn(crate::i18n::t("msg.profile_not_found"));
            return;
        };
        let body = match self.store.body_of(&profile) {
            Ok(body) => body,
            Err(err) => {
                self.fail(crate::i18n::t("msg.cannot_read_profile"), err);
                return;
            }
        };
        if let Err(err) = self.store.select(uid) {
            self.fail(crate::i18n::t("msg.cannot_save_selection"), err);
            return;
        }
        self.push_profiles();
        if !hot_reload_allowed(self.pending_restart, self.status.state.is_active()) {
            // A hot reload rewrites the file the core reads, but the listener,
            // the ports and the secret were startup arguments. Writing the new
            // values now would leave the file describing something the running
            // process is not.
            self.warn(crate::i18n::t_args(
                "msg.selected_restart",
                &[("name", &profile.name)],
            ));
            return;
        }
        let old_yaml = std::fs::read_to_string(&self.paths.runtime_config).unwrap_or_default();
        let _ = runtime_config::backup_runtime_config(&self.paths);
        let warnings = runtime_config::audit_subscription_yaml(&body);
        if !warnings.is_empty() {
            let summary = warnings
                .iter()
                .map(|w| w.detail.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            self.warn(crate::i18n::t_args(
                "msg.security_audit_warn",
                &[("summary", &summary)],
            ));
        }
        if let Err(err) = runtime_config::write(&self.paths, &self.settings, &body, &profile.name) {
            self.fail(crate::i18n::t("msg.cannot_generate"), err);
            return;
        }
        if !old_yaml.is_empty()
            && let Ok(new_yaml) = std::fs::read_to_string(&self.paths.runtime_config)
        {
            let diff = runtime_config::diff_yaml(&old_yaml, &new_yaml);
            if !diff.is_empty() {
                self.info(crate::i18n::t_args(
                    "msg.config_diff",
                    &[("diff", &diff.summary())],
                ));
            }
        }
        self.config_rules = std::fs::read_to_string(&self.paths.runtime_config)
            .map(|text| runtime_config::count_rules(&text))
            .unwrap_or(self.config_rules);
        if self.status.state.is_active() {
            self.status.rules = self.config_rules;
            self.push_status();
        }
        if !self.status.state.is_active() {
            self.ok(crate::i18n::t_args(
                "msg.selected_start",
                &[("name", &profile.name)],
            ));
            if self.settings.auto_start_core {
                self.start_core().await;
            }
            return;
        }
        self.info(crate::i18n::t_args(
            "msg.applying",
            &[("name", &profile.name)],
        ));
        self.reload_core().await;
    }

    async fn reload_core(&mut self) {
        if !hot_reload_allowed(self.pending_restart, self.status.state.is_active()) {
            self.warn(crate::i18n::t("msg.restart_first"));
            return;
        }
        let Some(api) = self.api.clone() else {
            return;
        };
        let path = self.paths.runtime_config.clone();
        let work = self.work_tx.clone();
        tokio::spawn(async move {
            let result = api.reload(&path).await.map_err(|err| err.to_string());
            let _ = work.send(Work::Reloaded { result });
        });
    }

    async fn add_subscription(&mut self, url: String, name: Option<String>) {
        if self.store.len() >= 50 {
            self.warn(crate::i18n::t("msg.too_many"));
            return;
        }
        if !subscription::is_url(&url) {
            return self.import_local(url, name).await;
        }
        self.send(Event::Busy(Some("downloading subscription".into())));
        let user_agent = self.settings.subscription_ua.clone();
        let proxy = subscription::core_proxy_url(&self.settings);
        let work = self.work_tx.clone();
        let events = self.tx.clone();
        let target = FetchTarget::New {
            url: url.clone(),
            name,
        };
        tokio::spawn(async move {
            let result = subscription::fetch(&url, &user_agent, proxy.as_deref(), FETCH_TIMEOUT)
                .await
                .map_err(|err| err.to_string());
            let _ = events.send(Event::Busy(None));
            let _ = work.send(Work::Fetch { target, result });
        });
    }

    /// Add a profile from a YAML file that already exists on disk.
    async fn import_local(&mut self, path: String, name: Option<String>) {
        let path = match crate::paths::absolutize(std::path::Path::new(path.trim())) {
            Ok(path) => path,
            Err(err) => {
                self.fail(crate::i18n::t("msg.cannot_resolve"), err);
                return;
            }
        };
        let body = match tokio::fs::read_to_string(&path).await {
            Ok(body) => body,
            Err(err) => {
                self.error(crate::i18n::t_args(
                    "msg.cannot_read",
                    &[
                        ("path", &path.display().to_string()),
                        ("error", &err.to_string()),
                    ],
                ));
                return;
            }
        };
        let suggested = name.unwrap_or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_else(|| "local".to_string())
        });
        let had_selection = self.store.selected_uid().is_some();
        match self
            .store
            .create_local(suggested.clone(), path.display().to_string(), &body)
        {
            Ok(_) => {
                self.push_profiles();
                self.ok(crate::i18n::t_args(
                    "msg.added_from",
                    &[("name", &suggested), ("path", &path.display().to_string())],
                ));
                if !had_selection && let Some(uid) = self.store.selected_uid().map(str::to_string) {
                    self.apply_profile(&uid).await;
                }
            }
            Err(err) => self.fail(crate::i18n::t("msg.bad_config"), err),
        }
    }

    /// Re-read a local profile from the file it was imported from.
    async fn reimport_local(&mut self, profile: crate::profile::Profile) {
        let Some(source) = profile.source.clone() else {
            self.warn(crate::i18n::t("msg.no_source"));
            return;
        };
        self.send(Event::ProfileBusy {
            uid: profile.uid.clone(),
            busy: true,
        });
        let result = tokio::fs::read_to_string(&source).await;
        self.send(Event::ProfileBusy {
            uid: profile.uid.clone(),
            busy: false,
        });
        let body = match result {
            Ok(body) => body,
            Err(err) => {
                self.error(crate::i18n::t_args(
                    "msg.cannot_read",
                    &[("path", &source), ("error", &err.to_string())],
                ));
                return;
            }
        };
        match self.store.update_local(&profile.uid, &body) {
            Ok(()) => {
                self.push_profiles();
                self.ok(crate::i18n::t_args(
                    "msg.reread",
                    &[("name", &profile.name)],
                ));
                if self.store.selected_uid() == Some(profile.uid.as_str()) {
                    self.regenerate_after_update(&profile.uid).await;
                }
            }
            Err(err) => self.fail(crate::i18n::t("msg.bad_config"), err),
        }
    }

    async fn update_profile(&mut self, uid: String) {
        let Some(profile) = self.store.get(&uid).cloned() else {
            self.warn(crate::i18n::t("msg.profile_not_found"));
            return;
        };
        if profile.kind == crate::profile::ProfileKind::Local {
            return self.reimport_local(profile).await;
        }
        let Some(url) = subscription::refresh_url(&profile).map(str::to_string) else {
            self.warn(crate::i18n::t("msg.no_refresh_url"));
            return;
        };
        self.send(Event::ProfileBusy {
            uid: uid.clone(),
            busy: true,
        });
        let user_agent = self.settings.subscription_ua.clone();
        let proxy = subscription::core_proxy_url(&self.settings);
        let work = self.work_tx.clone();
        let target = FetchTarget::Existing {
            uid,
            name: profile.name,
        };
        tokio::spawn(async move {
            let result = subscription::fetch(&url, &user_agent, proxy.as_deref(), FETCH_TIMEOUT)
                .await
                .map_err(|err| err.to_string());
            let _ = work.send(Work::Fetch { target, result });
        });
    }

    async fn update_all_profiles(&mut self) {
        // Local profiles have no server to ask, but `U` should still pick up an
        // edited file — otherwise the only way to refresh one is to delete it.
        let mut locals = Vec::new();
        let targets: Vec<(String, String, String)> = self
            .store
            .items()
            .iter()
            .filter_map(|profile| {
                if profile.kind == crate::profile::ProfileKind::Local {
                    locals.push(profile.clone());
                    return None;
                }
                subscription::refresh_url(profile)
                    .map(|url| (profile.uid.clone(), profile.name.clone(), url.to_string()))
            })
            .collect();
        if targets.is_empty() && locals.is_empty() {
            self.warn(crate::i18n::t("msg.nothing_to_refresh"));
            return;
        }
        self.info(crate::i18n::t_args(
            "msg.updating",
            &[("n", &(targets.len() + locals.len()).to_string())],
        ));
        for profile in locals {
            self.reimport_local(profile).await;
        }
        let user_agent = self.settings.subscription_ua.clone();
        let proxy = subscription::core_proxy_url(&self.settings);
        for (uid, name, url) in targets {
            self.send(Event::ProfileBusy {
                uid: uid.clone(),
                busy: true,
            });
            let user_agent = user_agent.clone();
            let proxy = proxy.clone();
            let work = self.work_tx.clone();
            let target = FetchTarget::Existing { uid, name };
            tokio::spawn(async move {
                let result =
                    subscription::fetch(&url, &user_agent, proxy.as_deref(), FETCH_TIMEOUT)
                        .await
                        .map_err(|err| err.to_string());
                let _ = work.send(Work::Fetch { target, result });
            });
        }
    }

    async fn delete_profile(&mut self, uid: &str) {
        let was_selected = self.store.selected_uid() == Some(uid);
        let name = self
            .store
            .get(uid)
            .map(|profile| profile.name.clone())
            .unwrap_or_default();
        if let Err(err) = self.store.remove(uid) {
            self.fail(crate::i18n::t("msg.delete_failed"), err);
            return;
        }
        self.push_profiles();
        self.ok(crate::i18n::t_args("msg.deleted", &[("name", &name)]));
        if was_selected {
            match self.store.selected_uid().map(str::to_string) {
                Some(next) => self.apply_profile(&next).await,
                None => {
                    if self.status.state.is_active() {
                        self.warn(crate::i18n::t("msg.no_profile_left"));
                        self.stop_core().await;
                    }
                }
            }
        }
    }

    fn push_profiles(&self) {
        self.send(Event::Profiles {
            items: self.store.items().to_vec(),
            selected: self.store.selected_uid().map(str::to_string),
        });
    }

    fn push_settings(&self) {
        self.send(Event::Settings(Box::new(self.settings.clone())));
    }

    // ----- proxies ----------------------------------------------------------

    async fn refresh_catalog(&mut self) {
        if !self.status.api_ready {
            return;
        }
        let Some(api) = self.api.clone() else {
            return;
        };
        match api.catalog().await {
            Ok(catalog) => self.send(Event::Catalog(Arc::new(catalog))),
            Err(err) => {
                tracing::warn!(error = %err, "cannot load proxies");
                self.mark_api_down(err.to_string());
            }
        }
    }

    fn mark_api_down(&mut self, error: String) {
        if self.status.api_ready {
            self.status.api_ready = false;
            self.status.error = Some(error.clone());
            self.push_status();
        }
        self.send(Event::Busy(None));
    }

    async fn select_node(&mut self, group: &str, node: &str) {
        let Some(api) = self.api.clone() else {
            self.warn(crate::i18n::t("msg.core_not_running"));
            return;
        };
        let work = self.work_tx.clone();
        let group = group.to_string();
        let node = node.to_string();
        tokio::spawn(async move {
            let result = api
                .select(&group, &node)
                .await
                .map_err(|err| format!("{err:#}"));
            let _ = work.send(Work::Selected {
                group,
                node,
                result,
            });
        });
    }

    async fn test_group(&mut self, group: String) {
        let Some(api) = self.api.clone() else {
            self.warn(crate::i18n::t("msg.core_not_running"));
            return;
        };
        let url = self.settings.test_url.clone();
        let timeout = self.settings.test_timeout_ms;
        let work = self.work_tx.clone();
        tokio::spawn(async move {
            let result = api
                .test_group(&group, &url, timeout)
                .await
                .map_err(|err| err.to_string());
            let _ = work.send(Work::DelayGroup { group, result });
        });
    }

    async fn test_node(&mut self, name: String, provider: Option<String>) {
        let Some(api) = self.api.clone() else {
            self.warn(crate::i18n::t("msg.core_not_running"));
            return;
        };
        let url = self.settings.test_url.clone();
        let timeout = self.settings.test_timeout_ms;
        let work = self.work_tx.clone();
        tokio::spawn(async move {
            let result = api
                .test_node(&name, provider.as_deref(), &url, timeout)
                .await
                .map_err(|err| err.to_string());
            let _ = work.send(Work::DelayNode { name, result });
        });
    }

    async fn set_mode(&mut self, mode: Mode) {
        let Some(api) = self.api.clone() else {
            let mut settings = self.settings.clone();
            settings.mode = mode;
            self.save_settings(settings).await;
            return;
        };
        match api.set_mode(mode).await {
            Ok(()) => {
                self.settings.mode = mode;
                let _ = self.settings.save(&self.paths.settings_file);
                self.push_settings();
                self.send(Event::Mode(mode));
                self.ok(crate::i18n::t_args(
                    "msg.mode_set",
                    &[("mode", mode.label())],
                ));
            }
            Err(err) => self.fail(crate::i18n::t("msg.mode_failed"), err),
        }
    }

    // ----- connections and traffic -----------------------------------------

    async fn refresh_connections(&mut self, push: bool) {
        if !self.status.api_ready {
            return;
        }
        let Some(api) = self.api.clone() else {
            return;
        };
        match api.connections().await {
            Ok(snapshot) => {
                let now = Instant::now();
                let elapsed = self
                    .last_sample_at
                    .map(|instant| now.duration_since(instant).as_secs_f64())
                    .unwrap_or(0.0);
                let (up, down) = if elapsed > 0.05 {
                    (
                        ((snapshot.upload_total.saturating_sub(self.last_totals.0)) as f64
                            / elapsed) as u64,
                        ((snapshot.download_total.saturating_sub(self.last_totals.1)) as f64
                            / elapsed) as u64,
                    )
                } else {
                    (0, 0)
                };
                self.last_totals = (snapshot.upload_total, snapshot.download_total);
                self.last_sample_at = Some(now);
                self.send(Event::Traffic(TrafficSample {
                    up,
                    down,
                    total_up: snapshot.upload_total,
                    total_down: snapshot.download_total,
                    connections: snapshot.connections.len(),
                    memory: snapshot.memory,
                }));
                if push {
                    self.send(Event::Connections(snapshot.connections.clone()));
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "cannot read connections");
                self.mark_api_down(err.to_string());
            }
        }
    }

    async fn close_connection(&mut self, id: &str) {
        let Some(api) = self.api.clone() else { return };
        match api.close_connection(id).await {
            Ok(()) => {
                self.ok(crate::i18n::t("msg.conn_closed"));
                self.refresh_connections(true).await;
            }
            Err(err) => self.fail(crate::i18n::t("msg.conn_close_failed"), err),
        }
    }

    async fn close_connections(&mut self, ids: Vec<String>) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let mut closed = 0usize;
        for id in ids {
            if api.close_connection(&id).await.is_ok() {
                closed += 1;
            }
        }
        if closed > 0 {
            self.info(crate::i18n::t_args(
                "msg.closed_group",
                &[("count", &closed.to_string())],
            ));
            self.refresh_connections(false).await;
        }
    }

    async fn refresh_rules(&mut self) {
        let Some(api) = self.api.clone() else {
            return;
        };
        match api.rules().await {
            Ok(rules) => {
                self.send(Event::Rules(rules));
            }
            Err(err) => {
                tracing::debug!(error = %err, "rules refresh failed");
            }
        }
    }

    fn export_logs(&mut self, body: &str) {
        if body.trim().is_empty() {
            self.warn(crate::i18n::t("msg.logs_export_empty"));
            return;
        }
        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let path = self.paths.root.join(format!("logs-export-{ts}.txt"));
        match crate::paths::write_atomic_private(&path, body) {
            Ok(()) => self.ok(crate::i18n::t_args(
                "msg.logs_exported",
                &[("path", &path.display().to_string())],
            )),
            Err(err) => self.fail(crate::i18n::t("msg.logs_export_failed"), err),
        }
    }

    async fn rotate_secret(&mut self) {
        self.settings.secret = crate::settings::new_secret();
        if let Err(err) = self.settings.save(&self.paths.settings_file) {
            self.fail(crate::i18n::t("msg.cannot_save_settings"), err);
            return;
        }
        self.push_settings();
        if self.rewrite_runtime_config().is_ok() && self.status.state.is_active() {
            self.stop_core().await;
            self.start_core().await;
        } else if let Some(api) = self.build_api() {
            self.api = Some(api);
        }
        self.ok(crate::i18n::t("msg.secret_rotated"));
    }

    async fn switch_endpoint(&mut self, name: Option<String>) {
        if let Some(ref target) = name
            && !self.settings.endpoints.iter().any(|ep| ep.name == *target)
        {
            self.warn(crate::i18n::t("msg.endpoint_not_found"));
            return;
        }
        self.settings.active_endpoint = name.clone();
        if let Err(err) = self.settings.save(&self.paths.settings_file) {
            self.fail(crate::i18n::t("msg.cannot_save_settings"), err);
            return;
        }
        self.push_settings();
        if let Some(api) = self.build_api() {
            self.api = Some(api.clone());
            self.hydrate(&api).await;
            self.refresh_rules().await;
        }
        let label = name.unwrap_or_else(|| crate::i18n::t("endpoint.local").to_string());
        self.ok(crate::i18n::t_args(
            "msg.endpoint_switched",
            &[("name", &label)],
        ));
    }

    async fn close_all_connections(&mut self) {
        let Some(api) = self.api.clone() else { return };
        match api.close_all_connections().await {
            Ok(()) => {
                self.ok(crate::i18n::t("msg.conns_closed"));
                self.send(Event::Connections(Vec::new()));
            }
            Err(err) => self.fail(crate::i18n::t("msg.conns_close_failed"), err),
        }
    }

    // ----- settings and system proxy ---------------------------------------

    async fn save_settings(&mut self, mut next: Settings) {
        next.normalize();
        let previous = self.settings.clone();
        if let Err(err) = next.save(&self.paths.settings_file) {
            self.fail(crate::i18n::t("msg.save_settings_failed"), err);
            return;
        }
        self.settings = next;
        self.push_settings();
        // The settings row for the proxy writes a mirror; honour the change the
        // same way `p` does so the two paths cannot diverge.
        if self.settings.system_proxy != previous.system_proxy {
            self.set_system_proxy(self.settings.system_proxy).await;
        }
        let api_changed = self.settings.api_host != previous.api_host
            || self.settings.api_port != previous.api_port
            || self.settings.secret != previous.secret;
        let core_changed = api_changed
            || self.settings.mixed_port != previous.mixed_port
            || self.settings.allow_lan != previous.allow_lan
            || self.settings.unified_delay != previous.unified_delay
            || self.settings.core_path != previous.core_path;
        if self.status.state.is_active() && core_changed {
            // The listener address, the ports and the secret are startup
            // arguments: a hot reload rewrites the YAML but cannot move them, so
            // a later reload must not be allowed to run with the new values.
            self.pending_restart = true;
            if api_changed {
                self.status.api_ready = false;
                self.status.error = Some("API settings changed".into());
                self.push_status();
            }
            self.warn(crate::i18n::t("msg.settings_saved_restart"));
        } else {
            self.ok(crate::i18n::t("msg.settings_saved"));
        }
        if !self.status.state.is_active()
            && api_changed
            && let Some(api) = self.build_api()
        {
            self.api = Some(api);
        }
    }

    /// Toggle TUN mode. The switch is persisted, written into the generated
    /// config (so the next start keeps it) and applied to the running core.
    async fn set_tun(&mut self, enabled: bool) {
        let core_pid = self.core.as_ref().map(|core| core.pid);
        if enabled && !crate::privilege::tun_allowed(core_pid) {
            self.error(crate::i18n::t_args(
                "msg.tun_privilege",
                &[("hint", crate::privilege::tun_hint())],
            ));
            return;
        }
        if self.status.api_ready
            && let Some(api) = self.api.clone()
        {
            match api.set_tun(enabled).await {
                Ok(()) => {
                    // mihomo may accept the patch and still fail to create the
                    // device; trust the reported state, not the status code.
                    let actual = api.tun_enabled().await.unwrap_or(enabled);
                    if actual != enabled {
                        self.fail(
                            crate::i18n::t("msg.tun_not_switched"),
                            crate::i18n::t("msg.tun_hint"),
                        );
                        return;
                    }
                }
                Err(err) => {
                    self.fail(crate::i18n::t("msg.tun_failed"), format!("{err:#}"));
                    return;
                }
            }
        }
        self.settings.tun = enabled;
        let _ = self.settings.save(&self.paths.settings_file);
        self.push_settings();
        if !hot_reload_allowed(self.pending_restart, self.status.state.is_active()) {
            // The file on disk still describes the running core; the next start
            // regenerates it from settings, TUN switch included.
            self.info(crate::i18n::t("msg.tun_saved"));
        } else if let Err(err) = self.rewrite_runtime_config() {
            tracing::warn!(error = %err, "cannot rewrite the runtime config after a TUN change");
        }
        if enabled {
            self.ok(crate::i18n::t("msg.tun_on"));
        } else {
            self.ok(crate::i18n::t("msg.tun_off"));
        }
    }

    /// Regenerate `runtime/config.yaml` from the selected profile and settings.
    fn rewrite_runtime_config(&mut self) -> Result<(), anyhow::Error> {
        let Some(profile) = self.store.selected().cloned() else {
            anyhow::bail!("no profile selected");
        };
        let body = self.store.body_of(&profile)?;
        runtime_config::write(&self.paths, &self.settings, &body, &profile.name)?;
        Ok(())
    }

    /// Fetch the egress IP for the home page, through the local core so the
    /// answer describes the current node.
    async fn refresh_ip(&mut self, force: bool) {
        const TTL: Duration = Duration::from_secs(300);
        if !self.settings.ip_lookup {
            if force {
                self.warn(crate::i18n::t("msg.ip_lookup_off"));
            }
            return;
        }
        if !force && self.last_ip.is_some_and(|at| at.elapsed() < TTL) {
            return;
        }
        if !self.status.api_ready {
            self.send(Event::Ip(Err("the core is not running".to_string())));
            return;
        }
        self.last_ip = Some(Instant::now());
        let url = self.settings.ip_lookup_url.clone();
        let proxy = format!("http://127.0.0.1:{}", self.settings.mixed_port);
        let work = self.work_tx.clone();
        tokio::spawn(async move {
            let result = crate::ipinfo::lookup(&url, Some(&proxy), Duration::from_secs(20))
                .await
                .map_err(|err| format!("{err:#}"));
            let _ = work.send(Work::Ip { result });
        });
    }

    async fn push_system_proxy(&mut self) {
        match crate::system_proxy::query(&self.paths).await {
            Ok(state) => self.send(Event::SystemProxy(state)),
            Err(err) => {
                tracing::warn!(error = %err, "cannot read the system proxy state");
                self.send(Event::SystemProxy(None));
            }
        }
    }

    async fn set_system_proxy(&mut self, enabled: bool) {
        let mut layer = "";
        let result = if enabled {
            crate::system_proxy::set_extra_bypass(&self.settings.proxy.bypass);
            crate::system_proxy::enable("127.0.0.1", self.settings.mixed_port, &self.paths)
                .await
                .map(|state| layer = state.layer_label())
        } else {
            crate::system_proxy::disable(&self.paths).await
        };
        match result {
            Ok(()) => {
                self.record_sysproxy_owned(enabled);
                if enabled {
                    self.ok(crate::i18n::t_args(
                        "msg.proxy_enabled",
                        &[
                            ("port", &self.settings.mixed_port.to_string()),
                            ("layer", layer),
                        ],
                    ));
                } else {
                    self.ok(crate::i18n::t("msg.proxy_disabled"));
                }
            }
            Err(err) => {
                let action = if enabled { "enable" } else { "disable" };
                self.fail(
                    crate::i18n::t_args("msg.proxy_failed", &[("action", action)]),
                    err,
                );
            }
        }
        self.push_system_proxy().await;
        self.push_autostart().await;
    }

    // ----- periodic work ----------------------------------------------------

    async fn on_tick(&mut self) {
        self.tick_count = self.tick_count.wrapping_add(1);
        self.guard_system_proxy().await;
        let adopted_died =
            self.core.is_none() && self.lock.as_ref().is_some_and(|lock| !lock.alive());
        if adopted_died {
            self.lock = None;
            CoreLock::remove(&self.paths.root);
            self.status = CoreStatus::stopped();
            self.last_ip = None;
            self.push_status();
            self.warn(crate::i18n::t("msg.adopted_exited"));
            self.send(Event::Traffic(TrafficSample::default()));
            return;
        }
        if let Some(code) = self.core.as_mut().and_then(|core| core.try_wait()) {
            self.core = None;
            self.lock = None;
            CoreLock::remove(&self.paths.root);
            let logs_tab = Tab::Logs.jump_key();
            let detail = match code.code() {
                Some(0) => format!("the core exited — press {logs_tab} to read its log"),
                Some(code) => {
                    format!("the core exited with code {code} — press {logs_tab} to read its log")
                }
                None => format!("the core was terminated — press {logs_tab} to read its log"),
            };
            self.status = CoreStatus::stopped();
            self.last_ip = None;
            self.push_status();
            self.error(detail.clone());
            self.log(LogLevel::Error, detail);
            self.last_sample_at = None;
            self.send(Event::Traffic(TrafficSample::default()));
            return;
        }
        if self.status.api_ready {
            self.refresh_connections(self.active_tab == Tab::Connections)
                .await;
            if self.active_tab == Tab::Proxies && self.tick_count % 3 == 0 {
                self.refresh_catalog().await;
            }
        } else if self.status.state.is_active() && self.tick_count % 2 == 0 {
            // Any single failed call marks the API down, so a core that was
            // still initialising (its REST port answers a moment before
            // /proxies does) would otherwise leave the lists dead for the rest
            // of the session.
            self.reprobe_api().await;
        }
    }

    /// Bring the API back after a transient failure while the core still runs.
    async fn reprobe_api(&mut self) {
        let Some(api) = self.api.clone() else {
            return;
        };
        if !api.probe().await {
            return;
        }
        tracing::info!("the core API is reachable again");
        self.status.api_ready = true;
        self.status.error = None;
        self.push_status();
        self.hydrate(&api).await;
        self.refresh_catalog().await;
    }

    async fn handle_work(&mut self, work: Work) {
        match work {
            Work::Fetch { target, result } => self.finish_fetch(target, result).await,
            Work::DelayNode { name, result } => match result {
                Ok(delay) => self.send(Event::NodeDelay { name, delay }),
                Err(err) => self.fail(crate::i18n::t("msg.test_failed"), err),
            },
            Work::DelayGroup { group, result } => match result {
                Ok(delays) => {
                    let failed = delays.iter().filter(|(_, delay)| *delay == 0).count();
                    self.send(Event::GroupDelay { group, delays });
                    self.ok(crate::i18n::t_args(
                        "msg.group_tested",
                        &[("failed", &failed.to_string())],
                    ));
                }
                Err(err) => self.fail(crate::i18n::t("msg.group_test_failed"), err),
            },
            Work::CoreStarted { result } => match result {
                Ok((core, version)) => {
                    let pid = core.pid;
                    let lock = CoreLock {
                        pid: core.pid,
                        started_at: core.started_at,
                        api: self
                            .api
                            .as_ref()
                            .map(|api| api.address())
                            .unwrap_or_default(),
                        secret: self.settings.effective_secret().to_string(),
                        started: Started::Detached,
                        config_sha: crate::ownership::config_sha(&self.paths.runtime_config),
                        sysproxy_owned: self.sysproxy_owned,
                    };
                    if let Err(err) = lock.save(&self.paths.root) {
                        tracing::warn!(error = %err, "cannot write the core lock");
                    }
                    self.lock = Some(lock);
                    self.core = Some(core);
                    // The new process started from the current settings, so
                    // there is nothing left for a restart to apply.
                    self.pending_restart = false;
                    self.status = CoreStatus {
                        state: CoreState::Running,
                        pid: Some(pid),
                        version: version.clone(),
                        api: self.api.as_ref().map(|api| api.address()),
                        api_ready: true,
                        error: None,
                        started_at: Some(Instant::now()),
                        rules: self.config_rules,
                    };
                    self.push_status();
                    self.send(Event::Busy(None));
                    let label = version.unwrap_or_else(|| "core".to_string());
                    self.ok(crate::i18n::t_args(
                        "msg.core_running",
                        &[("label", &label)],
                    ));
                    self.log(LogLevel::Info, format!("core ready (pid {pid:?})"));
                    // A freshly written config is by definition current.
                    self.send(Event::Runtime(crate::protocol::RuntimeState {
                        mode: self.settings.mode,
                        tun: self.settings.tun,
                        mixed_port: self.settings.mixed_port,
                        stale_config: false,
                    }));
                    self.refresh_catalog().await;
                    self.refresh_ip(false).await;
                }
                Err(err) => {
                    self.core = None;
                    self.status = CoreStatus {
                        state: CoreState::Error(err.clone()),
                        ..CoreStatus::stopped()
                    };
                    self.push_status();
                    self.send(Event::Busy(None));
                    self.error(crate::i18n::t_args(
                        "msg.core_start_failed",
                        &[("error", &err.to_string())],
                    ));
                }
            },
            Work::Ip { result } => match result {
                Ok(info) => {
                    tracing::info!(ip = %info.ip, country = %info.country_code, "egress ip");
                    self.send(Event::Ip(Ok(info)));
                }
                Err(err) => {
                    tracing::warn!(error = %err, "ip lookup failed");
                    self.send(Event::Ip(Err(err)));
                }
            },
            Work::Reloaded { result } => match result {
                Ok(()) => self.ok(crate::i18n::t("msg.config_reloaded")),
                Err(err) => {
                    if matches!(
                        runtime_config::rollback_runtime_config(&self.paths),
                        Ok(true)
                    ) {
                        self.warn(crate::i18n::t_args(
                            "msg.reload_rolled_back",
                            &[("error", &err.to_string())],
                        ));
                    } else {
                        self.warn(crate::i18n::t_args(
                            "msg.reload_failed",
                            &[("error", &err.to_string())],
                        ));
                    }
                }
            },
            Work::Selected {
                group,
                node,
                result,
            } => match result {
                Ok(()) => {
                    self.ok(crate::i18n::t_args(
                        "msg.selected_node",
                        &[("group", &group), ("node", &node)],
                    ));
                    self.log(LogLevel::Info, format!("selected {node} in {group}"));
                    self.refresh_catalog().await;
                }
                Err(err) => self.fail(
                    crate::i18n::t_args("msg.select_failed", &[("node", &node)]),
                    err,
                ),
            },
        }
    }

    async fn finish_fetch(&mut self, target: FetchTarget, result: Result<Fetch, String>) {
        if let FetchTarget::Existing { uid, .. } = &target {
            self.send(Event::ProfileBusy {
                uid: uid.clone(),
                busy: false,
            });
        }
        let fetch = match result {
            Ok(fetch) => fetch,
            Err(err) => {
                self.error(crate::i18n::t_args(
                    "msg.fetch_failed",
                    &[("target", &target.label().to_string()), ("error", &err)],
                ));
                self.log(
                    LogLevel::Error,
                    format!("subscription {} failed: {err}", target.label()),
                );
                return;
            }
        };
        match target {
            FetchTarget::New { url, name } => {
                let suggested = name
                    .or(fetch.suggested_name.clone())
                    .unwrap_or_else(|| subscription::fallback_name(&url));
                let had_selection = self.store.selected_uid().is_some();
                match self.store.create_remote(
                    suggested.clone(),
                    url,
                    &fetch.body,
                    fetch.traffic,
                    fetch.home,
                    fetch.interval_hours,
                ) {
                    Ok(_) => {
                        self.push_profiles();
                        self.ok(crate::i18n::t_args("msg.added", &[("name", &suggested)]));
                        if !had_selection
                            && let Some(uid) = self.store.selected_uid().map(str::to_string)
                        {
                            self.apply_profile(&uid).await;
                        }
                    }
                    Err(err) => self.fail(crate::i18n::t("msg.save_subscription_failed"), err),
                }
            }
            FetchTarget::Existing { uid, name } => {
                match self.store.update_remote(
                    &uid,
                    &fetch.body,
                    fetch.traffic,
                    fetch.home,
                    fetch.interval_hours,
                ) {
                    Ok(()) => {
                        self.push_profiles();
                        self.ok(crate::i18n::t_args(
                            "msg.updated",
                            &[("name", &name), ("suffix", &traffic_summary(fetch.traffic))],
                        ));
                        if self.store.selected_uid() == Some(uid.as_str()) {
                            self.regenerate_after_update(&uid).await;
                        }
                    }
                    Err(err) => self.fail(crate::i18n::t("msg.save_subscription_failed"), err),
                }
            }
        }
    }

    async fn regenerate_after_update(&mut self, uid: &str) {
        if !hot_reload_allowed(self.pending_restart, self.status.state.is_active()) {
            // The download itself is saved; only the generated config waits for
            // the restart that will apply the saved settings.
            self.warn(crate::i18n::t("msg.updated_restart"));
            return;
        }
        let Some(profile) = self.store.get(uid).cloned() else {
            return;
        };
        let Ok(body) = self.store.body_of(&profile) else {
            return;
        };
        if let Err(err) = runtime_config::write(&self.paths, &self.settings, &body, &profile.name) {
            self.fail(crate::i18n::t("msg.regenerate_failed"), err);
            return;
        }
        self.config_rules = std::fs::read_to_string(&self.paths.runtime_config)
            .map(|text| runtime_config::count_rules(&text))
            .unwrap_or(self.config_rules);
        if self.status.state.is_active() {
            self.status.rules = self.config_rules;
            self.push_status();
        }
        if self.status.api_ready {
            self.reload_core().await;
        }
    }

    // ----- helpers ----------------------------------------------------------

    fn send(&self, event: Event) {
        let _ = self.tx.send(event);
    }

    fn ok(&self, text: impl Into<String>) {
        self.send(Event::success(text));
    }

    fn info(&self, text: impl Into<String>) {
        self.send(Event::info(text));
    }

    fn warn(&self, text: impl Into<String>) {
        self.send(Event::warn(text));
    }

    fn error(&self, text: impl Into<String>) {
        self.send(Event::error(text));
    }

    fn fail(&self, context: impl std::fmt::Display, err: impl std::fmt::Display) {
        let text = format!("{context}: {err}");
        self.send(Event::error(text.clone()));
        self.log(LogLevel::Error, text);
    }

    fn fail_status(&mut self, message: String) {
        self.status = CoreStatus {
            state: CoreState::Error(message),
            ..CoreStatus::stopped()
        };
        self.push_status();
    }

    fn log(&self, level: LogLevel, text: impl Into<String>) {
        let text = text.into();
        match level {
            LogLevel::Error => tracing::error!("{text}"),
            LogLevel::Warning => tracing::warn!("{text}"),
            LogLevel::Debug => tracing::debug!("{text}"),
            LogLevel::Info => tracing::info!("{text}"),
        }
        self.send(Event::Log(LogLine::app(level, text)));
    }

    fn push_status(&self) {
        self.send(Event::Core(self.status.clone()));
    }
}

fn traffic_summary(traffic: Traffic) -> String {
    if traffic.total == 0 {
        return String::new();
    }
    format!(
        " ({} / {})",
        crate::model::humanize_bytes(traffic.used()),
        crate::model::humanize_bytes(traffic.total)
    )
}

pub fn load_store(paths: &Paths) -> Result<ProfileStore> {
    ProfileStore::load(paths).with_context(|| format!("cannot load {}", paths.index_file.display()))
}

/// Whether a running core may still be reloaded from the file on disk.
///
/// A pending restart means a saved setting changed something a hot reload
/// cannot move: the REST listener, the inbound ports or the secret are startup
/// arguments of the core process. Reloading anyway would let the file describe a
/// configuration the process is not running.
fn hot_reload_allowed(pending_restart: bool, core_active: bool) -> bool {
    !pending_restart || !core_active
}

/// Whether a `host:port` proxy endpoint is this application's mixed inbound.
///
/// Only loopback counts. A proxy pointed at `10.0.0.4:7890` belongs to somebody
/// else even when the port coincides with ours, and turning it off would be an
/// uninvited change to the user's machine.
fn is_our_inbound(server: &str, port: u16) -> bool {
    let Some((host, raw_port)) = server.trim().rsplit_once(':') else {
        return false;
    };
    if raw_port.trim().parse::<u16>().ok() != Some(port) {
        return false;
    }
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("127.0.0.1")
        || host.eq_ignore_ascii_case("localhost")
        || host == "::1"
}

/// Probe an already running core (used by `doctor`).
pub async fn probe_api(settings: &Settings) -> Option<VersionInfo> {
    let api = Api::new(
        &settings.api_host,
        settings.api_port,
        &settings.secret,
        settings.api_timeout(),
    )
    .ok()?;
    api.version().await.ok()
}

#[cfg(test)]
mod tests {
    use super::{has_core, hot_reload_allowed, is_our_inbound};

    #[test]
    fn an_adopted_core_still_counts_as_running() {
        assert!(has_core(false, true), "adopted: no child, but a record");
        assert!(has_core(true, false), "spawned in this session");
        assert!(has_core(true, true));
        assert!(!has_core(false, false), "nothing to leave running");
    }

    #[test]
    fn a_pending_restart_blocks_a_hot_reload_only_while_the_core_runs() {
        assert!(hot_reload_allowed(false, true), "nothing pending");
        assert!(
            !hot_reload_allowed(true, true),
            "settings wait for a restart"
        );
        assert!(
            hot_reload_allowed(true, false),
            "a stopped core picks the settings up on start"
        );
        assert!(hot_reload_allowed(false, false));
    }

    #[test]
    fn only_our_own_loopback_inbound_is_recognised() {
        for server in [
            "127.0.0.1:7890",
            "localhost:7890",
            "LOCALHOST:7890",
            "[::1]:7890",
            " 127.0.0.1:7890 ",
        ] {
            assert!(is_our_inbound(server, 7890), "{server}");
        }
        for server in [
            // Another port on loopback: not the inbound we are closing.
            "127.0.0.1:7891",
            // Another machine, even with the same port.
            "10.0.0.4:7890",
            "example.com:7890",
            // Nothing to compare.
            "127.0.0.1",
            "",
            "127.0.0.1:",
            "127.0.0.1:http",
        ] {
            assert!(!is_our_inbound(server, 7890), "{server}");
        }
    }
}
