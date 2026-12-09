//! Modal overlays: text prompts, confirmations, the mode picker, help and the
//! connection detail view.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use crate::app::{ConfirmDialog, InputDialog, Overlay};
use crate::model::Mode;
use crate::ui::centered;
use crate::ui::hints::HELP;
use crate::ui::text::{ellipsize, ellipsize_left, pad, width};
use crate::ui::theme::Theme;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut crate::app::App, theme: &Theme) {
    let Some(overlay) = app.overlay.clone() else {
        return;
    };
    // A modal owns the entire pointer hit-map while open, so background rows
    // can never be matched by mistake.
    app.hits.clear();
    match &overlay {
        Overlay::Input(dialog) => draw_input(frame, area, app, dialog, theme),
        Overlay::Confirm(dialog) => draw_confirm(frame, area, app, dialog, theme),
        Overlay::ModePicker { cursor } => draw_mode_picker(frame, area, app, *cursor, theme),
        Overlay::Help { scroll } => draw_help(frame, area, app, *scroll, theme),
        Overlay::Info {
            title,
            body,
            scroll,
        } => draw_info(frame, area, app, title, body, *scroll, theme),
        Overlay::Panel(dialog) => draw_panel(frame, area, app, dialog, theme),
        Overlay::Palette { input, cursor } => draw_palette(frame, area, app, input, *cursor, theme),
        Overlay::EndpointPicker { cursor } => {
            draw_endpoint_picker(frame, area, app, *cursor, theme)
        }
    }
}

