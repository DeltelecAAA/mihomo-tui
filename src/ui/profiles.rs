//! The profiles tab: one row per subscription.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table, Wrap};

use crate::app::App;
use crate::model::format_date;
use crate::profile::Profile;
use crate::ui::text::{compact_bytes, ellipsize, pad, quota_label};
use crate::ui::theme::Theme;

/// Column layout chosen from the available width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Columns {
    Narrow,
    Medium,
    Wide,
}

impl Columns {
    fn for_width(width: u16) -> Self {
        if width >= 96 {
            Self::Wide
        } else if width >= 76 {
            Self::Medium
        } else {
            Self::Narrow
        }
    }
}

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let count = app.profiles.items.len();
    let heading = format!(" {} ", crate::i18n::t_count("chrome.profiles.title", count));
    let block = crate::ui::block(theme, false)
        .title(Line::from(Span::styled(heading, theme.accent_bold())))
        .title_bottom(Line::from(Span::styled(
            format!(
                " {} ",
                ellipsize(
                    &format!(
                        "{} {}",
                        crate::i18n::t("chrome.profiles.root"),
                        app.profiles_dir
                    ),
                    usize::from(area.width).saturating_sub(4)
                )
            ),
            theme.dim(),
        )));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 {
        return;
    }

    if app.profiles.items.is_empty() {
        let lines = vec![
            Line::from(Span::styled(
                crate::i18n::t("chrome.profiles.empty"),
                theme.title(),
            )),
            Line::from(""),
            Line::from(Span::styled(
                crate::i18n::t("chrome.profiles.empty_hint"),
                theme.dim(),
            )),
            Line::from(Span::styled(
                crate::i18n::t("chrome.profiles.empty_note"),
                theme.dim(),
            )),
        ];
        let height = (lines.len() as u16).min(inner.height);
        let rect = Rect {
            y: inner.y + inner.height.saturating_sub(height) / 2,
            height,
            ..inner
        };
        frame.render_widget(
            Paragraph::new(lines)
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
                Constraint::Length(2),
                Constraint::Fill(1),
                Constraint::Length(20),
                Constraint::Length(10),
                Constraint::Length(13),
                Constraint::Length(10),
            ],
            vec![
                "",
                crate::i18n::t("col.name"),
                crate::i18n::t("col.host"),
                crate::i18n::t("col.updated"),
                crate::i18n::t("col.traffic"),
                crate::i18n::t("col.expires"),
            ],
        ),
        Columns::Medium => (
            vec![
                Constraint::Length(2),
                Constraint::Fill(1),
                Constraint::Length(10),
                Constraint::Length(13),
                Constraint::Length(10),
            ],
            vec![
                "",
                crate::i18n::t("col.name"),
                crate::i18n::t("col.updated"),
                crate::i18n::t("col.traffic"),
                crate::i18n::t("col.expires"),
            ],
        ),
        Columns::Narrow => (
            vec![
                Constraint::Length(2),
                Constraint::Fill(1),
                Constraint::Length(9),
                Constraint::Length(12),
            ],
            vec![
                "",
                crate::i18n::t("col.name"),
                crate::i18n::t("col.updated"),
                crate::i18n::t("col.traffic"),
            ],
        ),
    };

    let header = Row::new(
        headers
            .into_iter()
            .map(|header| {
                Cell::from(Span::styled(
                    header,
                    theme.dim().add_modifier(Modifier::BOLD),
                ))
            })
            .collect::<Vec<_>>(),
    );
    let cursor = app.profiles.cursor();
    let rows_len = app.profiles.items.len();
    let rows: Vec<Row> = app
        .profiles
        .items
        .iter()
        .enumerate()
        .map(|(index, profile)| profile_row(profile, app, columns, theme, index == cursor))
        .collect();
    let table = Table::new(rows, constraints)
        .header(header)
        // Weight only: the cells below carry their own colours (active marker,
        // quota warnings) and a foreground here would replace them.
        .row_highlight_style(theme.emphasis())
        .highlight_symbol(theme.cursor_symbol())
        .column_spacing(1);
    // The header occupies the first row of `inner`.
    crate::ui::keep_margin(
        &mut app.profiles.state,
        rows_len,
        inner.height.saturating_sub(1),
    );
    frame.render_stateful_widget(table, inner, &mut app.profiles.state);
    crate::ui::register_rows(
        &mut app.hits,
        Rect {
            y: inner.y.saturating_add(1),
            height: inner.height.saturating_sub(1),
            ..inner
        },
        app.profiles.state.offset(),
        app.profiles.items.len(),
        crate::app::Hit::Profile,
    );
}

