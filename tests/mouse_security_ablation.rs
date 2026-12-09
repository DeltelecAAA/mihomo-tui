//! Integration tests covering mouse interaction, security hardening, and
//! multi-factor ablation matrices.

use std::collections::BTreeMap;
use std::sync::Arc;

use mihomo_tui::app::{App, Hit, Overlay, Pane};
use mihomo_tui::model::{Catalog, Connection, Metadata, Mode};
use mihomo_tui::ownership::{CoreLock, Started};
use mihomo_tui::paths::Paths;
use mihomo_tui::profile::ProfileStore;
use mihomo_tui::protocol::{Command, CoreState, CoreStatus, Event, MouseAction, MouseEvent, Tab};
use mihomo_tui::runtime_config;
use mihomo_tui::settings::{SettingCard, SettingField, Settings, new_secret};
use mihomo_tui::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::json;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn render(app: &mut App, width: u16, height: u16) -> String {
    app.update(Event::Resize { width, height });
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui::draw(frame, app)).unwrap();
    ui::screen_lines(terminal.backend().buffer()).join("\n")
}

fn app_with_core() -> App {
    let mut app = App::new(Settings::default(), vec![], None, true, true);
    app.update(Event::Core(CoreStatus {
        state: CoreState::Running,
        api_ready: true,
        ..CoreStatus::stopped()
    }));
    let raw = json!({
        "proxies": {
            "Proxy": { "type": "Selector", "now": "HK-01", "all": ["HK-01", "JP-02", "SG-03", "US-04"] },
            "Auto": { "type": "URLTest", "now": "JP-02", "all": ["HK-01", "JP-02"] },
            "HK-01": { "type": "Shadowsocks", "history": [{"delay": 32}] },
            "JP-02": { "type": "Trojan", "history": [{"delay": 68}] },
            "SG-03": { "type": "Vmess", "history": [{"delay": 110}] },
            "US-04": { "type": "Hysteria2", "history": [{"delay": 190}] },
        }
    });
    let catalog = Catalog::parse(&raw, None).unwrap();
    app.update(Event::Catalog(Arc::new(catalog)));
    app
}

fn sample_connections() -> Vec<Connection> {
    vec![
        Connection {
            id: "c1".into(),
            metadata: Metadata {
                host: "api.github.com".into(),
                destination_port: "443".into(),
                network: "tcp".into(),
                kind: "HTTPS".into(),
                source_ip: "127.0.0.1".into(),
                source_port: "50000".into(),
                ..Metadata::default()
            },
            chains: vec!["Proxy".into(), "HK-01".into()],
            rule: "MATCH".into(),
            rule_payload: String::new(),
            upload: 1024,
            download: 8192,
            start: chrono::Utc::now().to_rfc3339(),
        },
        Connection {
            id: "c2".into(),
            metadata: Metadata {
                host: "example.com".into(),
                destination_port: "443".into(),
                network: "tcp".into(),
                kind: "HTTPS".into(),
                source_ip: "127.0.0.1".into(),
                source_port: "50001".into(),
                ..Metadata::default()
            },
            chains: vec!["Proxy".into(), "JP-02".into()],
            rule: "DOMAIN".into(),
            rule_payload: "example.com".into(),
            upload: 512,
            download: 4096,
            start: chrono::Utc::now().to_rfc3339(),
        },
    ]
}

// ============================================================================
// 1. Mouse interaction tests
// ============================================================================

#[test]
fn connections_click_skips_table_header_row() {
    let mut app = app_with_core();
    app.update(Event::Key(key(KeyCode::Char('4'))));
    app.update(Event::Connections(sample_connections()));
    render(&mut app, 110, 26);

    let (row0_rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::Connection(0)))
        .copied()
        .expect("connection row 0 hit must exist");
    let (row1_rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::Connection(1)))
        .copied()
        .expect("connection row 1 hit must exist");

    // Clicking the header row above row 0 must not hit Connection(0).
    let header_y = row0_rect.y.saturating_sub(1);
    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: row1_rect.x + 1,
        row: row1_rect.y,
    }));
    assert_eq!(app.connections.cursor(), 1);

    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: row0_rect.x + 1,
        row: header_y,
    }));
    assert_eq!(
        app.connections.cursor(),
        1,
        "clicking the header row must not select row 0"
    );
}

