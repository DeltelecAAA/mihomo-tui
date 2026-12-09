//! The settings tab: one column of cards on a scrolling page.
//!
//! `h`/`l` pick a card, `j`/`k` walk its rows, `Enter` acts on the row: a
//! toggle flips in place, a choice opens its list under the row, a grouped
//! setting (DNS, TUN, proxy, ports) opens a details popup, text opens the input
//! dialog, and an action row runs a command. The card itself only displays
//! state, so a stray `j` never changes anything.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::app::App;
use crate::settings::SettingCard;
use crate::ui::text::{self, ellipsize_left, pad};
use crate::ui::theme::Theme;

/// Width of the label column inside a card.
const LABEL: usize = 22;
/// Rows between two cards.
const GAP: u16 = 1;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if area.height < 3 || area.width < 20 {
        return;
    }
    let page = build_page(app, area.width, theme);

    // Keep the selected row visible; cards are tall, the viewport is not.
    // Keep the selected card's title and the cursor row in view together.
    let card = page.rects[app.settings_tab.card.index()];
    let anchor = card.y;
    let height = app.settings_tab.item as u16 + 2;
    let max_scroll = page.height.saturating_sub(area.height);
    app.settings_tab.scroll =
        follow(app.settings_tab.scroll, anchor, height, area.height).min(max_scroll);

    // An open option list hangs below its row. Scroll the page a little further
    // so the list fits there instead of being flipped above the row, where it
    // covers the card border and reads as a broken frame.
    if app.settings_tab.choosing.is_some()
        && let Some(field) = app.settings_tab.field()
    {
        let rows = field.option_labels().len() as u16 + 2;
        let below = card.y + 1 + app.settings_tab.item as u16 + rows;
        let needed = below.saturating_sub(area.height);
        app.settings_tab.scroll = app.settings_tab.scroll.max(needed).min(max_scroll);
    }

    let scroll = app.settings_tab.scroll;
    let target = frame.buffer_mut();
    for row in 0..area.height {
        let source = row + scroll;
        if source >= page.height {
            break;
        }
        for x in 0..area.width {
            target[(area.x + x, area.y + row)] = page.buffer[(x, source)].clone();
        }
    }

    // Cards and rows react to the mouse. The rects come from the same page
    // geometry the blit above used, shifted by the same scroll value.
    reghits(app, area, &page, scroll);

    if let Some(cursor) = app.settings_tab.choosing {
        draw_choice(frame, area, &page, app, theme, cursor, scroll);
    }

    // Say where the page continues.
    if page.height > area.height {
        if scroll > 0 {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled("↑", theme.dim()))),
                Rect {
                    x: area.right().saturating_sub(1),
                    width: 1,
                    height: 1,
                    ..area
                },
            );
        }
        if scroll.saturating_add(area.height) < page.height {
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled("↓", theme.dim()))),
                Rect {
                    x: area.right().saturating_sub(1),
                    y: area.bottom().saturating_sub(1),
                    width: 1,
                    height: 1,
                },
            );
        }
    }
}

/// Register a hit per card title and per card row, in screen coordinates.
fn reghits(app: &mut App, area: Rect, page: &Page, scroll: u16) {
    let to_screen = |page_row: u16| -> Option<u16> {
        let screen = i32::from(area.y) + i32::from(page_row) - i32::from(scroll);
        (screen >= i32::from(area.y) && screen < i32::from(area.bottom()))
            .then(|| u16::try_from(screen).unwrap_or(0))
    };
    for (index, card) in crate::settings::SettingCard::ALL.iter().enumerate() {
        let rect = page.rects[index];
        let row = Rect {
            x: area.x,
            width: area.width,
            height: 1,
            y: 0,
        };
        if let Some(y) = to_screen(rect.y) {
            app.hits
                .push((Rect { y, ..row }, crate::app::Hit::SettingCard(*card)));
        }
        for item in 0..card.fields().len() {
            let page_row = rect.y + 1 + u16::try_from(item).unwrap_or(0);
            if let Some(y) = to_screen(page_row) {
                app.hits
                    .push((Rect { y, ..row }, crate::app::Hit::SettingRow(*card, item)));
            }
        }
    }
}

