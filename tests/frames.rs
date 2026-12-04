//! Pinned frames: the renderer is exercised at the sizes that matter without a
//! real terminal, and the text of every tab is asserted.
//!
//! These are deliberately assertions on visible content rather than byte-exact
//! snapshots: the point is that a tab stays readable, fits its width, and does
//! not lose its borders when data gets long or wide.

use std::sync::Arc;

use mihomo_tui::app::App;
use mihomo_tui::model::{Catalog, Connection, LogLevel, LogLine, Metadata, Mode, Traffic};
use mihomo_tui::profile::Profile;
use mihomo_tui::protocol::{Command, CoreState, CoreStatus, Event, Tab, ToastLevel, TrafficSample};
use mihomo_tui::settings::Settings;
use mihomo_tui::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;

const CATALOG: &str = r#"{"proxies":{
  "节点选择":{"name":"节点选择","type":"Selector","all":["香港 01 · 专线 IPLC 极速","日本 02","DIRECT","REJECT","自动选择"],"now":"香港 01 · 专线 IPLC 极速"},
  "自动选择":{"name":"自动选择","type":"URLTest","all":["香港 01 · 专线 IPLC 极速","日本 02"],"now":"香港 01 · 专线 IPLC 极速","history":[{"delay":38}]},
  "故障转移":{"name":"故障转移","type":"Fallback","all":["日本 02","DIRECT"],"now":"DIRECT"},
  "香港 01 · 专线 IPLC 极速":{"name":"香港 01 · 专线 IPLC 极速","type":"Vmess","history":[{"delay":38}]},
  "日本 02":{"name":"日本 02","type":"Trojan","history":[{"delay":512}]},
  "DIRECT":{"name":"DIRECT","type":"Direct"},
  "REJECT":{"name":"REJECT","type":"Reject"},
  "GLOBAL":{"name":"GLOBAL","type":"Selector","all":["节点选择","自动选择","故障转移","DIRECT"],"now":"节点选择"}
}}"#;

fn profile(name: &str, uid: &str, download: u64, total: u64, expire: u64) -> Profile {
    Profile {
        uid: uid.into(),
        name: name.into(),
        file: format!("{uid}.yaml"),
        url: Some(format!("https://{uid}.example/sub")),
        updated_at: Some(mihomo_tui::model::unix_now() - 5400),
        traffic: Traffic {
            upload: 1024 * 1024,
            download,
            total,
            expire,
        },
        ..Profile::default()
    }
}

fn connection(id: &str, host: &str, chains: &[&str], download: u64) -> Connection {
    Connection {
        id: id.into(),
        metadata: Metadata {
            host: host.into(),
            destination_port: "443".into(),
            network: "tcp".into(),
            kind: "HTTPS".into(),
            source_ip: "127.0.0.1".into(),
            source_port: "50000".into(),
            ..Metadata::default()
        },
        upload: 8 * 1024,
        download,
        start: chrono::Utc::now().to_rfc3339(),
        chains: chains.iter().map(|chain| chain.to_string()).collect(),
        rule: "RuleSet".into(),
        rule_payload: "proxy".into(),
    }
}