#[test]
fn settings_cross_card_click_switches_card_and_row() {
    let mut app = app_with_core();
    app.update(Event::Key(key(KeyCode::Char('6'))));
    render(&mut app, 110, 45);
    let start_card = app.settings_tab.card;
    let target_card = if start_card == SettingCard::Kernel {
        SettingCard::System
    } else {
        SettingCard::Kernel
    };

    let (rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::SettingRow(card, 1) if *card == target_card))
        .copied()
        .expect("target card row 1 must be visible at height 45");

    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: rect.x + 2,
        row: rect.y,
    }));
    assert_eq!(app.settings_tab.card, target_card);
    assert_eq!(app.settings_tab.item, 1);
}

#[test]
fn settings_dropdown_click_applies_choice() {
    let mut app = app_with_core();
    app.update(Event::Key(key(KeyCode::Char('6'))));
    let idx = SettingCard::Kernel
        .fields()
        .iter()
        .position(|f| *f == SettingField::LogLevel)
        .unwrap();
    app.settings_tab.card = SettingCard::Kernel;
    app.settings_tab.item = idx;
    app.update(Event::Key(key(KeyCode::Enter)));
    assert!(app.settings_tab.choosing.is_some());
    render(&mut app, 110, 32);

    let (opt_rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::ChoiceOption(0)))
        .copied()
        .expect("dropdown choice option 0 hit must be registered");

    let cmds = app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: opt_rect.x + 1,
        row: opt_rect.y,
    }));
    assert!(app.settings_tab.choosing.is_none());
    assert!(
        cmds.iter().any(|c| matches!(c, Command::SaveSettings(_))),
        "clicking a dropdown option must save settings"
    );
}

#[test]
fn tab_bar_wheel_cycles_tabs() {
    let mut app = app_with_core();
    render(&mut app, 110, 26);
    assert_eq!(app.tab, Tab::Home);

    let (tab_rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::Tab(Tab::Home)))
        .copied()
        .unwrap();

    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::ScrollDown,
        column: tab_rect.x + 1,
        row: tab_rect.y,
    }));
    assert_eq!(app.tab, Tab::Proxies);

    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::ScrollUp,
        column: tab_rect.x + 1,
        row: tab_rect.y,
    }));
    assert_eq!(app.tab, Tab::Home);
}

#[test]
fn proxies_wheel_follows_hovered_pane() {
    let mut app = app_with_core();
    app.update(Event::Key(key(KeyCode::Char('2'))));
    render(&mut app, 120, 28);
    assert_eq!(app.proxies.focus, Pane::Groups);

    let (node_rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::Node(0)))
        .copied()
        .expect("node hit must exist in wide layout");

    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::ScrollDown,
        column: node_rect.x + 1,
        row: node_rect.y,
    }));
    assert_eq!(app.proxies.focus, Pane::Nodes);
    assert!(app.proxies.node_cursor() > 0);
}

#[test]
fn home_wheel_scrolls_and_clamps() {
    let mut app = app_with_core();
    render(&mut app, 72, 18);
    assert_eq!(app.home_scroll, 0);

    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::ScrollDown,
        column: 10,
        row: 5,
    }));
    assert_eq!(app.home_scroll, 3);

    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::ScrollUp,
        column: 10,
        row: 5,
    }));
    assert_eq!(app.home_scroll, 0);
}

#[test]
fn modal_mode_picker_and_confirm_mouse_interaction() {
    let mut app = app_with_core();
    app.update(Event::Key(key(KeyCode::Char('M'))));
    assert!(matches!(app.overlay, Some(Overlay::ModePicker { .. })));
    render(&mut app, 100, 26);

    let (opt1, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::ModeOption(1)))
        .copied()
        .expect("ModeOption(1) must be registered");
    let cmds = app.update(Event::Mouse(MouseEvent {
        action: MouseAction::DoubleClick,
        column: opt1.x + 1,
        row: opt1.y,
    }));
    assert!(app.overlay.is_none());
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Command::SetMode(Mode::Global)))
    );

    app.update(Event::Key(key(KeyCode::Char('q'))));
    assert!(matches!(app.overlay, Some(Overlay::Confirm(_))));
    render(&mut app, 100, 26);

    let (cancel_rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::ConfirmCancel))
        .copied()
        .expect("ConfirmCancel hit must be registered");
    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: cancel_rect.x + 1,
        row: cancel_rect.y,
    }));
    assert!(app.overlay.is_none());
}