/// The option list of a `Choice` row, anchored under the row.
fn draw_choice(
    frame: &mut Frame,
    viewport: Rect,
    page: &Page,
    app: &mut App,
    theme: &Theme,
    cursor: usize,
    scroll: u16,
) {
    let Some(field) = app.settings_tab.field() else {
        return;
    };
    let labels = field.option_labels();
    let options: Vec<&str> = labels;
    let options = options.as_slice();
    if options.is_empty() {
        return;
    }
    let card = page.rects[app.settings_tab.card.index()];
    let row = card.y + 1 + app.settings_tab.item as u16;
    let Some(screen_row) = row.checked_sub(scroll).map(|row| viewport.y + row) else {
        return;
    };
    if screen_row < viewport.y || screen_row >= viewport.bottom() {
        return;
    }
    let height = options.len() as u16 + 2;
    let width = crate::ui::option_list_width(options, theme);
    // Under the row when it fits, above it otherwise; then pulled fully inside
    // the viewport so the border that explains the list is never cut off.
    let mut y = screen_row + 1;
    if y.saturating_add(height) > viewport.bottom() {
        y = screen_row.saturating_sub(height);
    }
    let rect = crate::ui::fit_inside(
        Rect {
            x: viewport.x + 4,
            y,
            width,
            height,
        },
        viewport,
    );
    crate::ui::option_list(frame, rect, field.label(), options, cursor, theme);
    let inner = Rect {
        x: rect.x.saturating_add(1),
        y: rect.y.saturating_add(1),
        width: rect.width.saturating_sub(2),
        height: rect.height.saturating_sub(2),
    };
    crate::ui::register_rows(
        &mut app.hits,
        inner,
        0,
        options.len(),
        crate::app::Hit::ChoiceOption,
    );
}

struct Page {
    buffer: Buffer,
    height: u16,
    rects: [Rect; 4],
}

fn build_page(app: &App, width: u16, theme: &Theme) -> Page {
    let mut y = 0u16;
    let mut rects = [Rect::new(0, 0, width, 3); 4];
    for (index, card) in SettingCard::ALL.iter().enumerate() {
        let height = card.fields().len() as u16 + 2;
        rects[index] = Rect {
            x: 0,
            y,
            width,
            height,
        };
        y = y.saturating_add(height + GAP);
    }
    let height = y.saturating_sub(GAP).max(3);

    let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
    for (index, card) in SettingCard::ALL.iter().enumerate() {
        draw_card(&mut buffer, rects[index], *card, app, theme);
    }
    Page {
        buffer,
        height,
        rects,
    }
}

