//! A non-modal notification card, anchored to the body's upper right on every
//! usable terminal size. The footer remains a stable place for keyboard hints.
//!
//! The entrance follows nvim-notify's default pair of stages: the card slides
//! in from the right edge while its colours fade up. A terminal has no alpha,
//! so "fade" is a short luminance ramp (see [`Theme::faded`]) rather than real
//! blending, and the two effects are driven by the clock, one step per frame.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use crate::app::{Motion, Toast};
use crate::protocol::ToastLevel;
use crate::ui::block;
use crate::ui::text;
use crate::ui::theme::Theme;

/// How far the card travels during its entrance and exit, in cells. Larger
/// than a couple of cells and the motion starts to read as a glitch on a
/// character grid; this is enough to read as "sliding in from the edge".
const SLIDE: f32 = 3.0;

pub fn draw(frame: &mut Frame, body: Rect, toast: &Toast, theme: &Theme) {
    let motion = if reduce_motion() {
        Motion::SETTLED
    } else {
        toast.motion(std::time::Instant::now())
    };
    draw_motion(frame, body, toast, theme, motion);
}

/// The popup at a chosen point in its animation, so frames are reproducible.
fn draw_motion(frame: &mut Frame, body: Rect, toast: &Toast, theme: &Theme, motion: Motion) {
    if body.width < 32 || body.height < 7 {
        return;
    }
    // The card is fully transparent on its last frame: stop drawing it rather
    // than leaving a grey ghost for the rest of the logic tick.
    if motion.leave >= 0.999 {
        return;
    }
    // Width scales down with the body, but the same card treatment applies at
    // the 60x16 minimum; no footer fallback or focus change is needed.
    let width = (body.width / 2).clamp(30, 42).min(body.width - 2);
    let inner_width = usize::from(width - 2);
    let mut lines = wrap_message(&toast.text, inner_width);
    let max_lines = usize::from(body.height.saturating_sub(3)).min(3);
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        let marker = if theme.unicode { "…" } else { "..." };
        let last = lines.last_mut().expect("the card has room for text");
        *last = format!(
            "{}{}",
            text::truncate(last, inner_width.saturating_sub(text::width(marker))),
            marker
        );
    }
    let height = u16::try_from(lines.len()).unwrap_or(3) + 2;
    let rect = Rect::new(
        body.right() - width - 1 + travel(motion),
        body.y + 1,
        width,
        height,
    );
    let (icon, label) = match toast.level {
        ToastLevel::Info => ("i", crate::i18n::t("toast.info")),
        ToastLevel::Success => (theme.check(), crate::i18n::t("toast.success")),
        ToastLevel::Warn => ("!", crate::i18n::t("toast.warn")),
        ToastLevel::Error => (theme.cross(), crate::i18n::t("toast.error")),
    };
    let alpha = motion.alpha();
    let severity = theme.faded(theme.toast(toast.level), alpha);
    let border = block(theme, false)
        .border_style(severity)
        .title(Line::from(Span::styled(
            format!(" {icon} {label} "),
            severity.add_modifier(Modifier::BOLD),
        )));
    let inner = border.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(border, rect);
    frame.render_widget(
        Paragraph::new(
            lines
                .into_iter()
                .map(|line| Line::from(Span::styled(line, theme.faded(theme.text(), alpha))))
                .collect::<Vec<_>>(),
        ),
        inner,
    );
}

/// Cells between the resting position and the current one. Entering, the card
/// starts off the right edge and lands with a fast-then-slow curve; leaving, it
/// slides back out the way it came.
fn travel(motion: Motion) -> u16 {
    let entering = 1.0 - ease_out(motion.enter);
    (SLIDE * (entering + motion.leave)).round() as u16
}

/// Cubic ease-out: the motion is quickest at the edge and settles gently.
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn reduce_motion() -> bool {
    std::env::var_os("MIHOMO_TUI_REDUCE_MOTION").is_some()
}

