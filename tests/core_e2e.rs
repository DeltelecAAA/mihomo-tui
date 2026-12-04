//! End-to-end test against a real mihomo binary.
//!
//! The test is skipped unless `MIHOMO_TUI_CORE` points at a mihomo executable:
//!
//! ```text
//! MIHOMO_TUI_CORE=C:\path\to\mihomo.exe cargo test --test core_e2e -- --nocapture
//! ```
//!
//! It drives the controller exactly like the terminal UI does — start the core,
//! pick a node, run latency tests, switch modes, add a subscription from a local
//! HTTP server, apply it and stop the core — and asserts on the resulting event
//! stream. Without `MIHOMO_TUI_TEST_URL` the test is self-contained: latency
//! tests and the subscription download hit a server started by the test itself.

use std::path::PathBuf;
use std::time::Duration;

use mihomo_tui::controller::Controller;
use mihomo_tui::model::{Catalog, Mode, Traffic};
use mihomo_tui::paths::Paths;
use mihomo_tui::profile::ProfileStore;
use mihomo_tui::protocol::{Command, CoreState, Event, Tab};
use mihomo_tui::settings::Settings;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

const BASE_PROFILE: &str = r#"
mixed-port: 1234
proxies: []
proxy-groups:
  - name: MANUAL
    type: select
    proxies: [DIRECT, REJECT]
  - name: AUTO
    type: url-test
    url: {test_url}
    interval: 3600
    proxies: [DIRECT]
rules:
  - MATCH,MANUAL
"#;

const SECOND_PROFILE: &str = r#"
proxies: []
proxy-groups:
  - name: SECOND
    type: select
    proxies: [DIRECT, REJECT]
rules:
  - MATCH,SECOND
"#;

fn core_binary() -> Option<PathBuf> {
    let path = std::env::var_os("MIHOMO_TUI_CORE").map(PathBuf::from)?;
    path.is_file().then_some(path)
}

async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

/// A self-contained test HTTP server used by the latency tests and by the
/// subscription download.
///
/// * `/generate_204` — answers `204 No Content` and keeps the connection open
///   for the extra requests mihomo's health check makes.
/// * `/sub` — serves a Clash profile with `subscription-userinfo`,
///   `profile-update-interval` and `content-disposition` headers, then closes.
async fn spawn_test_server(subscription: String) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let body = subscription.clone();
            tokio::spawn(async move {
                let mut pending = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let Ok(read) = socket.read(&mut chunk).await else {
                        return;
                    };
                    if read == 0 {
                        let _ = socket.shutdown().await;
                        return;
                    }
                    pending.extend_from_slice(&chunk[..read]);
                    while let Some(end) = headers_end(&pending) {
                        let request = String::from_utf8_lossy(&pending[..end]).to_string();
                        pending.drain(..end);
                        if request.contains("/sub") {
                            let response = format!(
                                "HTTP/1.1 200 OK\r\n\
                                 Content-Type: application/yaml\r\n\
                                 Content-Length: {}\r\n\
                                 subscription-userinfo: upload=1024; download=2048; total=107374182400; expire=1900000000\r\n\
                                 profile-update-interval: 24\r\n\
                                 content-disposition: attachment; filename=\"second.yaml\"\r\n\
                                 Connection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = socket.write_all(response.as_bytes()).await;
                            let _ = socket.shutdown().await;
                            return;
                        }
                        let response = b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n";
                        if socket.write_all(response).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });
    port
}

fn headers_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| index + 4)
}

async fn wait_for<F>(
    events: &mut mpsc::UnboundedReceiver<Event>,
    what: &str,
    mut predicate: F,
) -> Event
where
    F: FnMut(&Event) -> bool,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(25);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for {what}");
        match tokio::time::timeout(remaining, events.recv()).await {
            Ok(Some(event)) => {
                if predicate(&event) {
                    return event;
                }
            }
            Ok(None) => panic!("controller stopped while waiting for {what}"),
            Err(_) => panic!("timed out waiting for {what}"),
        }
    }
}

