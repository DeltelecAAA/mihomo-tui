//! The bottom line: contextual key hints remain visible during notifications.

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::App;
use crate::protocol::Tab;
use crate::ui::hints::footer_hints;
use crate::ui::text;
use crate::ui::theme::Theme;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let hints = footer_hints(app);
    let mut spans: Vec<Span> = Vec::new();
    let mut used = 0usize;
    let total_width = usize::from(area.width);

    // The usage figures are data, not chrome: reserve their room first so a long
    // hint line gives way instead of pushing the numbers off the bar.
    let traffic = (app.tab != Tab::Home && total_width >= 90)
        .then_some(app.selected_traffic)
        .flatten()
        .filter(|traffic| traffic.total > 0)
        .map(|traffic| {
            let mut label = text::traffic_label(traffic.used(), traffic.total);
            if let Some(percent) = traffic.percent() {
                label.push_str(&format!(" {percent}%"));
            }
            if traffic.expired() {
                label.push_str(" expired");
            }
            (label, traffic.expired())
        });
    let traffic_width = traffic
        .as_ref()
        .map_or(0, |(label, _)| text::width(label) + 3);

    // Keep room for the last two hints (help + quit) at any width.
    let tail_len = hints.len().saturating_sub(2);
    let tail: Vec<String> = hints[tail_len..]
        .iter()
        .map(|hint| format!("{} {}", hint.keys, crate::i18n::t(hint.label)))
        .collect();
    let tail_width: usize = tail.iter().map(|text| text::width(text)).sum::<usize>()
        + 3 * tail.len().saturating_sub(1)
        + 3;
    let budget = total_width
        .saturating_sub(tail_width)
        .saturating_sub(traffic_width);

    for hint in &hints[..tail_len] {
        let piece = format!("{} {}", hint.keys, crate::i18n::t(hint.label));
        let width = text::width(&piece);
        if used + width + 3 > budget {
            break;
        }
        if !spans.is_empty() {
            spans.push(Span::styled("   ", theme.dim()));
            used += 3;
        }
        let chip_x = area.x + used as u16;
        spans.push(Span::styled(hint.keys.to_string(), theme.hint_key()));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            crate::i18n::t(hint.label).to_string(),
            theme.text(),
        ));
        app.hits.push((
            Rect {
                x: chip_x,
                y: area.y,
                width: (width as u16).min(area.width.saturating_sub(used as u16)),
                height: 1,
            },
            crate::app::Hit::FooterHint(hint.keys),
        ));
        used += width;
    }
    for hint in &hints[tail_len..] {
        if !spans.is_empty() {
            spans.push(Span::styled("   ", theme.dim()));
            used += 3;
        }
        let chip_x = area.x + used as u16;
        let piece = format!("{} {}", hint.keys, crate::i18n::t(hint.label));
        let width = text::width(&piece);
        spans.push(Span::styled(hint.keys.to_string(), theme.hint_key()));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            crate::i18n::t(hint.label).to_string(),
            theme.text(),
        ));
        app.hits.push((
            Rect {
                x: chip_x,
                y: area.y,
                width: (width as u16).min(area.width.saturating_sub(used as u16)),
                height: 1,
            },
            crate::app::Hit::FooterHint(hint.keys),
        ));
        used += width;
    }
    frame.render_widget(Paragraph::new(Line::from(spans.clone())), area);
    let hint_width = Line::from(spans).width();

    // Shown only outside Home, where it would repeat the full-size Subscription
    // card.
    if let Some((label, expired)) = traffic {
        let width = text::width(&label);
        if hint_width + width + 3 <= total_width {
            let rect = Rect {
                x: area.x + area.width.saturating_sub(width as u16 + 1),
                y: area.y,
                width: width as u16 + 1,
                height: 1,
            };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    label,
                    if expired { theme.error() } else { theme.dim() },
                )))
                .alignment(Alignment::Right),
                rect,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::model::Traffic;
    use crate::protocol::Tab;
    use crate::settings::Settings;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn render(app: &mut App, width: u16) -> String {
        let backend = TestBackend::new(width, 1);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                super::draw(frame, area, app, &Theme::new(false, true));
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        crate::ui::screen_lines(&buffer).join("")
    }

    fn app() -> App {
        let mut app = App::new(Settings::default(), Vec::new(), None, true, false);
        app.tab = crate::protocol::Tab::Proxies;
        app
    }

    #[test]
    fn hints_are_shown_for_the_active_tab() {
        let mut app = app();
        let line = render(&mut app, 120);
        assert!(line.contains("select"), "{line}");
        assert!(line.contains("help"));
        assert!(line.contains("quit"));
    }

    #[test]
    fn hints_change_with_the_tab() {
        let mut app = app();
        app.tab = Tab::Profiles;
        let line = render(&mut app, 120);
        assert!(line.contains("add"));
    }

    #[test]
    fn toast_keeps_hints_visible_in_the_footer() {
        let mut app = app();
        app.update(crate::protocol::Event::success("subscription updated"));
        let line = render(&mut app, 120);
        assert!(!line.contains("subscription updated"));
        assert!(line.contains("help") && line.contains("quit"));
    }

    #[test]
    fn the_filter_hint_survives_at_the_minimum_width() {
        // The search row hides itself while idle, so the footer is the only
        // place that advertises `/`. It must fit even in a 60-column split.
        for tab in [Tab::Proxies, Tab::Connections, Tab::Logs] {
            let mut app = app();
            app.tab = tab;
            for width in [60u16, 80, 120] {
                let line = render(&mut app, width);
                assert!(
                    line.contains("/ filter"),
                    "{tab:?} at {width} cols lost the search hint: {line}"
                );
            }
        }
    }

    #[test]
    fn narrow_footer_stays_inside_the_width() {
        let mut app = app();
        for width in [60u16, 80, 100, 140] {
            let line = render(&mut app, width);
            assert_eq!(line.chars().count(), usize::from(width));
            assert!(line.contains('?'));
            assert!(line.contains('q'));
        }
    }

    #[test]
    fn subscription_traffic_is_shown_on_the_right() {
        let mut app = app();
        app.selected_traffic = Some(Traffic {
            download: 12 * 1024 * 1024 * 1024,
            total: 100 * 1024 * 1024 * 1024,
            ..Traffic::default()
        });
        let line = render(&mut app, 120);
        assert!(line.contains("12.0 GB/100.0 GB"), "{line}");
        assert!(line.contains("12%"));
    }
}
