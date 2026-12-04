//! Render every tab with realistic sample data and print the frames.
//!
//! This is a documentation tool: it runs the real renderer (the same widgets and
//! layout code as the application) without needing a mihomo core or a network,
//! so the screenshots in the README can be regenerated at any time:
//!
//! ```text
//! cargo run --example screenshots > docs/screenshots.txt
//! ```

use std::sync::Arc;

use mihomo_tui::app::App;
use mihomo_tui::model::{Catalog, Connection, LogLevel, LogLine, Metadata, Mode, Traffic};
use mihomo_tui::profile::Profile;
use mihomo_tui::protocol::{CoreState, CoreStatus, Event, Tab, TrafficSample};
use mihomo_tui::settings::Settings;
use mihomo_tui::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const WIDTH: u16 = 120;
const HEIGHT: u16 = 30;

const CATALOG: &str = r#"{"proxies":{
  "节点选择":{"name":"节点选择","type":"Selector","all":["香港 01 · 专线 IPLC","日本 02 · 大阪","新加坡 03","DIRECT","REJECT","自动选择"],"now":"香港 01 · 专线 IPLC"},
  "自动选择":{"name":"自动选择","type":"URLTest","all":["香港 01 · 专线 IPLC","日本 02 · 大阪","新加坡 03"],"now":"香港 01 · 专线 IPLC","history":[{"delay":38}]},
  "故障转移":{"name":"故障转移","type":"Fallback","all":["日本 02 · 大阪","DIRECT"],"now":"日本 02 · 大阪"},
  "负载均衡":{"name":"负载均衡","type":"LoadBalance","all":["香港 01 · 专线 IPLC","日本 02 · 大阪"],"now":"香港 01 · 专线 IPLC"},
  "香港 01 · 专线 IPLC":{"name":"香港 01 · 专线 IPLC","type":"Vmess","history":[{"delay":38}]},
  "日本 02 · 大阪":{"name":"日本 02 · 大阪","type":"Trojan","history":[{"delay":96}]},
  "新加坡 03":{"name":"新加坡 03","type":"Hysteria2","history":[{"delay":512}]},
  "DIRECT":{"name":"DIRECT","type":"Direct"},
  "REJECT":{"name":"REJECT","type":"Reject"},
  "GLOBAL":{"name":"GLOBAL","type":"Selector","all":["节点选择","自动选择","故障转移","负载均衡","DIRECT"],"now":"节点选择"}
}}"#;

fn profile(uid: &str, name: &str, download: u64, total: u64, expire: u64, age: i64) -> Profile {
    Profile {
        uid: uid.into(),
        name: name.into(),
        file: format!("{uid}.yaml"),
        url: Some(format!("https://sub.{uid}.example/api/v1/client/subscribe")),
        updated_at: Some(mihomo_tui::model::unix_now() - age),
        interval_hours: Some(24),
        traffic: Traffic {
            upload: 512 * 1024 * 1024,
            download,
            total,
            expire,
        },
        ..Profile::default()
    }
}

fn connection(
    host: &str,
    chains: &[&str],
    download: u64,
    upload: u64,
    rule: &str,
    age_seconds: i64,
) -> Connection {
    Connection {
        id: format!("{host}-id"),
        metadata: Metadata {
            host: host.into(),
            destination_port: "443".into(),
            network: "tcp".into(),
            kind: "HTTPS".into(),
            source_ip: "127.0.0.1".into(),
            source_port: "52344".into(),
            ..Metadata::default()
        },
        upload,
        download,
        start: (chrono::Utc::now() - chrono::Duration::seconds(age_seconds)).to_rfc3339(),
        chains: chains.iter().map(|chain| chain.to_string()).collect(),
        rule: rule.into(),
        rule_payload: String::new(),
    }
}

