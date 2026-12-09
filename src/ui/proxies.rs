//! The proxies tab: two independently framed lists on wide terminals, or the
//! focused list alone in a narrow terminal. Only the active cursor is marked.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, Paragraph};

use crate::app::{App, NodeRow, Pane, WIDE_PROXIES};
use crate::model::Group;
use crate::protocol::CoreState;
use crate::ui::search::{self, Search};
use crate::ui::text::{self, latency_label, pad};
use crate::ui::theme::Theme;
use crate::ui::{empty_state, panel};

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    // `update` already derives this from the reported terminal size, so a key
    // that arrives before the next frame sees the right layout. The renderer
    // confirms it against the area it was actually given, which is what keeps
    // the two from drifting apart if the body ever stops spanning the full
    // width.
    app.proxies.wide = area.width >= WIDE_PROXIES;

    if !app.core_active() {
        draw_inactive(frame, area, app, theme);
        return;
    }
    if !app.core.api_ready || app.proxies.catalog.is_none() || !app.proxies.catalog_fresh {
        if let Some(error) = &app.proxies.error {
            draw_unavailable(frame, area, error, app, theme);
        } else {
            let waiting = if app.proxies.catalog.is_some() {
                crate::i18n::t("proxies.waiting_fresh")
            } else {
                crate::i18n::t("proxies.waiting")
            };
            empty_state(
                frame,
                area,
                title(theme, crate::i18n::t("pane.proxies")),
                vec![
                    Line::from(Span::styled(
                        crate::i18n::t("proxies.connecting"),
                        theme.title(),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        format!("{} {waiting}", theme.spinner(app.spinner)),
                        theme.dim(),
                    )),
                ],
                theme,
            );
        }
        return;
    }

    // The search belongs to the current group, not either card's header, and
    // it only takes a row while a query exists.
    let row = Search {
        label: crate::i18n::t("search.nodes"),
        unit: crate::i18n::t("search.nodes_unit"),
        input: &app.proxies.filter,
        editing: app.proxies.filter_editing,
        shown: app.visible_nodes().len(),
        total: app.current_group().map_or(0, |group| group.members.len()),
    };
    let (row_area, cards) = search::split(area, row.active());
    if let Some(row_area) = row_area {
        search::draw(frame, row_area, &row, theme);
    }

    if app.proxies.wide {
        let left = (cards.width / 3).clamp(22, 34);
        // One unframed cell separates the two independently focused cards.
        let [groups, _, nodes] = Layout::horizontal([
            Constraint::Length(left),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(cards);
        let groups = panel(
            frame,
            groups,
            title(theme, crate::i18n::t("pane.groups")),
            app.proxies.focus == Pane::Groups,
            theme,
        );
        let nodes = panel(
            frame,
            nodes,
            title(theme, crate::i18n::t("pane.nodes")),
            app.proxies.focus == Pane::Nodes,
            theme,
        );
        draw_groups(frame, groups, app, theme);
        draw_nodes(frame, nodes, app, theme);
    } else {
        // One framed list owns the whole area and the keyboard focus.
        let showing_nodes = app.proxies.focus == Pane::Nodes;
        let title_text = if showing_nodes {
            crate::i18n::t("pane.nodes")
        } else {
            crate::i18n::t("pane.groups")
        };
        let inner = panel(frame, cards, title(theme, title_text), true, theme);
        if showing_nodes {
            draw_nodes(frame, inner, app, theme);
        } else {
            draw_groups(frame, inner, app, theme);
        }
    }
}

fn clip_label(value: &str, max: usize, theme: &Theme) -> String {
    if theme.unicode {
        text::ellipsize(value, max)
    } else if text::width(value) <= max {
        value.to_string()
    } else if max == 0 {
        String::new()
    } else {
        format!("{}~", text::truncate(value, max - 1))
    }
}

/// A card title with the padding the border expects.
fn title(theme: &Theme, text: &str) -> Line<'static> {
    Line::from(Span::styled(format!(" {text} "), theme.accent_bold()))
}

