//! Terminal lifecycle and the event loop.
//!
//! The loop owns the terminal, forwards key events into [`App::update`], and
//! sends the resulting [`Command`]s to the controller. It never performs I/O on
//! its own beyond drawing, so a slow network call cannot stall the interface.

use std::io::IsTerminal;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event as CrosstermEvent, KeyEventKind, MouseButton, MouseEventKind,
};
use ratatui::crossterm::execute;
use tokio::sync::mpsc;

use crate::app::App;
use crate::protocol::{Command, Event, MouseAction, MouseEvent, Tab};

/// Redraw cadence for state that changes on its own (spinner, expiry).
const TICK: Duration = Duration::from_millis(200);
/// Two left presses on the same cell closer together than this count as one
/// double-click. crossterm reports presses, not gestures, so the decision is ours.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// Mouse reporting, switched on and off while running.
///
/// It is not free: with reporting on, the terminal stops handling text selection
/// and scrollback itself. So it follows the setting instead of being always on,
/// and turning it off puts the terminal back the way it was.
#[derive(Default)]
struct MouseMode {
    enabled: bool,
}

impl MouseMode {
    fn set(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        let _ = if enabled {
            execute!(std::io::stdout(), EnableMouseCapture)
        } else {
            execute!(std::io::stdout(), DisableMouseCapture)
        };
    }
}

impl Drop for MouseMode {
    fn drop(&mut self) {
        if self.enabled {
            let _ = execute!(std::io::stdout(), DisableMouseCapture);
        }
    }
}

/// Extra redraws while a notification is moving. Only the frame is redrawn:
/// state still advances on [`TICK`], so the spinner and the timeouts keep their
/// own rhythm.
const ANIM_TICK: Duration = Duration::from_millis(40);

pub async fn run(
    mut app: App,
    commands: mpsc::UnboundedSender<Command>,
    mut events: mpsc::UnboundedReceiver<Event>,
    event_tx: mpsc::UnboundedSender<Event>,
) -> Result<()> {
    if !std::io::stdout().is_terminal() {
        bail!(
            "stdout is not a terminal: the TUI cannot run here. \
             Use `mihomo-tui doctor` for a non-interactive check"
        );
    }

    let _console = ConsoleMode::enter();
    let mut terminal = ratatui::init();
    // Ask the terminal to bracket pastes: without this a pasted URL arrives as
    // individual key presses and the trailing newline submits the dialog.
    // `ratatui::restore()` does not undo this, so it is undone by hand below and
    // by the panic hook.
    let _paste = BracketedPaste::enable();
    install_key_reader(event_tx);
    let result = event_loop(&mut terminal, &mut app, &commands, &mut events).await;
    drop(_paste);
    // Leave the alternate screen before printing anything.
    ratatui::restore();
    result
}

async fn event_loop(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    commands: &mpsc::UnboundedSender<Command>,
    events: &mut mpsc::UnboundedReceiver<Event>,
) -> Result<()> {
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut frames = tokio::time::interval(ANIM_TICK);
    frames.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut dirty = true;
    let mut last_area = terminal.size().ok();
    let mut screen = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::default());
    // Nothing has been drawn yet, so there is no frame to read the size back
    // from: tell the state machine where it is about to be drawn.
    if let Some(size) = last_area {
        apply(
            &screen,
            app,
            commands,
            Event::Resize {
                width: size.width,
                height: size.height,
            },
        );
    }
    // Registered once, outside the loop, so `select!` re-polls the same signal
    // listeners instead of installing new ones on every event.
    let stop = wait_for_stop();
    tokio::pin!(stop);

    let mut mouse = MouseMode::default();
    loop {
        // The setting can change while the interface runs, so the terminal mode
        // follows it rather than being decided once at startup.
        mouse.set(app.settings.mouse);
        if dirty {
            terminal
                .draw(|frame| {
                    app.draw(frame);
                    screen = frame.buffer_mut().clone();
                })
                .context("cannot draw the interface")?;
            dirty = false;
        }
        // A notification only needs the fast cadence while it is moving; the
        // rest of its lifetime falls back to one redraw per logic tick.
        let moving = app
            .toast
            .as_ref()
            .is_some_and(|toast| toast.motion(std::time::Instant::now()).animating());
        tokio::select! {
            maybe = events.recv() => {
                let Some(first) = maybe else {
                    // The controller went away; nothing left to drive the UI.
                    break;
                };
                // A burst (a paste, a reattached core replaying its log) is one
                // frame, not one frame per event.
                let mut batch = vec![first];
                while let Ok(next) = events.try_recv() {
                    batch.push(next);
                }
                let mut redraw = false;
                for event in batch {
                    if needs_frame(&event, app.tab) {
                        redraw = true;
                    }
                    apply(&screen, app, commands, event);
                }
                dirty |= redraw;
            }
            _ = ticker.tick() => {
                let had_toast = app.toast.is_some();
                apply(&screen, app, commands, Event::Tick);
                // Some terminals resize without delivering an event (a window
                // resize on Windows, a tmux pane drag). Polling the size is
                // cheap and keeps the layout honest.
                let size = terminal.size().ok();
                if size != last_area {
                    last_area = size;
                    if let Some(size) = size {
                        apply(
                            &screen,
                            app,
                            commands,
                            Event::Resize {
                                width: size.width,
                                height: size.height,
                            },
                        );
                    }
                    dirty = true;
                }
                // Redraw once more when a toast expires, so its popup does not
                // linger in the terminal until the next unrelated event.
                if app.needs_animation() || had_toast || app.toast.is_some() {
                    dirty = true;
                }
            }
            // Animation frames redraw only; they never advance app state.
            _ = frames.tick(), if moving => dirty = true,
            // A supervisor or a closed terminal asked us to go away. Leaving
            // without this branch would keep raw mode and the alternate screen
            // in place, because a signal kills the process instead of unwinding.
            _ = &mut stop => {
                tracing::info!("stop signal received; shutting down");
                let _ = commands.send(Command::Quit {
                    stop_core: app.settings.stop_core_on_exit,
                });
                app.should_quit = true;
                break;
            }
        }
        if app.should_quit {
            break;
        }
    }
    Ok(())
}