fn demo_app() -> App {
    let settings = Settings::default();
    let profiles = vec![
        profile(
            "示例订阅",
            "Rdemo",
            13 * 1024 * 1024 * 1024,
            100 * 1024 * 1024 * 1024,
            1_900_000_000,
        ),
        profile("backup", "Rbackup", 0, 0, 0),
    ];
    let mut app = App::new(settings, profiles, Some("Rdemo".into()), true, false);
    app.set_data_root("/home/me/.config/mihomo-tui");
    app.set_profiles_dir("/home/me/.config/mihomo-tui/profiles");
    app.set_app_log("/home/me/.config/mihomo-tui/logs/app.log");

    let catalog: Catalog = Catalog::parse(&serde_json::from_str(CATALOG).unwrap(), None).unwrap();
    app.update(Event::Core(CoreStatus {
        state: CoreState::Running,
        pid: Some(4242),
        version: Some("mihomo v1.19.34".into()),
        api: Some("127.0.0.1:9090".into()),
        api_ready: true,
        error: None,
        started_at: Some(std::time::Instant::now() - std::time::Duration::from_secs(900)),
        rules: 514,
    }));
    app.update(Event::Catalog(Arc::new(catalog)));
    app.update(Event::Mode(Mode::Rule));
    app.update(Event::SystemProxy(Some(
        mihomo_tui::system_proxy::ProxyState {
            server: "127.0.0.1:7890".into(),
            desktop: true,
            session: false,
        },
    )));
    app.update(Event::Traffic(TrafficSample {
        up: 12 * 1024,
        down: 3 * 1024 * 1024,
        total_up: 4 * 1024 * 1024,
        total_down: 900 * 1024 * 1024,
        connections: 3,
        memory: 33 * 1024 * 1024,
    }));
    app.update(Event::Connections(vec![
        connection(
            "a",
            "www.youtube.com:443",
            &["香港 01 · 专线 IPLC 极速", "节点选择"],
            12_000_000,
        ),
        connection("b", "github.com:443", &["DIRECT", "节点选择"], 900_000),
        connection(
            "c",
            "api.openai.com:443",
            &["日本 02", "自动选择"],
            2_400_000,
        ),
    ]));
    for (level, text) in [
        (
            LogLevel::Info,
            "starting /home/me/.config/mihomo-tui/bin/mihomo",
        ),
        (LogLevel::Info, "Start initial configuration in progress"),
        (LogLevel::Info, "RESTful API listening at: 127.0.0.1:9090"),
        (LogLevel::Warning, "Geodata Loader mode: memconservative"),
        (
            LogLevel::Info,
            "Mixed(http+socks) proxy listening at: 127.0.0.1:7890",
        ),
        (
            LogLevel::Error,
            "[TCP] dial 日本 02 (match RuleSet) failed: timeout",
        ),
    ] {
        app.update(Event::Log(LogLine::app(level, text)));
    }
    app.update(Event::Profiles {
        items: vec![
            profile(
                "示例订阅",
                "Rdemo",
                13 * 1024 * 1024 * 1024,
                100 * 1024 * 1024 * 1024,
                1_900_000_000,
            ),
            profile("backup", "Rbackup", 0, 0, 0),
        ],
        selected: Some("Rdemo".into()),
    });
    app
}

fn render_buffer(app: &mut App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    terminal.backend().buffer().clone()
}

fn render(app: &mut App, width: u16, height: u16) -> Vec<String> {
    ui::screen_lines(&render_buffer(app, width, height))
}

fn assert_fits(lines: &[String], width: u16) {
    for (index, line) in lines.iter().enumerate() {
        let line_width = ui::text::width(line);
        assert!(
            line_width <= usize::from(width),
            "line {index} is {line_width} cells wide, expected <= {width}:\n{line}"
        );
    }
}

fn key(code: ratatui::crossterm::event::KeyCode) -> Event {
    Event::Key(ratatui::crossterm::event::KeyEvent::new(
        code,
        ratatui::crossterm::event::KeyModifiers::NONE,
    ))
}

/// Skip a popup's entrance fade so the pinned frame is the settled one.
fn settle(app: &mut App) {
    if let Some(toast) = app.toast.as_mut() {
        toast.at = std::time::Instant::now() - std::time::Duration::from_secs(1);
    }
}

// ----- tabs ----------------------------------------------------------------

#[test]
fn proxies_tab_renders_at_100x30() {
    let mut app = demo_app();
    app.tab = Tab::Proxies;
    let lines = render(&mut app, 120, 30);
    let screen = lines.join("\n");
    assert_fits(&lines, 120);
    assert!(screen.contains("CORE RUN"), "{screen}");
    assert!(screen.contains("节点选择 · select"), "{screen}");
    assert!(screen.contains("5 nodes"), "{screen}");
    assert!(screen.contains("38 ms"), "{screen}");
    assert!(screen.contains("512 ms"), "{screen}");
    // No search is in use, so no search row: the cards start on the tab row's
    // next line and keep every row for themselves.
    assert!(!screen.contains("Filter nodes"), "{screen}");
    assert!(lines[1].starts_with("┌ groups"), "{screen}");

    // `/` brings the shared row back, without touching the cards' content.
    app.update(key(ratatui::crossterm::event::KeyCode::Char('/')));
    for ch in ['日', '本'] {
        app.update(key(ratatui::crossterm::event::KeyCode::Char(ch)));
    }
    let filtered = render(&mut app, 120, 30);
    let screen = filtered.join("\n");
    assert!(filtered[1].contains("Filter nodes: /日本"), "{screen}");
    assert!(filtered[1].contains("· 1/5 nodes"), "{screen}");
    assert!(filtered[2].starts_with("┌ groups"), "{screen}");
}

#[test]
fn profiles_tab_renders_with_quota_and_expiry() {
    let mut app = demo_app();
    app.tab = Tab::Profiles;
    let lines = render(&mut app, 100, 30);
    let screen = lines.join("\n");
    assert_fits(&lines, 100);
    assert!(screen.contains("profiles · 2 subscriptions"), "{screen}");
    assert!(screen.contains("示例订阅"), "{screen}");
    assert!(screen.contains("13.0G/100G"), "{screen}");
    // Expiry is rendered in UTC, so this date is the same on every runner.
    assert!(screen.contains("2030-03-17"), "{screen}");
}

