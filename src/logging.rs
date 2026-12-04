//! File logging. The TUI owns the screen, so diagnostics go to a file that can
//! be tailed from a second terminal.

use std::path::Path;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

/// Initialise the global logger, appending to `path`.
///
/// The returned guard flushes the writer on drop; keep it alive for the whole
/// run.
pub fn init(path: &Path) -> Result<WorkerGuard> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let filter = EnvFilter::try_from_env("MIHOMO_TUI_LOG")
        .unwrap_or_else(|_| EnvFilter::new("mihomo_tui=info"));
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .with_target(false)
        .finish();
    // A second logger is not an error: tests and `doctor` run without one.
    let _ = tracing::subscriber::set_global_default(subscriber);
    Ok(guard)
}

/// Drop log lines older than `days`. `0` keeps everything.
///
/// `tracing_subscriber` writes `2026-11-29T20:00:00.123456Z  INFO …`, so the
/// date prefix is enough to age a line out without a second timestamp parser.
pub fn prune(path: &Path, days: u64) -> Result<usize> {
    if days == 0 {
        return Ok(0);
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(0);
    };
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(days.saturating_mul(86_400)))
        .context("clock went backwards")?;
    let cutoff_day = day_of(cutoff);
    let mut kept = String::with_capacity(text.len());
    let mut dropped = 0;
    for line in text.lines() {
        // Unparseable lines are kept: losing a stack trace is worse than a
        // slightly long log.
        match line.get(..10).and_then(day_key) {
            Some(day) if day < cutoff_day => dropped += 1,
            _ => {
                kept.push_str(line);
                kept.push('\n');
            }
        }
    }
    if dropped > 0 {
        crate::paths::write_atomic(path, &kept)
            .with_context(|| format!("cannot rewrite {}", path.display()))?;
        tracing::info!(dropped, "pruned the app log");
    }
    Ok(dropped)
}

/// Days since the epoch for a `SystemTime`.
fn day_of(time: SystemTime) -> u32 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map(|elapsed| (elapsed.as_secs() / 86_400) as u32)
        .unwrap_or(0)
}

/// Days since the epoch for a `YYYY-MM-DD` prefix.
fn day_key(prefix: &str) -> Option<u32> {
    let mut parts = prefix.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Civil-from-days, so the comparison needs no chrono dependency.
    let year = year - i32::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let doy = (153 * (month as i32 + if month > 2 { -3 } else { 9 }) + 2) / 5 + day as i32 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468).max(0) as u32)
}

#[cfg(test)]
mod tests {
    use super::day_key;

    #[test]
    fn dates_are_compared_as_day_numbers() {
        assert_eq!(day_key("1970-01-01"), Some(0));
        assert_eq!(day_key("1970-01-02"), Some(1));
        assert!(day_key("2026-11-29") > day_key("2026-11-01"));
        assert_eq!(day_key("nonsense!!"), None);
        assert_eq!(day_key("2026-13-01"), None);
    }
}