/// Feed one event into the state machine and forward the commands it produced.
fn apply(
    screen: &ratatui::buffer::Buffer,
    app: &mut App,
    commands: &mpsc::UnboundedSender<Command>,
    event: Event,
) {
    for command in app.update(event) {
        match command {
            Command::CopyText(text) => {
                if !text.is_empty() {
                    crate::clipboard::copy_to_clipboard(&text);
                    app.notify_copied(&text);
                }
            }
            Command::CopySelection { start, end } => {
                let text = crate::ui::extract_selection(screen, start, end);
                if !text.is_empty() {
                    crate::clipboard::copy_to_clipboard(&text);
                    app.notify_copied(&text);
                }
            }
            other => {
                let _ = commands.send(other);
            }
        }
    }
}

/// Whether an event can change what is visible on `tab`.
///
/// The controller reports traffic once a second and forwards every line the core
/// logs. Neither is on screen outside its own page, and repainting the whole
/// frame for them costs battery, bandwidth over ssh and a pointless full redraw.
fn needs_frame(event: &Event, tab: Tab) -> bool {
    match event {
        Event::Traffic(_) => tab == Tab::Home,
        Event::Connections(_) => tab == Tab::Connections,
        Event::Rules(_) => tab == Tab::Rules,
        Event::Catalog(_) => matches!(tab, Tab::Home | Tab::Proxies),
        Event::Log(_) => tab == Tab::Logs,
        _ => true,
    }
}

/// Resolves when the operating system asks the process to stop.
///
/// `Ctrl+C` is a key event in raw mode and never reaches this; the signals that
/// do arrive are the ones a supervisor sends (`SIGTERM`) or a terminal sends
/// when its window closes (`SIGHUP`). Windows has no equivalent here: closing
/// the console is handled by the operating system.
#[cfg(unix)]
async fn wait_for_stop() {
    use tokio::signal::unix::{SignalKind, signal};

    let mut term = match signal(SignalKind::terminate()) {
        Ok(signal) => signal,
        Err(err) => {
            tracing::warn!(error = %err, "cannot listen for SIGTERM");
            std::future::pending::<()>().await;
            return;
        }
    };
    match signal(SignalKind::hangup()) {
        Ok(mut hup) => {
            tokio::select! {
                _ = term.recv() => {}
                _ = hup.recv() => {}
            }
        }
        Err(err) => {
            tracing::warn!(error = %err, "cannot listen for SIGHUP");
            term.recv().await;
        }
    }
}

#[cfg(not(unix))]
async fn wait_for_stop() {
    std::future::pending::<()>().await;
}

