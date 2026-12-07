//! The logs tab: a virtualised, filterable view of core and app output.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::App;
use crate::model::LogLine;
use crate::ui::search;
use crate::ui::text;
use crate::ui::text::ellipsize;
use crate::ui::theme::Theme;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let total = app.logs.lines.len();
    let shown = app.visible_logs().len();
    // The same search row as Proxies, above the card and only while in use.
    let row = search::Search {
        label: crate::i18n::t("search.logs"),
        unit: crate::i18n::t("search.logs_unit"),
        input: &app.logs.filter,
        editing: app.logs.filter_editing,
        shown,
        total,
    };
    let (row_area, card) = search::split(area, row.active());
    if let Some(row_area) = row_area {
        search::draw(frame, row_area, &row, theme);
    }
    let block = crate::ui::block(theme, false)
        .title(Line::from(Span::styled(
            format!(
                " {} ",
                crate::i18n::t_args("logs.title", &[("n", &total.to_string())])
            ),
            theme.accent_bold(),
        )))
        .title_bottom(Line::from(Span::styled(
            format!(
                " {} ",
                crate::i18n::t_args(
                    "logs.app_log",
                    &[(
                        "path",
                        &ellipsize(&app.app_log, usize::from(card.width).saturating_sub(14)),
                    )],
                )
            ),
            theme.dim(),
        )));
    let inner = block.inner(card);
    frame.render_widget(block, card);
    if inner.height == 0 {
        return;
    }
    let list_area = Rect {
        y: inner.y + 1,
        height: inner.height.saturating_sub(1),
        ..inner
    };
    app.logs.viewport_height = usize::from(list_area.height);
    let ids = app.visible_log_ids();
    app.logs.reconcile(&ids, None, false);
    let top = app.logs.top;
    draw_status_line(frame, Rect { height: 1, ..inner }, app, theme, ids.len());
    // Registered before `visible` is taken: that borrows the app.
    crate::ui::register_rows(&mut app.hits, list_area, top, ids.len(), |index| {
        crate::app::Hit::LogLine(ids[index])
    });
    let visible = app.visible_logs();
    if list_area.height == 0 {
        return;
    }
    if visible.is_empty() {
        let message = if total == 0 {
            crate::i18n::t("logs.empty")
        } else {
            crate::i18n::t("logs.empty_filter")
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(message, theme.dim()))),
            list_area,
        );
        return;
    }

    // The first row belongs to the log, never to an overlaid "older" counter.
    let start = app.logs.top;
    let end = (start + usize::from(list_area.height)).min(visible.len());
    let lines: Vec<Line> = visible[start..end]
        .iter()
        .enumerate()
        .map(|(offset, line)| {
            log_line(
                line,
                usize::from(list_area.width),
                app.logs.selected_seq == Some(ids[start + offset]),
                theme,
            )
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), list_area);
}