fn draw_inactive(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let mut lines: Vec<Line> = Vec::new();
    match &app.core.state {
        CoreState::Starting => {
            lines.push(Line::from(Span::styled(
                format!(
                    "{} {}",
                    theme.spinner(app.spinner),
                    crate::i18n::t("status.starting")
                ),
                theme.warn(),
            )));
        }
        CoreState::Error(error) => {
            lines.push(Line::from(Span::styled(
                crate::i18n::t("proxies.core_down"),
                theme.title(),
            )));
            lines.push(Line::from(""));
            for line in error.lines() {
                lines.push(Line::from(Span::styled(line.to_string(), theme.error())));
            }
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                crate::i18n::t("proxies.core_down_hint"),
                theme.text(),
            )));
        }
        _ => {
            lines.push(Line::from(Span::styled(
                crate::i18n::t("proxies.core_down"),
                theme.title(),
            )));
            lines.push(Line::from(""));
            if app.profiles.selected.is_none() {
                // First run: telling someone to start the core "with the
                // selected subscription" is meaningless before they add one.
                lines.push(Line::from(Span::styled(
                    crate::i18n::t("proxies.no_profile"),
                    theme.title(),
                )));
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    crate::i18n::t("proxies.no_profile_hint"),
                    theme.text(),
                )));
                lines.push(Line::from(""));
            } else {
                lines.push(Line::from(Span::styled(
                    crate::i18n::t("proxies.start_hint"),
                    theme.text(),
                )));
            }
            lines.push(Line::from(Span::styled(
                crate::i18n::t_args(
                    "proxies.ports",
                    &[
                        ("port", &app.settings.mixed_port.to_string()),
                        (
                            "api",
                            &format!("{}:{}", app.settings.api_host, app.settings.api_port),
                        ),
                        ("mode", app.mode.label()),
                    ],
                ),
                theme.dim(),
            )));
        }
    }
    empty_state(
        frame,
        area,
        title(theme, crate::i18n::t("pane.proxies")),
        lines,
        theme,
    );
}

fn draw_unavailable(frame: &mut Frame, area: Rect, error: &str, app: &App, theme: &Theme) {
    let action = if app.core.state == CoreState::External {
        crate::i18n::t("proxies.api_external")
    } else {
        crate::i18n::t("proxies.api_start")
    };
    let lines = vec![
        Line::from(Span::styled(
            crate::i18n::t("proxies.api_down"),
            theme.title(),
        )),
        Line::from(""),
        Line::from(Span::styled(error.to_string(), theme.error())),
        Line::from(""),
        Line::from(Span::styled(action, theme.text())),
    ];
    empty_state(
        frame,
        area,
        title(theme, crate::i18n::t("pane.proxies")),
        lines,
        theme,
    );
}

fn group_line(
    group: &Group,
    width: usize,
    theme: &Theme,
    focused: bool,
    selected: bool,
) -> Line<'static> {
    let kind = group.kind.short();
    let cursor = text::width(theme.cursor_symbol());
    let name_width = width.saturating_sub(cursor + kind.len() + 1).max(1);
    let name = pad(&clip_label(&group.name, name_width, theme), name_width);
    // The cursor is part of the line so it can be coloured: `highlight_symbol`
    // would draw it in the highlight style, which has to stay colour-neutral to
    // keep the latency column readable.
    let (marker, marker_style) = if selected {
        if focused {
            (theme.cursor_symbol(), theme.selection())
        } else {
            (theme.context_symbol(), theme.dim())
        }
    } else {
        ("  ", theme.dim())
    };
    Line::from(vec![
        Span::styled(marker.to_string(), marker_style),
        Span::styled(
            name,
            if selected && focused {
                theme.selection()
            } else {
                theme.text()
            },
        ),
        Span::styled(
            kind.to_string(),
            if selected && focused {
                theme.emphasis()
            } else {
                theme.dim()
            },
        ),
    ])
}

fn draw_groups(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if area.height < 2 {
        return;
    }
    let focused = app.proxies.focus == Pane::Groups;
    let count = app
        .proxies
        .catalog
        .as_ref()
        .map(|catalog| catalog.groups.len())
        .unwrap_or(0);
    let style = if focused {
        theme.accent_bold()
    } else {
        theme.dim()
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("{} ", crate::i18n::t("pane.groups")), style),
            Span::styled(format!("{} {count}", theme.bullet()), theme.dim()),
        ])),
        Rect { height: 1, ..area },
    );

    let list_area = Rect {
        y: area.y + 1,
        height: area.height - 1,
        ..area
    };
    let Some(catalog) = app.proxies.catalog.clone() else {
        return;
    };
    let cursor = app.proxies.group_cursor();
    let items: Vec<ListItem> = catalog
        .groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            ListItem::new(group_line(
                group,
                usize::from(list_area.width),
                theme,
                focused,
                index == cursor,
            ))
        })
        .collect();
    // The cursor lives inside each line, so the list itself must not move rows
    // around under it or paint them: `selection()` here would recolour every
    // span of the row, latency included.
    let list = List::new(items).scroll_padding(crate::app::SCROLL_MARGIN);
    frame.render_stateful_widget(list, list_area, &mut app.proxies.groups);
    crate::ui::register_rows(
        &mut app.hits,
        list_area,
        app.proxies.groups.offset(),
        catalog.groups.len(),
        crate::app::Hit::Group,
    );
}