#[test]
fn connections_tab_renders_chain_and_counters() {
    let mut app = demo_app();
    app.tab = Tab::Connections;
    let lines = render(&mut app, 110, 30);
    let screen = lines.join("\n");
    assert_fits(&lines, 110);
    assert!(screen.contains("www.youtube.com:443"), "{screen}");
    // The chain column is truncated on purpose; the outermost group leads.
    assert!(screen.contains("节点选择"), "{screen}");
    assert!(screen.contains("MB"), "{screen}");
}

#[test]
fn logs_tab_renders_levels() {
    let mut app = demo_app();
    app.tab = Tab::Logs;
    let lines = render(&mut app, 100, 24);
    let screen = lines.join("\n");
    assert_fits(&lines, 100);
    assert!(screen.contains("INF app"), "{screen}");
    assert!(screen.contains("WRN app"), "{screen}");
    assert!(screen.contains("ERR app"), "{screen}");
}

#[test]
fn settings_tab_hides_the_secret() {
    let mut app = demo_app();
    app.settings.secret = "supersecret1234".into();
    app.tab = Tab::Settings;
    let lines = render(&mut app, 100, 30);
    let screen = lines.join("\n");
    assert_fits(&lines, 100);
    assert!(screen.contains("sup••••••"), "{screen}");
    assert!(!screen.contains("supersecret1234"));
}

// ----- home ----------------------------------------------------------------

#[test]
fn home_shows_the_controls_and_their_keys() {
    let mut app = demo_app();
    app.tab = Tab::Home;
    app.update(Event::Ip(Ok(mihomo_tui::ipinfo::IpInfo {
        ip: "108.70.34.33".into(),
        country_code: "CN".into(),
        country: "CN".into(),
        region: "Shaanxi".into(),
        city: "Xianyang".into(),
        org: "Chinanet".into(),
        asn: "AS4134".into(),
        timezone: "Asia/Shanghai".into(),
    })));
    for sample in [800_000u64, 1_400_000, 600_000, 2_200_000, 900_000] {
        app.rates.push_back((sample, sample / 20));
    }
    let lines = render(&mut app, 120, 30);
    let screen = lines.join("\n");
    assert_fits(&lines, 120);

    for expected in [
        "Run",
        "Subscription",
        "Core Info",
        "Network Info",
        "Traffic",
        "mode",
    ] {
        assert!(screen.contains(expected), "missing {expected}:\n{screen}");
    }
    assert!(screen.contains("action    (s) stop"), "{screen}");
    assert!(screen.contains("(S) restart"), "{screen}");
    assert!(screen.contains("(p)"), "{screen}");
    assert!(screen.contains("(t)"), "{screen}");
    assert!(screen.contains("(m)"), "{screen}");
    // The fourth independent card stays reachable even if its refresh action
    // falls below the first 27-row viewport.
    app.update(key(ratatui::crossterm::event::KeyCode::Char('G')));
    let scrolled = render(&mut app, 120, 30).join("\n");
    assert!(scrolled.contains("(i)"), "{scrolled}");
    assert!(screen.contains("(u) update"), "{screen}");
    assert!(screen.contains("[rule]"), "active mode is marked: {screen}");
    assert!(screen.contains("running"), "{screen}");
    assert!(screen.contains("514 rules"), "{screen}");
    assert!(screen.contains("108.70.34.33"), "{screen}");
    assert!(screen.contains("AS4134 Chinanet"), "{screen}");
    assert!(screen.contains("2030-03-17"), "{screen}");
    // The chart is a braille dot matrix with a zero axis at the bottom.
    assert!(
        screen
            .chars()
            .any(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch)),
        "the traffic chart should be drawn: {screen}"
    );
    assert!(
        screen.contains("\u{28c0}"),
        "the chart needs its axis: {screen}"
    );
}

#[test]
fn home_follows_the_core_state() {
    let mut app = demo_app();
    app.tab = Tab::Home;
    app.update(Event::Core(CoreStatus::stopped()));
    let screen = render(&mut app, 120, 30).join("\n");
    assert!(screen.contains("stopped"), "{screen}");
    assert!(screen.contains("(s) start"), "{screen}");
    assert!(!screen.contains("(s) stop"), "{screen}");
}