#[test]
fn help_modal_wheel_and_paging_clamp() {
    let mut app = app_with_core();
    render(&mut app, 80, 20);
    app.update(Event::Key(key(KeyCode::Char('?'))));
    assert!(matches!(app.overlay, Some(Overlay::Help { scroll: 0 })));

    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::ScrollDown,
        column: 40,
        row: 10,
    }));
    let scrolled = match app.overlay {
        Some(Overlay::Help { scroll }) => scroll,
        _ => panic!("expected Help overlay"),
    };
    assert!(scrolled > 0);

    app.update(Event::Key(key(KeyCode::Char('G'))));
    let at_end = match app.overlay {
        Some(Overlay::Help { scroll }) => scroll,
        _ => panic!("expected Help overlay"),
    };
    app.update(Event::Key(key(KeyCode::Char('j'))));
    let after_extra_j = match app.overlay {
        Some(Overlay::Help { scroll }) => scroll,
        _ => panic!("expected Help overlay"),
    };
    assert_eq!(at_end, after_extra_j, "scroll must clamp at max_scroll");

    app.update(Event::Key(key(KeyCode::Char('g'))));
    assert!(matches!(app.overlay, Some(Overlay::Help { scroll: 0 })));
}

// ============================================================================
// 2. Security hardening tests
// ============================================================================

#[cfg(unix)]
#[test]
fn unix_private_writes_enforce_0600_mode() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::with_root(dir.path());
    paths.ensure_dirs().unwrap();

    let settings = Settings::default();
    settings.save(&paths.settings_file).unwrap();

    let mut store = ProfileStore::load(&paths).unwrap();
    let yaml = "proxies: []\nproxy-groups: []\nrules:\n  - MATCH,DIRECT\n";
    let profile = store
        .create_local("sec-test".into(), "/tmp/src.yaml".into(), yaml)
        .unwrap();

    runtime_config::write(&paths, &settings, yaml, "sec-test").unwrap();

    let lock = CoreLock {
        pid: std::process::id(),
        started_at: 1_700_000_000,
        api: "127.0.0.1:9090".into(),
        secret: settings.secret.clone(),
        started: Started::Detached,
        config_sha: "abc".into(),
        sysproxy_owned: false,
    };
    lock.save(&paths.root).unwrap();

    let sensitive_files = [
        paths.settings_file.clone(),
        paths.index_file.clone(),
        paths.profiles.join(&profile.file),
        paths.runtime_config.clone(),
        CoreLock::path(&paths.root),
    ];
    for file in sensitive_files {
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode,
            0o600,
            "{} must be owner-only (0600), got {mode:o}",
            file.display()
        );
    }
}

#[test]
fn profile_store_blocks_path_traversal() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::with_root(dir.path());
    paths.ensure_dirs().unwrap();

    let outside = dir.path().join("secret.txt");
    std::fs::write(&outside, "DO_NOT_TOUCH").unwrap();

    let tampered_index = r#"
selected: evil
profiles:
  - uid: evil
    name: evil
    kind: local
    file: ../secret.txt
"#;
    std::fs::write(&paths.index_file, tampered_index).unwrap();

    let store = ProfileStore::load(&paths).unwrap();
    assert!(
        store.is_empty(),
        "path-traversal entries in profiles.yaml must be filtered out on load"
    );
    assert!(outside.is_file(), "outside file must remain untouched");
}

#[test]
fn runtime_config_blocks_yaml_header_injection() {
    let settings = Settings::default();
    let yaml = "proxies: []\nproxy-groups: []\nrules:\n  - MATCH,DIRECT\n";
    let malicious_name = "good\"\nallow-lan: true\nsecret: hacked\n#";
    let generated = runtime_config::build(yaml, &settings, malicious_name).unwrap();
    let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_str(&generated).unwrap();
    assert_eq!(parsed["allow-lan"].as_bool(), Some(false));
    assert_eq!(parsed["secret"].as_str(), Some(settings.secret.as_str()));
}

#[test]
fn new_secret_is_high_entropy_hex() {
    let mut seen = BTreeMap::new();
    for _ in 0..32 {
        let s = new_secret();
        assert_eq!(s.len(), 16);
        assert!(s.chars().all(|c| c.is_ascii_hexdigit()));
        *seen.entry(s).or_insert(0usize) += 1;
    }
    assert_eq!(seen.len(), 32, "32 generated secrets must be unique");
}

