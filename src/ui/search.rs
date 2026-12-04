//! The one search row shared by every filterable list.
//!
//! It sits above the list, never inside a card border, so the same gesture and
//! the same reading order apply on Proxies, Connections and Logs. It exists
//! only while a search is in use: an idle list keeps every row it can get, and
//! the footer carries the `/` hint that brings the row back.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::input::TextInput;
use crate::ui::text;
use crate::ui::theme::Theme;

/// Everything one search row needs to describe the list it filters.
pub struct Search<'a> {
    /// The row's name, e.g. `Filter nodes`.
    pub label: &'static str,
    /// The counted noun, e.g. `nodes`, shown as `3/12 nodes`.
    pub unit: &'static str,
    pub input: &'a TextInput,
    pub editing: bool,
    /// Rows that survive the query, and rows the list holds in total.
    pub shown: usize,
    pub total: usize,
}

impl Search<'_> {
    /// The row is worth a line only while the user is typing a query or a
    /// query is narrowing the list.
    pub fn active(&self) -> bool {
        self.editing || !self.input.is_empty()
    }
}

/// Reserve the row only while it is active, so hiding it costs no space.
pub fn split(area: Rect, active: bool) -> (Option<Rect>, Rect) {
    if !active || area.height < 2 {
        return (None, area);
    }
    let [row, rest] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    (Some(row), rest)
}

pub fn draw(frame: &mut Frame, area: Rect, search: &Search<'_>, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    // The counter stays right-aligned so a long query cannot push it away.
    let mut count = format!(
        " {} {}/{} {} ",
        theme.bullet(),
        search.shown,
        search.total,
        search.unit
    );
    if text::width(search.label) + text::width(&count) + 6 > usize::from(area.width) {
        count = format!(" {} {} ", theme.bullet(), search.shown);
    }
    let count_width = u16::try_from(text::width(&count))
        .unwrap_or(u16::MAX)
        .min(area.width);
    let count_x = area.right().saturating_sub(count_width);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(count, theme.dim()))),
        Rect {
            x: count_x,
            width: count_width,
            ..area
        },
    );

    let label = format!(" {}: ", search.label);
    let mut spans = vec![
        Span::styled(
            label,
            if search.editing {
                theme.accent_bold()
            } else {
                theme.dim()
            },
        ),
        Span::styled("/", theme.accent()),
    ];
    let prefix_width = u16::try_from(Line::from(spans.clone()).width())
        .unwrap_or(u16::MAX)
        .min(area.width);
    let input_x = area.x.saturating_add(prefix_width);
    // Keep one cell between the input viewport and its counter.
    let available = usize::from(count_x.saturating_sub(input_x).saturating_sub(1));
    // A submitted query shows its beginning; while editing, follow the real
    // character position even across CJK-width characters.
    let cursor = if search.editing {
        search.input.cursor()
    } else {
        0
    };
    let (visible, cursor_cells) = window(search.input, cursor, available, theme);
    spans.push(Span::styled(visible, theme.accent()));
    if search.editing && available > 0 {
        frame.set_cursor_position((input_x + cursor_cells as u16, area.y));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect {
            width: count_x.saturating_sub(area.x),
            ..area
        },
    );
}

