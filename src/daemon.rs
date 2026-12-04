//! `mihomo-tui daemon`: bring the core up without an interface and watch it.
//!
//! Autostart cannot launch the TUI — there is no terminal — so something has to
//! start the core at login. Running `mihomo` directly would work, but the core
//! config is generated from `settings.yaml` plus the selected subscription, so a
//! static unit would drift. This subcommand is that missing half: it reuses
//! `runtime_config`, `core_process` and `CoreLock`, and then only supervises.
//!
//! It is deliberately a *foreground* process: the init system (systemd, launchd,
//! Task Scheduler) owns supervision and restart policy. It writes the same lock
//! the TUI reads, so opening the interface afterwards adopts this core instead of
//! starting a second one.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::controller;
use crate::core_process::{self, CoreProcess};
use crate::ownership::{self, CoreLock, Started};
use crate::paths::Paths;
use crate::profile::Profile;
use crate::runtime_config;
use crate::settings::Settings;
use crate::subscription;

/// Clean shutdown (signal handled, core stopped).
pub const EXIT_OK: i32 = 0;
/// The core failed to start or exited on its own.
pub const EXIT_CORE: i32 = 1;
/// The configuration is unusable (no profile, bad YAML, port taken). A
/// supervisor should *not* retry this one — `RestartPreventExitStatus=78` on
/// systemd, `exit code 78` in the docs.
pub const EXIT_CONFIG: i32 = 78;

/// How long the core gets to answer on the API before we call it failed.
const READY_TIMEOUT: Duration = Duration::from_secs(20);
/// Poll interval for the supervised child.
const POLL: Duration = Duration::from_millis(500);
/// How often a due subscription is looked for. Each profile decides when it is
/// actually due, so this is only the resolution of the check.
const REFRESH_EVERY: Duration = Duration::from_secs(600);

/// Start the core and supervise it until a signal arrives or it exits.
pub async fn run(paths: Paths, settings: Settings) -> Result<i32> {
    // A core is already up (a previous daemon, or the TUI): leave it alone.
    if let Some(lock) = CoreLock::load(&paths.root)
        && lock.alive()
    {
        tracing::info!(pid = lock.pid, "the core is already running; nothing to do");
        return Ok(EXIT_OK);
    }

    let store = controller::load_store(&paths).context("cannot read the subscription index")?;
    let Some(profile) = store.selected().cloned() else {
        tracing::error!("no subscription is selected; nothing to start");
        return Ok(EXIT_CONFIG);
    };
    let body = store
        .body_of(&profile)
        .context("cannot read the selected subscription")?;
    if let Err(err) = runtime_config::write(&paths, &settings, &body, &profile.name) {
        tracing::error!(error = %err, "cannot generate the runtime config");
        return Ok(EXIT_CONFIG);
    }

    let Some(binary) = settings.resolve_core(&paths) else {
        tracing::error!(
            "core binary not found: put it in {}, set `core path`, or add it to PATH",
            paths.root.join("bin").display()
        );
        return Ok(EXIT_CONFIG);
    };

    if !crate::ports::is_free(settings.mixed_port)
        && !crate::ports::wait_free(settings.mixed_port, Duration::from_secs(4)).await
    {
        tracing::error!(
            port = settings.mixed_port,
            "the mixed port is already in use"
        );
        return Ok(EXIT_CONFIG);
    }
    if !crate::ports::is_free(settings.api_port) {
        tracing::error!(port = settings.api_port, "the api port is already in use");
        return Ok(EXIT_CONFIG);
    }

    // Geo databases the config references but does not have. mihomo would fetch
    // them from GitHub itself, which fails on exactly the networks this app is
    // for.
    let config_text = std::fs::read_to_string(&paths.runtime_config).unwrap_or_default();
    if let Ok(needed) = crate::geodata::analyze(&config_text) {
        let missing = crate::geodata::missing(&paths.runtime, &needed);
        if !missing.is_empty() {
            tracing::info!(files = ?missing, "downloading geo data");
            for outcome in
                crate::geodata::ensure(&paths.runtime, &missing, Duration::from_secs(120)).await
            {
                match outcome.result {
                    Ok(bytes) => tracing::info!(file = outcome.file, bytes, "geo data ready"),
                    Err(err) => {
                        tracing::warn!(file = outcome.file, error = %err, "geo download failed")
                    }
                }
            }
        }
    }

    let api = crate::api::Api::new(
        &settings.api_host,
        settings.api_port,
        &settings.secret,
        settings.api_timeout(),
    )
    .context("invalid API settings")?;

    tracing::info!(binary = %binary.display(), pid = std::process::id(), "starting the core");
    let mut core = match CoreProcess::spawn(&binary, &paths.runtime, &paths.core_log) {
        Ok(core) => core,
        Err(err) => {
            tracing::error!(error = %err, "cannot spawn the core");
            return Ok(EXIT_CONFIG);
        }
    };

    // Windows Task Scheduler stops a task with `TerminateProcess`, which leaves
    // children untouched. A job object ties the core to this process instead:
    // however we die, the core dies with us rather than holding the port.
    #[cfg(windows)]
    let _job = match crate::win_job::CoreJob::new() {
        Ok(job) => match job.assign(core.raw_handle()) {
            Ok(()) => Some(job),
            Err(err) => {
                tracing::warn!(error = %err, "cannot guard the core; it may outlive this daemon");
                None
            }
        },
        Err(err) => {
            tracing::warn!(error = %err, "cannot create a job object; the core may outlive this daemon");
            None
        }
    };

    if let Err(err) = core_process::wait_ready(&api, &mut core, READY_TIMEOUT).await {
        tracing::error!(error = %err, "the core did not become ready");
        let _ = core.stop().await;
        return Ok(EXIT_CONFIG);
    }

    let lock = CoreLock {
        pid: core.pid,
        started_at: core.started_at,
        api: api.address(),
        secret: settings.secret.clone(),
        started: Started::Detached,
        config_sha: ownership::config_sha(&paths.runtime_config),
        // The daemon never touches the system proxy: a headless process has no
        // business changing a setting the desktop session owns.
        sysproxy_owned: false,
    };
    // The lock is what lets a later TUI session adopt this core instead of
    // starting a second one.
    if let Err(err) = lock.save(&paths.root) {
        tracing::warn!(error = %err, "cannot write the core lock");
    }
    tracing::info!(pid = lock.pid, "core running; supervising until stopped");

    let code = supervise(&paths, &settings, &api, &mut core).await;
    tracing::info!(code, "daemon exiting");
    Ok(code)
}