#[test]
fn home_cards_touch_vertically_and_keep_a_horizontal_gutter() {
    let mut app = demo_app();
    app.tab = Tab::Home;
    let lines = render(&mut app, 120, 30);
    assert_fits(&lines, 120);
    let body = &lines[1..29];
    let top = &body[0];
    assert!(top.contains("Run") && top.contains("Traffic"), "{top}");
    assert_eq!(top.matches('┌').count(), 2, "{top}");
    assert_eq!(top.matches('┐').count(), 2, "{top}");
    assert!(!top.contains('┬'), "cards must not share borders: {top}");
    // Two independent borders remain, separated by one terminal cell.
    assert!(top.contains("┐ ┌"), "{top}");
    assert_eq!(body.iter().filter(|row| row.starts_with('┌')).count(), 4);
    assert_eq!(body.iter().filter(|row| row.starts_with('└')).count(), 4);
    assert!(
        body.iter()
            .all(|row| !row.contains('├') && !row.contains('┤'))
    );
    for title in ["Subscription", "Core Info", "Network Info"] {
        assert!(body.iter().any(|line| line.contains(title)), "{title}");
    }
    // A scrolled left column must leave the traffic card and its full chart
    // unchanged; compare terminal cells rather than UTF-8 byte offsets.
    let before = render_buffer(&mut app, 120, 24);
    app.update(key(ratatui::crossterm::event::KeyCode::Char('G')));
    let after = render_buffer(&mut app, 120, 24);
    assert!(app.home_scroll > 0);
    for y in 2..23 {
        for x in 60..120 {
            assert_eq!(before[(x, y)].symbol(), after[(x, y)].symbol());
        }
    }
}

#[test]
fn home_wide_seam_keeps_one_unused_column_between_the_cards() {
    for width in [96, 97, 120] {
        let mut app = demo_app();
        let buffer = render_buffer(&mut app, width, 30);
        // The left card takes (width - 1) / 2 columns, then one gutter cell.
        let left = (width - 1) / 2;
        assert_eq!(buffer[(left - 1, 1)].symbol(), "┐", "width={width}");
        assert_eq!(buffer[(left, 1)].symbol(), " ", "width={width}");
        assert_eq!(buffer[(left + 1, 1)].symbol(), "┌", "width={width}");
        assert_eq!(buffer[(left - 1, 2)].symbol(), "│", "width={width}");
        assert_eq!(buffer[(left + 1, 2)].symbol(), "│", "width={width}");
        assert_eq!(buffer[(width - 1, 1)].symbol(), "┐", "width={width}");
    }
}

#[test]
fn minimum_home_height_shows_every_run_control_without_scrolling() {
    let mut app = demo_app();
    let lines = render(&mut app, 60, 16);
    let run = lines[2..7].join("\n");
    for expected in [
        "running",
        "[rule]",
        "(m)",
        "(p) proxy on",
        "(t)",
        "(s) stop",
        "(S) restart",
    ] {
        assert!(
            run.contains(expected),
            "{expected} not visible at 60×16: {run}"
        );
    }
    assert!(
        lines[8].contains("Subscription"),
        "next card must remain reachable: {lines:#?}"
    );
}

#[test]
fn home_stacks_into_one_column_when_narrow() {
    let mut app = demo_app();
    app.tab = Tab::Home;
    app.home_scroll = 0;
    let lines = render(&mut app, 70, 44);
    assert_fits(&lines, 70);
    for title in [
        "Run",
        "Subscription",
        "Core Info",
        "Network Info",
        "Traffic",
    ] {
        assert!(
            lines.iter().any(|line| line.contains(title)),
            "missing {title}:\n{}",
            lines.join("\n")
        );
    }
    let body = &lines[1..43];
    assert!(
        body.iter()
            .all(|line| !line.contains('┬') && !line.contains('├'))
    );
    assert_eq!(body.iter().filter(|line| line.starts_with('┌')).count(), 5);
    assert_eq!(body.iter().filter(|line| line.starts_with('└')).count(), 5);
    // Stacked cards share the row between them: no blank inter-card gutter.
    assert_eq!(body.iter().filter(|line| line.trim().is_empty()).count(), 0);
}

#[test]
fn minimum_height_keeps_the_entire_stacked_traffic_card_reachable() {
    for (width, height) in [(60, 16), (80, 24), (92, 16)] {
        let mut app = demo_app();
        app.tab = Tab::Home;
        render(&mut app, width, height);
        app.update(key(ratatui::crossterm::event::KeyCode::Char('G')));
        let lines = render(&mut app, width, height);
        let body = &lines[1..usize::from(height - 1)];
        assert_fits(&lines, width);
        assert!(
            body.iter().any(|line| line.contains("┌ Traffic")),
            "{lines:#?}"
        );
        assert!(body.iter().any(|line| line.starts_with('└')), "{lines:#?}");
        assert!(lines[usize::from(height - 1)].contains('?'));
    }
}

