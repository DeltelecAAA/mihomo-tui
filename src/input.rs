//! A single-line text input with a cursor, shared by the filter bars and the
//! dialog prompts.
//!
//! The cursor is a char index (not a byte offset) so multi-byte characters such
//! as CJK group and node names edit correctly.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextInput {
    value: String,
    /// Cursor position in `chars()`, `0..=len`.
    cursor: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputOutcome {
    /// The value changed; redraw.
    Changed,
    /// `Enter` was pressed.
    Submitted,
    /// `Esc` was pressed.
    Cancelled,
    /// The key is not an editing key.
    Ignored,
}

impl Default for TextInput {
    fn default() -> Self {
        Self::new("")
    }
}

impl TextInput {
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        let cursor = value.chars().count();
        Self { value, cursor }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
    }

    /// Byte offset of the cursor, always on a char boundary.
    pub fn cursor_byte(&self) -> usize {
        self.value
            .char_indices()
            .nth(self.cursor)
            .map(|(index, _)| index)
            .unwrap_or(self.value.len())
    }

    /// Text before the cursor (used for cursor column math).
    pub fn before_cursor(&self) -> &str {
        &self.value[..self.cursor_byte()]
    }

    pub fn insert(&mut self, text: &str) {
        let at = self.cursor_byte();
        self.value.insert_str(at, text);
        self.cursor += text.chars().count();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let start = self
            .value
            .char_indices()
            .nth(self.cursor - 1)
            .map(|(index, _)| index)
            .unwrap_or(0);
        let end = self.cursor_byte();
        self.value.replace_range(start..end, "");
        self.cursor -= 1;
    }

    pub fn delete(&mut self) {
        if self.cursor_byte() >= self.value.len() {
            return;
        }
        let start = self.cursor_byte();
        let end = self
            .value
            .char_indices()
            .nth(self.cursor + 1)
            .map(|(index, _)| index)
            .unwrap_or(self.value.len());
        self.value.replace_range(start..end, "");
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        if self.cursor < self.value.chars().count() {
            self.cursor += 1;
        }
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.value.chars().count();
    }

    /// Delete the word before the cursor (Ctrl+W).
    pub fn delete_word(&mut self) {
        while self.cursor > 0 && self.before_cursor().ends_with(' ') {
            self.backspace();
        }
        while self.cursor > 0 && !self.before_cursor().ends_with(' ') {
            self.backspace();
        }
    }

    /// Delete everything before the cursor (Ctrl+U).
    pub fn delete_to_start(&mut self) {
        let end = self.cursor_byte();
        self.value.replace_range(..end, "");
        self.cursor = 0;
    }

    pub fn handle(&mut self, key: KeyEvent) -> InputOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Enter => InputOutcome::Submitted,
            KeyCode::Esc => InputOutcome::Cancelled,
            KeyCode::Backspace => {
                self.backspace();
                InputOutcome::Changed
            }
            KeyCode::Delete => {
                self.delete();
                InputOutcome::Changed
            }
            KeyCode::Left => {
                self.left();
                InputOutcome::Changed
            }
            KeyCode::Right => {
                self.right();
                InputOutcome::Changed
            }
            KeyCode::Home => {
                self.home();
                InputOutcome::Changed
            }
            KeyCode::End => {
                self.end();
                InputOutcome::Changed
            }
            KeyCode::Char('u') if ctrl => {
                self.delete_to_start();
                InputOutcome::Changed
            }
            KeyCode::Char('w') if ctrl => {
                self.delete_word();
                InputOutcome::Changed
            }
            KeyCode::Char('a') if ctrl => {
                self.home();
                InputOutcome::Changed
            }
            KeyCode::Char('e') if ctrl => {
                self.end();
                InputOutcome::Changed
            }
            KeyCode::Char(ch) if !ctrl => {
                self.insert(&ch.to_string());
                InputOutcome::Changed
            }
            _ => InputOutcome::Ignored,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(ch: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
    }

    #[test]
    fn typing_appends_at_cursor() {
        let mut input = TextInput::new("");
        for ch in "abc".chars() {
            assert_eq!(input.handle(key(KeyCode::Char(ch))), InputOutcome::Changed);
        }
        assert_eq!(input.value(), "abc");
        assert_eq!(input.cursor(), 3);
        input.home();
        input.insert("X");
        assert_eq!(input.value(), "Xabc");
        assert_eq!(input.cursor(), 1);
    }

    #[test]
    fn backspace_and_delete_respect_cursor() {
        let mut input = TextInput::new("abc");
        input.left();
        input.backspace();
        assert_eq!(input.value(), "ac");
        input.delete();
        assert_eq!(input.value(), "a");
        input.backspace();
        input.backspace();
        assert_eq!(input.value(), "");
    }

    #[test]
    fn cjk_editing_uses_chars_not_bytes() {
        let mut input = TextInput::new("香港节点");
        assert_eq!(input.cursor(), 4);
        input.left();
        input.insert("-");
        assert_eq!(input.value(), "香港节-点");
        assert_eq!(input.cursor(), 4);
        assert!(input.value().is_char_boundary(input.cursor_byte()));
        input.backspace();
        assert_eq!(input.value(), "香港节点");
    }

    #[test]
    fn word_and_line_deletion() {
        let mut input = TextInput::new("one two three");
        input.delete_word();
        assert_eq!(input.value(), "one two ");
        input.delete_to_start();
        assert_eq!(input.value(), "");
    }

    #[test]
    fn enter_and_escape_are_reported() {
        let mut input = TextInput::new("x");
        assert_eq!(input.handle(key(KeyCode::Enter)), InputOutcome::Submitted);
        assert_eq!(input.handle(key(KeyCode::Esc)), InputOutcome::Cancelled);
        assert_eq!(input.handle(ctrl('q')), InputOutcome::Ignored);
    }

    #[test]
    fn ctrl_shortcuts_move_the_cursor() {
        let mut input = TextInput::new("abc");
        input.handle(ctrl('a'));
        assert_eq!(input.cursor(), 0);
        input.handle(ctrl('e'));
        assert_eq!(input.cursor(), 3);
        input.handle(ctrl('w'));
        assert_eq!(input.value(), "");
    }

    #[test]
    fn cursor_byte_matches_split() {
        let mut input = TextInput::new("日本語");
        input.left();
        assert_eq!(&input.value()[..input.cursor_byte()], "日本");
        assert_eq!(input.before_cursor(), "日本");
    }
}
