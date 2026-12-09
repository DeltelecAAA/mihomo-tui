//! Rendering. Every module here is a pure function of [`App`] state plus the
//! area it was given, which keeps the layout testable with `TestBackend`.

pub mod connections;
pub mod footer;
pub mod hints;
pub mod home;
pub mod logs;
pub mod overlay;
pub mod profiles;
pub mod proxies;
pub mod rules;
pub mod search;
pub mod settings;
pub mod text;
pub mod theme;
pub mod toast;

use std::cmp::Reverse;
use std::ops::Range;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use crate::app::{App, MIN_HEIGHT, MIN_WIDTH};
use crate::protocol::{CoreState, Tab};
use theme::Theme;

/// One item in a horizontal bar (header/footer) that may be dropped when the
/// terminal is narrow.
pub struct Segment {
    pub text: String,
    pub style: Style,
    /// Lower is kept longer.
    pub priority: u8,
}

/// Keep [`crate::app::SCROLL_MARGIN`] rows of context around the selected row of
/// a table.
///
/// `List` exposes `scroll_padding` for this; `Table` has no such knob and only
/// scrolls as far as needed to keep the selection visible, which parks the
/// cursor on the first or last drawn row. Placing the offset here before the
/// widget renders is what buys the rows above and below, and since the widget
/// clamps the offset to the data, the margin collapses at both ends instead of
/// scrolling into blank space.
///
/// `rows` is the number of data rows and `viewport` the rows available to them
/// (the header row is not one of them).
pub fn keep_margin(state: &mut ratatui::widgets::TableState, rows: usize, viewport: u16) {
    let height = usize::from(viewport);
    let Some(selected) = state.selected() else {
        return;
    };
    if rows == 0 || height == 0 {
        return;
    }
    let selected = selected.min(rows - 1);
    // A margin that is too large for the viewport would push the selection out
    // of view, so it shrinks with the space available.
    let margin = crate::app::SCROLL_MARGIN.min(height.saturating_sub(1) / 2);
    let last_top = rows.saturating_sub(height);
    let mut offset = state.offset().min(last_top);
    if selected < offset.saturating_add(margin) {
        offset = selected.saturating_sub(margin);
    } else if selected.saturating_add(margin) >= offset.saturating_add(height) {
        offset = (selected + margin + 1).saturating_sub(height);
    }
    *state.offset_mut() = offset.min(last_top);
}

impl Segment {
    pub fn new(text: impl Into<String>, style: Style, priority: u8) -> Self {
        Self {
            text: text.into(),
            style,
            priority,
        }
    }

    pub fn width(&self) -> usize {
        text::width(&self.text)
    }
}

/// Greedily keep the segments that fit, most important first, and return them
/// in their original order.
pub fn fit_segments(mut segments: Vec<Segment>, width: usize, separator: usize) -> Vec<Segment> {
    // Remember the original order; sort a copy by priority to decide inclusion.
    let mut order: Vec<usize> = (0..segments.len()).collect();
    order.sort_by_key(|index| segments[*index].priority);
    let mut keep = vec![false; segments.len()];
    let mut used = 0usize;
    let mut count = 0usize;
    for index in order {
        let extra = segments[index].width() + if count > 0 { separator } else { 0 };
        if used + extra <= width {
            used += extra;
            count += 1;
            keep[index] = true;
        }
    }
    let mut kept = Vec::new();
    for (index, keep) in keep.into_iter().enumerate() {
        if keep {
            kept.push(std::mem::replace(
                &mut segments[index],
                Segment::new(String::new(), Style::new(), 0),
            ));
        }
    }
    kept
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let theme = Theme::with_preset(app.color, app.unicode, app.settings.theme);
    let area = frame.area();
    // Rebuilt every frame: the hit map describes *this* frame's layout.
    app.hits.clear();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        draw_too_small(frame, area, &theme);
        return;
    }
    let [tabs_area, body_area, footer_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_tabs(frame, tabs_area, app, &theme);
    match app.tab {
        Tab::Home => home::draw(frame, body_area, app, &theme),
        Tab::Proxies => proxies::draw(frame, body_area, app, &theme),
        Tab::Profiles => profiles::draw(frame, body_area, app, &theme),
        Tab::Connections => connections::draw(frame, body_area, app, &theme),
        Tab::Rules => rules::draw(frame, body_area, app, &theme),
        Tab::Logs => logs::draw(frame, body_area, app, &theme),
        Tab::Settings => settings::draw(frame, body_area, app, &theme),
    }
    footer::draw(frame, footer_area, app, &theme);
    if app.overlay.is_some() {
        // A modal owns the visual and keyboard priority; keep popups hidden.
        // Everything it does not cover is pushed into the background first.
        dim_backdrop(
            frame.buffer_mut(),
            &theme,
            std::env::var_os("MIHOMO_TUI_NO_DIM").is_none(),
        );
        overlay::draw(frame, area, app, &theme);
    } else if let Some(message) = &app.toast {
        toast::draw(frame, body_area, message, &theme);
    }
    if let Some((start, end)) = app.selection {
        paint_selection(frame.buffer_mut(), start, end, &theme);
    }
}

