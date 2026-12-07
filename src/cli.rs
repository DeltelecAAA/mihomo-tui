//! Argument parsing and the order things happen at startup.
//!
//! This lives in the library because there are two entry points:
//!
//! * `mihomo-tui` — the console binary the user runs;
//! * `mihomo-tui-daemon` — the same program built as a *GUI-subsystem* binary,
//!   so Task Scheduler can start it at login without flashing a console window.
//!
//! Both parse the same command line and run this code; only the reported
//! process name and the console attachment differ.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tokio::sync::mpsc;

use crate::app::App;
use crate::controller::{self, Controller};
use crate::paths::Paths;
use crate::protocol::{Command, Event};
use crate::settings::Settings;
use crate::{doctor, logging, tui, ui};

#[derive(Debug, Parser)]
#[command(
    name = "mihomo-tui",
    version,
    about = "A Clash-like TUI for the mihomo core: subscriptions, proxy control and node selection",
    after_help = "Without a subcommand the interactive interface starts.\n\
                  Settings, subscriptions and the generated config live in the config directory."
)]
struct Cli {
    /// Directory holding settings, subscriptions and the runtime config
    #[arg(long, global = true, value_name = "DIR")]
    config_dir: Option<PathBuf>,

    /// Use ASCII instead of box-drawing characters and braille spinners
    #[arg(long, global = true)]
    ascii: bool,

    /// Disable colours (this also happens automatically with NO_COLOR or TERM=dumb)
    #[arg(long, global = true)]
    no_color: bool,

    /// Interface language: en, zh-CN or ja (overrides the saved setting)
    #[arg(long, global = true, value_name = "TAG")]
    lang: Option<String>,

    /// Turn on mouse reporting for this run (same as the `mouse` setting)
    #[arg(long, global = true)]
    mouse: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Check the core, the settings, the subscriptions and the system proxy
    Doctor,
    /// Print the config directory in use
    Path,
    /// Print the version of the application and of the mihomo core
    Version,
    /// Run headless: start the core, write the lock and supervise it.
    ///
    /// This is what an autostart unit or a scheduled task runs. The interface
    /// adopts the core it leaves behind, so both never fight over it.
    Daemon,
}

/// Entry point of the console binary.
pub async fn run() -> Result<()> {
    let cli = Cli::parse();
    start(cli).await
}

/// Entry point of the windowless binary.
///
/// Identical to [`run`] with two differences: it borrows the parent terminal when
/// there is one (a GUI-subsystem process starts with no console at all, so a
/// manual `mihomo-tui-daemon doctor` would otherwise print into the void), and a
/// missing subcommand means `daemon` rather than the interface — there is no
/// terminal to draw an interface on.
pub async fn run_daemon_binary() -> Result<()> {
    attach_console();
    let mut cli = Cli::parse();
    if cli.command.is_none() {
        cli.command = Some(Commands::Daemon);
    }
    start(cli).await
}

#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // Fails harmlessly when there is no parent console (Task Scheduler).
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_console() {}

async fn start(cli: Cli) -> Result<()> {
    let paths = Paths::resolve(cli.config_dir.as_deref())?;

    // Subcommands that do not need a runtime directory must stay side-effect free.
    if matches!(cli.command, Some(Commands::Path)) {
        println!("{}", paths.root.display());
        return Ok(());
    }
    paths.ensure_dirs()?;
    let mut settings = Settings::load(&paths)?;
    // Pick the interface language before anything is drawn: the flag wins, then
    // the saved choice, then the environment. An explicit `--lang` is also
    // written back so the next run keeps what this one showed.
    if cli.mouse {
        // Per-run only: the setting is what the next launch reads.
        settings.mouse = true;
    }
    let language = crate::i18n::resolve(cli.lang.as_deref(), Some(settings.language.as_str()));
    crate::i18n::set_lang(language);
    if cli.lang.is_some() && settings.language != language {
        settings.language = language.to_string();
        if let Err(err) = settings.save(&paths.settings_file) {
            tracing::warn!(error = %err, "cannot save the chosen language");
        }
    }

    match cli.command {
        Some(Commands::Doctor) => {
            let code = doctor::run(&paths, &settings).await?;
            std::process::exit(code);
        }
        Some(Commands::Version) => {
            println!("mihomo-tui {}", env!("CARGO_PKG_VERSION"));
            match settings.resolve_core(&paths) {
                Some(binary) => match crate::core_process::version(&binary).await {
                    Ok(version) => println!("core        {version} ({})", binary.display()),
                    Err(err) => println!("core        unknown ({err})"),
                },
                None => println!("core        not found"),
            }
            return Ok(());
        }
        Some(Commands::Daemon) | Some(Commands::Path) | None => {}
    }

    let _log_guard = logging::init(&paths.app_log)?;
    if let Err(err) = logging::prune(&paths.app_log, settings.log_retention_days) {
        tracing::warn!(error = %err, "cannot prune the app log");
    }
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        root = %paths.root.display(),
        "starting mihomo-tui"
    );

    if matches!(cli.command, Some(Commands::Daemon)) {
        // Foreground supervisor: the init system owns restarts, we own the core.
        let code = crate::daemon::run(paths.clone(), settings.clone()).await?;
        std::process::exit(code);
    }

    let store = controller::load_store(&paths).context("cannot read the subscription index")?;

    let start_tab = crate::protocol::Tab::ALL
        .iter()
        .copied()
        .find(|tab| tab.title().eq_ignore_ascii_case(settings.start_tab.trim()))
        .unwrap_or(crate::protocol::Tab::Home);
    let mut app = App::new(
        settings.clone(),
        store.items().to_vec(),
        store.selected_uid().map(str::to_string),
        !cli.ascii,
        !cli.no_color && ui::theme::color_enabled(),
    );
    app.tab = start_tab;
    app.set_data_root(paths.root.display().to_string());
    app.set_profiles_dir(paths.profiles.display().to_string());
    app.set_app_log(paths.app_log.display().to_string());

    let (command_tx, command_rx) = mpsc::unbounded_channel::<Command>();
    let (event_tx, event_rx) = mpsc::unbounded_channel::<Event>();
    let (work_tx, work_rx) = mpsc::unbounded_channel();

    let controller = Controller::new(
        paths.clone(),
        settings.clone(),
        store,
        event_tx.clone(),
        work_tx,
    );
    let controller_task = tokio::spawn(controller.run(command_rx, work_rx));

    let result = tui::run(app, command_tx.clone(), event_rx, event_tx).await;

    if result.is_err() {
        // The interface failed; still let the controller shut down and stop the
        // core instead of leaving an untracked process behind.
        let _ = command_tx.send(Command::Quit {
            stop_core: settings.stop_core_on_exit,
        });
    }
    drop(command_tx);

    let left_core = match tokio::time::timeout(Duration::from_secs(15), controller_task).await {
        Ok(Ok(left)) => left,
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "the controller task failed");
            false
        }
        Err(_) => {
            tracing::warn!("the controller did not shut down in time");
            false
        }
    };

    if left_core {
        use std::io::Write as _;
        let pid = crate::ownership::CoreLock::load(&paths.root)
            .map(|lock| format!(", pid {}", lock.pid))
            .unwrap_or_default();
        let _ = writeln!(
            std::io::stdout(),
            "mihomo-tui exited; the mihomo core is still running{pid} (API {})",
            settings.api_base()
        );
        let _ = std::io::stdout().flush();
        // Exit without tearing down the runtime: the point of this mode is to
        // leave the core process alive.
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }

    result
}