/// Wait for a stop signal, for the core to die, or for a subscription to be due.
async fn supervise(
    paths: &Paths,
    settings: &Settings,
    api: &crate::api::Api,
    core: &mut CoreProcess,
) -> i32 {
    #[cfg(unix)]
    let mut term = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(signal) => Some(signal),
        Err(err) => {
            tracing::warn!(error = %err, "cannot listen for SIGTERM");
            None
        }
    };
    let mut refresh = tokio::time::interval(REFRESH_EVERY);
    refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first tick completes at once; the config was just generated from a
    // fresh subscription, so there is nothing to refresh yet.
    refresh.tick().await;

    let started = Instant::now();
    loop {
        #[cfg(unix)]
        if let Some(term) = term.as_mut() {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => return shutdown(paths, core, "SIGINT").await,
                _ = term.recv() => return shutdown(paths, core, "SIGTERM").await,
                _ = refresh.tick() => refresh_due_profiles(paths, settings, api).await,
                _ = tokio::time::sleep(POLL) => {}
            }
        } else {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => return shutdown(paths, core, "SIGINT").await,
                _ = refresh.tick() => refresh_due_profiles(paths, settings, api).await,
                _ = tokio::time::sleep(POLL) => {}
            }
        }
        #[cfg(not(unix))]
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return shutdown(paths, core, "Ctrl+C").await,
            _ = refresh.tick() => refresh_due_profiles(paths, settings, api).await,
            _ = tokio::time::sleep(POLL) => {}
        }

        if let Some(status) = core.try_wait() {
            CoreLock::remove(&paths.root);
            let seconds = started.elapsed().as_secs();
            tracing::error!(?status, seconds, "the core exited on its own");
            return EXIT_CORE;
        }
    }
}