fn profile_row(
    profile: &Profile,
    app: &App,
    columns: Columns,
    theme: &Theme,
    selected: bool,
) -> Row<'static> {
    let active = app.profiles.selected.as_deref() == Some(profile.uid.as_str());
    let pending = app.profiles.pending.contains(&profile.uid);
    // Two cells make the active subscription and an in-progress update
    // independently visible, including when both describe the same profile.
    let marker = Line::from(vec![
        Span::styled(
            if active { theme.current_marker() } else { " " },
            theme.ok(),
        ),
        Span::styled(
            if pending {
                theme.spinner(app.spinner)
            } else {
                " "
            },
            theme.warn(),
        ),
    ]);

    // "active subscription" is persistent state, not the keyboard cursor.
    let name_style = if selected {
        theme.selection()
    } else if active {
        theme.ok().add_modifier(Modifier::BOLD)
    } else if pending {
        theme.dim()
    } else {
        theme.text()
    };
    let mut cells = vec![
        Cell::from(marker),
        Cell::from(Span::styled(profile.name.clone(), name_style)),
    ];

    if columns == Columns::Wide {
        cells.push(Cell::from(Span::styled(
            ellipsize(&profile.host(), 20),
            theme.dim(),
        )));
    }
    cells.push(Cell::from(Span::styled(profile.updated_age(), theme.dim())));

    let traffic = &profile.traffic;
    let traffic_style = if traffic.expired() {
        theme.error()
    } else if traffic.percent().is_some_and(|percent| percent >= 90) {
        theme.warn()
    } else {
        theme.text()
    };
    let quota = if columns == Columns::Wide || columns == Columns::Medium {
        quota_label(traffic.used(), traffic.total)
    } else {
        format!(
            "{}/{}",
            compact_bytes(traffic.used()),
            compact_bytes(traffic.total)
        )
    };
    cells.push(Cell::from(Span::styled(pad(&quota, 12), traffic_style)));

    if columns != Columns::Narrow {
        let expire = if traffic.expire == 0 {
            "-".to_string()
        } else if traffic.expired() {
            crate::i18n::t("profiles.expired").to_string()
        } else {
            format_date(traffic.expire as i64)
        };
        cells.push(Cell::from(Span::styled(
            expire,
            if traffic.expired() {
                theme.error()
            } else {
                theme.dim()
            },
        )));
    }
    Row::new(cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Traffic;
    use crate::protocol::Event;
    use crate::settings::Settings;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn profile(name: &str, download: u64, total: u64) -> Profile {
        Profile {
            uid: format!("uid-{name}"),
            name: name.to_string(),
            file: format!("{name}.yaml"),
            url: Some(format!("https://{name}.example/sub")),
            updated_at: Some(crate::model::unix_now() - 3600),
            traffic: Traffic {
                download,
                total,
                expire: 0,
                ..Traffic::default()
            },
            ..Profile::default()
        }
    }

    fn app(profiles: Vec<Profile>) -> App {
        let mut app = App::new(Settings::default(), Vec::new(), None, true, false);
        app.update(Event::Profiles {
            selected: profiles.first().map(|profile| profile.uid.clone()),
            items: profiles,
        });
        app.tab = crate::protocol::Tab::Profiles;
        app.profiles_dir = "/tmp/mihomo-tui/profiles".into();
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
    fn empty_state_explains_the_next_step() {
        let mut app = app(Vec::new());
        let screen = render(&mut app, 80, 18);
        assert!(screen.contains("no subscriptions yet"), "{screen}");
        assert!(screen.contains("press a"));
    }

    #[test]
    fn rows_show_name_and_quota() {
        let mut app = app(vec![profile(
            "alpha",
            12 * 1024 * 1024 * 1024,
            100 * 1024 * 1024 * 1024,
        )]);
        let screen = render(&mut app, 100, 18);
        assert!(screen.contains("alpha"), "{screen}");
        assert!(screen.contains("12.0G/100G"), "{screen}");
        assert!(screen.contains("1h ago"), "{screen}");
        assert!(screen.contains("alpha.example"));
    }

    #[test]
    fn narrow_table_drops_low_value_columns() {
        let mut app = app(vec![profile("alpha", 1024, 2048)]);
        let screen = render(&mut app, 70, 18);
        assert!(screen.contains("alpha"));
        assert!(!screen.contains("EXPIRES"), "{screen}");
        assert!(!screen.contains("HOST"), "{screen}");
    }

    #[test]
    fn active_profile_is_marked() {
        let mut app = app(vec![profile("alpha", 0, 0), profile("beta", 0, 0)]);
        let screen = render(&mut app, 100, 18);
        let row = screen
            .lines()
            .find(|line| line.contains("alpha"))
            .unwrap_or_default();
        assert!(row.contains('●'), "{screen}");
        let beta = screen
            .lines()
            .find(|line| line.contains("beta"))
            .unwrap_or_default();
        assert!(!beta.contains('●'), "{screen}");
    }

    #[test]
    fn pending_profile_shows_a_spinner() {
        let mut app = app(vec![profile("alpha", 0, 0)]);
        app.profiles.pending.insert("uid-alpha".into());
        let screen = render(&mut app, 100, 18);
        let row = screen
            .lines()
            .find(|line| line.contains("alpha"))
            .unwrap_or_default();
        assert!(row.contains('⠋'), "{screen}");
        assert!(
            row.contains('●'),
            "an active update keeps its status: {screen}"
        );
    }

    #[test]
    fn keyboard_cursor_is_distinct_from_the_active_subscription() {
        let mut app = app(vec![profile("alpha", 0, 0), profile("beta", 0, 0)]);
        app.profiles.state.select(Some(1));
        let screen = render(&mut app, 100, 18);
        let alpha = screen.lines().find(|line| line.contains("alpha")).unwrap();
        let beta = screen.lines().find(|line| line.contains("beta")).unwrap();
        assert!(alpha.contains('●') && !alpha.contains('›'), "{screen}");
        assert!(beta.contains('›') && !beta.contains('●'), "{screen}");
    }

    #[test]
    fn expired_quota_is_flagged() {
        let mut app = app(vec![Profile {
            traffic: Traffic {
                download: 10,
                total: 10,
                expire: 1000,
                ..Traffic::default()
            },
            ..profile("alpha", 0, 0)
        }]);
        let screen = render(&mut app, 100, 18);
        assert!(screen.contains("expired"), "{screen}");
    }
}
