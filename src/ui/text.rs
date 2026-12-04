//! Text measurement and formatting helpers.
//!
//! Widths are cell widths, never byte lengths: group and node names are
//! frequently CJK, and a truncated byte string would corrupt the frame.

use ratatui::buffer::CellWidth;

use crate::model::humanize_bytes;

pub fn width(text: &str) -> usize {
    usize::from(text.cell_width())
}

/// Cut `text` to at most `width` cells without splitting a wide character.
pub fn truncate(text: &str, max: usize) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let cell = usize::from(ch.to_string().cell_width());
        if used + cell > max {
            break;
        }
        out.push(ch);
        used += cell;
    }
    out
}

/// Cut `text` and mark the cut with an ellipsis.
pub fn ellipsize(text: &str, max: usize) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let marker = "…";
    let body = truncate(text, max.saturating_sub(width(marker)));
    format!("{body}{marker}")
}

/// Keep the tail of a path-like string: `C:\very\long\…\mihomo.exe`.
pub fn ellipsize_left(text: &str, max: usize) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let marker = "…";
    let budget = max.saturating_sub(width(marker));
    let mut out: Vec<char> = Vec::new();
    let mut used = 0usize;
    for ch in text.chars().rev() {
        let cell = usize::from(ch.to_string().cell_width());
        if used + cell > budget {
            break;
        }
        out.push(ch);
        used += cell;
    }
    out.reverse();
    format!("{marker}{}", out.into_iter().collect::<String>())
}

/// Pad with spaces to exactly `width` cells (already-wide text is truncated).
pub fn pad(text: &str, target: usize) -> String {
    let trimmed = truncate(text, target);
    let padding = target.saturating_sub(width(&trimmed));
    format!("{trimmed}{}", " ".repeat(padding))
}

pub fn latency_label(delay: Option<u64>) -> String {
    match delay {
        None => "-".to_string(),
        Some(0) => "fail".to_string(),
        Some(value) => format!("{value} ms"),
    }
}

pub fn traffic_label(used: u64, total: u64) -> String {
    if total == 0 {
        format!("{} {}", humanize_bytes(used), crate::i18n::t("chrome.used"))
    } else {
        format!("{}/{}", humanize_bytes(used), humanize_bytes(total))
    }
}

/// Compact size without a space: `12.3G`, `820M`, `950K`.
pub fn compact_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "K", "M", "G", "T"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes}B")
    } else if value >= 100.0 {
        format!("{value:.0}{}", UNITS[unit])
    } else {
        format!("{value:.1}{}", UNITS[unit])
    }
}

/// Quota cell for the profiles table: `12.3G/100G`, or `12.3G/-`.
pub fn quota_label(used: u64, total: u64) -> String {
    if total == 0 {
        format!("{}/-", compact_bytes(used))
    } else {
        format!("{}/{}", compact_bytes(used), compact_bytes(total))
    }
}

/// `5 nodes` / `5 个节点` — the plural form comes from the catalog.
pub fn count_label(count: usize, unit: &str) -> String {
    crate::i18n::t_count(&format!("count.{unit}"), count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_never_splits_cjk() {
        assert_eq!(truncate("香港节点", 4), "香港");
        assert_eq!(truncate("香港节点", 3), "香");
        assert_eq!(truncate("abc", 10), "abc");
        assert_eq!(truncate("abc", 0), "");
    }

    #[test]
    fn ellipsize_uses_one_cell_for_the_marker() {
        assert_eq!(ellipsize("abcdef", 4), "abc…");
        assert_eq!(ellipsize("ab", 4), "ab");
        assert_eq!(width(&ellipsize("香港节点香港", 5)), 5);
    }

    #[test]
    fn left_ellipsis_keeps_the_filename() {
        let path = r"C:\Users\someone\AppData\Local\mihomo-tui\bin\mihomo.exe";
        let short = ellipsize_left(path, 20);
        assert!(short.starts_with('…'));
        assert!(short.ends_with("mihomo.exe"));
        assert!(width(&short) <= 20);
    }

    #[test]
    fn pad_fills_to_width() {
        assert_eq!(pad("ab", 5), "ab   ");
        assert_eq!(pad("abcdef", 3), "abc");
        assert_eq!(width(&pad("香港", 6)), 6);
    }

    #[test]
    fn latency_labels_are_explicit() {
        assert_eq!(latency_label(None), "-");
        assert_eq!(latency_label(Some(0)), "fail");
        assert_eq!(latency_label(Some(42)), "42 ms");
    }

    #[test]
    fn traffic_labels() {
        assert_eq!(traffic_label(50, 0), "50 B used");
        assert_eq!(traffic_label(1024, 2048), "1.0 KB/2.0 KB");
    }
}