#[test]
fn home_points_out_when_global_mode_bypasses_the_proxy() {
    let mut app = demo_app();
    app.tab = Tab::Home;
    app.update(Event::Mode(Mode::Global));
    // demo_app's GLOBAL selector currently sits on 节点选择, a real group.
    let screen = render(&mut app, 120, 30).join("\n");
    assert!(
        screen.contains("global · GLOBAL → 节点选择"),
        "the route should name the GLOBAL pick: {screen}"
    );
    assert!(!screen.contains("not proxied"), "{screen}");

    // A GLOBAL selector on DIRECT is the classic "why is my IP local" case.
    let mut app = demo_app();
    app.tab = Tab::Home;
    app.update(Event::Mode(Mode::Global));
    let selected = serde_json::from_value(serde_json::json!({
        "proxies": {
            "GLOBAL": {"name": "GLOBAL", "type": "Selector", "all": ["DIRECT"], "now": "DIRECT"},
            "DIRECT": {"name": "DIRECT", "type": "Direct"}
        }
    }))
    .unwrap();
    app.update(Event::Catalog(Arc::new(
        Catalog::parse(&selected, None).unwrap(),
    )));
    let screen = render(&mut app, 120, 30).join("\n");
    assert!(
        screen.contains("GLOBAL → DIRECT (not proxied)"),
        "a DIRECT pick must be called out: {screen}"
    );
}

#[test]
fn home_scrolls_and_clamps() {
    let mut app = demo_app();
    app.tab = Tab::Home;
    let top = render(&mut app, 70, 20);
    app.update(key(ratatui::crossterm::event::KeyCode::Char('G')));
    let bottom = render(&mut app, 70, 20);
    assert_ne!(top, bottom, "the end key should scroll the page");
    assert!(app.home_scroll > 0);
    // Resizing to a tall terminal must pull the offset back inside the page.
    let _ = render(&mut app, 120, 40);
    assert!(app.home_scroll <= 40, "scroll must be clamped to the page");
    app.update(key(ratatui::crossterm::event::KeyCode::Char('g')));
    assert_eq!(app.home_scroll, 0);
    // One line at a time.
    app.update(key(ratatui::crossterm::event::KeyCode::Char('j')));
    assert_eq!(app.home_scroll, 1);
    app.update(key(ratatui::crossterm::event::KeyCode::Char('k')));
    assert_eq!(app.home_scroll, 0);
}

#[test]
fn home_keys_issue_the_right_commands() {
    let mut app = demo_app();
    app.tab = Tab::Home;
    assert!(matches!(
        app.update(key(ratatui::crossterm::event::KeyCode::Char('t')))
            .as_slice(),
        [Command::SetTun(true)]
    ));
    app.settings.tun = true;
    assert!(matches!(
        app.update(key(ratatui::crossterm::event::KeyCode::Char('t')))
            .as_slice(),
        [Command::SetTun(false)]
    ));
    assert!(matches!(
        app.update(key(ratatui::crossterm::event::KeyCode::Char('i')))
            .as_slice(),
        [Command::RefreshIp]
    ));
    assert!(app.ip.pending);
    assert!(matches!(
        app.update(key(ratatui::crossterm::event::KeyCode::Char('u')))
            .as_slice(),
        [Command::UpdateProfile { .. }]
    ));
    assert!(matches!(
        app.update(key(ratatui::crossterm::event::KeyCode::Char('U')))
            .as_slice(),
        [Command::UpdateAllProfiles]
    ));
}

// ----- transient notification cards ---------------------------------------

