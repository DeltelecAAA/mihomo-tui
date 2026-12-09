//! Semantic style tokens.
//!
//! Every colour used by the interface comes from here, so the palette can be
//! changed in one place and `NO_COLOR` / monochrome terminals still keep
//! meaning through modifiers and symbols.

use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::border;

use crate::model::LogLevel;
use crate::protocol::ToastLevel;

/// Box-drawing characters for terminals without Unicode support.
pub const ASCII_BORDER: border::Set<'static> = border::Set {
    top_left: "+",
    top_right: "+",
    bottom_left: "+",
    bottom_right: "+",
    vertical_left: "|",
    vertical_right: "|",
    horizontal_top: "-",
    horizontal_bottom: "-",
};

/// Whether colours may be used: `NO_COLOR` and `TERM=dumb` win.
pub fn color_enabled() -> bool {
    std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
        && std::env::var("TERM")
            .map(|term| term != "dumb")
            .unwrap_or(true)
}

#[derive(Debug, Clone)]
pub struct Theme {
    /// Whether colours may be emitted at all.
    pub color: bool,
    /// Whether the terminal can draw box-drawing characters and braille spinners.
    pub unicode: bool,
    pub accent: Color,
    pub muted: Color,
    pub border: Color,
    pub danger: Color,
    pub warning: Color,
    pub success: Color,
}

impl Theme {
    pub fn new(color: bool, unicode: bool) -> Self {
        Self::with_preset(color, unicode, crate::settings::ThemePreset::Default)
    }

    pub fn with_preset(color: bool, unicode: bool, preset: crate::settings::ThemePreset) -> Self {
        match preset {
            crate::settings::ThemePreset::Default => Self {
                color,
                unicode,
                accent: Color::Cyan,
                muted: Color::DarkGray,
                border: Color::DarkGray,
                danger: Color::Red,
                warning: Color::Yellow,
                success: Color::Green,
            },
            crate::settings::ThemePreset::Light => Self {
                color,
                unicode,
                accent: Color::Blue,
                muted: Color::DarkGray,
                border: Color::Gray,
                danger: Color::Red,
                warning: Color::Magenta,
                success: Color::Green,
            },
            crate::settings::ThemePreset::HighContrast => Self {
                color,
                unicode,
                accent: Color::LightCyan,
                muted: Color::Gray,
                border: Color::White,
                danger: Color::LightRed,
                warning: Color::LightYellow,
                success: Color::LightGreen,
            },
        }
    }

    fn paint(&self, color: Color) -> Style {
        if self.color {
            Style::new().fg(color)
        } else {
            Style::new()
        }
    }

    pub fn text(&self) -> Style {
        Style::new()
    }

    /// Secondary text: a palette-defined grey in colour mode, and the faint
    /// modifier only on monochrome terminals.
    ///
    /// Combining a dark foreground with `Modifier::DIM` halves an already dark
    /// colour and makes the text disappear on many themes, so the two are never
    /// used together.
    pub fn dim(&self) -> Style {
        if self.color {
            Style::new().fg(self.muted)
        } else {
            Style::new().add_modifier(Modifier::DIM)
        }
    }

    pub fn accent(&self) -> Style {
        self.paint(self.accent)
    }

    pub fn accent_bold(&self) -> Style {
        self.paint(self.accent).add_modifier(Modifier::BOLD)
    }

    pub fn title(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }

    pub fn border(&self) -> Style {
        self.paint(self.border)
    }