fn normalize_selection(start: (u16, u16), end: (u16, u16)) -> ((u16, u16), (u16, u16)) {
    if (start.1, start.0) <= (end.1, end.0) {
        (start, end)
    } else {
        (end, start)
    }
}

fn paint_selection(buffer: &mut Buffer, start: (u16, u16), end: (u16, u16), theme: &Theme) {
    let area = *buffer.area();
    if area.width == 0 || area.height == 0 {
        return;
    }
    let ((sx, sy), (ex, ey)) = normalize_selection(start, end);
    let max_x = area.right().saturating_sub(1);
    let max_y = area.bottom().saturating_sub(1);
    let sy = sy.clamp(area.top(), max_y);
    let ey = ey.clamp(area.top(), max_y);
    let style = theme.selection();
    for y in sy..=ey {
        let x0 = if y == sy {
            sx.clamp(area.left(), max_x)
        } else {
            area.left()
        };
        let x1 = if y == ey {
            ex.clamp(area.left(), max_x)
        } else {
            max_x
        };
        if x0 > x1 {
            continue;
        }
        for x in x0..=x1 {
            if let Some(cell) = buffer.cell_mut((x, y))
                && !Theme::is_chrome(cell.symbol())
            {
                cell.set_style(style);
            }
        }
    }
}

/// Extract plain text from a terminal buffer selection range, stripping UI
/// chrome glyphs (box borders, braille bars, cursor bullets) so copied text
/// pastes cleanly without borders.
pub fn extract_selection(buffer: &Buffer, start: (u16, u16), end: (u16, u16)) -> String {
    let area = *buffer.area();
    if area.width == 0 || area.height == 0 {
        return String::new();
    }
    let ((sx, sy), (ex, ey)) = normalize_selection(start, end);
    let max_x = area.right().saturating_sub(1);
    let max_y = area.bottom().saturating_sub(1);
    let sy = sy.clamp(area.top(), max_y);
    let ey = ey.clamp(area.top(), max_y);
    let mut lines = Vec::new();
    for y in sy..=ey {
        let x0 = if y == sy {
            sx.clamp(area.left(), max_x)
        } else {
            area.left()
        };
        let x1 = if y == ey {
            ex.clamp(area.left(), max_x)
        } else {
            max_x
        };
        if x0 > x1 {
            continue;
        }
        let mut line = String::new();
        let mut x = x0;
        while x <= x1 {
            if let Some(cell) = buffer.cell((x, y)) {
                let sym = cell.symbol();
                if Theme::is_chrome(sym) {
                    if !line.ends_with(' ') && !line.is_empty() {
                        line.push(' ');
                    }
                    x += 1;
                } else {
                    line.push_str(sym);
                    let w = text::width(sym).max(1) as u16;
                    x = x.saturating_add(w);
                }
            } else {
                x += 1;
            }
        }
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.to_string());
        }
    }
    lines.join(
        "
",
    )
}

/// Push the frame behind a modal into the background.
///
/// Terminals cannot blend layers, so there is no alpha to lower: colour mode
/// recolours every cell to the muted grey (adding `DIM` on top of it would
/// double-darken, which is why the rest of the interface never does that), and
/// monochrome terminals use `DIM`, their only lever. Modifiers such as `BOLD`
/// survive, so the silhouette keeps its shape. Each modal clears and repaints
/// its own rectangle afterwards, so its colours stay fully saturated.
fn dim_backdrop(buffer: &mut Buffer, theme: &Theme, enabled: bool) {
    if !enabled {
        return;
    }
    let area = *buffer.area();
    buffer.set_style(area, theme.dim());
}