fn draw_status_line(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, shown: usize) {
    let (first, last) = if shown == 0 {
        (0, 0)
    } else {
        (
            app.logs.top + 1,
            (app.logs.top + app.logs.viewport_height).min(shown),
        )
    };
    let state = if app.logs.follow {
        "following"
    } else {
        "paused"
    };
    let separator = format!(" {} ", theme.bullet());
    let status = format!(
        "{state}{separator}{first}-{last}/{shown}{separator}total {}{separator}+{} new",
        app.logs.lines.len(),
        app.logs.new_count,
    );
    let status = clip(&status, usize::from(area.width), theme.unicode);
    let spans = vec![Span::styled(
        status,
        if app.logs.follow {
            theme.ok()
        } else {
            theme.warn()
        },
    )];
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Keep only whole terminal graphemes; a cut is always visible, even in ASCII.
fn clip(value: &str, max: usize, unicode: bool) -> String {
    if text::width(value) <= max {
        return value.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let marker = if unicode {
        "…".to_string()
    } else {
        ".".repeat(max.min(3))
    };
    let budget = max - text::width(&marker);
    let mut output = String::new();
    let mut used = 0;
    let span = Span::raw(value);
    for grapheme in span.styled_graphemes(Style::default()) {
        let cells = text::width(grapheme.symbol);
        if used + cells > budget {
            break;
        }
        output.push_str(grapheme.symbol);
        used += cells;
    }
    output.push_str(&marker);
    output
}

/// Control characters must not turn one retained entry into several list rows.
fn one_line(value: &str) -> String {
    value
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
        .chars()
        .map(|ch| if ch.is_control() { '?' } else { ch })
        .collect()
}

fn log_line(line: &LogLine, width: usize, selected: bool, theme: &Theme) -> Line<'static> {
    let cursor = if selected { "> " } else { "  " };
    let prefix = format!("{} {} {} ", line.ts, line.level.tag(), line.source.tag());
    let message = one_line(&line.text);
    let budget = width.saturating_sub(text::width(cursor));
    if text::width(&prefix) >= budget {
        return Line::from(vec![
            Span::styled(cursor, theme.selection()),
            Span::styled(
                clip(&format!("{prefix}{message}"), budget, theme.unicode),
                theme.text(),
            ),
        ]);
    }
    let emphasis = if selected {
        Modifier::BOLD
    } else {
        Modifier::empty()
    };
    Line::from(vec![
        Span::styled(cursor, theme.accent_bold()),
        Span::styled(format!("{} ", line.ts), theme.dim().add_modifier(emphasis)),
        Span::styled(
            format!("{} ", line.level.tag()),
            theme.level(line.level).add_modifier(emphasis),
        ),
        Span::styled(
            format!("{} ", line.source.tag()),
            theme.dim().add_modifier(emphasis),
        ),
        Span::styled(
            clip(&message, budget - text::width(&prefix), theme.unicode),
            theme.level(line.level).add_modifier(emphasis),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LogLevel;
    use crate::protocol::{CoreState, Event};
    use crate::settings::Settings;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn app() -> App {
        let mut app = App::new(Settings::default(), Vec::new(), None, true, false);
        app.tab = crate::protocol::Tab::Logs;
        app.core.state = CoreState::Running;
        app.app_log = "/tmp/app.log".into();
        app
    }

    fn render(app: &mut App, width: u16, height: u16) -> String {
        // Rendering at a size means the terminal is that size: the page height
        // popups scroll by comes from the reported viewport, not from the frame.
        app.update(Event::Resize { width, height });
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                super::draw(frame, area, app, &Theme::new(false, app.unicode));
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        crate::ui::screen_lines(&buffer).join("\n")
    }

    #[test]
    fn lines_are_shown_with_level_and_source() {
        let mut app = app();
        app.update(Event::Log(LogLine::app(LogLevel::Info, "core started")));
        app.update(Event::Log(LogLine::app(LogLevel::Error, "boom")));
        let screen = render(&mut app, 90, 16);
        assert!(screen.contains("INF app core started"), "{screen}");
        assert!(screen.contains("ERR app boom"), "{screen}");
        assert!(screen.contains("follow"));
    }

    #[test]
    fn only_the_tail_is_rendered() {
        let mut app = app();
        for index in 0..500 {
            app.update(Event::Log(LogLine::app(
                LogLevel::Info,
                format!("line {index}"),
            )));
        }
        let screen = render(&mut app, 90, 16);
        assert!(screen.contains("line 499"), "{screen}");
        assert!(!screen.contains("line 0 "), "{screen}");
        assert!(
            screen.contains("line 487"),
            "the first row must not be covered: {screen}"
        );
        assert!(!screen.contains("older"), "{screen}");
    }

    #[test]
    fn scrolling_back_pauses_follow() {
        let mut app = app();
        for index in 0..50 {
            app.update(Event::Log(LogLine::app(
                LogLevel::Info,
                format!("line {index}"),
            )));
        }
        app.update(Event::Key(ratatui::crossterm::event::KeyEvent::new(
            ratatui::crossterm::event::KeyCode::Char('k'),
            ratatui::crossterm::event::KeyModifiers::NONE,
        )));
        let screen = render(&mut app, 90, 16);
        assert!(screen.contains("paused"));
        assert!(screen.contains("line 48"), "{screen}");
        app.update(Event::Log(LogLine::app(LogLevel::Info, "line 50")));
        let paused = render(&mut app, 90, 16);
        assert!(paused.contains("line 48"), "{paused}");
        assert!(!paused.contains("line 50"), "{paused}");
        app.update(Event::Key(ratatui::crossterm::event::KeyEvent::new(
            ratatui::crossterm::event::KeyCode::Char('G'),
            ratatui::crossterm::event::KeyModifiers::NONE,
        )));
        assert!(render(&mut app, 90, 16).contains("line 50"));
    }

    #[test]
    fn empty_log_shows_a_message() {
        let mut app = app();
        let screen = render(&mut app, 90, 16);
        assert!(screen.contains("no output yet"), "{screen}");
    }

    #[test]
    fn filter_narrows_lines() {
        let mut app = app();
        app.update(Event::Log(LogLine::app(LogLevel::Info, "alpha")));
        app.update(Event::Log(LogLine::app(LogLevel::Info, "beta")));
        app.logs.filter = crate::input::TextInput::new("beta");
        let screen = render(&mut app, 90, 16);
        assert!(screen.contains("beta"));
        assert!(!screen.contains("alpha"));
        assert!(screen.contains("/beta"));
    }

    fn press(app: &mut App, code: ratatui::crossterm::event::KeyCode) {
        app.update(Event::Key(ratatui::crossterm::event::KeyEvent::new(
            code,
            ratatui::crossterm::event::KeyModifiers::NONE,
        )));
    }

    /// The whole frame, so modal overlays are included.
    fn render_frame(app: &mut App, width: u16, height: u16) -> String {
        app.update(Event::Resize { width, height });
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| crate::ui::draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        crate::ui::screen_lines(&buffer).join("\n")
    }

    #[test]
    fn the_first_key_fills_the_viewport_from_the_first_line() {
        let mut app = app();
        for index in 0..60 {
            app.update(Event::Log(LogLine::app(
                LogLevel::Info,
                format!("line {index:02}"),
            )));
        }
        press(&mut app, ratatui::crossterm::event::KeyCode::Char('g'));
        let screen = render(&mut app, 90, 16);
        assert!(screen.contains("line 00"), "{screen}");
        assert!(screen.contains("line 01"), "{screen}");
        assert!(app.logs.top == 0);
        // The selected row is the loudest cue on the page; the first row is
        // still a log line, not a counter that replaced it.
        assert!(app.logs.selected_seq.is_some());
    }

    #[test]
    fn pages_move_by_the_visible_height_and_keep_their_rows() {
        let mut app = app();
        for index in 0..60 {
            app.update(Event::Log(LogLine::app(
                LogLevel::Info,
                format!("line {index:02}"),
            )));
        }
        press(&mut app, ratatui::crossterm::event::KeyCode::Char('g'));
        let first = render(&mut app, 90, 16);
        let height = app.logs.viewport_height;
        assert!(height > 2, "the list needs a real viewport");
        let margin = crate::app::SCROLL_MARGIN.min((height - 1) / 2);
        press(&mut app, ratatui::crossterm::event::KeyCode::PageDown);
        // The cursor moved a page, and the window kept `margin` rows of context
        // below it instead of parking it on the last drawn row.
        assert_eq!(app.logs.top, height - 1 - margin);
        let second = render(&mut app, 90, 16);
        let last_first_page = format!("line {:02}", height - 2);
        assert!(
            first.contains(&last_first_page),
            "the page must be full: {first}"
        );
        assert!(
            second.contains(&format!("line {height:02}")),
            "the next page continues without a gap: {second}"
        );
        // Once the cursor is off the edge, a page moves the window by a full
        // page rather than by a page minus the margin.
        let settled = app.logs.top;
        press(&mut app, ratatui::crossterm::event::KeyCode::PageDown);
        assert_eq!(app.logs.top, settled + height - 1);
    }

    #[test]
    fn enter_shows_the_whole_retained_line_while_the_list_stays_compact() {
        let mut app = app();
        let long = format!("needle {} tail", "香港节点故障详情".repeat(30));
        app.update(Event::Log(LogLine::app(LogLevel::Info, long.clone())));
        let list = render(&mut app, 60, 16);
        assert!(list.contains('…'), "a cut entry must say so: {list}");
        assert!(!list.contains("tail"), "{list}");
        press(&mut app, ratatui::crossterm::event::KeyCode::Enter);
        let detail = render_frame(&mut app, 60, 16);
        assert!(detail.contains("Log line (retained)"), "{detail}");
        assert!(detail.contains("needle"), "{detail}");
        assert!(detail.contains("message"), "{detail}");
        // Long messages wrap and the detail scrolls to the very end.
        for _ in 0..10 {
            press(&mut app, ratatui::crossterm::event::KeyCode::PageDown);
        }
        let end = render_frame(&mut app, 60, 16);
        assert!(end.contains("tail"), "{end}");
        press(&mut app, ratatui::crossterm::event::KeyCode::Esc);
        assert!(app.overlay.is_none());
        let back = render(&mut app, 60, 16);
        assert_eq!(back, list, "returning keeps the same row in view");
    }
}