#[test]
fn notifications_use_the_upper_right_card_at_every_supported_size() {
    for (width, height) in [(60, 16), (80, 24), (92, 16), (120, 30)] {
        for (level, label) in [
            (ToastLevel::Info, "INFO"),
            (ToastLevel::Success, "SUCCESS"),
            (ToastLevel::Warn, "WARNING"),
            (ToastLevel::Error, "ERROR"),
        ] {
            let mut app = demo_app();
            app.color = true;
            app.tab = Tab::Proxies;
            let baseline = render(&mut app, width, height);
            app.update(Event::Toast {
                level,
                text: "POPUP_SENTINEL 通知".into(),
            });
            settle(&mut app);
            let buffer = render_buffer(&mut app, width, height);
            let lines = ui::screen_lines(&buffer);
            let screen = lines.join("\n");
            assert_fits(&lines, width);
            assert_eq!(lines[0], baseline[0], "tabs must stay visible: {screen}");
            assert_eq!(
                lines[usize::from(height - 1)],
                baseline[usize::from(height - 1)]
            );
            assert!(
                screen.contains(label) && screen.contains("POPUP_SENTINEL"),
                "{screen}"
            );
            let card_width = (width / 2).clamp(30, 42).min(width - 2);
            let x = width - card_width - 1;
            assert_eq!(buffer[(x, 2)].symbol(), "┌", "{screen}");
            assert_eq!(buffer[(x + card_width - 1, 2)].symbol(), "┐", "{screen}");
            // The card keeps the terminal's own background: only Clear erases
            // what was underneath, no second dark surface is painted.
            assert_eq!(buffer[(x, 2)].bg, Color::Reset, "{screen}");
            assert_eq!(buffer[(x + 1, 3)].bg, Color::Reset, "{screen}");
            assert_eq!(buffer[(x + card_width - 2, 3)].bg, Color::Reset, "{screen}");
            assert_eq!(buffer[(0, 0)].bg, Color::Reset, "tabs must not be tinted");
            assert_eq!(
                buffer[(0, height - 1)].bg,
                Color::Reset,
                "footer must not be tinted"
            );
            assert!(lines[usize::from(height - 1)].contains('?'));
            assert!(lines[usize::from(height - 1)].contains('q'));
        }
    }
}

#[test]
fn ascii_monochrome_popup_wraps_cjk_and_marks_truncation() {
    let mut app = demo_app();
    app.color = false;
    app.unicode = false;
    app.update(Event::warn(format!(
        "{}TAIL_SENTINEL",
        "香港节点故障".repeat(40)
    )));
    settle(&mut app);
    let buffer = render_buffer(&mut app, 60, 16);
    let lines = ui::screen_lines(&buffer);
    let screen = lines.join("\n");
    assert_fits(&lines, 60);
    assert_eq!(buffer[(29, 2)].symbol(), "+", "{screen}");
    assert_eq!(buffer[(29, 2)].bg, Color::Reset, "NO_COLOR border");
    assert_eq!(buffer[(30, 3)].bg, Color::Reset, "NO_COLOR message");
    assert!(screen.contains("WARNING"), "{screen}");
    assert!(
        screen.contains("..."),
        "truncated detail needs a cue: {screen}"
    );
    assert!(!screen.contains("TAIL_SENTINEL"), "{screen}");
    assert!(lines[15].contains('?') && lines[15].contains('q'));
}

#[test]
fn notifications_are_a_single_replacing_slot_in_v1() {
    let mut app = demo_app();
    app.update(Event::info("OLD_SENTINEL"));
    app.update(Event::warn("NEW_SENTINEL"));
    let screen = render(&mut app, 60, 16).join("\n");
    assert!(screen.contains("NEW_SENTINEL") && screen.contains("WARNING"));
    assert!(!screen.contains("OLD_SENTINEL"));
}

#[test]
fn modal_priority_and_expiry_restore_the_underlying_frame() {
    use std::time::{Duration, Instant};

    let mut app = demo_app();
    app.tab = Tab::Profiles;
    let baseline = render(&mut app, 60, 16);
    app.update(Event::info("POPUP_SENTINEL"));
    assert!(
        render(&mut app, 60, 16)
            .join("\n")
            .contains("POPUP_SENTINEL")
    );
    app.update(key(ratatui::crossterm::event::KeyCode::Char('?')));
    let help = render(&mut app, 60, 16).join("\n");
    assert!(help.contains("Keys"), "{help}");
    assert!(
        !help.contains("POPUP_SENTINEL"),
        "a modal hides the popup: {help}"
    );
    app.update(key(ratatui::crossterm::event::KeyCode::Esc));
    assert!(
        render(&mut app, 60, 16)
            .join("\n")
            .contains("POPUP_SENTINEL")
    );
    app.toast.as_mut().unwrap().at = Instant::now() - Duration::from_secs(6);
    app.update(Event::Tick);
    assert!(app.toast.is_none());
    assert_eq!(render(&mut app, 60, 16), baseline);
}

// ----- behaviour that must not regress -------------------------------------