/// The details popup: a short form of knobs behind one settings row.
fn draw_panel(
    frame: &mut Frame,
    area: Rect,
    app: &mut crate::app::App,
    dialog: &crate::app::PanelDialog,
    theme: &Theme,
) {
    let rows = app.panel_rows(dialog.rows);
    let width = 64u16.min(area.width.saturating_sub(4)).max(30);
    let height = (rows.len() as u16 + 4).min(area.height);
    let rect = centered(area, width, height);
    frame.render_widget(Clear, rect);
    let block = frame_block(dialog.owner.label(), theme, width);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height == 0 {
        return;
    }

    let cursor = width_of(theme.cursor_symbol());
    let label_width = rows
        .iter()
        .map(|row| width_of(row.label))
        .max()
        .unwrap_or(0)
        .min(usize::from(inner.width).saturating_sub(8));
    // Reserve the cells the trailing hint needs on the selected row, so it is
    // not clipped off the right edge (where the value used to run).
    let hint_width = 4;
    let value_width = usize::from(inner.width)
        .saturating_sub(cursor + label_width + 1 + hint_width)
        .max(4);
    let value_x = inner.x + u16::try_from(cursor + label_width + 1).unwrap_or(0);
    let mut caret = None;
    let lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let marked = index == dialog.cursor;
            let editing = if marked && row.kind == crate::settings::FieldKind::Text {
                dialog.editing.as_ref()
            } else {
                None
            };
            // While typing, show the window around the real cursor and put the
            // terminal cursor there: an ellipsized tail with no caret was the
            // reason editing this form felt blind.
            let (value, cursor_cells) = match editing {
                Some(input) => input_window(input.value(), input.cursor(), value_width),
                None => (ellipsize_left(&row.value, value_width), 0),
            };
            if editing.is_some() {
                caret = Some((
                    value_x + u16::try_from(cursor_cells).unwrap_or(0),
                    inner.y + u16::try_from(index).unwrap_or(0),
                ));
            }
            let mut spans = vec![
                Span::styled(
                    if marked {
                        theme.cursor_symbol().to_string()
                    } else {
                        " ".repeat(cursor)
                    },
                    if marked {
                        theme.selection()
                    } else {
                        theme.dim()
                    },
                ),
                // The label names the row, so it is read-allowed text, not
                // secondary metadata: grey here made the whole form look
                // disabled (the card page has always used the accent).
                Span::styled(
                    pad(row.label, label_width),
                    if marked {
                        theme.selection()
                    } else {
                        theme.accent()
                    },
                ),
                Span::raw(" "),
                Span::styled(
                    pad(&value, value_width),
                    if marked {
                        theme.emphasis()
                    } else {
                        theme.text()
                    },
                ),
            ];
            // Only the rows with a list behind them advertise it.
            let hint = match (row.kind, marked) {
                (crate::settings::FieldKind::Choice, true) => " ‹ ›",
                _ => "",
            };
            spans.push(Span::styled(pad(hint, hint_width), theme.dim()));
            if marked {
                // A form row has no semantic colour to protect, so the accent
                // covers the row: one bar, impossible to miss.
                spans = spans
                    .into_iter()
                    .map(|span| span.patch_style(theme.selection()))
                    .collect();
            }
            Line::from(spans)
        })
        .collect();
    let body = Rect {
        height: inner.height.saturating_sub(1),
        ..inner
    };
    frame.render_widget(Paragraph::new(lines), body);
    app.hits.push((rect, crate::app::Hit::ModalFrame));
    crate::ui::register_rows(
        &mut app.hits,
        body,
        0,
        rows.len(),
        crate::app::Hit::PanelRow,
    );
    if let Some((x, y)) = caret {
        frame.set_cursor_position((x.min(inner.right().saturating_sub(1)), y));
    }
    let hint: String = if dialog.editing.is_some() {
        // The keys first: a description is not an instruction, and an empty one
        // used to leave a dangling separator here.
        let owner_hint = crate::app::setting_hint(dialog.owner);
        if owner_hint.is_empty() {
            crate::i18n::t("overlay.save_cancel").to_string()
        } else {
            format!("{} · {owner_hint}", crate::i18n::t("overlay.save_cancel"))
        }
    } else if dialog.choosing.is_some() {
        crate::i18n::t("overlay.pick_option").to_string()
    } else {
        let what = match rows.get(dialog.cursor).map(|row| row.kind) {
            Some(crate::settings::FieldKind::Choice) => crate::i18n::t("overlay.enter_pick"),
            Some(crate::settings::FieldKind::Text) => crate::i18n::t("overlay.enter_edit"),
            Some(crate::settings::FieldKind::Toggle) => crate::i18n::t("overlay.enter_toggle"),
            _ => crate::i18n::t("overlay.esc_back"),
        };
        if what == crate::i18n::t("overlay.esc_back") {
            what.to_string()
        } else {
            format!("{what} · {}", crate::i18n::t("overlay.esc_back"))
        }
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            ellipsize(&format!(" {hint}"), usize::from(inner.width)),
            theme.dim(),
        ))),
        Rect {
            y: inner.bottom().saturating_sub(1),
            height: 1,
            ..inner
        },
    );
    // The open option list of a choice row sits under the row it belongs to,
    // aligned with the value column instead of covering the labels.
    if let Some(option) = dialog.choosing {
        if let Some(row) = rows.get(dialog.cursor)
            && !row.options.is_empty()
        {
            let list_width = crate::ui::option_list_width(row.options, theme)
                .min(width.saturating_sub(2))
                .max(12);
            let list_height = row.options.len() as u16 + 2;
            let y = inner.y + u16::try_from(dialog.cursor + 1).unwrap_or(0);
            let list = crate::ui::fit_inside(
                Rect {
                    x: if value_x + list_width > inner.right() {
                        inner.right().saturating_sub(list_width)
                    } else {
                        value_x
                    },
                    y,
                    width: list_width,
                    height: list_height,
                },
                area,
            );
            crate::ui::option_list(frame, list, row.label, row.options, option, theme);
            let list_inner = Rect {
                x: list.x.saturating_add(1),
                y: list.y.saturating_add(1),
                width: list.width.saturating_sub(2),
                height: list.height.saturating_sub(2),
            };
            crate::ui::register_rows(
                &mut app.hits,
                list_inner,
                0,
                row.options.len(),
                crate::app::Hit::ChoiceOption,
            );
        }
    }
}

fn width_of(text: &str) -> usize {
    width(text)
}

fn frame_block(title: &str, theme: &Theme, width: u16) -> Block<'static> {
    crate::ui::block(theme, true).title(Line::from(Span::styled(
        ellipsize(&format!(" {title} "), usize::from(width).saturating_sub(2)),
        theme.title(),
    )))
}