fn draw_nodes(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if area.height < 2 {
        return;
    }
    let focused = app.proxies.focus == Pane::Nodes;
    let group_name = app
        .current_group()
        .map(|group| group.name.clone())
        .unwrap_or_default();
    let group_kind = app
        .current_group()
        .map(|group| group.kind.short())
        .unwrap_or("");
    let total = app
        .current_group()
        .map(|group| group.members.len())
        .unwrap_or(0);

    draw_nodes_header(
        frame,
        Rect { height: 1, ..area },
        theme,
        focused,
        app.proxies.wide,
        GroupHeading {
            name: &group_name,
            kind: group_kind,
            total,
            sort: app.proxies.sort,
        },
    );

    let list_area = Rect {
        y: area.y + 1,
        height: area.height - 1,
        ..area
    };
    let nodes = app.visible_nodes();
    if nodes.is_empty() {
        let message = if total == 0 {
            crate::i18n::t("proxies.empty_group").to_string()
        } else {
            crate::i18n::t("proxies.empty_filter").to_string()
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(message, theme.dim()))),
            list_area,
        );
        return;
    }
    let cursor = app.proxies.node_cursor();
    let items: Vec<ListItem> = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| {
            ListItem::new(node_line(
                node,
                usize::from(list_area.width),
                theme,
                focused,
                index == cursor,
            ))
        })
        .collect();
    let list = List::new(items).scroll_padding(crate::app::SCROLL_MARGIN);
    frame.render_stateful_widget(list, list_area, &mut app.proxies.nodes);
    crate::ui::register_rows(
        &mut app.hits,
        list_area,
        app.proxies.nodes.offset(),
        nodes.len(),
        crate::app::Hit::Node,
    );
}

/// What the nodes header says about the group it belongs to.
struct GroupHeading<'a> {
    name: &'a str,
    kind: &'a str,
    total: usize,
    sort: crate::app::NodeSort,
}

fn draw_nodes_header(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    focused: bool,
    wide: bool,
    heading: GroupHeading<'_>,
) {
    let GroupHeading {
        name,
        kind,
        total,
        sort,
    } = heading;
    let breadcrumb = if wide {
        ""
    } else if theme.unicode {
        crate::i18n::t("proxies.breadcrumb")
    } else {
        "< groups "
    };
    let mut details = format!(
        " {} {kind} {} {}",
        theme.bullet(),
        theme.bullet(),
        text::count_label(total, "node")
    );
    // The order is only worth a label when it is not the group's own.
    if sort != crate::app::NodeSort::Listed {
        details.push_str(&format!(" {} {}", theme.bullet(), sort.label()));
    }
    let name_width = usize::from(area.width)
        .saturating_sub(text::width(breadcrumb))
        .saturating_sub(text::width(&details));
    let name = clip_label(name, name_width, theme);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(breadcrumb, theme.dim()),
            Span::styled(
                name,
                if focused {
                    theme.accent_bold()
                } else {
                    theme.text()
                },
            ),
            Span::styled(details, theme.dim()),
        ])),
        area,
    );
}