#[test]
fn a_modal_dims_the_page_behind_it_and_leaves_its_own_colours_alone() {
    use ratatui::style::Modifier;

    for color in [false, true] {
        let mut app = demo_app();
        app.color = color;
        app.tab = Tab::Proxies;
        let before = render_buffer(&mut app, 120, 30);
        app.update(key(ratatui::crossterm::event::KeyCode::Char('?')));
        let during = render_buffer(&mut app, 120, 30);
        let screen = ui::screen_lines(&during).join("\n");
        assert!(screen.contains("Keys"), "{screen}");
        // Corners sit well outside the help box, so they show the scrim.
        for (x, y) in [(0u16, 0u16), (119, 0), (0, 29), (119, 29)] {
            if color {
                assert_eq!(during[(x, y)].fg, Color::DarkGray, "({x},{y}): {screen}");
                assert!(
                    !during[(x, y)].modifier.contains(Modifier::DIM),
                    "no double-darkening at ({x},{y})"
                );
            } else {
                assert!(
                    during[(x, y)].modifier.contains(Modifier::DIM),
                    "({x},{y}): {screen}"
                );
            }
        }
        if color {
            // The selected tab is cyan on its own; under the scrim it is grey.
            let x = ui::screen_lines(&before)[0].find('[').unwrap() as u16;
            assert_eq!(before[(x, 0)].fg, Color::Cyan);
            assert_eq!(during[(x, 0)].fg, Color::DarkGray, "{screen}");
        }
        // The box itself is repainted after the scrim, so it keeps its palette.
        // Its title is centred on the border, so walk left to its own corner.
        // Byte offsets become cell positions: the page behind may hold CJK.
        let cell_of = |line: &str, byte: usize| ui::text::width(&line[..byte]) as u16;
        let (box_x, box_y, title_x) = screen
            .lines()
            .enumerate()
            .find_map(|(y, line)| {
                let title = line.find("Keys")?;
                let corner = line[..title]
                    .char_indices()
                    .rev()
                    .find(|(_, ch)| *ch == '┌')?;
                Some((cell_of(line, corner.0), y as u16, cell_of(line, title)))
            })
            .expect("the help box has a title and a corner");
        if color {
            assert_eq!(during[(box_x, box_y)].symbol(), "┌");
            assert_eq!(
                during[(box_x, box_y)].fg,
                Color::Cyan,
                "the modal border keeps its accent while the page is grey"
            );
            // Its title text is not swallowed by the scrim either.
            assert_ne!(
                during[(title_x, box_y)].fg,
                Color::DarkGray,
                "the modal title keeps its own colour"
            );
        }
        // Closing restores the exact previous frame, scrim and all.
        app.update(key(ratatui::crossterm::event::KeyCode::Esc));
        let after = render_buffer(&mut app, 120, 30);
        assert_eq!(
            ui::screen_lines(&after),
            ui::screen_lines(&before),
            "closing the modal must restore the page"
        );
        for (x, y) in [(0u16, 0u16), (119, 0)] {
            assert_eq!(after[(x, y)].fg, before[(x, y)].fg, "({x},{y})");
        }
    }
}

#[test]
fn a_toast_never_dims_the_page_it_reports_on() {
    // The popup is a notification, not a modal: the user can keep reading and
    // typing underneath it, so the rest of the frame must stay untinted.
    for color in [false, true] {
        let mut app = demo_app();
        app.color = color;
        app.tab = Tab::Proxies;
        let before = render_buffer(&mut app, 120, 30);
        app.update(Event::warn("STILL_READABLE"));
        settle(&mut app);
        let during = render_buffer(&mut app, 120, 30);
        for (x, y) in [(0u16, 0u16), (0, 29), (119, 29)] {
            assert_eq!(during[(x, y)].fg, before[(x, y)].fg, "({x},{y})");
            assert_eq!(
                during[(x, y)].modifier,
                before[(x, y)].modifier,
                "({x},{y})"
            );
        }
    }
}

#[test]
fn narrow_terminal_uses_the_single_pane_fallback() {
    let mut app = demo_app();
    app.tab = Tab::Proxies;
    let lines = render(&mut app, 70, 20);
    let screen = lines.join("\n");
    assert_fits(&lines, 70);
    // Only the group list is visible: the nodes header belongs to the wide
    // layout or to a drilled-in narrow view.
    assert!(!screen.contains("· fallback"), "{screen}");
    assert!(screen.contains("groups"), "{screen}");
    assert!(screen.contains("故障转移"), "{screen}");
}

#[test]
fn long_wide_names_never_break_the_layout() {
    let mut app = demo_app();
    app.tab = Tab::Proxies;
    // A 60-cell CJK name and a very long ASCII node name in the same group.
    let catalog = serde_json::from_str(
        r#"{"proxies":{
          "g":{"name":"g","type":"Selector","all":["一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十","supercalifragilisticexpialidocious-with-a-very-long-name"],"now":"一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十"},
          "一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十":{"name":"一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十","type":"Vmess"},
          "supercalifragilisticexpialidocious-with-a-very-long-name":{"name":"supercalifragilisticexpialidocious-with-a-very-long-name","type":"Vmess"}
        }}"#,
    )
    .unwrap();
    app.update(Event::Catalog(Arc::new(
        Catalog::parse(&catalog, None).unwrap(),
    )));
    for width in [60u16, 70, 100, 140] {
        let lines = render(&mut app, width, 18);
        assert_fits(&lines, width);
        // The frame is still closed: every content row has both side borders.
        let bordered = lines.iter().filter(|line| line.contains('│')).count();
        assert!(bordered >= 10, "{width}: {lines:#?}");
    }
}

