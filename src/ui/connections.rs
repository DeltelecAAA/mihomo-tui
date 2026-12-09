//! The connections tab: every live connection with its node and counters.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, Wrap};

use crate::app::App;
use crate::model::{Connection, humanize_bytes};
use crate::ui::search;
use crate::ui::text::{ellipsize, pad};
use crate::ui::theme::Theme;
use crate::ui::{empty_state, text};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Columns {
    Narrow,
    Medium,
    Wide,
}

impl Columns {
    fn for_width(width: u16) -> Self {
        if width >= 110 {
            Self::Wide
        } else if width >= 84 {
            Self::Medium
        } else {
            Self::Narrow
        }
    }
}

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if !app.core_active() {
        empty_state(
            frame,
            area,
            Line::from(Span::styled(
                crate::i18n::t("connections.title"),
                theme.title(),
            )),
            vec![
                Line::from(Span::styled(
                    crate::i18n::t("connections.core_down"),
                    theme.title(),
                )),
                Line::from(""),
                Line::from(Span::styled(
                    crate::i18n::t("connections.core_down_hint"),
                    theme.dim(),
                )),
            ],
            theme,
        );
        return;
    }
    if !app.core.api_ready {
        empty_state(
            frame,
            area,
            Line::from(Span::styled(
                crate::i18n::t("connections.title"),
                theme.title(),
            )),
            vec![
                Line::from(Span::styled(
                    crate::i18n::t("connections.api_down"),
                    theme.title(),
                )),
                Line::from(""),
                Line::from(Span::styled(
                    crate::i18n::t("connections.api_down_hint"),
                    theme.dim(),
                )),
            ],
            theme,
        );
        return;
    }
    if !app.connections.loaded {
        empty_state(
            frame,
            area,
            Line::from(Span::styled(
                crate::i18n::t("connections.title"),
                theme.title(),
            )),
            vec![
                Line::from(Span::styled(
                    crate::i18n::t("connections.loading"),
                    theme.title(),
                )),
                Line::from(""),
                Line::from(Span::styled(
                    format!(
                        "{} {}",
                        theme.spinner(app.spinner),
                        crate::i18n::t("connections.waiting")
                    ),
                    theme.dim(),
                )),
            ],
            theme,
        );
        return;
    }

    let total = app.connections.items.len();
    let heading = if total == 1 {
        format!(
            " {} ",
            crate::i18n::t_args("connections.active", &[("n", "1")])
        )
    } else {
        format!(
            " {} ",
            crate::i18n::t_args("connections.active", &[("n", &total.to_string())])
        )
    };
    let visible = app.visible_connections();
    // The same search row as Proxies, above the card and only while in use.
    let row = search::Search {
        label: crate::i18n::t("search.connections"),
        unit: crate::i18n::t("search.connections_unit"),
        input: &app.connections.filter,
        editing: app.connections.filter_editing,
        shown: visible.len(),
        total,
    };
    let (row_area, card) = search::split(area, row.active());
    if let Some(row_area) = row_area {
        search::draw(frame, row_area, &row, theme);
    }
    let block = crate::ui::block(theme, false)
        .title(Line::from(Span::styled(heading, theme.accent_bold())));
    let inner = block.inner(card);
    frame.render_widget(block, card);
    if inner.height < 3 {
        return;
    }

    draw_status_line(frame, Rect { height: 1, ..inner }, app, theme, total);

    if app.connections.group_by != crate::app::ConnectionsGroupBy::None {
        let groups = app.grouped_connections();
        if !groups.is_empty() {
            let table_area = Rect {
                y: inner.y + 1,
                height: inner.height.saturating_sub(1),
                ..inner
            };
            let viewport = table_area.height.saturating_sub(1);
            crate::ui::keep_margin(&mut app.connections.state, groups.len(), viewport);
            let offset = app.connections.state.offset();
            let selected = app.connections.state.selected();
            let header = Row::new([
                Cell::from(Span::styled(
                    crate::i18n::t(app.connections.group_by.label_key()),
                    theme.dim(),
                )),
                Cell::from(Span::styled("#", theme.dim())),
                Cell::from(Span::styled("DL", theme.dim())),
                Cell::from(Span::styled("UL", theme.dim())),
            ]);
            let rows: Vec<Row> = groups
                .iter()
                .enumerate()
                .map(|(idx, g)| {
                    let is_sel = selected == Some(idx);
                    let marker = if is_sel { theme.cursor_symbol() } else { " " };
                    let style = if is_sel {
                        theme.selection()
                    } else {
                        theme.text()
                    };
                    Row::new([
                        Cell::from(Span::styled(
                            format!("{marker} {}", ellipsize(&g.key, 40)),
                            style,
                        )),
                        Cell::from(Span::styled(g.count.to_string(), style)),
                        Cell::from(Span::styled(humanize_bytes(g.download), style)),
                        Cell::from(Span::styled(humanize_bytes(g.upload), style)),
                    ])
                })
                .collect();
            let table = Table::new(
                rows,
                [
                    Constraint::Fill(1),
                    Constraint::Length(6),
                    Constraint::Length(10),
                    Constraint::Length(10),
                ],
            )
            .header(header)
            .column_spacing(1);
            frame.render_stateful_widget(table, table_area, &mut app.connections.state);
            for vis in 0..usize::from(viewport) {
                let idx = offset + vis;
                if idx >= groups.len() {
                    break;
                }
                app.hits.push((
                    Rect {
                        x: table_area.x,
                        y: table_area.y + 1 + vis as u16,
                        width: table_area.width,
                        height: 1,
                    },
                    crate::app::Hit::Connection(idx),
                ));
            }
            return;
        }
    }

    if visible.is_empty() {
        let message = if app.connections.filter.is_empty() {
            crate::i18n::t("connections.empty")
        } else {
            crate::i18n::t("connections.empty_filter")
        };
        let rect = Rect {
            y: inner.y + 2,
            height: inner.height.saturating_sub(2),
            ..inner
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(message, theme.dim())))
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true }),
            rect,
        );
        return;
    }

    let columns = Columns::for_width(inner.width);
    let (constraints, headers): (Vec<Constraint>, Vec<&str>) = match columns {
        Columns::Wide => (
            vec![
                Constraint::Fill(1),
                Constraint::Length(20),
                Constraint::Length(14),
                Constraint::Length(9),
                Constraint::Length(9),
                Constraint::Length(6),
            ],
            vec![
                crate::i18n::t("col.host"),
                crate::i18n::t("col.chain"),
                crate::i18n::t("col.rule"),
                crate::i18n::t("col.up"),
                crate::i18n::t("col.down"),
                crate::i18n::t("col.age"),
            ],
        ),
        Columns::Medium => (
            vec![
                Constraint::Fill(1),
                Constraint::Length(16),
                Constraint::Length(10),
                Constraint::Length(9),
                Constraint::Length(6),
            ],
            vec![
                crate::i18n::t("col.host"),
                crate::i18n::t("col.chain"),
                crate::i18n::t("col.rule"),
                crate::i18n::t("col.down"),
                crate::i18n::t("col.age"),
            ],
        ),
        Columns::Narrow => (
            vec![
                Constraint::Fill(1),
                Constraint::Length(9),
                Constraint::Length(6),
            ],
            vec![
                crate::i18n::t("col.host"),
                crate::i18n::t("col.down"),
                crate::i18n::t("col.age"),
            ],
        ),
    };
    let rows_len = visible.len();
    let cursor = app.connections.cursor();
    let rows: Vec<Row> = visible
        .iter()
        .enumerate()
        .map(|(index, connection)| connection_row(connection, columns, theme, index == cursor))
        .collect();
    let header = Row::new(headers.into_iter().map(|header| {
        Cell::from(Span::styled(
            header,
            theme.dim().add_modifier(Modifier::BOLD),
        ))
    }));
    let table = Table::new(rows, constraints)
        .header(header)
        // Weight only: the byte counts keep their own colours.
        .row_highlight_style(theme.emphasis())
        .highlight_symbol(theme.cursor_symbol())
        .column_spacing(1);
    let table_area = Rect {
        y: inner.y + 1,
        height: inner.height - 1,
        ..inner
    };
    // The header occupies the first row of `table_area`.
    crate::ui::keep_margin(
        &mut app.connections.state,
        rows_len,
        table_area.height.saturating_sub(1),
    );
    frame.render_stateful_widget(table, table_area, &mut app.connections.state);
    crate::ui::register_rows(
        &mut app.hits,
        Rect {
            y: table_area.y.saturating_add(1),
            height: table_area.height.saturating_sub(1),
            ..table_area
        },
        app.connections.state.offset(),
        rows_len,
        crate::app::Hit::Connection,
    );
}