fn draw_card(buffer: &mut Buffer, area: Rect, card: SettingCard, app: &App, theme: &Theme) {
    let selected = app.settings_tab.card == card;
    // Colour carries the focus where colour exists; the title weight carries it
    // everywhere. On a monochrome terminal both borders are plain, so without
    // this the four cards would be indistinguishable.
    let border = if selected {
        theme.border_active()
    } else {
        theme.border()
    };
    let title_style = if selected {
        theme.accent_bold()
    } else {
        theme.dim()
    };
    let block = crate::ui::block(theme, false)
        .border_style(border)
        .title(Line::from(Span::styled(
            format!(" {} ", card.title()),
            title_style,
        )));
    let inner = block.inner(area);
    block.render(area, buffer);
    if inner.height == 0 {
        return;
    }

    // Cursor column, name, value, and the `>` that says "there is more". The
    // marker follows the value it belongs to instead of being pinned to the
    // card's right edge, where it read as a stray glyph (and collided with the
    // `↑`/`↓` page cues drawn on the border).
    let cursor = text::width(theme.cursor_symbol());
    let arrow = text::width(theme.details_symbol());
    // The help column is reserved on every row so the marker is a column rather
    // than a glyph that jumps around with the value's length.
    let help = 2;
    let row_width = usize::from(inner.width).saturating_sub(cursor + arrow + 1 + help);
    let label_width = LABEL.min(row_width.saturating_sub(1));
    let value_width = row_width.saturating_sub(label_width + 1);
    let lines: Vec<Line> = card
        .fields()
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let marked = selected && app.settings_tab.item == index;
            let detail = matches!(field.panel(), crate::settings::PanelRows::Detail(_));
            // `> ` needs two cells, so the value gives them up rather than
            // pushing the row past the card's inner edge.
            let room = if detail {
                value_width.saturating_sub(arrow + 1)
            } else {
                value_width
            };
            let value = ellipsize_left(&field.value(&app.settings), room);
            let mut spans = vec![
                Span::styled(
                    if marked {
                        theme.cursor_symbol().to_string()
                    } else {
                        " ".repeat(cursor)
                    },
                    theme.accent(),
                ),
                // The name is the anchor, so it carries the accent colour.
                Span::styled(pad(field.label(), label_width), theme.accent()),
                Span::raw(" "),
                Span::styled(value.clone(), theme.text()),
            ];
            let mut used = cursor + label_width + 1 + text::width(&value);
            // Only rows with a second level advertise it.
            if detail {
                spans.push(Span::raw(" "));
                spans.push(Span::styled(
                    theme.details_symbol().to_string(),
                    theme.accent(),
                ));
                used += 1 + arrow;
            }
            // The help column is reserved on every row so the marker never
            // shifts the value, but it only appears on the row that has the
            // cursor: nearly every row carries an explanation, and a column of
            // `?` glyphs would mark nothing.
            let pad_to = usize::from(inner.width).saturating_sub(help);
            if used < pad_to {
                spans.push(Span::raw(" ".repeat(pad_to - used)));
            }
            spans.push(Span::styled(
                if marked && field.explain().is_some() {
                    " ?"
                } else {
                    "  "
                },
                theme.dim(),
            ));
            if marked {
                // Nothing on a settings row carries a semantic colour, so the
                // whole row can take the accent: marker, label, value and the
                // `>` together read as one bar. Weight alone was invisible.
                spans = spans
                    .into_iter()
                    .map(|span| span.patch_style(theme.selection()))
                    .collect();
            }
            Line::from(spans)
        })
        .collect();
    Paragraph::new(lines).render(inner, buffer);
}