fn demo_app() -> App {
    let profiles = vec![
        profile(
            "Rmain",
            "机场 A · 专业版",
            13 * 1024 * 1024 * 1024 + 700 * 1024 * 1024,
            100 * 1024 * 1024 * 1024,
            1_900_000_000,
            5400,
        ),
        profile(
            "Rbackup",
            "机场 B · 备用",
            800 * 1024 * 1024,
            0,
            0,
            86_400 * 3,
        ),
    ];
    let mut app = App::new(
        Settings {
            mixed_port: 7890,
            api_port: 9090,
            ..Settings::default()
        },
        profiles.clone(),
        Some("Rmain".into()),
        true,
        false,
    );
    app.set_data_root("~/.config/mihomo-tui");
    app.set_profiles_dir("~/.config/mihomo-tui/profiles");
    app.set_app_log("~/.config/mihomo-tui/logs/app.log");

    let catalog = Catalog::parse(&serde_json::from_str(CATALOG).unwrap(), None).unwrap();
    app.update(Event::Core(CoreStatus {
        state: CoreState::Running,
        pid: Some(4242),
        version: Some("mihomo v1.19.34".into()),
        api: Some("127.0.0.1:9090".into()),
        api_ready: true,
        error: None,
        started_at: Some(std::time::Instant::now() - std::time::Duration::from_secs(7_425)),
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
        up: 48 * 1024,
        down: 4 * 1024 * 1024 + 300 * 1024,
        total_up: 240 * 1024 * 1024,
        total_down: 9 * 1024 * 1024 * 1024,
        connections: 3,
        memory: 33 * 1024 * 1024,
    }));
    app.update(Event::Connections(vec![
        connection(
            "rr3---sn-4g5e6nez.googlevideo.com",
            &["香港 01 · 专线 IPLC", "节点选择"],
            9_400_000,
            640_000,
            "MATCH",
            754,
        ),
        connection(
            "api.github.com",
            &["DIRECT", "节点选择"],
            120_000,
            24_000,
            "GeoIP",
            42,
        ),
        connection(
            "chat.openai.com",
            &["日本 02 · 大阪", "自动选择"],
            420_000,
            64_000,
            "RuleSet",
            7_320,
        ),
    ]));
    app.update(Event::Log(LogLine::app(
        LogLevel::Info,
        "starting ~/.config/mihomo-tui/bin/mihomo",
    )));
    for line in [
        r#"time="2026-05-01T23:03:29+08:00" level=info msg="Start initial configuration in progress""#,
        r#"time="2026-05-01T23:03:29+08:00" level=info msg="RESTful API listening at: 127.0.0.1:9090""#,
        r#"time="2026-05-01T23:03:29+08:00" level=info msg="Mixed(http+socks) proxy listening at: 127.0.0.1:7890""#,
        r#"time="2026-05-01T23:03:31+08:00" level=warning msg="It is recommended to use HTTPS for group.url""#,
        r#"time="2026-05-01T23:03:33+08:00" level=info msg="[TCP] 127.0.0.1:52344 --> api.github.com:443 match GeoIP(DIRECT) using DIRECT""#,
        r#"time="2026-05-01T23:03:36+08:00" level=error msg="[TCP] dial 日本 02 · 大阪 (match RuleSet) failed: i/o timeout""#,
    ] {
        app.update(Event::Log(LogLine::core(line)));
    }
    app
}

fn render(app: &mut App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    ui::screen_lines(&buffer).join("\n")
}

fn print_frame(title: &str, app: &mut App, width: u16, height: u16) {
    println!("\n### {title}\n");
    println!("```text");
    println!("{}", render(app, width, height));
    println!("```");
}

fn main() {
    let mut app = demo_app();
    for (title, tab) in [
        ("Proxies", Tab::Proxies),
        ("Profiles", Tab::Profiles),
        ("Connections", Tab::Connections),
        ("Logs", Tab::Logs),
        ("Settings", Tab::Settings),
    ] {
        app.tab = tab;
        print_frame(title, &mut app, WIDTH, HEIGHT);
    }

    // The home page: four run-first left cards, fixed traffic and an egress IP.
    app.core.started_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(7_425));
    app.core.rules = 514;
    app.traffic.memory = 33 * 1024 * 1024;
    // Two minutes of synthetic history so the dot matrix has a real shape.
    for index in 0..120u64 {
        let phase = index as f64 / 9.0;
        let burst = ((index % 17) as f64 / 17.0).powi(2);
        let down = ((phase.sin().abs() * 3.6 + burst * 1.4 + 0.4) * 1_048_576.0) as u64;
        let up = (((index + 3) % 11) as f64 / 11.0 * 380_000.0 + 18_000.0) as u64;
        app.rates.push_back((down, up));
    }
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
    app.tab = Tab::Home;
    print_frame("Home (wide, two columns)", &mut app, WIDTH, HEIGHT);

    // The same page as a single column that scrolls.
    app.home_scroll = 0;
    print_frame("Home at 72 columns (one column, scrolls)", &mut app, 72, 22);
    app.home_scroll = 0;

    // The narrow fallback: one pane at a time, groups first.
    app.tab = Tab::Proxies;
    print_frame("Proxies at 72 columns (single pane)", &mut app, 72, 22);

    // The hard floor.
    print_frame("Too small (52×14)", &mut app, 52, 14);
}