// ============================================================================
// 3. Ablation tests (消融测试)
// ============================================================================

#[test]
fn ablation_color_and_unicode_matrix() {
    for color in [true, false] {
        for unicode in [true, false] {
            let mut app = App::new(Settings::default(), vec![], None, unicode, color);
            app.update(Event::Core(CoreStatus {
                state: CoreState::Running,
                api_ready: true,
                ..CoreStatus::stopped()
            }));
            for tab in Tab::ALL {
                app.tab = tab;
                let wide = render(&mut app, 100, 28);
                let narrow = render(&mut app, 60, 16);
                assert!(!wide.trim().is_empty());
                assert!(!narrow.trim().is_empty());
            }
        }
    }
}

#[test]
fn ablation_languages_and_viewport_sizes() {
    let viewports = [(52, 14), (60, 16), (92, 24), (140, 40)];
    for lang in ["en", "zh-CN", "ja"] {
        mihomo_tui::i18n::set_lang(lang);
        let mut app = app_with_core();
        for (w, h) in viewports {
            for tab in Tab::ALL {
                app.tab = tab;
                let screen = render(&mut app, w, h);
                assert!(!screen.trim().is_empty(), "{lang} {w}x{h} {tab:?}");
            }
        }
    }
    mihomo_tui::i18n::set_lang("en");
}

#[test]
fn ablation_mouse_modal_isolation() {
    let mut app_no_modal = app_with_core();
    render(&mut app_no_modal, 100, 26);
    let (tab_rect, _) = app_no_modal
        .hits
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::Tab(Tab::Proxies)))
        .copied()
        .unwrap();
    app_no_modal.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: tab_rect.x + 1,
        row: tab_rect.y,
    }));
    assert_eq!(app_no_modal.tab, Tab::Proxies);

    let mut app_modal = app_with_core();
    app_modal.update(Event::Key(key(KeyCode::Char('?'))));
    render(&mut app_modal, 100, 26);
    let cmds = app_modal.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: tab_rect.x + 1,
        row: tab_rect.y,
    }));
    assert_eq!(app_modal.tab, Tab::Home);
    assert!(cmds.is_empty());
}

#[test]
fn ablation_runtime_config_control_plane() {
    let base_yaml = "\
proxies:
  - name: demo
    type: ss
    server: 1.1.1.1
    port: 443
    cipher: aes-128-gcm
    password: pass
proxy-groups:
  - name: Proxy
    type: select
    proxies: [demo]
rules:
  - MATCH,Proxy
custom-user-flag: keep-me
";
    for ipv6 in [None, Some(true), Some(false)] {
        for tun in [false, true] {
            for dns_enabled in [false, true] {
                let mut settings = Settings {
                    ipv6,
                    tun,
                    ..Settings::default()
                };
                settings.dns.enabled = dns_enabled;
                let out = runtime_config::build(base_yaml, &settings, "ablation").unwrap();
                let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
                assert_eq!(parsed["custom-user-flag"].as_str(), Some("keep-me"));
                assert_eq!(parsed["ipv6"].as_bool(), ipv6);
                if tun {
                    assert_eq!(parsed["tun"]["enable"].as_bool(), Some(true));
                    assert_eq!(
                        parsed["dns"]["enable"].as_bool(),
                        Some(true),
                        "TUN must always have working DNS"
                    );
                }
            }
        }
    }
}