    /// The box-drawing set: Unicode frames, or ASCII when `--ascii` is used.
    pub fn border_set(&self) -> border::Set<'static> {
        if self.unicode {
            border::PLAIN
        } else {
            ASCII_BORDER
        }
    }

    pub fn border_active(&self) -> Style {
        self.paint(self.accent)
    }

    /// The row the keyboard is on.
    ///
    /// Accent plus weight: weight survives `NO_COLOR`, `TERM=dumb` and
    /// colour-blind palettes, the accent makes the row readable as "selected"
    /// from a metre away. It is applied to the *structural* spans of a row (the
    /// cursor glyph, the name, the label) — never to a span whose colour is
    /// information, because a foreground here replaces the one underneath.
    pub fn selection(&self) -> Style {
        if self.color {
            self.paint(self.accent).add_modifier(Modifier::BOLD)
        } else {
            Style::new().add_modifier(Modifier::BOLD)
        }
    }

    /// Weight only, for the parts of a selected row that carry their own colour
    /// (latency bands, quota warnings, log levels). Painting those with
    /// [`Theme::selection`] would erase the information the colour delivers.
    pub fn emphasis(&self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }

    /// The active keyboard cursor; distinct from a passive selection in a
    /// different pane and still legible without colour or Unicode.
    pub fn cursor_symbol(&self) -> &'static str {
        if self.unicode { "› " } else { "> " }
    }

    pub fn context_symbol(&self) -> &'static str {
        if self.unicode { "· " } else { "- " }
    }

    /// Marks a row that opens a popup. A plain `>` in every mode: the gear was
    /// ambiguous-width and read as a button in a place where a caret is the
    /// usual affordance.
    pub fn details_symbol(&self) -> &'static str {
        ">"
    }

    pub fn ok(&self) -> Style {
        self.paint(self.success)
    }

    pub fn warn(&self) -> Style {
        self.paint(self.warning)
    }

    pub fn error(&self) -> Style {
        self.paint(self.danger)
    }

    pub fn hint_key(&self) -> Style {
        self.paint(self.accent).add_modifier(Modifier::BOLD)
    }

    pub fn level(&self, level: LogLevel) -> Style {
        match level {
            LogLevel::Debug => self.dim(),
            LogLevel::Info => self.text(),
            LogLevel::Warning => self.warn(),
            LogLevel::Error => self.error(),
        }
    }

    /// Notification borders inherit the ordinary semantic palette and leave
    /// the terminal's foreground/background untouched, even in colour mode.
    pub fn toast(&self, level: ToastLevel) -> Style {
        match level {
            ToastLevel::Info => self.accent(),
            ToastLevel::Success => self.ok(),
            ToastLevel::Warn => self.warn(),
            ToastLevel::Error => self.error(),
        }
    }

    /// Step a style down for a fade, without alpha (terminals have none).
    ///
    /// Colour mode walks a three-step luminance ramp — muted grey, mid grey,
    /// then the real colour — which is what a fade looks like on a character
    /// grid. Monochrome has only `DIM`, applied until the style is half way in.
    /// `alpha` of 1 is the untouched style.
    pub fn faded(&self, style: Style, alpha: f32) -> Style {
        if alpha >= 0.999 {
            return style;
        }
        if !self.color {
            return if alpha < 0.5 {
                style.add_modifier(Modifier::DIM)
            } else {
                style
            };
        }
        let fg = if alpha < 0.34 {
            Color::DarkGray
        } else if alpha < 0.67 {
            Color::Gray
        } else {
            style.fg.unwrap_or(Color::Reset)
        };
        Style {
            fg: Some(fg),
            ..style
        }
    }

    /// Latency colour bands: fast, usable, slow, failed, untested.
    pub fn latency(&self, delay: Option<u64>) -> Style {
        match delay {
            None => self.dim(),
            Some(0) => self.error(),
            Some(value) if value < 150 => self.ok(),
            Some(value) if value < 400 => self.warn(),
            Some(_) => self.paint(Color::LightRed),
        }
    }

    pub fn current_marker(&self) -> &'static str {
        if self.unicode { "●" } else { "*" }
    }

    pub fn idle_marker(&self) -> &'static str {
        if self.unicode { "○" } else { "o" }
    }

    pub fn up(&self) -> &'static str {
        if self.unicode { "↑" } else { "^" }
    }

    pub fn down(&self) -> &'static str {
        if self.unicode { "↓" } else { "v" }
    }

    pub fn bullet(&self) -> &'static str {
        if self.unicode { "·" } else { "-" }
    }

    pub fn check(&self) -> &'static str {
        if self.unicode { "✓" } else { "+" }
    }

    pub fn cross(&self) -> &'static str {
        if self.unicode { "✕" } else { "x" }
    }

    pub fn spinner(&self, tick: usize) -> &'static str {
        const UNICODE: [&str; 4] = ["⠋", "⠙", "⠹", "⠸"];
        const ASCII: [&str; 4] = ["|", "/", "-", "\\"];
        let frames = if self.unicode { UNICODE } else { ASCII };
        frames[tick % frames.len()]
    }
}

