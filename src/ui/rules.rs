//! Rules tab: inspect active routing rules, filter, and simulate domain/IP matches.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table};

use crate::app::{App, Hit};
use crate::ui::search::{self, Search};
use crate::ui::text;
use crate::ui::theme::Theme;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let total = app.rules.items.len();
    let visible: Vec<_> = app
        .visible_rules()
        .into_iter()
        .map(|(i, r)| (i, r.clone()))
        .collect();
    let search_row = Search {
        label: crate::i18n::t("tab.rules"),
        unit: "",
        input: &app.rules.filter,
        editing: app.rules.filter_editing,
        shown: visible.len(),
        total,
    };
    let (row_area, rest) = search::split(area, search_row.active());
    if let Some(row_area) = row_area {
        search::draw(frame, row_area, &search_row, theme);
    }

    let table_area = if let Some(banner) = &app.rules.last_match {
        let [banner_area, tbl] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(rest);
        let line = Line::from(vec![
            Span::styled(" > ", theme.accent_bold()),
            Span::styled(banner.clone(), theme.accent()),
        ]);
        frame.render_widget(Paragraph::new(line), banner_area);
        tbl
    } else {
        rest
    };

    let title = if visible.len() == total {
        format!(" {} ({total}) ", crate::i18n::t("tab.rules"))
    } else {
        format!(
            " {} ({}/{total}) ",
            crate::i18n::t("tab.rules"),
            visible.len()
        )
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_set(theme.border_set())
        .border_style(theme.border_active())
        .title(Span::styled(title, theme.title()));
    let inner = block.inner(table_area);
    frame.render_widget(block, table_area);

    if visible.is_empty() {
        let msg = Paragraph::new(Line::from(Span::styled(
            crate::i18n::t("rules.empty"),
            theme.dim(),
        )));
        frame.render_widget(msg, inner);
        return;
    }

    let viewport = inner.height.saturating_sub(1);
    crate::ui::keep_margin(&mut app.rules.state, visible.len(), viewport);
    let offset = app.rules.state.offset();
    let selected = app.rules.state.selected();

    let header = Row::new([
        Cell::from(Span::styled("#", theme.dim())),
        Cell::from(Span::styled(crate::i18n::t("rules.col.type"), theme.dim())),
        Cell::from(Span::styled(
            crate::i18n::t("rules.col.payload"),
            theme.dim(),
        )),
        Cell::from(Span::styled(crate::i18n::t("rules.col.proxy"), theme.dim())),
    ]);

    let rows: Vec<Row> = visible
        .iter()
        .enumerate()
        .map(|(row_idx, (orig_idx, rule))| {
            let is_sel = selected == Some(row_idx);
            let marker = if is_sel { theme.cursor_symbol() } else { " " };
            let style = if is_sel {
                theme.selection()
            } else {
                theme.text()
            };
            Row::new([
                Cell::from(Span::styled(format!("{marker}{}", orig_idx + 1), style)),
                Cell::from(Span::styled(rule.rule_type.clone(), style)),
                Cell::from(Span::styled(text::ellipsize(&rule.payload, 44), style)),
                Cell::from(Span::styled(
                    rule.proxy.clone(),
                    if is_sel {
                        theme.accent_bold()
                    } else {
                        theme.accent()
                    },
                )),
            ])
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(7),
            Constraint::Length(16),
            Constraint::Fill(1),
            Constraint::Length(18),
        ],
    )
    .header(header)
    .column_spacing(1);

    frame.render_stateful_widget(table, inner, &mut app.rules.state);

    // Register clickable rows, skipping the header row (y = inner.y).
    let data_rows = usize::from(viewport);
    for vis in 0..data_rows {
        let index = offset + vis;
        if index >= visible.len() {
            break;
        }
        app.hits.push((
            Rect {
                x: inner.x,
                y: inner.y + 1 + vis as u16,
                width: inner.width,
                height: 1,
            },
            Hit::Rule(index),
        ));
    }
}