#[test]
fn y_key_copies_focused_item_and_skips_secret() {
    use mihomo_tui::model::{LogLevel, LogLine};

    let mut app = app_with_core();

    // 1. Proxies node name
    app.tab = Tab::Proxies;
    app.proxies.focus = Pane::Nodes;
    app.proxies.nodes.select(Some(1));
    let cmds = app.update(Event::Key(key(KeyCode::Char('y'))));
    assert!(
        matches!(cmds.as_slice(), [Command::CopyText(text)] if text == "JP-02"),
        "expected JP-02 copy command, got {cmds:?}"
    );

    // 2. Connections host:port
    app.tab = Tab::Connections;
    app.update(Event::Connections(sample_connections()));
    app.connections.state.select(Some(0));
    let expected_target = app.visible_connections()[0].target();
    let cmds = app.update(Event::Key(key(KeyCode::Char('y'))));
    assert!(
        matches!(cmds.as_slice(), [Command::CopyText(text)] if text == &expected_target),
        "expected connection target copy ({expected_target}), got {cmds:?}"
    );

    // 3. Logs line text
    app.tab = Tab::Logs;
    app.update(Event::Log(LogLine::app(
        LogLevel::Info,
        "upstream handshake succeeded",
    )));
    let cmds = app.update(Event::Key(key(KeyCode::Char('y'))));
    assert!(
        matches!(cmds.as_slice(), [Command::CopyText(text)] if text == "upstream handshake succeeded"),
        "expected log line copy, got {cmds:?}"
    );

    // 4. Settings: non-secret copies, SettingField::Secret MUST NOT copy
    app.tab = Tab::Settings;
    app.settings_tab.card = SettingCard::Kernel;
    app.settings_tab.item = SettingCard::Kernel
        .fields()
        .iter()
        .position(|f| *f == SettingField::MixedPort)
        .unwrap();
    let cmds = app.update(Event::Key(key(KeyCode::Char('y'))));
    assert!(
        matches!(cmds.as_slice(), [Command::CopyText(text)] if !text.is_empty()),
        "expected MixedPort value copy, got {cmds:?}"
    );

    app.settings_tab.item = SettingCard::Kernel
        .fields()
        .iter()
        .position(|f| *f == SettingField::Secret)
        .unwrap();
    let cmds = app.update(Event::Key(key(KeyCode::Char('y'))));
    assert!(
        cmds.is_empty(),
        "masked SettingField::Secret must never be copied in plain text, got {cmds:?}"
    );

    // 5. Info modal body copy
    app.overlay = Some(Overlay::Info {
        title: "Details".into(),
        body: "effective runtime config".into(),
        scroll: 0,
    });
    let cmds = app.update(Event::Key(key(KeyCode::Char('y'))));
    assert!(
        matches!(cmds.as_slice(), [Command::CopyText(text)] if text == "effective runtime config"),
        "expected Info overlay body copy, got {cmds:?}"
    );
}

#[test]
fn right_click_selects_and_copies_item() {
    let mut app = app_with_core();
    app.tab = Tab::Proxies;
    render(&mut app, 100, 30);

    let (rect, _) = app
        .hits
        .iter()
        .find(|(_, hit)| *hit == Hit::Node(1))
        .copied()
        .expect("Hit::Node(1) must be registered");
    let cmds = app.update(Event::Mouse(MouseEvent {
        action: MouseAction::RightClick,
        column: rect.x + 1,
        row: rect.y,
    }));
    assert_eq!(app.proxies.focus, Pane::Nodes);
    assert_eq!(app.proxies.nodes.selected(), Some(1));
    assert!(
        matches!(cmds.as_slice(), [Command::CopyText(text)] if text == "JP-02"),
        "right-click should select and copy JP-02, got {cmds:?}"
    );
}

#[test]
fn drag_selection_extracts_chrome_free_text() {
    use mihomo_tui::ui::theme::Theme;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    // 1. Theme::is_chrome identifies borders, braille, and cursor markers
    assert!(Theme::is_chrome("│"));
    assert!(Theme::is_chrome("─"));
    assert!(Theme::is_chrome("┌"));
    assert!(Theme::is_chrome("⣿"));
    assert!(Theme::is_chrome("›"));
    assert!(!Theme::is_chrome("A"));
    assert!(!Theme::is_chrome("中"));

    // 2. App drag state machine emits CopySelection on mouse Up
    let mut app = app_with_core();
    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: 2,
        row: 1,
    }));
    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Drag,
        column: 12,
        row: 2,
    }));
    assert_eq!(app.selection, Some(((2, 1), (12, 2))));
    let cmds = app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Up,
        column: 12,
        row: 2,
    }));
    assert_eq!(app.selection, None);
    assert!(matches!(
        cmds.as_slice(),
        [Command::CopySelection {
            start: (2, 1),
            end: (12, 2)
        }]
    ));

    // 3. ui::extract_selection strips borders/braille/markers in both forward & reverse drag
    let mut buf = Buffer::empty(Rect::new(0, 0, 24, 3));
    buf.set_string(
        0,
        0,
        "┌──────────────────────┐",
        ratatui::style::Style::default(),
    );
    buf.set_string(
        0,
        1,
        "│ › Tokyo-01  ⣿  42ms  │",
        ratatui::style::Style::default(),
    );
    buf.set_string(
        0,
        2,
        "└──────────────────────┘",
        ratatui::style::Style::default(),
    );

    let forward = ui::extract_selection(&buf, (0, 0), (23, 2));
    let reverse = ui::extract_selection(&buf, (23, 2), (0, 0));
    assert_eq!(forward, reverse);
    assert!(forward.contains("Tokyo-01"), "got: {forward:?}");
    assert!(forward.contains("42ms"), "got: {forward:?}");
    let mut cjk_buf = Buffer::empty(Rect::new(0, 0, 16, 1));
    cjk_buf.set_string(0, 0, "│ 主页  代理 │", ratatui::style::Style::default());
    let cjk = ui::extract_selection(&cjk_buf, (0, 0), (15, 0));
    assert_eq!(cjk, "主页  代理");
    assert!(
        !forward.contains('│')
            && !forward.contains('─')
            && !forward.contains('⣿')
            && !forward.contains('›')
    );
}