impl Theme {
    /// Whether a rendered cell symbol is decorative UI chrome (box-drawing borders,
    /// block elements, braille sparklines/spinners, or list cursor markers) that
    /// should be omitted during chrome-free drag selection copy.
    pub fn is_chrome(symbol: &str) -> bool {
        let mut chars = symbol.chars();
        let Some(ch) = chars.next() else {
            return false;
        };
        if chars.next().is_some() {
            return false;
        }
        matches!(
            ch,
            '\u{2500}'..='\u{257F}'
                | '\u{2580}'..='\u{259F}'
                | '\u{2800}'..='\u{28FF}'
                | '›'
                | '•'
                | '·'
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monochrome_theme_emits_no_colors() {
        let theme = Theme::new(false, true);
        assert_eq!(theme.accent().fg, None);
        assert_eq!(theme.error().fg, None);
        assert_eq!(theme.dim().fg, None);
    }

    #[test]
    fn colored_theme_uses_semantic_colors() {
        let theme = Theme::new(true, true);
        assert_eq!(theme.error().fg, Some(Color::Red));
        assert_eq!(theme.ok().fg, Some(Color::Green));
        assert_eq!(theme.warn().fg, Some(Color::Yellow));
    }

    #[test]
    fn selected_rows_are_accent_weight_without_reverse_or_a_background() {
        for color in [false, true] {
            let theme = Theme::new(color, false);
            let selected = theme.selection();
            assert!(selected.add_modifier.contains(Modifier::BOLD));
            assert!(!selected.add_modifier.contains(Modifier::REVERSED));
            assert_eq!(selected.bg, None, "a background would fight the theme");
            if color {
                assert_eq!(
                    selected.fg,
                    Some(Color::Cyan),
                    "the accent is the visible part of the cursor"
                );
            } else {
                assert_eq!(selected.fg, None, "monochrome keeps its one signal");
            }
            assert_eq!(theme.cursor_symbol(), "> ");
        }
    }

    #[test]
    fn emphasis_never_paints_over_a_semantic_colour() {
        // Latency bands and log levels must survive the cursor landing on them.
        let theme = Theme::new(true, true);
        assert_eq!(theme.emphasis().fg, None);
        assert!(theme.emphasis().add_modifier.contains(Modifier::BOLD));
        let mixed = theme.latency(Some(50)).patch(theme.emphasis());
        assert_eq!(
            mixed.fg,
            Some(Color::Green),
            "the fast band keeps its colour on the selected row"
        );
    }

    #[test]
    fn toast_severity_stays_semantic_and_never_paints_a_surface() {
        let color = Theme::new(true, true);
        assert_eq!(color.toast(ToastLevel::Info).fg, Some(Color::Cyan));
        assert_eq!(color.toast(ToastLevel::Success).fg, Some(Color::Green));
        assert_eq!(color.toast(ToastLevel::Warn).fg, Some(Color::Yellow));
        assert_eq!(color.toast(ToastLevel::Error).fg, Some(Color::Red));
        assert_eq!(color.toast(ToastLevel::Error).bg, None);
        let mono = Theme::new(false, false);
        assert_eq!(mono.toast(ToastLevel::Error).fg, None);
        assert_eq!(mono.toast(ToastLevel::Error).bg, None);
    }

    #[test]
    fn latency_bands_are_ordered() {
        let theme = Theme::new(true, true);
        assert_eq!(theme.latency(Some(0)).fg, Some(Color::Red));
        assert_eq!(theme.latency(Some(50)).fg, Some(Color::Green));
        assert_eq!(theme.latency(Some(200)).fg, Some(Color::Yellow));
        assert_eq!(theme.latency(None).fg, Some(Color::DarkGray));
    }

    #[test]
    fn secondary_text_is_never_double_darkened() {
        let theme = Theme::new(true, true);
        assert!(!theme.dim().add_modifier.contains(Modifier::DIM));
        assert_eq!(theme.dim().fg, Some(Color::DarkGray));
        // Monochrome has no colour to dim, so the modifier is the only signal.
        let mono = Theme::new(false, true);
        assert!(mono.dim().add_modifier.contains(Modifier::DIM));
    }

    #[test]
    fn ascii_fallback_symbols() {
        let theme = Theme::new(false, false);
        assert_eq!(theme.current_marker(), "*");
        assert_eq!(theme.spinner(0), "|");
        assert_eq!(theme.check(), "+");
    }
}
