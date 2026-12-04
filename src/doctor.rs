//! `mihomo-tui doctor`: a non-interactive health check.
//!
//! Everything the TUI needs before it can be useful is reported here, so a
//! broken setup can be diagnosed without entering raw mode (and from scripts
//! or a CI job).

use std::io::Write;

use anyhow::Result;

use crate::controller;
use crate::core_process;
use crate::paths::{Paths, read_optional};
use crate::settings::{Settings, validate};

pub async fn run(paths: &Paths, settings: &Settings) -> Result<i32> {
    let mut out = std::io::stdout();
    let mut ok = true;
    let mut fail = false;

    let _ = writeln!(out, "mihomo-tui {}", env!("CARGO_PKG_VERSION"));

    let _ = writeln!(out, "{}", "─".repeat(60));

    let root = format!("{} ({})", paths.root.display(), paths.display_root());
    let _ = writeln!(out, "config dir     {root}");

    let problems = validate(settings);
    if problems.is_empty() {
        let _ = writeln!(out, "settings       ok · {}", settings.summary());
    } else {
        ok = false;
        let _ = writeln!(out, "settings       FAILED · {}", problems.join("; "));
    }

    match settings.resolve_core(paths) {
        Some(binary) => {
            let version = core_process::version(&binary)
                .await
                .unwrap_or_else(|err| format!("cannot report version ({err})"));
            let _ = writeln!(out, "core binary    {} · {version}", binary.display());
        }
        None => {
            fail = true;
            let _ = writeln!(
                out,
                "core binary    MISSING · put mihomo in {} or set the path in Settings",
                paths.root.join("bin").display()
            );
        }
    }

    match read_optional(&paths.runtime_config)? {
        Some(text) => {
            let _ = writeln!(
                out,
                "runtime config {} · {} bytes",
                paths.runtime_config.display(),
                text.len()
            );
        }
        None => {
            let _ = writeln!(
                out,
                "runtime config {} · not generated yet",
                paths.runtime_config.display()
            );
        }
    }

    // Geo databases: report what the current config needs and what is present.
    if let Some(text) = read_optional(&paths.runtime_config)? {
        match crate::geodata::analyze(&text) {
            Ok(needed) if needed.is_empty() => {
                let _ = writeln!(out, "geo data       not used by this config");
            }
            Ok(needed) => {
                let mut parts = Vec::new();
                let mut missing = false;
                for file in needed.files() {
                    match std::fs::metadata(paths.runtime.join(file)) {
                        Ok(meta) => parts.push(format!(
                            "{file} present ({:.1} MB)",
                            meta.len() as f64 / 1_048_576.0
                        )),
                        Err(_) => {
                            missing = true;
                            parts.push(format!("{file} MISSING"));
                        }
                    }
                }
                let _ = writeln!(out, "geo data       {}", parts.join(" · "));
                if missing {
                    let _ = writeln!(
                        out,
                        "               the core downloads these on start; \
                         they are fetched automatically when the core is started from the TUI"
                    );
                }
            }
            Err(err) => {
                let _ = writeln!(
                    out,
                    "geo data       cannot analyse the runtime config: {err}"
                );
            }
        }
    }

    match controller::load_store(paths) {
        Ok(store) => {
            let selected = store
                .selected()
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| "none".to_string());
            let _ = writeln!(out, "subscriptions  {} · selected: {selected}", store.len());
        }
        Err(err) => {
            ok = false;
            let _ = writeln!(out, "subscriptions  FAILED · {err}");
        }
    }

    let _ = writeln!(
        out,
        "ports          mixed :{} {} · api :{} {}",
        settings.mixed_port,
        crate::ports::describe(settings.mixed_port),
        settings.api_port,
        crate::ports::describe(settings.api_port)
    );

    match crate::ownership::CoreLock::load(&paths.root) {
        Some(lock) if lock.alive() => {
            let _ = writeln!(
                out,
                "core process   pid {} · {} · record {}",
                lock.pid,
                match lock.started {
                    crate::ownership::Started::Detached => "detached from the terminal",
                    crate::ownership::Started::Adopted => "adopted",
                },
                crate::ownership::CoreLock::path(&paths.root).display()
            );
        }
        Some(_) => {
            let _ = writeln!(
                out,
                "core process   stale record at {} (the process is gone; it will be cleared)",
                crate::ownership::CoreLock::path(&paths.root).display()
            );
        }
        None => {
            let _ = writeln!(out, "core process   not recorded (no detached core)");
        }
    }

    match controller::probe_api(settings).await {
        Some(version) => {
            let _ = writeln!(
                out,
                "core api       {} · reachable · {}",
                settings.api_base(),
                version.display()
            );
        }
        None => {
            let _ = writeln!(
                out,
                "core api       {} · not reachable (the core is stopped or the secret differs)",
                settings.api_base()
            );
        }
    }

    match crate::system_proxy::query(paths).await {
        Ok(Some(state)) => {
            let _ = writeln!(
                out,
                "system proxy   on · {} ({}, {})",
                state.server,
                state.layer_label(),
                crate::system_proxy::BACKEND
            );
        }
        Ok(None) => {
            let _ = writeln!(out, "system proxy   off ({})", crate::system_proxy::BACKEND);
        }
        Err(err) => {
            let _ = writeln!(out, "system proxy   unknown · {err}");
        }
    }

    let autostart = crate::autostart::status().await;
    match (autostart.installed, &autostart.path) {
        // Windows keeps the task in the scheduler's database: no path to print.
        (true, None) => {
            let _ = writeln!(
                out,
                "autostart      {} ({})",
                autostart.label(),
                crate::autostart::backend()
            );
        }
        (true, Some(path)) => {
            let _ = writeln!(
                out,
                "autostart      {} ({}, {})",
                autostart.label(),
                crate::autostart::backend(),
                path.display()
            );
        }
        (false, _) => {
            let _ = writeln!(out, "autostart      off ({})", crate::autostart::backend());
        }
    }

    let _ = writeln!(out, "{}", "─".repeat(60));
    if fail {
        let _ = writeln!(out, "result: the mihomo core is missing");
        return Ok(1);
    }
    if !ok {
        let _ = writeln!(out, "result: settings or subscriptions need attention");
        return Ok(1);
    }
    let _ = writeln!(out, "result: ready");
    Ok(0)
}