// =========================================================================
// Feature Pack v2 Tests (10 New Features)
// =========================================================================

#[test]
fn feature_01_rules_tab_filtering_and_route_simulation() {
    use mihomo_tui::model::{RuleEntry, match_rule};

    let rules = vec![
        RuleEntry {
            rule_type: "DOMAIN".into(),
            payload: "example.com".into(),
            proxy: "DIRECT".into(),
            size: -1,
        },
        RuleEntry {
            rule_type: "DOMAIN-SUFFIX".into(),
            payload: "github.com".into(),
            proxy: "Proxy".into(),
            size: -1,
        },
        RuleEntry {
            rule_type: "DOMAIN-KEYWORD".into(),
            payload: "google".into(),
            proxy: "US-Auto".into(),
            size: -1,
        },
        RuleEntry {
            rule_type: "IP-CIDR".into(),
            payload: "192.168.0.0/16".into(),
            proxy: "DIRECT".into(),
            size: -1,
        },
        RuleEntry {
            rule_type: "MATCH".into(),
            payload: String::new(),
            proxy: "Fallback".into(),
            size: -1,
        },
    ];

    assert_eq!(
        match_rule(&rules, "example.com").map(|(i, r)| (i, r.proxy.as_str())),
        Some((0, "DIRECT"))
    );
    assert_eq!(
        match_rule(&rules, "api.github.com").map(|(i, r)| (i, r.proxy.as_str())),
        Some((1, "Proxy"))
    );
    assert_eq!(
        match_rule(&rules, "mail.google.co.jp").map(|(i, r)| (i, r.proxy.as_str())),
        Some((2, "US-Auto"))
    );
    assert_eq!(
        match_rule(&rules, "192.168.10.5").map(|(i, r)| (i, r.proxy.as_str())),
        Some((3, "DIRECT"))
    );
    assert_eq!(
        match_rule(&rules, "unknown.invalid").map(|(i, r)| (i, r.proxy.as_str())),
        Some((4, "Fallback"))
    );

    let mut app = App::new(Settings::default(), Vec::new(), None, true, false);
    let cmds = app.update(Event::Key(key(KeyCode::Char('7'))));
    assert_eq!(app.tab, Tab::Rules);
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Command::TabChanged(Tab::Rules)))
    );
    app.update(Event::Rules(rules));
    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("github.com"),
        "Rules tab should render rules:\n{screen}"
    );

    // Route simulation via `t` dialog
    app.update(Event::Key(key(KeyCode::Char('t'))));
    for ch in "api.github.com".chars() {
        app.update(Event::Key(key(KeyCode::Char(ch))));
    }
    app.update(Event::Key(key(KeyCode::Enter)));
    let match_banner = app.rules.last_match.as_deref().unwrap_or("");
    assert!(
        match_banner.contains("Proxy"),
        "expected Proxy in match banner: {match_banner}"
    );
}

#[test]
fn feature_02_connections_grouping_and_batch_close() {
    use mihomo_tui::app::ConnectionsGroupBy;

    let mut app = app_with_core();
    app.tab = Tab::Connections;
    let mut conns = sample_connections();
    conns[0].metadata.process = Some("curl".into());
    conns[1].metadata.process = Some("curl".into());
    app.update(Event::Connections(conns));

    // Cycle to Process grouping with `v`
    app.update(Event::Key(key(KeyCode::Char('v'))));
    assert_eq!(app.connections.group_by, ConnectionsGroupBy::Process);
    let grouped = app.grouped_connections();
    assert_eq!(grouped.len(), 1);
    assert_eq!(grouped[0].count, 2);

    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("curl"),
        "Grouped connections view should show process name:\n{screen}"
    );

    // Batch close via `x`
    let cmds = app.update(Event::Key(key(KeyCode::Char('x'))));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Command::CloseConnections(ids) if ids.len() == 2)),
        "Expected CloseConnections with 2 ids, got {cmds:?}"
    );
}