fn draw_status_line(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, total: usize) {
    // The search row above the card owns the query and the shown/total count;
    // this line only explains the order and the size of the list.
    let spans = vec![
        Span::styled(
            crate::i18n::t_args(
                "connections.sort",
                &[("order", app.connections.sort().label())],
            ),
            theme.dim(),
        ),
        Span::styled(format!(" {} ", theme.bullet()), theme.dim()),
        Span::styled(text::count_label(total, "connection"), theme.dim()),
    ];
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn connection_row(
    connection: &Connection,
    columns: Columns,
    theme: &Theme,
    selected: bool,
) -> Row<'static> {
    // The host is what identifies the row, so it is where the cursor shows its
    // accent; the remaining columns only pick up the weight.
    let host_style = if selected {
        theme.selection()
    } else {
        theme.text()
    };
    let mut cells = vec![Cell::from(Span::styled(connection.target(), host_style))];
    if columns != Columns::Narrow {
        cells.push(Cell::from(Span::styled(
            ellipsize(
                &connection.chain(),
                if columns == Columns::Wide { 20 } else { 16 },
            ),
            theme.dim(),
        )));
        cells.push(Cell::from(Span::styled(
            ellipsize(
                &format!("{} {}", connection.rule, connection.rule_payload),
                if columns == Columns::Wide { 14 } else { 10 },
            ),
            theme.dim(),
        )));
    }
    if columns == Columns::Wide {
        cells.push(Cell::from(Span::styled(
            pad(&humanize_bytes(connection.upload), 8),
            theme.dim(),
        )));
    }
    cells.push(Cell::from(Span::styled(
        pad(&humanize_bytes(connection.download), 8),
        theme.text(),
    )));
    cells.push(Cell::from(Span::styled(
        age_label(connection.age_seconds()),
        theme.dim(),
    )));
    Row::new(cells)
}