/// Refresh the subscriptions whose declared interval has elapsed.
///
/// This is the half of auto-update that matters on a headless machine: the daemon
/// is the only process running there, so without it a subscription would only
/// ever be refreshed while someone had the interface open.
async fn refresh_due_profiles(paths: &Paths, settings: &Settings, api: &crate::api::Api) {
    let mut store = match controller::load_store(paths) {
        Ok(store) => store,
        Err(err) => {
            tracing::warn!(error = %err, "cannot read the subscription index");
            return;
        }
    };
    let now = crate::model::unix_now();
    let due: Vec<Profile> = store
        .items()
        .iter()
        .filter(|profile| profile.is_due(now))
        .cloned()
        .collect();
    if due.is_empty() {
        return;
    }
    let user_agent = settings.subscription_ua.clone();
    let proxy = subscription::core_proxy_url(settings);
    let mut reload = false;
    for profile in due {
        let Some(url) = subscription::refresh_url(&profile).map(str::to_string) else {
            continue;
        };
        let fetched = subscription::fetch(
            &url,
            &user_agent,
            proxy.as_deref(),
            controller::FETCH_TIMEOUT,
        )
        .await;
        let fetch = match fetched {
            Ok(fetch) => fetch,
            Err(err) => {
                // Nothing is shown to a user here: the log is the notification.
                tracing::warn!(name = %profile.name, error = %err, "subscription refresh failed");
                continue;
            }
        };
        match store.update_remote(
            &profile.uid,
            &fetch.body,
            fetch.traffic,
            fetch.home,
            fetch.interval_hours,
        ) {
            Ok(()) => {
                tracing::info!(name = %profile.name, "subscription refreshed");
                reload |= store.selected_uid() == Some(profile.uid.as_str());
            }
            Err(err) => {
                tracing::warn!(name = %profile.name, error = %err, "cannot save the refreshed subscription");
            }
        }
    }
    if !reload {
        return;
    }
    let Some(profile) = store.selected().cloned() else {
        return;
    };
    let body = match store.body_of(&profile) {
        Ok(body) => body,
        Err(err) => {
            tracing::warn!(error = %err, "cannot read the refreshed subscription");
            return;
        }
    };
    if let Err(err) = runtime_config::write(paths, settings, &body, &profile.name) {
        tracing::error!(error = %err, "cannot regenerate the runtime config");
        return;
    }
    match api.reload(&paths.runtime_config).await {
        Ok(()) => tracing::info!("the core reloaded the refreshed config"),
        Err(err) => tracing::warn!(error = %err, "cannot reload the core"),
    }
}

/// Stop the core on request and clear the lock.
async fn shutdown(paths: &Paths, core: &mut CoreProcess, reason: &str) -> i32 {
    tracing::info!(reason, "stopping the core");
    let stopped = core.stop().await;
    CoreLock::remove(&paths.root);
    match stopped {
        Ok(()) => EXIT_OK,
        Err(err) => {
            tracing::error!(error = %err, "cannot stop the core cleanly");
            EXIT_CORE
        }
    }
}

/// Settings-level checks before anything is spawned, for `doctor` and tests.
pub fn preflight(paths: &Paths, settings: &Settings) -> Result<()> {
    if settings.resolve_core(paths).is_none() {
        bail!("core binary not found");
    }
    if controller::load_store(paths)?.selected().is_none() {
        bail!("no subscription selected");
    }
    Ok(())
}

/// Which state a supervisor would see right now. Used by the settings row.
pub fn status(paths: &Paths, settings: &Settings) -> DaemonStatus {
    if let Some(lock) = CoreLock::load(&paths.root)
        && lock.alive()
    {
        return DaemonStatus::Running(lock.pid);
    }
    match preflight(paths, settings) {
        Ok(()) => DaemonStatus::Ready,
        Err(err) => DaemonStatus::Blocked(err.to_string()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonStatus {
    /// Nothing is running, but a `daemon` would start cleanly.
    Ready,
    Running(u32),
    /// A daemon would refuse to start, with the reason.
    Blocked(String),
}

impl DaemonStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Ready => "ready".to_string(),
            Self::Running(pid) => format!("running · pid {pid}"),
            Self::Blocked(reason) => format!("blocked · {reason}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_are_distinct_and_match_the_documentation() {
        assert_eq!(EXIT_OK, 0);
        assert_eq!(EXIT_CORE, 1);
        // 78 is EX_CONFIG; systemd's RestartPreventExitStatus relies on it.
        assert_eq!(EXIT_CONFIG, 78);
    }

    #[test]
    fn status_labels_are_short_enough_for_a_settings_row() {
        assert_eq!(DaemonStatus::Ready.label(), "ready");
        assert_eq!(DaemonStatus::Running(4242).label(), "running · pid 4242");
        assert!(
            DaemonStatus::Blocked("core binary not found".into())
                .label()
                .starts_with("blocked · ")
        );
    }
}