#[test]
fn feature_03_proxies_alive_only_filter_and_delay_sparkline() {
    use mihomo_tui::model::delay_sparkline;

    assert!(!delay_sparkline(&[30, 150, 420], true).is_empty());
    assert!(!delay_sparkline(&[30, 150, 420], false).is_empty());
    assert_eq!(delay_sparkline(&[], true), "");

    let mut app = app_with_core();
    app.tab = Tab::Proxies;
    let raw = json!({
        "proxies": {
            "Proxy": { "type": "Selector", "now": "Alive-01", "all": ["Alive-01", "Dead-02"] },
            "Alive-01": { "type": "Trojan", "history": [{"delay": 52}, {"delay": 45}] },
            "Dead-02": { "type": "Trojan", "history": [{"delay": 0}] }
        }
    });
    let catalog = Catalog::parse(&raw, None).unwrap();
    app.update(Event::Catalog(Arc::new(catalog)));

    assert_eq!(app.visible_nodes().len(), 2);
    app.update(Event::Key(key(KeyCode::Char('a'))));
    assert!(app.proxies.only_alive);
    let alive = app.visible_nodes();
    assert_eq!(alive.len(), 1);
    assert_eq!(alive[0].name, "Alive-01");
}

#[test]
fn feature_04_remote_endpoint_switching_and_picker() {
    use mihomo_tui::settings::RemoteEndpoint;

    let mut settings = Settings::default();
    settings.endpoints.push(RemoteEndpoint {
        name: "router".into(),
        api_address: "192.168.1.1:9090".into(),
        secret: "router-secret".into(),
    });
    settings.active_endpoint = Some("router".into());
    assert_eq!(settings.api_base(), "http://192.168.1.1:9090");
    assert_eq!(settings.effective_secret(), "router-secret");

    let mut app = App::new(settings, Vec::new(), None, true, false);
    app.overlay = Some(Overlay::EndpointPicker { cursor: 0 });
    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains("router"),
        "EndpointPicker should list remote endpoint:\n{screen}"
    );

    // Selecting cursor 0 switches back to Local (None)
    let cmds = app.update(Event::Key(key(KeyCode::Enter)));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Command::SwitchEndpoint(None))),
        "Expected SwitchEndpoint(None), got {cmds:?}"
    );
}

#[test]
fn feature_05_config_diff_and_runtime_backup_rollback() {
    use mihomo_tui::runtime_config::{backup_runtime_config, diff_yaml, rollback_runtime_config};

    let old_yaml = "proxies:\n  - name: HK-01\n  - name: JP-01\nrules:\n  - MATCH,DIRECT\n";
    let new_yaml = "proxies:\n  - name: HK-01\n  - name: US-01\n  - name: SG-01\nrules:\n  - DOMAIN,a.com,Proxy\n  - MATCH,DIRECT\n";
    let diff = diff_yaml(old_yaml, new_yaml);
    assert_eq!(diff.added_proxies, 2);
    assert_eq!(diff.removed_proxies, 1);
    assert_eq!(diff.added_rules, 1);
    assert_eq!(diff.removed_rules, 0);

    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::with_root(dir.path().to_path_buf());
    paths.ensure_dirs().unwrap();
    std::fs::write(&paths.runtime_config, "port: 7890\n").unwrap();
    backup_runtime_config(&paths).unwrap();
    std::fs::write(&paths.runtime_config, "port: BROKEN\n").unwrap();
    assert!(rollback_runtime_config(&paths).unwrap());
    assert_eq!(
        std::fs::read_to_string(&paths.runtime_config).unwrap(),
        "port: 7890\n"
    );
}