fn draw_input(
    frame: &mut Frame,
    area: Rect,
    app: &mut crate::app::App,
    dialog: &InputDialog,
    theme: &Theme,
) {
    let box_width = 66u16.min(area.width.saturating_sub(4));
    let rect = centered(area, box_width, 6);
    app.hits.push((rect, crate::app::Hit::ModalFrame));
    frame.render_widget(Clear, rect);
    let block = frame_block(&dialog.title, theme, box_width);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 3 {
        return;
    }

    let hint = Line::from(Span::styled(
        ellipsize(&dialog.hint, usize::from(inner.width)),
        theme.dim(),
    ));
    frame.render_widget(Paragraph::new(hint), Rect { height: 1, ..inner });

    let value = if dialog.secret {
        "•".repeat(dialog.input.value().chars().count())
    } else {
        dialog.input.value().to_string()
    };
    let prompt_width = 2u16;
    let available = usize::from(inner.width.saturating_sub(prompt_width));
    let (shown, cursor_cells) = input_window(&value, dialog.input.cursor(), available);
    let line = Line::from(vec![
        Span::styled("› ", theme.accent_bold()),
        Span::styled(shown, theme.text()),
    ]);
    let input_area = Rect {
        y: inner.y + 1,
        height: 1,
        ..inner
    };
    frame.render_widget(Paragraph::new(line), input_area);

    let x = inner.x + prompt_width + u16::try_from(cursor_cells).unwrap_or(0);
    frame.set_cursor_position((x.min(inner.right().saturating_sub(1)), inner.y + 1));

    let footer = Line::from(vec![
        Span::styled("Enter", theme.hint_key()),
        Span::styled(
            format!(" {} · ", crate::i18n::t("hint.confirm")),
            theme.dim(),
        ),
        Span::styled("Esc", theme.hint_key()),
        Span::styled(format!(" {}", crate::i18n::t("hint.cancel")), theme.dim()),
    ]);
    frame.render_widget(
        Paragraph::new(footer),
        Rect {
            y: inner.y + 2,
            height: 1,
            ..inner
        },
    );
}

/// Render a single-line viewport around the *actual* cursor. Both the text
/// window and cursor column use terminal cell widths, including CJK input.
fn input_window(value: &str, cursor: usize, available: usize) -> (String, usize) {
    if available == 0 {
        return (String::new(), 0);
    }
    let chars: Vec<char> = value.chars().collect();
    let cells: Vec<usize> = chars.iter().map(|ch| width(&ch.to_string())).collect();
    let cursor = cursor.min(chars.len());
    // Keep one cell for an end-of-line cursor. Away from the end, also make
    // room for the character under the cursor and a right truncation marker.
    let right = if cursor < chars.len() {
        (cells[cursor] + usize::from(cursor + 1 < chars.len())).min(available.saturating_sub(1))
    } else {
        0
    };
    let left_budget = available.saturating_sub(1 + right);
    let mut start = cursor;
    let mut left_width = 0;
    while start > 0 {
        let next_width = cells[start - 1];
        let marker = usize::from(start > 1);
        if left_width + next_width + marker > left_budget {
            break;
        }
        start -= 1;
        left_width += next_width;
    }

    let mut shown = String::new();
    if start > 0 {
        shown.push('…');
    }
    shown.extend(chars[start..cursor].iter().copied());
    let cursor_cells = (usize::from(start > 0) + left_width).min(available - 1);
    let mut used = usize::from(start > 0) + left_width;
    let mut end = cursor;
    while end < chars.len() {
        let marker = usize::from(end + 1 < chars.len());
        if used + cells[end] + marker > available {
            break;
        }
        shown.push(chars[end]);
        used += cells[end];
        end += 1;
    }
    if end < chars.len() && used < available {
        shown.push('…');
    }
    (shown, cursor_cells)
}

fn draw_confirm(
    frame: &mut Frame,
    area: Rect,
    app: &mut crate::app::App,
    dialog: &ConfirmDialog,
    theme: &Theme,
) {
    let width = 60u16.min(area.width.saturating_sub(4));
    let rect = centered(area, width, 8);
    frame.render_widget(Clear, rect);
    let block = frame_block(&dialog.title, theme, width);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 3 {
        return;
    }
    let body = Paragraph::new(dialog.body.clone())
        .wrap(Wrap { trim: true })
        .style(theme.text());
    frame.render_widget(
        body,
        Rect {
            height: inner.height.saturating_sub(2),
            ..inner
        },
    );
    app.hits.push((rect, crate::app::Hit::ModalFrame));
    let confirm_text = format!("[ Enter {} ] ", dialog.confirm_label);
    let cancel_text = format!("Esc {}", crate::i18n::t("hint.cancel"));
    let buttons = Line::from(vec![
        Span::styled("[ ", theme.dim()),
        Span::styled("Enter", theme.hint_key()),
        Span::styled(format!(" {} ", dialog.confirm_label), theme.text()),
        Span::styled("] ", theme.dim()),
        Span::styled("   Esc", theme.hint_key()),
        Span::styled(format!(" {}", crate::i18n::t("hint.cancel")), theme.dim()),
    ]);
    let button_row = Rect {
        y: inner.y + inner.height - 1,
        height: 1,
        ..inner
    };
    frame.render_widget(Paragraph::new(buttons), button_row);
    let accept_w = u16::try_from(width_of(&confirm_text))
        .unwrap_or(0)
        .min(button_row.width);
    app.hits.push((
        Rect {
            width: accept_w,
            ..button_row
        },
        crate::app::Hit::ConfirmAccept,
    ));
    let cancel_x = button_row.x.saturating_add(accept_w).saturating_add(3);
    if cancel_x < button_row.right() {
        let cancel_w = u16::try_from(width_of(&cancel_text))
            .unwrap_or(0)
            .min(button_row.right().saturating_sub(cancel_x));
        app.hits.push((
            Rect {
                x: cancel_x,
                width: cancel_w,
                ..button_row
            },
            crate::app::Hit::ConfirmCancel,
        ));
    }
}