fn group_now(catalog: &Catalog, name: &str) -> Option<String> {
    catalog
        .groups
        .iter()
        .find(|group| group.name == name)
        .and_then(|group| group.now.clone())
}

#[tokio::test]
async fn core_lifecycle_against_real_mihomo() {
    let Some(binary) = core_binary() else {
        eprintln!("skipping: set MIHOMO_TUI_CORE to a mihomo binary");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::with_root(dir.path());
    paths.ensure_dirs().unwrap();

    // A local server keeps the test independent of the network; the override
    // lets a developer point the latency tests at a real endpoint.
    let mut local_port = None;
    let test_target = match std::env::var("MIHOMO_TUI_TEST_URL") {
        Ok(url) => url,
        Err(_) => {
            let port = spawn_test_server(SECOND_PROFILE.to_string()).await;
            local_port = Some(port);
            format!("http://127.0.0.1:{port}/generate_204")
        }
    };

    let settings = Settings {
        core_path: Some(binary.clone()),
        mixed_port: free_port().await,
        api_port: free_port().await,
        secret: "e2e-secret".into(),
        auto_start_core: false,
        test_url: test_target.clone(),
        test_timeout_ms: 4000,
        ..Settings::default()
    };
    settings.save(&paths.settings_file).unwrap();

    let profile_body = BASE_PROFILE.replace("{test_url}", &test_target);
    let mut store = ProfileStore::load(&paths).unwrap();
    store
        .create_remote(
            "e2e".into(),
            "https://example.invalid/sub".into(),
            &profile_body,
            Traffic::default(),
            None,
            None,
        )
        .unwrap();

    let (command_tx, command_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (work_tx, work_rx) = mpsc::unbounded_channel();
    let controller = Controller::new(paths.clone(), settings.clone(), store, event_tx, work_tx);
    let handle = tokio::spawn(controller.run(command_rx, work_rx));

    wait_for(&mut event_rx, "initial settings", |event| {
        matches!(event, Event::Settings(_))
    })
    .await;

    command_tx.send(Command::TabChanged(Tab::Proxies)).unwrap();
    command_tx.send(Command::StartCore).unwrap();

    let status = wait_for(
        &mut event_rx,
        "core running",
        |event| matches!(event, Event::Core(status) if status.state == CoreState::Running),
    )
    .await;
    let Event::Core(status) = status else {
        unreachable!()
    };
    assert!(status.api_ready, "API should be ready: {status:?}");
    assert!(
        status
            .version
            .as_deref()
            .is_some_and(|version| version.contains("mihomo")),
        "unexpected version: {:?}",
        status.version
    );
    println!("core running: {:?} pid {:?}", status.version, status.pid);

    let catalog = wait_for(&mut event_rx, "catalog", |event| {
        matches!(event, Event::Catalog(_))
    })
    .await;
    let Event::Catalog(catalog) = catalog else {
        unreachable!()
    };
    let names: Vec<&str> = catalog
        .groups
        .iter()
        .map(|group| group.name.as_str())
        .collect();
    println!("groups: {names:?}");
    assert!(names.contains(&"MANUAL"));
    assert!(names.contains(&"AUTO"));
    assert_eq!(group_now(&catalog, "MANUAL").as_deref(), Some("DIRECT"));

    command_tx
        .send(Command::SelectNode {
            group: "MANUAL".into(),
            node: "REJECT".into(),
        })
        .unwrap();
    wait_for(&mut event_rx, "selection", |event| match event {
        Event::Catalog(catalog) => group_now(catalog, "MANUAL").as_deref() == Some("REJECT"),
        _ => false,
    })
    .await;
    println!("selected MANUAL -> REJECT");

    command_tx
        .send(Command::TestNode {
            name: "DIRECT".into(),
            provider: None,
        })
        .unwrap();
    let event = wait_for(
        &mut event_rx,
        "node delay",
        |event| matches!(event, Event::NodeDelay { name, .. } if name == "DIRECT"),
    )
    .await;
    let Event::NodeDelay { delay, .. } = event else {
        unreachable!()
    };
    assert!(delay > 0, "DIRECT should reach the test server");
    println!("DIRECT delay: {delay} ms");

    for group in ["MANUAL", "AUTO"] {
        command_tx
            .send(Command::TestGroup {
                group: group.to_string(),
            })
            .unwrap();
        let event = wait_for(&mut event_rx, "group delay", |event| match event {
            Event::GroupDelay { group: tested, .. } => tested == group,
            _ => false,
        })
        .await;
        let Event::GroupDelay { delays, .. } = event else {
            unreachable!()
        };
        assert!(
            delays
                .iter()
                .any(|(name, delay)| name == "DIRECT" && *delay > 0),
            "DIRECT should be reachable in {group}: {delays:?}"
        );
        println!("{group} delays: {delays:?}");
    }

    for mode in [Mode::Global, Mode::Direct, Mode::Rule] {
        command_tx.send(Command::SetMode(mode)).unwrap();
        wait_for(
            &mut event_rx,
            "mode change",
            |event| matches!(event, Event::Mode(current) if *current == mode),
        )
        .await;
    }
    println!("mode switching works");

    command_tx.send(Command::RefreshConnections).unwrap();
    let event = wait_for(&mut event_rx, "connections", |event| {
        matches!(event, Event::Connections(_))
    })
    .await;
    let Event::Connections(items) = event else {
        unreachable!()
    };
    assert!(items.is_empty(), "mihomo sends null for an empty list");
    println!("connections endpoint decodes");

    // Adding a subscription exercises the download, the header parsing and the
    // profile store; applying it exercises config generation and hot reload.
    if let Some(port) = local_port {
        command_tx
            .send(Command::AddSubscription {
                url: format!("http://127.0.0.1:{port}/sub"),
                name: None,
            })
            .unwrap();
        let event = wait_for(&mut event_rx, "subscription added", |event| match event {
            Event::Profiles { items, .. } => items.len() == 2,
            _ => false,
        })
        .await;
        let Event::Profiles { items, .. } = event else {
            unreachable!()
        };
        let added = items.last().unwrap();
        assert_eq!(added.name, "second", "name comes from content-disposition");
        assert_eq!(added.traffic.total, 107_374_182_400);
        assert_eq!(added.traffic.download, 2048);
        assert_eq!(added.interval_hours, Some(24));
        println!(
            "added subscription: {} · {} bytes of quota",
            added.name, added.traffic.total
        );

        command_tx
            .send(Command::ApplyProfile {
                uid: added.uid.clone(),
            })
            .unwrap();
        let catalog = wait_for(&mut event_rx, "reloaded catalog", |event| match event {
            Event::Catalog(catalog) => catalog.groups.iter().any(|group| group.name == "SECOND"),
            _ => false,
        })
        .await;
        let Event::Catalog(catalog) = catalog else {
            unreachable!()
        };
        assert_eq!(group_now(&catalog, "SECOND").as_deref(), Some("DIRECT"));
        println!("hot reload applied the second profile");
    }

    command_tx.send(Command::StopCore).unwrap();
    wait_for(
        &mut event_rx,
        "core stopped",
        |event| matches!(event, Event::Core(status) if status.state == CoreState::Stopped),
    )
    .await;
    let probe = mihomo_tui::controller::probe_api(&settings).await;
    assert!(probe.is_none(), "the API should be gone after StopCore");
    println!("core stopped");

    command_tx.send(Command::Quit { stop_core: true }).unwrap();
    let left_running = tokio::time::timeout(Duration::from_secs(10), handle)
        .await
        .expect("the controller should exit")
        .expect("the controller task panicked");
    assert!(!left_running);
    println!("e2e complete");
}