#[test]
fn feature_06_logs_level_toggles_and_export() {
    use mihomo_tui::model::{LogLevel, LogLine, LogSource};

    let mut app = App::new(Settings::default(), Vec::new(), None, true, false);
    app.tab = Tab::Logs;
    app.update(Event::Log(LogLine {
        ts: "12:00:00".into(),
        level: LogLevel::Debug,
        source: LogSource::Core,
        text: "debug-msg".into(),
    }));
    app.update(Event::Log(LogLine {
        ts: "12:00:00".into(),
        level: LogLevel::Error,
        source: LogSource::Core,
        text: "error-msg".into(),
    }));
    assert_eq!(app.visible_logs().len(), 2);

    // Toggle debug off with `d`
    app.update(Event::Key(key(KeyCode::Char('d'))));
    assert!(!app.logs.levels[0]);
    assert_eq!(app.visible_logs().len(), 1);
    assert_eq!(app.visible_logs()[0].text, "error-msg");

    // Export visible logs via `E`
    let cmds = app.update(Event::Key(KeyEvent::new(
        KeyCode::Char('E'),
        KeyModifiers::SHIFT,
    )));
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            Command::ExportLogs(body) if body.contains("error-msg") && !body.contains("debug-msg")
        )),
        "Expected ExportLogs containing only visible logs, got {cmds:?}"
    );
}

#[test]
fn feature_07_command_palette_fuzzy_search_and_execute() {
    let mut app = App::new(Settings::default(), Vec::new(), None, true, false);
    app.update(Event::Key(key(KeyCode::Char(':'))));
    assert!(matches!(app.overlay, Some(Overlay::Palette { .. })));

    let screen = render(&mut app, 100, 30);
    assert!(
        screen.contains(mihomo_tui::i18n::t("palette.title")),
        "{screen}"
    );

    for ch in "rotate".chars() {
        app.update(Event::Key(key(KeyCode::Char(ch))));
    }
    let cmds = app.update(Event::Key(key(KeyCode::Enter)));
    assert!(app.overlay.is_none());
    assert!(
        cmds.iter().any(|c| matches!(c, Command::RotateSecret)),
        "Expected Command::RotateSecret from palette, got {cmds:?}"
    );
}

#[test]
fn feature_08_clickable_footer_and_middle_click_actions() {
    let mut app = app_with_core();
    app.tab = Tab::Home;
    render(&mut app, 100, 30);

    // Click `?` footer hint to open Help overlay
    let help_rect = app
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::FooterHint("?")).then_some(*r))
        .expect("FooterHint('?') should be registered");
    app.update(Event::Mouse(MouseEvent {
        action: MouseAction::Click,
        column: help_rect.x,
        row: help_rect.y,
    }));
    assert!(matches!(app.overlay, Some(Overlay::Help { .. })));

    // Middle-click on a connection closes it immediately
    app.overlay = None;
    app.tab = Tab::Connections;
    app.update(Event::Connections(sample_connections()));
    render(&mut app, 100, 30);
    let conn_rect = app
        .hits
        .iter()
        .find_map(|(r, h)| matches!(h, Hit::Connection(0)).then_some(*r))
        .expect("Connection(0) hit should be registered");
    let cmds = app.update(Event::Mouse(MouseEvent {
        action: MouseAction::MiddleClick,
        column: conn_rect.x,
        row: conn_rect.y,
    }));
    assert!(
        cmds.iter()
            .any(|c| matches!(c, Command::CloseConnection { id } if id == "c1" || id == "c2")),
        "Expected CloseConnection {{ id: \"c1\" }} on middle-click, got {cmds:?}"
    );
}

#[test]
fn feature_09_theme_presets_light_and_high_contrast() {
    use mihomo_tui::settings::ThemePreset;
    use mihomo_tui::ui::theme::Theme;

    let def = Theme::with_preset(true, true, ThemePreset::Default);
    let light = Theme::with_preset(true, true, ThemePreset::Light);
    let hc = Theme::with_preset(true, true, ThemePreset::HighContrast);
    assert_ne!(def.accent, light.accent);
    assert_ne!(light.accent, hc.accent);
    assert_eq!(ThemePreset::ALL.len(), 3);
}

#[test]
fn feature_10_subscription_security_audit_and_secret_rotation() {
    use mihomo_tui::runtime_config::audit_subscription_yaml;

    let risky = "allow-lan: true\nexternal-controller: 0.0.0.0:9090\nexternal-ui: /tmp/ui\nscript:\n  code: bad\n";
    let warnings = audit_subscription_yaml(risky);
    assert!(
        warnings.len() >= 4,
        "Expected at least 4 security warnings, got {warnings:?}"
    );

    let safe = "allow-lan: false\nproxies:\n  - name: safe-node\n    skip-cert-verify: false\n";
    assert!(audit_subscription_yaml(safe).is_empty());
}