fn node_line(
    node: &NodeRow,
    width: usize,
    theme: &Theme,
    focused: bool,
    selected: bool,
) -> Line<'static> {
    // Only the current node gets a marker; a dot on every row would mark
    // nothing and cost two cells per line.
    let current = if node.pending {
        theme.spinner(0).to_string()
    } else if node.current {
        theme.current_marker().to_string()
    } else {
        " ".to_string()
    };
    let kind = if node.is_group {
        crate::i18n::t("proxies.kind_group").to_string()
    } else {
        node.kind.clone()
    };
    let delay = if node.pending {
        if theme.unicode { "…" } else { "..." }.to_string()
    } else {
        let base = latency_label(node.delay);
        let spark = crate::model::delay_sparkline(&node.history, theme.unicode);
        if spark.is_empty() || base.len() + spark.len() + 1 > 10 {
            base
        } else {
            format!("{spark} {base}")
        }
    };
    let cursor = text::width(theme.cursor_symbol());
    let fixed = cursor + 2 + 1 + 9 + 1 + 1 + 8;
    let name_width = width.saturating_sub(fixed).max(4);
    let name = pad(&clip_label(&node.name, name_width, theme), name_width);
    // Three independent signals on the cursor row: the accent, the weight, and
    // the chevron. The latency colour stays its own so "fast vs timed out" is
    // still readable on the row you are looking at.
    let (marker, marker_style) = if selected {
        if focused {
            (theme.cursor_symbol(), theme.selection())
        } else {
            (theme.context_symbol(), theme.dim())
        }
    } else {
        ("  ", theme.dim())
    };
    let name_style = if selected && focused {
        theme.selection()
    } else if node.current {
        theme.accent_bold()
    } else {
        theme.text()
    };
    let mut kind_style = theme.dim();
    if node.is_group {
        kind_style = kind_style.add_modifier(Modifier::ITALIC);
    }
    if selected && focused {
        kind_style = kind_style.add_modifier(Modifier::BOLD);
    }
    let delay_style = if node.pending {
        theme.warn()
    } else {
        theme.latency(node.delay)
    };
    Line::from(vec![
        Span::styled(marker.to_string(), marker_style),
        Span::styled(format!("{current} "), {
            // The current-node dot keeps its own colour (green/yellow/grey)
            // and picks up the weight of the row it sits on.
            let base = if node.current {
                theme.ok()
            } else if node.pending {
                theme.warn()
            } else {
                theme.dim()
            };
            if selected && focused {
                base.patch(theme.emphasis())
            } else {
                base
            }
        }),
        Span::styled(name, name_style),
        Span::raw(" "),
        Span::styled(pad(&clip_label(&kind, 9, theme), 9), kind_style),
        Span::raw(" "),
        Span::styled(
            pad(&delay, 8),
            if selected && focused {
                delay_style.patch(theme.emphasis())
            } else {
                delay_style
            },
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::TextInput;
    use crate::protocol::Event;
    use crate::settings::Settings;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn app() -> App {
        let mut app = App::new(Settings::default(), Vec::new(), None, false, false);
        let catalog = serde_json::from_str(
            r#"{"proxies":{
              "auto":{"name":"auto","type":"URLTest","all":["香港 01","jp"],"now":"香港 01"},
              "manual":{"name":"manual","type":"Selector","all":["香港 01","jp","auto"],"now":"jp"},
              "香港 01":{"name":"香港 01","type":"Vmess","history":[{"delay":42}]},
              "jp":{"name":"jp","type":"Trojan"}
            }}"#,
        )
        .unwrap();
        let catalog = crate::model::Catalog::parse(&catalog, None).unwrap();
        app.core.state = CoreState::Running;
        app.core.api_ready = true;
        app.update(Event::Catalog(std::sync::Arc::new(catalog)));
        app.tab = crate::protocol::Tab::Proxies;
        app
    }

    fn render_with_theme(
        app: &mut App,
        width: u16,
        height: u16,
        theme: Theme,
    ) -> (ratatui::buffer::Buffer, Option<(u16, u16)>) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| super::draw(frame, frame.area(), app, &theme))
            .unwrap();
        let backend = terminal.backend();
        let position = backend.cursor_position();
        let cursor = backend.cursor_visible().then_some((position.x, position.y));
        (backend.buffer().clone(), cursor)
    }

    fn render(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let (buffer, _) = render_with_theme(app, width, height, Theme::new(false, true));
        crate::ui::screen_lines(&buffer)
    }

    #[test]
    fn wide_layout_shows_two_independent_focused_cards() {
        let mut app = app();
        let lines = render(&mut app, 100, 20);
        let screen = lines.join("\n");
        assert!(screen.contains("groups"), "{screen}");
        assert!(screen.contains("auto"));
        assert!(screen.contains("香港 01"));
        assert!(screen.contains("42 ms"));
        assert!(screen.contains("node"));
        // No search is in use, so the row is absent and the cards start at the
        // very top of the body.
        assert!(!screen.contains("Filter nodes"), "{screen}");
        assert!(lines[0].contains("groups"), "{screen}");
        // Two whole borders have exactly one unframed column between them.
        assert_eq!(lines[0].matches('┌').count(), 2, "{screen}");
        assert_eq!(lines[0].matches('┐').count(), 2, "{screen}");
        assert_eq!(lines[0].chars().nth(32), Some('┐'), "{screen}");
        assert_eq!(lines[0].chars().nth(33), Some(' '), "{screen}");
        assert_eq!(lines[0].chars().nth(34), Some('┌'), "{screen}");
        assert_eq!(lines[9].chars().nth(32), Some('│'), "{screen}");
        assert_eq!(lines[9].chars().nth(33), Some(' '), "{screen}");
        assert_eq!(lines[9].chars().nth(34), Some('│'), "{screen}");
        assert_eq!(lines[19].chars().nth(32), Some('┘'), "{screen}");
        assert_eq!(lines[19].chars().nth(33), Some(' '), "{screen}");
        assert_eq!(lines[19].chars().nth(34), Some('└'), "{screen}");
        assert!(!screen.contains('┬'), "{screen}");
    }

    #[test]
    fn only_the_focused_pane_has_an_active_border_and_cursor_marker() {
        use ratatui::style::{Color, Modifier};

        let mut app = app();
        for focus in [Pane::Groups, Pane::Nodes] {
            app.proxies.focus = focus;
            let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    super::draw(frame, area, &mut app, &Theme::new(true, true));
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            assert!(
                buffer
                    .content()
                    .iter()
                    .all(|cell| !cell.modifier.contains(Modifier::REVERSED))
            );
            let (group_cursor, node_cursor) = if focus == Pane::Groups {
                ("›", "·")
            } else {
                ("·", "›")
            };
            assert_eq!(buffer[(1, 2)].symbol(), group_cursor);
            assert_eq!(buffer[(35, 2)].symbol(), node_cursor);
            let selected_x = if focus == Pane::Groups { 3 } else { 37 };
            assert!(buffer[(selected_x, 2)].modifier.contains(Modifier::BOLD));
            if focus == Pane::Nodes {
                // The selected row still keeps the current-node and name
                // semantics instead of painting a uniform highlight bar.
                assert_eq!(buffer[(37, 2)].fg, Color::Green);
                assert_eq!(buffer[(39, 2)].fg, Color::Cyan);
            }
            assert_eq!(
                buffer[(0, 0)].fg,
                if focus == Pane::Groups {
                    Color::Cyan
                } else {
                    Color::DarkGray
                }
            );
            assert_eq!(
                buffer[(34, 0)].fg,
                if focus == Pane::Nodes {
                    Color::Cyan
                } else {
                    Color::DarkGray
                }
            );
        }
    }

    #[test]
    fn a_click_selects_the_node_under_it_and_a_double_click_applies_it() {
        use crate::protocol::{Command, MouseAction, MouseEvent};
        let mut app = app();
        app.proxies.focus = Pane::Nodes;
        // Drawing is what fills `hits`, so one frame is drawn first.
        let _ = render_with_theme(&mut app, 100, 20, Theme::new(false, true));
        let row = app
            .hits
            .iter()
            .find(|(_, hit)| matches!(hit, crate::app::Hit::Node(1)))
            .map(|(rect, _)| *rect)
            .expect("the second node row is on screen");
        let point = MouseEvent {
            action: MouseAction::Click,
            column: row.x + 1,
            row: row.y,
        };
        let commands = app.update(Event::Mouse(point));
        assert!(commands.is_empty(), "a click never activates");
        assert_eq!(app.proxies.node_cursor(), 1, "the click moved the cursor");

        let commands = app.update(Event::Mouse(MouseEvent {
            action: MouseAction::DoubleClick,
            ..point
        }));
        assert!(
            matches!(commands.as_slice(), [Command::SelectNode { .. }]),
            "{commands:?}"
        );
    }

    #[test]
    fn ascii_cards_keep_one_column_gap_at_wide_breakpoint() {
        let mut app = app();
        let (buffer, cursor) =
            render_with_theme(&mut app, WIDE_PROXIES, 16, Theme::new(false, false));
        let left = (WIDE_PROXIES / 3).clamp(22, 34);
        assert!(app.proxies.wide);
        assert_eq!(cursor, None);
        assert_eq!(buffer[(left - 1, 0)].symbol(), "+");
        assert_eq!(buffer[(left, 0)].symbol(), " ");
        assert_eq!(buffer[(left + 1, 0)].symbol(), "+");
        assert_eq!(buffer[(left - 1, 7)].symbol(), "|");
        assert_eq!(buffer[(left, 7)].symbol(), " ");
        assert_eq!(buffer[(left + 1, 7)].symbol(), "|");
        assert_eq!(buffer[(left - 1, 15)].symbol(), "+");
        assert_eq!(buffer[(left, 15)].symbol(), " ");
        assert_eq!(buffer[(left + 1, 15)].symbol(), "+");
        assert_eq!(buffer[(1, 2)].symbol(), ">");
        let lines = crate::ui::screen_lines(&buffer);
        assert!(!lines.join("\n").contains("Filter nodes"), "{lines:#?}");
    }

    #[test]
    fn an_active_search_takes_the_top_row_and_gives_it_back() {
        let mut app = app();
        let idle = render(&mut app, 100, 20);
        // Starting a search inserts exactly one row above both cards.
        app.proxies.filter_editing = true;
        let editing = render(&mut app, 100, 20);
        assert!(editing[0].contains("Filter nodes: /"), "{editing:#?}");
        assert!(editing[1].contains("groups"), "{editing:#?}");
        assert_eq!(
            editing[1..19],
            idle[0..18],
            "the cards shift down one row and keep every line"
        );

        app.proxies.filter = TextInput::new("香港");
        app.proxies.filter_editing = false;
        let filtered = render(&mut app, 100, 20);
        assert!(filtered[0].contains("Filter nodes: /香港"), "{filtered:#?}");
        assert!(filtered[0].contains("1/2 nodes"), "{filtered:#?}");

        // Clearing the query removes the row again: the list regains the line.
        app.proxies.filter.clear();
        assert_eq!(render(&mut app, 100, 20), idle);
    }

    #[test]
    fn narrow_layout_shows_only_groups_until_drilled() {
        let mut app = app();
        let lines = render(&mut app, 70, 20);
        let screen = lines.join("\n");
        assert!(screen.contains("groups"));
        assert!(!app.proxies.wide);
        assert!(!screen.contains("‹ groups"));
        app.update(Event::Key(ratatui::crossterm::event::KeyEvent::new(
            ratatui::crossterm::event::KeyCode::Enter,
            ratatui::crossterm::event::KeyModifiers::NONE,
        )));
        let lines = render(&mut app, 70, 20);
        let screen = lines.join("\n");
        assert!(screen.contains("香港 01"), "{screen}");
        assert!(screen.contains("‹ groups"), "{screen}");
    }

    #[test]
    fn narrow_layout_always_shows_the_focused_list() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut app = app();
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        render(&mut app, 70, 20);
        app.update(key(KeyCode::Enter));
        let nodes = render(&mut app, 70, 20).join("\n");
        assert!(nodes.contains("‹ groups"), "{nodes}");
        app.update(key(KeyCode::Tab));
        let groups = render(&mut app, 70, 20).join("\n");
        assert!(groups.contains("groups ·"), "{groups}");
        assert!(!groups.contains("‹ groups"), "{groups}");
        app.update(key(KeyCode::Char('j')));
        assert_eq!(app.current_group_name().as_deref(), Some("manual"));
        app.update(key(KeyCode::Tab));
        let nodes = render(&mut app, 70, 20).join("\n");
        assert!(nodes.contains("‹ groups"), "{nodes}");
    }

    #[test]
    fn lost_api_hides_old_catalog_until_a_fresh_response() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut app = app();
        let catalog = app.proxies.catalog.clone().unwrap();
        app.update(Event::Core(crate::protocol::CoreStatus {
            state: CoreState::Running,
            api_ready: false,
            error: Some("connection refused".into()),
            ..crate::protocol::CoreStatus::stopped()
        }));
        let unavailable = render(&mut app, 70, 20).join("\n");
        assert!(unavailable.contains("connection refused"), "{unavailable}");
        assert!(!unavailable.contains("香港 01"), "{unavailable}");
        let commands = app.update(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert!(commands.is_empty(), "stale nodes must not be selectable");
        app.update(Event::Catalog(catalog.clone()));
        assert!(
            !app.proxies.catalog_fresh,
            "late response while offline is stale"
        );
        let offline = render(&mut app, 70, 20).join("\n");
        assert!(offline.contains("connection refused"), "{offline}");

        app.update(Event::Core(crate::protocol::CoreStatus {
            state: CoreState::Running,
            api_ready: true,
            ..crate::protocol::CoreStatus::stopped()
        }));
        let waiting = render(&mut app, 70, 20).join("\n");
        assert!(waiting.contains("fresh /proxies"), "{waiting}");
        assert!(!waiting.contains("香港 01"), "{waiting}");
        app.update(Event::Catalog(catalog));
        let ready = render(&mut app, 70, 20).join("\n");
        assert!(ready.contains("groups · 2"), "{ready}");
        assert!(!ready.contains("fresh /proxies"), "{ready}");
        app.update(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        let nodes = render(&mut app, 70, 20).join("\n");
        assert!(nodes.contains("香港 01"), "{nodes}");
    }

    #[test]
    fn inactive_core_shows_empty_state() {
        let mut app = app();
        app.core.state = CoreState::Stopped;
        let lines = render(&mut app, 80, 18);
        let screen = lines.join("\n");
        assert!(screen.contains("not running"), "{screen}");
        // No subscription yet: point at the profiles tab instead of telling the
        // user to start a core that has nothing to run.
        assert!(screen.contains("no subscription yet"), "{screen}");
        assert!(screen.contains("press 3, then a"), "{screen}");

        // With a subscription selected the start hint comes back.
        app.update(crate::protocol::Event::Profiles {
            items: vec![crate::profile::Profile {
                uid: "u1".into(),
                name: "sub".into(),
                file: "u1.yaml".into(),
                ..crate::profile::Profile::default()
            }],
            selected: Some("u1".into()),
        });
        let lines = render(&mut app, 80, 18);
        let screen = lines.join("\n");
        assert!(screen.contains("press s"), "{screen}");
    }

    #[test]
    fn api_error_is_explained() {
        let mut app = app();
        app.proxies.catalog = None;
        app.proxies.error = Some("connection refused".into());
        let lines = render(&mut app, 80, 18);
        let screen = lines.join("\n");
        assert!(
            screen.contains(crate::i18n::t("proxies.api_down")),
            "{screen}"
        );
        assert!(screen.contains("connection refused"));
    }

    #[test]
    fn current_node_is_marked() {
        let mut app = app();
        let lines = render(&mut app, 100, 20);
        assert!(
            lines.iter().any(|line| line.contains("● 香港 01")),
            "{lines:#?}"
        );
    }

    #[test]
    fn search_is_not_shown_for_stale_or_unavailable_catalogs() {
        let mut app = app();
        app.proxies.filter = TextInput::new("jp");
        app.proxies.filter_editing = true;
        for (active, api_ready, fresh) in [
            (false, true, true),
            (true, false, true),
            (true, true, false),
        ] {
            app.core.state = if active {
                CoreState::Running
            } else {
                CoreState::Stopped
            };
            app.core.api_ready = api_ready;
            app.proxies.catalog_fresh = fresh;
            let (buffer, cursor) = render_with_theme(&mut app, 60, 16, Theme::new(false, true));
            let lines = crate::ui::screen_lines(&buffer);
            assert!(!lines.join("\n").contains("Filter nodes:"), "{lines:#?}");
            assert_eq!(cursor, None);
        }
    }

    #[test]
    fn minimum_size_search_survives_submission_and_groups_focus_without_selecting() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut app = app();
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        let lines = render(&mut app, 60, 16);
        // Idle: no search row, the single card owns the whole body.
        assert!(!lines.join("\n").contains("Filter nodes"), "{lines:#?}");
        assert_eq!(lines[0].chars().next(), Some('┌'));
        assert_eq!(lines[15].chars().next(), Some('└'));
        assert!(!app.proxies.wide);

        assert!(app.update(key(KeyCode::Char('/'))).is_empty());
        assert_eq!(app.proxies.focus, Pane::Nodes);
        for ch in ['j', 'p'] {
            assert!(app.update(key(KeyCode::Char(ch))).is_empty());
        }
        let (buffer, cursor) = render_with_theme(&mut app, 60, 16, Theme::new(false, true));
        let lines = crate::ui::screen_lines(&buffer);
        assert!(lines[0].contains("Filter nodes: /jp"), "{lines:#?}");
        assert!(lines[0].contains("1/2 nodes"), "{lines:#?}");
        assert_eq!(cursor, Some((18, 0)));
        // The row costs one list line and nothing else.
        assert_eq!(lines[1].chars().next(), Some('┌'));
        assert!(lines[2].contains("url-test"), "{lines:#?}");
        assert!(lines[2].contains("2 nodes"), "{lines:#?}");
        assert!(!lines[2].contains("/jp"), "{lines:#?}");
        assert_eq!(app.proxies.nodes.selected(), Some(0));
        assert!(
            app.update(key(KeyCode::Enter)).is_empty(),
            "Enter submits the filter"
        );
        assert!(!app.proxies.filter_editing);
        assert!(!app.proxies.pending.contains("jp"));
        assert!(app.update(key(KeyCode::Tab)).is_empty());
        assert_eq!(app.proxies.focus, Pane::Groups);
        let (buffer, cursor) = render_with_theme(&mut app, 60, 16, Theme::new(false, true));
        let lines = crate::ui::screen_lines(&buffer);
        assert_eq!(cursor, None);
        assert!(lines[0].contains("Filter nodes: /jp"), "{lines:#?}");
        assert!(lines[0].contains("1/2 nodes"), "{lines:#?}");
        assert_eq!(lines[1].matches('┌').count(), 1);
        assert!(!lines[1].contains("nodes"));
        assert!(app.update(key(KeyCode::Char('j'))).is_empty());
        assert_eq!(app.current_group_name().as_deref(), Some("manual"));
        let lines = render(&mut app, 60, 16);
        assert!(lines[0].contains("Filter nodes: /jp"), "{lines:#?}");
        assert!(lines[0].contains("1/3 nodes"), "{lines:#?}");
        assert!(app.update(key(KeyCode::Esc)).is_empty());
        let lines = render(&mut app, 60, 16);
        assert!(!lines.join("\n").contains("Filter nodes"), "{lines:#?}");
        assert_eq!(lines[0].chars().next(), Some('┌'), "{lines:#?}");
        assert_eq!(app.proxies.focus, Pane::Groups);
    }

    #[test]
    fn cursor_tracks_char_index_not_line_end_at_both_minimum_and_wide_widths() {
        for width in [60, WIDE_PROXIES] {
            let mut app = app();
            app.proxies.focus = Pane::Nodes;
            app.proxies.filter = TextInput::new("ab界jp");
            app.proxies.filter.home();
            for _ in 0..3 {
                app.proxies.filter.right();
            }
            app.proxies.filter_editing = true;
            let (buffer, cursor) = render_with_theme(&mut app, width, 16, Theme::new(false, true));
            let lines = crate::ui::screen_lines(&buffer);
            assert!(lines[0].contains("Filter nodes: /ab界jp"), "{lines:#?}");
            assert_eq!(cursor, Some((20, 0)), "{lines:#?}");
            assert_eq!(text::width(&lines[0]), usize::from(width));
            app.proxies.filter.right();
            let (_, cursor) = render_with_theme(&mut app, width, 16, Theme::new(false, true));
            assert_eq!(cursor, Some((21, 0)));
        }
    }

    #[test]
    fn long_mixed_width_names_and_filter_keep_count_header_and_cursor_in_view() {
        let mut app = app();
        std::sync::Arc::make_mut(app.proxies.catalog.as_mut().unwrap()).groups[0].name =
            "用户名VeryLong用户界面".repeat(12);
        app.proxies.focus = Pane::Nodes;
        app.proxies.filter =
            TextInput::new(format!("{}jp{}", "开始".repeat(50), "结束".repeat(50)));
        app.proxies.filter_editing = true;
        for width in [60, WIDE_PROXIES] {
            // Start from the same half-way cursor for every width: the query
            // is long enough that both ends must scroll into view.
            app.proxies.filter.home();
            for _ in 0..100 {
                app.proxies.filter.right();
            }
            let (buffer, cursor) = render_with_theme(&mut app, width, 16, Theme::new(false, true));
            let lines = crate::ui::screen_lines(&buffer);
            let (x, y) = cursor.expect("filter owns the terminal cursor");
            assert_eq!(y, 0);
            assert!(x >= 16 && x < width - 13, "cursor={cursor:?} {lines:#?}");
            // The character under the cursor is always inside the viewport.
            assert!(lines[0].contains('j'), "{lines:#?}");
            assert!(lines[0].contains("0/2 nodes"), "{lines:#?}");
            assert_eq!(text::width(&lines[0]), usize::from(width));
            assert!(lines[2].contains("url-test"), "{lines:#?}");
            assert!(lines[2].contains("2 nodes"), "{lines:#?}");
            assert!(
                lines[2].contains('…'),
                "group name must fit before details: {lines:#?}"
            );
            app.proxies.filter.home();
            let (buffer, cursor) = render_with_theme(&mut app, width, 16, Theme::new(false, true));
            let lines = crate::ui::screen_lines(&buffer);
            assert_eq!(cursor, Some((16, 0)));
            assert!(lines[0].contains("开始"), "{lines:#?}");
            app.proxies.filter.end();
            let (buffer, cursor) = render_with_theme(&mut app, width, 16, Theme::new(false, true));
            let lines = crate::ui::screen_lines(&buffer);
            assert!(cursor.unwrap().0 < width - 13);
            assert!(lines[0].contains("结束"), "{lines:#?}");
        }
    }

    #[test]
    fn ascii_monochrome_long_query_retains_plain_markers_and_visible_counts() {
        use ratatui::style::Color;

        let mut app = app();
        std::sync::Arc::make_mut(app.proxies.catalog.as_mut().unwrap()).groups[0].name =
            "verylongusername".repeat(10);
        app.proxies.filter = TextInput::new("verylongquery".repeat(20));
        app.proxies.filter_editing = true;
        app.proxies.focus = Pane::Nodes;
        let (buffer, cursor) = render_with_theme(&mut app, 60, 16, Theme::new(false, false));
        let lines = crate::ui::screen_lines(&buffer);
        assert!(lines[0].is_ascii(), "{lines:#?}");
        assert!(lines[0].contains("Filter nodes: /<"), "{lines:#?}");
        assert!(lines[0].contains("0/2 nodes"), "{lines:#?}");
        assert_eq!(cursor.unwrap().1, 0);
        assert!(lines[2].contains("url-test"), "{lines:#?}");
        assert!(lines[2].contains("2 nodes"), "{lines:#?}");
        assert!(lines[2].contains('~'), "ASCII truncation: {lines:#?}");
        assert!(
            buffer
                .content()
                .iter()
                .all(|cell| cell.fg == Color::Reset && cell.bg == Color::Reset)
        );
    }
}
