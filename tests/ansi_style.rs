//! What actually reaches the terminal: the renderer is driven through the real
//! Crossterm backend into a byte buffer, and the emitted ANSI stream is checked.
//!
//! This is the layer where the "invisible text" class of bug lives: a style can
//! look fine in a [`ratatui::buffer::Buffer`] yet be emitted as `SGR 2` (faint)
//! on top of a dark foreground, which many themes render as background-coloured
//! text. Crossterm's `NO_COLOR` handling is bypassed for these tests because the
//! build environment sets it.

use std::sync::Arc;

use mihomo_tui::app::App;
use mihomo_tui::model::{Catalog, Mode, Traffic};
use mihomo_tui::profile::Profile;
use mihomo_tui::protocol::{CoreState, CoreStatus, Event, Tab, ToastLevel};
use mihomo_tui::settings::Settings;
use ratatui::Terminal;
use ratatui::TerminalOptions;
use ratatui::Viewport;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;

const CATALOG: &str = r#"{"proxies":{
  "节点选择":{"name":"节点选择","type":"Selector","all":["香港 01","日本 02","DIRECT"],"now":"香港 01"},
  "自动选择":{"name":"自动选择","type":"URLTest","all":["香港 01","日本 02"],"now":"香港 01"},
  "香港 01":{"name":"香港 01","type":"Vmess","history":[{"delay":38}]},
  "日本 02":{"name":"日本 02","type":"Trojan","history":[{"delay":512}]},
  "DIRECT":{"name":"DIRECT","type":"Direct"},
  "GLOBAL":{"name":"GLOBAL","type":"Selector","all":["节点选择","自动选择","DIRECT"],"now":"节点选择"}
}}"#;

fn app(color: bool) -> App {
    let profile = Profile {
        uid: "Rdemo".into(),
        name: "示例订阅".into(),
        file: "Rdemo.yaml".into(),
        url: Some("https://example.invalid/sub".into()),
        updated_at: Some(mihomo_tui::model::unix_now() - 3600),
        traffic: Traffic {
            download: 1024 * 1024 * 1024,
            total: 100 * 1024 * 1024 * 1024,
            expire: 1_900_000_000,
            ..Traffic::default()
        },
        ..Profile::default()
    };
    let mut app = App::new(
        Settings::default(),
        vec![profile.clone()],
        Some(profile.uid.clone()),
        true,
        color,
    );
    app.update(Event::Profiles {
        items: vec![profile],
        selected: Some("Rdemo".into()),
    });
    app.update(Event::Core(CoreStatus {
        state: CoreState::Running,
        version: Some("mihomo v1.19.34".into()),
        api: Some("127.0.0.1:9090".into()),
        api_ready: true,
        pid: Some(1),
        error: None,
        started_at: None,
        rules: 0,
    }));
    app.update(Event::Catalog(Arc::new(
        Catalog::parse(&serde_json::from_str(CATALOG).unwrap(), None).unwrap(),
    )));
    app.update(Event::Mode(Mode::Rule));
    // The proxy list starts with a marked keyboard cursor.
    app.tab = mihomo_tui::protocol::Tab::Proxies;
    app
}

/// Draw one frame through Crossterm into a byte buffer.
///
/// `force_color_output` is a process-wide setting and the tests run in
/// parallel, so it is always switched on; the monochrome test relies on the
/// application emitting no colour codes at all in that mode.
fn ansi_stream(app: &mut App, width: u16, height: u16) -> String {
    ratatui::crossterm::style::force_color_output(true);
    let mut bytes: Vec<u8> = Vec::new();
    {
        let backend = CrosstermBackend::new(&mut bytes);
        let area = Rect::new(0, 0, width, height);
        let mut terminal = Terminal::with_options(
            backend,
            TerminalOptions {
                viewport: Viewport::Fixed(area),
            },
        )
        .unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
    }
    String::from_utf8_lossy(&bytes).to_string()
}

/// Palette foregrounds come out as 256-colour sequences: `38;5;6` = cyan,
/// `38;5;8` = bright black (the palette's "comment" grey).
const CYAN: [&str; 2] = ["\u{1b}[38;5;6", "\u{1b}[36"];
const GREY: [&str; 3] = ["\u{1b}[38;5;8", "\u{1b}[90", "\u{1b}[37"];

fn has(stream: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| stream.contains(needle))
}

#[test]
fn colour_output_never_uses_the_faint_attribute() {
    for tab in Tab::ALL {
        let mut app = app(true);
        app.tab = tab;
        let stream = ansi_stream(&mut app, 110, 30);
        assert!(
            !stream.contains("\u{1b}[2m") && !stream.contains(";2m"),
            "{tab:?} emitted the faint attribute"
        );
        assert!(has(&stream, &CYAN), "{tab:?} emitted no accent colour");
        assert!(has(&stream, &GREY), "{tab:?} emitted no secondary colour");
        assert!(
            !stream.contains("\u{1b}[7m") && !stream.contains(";7m"),
            "{tab:?} must not emit reversed selected-row bars"
        );
    }
}

#[test]
fn monochrome_output_uses_attributes_instead_of_colour() {
    let mut app = app(false);
    let stream = ansi_stream(&mut app, 110, 30);
    assert!(
        !stream.contains("\u{1b}[38;") && !stream.contains("\u{1b}[48;"),
        "NO_COLOR must not emit colour codes"
    );
    assert!(
        stream.contains("\u{1b}[1m") || stream.contains(";1m"),
        "bold should carry the hierarchy without colour"
    );
    assert!(
        !stream.contains("\u{1b}[7m") && !stream.contains(";7m"),
        "monochrome selection must not reverse the full row"
    );
    assert!(stream.contains('›'), "the selected row needs a cursor cue");
}

#[test]
fn toast_keeps_the_terminal_background_and_only_colours_its_border() {
    for color in [false, true] {
        let mut app = app(color);
        app.tab = Tab::Settings;
        app.update(Event::Toast {
            level: ToastLevel::Error,
            text: "toast details".into(),
        });
        if let Some(toast) = app.toast.as_mut() {
            toast.at = std::time::Instant::now() - std::time::Duration::from_secs(1);
        }
        let stream = ansi_stream(&mut app, 60, 16);
        assert!(stream.contains("ERROR"), "color={color}: {stream:?}");
        assert!(
            stream.contains("toast") && stream.contains("details"),
            "color={color}: {stream:?}"
        );
        assert!(
            !stream.contains(";48;") && !stream.contains("\u{1b}[48;"),
            "the popup must not paint a background of its own: {stream:?}"
        );
        if color {
            assert!(
                stream.contains("\u{1b}[38;5;1;49m"),
                "the error border keeps the semantic red on the default \
                 background: {stream:?}"
            );
        } else {
            assert!(!stream.contains("\u{1b}[38;") && !stream.contains("\u{1b}[48;"));
        }
    }
}

#[test]
fn navigation_text_is_not_the_dimmest_thing_on_screen() {
    // Tab titles and footer hints are how the user moves around; they must be
    // default-foreground, never grey-on-faint.
    let mut app = app(true);
    app.tab = Tab::Profiles;
    let stream = ansi_stream(&mut app, 110, 30);
    assert!(stream.contains("Profiles"));
    assert!(stream.contains("apply"), "the footer hints are missing");
    assert!(stream.contains("quit"));
    assert!(!stream.contains("\u{1b}[2m"));
}