fn draw_mode_picker(
    frame: &mut Frame,
    area: Rect,
    app: &mut crate::app::App,
    cursor: usize,
    theme: &Theme,
) {
    let width = 30u16.min(area.width.saturating_sub(4));
    let rect = centered(area, width, 7);
    frame.render_widget(Clear, rect);
    let block = frame_block(crate::i18n::t("overlay.mode_title"), theme, width);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let lines: Vec<Line> = Mode::ALL
        .iter()
        .enumerate()
        .map(|(index, mode)| {
            let marker = if index == cursor {
                theme.current_marker()
            } else {
                " "
            };
            let style = if index == cursor {
                theme.accent_bold()
            } else {
                theme.text()
            };
            let suffix = if *mode == app.mode {
                crate::i18n::t("overlay.active")
            } else {
                ""
            };
            Line::from(vec![
                Span::styled(format!(" {marker} "), theme.accent()),
                Span::styled(mode.label().to_string(), style),
                Span::styled(suffix.to_string(), theme.dim()),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
    app.hits.push((rect, crate::app::Hit::ModalFrame));
    crate::ui::register_rows(
        &mut app.hits,
        inner,
        0,
        Mode::ALL.len(),
        crate::app::Hit::ModeOption,
    );
}

fn help_lines(theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (index, section) in HELP.iter().enumerate() {
        if index > 0 {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(Span::styled(
            crate::i18n::t(section.title).to_string(),
            theme.accent_bold(),
        )));
        for (keys, label) in section.rows {
            lines.push(Line::from(vec![
                Span::styled(pad(keys, 16), theme.hint_key()),
                Span::styled(crate::i18n::t(label).to_string(), theme.text()),
            ]));
        }
    }
    lines
}

fn help_line_count() -> usize {
    HELP.iter()
        .map(|section| 1 + section.rows.len())
        .sum::<usize>()
        + HELP.len().saturating_sub(1)
}

/// Returns (maximum first row, page height) for the help modal at `area`.
pub(crate) fn help_scroll_metrics(area: Rect) -> (usize, usize) {
    let width = 72u16.min(area.width.saturating_sub(4));
    let total = help_line_count();
    let height = (total as u16 + 3).min(area.height.saturating_sub(2));
    let inner = Block::bordered().inner(centered(area, width, height));
    let page = usize::from(inner.height);
    (total.saturating_sub(page), page)
}

fn draw_help(
    frame: &mut Frame,
    area: Rect,
    app: &mut crate::app::App,
    scroll: usize,
    theme: &Theme,
) {
    let width = 72u16.min(area.width.saturating_sub(4));
    let lines = help_lines(theme);
    let height = (lines.len() as u16 + 3).min(area.height.saturating_sub(2));
    let rect = centered(area, width, height);
    app.hits.push((rect, crate::app::Hit::ModalFrame));
    frame.render_widget(Clear, rect);
    let block = frame_block(crate::i18n::t("overlay.keys_title"), theme, width);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let max_scroll = lines.len().saturating_sub(usize::from(inner.height));
    let scroll = scroll.min(max_scroll);
    let paragraph = Paragraph::new(lines)
        .scroll((u16::try_from(scroll).unwrap_or(0), 0))
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, inner);
}

fn info_area(area: Rect) -> Rect {
    let width = 76u16.min(area.width.saturating_sub(4));
    let height = 18u16.min(area.height.saturating_sub(2));
    Block::bordered().inner(centered(area, width, height))
}

/// Hard-wrap by terminal grapheme width so the viewport and scroll limit agree.
/// Unlike `Paragraph::scroll`, progress counts the *wrapped* rows, not the
/// number of newlines in the original retained message.
fn info_rows(body: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 {
        return Vec::new();
    }
    let mut rows = Vec::new();
    for raw in body.split('\n') {
        let display: String = raw
            .replace('\t', "\\t")
            .replace('\r', "\\r")
            .chars()
            .map(|ch| if ch.is_control() { '?' } else { ch })
            .collect();
        let span = Span::raw(display.as_str());
        let mut row = String::new();
        let mut used = 0;
        // Remember where the last space was, so a break lands between words when
        // one is available. Prose (the `i` explanations) is unreadable wrapped
        // mid-word; YAML lines are short enough that this never changes them.
        let mut last_space: Option<(usize, usize)> = None;
        for grapheme in span.styled_graphemes(ratatui::style::Style::default()) {
            let cells = width(grapheme.symbol);
            if used + cells > max_width && !row.is_empty() {
                match last_space.take() {
                    Some((byte, cells_before)) if cells_before > max_width / 3 => {
                        let rest = row.split_off(byte);
                        let rest = rest.trim_start_matches(' ').to_string();
                        rows.push(std::mem::take(&mut row));
                        used = width(&rest);
                        row = rest;
                    }
                    _ => {
                        rows.push(std::mem::take(&mut row));
                        used = 0;
                    }
                }
            }
            if grapheme.symbol == " " {
                last_space = Some((row.len(), used));
            }
            // Even a two-cell grapheme in a one-cell viewport must advance.
            if cells > max_width {
                row.push('?');
                used = 1;
            } else {
                row.push_str(grapheme.symbol);
                used += cells;
            }
        }
        rows.push(row);
    }
    rows
}

/// Returns (maximum first wrapped row, page height) at the real overlay size.
pub(crate) fn info_scroll_metrics(body: &str, area: Rect) -> (usize, usize) {
    let inner = info_area(area);
    let page = usize::from(inner.height.saturating_sub(1));
    let total = info_rows(body, usize::from(inner.width)).len();
    (total.saturating_sub(page), page)
}

fn draw_info(
    frame: &mut Frame,
    area: Rect,
    app: &mut crate::app::App,
    title: &str,
    body: &str,
    scroll: usize,
    theme: &Theme,
) {
    let width = 76u16.min(area.width.saturating_sub(4));
    let height = 18u16.min(area.height.saturating_sub(2));
    let rect = centered(area, width, height);
    app.hits.push((rect, crate::app::Hit::ModalFrame));
    frame.render_widget(Clear, rect);
    let block = frame_block(title, theme, width);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let page = usize::from(inner.height.saturating_sub(1));
    let rows = info_rows(body, usize::from(inner.width));
    let scroll = scroll.min(rows.len().saturating_sub(page));
    let end = scroll.saturating_add(page).min(rows.len());
    let lines: Vec<Line> = rows[scroll..end]
        .iter()
        .map(|row| Line::from(Span::styled(row.clone(), theme.text())))
        .collect();
    frame.render_widget(
        Paragraph::new(lines),
        Rect {
            height: inner.height.saturating_sub(1),
            ..inner
        },
    );
    if inner.height > 0 {
        let first = if rows.is_empty() { 0 } else { scroll + 1 };
        let footer = format!(
            " rows {first}-{end}/{} {} j/k PgUp/PgDn g/G {} Esc ",
            rows.len(),
            theme.bullet(),
            theme.bullet(),
        );
        frame.render_widget(
            Paragraph::new(Span::styled(
                ellipsize(&footer, usize::from(inner.width)),
                theme.dim(),
            )),
            Rect {
                y: inner.bottom() - 1,
                height: 1,
                ..inner
            },
        );
    }
}

fn draw_palette(
    frame: &mut Frame,
    area: Rect,
    app: &mut crate::app::App,
    input: &crate::input::TextInput,
    cursor: usize,
    theme: &Theme,
) {
    let items = app.palette_matches(input.value());
    let max_rows = items.len().clamp(1, 10) as u16;
    let box_area = centered(area, 64, max_rows + 5);
    frame.render_widget(Clear, box_area);
    app.hits.push((box_area, crate::app::Hit::ModalFrame));

    let block = Block::default()
        .borders(ratatui::widgets::Borders::ALL)
        .border_set(theme.border_set())
        .border_style(theme.border_active())
        .title(Span::styled(
            format!(" {} ", crate::i18n::t("palette.title")),
            theme.accent_bold(),
        ));
    let inner = block.inner(box_area);
    frame.render_widget(block, box_area);
    if inner.height < 2 {
        return;
    }

    let query_line = Line::from(vec![
        Span::styled("> ", theme.accent_bold()),
        Span::styled(input.value().to_string(), theme.text()),
    ]);
    frame.render_widget(Paragraph::new(query_line), Rect { height: 1, ..inner });

    let list_y = inner.y + 2;
    if items.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                crate::i18n::t("palette.empty"),
                theme.dim(),
            ))),
            Rect {
                x: inner.x,
                y: list_y,
                width: inner.width,
                height: 1,
            },
        );
        return;
    }

    let visible_rows = usize::from(inner.height.saturating_sub(2));
    let offset = cursor.saturating_sub(visible_rows.saturating_sub(1));
    for (vis, (idx, (_, label))) in items
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible_rows)
        .enumerate()
    {
        let y = list_y + vis as u16;
        let selected = idx == cursor;
        let marker = if selected { theme.cursor_symbol() } else { " " };
        let style = if selected {
            theme.selection()
        } else {
            theme.text()
        };
        let row_rect = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!(
                    "{marker} {}",
                    ellipsize(label, usize::from(inner.width.saturating_sub(2)))
                ),
                style,
            ))),
            row_rect,
        );
        app.hits.push((row_rect, crate::app::Hit::PaletteItem(idx)));
    }
}