/// A thread that reads terminal events and forwards them as [`Event`]s.
/// It exits when the receiving side is gone.
fn install_key_reader(tx: mpsc::UnboundedSender<Event>) {
    std::thread::spawn(move || {
        // Only left presses and the wheel are reported; the rest is noise.
        let mut last_click: Option<(u16, u16, Instant)> = None;
        loop {
            match event::poll(Duration::from_millis(250)) {
                Ok(true) => match event::read() {
                    Ok(CrosstermEvent::Key(key)) => {
                        // Windows reports both press and release; ignore releases.
                        if key.kind == KeyEventKind::Release {
                            continue;
                        }
                        if tx.send(Event::Key(key)).is_err() {
                            return;
                        }
                    }
                    // Carry the size with the event: it is what popups measure
                    // themselves against, and a `Tick` would throw it away.
                    Ok(CrosstermEvent::Resize(width, height)) => {
                        if tx.send(Event::Resize { width, height }).is_err() {
                            return;
                        }
                    }
                    // One paste is one event: the trailing newline must not read
                    // as `Enter`, and a pasted payload must not become a burst of
                    // single-character actions.
                    Ok(CrosstermEvent::Paste(text)) => {
                        if tx.send(Event::Paste(text)).is_err() {
                            return;
                        }
                    }
                    Ok(CrosstermEvent::Mouse(mouse)) => {
                        let now = Instant::now();
                        let action = match mouse.kind {
                            MouseEventKind::Down(MouseButton::Left) => {
                                let repeated = last_click.is_some_and(|(x, y, at)| {
                                    x.abs_diff(mouse.column) <= 1
                                        && y.abs_diff(mouse.row) <= 1
                                        && now.duration_since(at) < DOUBLE_CLICK
                                });
                                // A second press is the double-click; a third
                                // starts over rather than counting as another.
                                last_click = if repeated {
                                    None
                                } else {
                                    Some((mouse.column, mouse.row, now))
                                };
                                if repeated {
                                    MouseAction::DoubleClick
                                } else {
                                    MouseAction::Click
                                }
                            }
                            MouseEventKind::Down(MouseButton::Right) => {
                                last_click = None;
                                MouseAction::RightClick
                            }
                            MouseEventKind::Down(MouseButton::Middle) => {
                                last_click = None;
                                MouseAction::MiddleClick
                            }
                            MouseEventKind::Drag(MouseButton::Left) => {
                                last_click = None;
                                MouseAction::Drag
                            }
                            MouseEventKind::Up(MouseButton::Left) => MouseAction::Up,
                            MouseEventKind::ScrollUp => MouseAction::ScrollUp,
                            MouseEventKind::ScrollDown => MouseAction::ScrollDown,
                            _ => continue,
                        };
                        let event = MouseEvent {
                            action,
                            column: mouse.column,
                            row: mouse.row,
                        };
                        if tx.send(Event::Mouse(event)).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => return,
                },
                Ok(false) => {
                    if tx.is_closed() {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    });
}

/// Bracketed paste mode, undone when the guard drops.
///
/// `ratatui::restore()` does not clear this mode, and a terminal left in it would
/// keep wrapping every paste of the shell session in the same markers.
struct BracketedPaste;

impl BracketedPaste {
    fn enable() -> Self {
        let _ = execute!(std::io::stdout(), EnableBracketedPaste);
        Self
    }
}

impl Drop for BracketedPaste {
    fn drop(&mut self) {
        let _ = execute!(std::io::stdout(), DisableBracketedPaste);
    }
}

/// On Windows the console must speak UTF-8, otherwise CJK group names turn to
/// mojibake. The previous code page is restored on exit.
struct ConsoleMode {
    #[cfg(windows)]
    previous: u32,
}

impl ConsoleMode {
    fn enter() -> Self {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::{GetConsoleOutputCP, SetConsoleOutputCP};
            const CP_UTF8: u32 = 65001;
            // SAFETY: these calls only read and write the console code page of
            // the attached console; they cannot fail in a way that is unsafe.
            unsafe {
                let previous = GetConsoleOutputCP();
                SetConsoleOutputCP(CP_UTF8);
                Self { previous }
            }
        }
        #[cfg(not(windows))]
        {
            Self {}
        }
    }
}

impl Drop for ConsoleMode {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::SetConsoleOutputCP;
            // SAFETY: restoring the code page we saved on entry.
            unsafe {
                SetConsoleOutputCP(self.previous);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::needs_frame;
    use crate::protocol::{Event, Tab, TrafficSample};

    #[test]
    fn traffic_only_repaints_the_page_that_shows_it() {
        let traffic = Event::Traffic(TrafficSample::default());
        assert!(needs_frame(&traffic, Tab::Home));
        for tab in [
            Tab::Proxies,
            Tab::Profiles,
            Tab::Connections,
            Tab::Logs,
            Tab::Settings,
        ] {
            assert!(!needs_frame(&traffic, tab), "{tab:?}");
        }
    }

    #[test]
    fn a_replayed_log_does_not_repaint_other_pages() {
        let line = Event::Log(crate::model::LogLine::app(
            crate::model::LogLevel::Info,
            "x",
        ));
        assert!(needs_frame(&line, Tab::Logs));
        for tab in [Tab::Home, Tab::Proxies, Tab::Connections, Tab::Settings] {
            assert!(!needs_frame(&line, tab), "{tab:?}");
        }
    }

    #[test]
    fn a_catalog_matters_where_it_is_read() {
        let catalog = Event::Catalog(std::sync::Arc::new(crate::model::Catalog::default()));
        // Proxies lists it; Home reads GLOBAL's current node for its route line.
        assert!(needs_frame(&catalog, Tab::Proxies));
        assert!(needs_frame(&catalog, Tab::Home));
        for tab in [Tab::Profiles, Tab::Connections, Tab::Logs, Tab::Settings] {
            assert!(!needs_frame(&catalog, tab), "{tab:?}");
        }
    }

    #[test]
    fn everything_the_user_causes_repaints() {
        let key = Event::Key(ratatui::crossterm::event::KeyEvent::new(
            ratatui::crossterm::event::KeyCode::Char('j'),
            ratatui::crossterm::event::KeyModifiers::NONE,
        ));
        let resize = Event::Resize {
            width: 80,
            height: 24,
        };
        let toast = Event::info("saved");
        for (label, event) in [("key", key), ("resize", resize), ("toast", toast)] {
            assert!(
                Tab::ALL.iter().all(|tab| needs_frame(&event, *tab)),
                "{label} must repaint every page"
            );
        }
    }
}