/// Full labels are indivisible. Include the padding, dividers, selected-tab
/// brackets, and any hidden-content indicators in the cell-width budget.
fn tab_window_width(window: Range<usize>, selected: usize, divider_width: usize) -> usize {
    let labels = window
        .clone()
        .map(|index| {
            text::width(Tab::ALL[index].title())
                + text::width(&(index + 1).to_string())
                + 3 // one space before the number, one after, one after the title
                + usize::from(index == selected) * 2 // [selected tab]
        })
        .sum::<usize>();
    labels
        + (window.end - window.start - 1) * divider_width
        + usize::from(window.start > 0) * 2 // "< "
        + usize::from(window.end < Tab::ALL.len()) * 2 // " >"
}

/// Prefer the most full tabs around the selection; among equally sized
/// windows keep the selection as central as the differing label widths allow.
fn visible_tab_window(width: usize, selected: usize, divider_width: usize) -> Option<Range<usize>> {
    if selected >= Tab::ALL.len() {
        return None;
    }
    let mut best = None;
    let mut best_score = None;
    for start in 0..=selected {
        for end in selected + 1..=Tab::ALL.len() {
            let window = start..end;
            if tab_window_width(window.clone(), selected, divider_width) > width {
                continue;
            }
            let score = (
                end - start,
                Reverse((2 * selected + 1).abs_diff(start + end)),
                Reverse(start),
            );
            if best_score.is_none_or(|previous| score > previous) {
                best_score = Some(score);
                best = Some(window);
            }
        }
    }
    best
}

fn draw_tabs(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let working =
        app.busy.is_some() || !app.profiles.pending.is_empty() || !app.proxies.pending.is_empty();
    let (status, status_style) = if working {
        (crate::i18n::t("status.working"), theme.warn())
    } else {
        match &app.core.state {
            CoreState::Running => (crate::i18n::t("status.running"), theme.ok()),
            CoreState::External => (crate::i18n::t("status.external"), theme.warn()),
            CoreState::Starting => (crate::i18n::t("status.starting"), theme.warn()),
            CoreState::Stopped => (crate::i18n::t("status.stopped"), theme.dim()),
            CoreState::Error(_) => (crate::i18n::t("status.error"), theme.error()),
        }
    };
    // The Home card owns its steady-state status. Other tabs keep a compact
    // textual core indicator, including when colour is disabled. The routing
    // mode joins it only when the row can still show every tab label.
    let mut status_spans = vec![Span::styled(status, status_style)];
    let mut status_width = text::width(status);
    if area.width >= 100 {
        let mode = format!(" {} {}", theme.bullet(), app.mode.label());
        status_width += text::width(&mode);
        status_spans.push(Span::styled(mode, theme.accent()));
    }
    // One cell of breathing room between the last tab and the status.
    let status_width = if app.tab != Tab::Home || working {
        status_width + 1
    } else {
        0
    };
    let tab_area = Rect {
        width: area.width.saturating_sub(status_width as u16),
        ..area
    };
    draw_tab_labels(frame, tab_area, app, theme);
    if status_width > 0 {
        let status_area = Rect {
            x: tab_area.right(),
            width: area.width - tab_area.width,
            ..area
        };
        frame.render_widget(
            Paragraph::new(Line::from(status_spans)).alignment(ratatui::layout::Alignment::Right),
            status_area,
        );
    }
}