/// Cut a query to `available` cells while keeping the cursor on screen.
///
/// `cursor` is a `TextInput` char index (an insertion point, 0..=len); the
/// returned offset counts cells from the start of the visible text. Both ends
/// get a one-cell cut mark so a truncated query is never mistaken for a short
/// one, in Unicode (`…`) and ASCII (`<` `>`) alike.
fn window(input: &TextInput, cursor: usize, available: usize, theme: &Theme) -> (String, usize) {
    let chars: Vec<char> = input.value().chars().collect();
    let cells: Vec<usize> = chars
        .iter()
        .map(|ch| text::width(&ch.to_string()))
        .collect();
    let cursor = cursor.min(chars.len());
    let total: usize = cells.iter().sum();
    if total <= available {
        return (chars.iter().collect(), cells[..cursor].iter().sum());
    }
    if available == 0 {
        return (String::new(), 0);
    }

    // Grow a window from `start` until it holds the cursor, then keep as much
    // trailing context as the width allows.
    if available < 2 {
        return (if theme.unicode { "…" } else { "<" }.to_string(), 1);
    }

    // Slide the window right until the character *under* the cursor is inside
    // it, so a query never scrolls the cursor onto the cut mark. A cursor at
    // the very end instead keeps the tail of the value in view.
    let mut start = 0usize;
    let (start, end) = loop {
        let lead = usize::from(start > 0);
        let mut used = lead;
        let mut end = start;
        while end < chars.len() && used + cells[end] <= available {
            used += cells[end];
            end += 1;
        }
        let holds_cursor = if cursor < chars.len() {
            end > cursor
        } else {
            end == chars.len()
        };
        if holds_cursor || start >= chars.len() {
            break (start, end);
        }
        start += 1;
    };

    let lead = usize::from(start > 0);
    let mut start = start;
    let mut end = end;
    // The right cut mark needs its own cell. Make room by dropping the last
    // character, or the first one when that would hide the cursor character.
    if end < chars.len() {
        let fits =
            |start: usize, end: usize| lead + cells[start..end].iter().sum::<usize>() < available;
        while !fits(start, end) && end > 0 && end - 1 > cursor {
            end -= 1;
        }
        while !fits(start, end) && start < cursor {
            start += 1;
        }
    }

    let mut out = String::new();
    if start > 0 {
        out.push(if theme.unicode { '…' } else { '<' });
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push(if theme.unicode { '…' } else { '>' });
    }
    let offset = lead + cells[start..cursor.clamp(start, end)].iter().sum::<usize>();
    (out, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        Theme::new(false, true)
    }

    fn apply(value: &str, cursor: usize, available: usize) -> (String, usize) {
        let input = TextInput::new(value);
        let mut input = input;
        input.home();
        for _ in 0..cursor {
            input.right();
        }
        window(&input, cursor, available, &theme())
    }

    #[test]
    fn the_row_only_exists_while_a_search_is_in_use() {
        let input = TextInput::new("");
        let idle = Search {
            label: "Filter nodes",
            unit: "nodes",
            input: &input,
            editing: false,
            shown: 3,
            total: 3,
        };
        assert!(!idle.active());
        assert!(
            Search {
                editing: true,
                ..idle
            }
            .active()
        );

        let input = TextInput::new("hk");
        let submitted = Search {
            editing: false,
            input: &input,
            ..Search {
                label: "Filter nodes",
                unit: "nodes",
                input: &input,
                editing: false,
                shown: 1,
                total: 3,
            }
        };
        assert!(submitted.active());

        let area = Rect::new(0, 0, 80, 20);
        assert_eq!(split(area, false), (None, area));
        let (row, rest) = split(area, true);
        assert_eq!(row, Some(Rect::new(0, 0, 80, 1)));
        assert_eq!(rest, Rect::new(0, 1, 80, 19));
    }

    #[test]
    fn a_too_short_list_keeps_its_only_row() {
        let area = Rect::new(0, 0, 80, 1);
        assert_eq!(split(area, true), (None, area));
    }

    #[test]
    fn a_query_that_fits_is_shown_whole() {
        let (shown, offset) = apply("hongkong", 4, 20);
        assert_eq!(shown, "hongkong");
        assert_eq!(offset, 4);
    }

    #[test]
    fn a_long_query_scrolls_around_the_cursor_and_marks_both_cuts() {
        let value = format!("{}jp{}", "开始".repeat(50), "结束".repeat(50));
        for width in [20usize, 40, 70] {
            let (shown, offset) = apply(&value, 100, width);
            assert!(text::width(&shown) <= width, "{width}: {shown}");
            assert!(shown.starts_with('…'), "{width}: {shown}");
            assert!(shown.ends_with('…'), "{width}: {shown}");
            assert!(offset <= width, "{width}: {offset}");
        }
    }

    #[test]
    fn the_cursor_offset_lands_on_the_character_under_it() {
        // "ab界jp": the cursor after "ab" sits at cell 2.
        let (shown, offset) = apply("ab界jp", 2, 20);
        assert_eq!(shown, "ab界jp");
        assert_eq!(offset, 2);
        let (shown, offset) = apply("ab界jp", 3, 20);
        assert_eq!(shown, "ab界jp");
        assert_eq!(offset, 4, "a wide character advances two cells");
    }
}