fn draw_endpoint_picker(
    frame: &mut Frame,
    area: Rect,
    app: &mut crate::app::App,
    cursor: usize,
    theme: &Theme,
) {
    let mut labels = Vec::new();
    let local_active = app.settings.active_endpoint.is_none();
    labels.push((
        format!(
            "{} ({}:{})",
            crate::i18n::t("endpoint.local"),
            app.settings.api_host,
            app.settings.api_port
        ),
        local_active,
    ));
    for ep in &app.settings.endpoints {
        let active = app.settings.active_endpoint.as_deref() == Some(ep.name.as_str());
        labels.push((format!("{} ({})", ep.name, ep.api_address), active));
    }
    labels.push((
        format!("+ {}", crate::i18n::t("endpoint.add_prompt")),
        false,
    ));

    let box_area = centered(area, 62, (labels.len() as u16).min(10) + 4);
    frame.render_widget(Clear, box_area);
    app.hits.push((box_area, crate::app::Hit::ModalFrame));

    let block = Block::default()
        .borders(ratatui::widgets::Borders::ALL)
        .border_set(theme.border_set())
        .border_style(theme.border_active())
        .title(Span::styled(
            format!(" {} ", crate::i18n::t("endpoint.title")),
            theme.accent_bold(),
        ));
    let inner = block.inner(box_area);
    frame.render_widget(block, box_area);

    for (idx, (label, active)) in labels.iter().enumerate().take(usize::from(inner.height)) {
        let selected = idx == cursor;
        let marker = if selected { theme.cursor_symbol() } else { " " };
        let mark = if *active {
            format!(" {}", theme.current_marker())
        } else {
            String::new()
        };
        let style = if selected {
            theme.selection()
        } else {
            theme.text()
        };
        let row_rect = Rect {
            x: inner.x,
            y: inner.y + idx as u16,
            width: inner.width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!(
                    "{marker} {}{mark}",
                    ellipsize(label, usize::from(inner.width.saturating_sub(5)))
                ),
                style,
            ))),
            row_rect,
        );
        app.hits
            .push((row_rect, crate::app::Hit::EndpointOption(idx)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{ConfirmAction, ConfirmDialog, InputDialog, InputPurpose};
    use crate::input::TextInput;
    use crate::settings::{SettingField, Settings};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn app() -> crate::app::App {
        crate::app::App::new(Settings::default(), Vec::new(), None, true, false)
    }

    fn render(app: &mut crate::app::App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| crate::ui::draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        crate::ui::screen_lines(&buffer).join("\n")
    }

    #[test]
    fn input_dialog_shows_prompt_and_value() {
        let mut app = app();
        app.overlay = Some(Overlay::Input(InputDialog {
            title: "Add subscription".into(),
            hint: "URL of a Clash/mihomo subscription".into(),
            input: TextInput::new("https://example.com/sub"),
            purpose: InputPurpose::AddSubscription,
            secret: false,
        }));
        let screen = render(&mut app, 80, 20);
        assert!(screen.contains("Add subscription"), "{screen}");
        assert!(screen.contains("https://example.com/sub"), "{screen}");
        assert!(screen.contains("Enter"), "{screen}");
    }

    #[test]
    fn long_input_scrolls_and_keeps_the_cursor_visible() {
        let mut app = app();
        app.overlay = Some(Overlay::Input(InputDialog {
            title: "Edit".into(),
            hint: "long".into(),
            input: TextInput::new("x".repeat(200)),
            purpose: InputPurpose::AddSubscription,
            secret: false,
        }));
        let screen = render(&mut app, 80, 20);
        assert!(screen.contains('…'), "{screen}");
        // The tail of the value stays visible so typing remains readable.
        assert!(screen.contains("xxxx"), "{screen}");
    }

    #[test]
    fn input_viewport_follows_home_middle_and_end_in_terminal_cells() {
        let value = format!("prefix-{}-suffix", "界".repeat(40));
        let size = value.chars().count();
        let (tail, tail_cursor) = input_window(&value, size, 30);
        assert!(tail.starts_with('…') && tail.ends_with("-suffix"), "{tail}");
        assert_eq!(tail_cursor, width(&tail));
        assert!(tail_cursor < 30);

        let (head, head_cursor) = input_window(&value, 0, 30);
        assert!(head.starts_with("prefix-"), "{head}");
        assert!(head.ends_with('…'), "{head}");
        assert_eq!(head_cursor, 0);

        let (middle, middle_cursor) = input_window(&value, size / 2, 30);
        assert!(middle.starts_with('…') && middle.ends_with('…'), "{middle}");
        assert!(middle.contains('界'), "{middle}");
        assert!(width(&middle) <= 30);
        assert!(middle_cursor < 30);
    }

    #[test]
    fn moving_dialog_cursor_reveals_the_beginning_and_the_middle() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let mut app = app();
        app.overlay = Some(Overlay::Input(InputDialog {
            title: "Edit".into(),
            hint: "long".into(),
            input: TextInput::new(format!("START{}END", "界".repeat(100))),
            purpose: InputPurpose::AddSubscription,
            secret: false,
        }));
        let end = render(&mut app, 60, 20);
        assert!(end.contains("END"), "{end}");
        app.update(crate::protocol::Event::Key(KeyEvent::new(
            KeyCode::Home,
            KeyModifiers::NONE,
        )));
        let home = render(&mut app, 60, 20);
        assert!(home.contains("START"), "{home}");
        assert!(!home.contains("END"), "{home}");
        for _ in 0..50 {
            app.update(crate::protocol::Event::Key(KeyEvent::new(
                KeyCode::Right,
                KeyModifiers::NONE,
            )));
        }
        let middle = render(&mut app, 60, 20);
        assert!(
            !middle.contains("START") && !middle.contains("END"),
            "{middle}"
        );
    }

    #[test]
    fn secret_input_is_masked() {
        let mut app = app();
        app.overlay = Some(Overlay::Input(InputDialog {
            title: "Edit api secret".into(),
            hint: "token".into(),
            input: TextInput::new("topsecret"),
            purpose: InputPurpose::EditSetting(SettingField::Secret),
            secret: true,
        }));
        let screen = render(&mut app, 80, 20);
        assert!(screen.contains("•••••••••"), "{screen}");
        assert!(!screen.contains("topsecret"));
    }

    #[test]
    fn confirm_dialog_shows_action() {
        let mut app = app();
        app.overlay = Some(Overlay::Confirm(ConfirmDialog {
            title: "Delete profile".into(),
            body: "Delete \"sub\"?".into(),
            confirm_label: "delete".into(),
            action: ConfirmAction::DeleteProfile("u".into()),
        }));
        let screen = render(&mut app, 80, 20);
        assert!(screen.contains("Delete \"sub\"?"), "{screen}");
        assert!(screen.contains("[ Enter delete ]"), "{screen}");
    }

    #[test]
    fn mode_picker_marks_the_active_mode() {
        let mut app = app();
        app.overlay = Some(Overlay::ModePicker { cursor: 1 });
        let screen = render(&mut app, 80, 20);
        assert!(screen.contains("(active)"), "{screen}");
        assert!(screen.contains("global"), "{screen}");
    }

    #[test]
    fn help_lists_every_section() {
        let mut app = app();
        app.overlay = Some(Overlay::Help { scroll: 0 });
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("Global"), "{screen}");
        assert!(screen.contains("Proxies"));
    }

    /// The details panel of `dns override`, opened with the cursor on `row`.
    fn panel_app(row: usize) -> crate::app::App {
        let mut app = app();
        app.overlay = Some(Overlay::Panel(crate::app::PanelDialog {
            owner: SettingField::DnsOverride,
            rows: SettingField::DnsOverride.panel(),
            cursor: row,
            editing: None,
            choosing: None,
        }));
        app
    }

    #[test]
    fn panel_labels_are_readable_not_greyed_out() {
        // A label names the row: it must not be the dimmest thing in the form.
        // Drawn with an explicit theme so the assertion does not depend on the
        // terminal the test happens to run in.
        let theme = crate::ui::theme::Theme::new(true, true);
        let mut app = panel_app(0);
        let Some(Overlay::Panel(dialog)) = app.overlay.clone() else {
            panic!("the panel is open");
        };
        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_panel(frame, frame.area(), &mut app, &dialog, &theme))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let screen = crate::ui::screen_lines(&buffer).join("\n");
        assert!(screen.contains("enabled"), "{screen}");
        let accent = theme.accent().fg;
        let dim = theme.dim().fg;
        assert_ne!(accent, dim, "the two roles must differ");
        let accented = buffer
            .content()
            .iter()
            .filter(|cell| Some(cell.fg) == accent)
            .count();
        assert!(
            accented > 30,
            "the row labels carry the accent, not the grey:\n{screen}"
        );
    }

    #[test]
    fn the_selected_panel_row_shows_its_cursor_and_what_enter_does() {
        let mut app = panel_app(1); // `mode`, a choice
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("› mode"), "{screen}");
        assert!(
            screen.contains("‹ ›"),
            "a choice row advertises its list: {screen}"
        );
        assert!(screen.contains("Enter pick"), "{screen}");

        // A text row says "edit" instead, so the key is predictable.
        app = panel_app(2);
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("Enter edit"), "{screen}");

        app = panel_app(0);
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("Enter toggle"), "{screen}");
    }

    #[test]
    fn the_open_option_list_has_a_visible_cursor() {
        // The list used to mark its cursor with nothing but a bold weight.
        let mut app = panel_app(1);
        if let Some(Overlay::Panel(dialog)) = app.overlay.as_mut() {
            dialog.choosing = Some(1);
        }
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("› redir-host"), "{screen}");
        assert!(
            screen.contains("  fake-ip"),
            "the unselected row keeps the column:\n{screen}"
        );
    }

    #[test]
    fn editing_a_panel_row_puts_the_terminal_cursor_in_the_value() {
        let mut app = panel_app(2); // nameserver
        if let Some(Overlay::Panel(dialog)) = app.overlay.as_mut() {
            dialog.editing = Some(TextInput::new("https://1.1.1.1/dns-query"));
        }
        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut app))
            .unwrap();
        let backend = terminal.backend();
        assert!(backend.cursor_visible(), "the caret must be visible");
        let position = backend.cursor_position();
        assert!(
            position.y > 0 && position.y < 30,
            "the caret sits on the row being edited: {position:?}"
        );
        let line = crate::ui::screen_lines(backend.buffer());
        let row = &line[position.y as usize];
        assert!(
            row.contains("dns-query"),
            "the caret is next to the value it edits: {row}"
        );
    }

    #[test]
    fn long_prose_wraps_between_words() {
        // The `i` explanations are sentences; breaking them mid-word makes the
        // popup much harder to read than a slightly ragged right edge.
        let body = "Create a TUN device so traffic that ignores the proxy settings is captured";
        let rows = info_rows(body, 30);
        assert!(rows.len() > 1, "{rows:?}");
        for row in &rows {
            assert!(width(row) <= 30, "{row:?}");
        }
        assert!(
            rows.iter()
                .any(|row| row.ends_with("captured") || row.ends_with("proxy")),
            "breaks land on word boundaries: {rows:?}"
        );
        // A line that fits is left alone, which is what keeps YAML readable.
        assert_eq!(info_rows("proxies: []", 30), vec!["proxies: []"]);
    }

    #[test]
    fn info_panel_shows_the_body() {
        let mut app = app();
        app.overlay = Some(Overlay::Info {
            title: "Connection".into(),
            body: "target example.com:443\nnode hk".into(),
            scroll: 0,
        });
        let screen = render(&mut app, 90, 24);
        assert!(screen.contains("example.com:443"), "{screen}");
    }

    #[test]
    fn overlays_are_cleared_before_rendering() {
        // Text underneath must not shine through the dialog: clearing the popup
        // rectangle removes the log cells it covers.
        let mut app = app();
        for _ in 0..6 {
            app.update(crate::protocol::Event::Log(crate::model::LogLine::app(
                crate::model::LogLevel::Info,
                "XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX",
            )));
        }
        app.tab = crate::protocol::Tab::Logs;
        let without = render(&mut app, 80, 20);
        app.overlay = Some(Overlay::Confirm(ConfirmDialog {
            title: "Confirm".into(),
            body: "short".into(),
            confirm_label: "ok".into(),
            action: ConfirmAction::CloseAllConnections,
        }));
        let with = render(&mut app, 80, 20);
        assert!(with.contains("Confirm"), "{with}");
        assert!(
            with.matches("XXXX").count() < without.matches("XXXX").count(),
            "the dialog must cover the lines underneath:\n{with}"
        );
    }
}