fn age_label(seconds: Option<i64>) -> String {
    let Some(seconds) = seconds else {
        return "-".to_string();
    };
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else {
        format!("{}h", seconds / 3600)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ConnSort;
    use crate::model::Metadata;
    use crate::protocol::{CoreState, Event};
    use crate::settings::Settings;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn connection(id: &str, host: &str, download: u64) -> Connection {
        Connection {
            id: id.into(),
            metadata: Metadata {
                host: host.into(),
                destination_port: "443".into(),
                network: "tcp".into(),
                kind: "HTTPS".into(),
                ..Metadata::default()
            },
            download,
            upload: 128,
            start: chrono::Utc::now().to_rfc3339(),
            chains: vec!["hk".into(), "auto".into()],
            rule: "MATCH".into(),
            ..Connection::default()
        }
    }

    fn app(items: Vec<Connection>) -> App {
        let mut app = App::new(Settings::default(), Vec::new(), None, true, false);
        app.tab = crate::protocol::Tab::Connections;
        app.core.state = CoreState::Running;
        app.core.api_ready = true;
        app.update(Event::Connections(items));
        app
    }

    fn render(app: &mut App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                super::draw(frame, area, app, &Theme::new(false, true));
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        crate::ui::screen_lines(&buffer).join("\n")
    }

    #[test]
    fn connection_rows_show_host_chain_and_size() {
        let mut app = app(vec![connection("a", "example.com:443", 2048)]);
        let screen = render(&mut app, 120, 20);
        assert!(screen.contains("example.com:443"), "{screen}");
        assert!(screen.contains("auto → hk"));
        assert!(screen.contains("2.0 KB"));
        assert!(screen.contains("sort: time"));
    }

    #[test]
    fn empty_connection_list_is_explained() {
        let mut app = app(Vec::new());
        let screen = render(&mut app, 90, 20);
        assert!(
            screen.contains(crate::i18n::t("connections.empty")),
            "{screen}"
        );
    }

    #[test]
    fn first_response_is_not_mistaken_for_zero_connections() {
        let mut app = app(Vec::new());
        app.connections.loaded = false;
        let loading = render(&mut app, 90, 20);
        assert!(loading.contains("loading connections"), "{loading}");
        assert!(
            !loading.contains(crate::i18n::t("connections.empty")),
            "{loading}"
        );
        app.update(Event::Connections(Vec::new()));
        let empty = render(&mut app, 90, 20);
        assert!(
            empty.contains(crate::i18n::t("connections.empty")),
            "{empty}"
        );
    }

    #[test]
    fn old_connections_are_hidden_when_api_goes_down() {
        let mut app = app(vec![connection("a", "example.com:443", 2048)]);
        app.update(Event::Core(crate::protocol::CoreStatus {
            state: CoreState::Running,
            api_ready: false,
            ..crate::protocol::CoreStatus::stopped()
        }));
        let unavailable = render(&mut app, 90, 20);
        assert!(
            unavailable.contains("core API unavailable"),
            "{unavailable}"
        );
        assert!(!unavailable.contains("example.com:443"), "{unavailable}");
        app.update(Event::Core(crate::protocol::CoreStatus {
            state: CoreState::Running,
            api_ready: true,
            ..crate::protocol::CoreStatus::stopped()
        }));
        let loading = render(&mut app, 90, 20);
        assert!(loading.contains("loading connections"), "{loading}");
        app.update(Event::Connections(Vec::new()));
        assert!(render(&mut app, 90, 20).contains(crate::i18n::t("connections.empty")));
    }

    #[test]
    fn inactive_core_shows_empty_state() {
        let mut app = app(vec![connection("a", "example.com:443", 1)]);
        app.core.state = CoreState::Stopped;
        let screen = render(&mut app, 90, 20);
        assert!(screen.contains("the core is not running"), "{screen}");
    }

    #[test]
    fn narrow_layout_hides_extra_columns() {
        let mut app = app(vec![connection("a", "example.com:443", 1)]);
        let screen = render(&mut app, 70, 20);
        assert!(screen.contains("example.com:443"));
        assert!(!screen.contains("CHAIN"), "{screen}");
        assert!(!screen.contains("RULE"));
    }

    #[test]
    fn filter_uses_the_shared_search_row_and_disappears_when_cleared() {
        let mut app = app(vec![connection("a", "example.com:443", 1)]);
        let idle = render(&mut app, 100, 20);
        assert!(!idle.contains("Filter connections"), "{idle}");

        app.connections.filter = crate::input::TextInput::new("example");
        app.connections.filter_editing = true;
        let filtering = render(&mut app, 100, 20);
        let mut lines = filtering.lines();
        let row = lines.next().unwrap();
        assert!(row.contains("Filter connections: /example"), "{filtering}");
        assert!(row.contains("· 1/1 connections"), "{filtering}");
        assert!(
            lines.next().unwrap().starts_with("┌ connections"),
            "{filtering}"
        );
        // The row is only for the query; the card still explains the order.
        assert!(filtering.contains("sort: time"), "{filtering}");

        app.connections.filter.clear();
        app.connections.filter_editing = false;
        assert_eq!(render(&mut app, 100, 20), idle);
    }

    #[test]
    fn selected_connection_has_a_visible_cursor_without_reverse_at_each_width() {
        for width in [60, 84, 110] {
            let mut app = app(vec![connection("a", "example.com:443", 1)]);
            let mut terminal = Terminal::new(TestBackend::new(width, 16)).unwrap();
            terminal
                .draw(|frame| super::draw(frame, frame.area(), &mut app, &Theme::new(true, false)))
                .unwrap();
            let buffer = terminal.backend().buffer();
            assert_eq!(buffer[(1, 3)].symbol(), ">", "width {width}");
            assert_eq!(buffer[(3, 3)].symbol(), "e", "width {width}");
            assert!(buffer[(3, 3)].modifier.contains(Modifier::BOLD));
            assert!(
                buffer
                    .content()
                    .iter()
                    .all(|cell| !cell.modifier.contains(Modifier::REVERSED))
            );
            assert!(
                crate::ui::screen_lines(buffer)
                    .join("\n")
                    .contains("example.com:443")
            );
        }
    }

    #[test]
    fn sorting_switches_the_order() {
        let mut app = app(vec![
            connection("small", "small.example", 1),
            connection("big", "big.example", 9000),
        ]);
        app.connections.sort = Some(ConnSort::Download);
        let screen = render(&mut app, 100, 20);
        let big = screen.find("big.example").unwrap();
        let small = screen.find("small.example").unwrap();
        assert!(big < small, "{screen}");
    }
}