#[test]
fn colour_mode_never_uses_the_faint_modifier() {
    // `Modifier::DIM` on top of a dark foreground makes text disappear on many
    // terminals; when colours are enabled the UI must not rely on it at all.
    let mut app = demo_app();
    app.color = true;
    for tab in Tab::ALL {
        app.tab = tab;
        let buffer = render_buffer(&mut app, 110, 30);
        for cell in buffer.content() {
            assert!(
                !cell.modifier.contains(ratatui::style::Modifier::DIM),
                "faint cell {:?} on {tab:?}",
                cell.symbol()
            );
            if cell.fg == ratatui::style::Color::DarkGray {
                assert!(
                    !cell.modifier.contains(ratatui::style::Modifier::DIM),
                    "double-darkened cell {:?} on {tab:?}",
                    cell.symbol()
                );
            }
        }
    }
}

#[test]
fn too_small_terminal_explains_itself() {
    let mut app = demo_app();
    app.update(Event::info("HIDDEN_POPUP_SENTINEL"));
    let lines = render(&mut app, 50, 12);
    let screen = lines.join("\n");
    assert!(screen.contains("Terminal too small"), "{screen}");
    assert!(!screen.contains("HIDDEN_POPUP_SENTINEL"));
    assert!(screen.contains("60×16"), "{screen}");
    assert!(screen.contains("press q to quit"), "{screen}");
}

#[test]
fn every_tab_renders_in_monochrome_and_ascii() {
    let mut app = demo_app();
    app.color = false;
    app.unicode = false;
    for tab in Tab::ALL {
        app.tab = tab;
        let lines = render(&mut app, 100, 30);
        assert_fits(&lines, 100);
        let borders = lines.iter().filter(|line| line.contains('|')).count();
        assert!(
            borders >= 2,
            "the ASCII frame lost its borders for {tab:?}:\n{lines:#?}"
        );
        assert_eq!(lines.len(), 30);
    }
}

#[test]
fn help_overlay_lists_the_global_keys() {
    let mut app = demo_app();
    app.update(key(ratatui::crossterm::event::KeyCode::Char('?')));
    let lines = render(&mut app, 100, 30);
    let screen = lines.join("\n");
    for expected in ["1..6", "TUN", "home", "quit", "scroll"] {
        assert!(screen.contains(expected), "help lost {expected}:\n{screen}");
    }
}

#[test]
fn quitting_with_a_running_core_asks_first() {
    let mut app = demo_app();
    let commands = app.update(key(ratatui::crossterm::event::KeyCode::Char('q')));
    assert!(commands.is_empty(), "quitting must ask when a core runs");
    assert!(matches!(
        app.overlay,
        Some(mihomo_tui::app::Overlay::Confirm(_))
    ));
    app.update(key(ratatui::crossterm::event::KeyCode::Enter));
    assert!(app.should_quit);
}
#[test]
fn the_tab_row_replaces_the_global_header() {
    // The first row is navigation, not a title banner; the body starts right
    // below it, which buys every tab one more content row.
    for tab in Tab::ALL {
        let mut app = demo_app();
        app.tab = tab;
        let lines = render(&mut app, 120, 30);
        assert!(lines[0].contains("Home"), "{tab:?}: {}", lines[0]);
        assert!(
            !lines[0].contains("mihomo-tui"),
            "the product name banner is gone: {}",
            lines[0]
        );
        assert_eq!(lines.len(), 30);
    }
    // Core state survives as a compact, textual indicator on the other tabs,
    // and the mode joins it only when the wide row still fits every label.
    let mut app = demo_app();
    app.tab = Tab::Proxies;
    let wide = render(&mut app, 120, 16);
    assert!(wide[0].ends_with("CORE RUN · rule"), "{}", wide[0]);
    let narrow = render(&mut app, 60, 16);
    assert!(narrow[0].ends_with("CORE RUN"), "{}", narrow[0]);
    // Home shows the same facts in its own cards, so its row stays quiet.
    app.tab = Tab::Home;
    let home = render(&mut app, 120, 16);
    assert!(!home[0].contains("CORE"), "{}", home[0]);
    // Work in flight is louder than the settled state and shows everywhere.
    app.tab = Tab::Home;
    app.busy = Some("starting core".into());
    let busy = render(&mut app, 60, 16);
    assert!(busy[0].contains("WORKING"), "{}", busy[0]);
}