/// Wrap at display-cell boundaries, so CJK text and mixed-width symbols do not
/// leak past the card. Preserve deliberate line breaks from event messages.
fn wrap_message(message: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in message.replace('\r', "").split('\n') {
        let mut line = String::new();
        let mut used = 0;
        for ch in paragraph.chars() {
            let cells = text::width(&ch.to_string());
            if used + cells > width && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            if cells <= width {
                line.push(ch);
                used += cells;
            }
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::{Color, Style};
    use std::time::{Duration, Instant};

    fn toast() -> Toast {
        Toast {
            level: ToastLevel::Info,
            text: "toast text".into(),
            at: Instant::now() - Duration::from_secs(1),
        }
    }

    fn render(level: ToastLevel, color: bool, width: u16, height: u16) -> Buffer {
        let mut toast = toast();
        toast.level = level;
        render_toast(&toast, color, width, height)
    }

    fn render_toast(toast: &Toast, color: bool, width: u16, height: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                if color {
                    // A conspicuously coloured page makes missing interior or
                    // border padding immediately visible in the popup cells.
                    frame.render_widget(
                        Paragraph::new("underlying")
                            .style(Style::new().fg(Color::Green).bg(Color::Blue)),
                        area,
                    );
                }
                super::draw(frame, area, toast, &Theme::new(color, false));
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn colored_toast_uses_the_terminal_background_with_severity_borders() {
        let cases = [
            (ToastLevel::Info, "INFO", Color::Cyan),
            (ToastLevel::Success, "SUCCESS", Color::Green),
            (ToastLevel::Warn, "WARNING", Color::Yellow),
            (ToastLevel::Error, "ERROR", Color::Red),
        ];
        for (level, label, accent) in cases {
            let buffer = render(level, true, 60, 16);
            let screen = crate::ui::screen_lines(&buffer).join("\n");
            assert!(screen.contains(label), "{label}: {screen}");
            // Clear erases the coloured underlying page but never paints a
            // second, dark surface over the terminal's default background.
            for y in 1..=3 {
                for x in 29..=58 {
                    assert_eq!(buffer[(x, y)].bg, Color::Reset, "{label} ({x},{y})");
                }
            }
            assert_eq!(buffer[(29, 2)].fg, accent, "{label} border");
            assert_eq!(buffer[(33, 1)].fg, accent, "{label} title");
            assert_eq!(buffer[(30, 2)].fg, Color::Reset, "{label} text");
            assert_eq!(buffer[(57, 2)].fg, Color::Reset, "{label} padding");
            assert_eq!(buffer[(28, 2)].bg, Color::Blue, "{label} page edge");
        }
    }

    #[test]
    fn monochrome_toast_uses_severity_label_without_forcing_colours() {
        for (level, label) in [
            (ToastLevel::Info, "INFO"),
            (ToastLevel::Success, "SUCCESS"),
            (ToastLevel::Warn, "WARNING"),
            (ToastLevel::Error, "ERROR"),
        ] {
            let buffer = render(level, false, 60, 16);
            let screen = crate::ui::screen_lines(&buffer).join("\n");
            assert!(screen.contains(label), "{label}: {screen}");
            assert_eq!(buffer[(29, 2)].symbol(), "|", "{label} border");
            for y in 1..=3 {
                for x in 29..=58 {
                    assert_eq!(buffer[(x, y)].fg, Color::Reset, "{label} ({x},{y}) fg");
                    assert_eq!(buffer[(x, y)].bg, Color::Reset, "{label} ({x},{y}) bg");
                }
            }
        }
    }

    #[test]
    fn motion_runs_from_off_the_edge_to_fully_faded() {
        let now = Instant::now();
        let mut toast = toast();
        toast.at = now;
        let start = toast.motion(now);
        assert_eq!(start.enter, 0.0);
        assert_eq!(start.leave, 0.0);
        assert!(start.animating());
        assert_eq!(start.alpha(), 0.0);
        assert_eq!(travel(start), SLIDE as u16, "starts off the right edge");

        let settled = toast.motion(now + crate::app::TOAST_ENTER);
        assert_eq!(settled, Motion::SETTLED);
        assert!(!settled.animating());
        assert_eq!(travel(settled), 0);
        assert_eq!(settled.alpha(), 1.0);

        // The last frames slide back out and fade to nothing.
        let leaving = toast.motion(now + toast.life() - crate::app::TOAST_LEAVE / 2);
        assert!(leaving.leave > 0.4 && leaving.leave < 0.6, "{leaving:?}");
        assert!(leaving.alpha() < 0.6);
        assert!(travel(leaving) >= 1);
    }

    #[test]
    fn the_slide_is_quickest_at_the_edge_and_settles() {
        // A cubic ease-out: more than half the distance is covered in the first
        // third of the time, and the last frames move by a single cell at most.
        let quarter = travel(Motion {
            enter: 0.25,
            leave: 0.0,
        });
        assert!(quarter <= 2, "eased in early: {quarter}");
        let three_quarters = travel(Motion {
            enter: 0.75,
            leave: 0.0,
        });
        assert_eq!(three_quarters, 0);
    }

    #[test]
    fn the_fade_is_a_three_step_ramp_in_colour_and_dim_in_monochrome() {
        let colour = Theme::new(true, true);
        let accent = colour.toast(ToastLevel::Error);
        assert_eq!(colour.faded(accent, 1.0), accent, "no fade at full alpha");
        assert_eq!(
            colour.faded(accent, 0.2).fg,
            Some(Color::DarkGray),
            "first step is the muted grey"
        );
        assert_eq!(colour.faded(accent, 0.5).fg, Some(Color::Gray));
        assert_eq!(
            colour.faded(accent, 0.8).fg,
            Some(Color::Red),
            "the real colour arrives at the end"
        );

        let mono = Theme::new(false, true);
        let plain = mono.text();
        assert_eq!(mono.faded(plain, 1.0), plain);
        assert!(mono.faded(plain, 0.2).add_modifier.contains(Modifier::DIM));
        assert!(!mono.faded(plain, 0.8).add_modifier.contains(Modifier::DIM));
    }

    /// A frame at a chosen motion, without touching the clock.
    fn frame(motion: Motion, unicode: bool) -> Buffer {
        let toast = toast();
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                super::draw_motion(frame, area, &toast, &Theme::new(true, unicode), motion);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    /// Column of the card's top-left corner, or None when it is not drawn.
    fn corner(buffer: &Buffer, unicode: bool) -> Option<usize> {
        let corner = if unicode { '┌' } else { '+' };
        crate::ui::screen_lines(buffer).get(1)?.find(corner)
    }

    #[test]
    fn the_entrance_slides_in_from_the_right_edge_and_lands() {
        let resting = corner(&frame(Motion::SETTLED, true), true).unwrap();
        let first = corner(
            &frame(
                Motion {
                    enter: 0.0,
                    leave: 0.0,
                },
                true,
            ),
            true,
        )
        .unwrap();
        assert_eq!(first, resting + SLIDE as usize, "starts off the edge");
        // Every step moves left and never overshoots the resting place.
        let mut previous = first;
        for step in 1..=10 {
            let enter = step as f32 / 10.0;
            let x = corner(&frame(Motion { enter, leave: 0.0 }, true), true).unwrap();
            assert!(x <= previous, "step {step} moved right: {x} > {previous}");
            assert!(x >= resting, "step {step} overshot: {x} < {resting}");
            previous = x;
        }
        assert_eq!(previous, resting, "the card settles exactly in place");
    }

    #[test]
    fn the_exit_slides_back_out_and_stops_being_drawn() {
        let resting = corner(&frame(Motion::SETTLED, true), true).unwrap();
        let leaving = corner(
            &frame(
                Motion {
                    enter: 1.0,
                    leave: 0.5,
                },
                true,
            ),
            true,
        )
        .unwrap();
        assert!(leaving > resting, "the card leaves towards the edge");
        assert!(
            corner(
                &frame(
                    Motion {
                        enter: 1.0,
                        leave: 1.0
                    },
                    true
                ),
                true
            )
            .is_none(),
            "the last frame draws nothing at all"
        );
    }

    #[test]
    fn the_first_frames_fade_through_the_grey_ramp() {
        let early = frame(
            Motion {
                enter: 0.1,
                leave: 0.0,
            },
            true,
        );
        // The border is the easiest cell to read: it is the severity colour at
        // rest and the muted grey while the card is still arriving.
        let mid = frame(
            Motion {
                enter: 0.5,
                leave: 0.0,
            },
            true,
        );
        let settled = frame(Motion::SETTLED, true);
        let border = |buffer: &Buffer| {
            let line = crate::ui::screen_lines(buffer);
            let row = &line[1];
            let x = row.find('┌').unwrap() as u16;
            buffer[(x, 1)].fg
        };
        assert_eq!(border(&early), Color::DarkGray);
        assert_eq!(border(&mid), Color::Gray);
        assert_eq!(border(&settled), Color::Cyan);
    }

    #[test]
    fn a_fresh_toast_starts_right_of_its_resting_place() {
        // The first frame the clock produces is shifted towards the edge.
        let mut fresh = toast();
        fresh.at = Instant::now();
        let moving = render_toast(&fresh, true, 100, 20);
        let screen = crate::ui::screen_lines(&moving).join("\n");
        assert!(screen.contains("INFO"), "{screen}");
        let settled = render(ToastLevel::Info, true, 100, 20);
        let resting = crate::ui::screen_lines(&settled).join("\n");
        // ASCII borders in these frames, so the corner is `+`.
        let moving_x = screen.lines().nth(1).unwrap().find('+').unwrap();
        let resting_x = resting.lines().nth(1).unwrap().find('+').unwrap();
        assert!(
            moving_x > resting_x,
            "the card slides in from the right: {screen}"
        );
    }

    #[test]
    fn a_toast_at_the_end_of_its_life_is_not_drawn() {
        let mut gone = toast();
        gone.at = Instant::now() - gone.life();
        let buffer = render_toast(&gone, false, 60, 16);
        let screen = crate::ui::screen_lines(&buffer).join("\n");
        assert!(!screen.contains("INFO"), "{screen}");
    }

    #[test]
    fn upper_right_placement_and_small_body_fallback_are_unchanged() {
        let wide = render(ToastLevel::Info, false, 100, 20);
        assert_eq!(wide[(57, 1)].symbol(), "+");
        assert_eq!(wide[(98, 1)].symbol(), "+");
        assert_eq!(wide[(57, 2)].symbol(), "|");
        assert_eq!(wide[(98, 3)].symbol(), "+");
        for (width, height) in [(31, 16), (60, 6)] {
            let buffer = render(ToastLevel::Info, false, width, height);
            let screen = crate::ui::screen_lines(&buffer).join("\n");
            assert!(!screen.contains("INFO"), "{width}x{height}: {screen}");
        }
    }

    #[test]
    fn wraps_mixed_width_characters_without_losing_text() {
        let text = "香港订阅 ABC 日本节点";
        let lines = wrap_message(text, 8);
        assert_eq!(lines.concat(), text);
        assert!(lines.iter().all(|line| text::width(line) <= 8));
    }

    #[test]
    fn keeps_explicit_newlines_and_empty_messages() {
        assert_eq!(wrap_message("a\nb", 6), ["a", "b"]);
        assert_eq!(wrap_message("", 6), [""]);
    }
}