/// Keep `anchor..anchor+height` inside a viewport of `viewport` rows, moving the
/// scroll as little as possible while leaving [`SCROLL_MARGIN`] rows of context
/// on the side the cursor is heading towards.
///
/// The caller clamps the result to the end of the page, which is what makes the
/// bottom margin collapse when the last card is reached: there is nothing more
/// to read there, so the page should stop rather than scroll into blank rows.
pub fn follow(scroll: u16, anchor: u16, height: u16, viewport: u16) -> u16 {
    if viewport == 0 {
        return scroll;
    }
    if height >= viewport {
        return anchor;
    }
    // Scale the margin down on a short viewport so the target block is never
    // crowded out by the context around it.
    let margin = (crate::app::SCROLL_MARGIN as u16).min(viewport.saturating_sub(height) / 2);
    let top = anchor.saturating_sub(margin);
    let bottom = anchor.saturating_add(height).saturating_add(margin);
    if top < scroll {
        return top;
    }
    if bottom > scroll.saturating_add(viewport) {
        return bottom.saturating_sub(viewport);
    }
    scroll
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SettingField, Settings};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Modifier;

    fn app() -> App {
        let mut app = App::new(Settings::default(), Vec::new(), None, true, false);
        app.tab = crate::protocol::Tab::Settings;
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
    fn every_card_and_field_is_reachable() {
        let mut app = app();
        for width in [60u16, 100] {
            let mut seen_fields = 0;
            for card in SettingCard::ALL {
                app.settings_tab.card = card;
                for item in 0..card.fields().len() {
                    app.settings_tab.item = item;
                    let screen = render(&mut app, width, 20);
                    let field = card.fields()[item];
                    assert!(
                        screen.contains(field.label()),
                        "{width} cols: {} missing from\n{screen}",
                        field.label()
                    );
                    seen_fields += 1;
                }
            }
            assert_eq!(seen_fields, 31, "every setting belongs to a card");
        }
    }

    #[test]
    fn the_selected_card_is_marked_by_its_border_and_title() {
        let mut app = app();
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                super::draw(frame, area, &mut app, &Theme::new(true, true));
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        // The first card is selected: accented border and accented bold title,
        // while the other cards recede.
        assert_eq!(buffer[(0, 0)].symbol(), "┌");
        assert_eq!(buffer[(0, 0)].fg, ratatui::style::Color::Cyan);
        assert_eq!(buffer[(2, 0)].fg, ratatui::style::Color::Cyan);
        assert!(buffer[(2, 0)].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn the_focused_card_stays_findable_without_colour() {
        // `NO_COLOR` and `--no-color` leave both borders identical, so the
        // title weight is the only thing that says which card has the cursor.
        let mut app = app();
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                super::draw(frame, area, &mut app, &Theme::new(false, true));
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let lines = crate::ui::screen_lines(buffer);
        let find = |title: &str| {
            let y = lines
                .iter()
                .position(|line| line.contains(title))
                .unwrap_or_else(|| panic!("{title} is not on screen:\n{}", lines.join("\n")));
            let x = lines[y].find(title).unwrap() as u16;
            buffer[(x, y as u16)].clone()
        };
        let focused = find("System");
        let other = find("Kernel");
        assert!(focused.modifier.contains(Modifier::BOLD), "{focused:?}");
        assert!(other.modifier.contains(Modifier::DIM), "{other:?}");
        assert!(!other.modifier.contains(Modifier::BOLD), "{other:?}");
        assert_eq!(focused.fg, ratatui::style::Color::Reset);
        assert_eq!(other.fg, ratatui::style::Color::Reset);
    }

    #[test]
    fn the_help_marker_follows_the_cursor_and_its_explanation() {
        let mut app = app();
        app.settings_tab.card = SettingCard::Kernel;
        let find = |app: &mut App, label: &str| -> String {
            let screen = render(app, 100, 24);
            screen
                .lines()
                .find(|line| line.contains(label))
                .unwrap_or_else(|| panic!("{label} is not visible:\n{screen}"))
                .to_string()
        };
        // `core path` is the first row, so the cursor starts on it.
        let first = find(&mut app, "core path");
        assert_eq!(
            first.matches('?').count(),
            1,
            "the row under the cursor advertises its explanation: {first}"
        );
        // Nothing else carries a marker: a column of `?` would mark nothing.
        let screen = render(&mut app, 100, 24);
        let marked = screen.lines().filter(|line| line.contains('?')).count();
        assert_eq!(marked, 1, "{screen}");

        // The last row of `Advanced` is `version`, which has no explanation.
        app.settings_tab.card = SettingCard::Advanced;
        app.settings_tab.item = SettingCard::Advanced.fields().len() - 1;
        let version = find(&mut app, "version");
        assert!(!version.contains('?'), "{version}");
    }

    #[test]
    fn only_rows_with_a_second_level_show_the_arrow() {
        let mut app = app();
        app.settings_tab.card = SettingCard::Kernel;
        let screen = render(&mut app, 100, 24);
        let grouped = screen
            .lines()
            .find(|line| line.contains("mixed port"))
            .expect("the row is visible");
        assert!(grouped.contains('>'), "{grouped}");
        // `ipv6` is a plain switch: it is adjusted in place, no arrow.
        let plain = screen
            .lines()
            .find(|line| line.contains("ipv6"))
            .expect("the row is visible");
        assert!(!plain.contains('>'), "{plain}");
    }

    #[test]
    fn the_language_row_offers_language_names_not_the_confirm_label() {
        // The option list used to fall through to `hint.confirm`, so every
        // language was listed as the same word.
        let mut app = app();
        app.settings_tab.card = SettingCard::App;
        app.settings_tab.item = 0;
        let commands = app.update(crate::protocol::Event::Key(
            ratatui::crossterm::event::KeyEvent::new(
                ratatui::crossterm::event::KeyCode::Enter,
                ratatui::crossterm::event::KeyModifiers::NONE,
            ),
        ));
        assert!(commands.is_empty());
        let screen = render(&mut app, 100, 26);
        for name in ["English", "简体中文", "日本語"] {
            assert!(screen.contains(name), "{name} is missing:\n{screen}");
        }
        assert!(
            !screen.contains(crate::i18n::t("hint.confirm")),
            "the options are not the confirm label:\n{screen}"
        );
    }

    #[test]
    fn the_page_scrolls_to_keep_the_cursor_visible() {
        let mut app = app();
        app.settings_tab.card = *SettingCard::ALL.last().unwrap();
        let screen = render(&mut app, 60, 16);
        assert!(screen.contains("Advanced"), "{screen}");
        assert!(app.settings_tab.scroll > 0, "the page must have scrolled");

        app.settings_tab.card = SettingCard::System;
        let screen = render(&mut app, 60, 16);
        assert!(screen.contains("System"), "{screen}");
        assert_eq!(app.settings_tab.scroll, 0);
    }

    #[test]
    fn a_marked_row_keeps_its_label_and_value() {
        let mut app = app();
        app.settings_tab.card = SettingCard::Kernel;
        app.settings_tab.item = SettingCard::Kernel
            .fields()
            .iter()
            .position(|field| *field == SettingField::MixedPort)
            .unwrap();
        let screen = render(&mut app, 60, 16);
        let line = screen
            .lines()
            .find(|line| line.contains("mixed port"))
            .expect("the row is visible");
        assert!(line.contains("7890"), "{line}");
    }

    #[test]
    fn secret_is_masked() {
        let mut app = app();
        app.settings.secret = "abcdef123456".into();
        app.settings_tab.card = SettingCard::Kernel;
        app.settings_tab.item = SettingCard::Kernel
            .fields()
            .iter()
            .position(|field| *field == SettingField::Secret)
            .unwrap();
        let screen = render(&mut app, 100, 24);
        assert!(screen.contains("abc••••••"), "{screen}");
        assert!(!screen.contains("abcdef123456"));
    }

    #[test]
    fn following_keeps_four_rows_of_context() {
        // 10-row viewport, 1-row target: the margin is the full four rows.
        assert_eq!(follow(0, 12, 1, 10), 7, "four rows of context below");
        assert_eq!(follow(7, 12, 1, 10), 7, "already satisfied, no movement");
        assert_eq!(follow(7, 2, 1, 10), 0, "four rows of context above");
        // A target taller than the viewport pins its top.
        assert_eq!(follow(5, 8, 12, 10), 8);
        // A block that fits with room to spare leaves the page alone.
        assert_eq!(follow(0, 0, 3, 10), 0);
        // A short viewport shrinks the margin instead of crowding out the target.
        assert_eq!(follow(0, 5, 1, 6), 2);
        // No room for a margin on a 4-row viewport: the block is just kept in view.
        assert_eq!(follow(0, 5, 3, 4), 4);
    }

    #[test]
    fn the_marker_sits_next_to_the_value() {
        // The `>` used to be pinned to the card's right edge, far from the row it
        // belonged to. It now follows the value with a single space, and still
        // fits at the 60-column floor.
        for width in [100u16, 70, 60] {
            let mut app = app();
            app.settings_tab.card = SettingCard::Kernel;
            let screen = render(&mut app, width, 24);
            let line = screen
                .lines()
                .find(|line| line.contains("mixed port"))
                .unwrap_or_else(|| panic!("{width} cols: the row is not visible\n{screen}"));
            let value_end = line.find("7890").expect("the port is shown") + 4;
            let marker = line
                .find('>')
                .unwrap_or_else(|| panic!("{width} cols: no marker in {line}"));
            assert_eq!(
                marker,
                value_end + 1,
                "{width} cols: one space between value and marker: {line}"
            );
        }
    }

    #[test]
    fn tiny_area_does_not_panic() {
        let mut app = app();
        let _ = render(&mut app, 60, 5);
        let _ = render(&mut app, 10, 3);
    }
}