fn draw_tab_labels(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let selected = app.tab.index();
    let divider = format!(" {} ", theme.bullet());
    let divider_width = text::width(&divider);
    let width = usize::from(area.width);
    let Some(window) = visible_tab_window(width, selected, divider_width) else {
        return;
    };
    let mut spans = Vec::new();
    // x tracks the same cell count the spans below consume, so a click lands on
    // the label that is actually drawn there.
    let mut x = usize::from(area.x);
    if window.start > 0 {
        spans.push(Span::styled("< ", theme.hint_key()));
        x += 2;
    }
    for index in window.clone() {
        if index > window.start {
            spans.push(Span::styled(divider.clone(), theme.dim()));
            x += divider_width;
        }
        let tab = Tab::ALL[index];
        let label = if index == selected {
            format!(" [{} {}] ", index + 1, tab.title())
        } else {
            format!(" {} {} ", index + 1, tab.title())
        };
        let label_width = text::width(&label);
        app.hits.push((
            Rect {
                x: u16::try_from(x).unwrap_or(0),
                y: area.y,
                width: u16::try_from(label_width).unwrap_or(0),
                height: 1,
            },
            crate::app::Hit::Tab(tab),
        ));
        x += label_width;
        if index == selected {
            // Brackets keep the focus visible without colour; retain the
            // existing accent/bold treatment for users with colour enabled.
            spans.push(Span::styled(label, theme.accent_bold()));
        } else {
            spans.push(Span::styled(format!(" {} ", index + 1), theme.dim()));
            spans.push(Span::styled(tab.title(), theme.text()));
            spans.push(Span::raw(" "));
        }
    }
    if window.end < Tab::ALL.len() {
        // Align the right overflow cue with the edge even when the next full
        // label cannot use the remaining columns.
        let remaining = width - tab_window_width(window, selected, divider_width);
        spans.push(Span::styled(
            format!("{}>", " ".repeat(remaining + 1)),
            theme.hint_key(),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_too_small(frame: &mut Frame, area: Rect, theme: &Theme) {
    frame.render_widget(Clear, area);
    let message = vec![
        Line::from(Span::styled(
            crate::i18n::t("min_size.title"),
            theme.title(),
        )),
        Line::from(""),
        Line::from(Span::styled(
            crate::i18n::t_args(
                "min_size.body",
                &[
                    ("min_width", &MIN_WIDTH.to_string()),
                    ("min_height", &MIN_HEIGHT.to_string()),
                    ("width", &area.width.to_string()),
                    ("height", &area.height.to_string()),
                ],
            ),
            theme.dim(),
        )),
        Line::from(""),
        Line::from(Span::styled(crate::i18n::t("min_size.hint"), theme.dim())),
    ];
    let paragraph = Paragraph::new(message)
        .alignment(ratatui::layout::Alignment::Center)
        .wrap(Wrap { trim: true });
    let height = 5u16.min(area.height);
    let rect = Rect {
        x: area.x,
        y: area.y + area.height.saturating_sub(height) / 2,
        width: area.width,
        height,
    };
    frame.render_widget(paragraph, rect);
}

/// A bordered block with the frame's border style and symbol set.
pub fn block<'a>(theme: &Theme, focused: bool) -> Block<'a> {
    let style = if focused {
        theme.border_active()
    } else {
        theme.border()
    };
    Block::bordered()
        .border_set(theme.border_set())
        .border_style(style)
}

/// Draw a panel border and return its inner area.
pub fn panel(frame: &mut Frame, area: Rect, title: Line<'_>, focused: bool, theme: &Theme) -> Rect {
    let block = block(theme, focused).title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

/// A dropdown of `options` with the cursor on `cursor`.
///
/// Shared by the in-place list on the settings page and the one inside the
/// details panel: two copies drifted once already, and the panel's copy lost
/// the cursor glyph entirely.
///
/// The box carries the field name as a title and an accent border: without them
/// it is a dim rectangle punched into the page, and where it overlaps a card's
/// own border it reads as a broken frame rather than as a list on top.
pub fn option_list(
    frame: &mut Frame,
    rect: Rect,
    title: &str,
    options: &[&str],
    cursor: usize,
    theme: &Theme,
) {
    if options.is_empty() || rect.width < 4 || rect.height < 3 {
        return;
    }
    frame.render_widget(ratatui::widgets::Clear, rect);
    let title = Line::from(Span::styled(
        format!(
            " {} ",
            text::ellipsize(title, usize::from(rect.width).saturating_sub(4))
        ),
        theme.accent_bold(),
    ));
    let inner = panel(frame, rect, title, true, theme);
    if inner.height == 0 {
        return;
    }
    let cursor_width = text::width(theme.cursor_symbol());
    let selected = cursor.min(options.len().saturating_sub(1));
    let lines: Vec<Line> = options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            let marked = index == selected;
            let body_width = usize::from(inner.width).saturating_sub(cursor_width);
            let body = text::pad(&text::ellipsize(option, body_width), body_width);
            let (marker_style, body_style) = if marked {
                (theme.selection(), theme.selection())
            } else {
                (theme.dim(), theme.text())
            };
            Line::from(vec![
                Span::styled(
                    if marked {
                        theme.cursor_symbol().to_string()
                    } else {
                        " ".repeat(cursor_width)
                    },
                    marker_style,
                ),
                Span::styled(body, body_style),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Shrink `rect` so it lies inside `viewport`, moving it before shrinking it:
/// a popup that hangs off the edge loses the border that explains it.
pub fn fit_inside(mut rect: Rect, viewport: Rect) -> Rect {
    rect.width = rect.width.min(viewport.width);
    rect.height = rect.height.min(viewport.height);
    if rect.right() > viewport.right() {
        rect.x = viewport.right().saturating_sub(rect.width);
    }
    if rect.bottom() > viewport.bottom() {
        rect.y = viewport.bottom().saturating_sub(rect.height);
    }
    rect.x = rect.x.max(viewport.x);
    rect.y = rect.y.max(viewport.y);
    rect
}

/// Width the longest option needs, including the border and the cursor column.
pub fn option_list_width(options: &[&str], theme: &Theme) -> u16 {
    let widest = options
        .iter()
        .map(|option| text::width(option))
        .max()
        .unwrap_or(0);
    (widest + text::width(theme.cursor_symbol()) + 2).max(12) as u16
}

/// Register one hit per visible row of a list or table.
///
/// `offset` is the state the widget itself settled on during render, which is
/// why the rows registered here are exactly the rows on screen: nothing
/// recomputes the scroll.
pub fn register_rows(
    hits: &mut Vec<(Rect, crate::app::Hit)>,
    area: Rect,
    offset: usize,
    total: usize,
    mut target: impl FnMut(usize) -> crate::app::Hit,
) {
    for row in 0..usize::from(area.height) {
        let index = offset + row;
        if index >= total {
            break;
        }
        hits.push((
            Rect {
                y: area.y + u16::try_from(row).unwrap_or(0),
                height: 1,
                ..area
            },
            target(index),
        ));
    }
}

/// A bordered panel with a title and vertically centred text (empty states).
pub fn empty_state(
    frame: &mut Frame,
    area: Rect,
    title: Line<'_>,
    lines: Vec<Line<'_>>,
    theme: &Theme,
) {
    let inner = panel(frame, area, title, false, theme);
    if inner.height == 0 {
        return;
    }
    let height = (lines.len() as u16).min(inner.height);
    let rect = Rect {
        x: inner.x,
        y: inner.y + inner.height.saturating_sub(height) / 2,
        width: inner.width,
        height,
    };
    let paragraph = Paragraph::new(lines)
        .alignment(ratatui::layout::Alignment::Center)
        .wrap(Wrap { trim: true });
    frame.render_widget(paragraph, rect);
}

/// Split a rect into a bordered box with a title and a body, clamped to `area`.
pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width.saturating_sub(2)).max(3);
    let height = height.min(area.height.saturating_sub(2)).max(3);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

/// Reconstruct the visible text of a buffer, one string per row.
///
/// A wide character (CJK, emoji) occupies two cells; the second cell is a
/// continuation cell whose symbol must not be appended again. Handy for
/// snapshot tests and for rendering a frame to a string.
pub fn screen_lines(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    use ratatui::buffer::CellWidth;
    let area = *buffer.area();
    (0..area.height)
        .map(|y| {
            let mut line = String::new();
            let mut x = 0u16;
            while x < area.width {
                let symbol = buffer[(x, y)].symbol();
                line.push_str(symbol);
                let width = symbol.cell_width().max(1);
                x += width;
            }
            line
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::{Color, Modifier};

    fn render_tab_row(width: u16, tab: Tab, unicode: bool, color: bool) -> Buffer {
        let mut app = App::new(
            crate::settings::Settings::default(),
            vec![],
            None,
            unicode,
            color,
        );
        app.tab = tab;
        let theme = Theme::new(color, unicode);
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
        terminal
            .draw(|frame| draw_tab_labels(frame, frame.area(), &mut app, &theme))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn every_visible_tab_registers_a_hit_and_clicking_one_switches_to_it() {
        let mut app = App::new(
            crate::settings::Settings::default(),
            vec![],
            None,
            true,
            false,
        );
        let theme = Theme::new(false, true);
        let mut terminal = Terminal::new(TestBackend::new(60, 1)).unwrap();
        terminal
            .draw(|frame| draw_tab_labels(frame, frame.area(), &mut app, &theme))
            .unwrap();

        // At 60 columns the bar shows the first four tabs.
        let tabs: Vec<(ratatui::layout::Rect, Tab)> = app
            .hits
            .iter()
            .filter_map(|(rect, hit)| match hit {
                crate::app::Hit::Tab(tab) => Some((*rect, *tab)),
                _ => None,
            })
            .collect();
        assert_eq!(tabs.len(), 4, "one hit per visible label");
        assert!(
            tabs.iter().all(|(rect, _)| rect.width > 1),
            "every label covers more than nothing: {tabs:?}"
        );
        // Labels are laid out left to right without overlapping.
        for pair in tabs.windows(2) {
            assert!(pair[0].0.right() <= pair[1].0.x, "labels overlap: {tabs:?}");
        }
        // The hit for a tab must sit on the label that carries its number.
        let (rect, tab) = tabs[2];
        let line = crate::ui::screen_lines(terminal.backend().buffer()).remove(0);
        let symbol = line
            .chars()
            .nth(usize::from(rect.x))
            .expect("the cell exists");
        assert!(
            symbol == ' ' || symbol.is_ascii_digit() || symbol == '[',
            "the hit starts on the label, not the divider: {symbol:?} in {line}"
        );
        assert_eq!(tab, Tab::ALL[2]);

        let commands = app.update(crate::protocol::Event::Mouse(crate::protocol::MouseEvent {
            action: crate::protocol::MouseAction::Click,
            column: rect.x,
            row: rect.y,
        }));
        assert_eq!(app.tab, Tab::ALL[2]);
        assert!(
            matches!(
                commands.as_slice(),
                [crate::protocol::Command::TabChanged(switched)] if *switched == Tab::ALL[2]
            ),
            "{commands:?}"
        );
    }

    fn seg(text: &str, priority: u8) -> Segment {
        Segment::new(text, Style::new(), priority)
    }

    #[test]
    fn a_scrolling_table_keeps_four_rows_around_the_cursor() {
        // 20 rows, 10 visible: a cursor in the middle of a long list must not be
        // parked on the last drawn row.
        let mut state = ratatui::widgets::TableState::default();
        state.select(Some(15));
        keep_margin(&mut state, 20, 10);
        assert_eq!(state.offset(), 10, "four rows of context below the cursor");
        // At the end of the data the margin gives way to the last real row.
        state.select(Some(19));
        keep_margin(&mut state, 20, 10);
        assert_eq!(state.offset(), 10, "the page stops at the last row");
        // Moving up restores the context above.
        state.select(Some(3));
        keep_margin(&mut state, 20, 10);
        assert_eq!(state.offset(), 0);
        // A list shorter than the viewport never scrolls.
        state.select(Some(2));
        keep_margin(&mut state, 5, 10);
        assert_eq!(state.offset(), 0);
    }

    #[test]
    fn a_cursor_inside_the_margin_does_not_move_the_table() {
        let mut state = ratatui::widgets::TableState::default();
        state.select(Some(12));
        keep_margin(&mut state, 100, 10);
        let settled = state.offset();
        assert_eq!(settled, 7);
        // Moving up one row keeps the four rows of context below intact, so the
        // page must not shift under the cursor.
        state.select(Some(11));
        keep_margin(&mut state, 100, 10);
        assert_eq!(state.offset(), settled);
    }

    #[test]
    fn fit_keeps_the_important_segments() {
        let kept = fit_segments(vec![seg("aaaa", 0), seg("bbbb", 1), seg("cccc", 2)], 8, 0);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].text, "aaaa");
        assert_eq!(kept[1].text, "bbbb");
    }

    #[test]
    fn fit_preserves_display_order() {
        let kept = fit_segments(vec![seg("low", 9), seg("high", 0)], 10, 0);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].text, "low");
        assert_eq!(kept[1].text, "high");
    }

    #[test]
    fn fit_accounts_for_separators() {
        let kept = fit_segments(vec![seg("abc", 0), seg("def", 1), seg("ghi", 2)], 7, 1);
        assert_eq!(kept.len(), 2);
        let kept = fit_segments(vec![seg("abc", 0), seg("def", 1), seg("ghi", 2)], 11, 1);
        assert_eq!(kept.len(), 3);
    }

    #[test]
    fn fit_drops_everything_when_too_narrow() {
        let kept = fit_segments(vec![seg("abc", 0)], 2, 0);
        assert!(kept.is_empty());
    }

    #[test]
    fn an_option_list_draws_a_complete_frame() {
        // A dropdown without a frame reads as a hole punched in the page; the
        // complaint that started this was a list whose border was missing.
        let theme = Theme::new(true, true);
        let backend = ratatui::backend::TestBackend::new(32, 8);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        let rect = Rect::new(2, 1, 14, 5);
        terminal
            .draw(|frame| option_list(frame, rect, "mode", &["fake-ip", "redir-host"], 1, &theme))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let corner = |x: u16, y: u16| buffer[(x, y)].symbol().to_string();
        assert_eq!(corner(2, 1), "┌", "top left");
        assert_eq!(corner(15, 1), "┐", "top right");
        assert_eq!(corner(2, 5), "└", "bottom left");
        assert_eq!(corner(15, 5), "┘", "bottom right");
        let screen = screen_lines(&buffer).join("\n");
        assert!(screen.contains("mode"), "the list names what it belongs to");
        assert!(screen.contains("› redir-host"), "{screen}");
    }

    #[test]
    fn a_popup_is_pulled_inside_the_viewport() {
        let viewport = Rect::new(0, 0, 40, 10);
        let rect = fit_inside(Rect::new(30, 8, 14, 5), viewport);
        assert!(rect.right() <= viewport.right(), "{rect:?}");
        assert!(rect.bottom() <= viewport.bottom(), "{rect:?}");
        assert_eq!(rect.width, 14, "it only shrinks when it must");
        // Something that already fits is left alone.
        assert_eq!(
            fit_inside(Rect::new(2, 1, 10, 4), viewport),
            Rect::new(2, 1, 10, 4)
        );
    }

    #[test]
    fn tab_window_keeps_the_most_complete_labels_around_selection() {
        assert_eq!(visible_tab_window(60, 0, 3), Some(0..4));
        assert_eq!(visible_tab_window(60, 6, 3), Some(3..7));
        assert_eq!(visible_tab_window(72, 0, 3), Some(0..5));
        assert_eq!(visible_tab_window(72, 6, 3), Some(2..7));
        for selected in 0..Tab::ALL.len() {
            assert_eq!(visible_tab_window(120, selected, 3), Some(0..7));
            for width in 60..=120 {
                let window = visible_tab_window(width, selected, 3).unwrap();
                assert!(window.contains(&selected));
                assert!(tab_window_width(window.clone(), selected, 3) <= width);
                // Every alternate contiguous window with more full labels
                // must exceed the current width, including overflow markers.
                for start in 0..=selected {
                    for end in selected + 1..=Tab::ALL.len() {
                        if end - start > window.end - window.start {
                            assert!(tab_window_width(start..end, selected, 3) > width);
                        }
                    }
                }
            }
        }
        assert_eq!(visible_tab_window(1, 3, 3), None);
        assert_eq!(visible_tab_window(120, Tab::ALL.len(), 3), None);
    }

    #[test]
    fn tab_rows_mark_hidden_labels_and_focus_at_all_supported_widths() {
        for width in [60, 72, 120] {
            for tab in Tab::ALL {
                for unicode in [false, true] {
                    for color in [false, true] {
                        let buffer = render_tab_row(width, tab, unicode, color);
                        let line = &screen_lines(&buffer)[0];
                        let window = visible_tab_window(width.into(), tab.index(), 3).unwrap();
                        let selected = format!("[{} {}]", tab.index() + 1, tab.title());
                        assert!(line.contains(&selected), "{width} cols, {tab:?}: {line}");
                        assert_eq!(text::width(line), usize::from(width), "{line}");
                        assert_eq!(line.starts_with("< "), window.start > 0, "{line}");
                        assert_eq!(line.ends_with('>'), window.end < Tab::ALL.len(), "{line}");
                        for (index, candidate) in Tab::ALL.iter().enumerate() {
                            assert_eq!(
                                line.contains(&format!("{} {}", index + 1, candidate.title())),
                                window.contains(&index),
                                "{width} cols, {tab:?}, {candidate:?}: {line}"
                            );
                        }
                        let selected_byte = line.find(&selected).unwrap();
                        let x = text::width(&line[..selected_byte]) as u16;
                        let selected_cell = &buffer[(x, 0)];
                        assert_eq!(selected_cell.symbol(), "[");
                        assert!(selected_cell.modifier.contains(Modifier::BOLD));
                        assert_eq!(
                            selected_cell.fg,
                            if color { Color::Cyan } else { Color::Reset },
                            "{width} cols, {tab:?}: {line}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn tab_row_preserves_wide_layout_and_can_mark_both_hidden_sides() {
        let wide = screen_lines(&render_tab_row(120, Tab::Home, true, true))[0].clone();
        assert!(
            wide.starts_with(" [1 Home]  ·  2 Proxies  ·  3 Profiles "),
            "{wide}"
        );
        assert_eq!(wide.matches(" · ").count(), 6);
        assert!(!wide.contains('<') && !wide.contains('>'));

        let narrow = screen_lines(&render_tab_row(48, Tab::Connections, false, false))[0].clone();
        assert!(narrow.starts_with("< "), "{narrow}");
        assert!(narrow.ends_with('>'), "{narrow}");
        assert!(narrow.contains("[4 Connections]"), "{narrow}");
    }

    #[test]
    fn navigation_is_visible_in_the_full_frame_at_narrow_and_wide_sizes() {
        for width in [60, 72, 120] {
            for tab in Tab::ALL {
                let mut app = App::new(
                    crate::settings::Settings::default(),
                    vec![],
                    None,
                    false,
                    false,
                );
                app.tab = tab;
                let mut terminal = Terminal::new(TestBackend::new(width, MIN_HEIGHT)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let lines = screen_lines(terminal.backend().buffer());
                assert!(
                    lines[0].contains(&format!("[{} {}]", tab.index() + 1, tab.title())),
                    "{width} cols, {tab:?}: {}",
                    lines[0]
                );
            }
        }
    }

    #[test]
    fn centered_boxes_stay_inside_the_area() {
        let area = Rect::new(0, 0, 20, 10);
        let rect = centered(area, 100, 100);
        assert!(rect.width <= area.width);
        assert!(rect.height <= area.height);
        assert!(rect.x + rect.width <= area.width);
        assert!(rect.y + rect.height <= area.height);
    }

    #[test]
    fn centered_box_is_actually_centered() {
        let area = Rect::new(0, 0, 40, 20);
        let rect = centered(area, 20, 10);
        assert_eq!(rect.x, 10);
        assert_eq!(rect.y, 5);
    }

    #[test]
    fn the_backdrop_scrim_uses_grey_in_colour_and_faint_in_monochrome() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 2));
        buffer.set_string(0, 0, "plain", Style::new());
        buffer.set_string(
            0,
            1,
            "red",
            Style::new().fg(Color::Red).add_modifier(Modifier::BOLD),
        );

        // Disabled: nothing changes at all.
        let mut untouched = buffer.clone();
        dim_backdrop(&mut untouched, &Theme::new(true, true), false);
        assert_eq!(untouched, buffer);

        let mut colour = buffer.clone();
        dim_backdrop(&mut colour, &Theme::new(true, true), true);
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            assert_eq!(colour[(x, y)].fg, Color::DarkGray, "({x},{y})");
            // The grey already recedes; adding DIM would double-darken it.
            assert!(!colour[(x, y)].modifier.contains(Modifier::DIM));
        }
        // Structure survives: the bold row still reads as the same row.
        assert!(colour[(0, 1)].modifier.contains(Modifier::BOLD));

        let mut mono = buffer.clone();
        dim_backdrop(&mut mono, &Theme::new(false, true), true);
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            // A monochrome theme sets no colours at all, so DIM is the scrim.
            assert_eq!(mono[(x, y)].fg, buffer[(x, y)].fg, "({x},{y})");
            assert!(mono[(x, y)].modifier.contains(Modifier::DIM), "({x},{y})");
        }
    }
}
