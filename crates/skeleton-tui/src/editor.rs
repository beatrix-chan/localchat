//! Single-line text editing with a visible cursor.
//!
//! [`TextEditor`] keeps its cursor as a character index, so every edit stays
//! on a UTF-8 boundary. Editors are byte-bounded: input that would exceed the
//! limit is rejected before it is stored.

use crate::text::char_width;
use thiserror::Error;

/// Which characters an editor accepts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CharacterFilter {
    /// Any character except control characters.
    #[default]
    Text,
    /// ASCII digits only.
    Digits,
    /// Any character except control characters and whitespace.
    NoWhitespace,
}

impl CharacterFilter {
    /// Returns whether the filter accepts `character`. Control characters and
    /// bidirectional controls are never accepted.
    #[must_use]
    pub fn accepts(self, character: char) -> bool {
        if character.is_control() || crate::text::is_bidi_control(character) {
            return false;
        }
        match self {
            Self::Text => true,
            Self::Digits => character.is_ascii_digit(),
            Self::NoWhitespace => !character.is_whitespace(),
        }
    }
}

/// One editing operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditAction {
    /// Inserts a character at the cursor.
    Insert(char),
    /// Deletes the character before the cursor.
    Backspace,
    /// Deletes the character at the cursor.
    Delete,
    /// Moves the cursor one character left.
    Left,
    /// Moves the cursor one character right.
    Right,
    /// Moves the cursor to the start of the previous word.
    WordLeft,
    /// Moves the cursor past the end of the next word.
    WordRight,
    /// Moves the cursor to the start of the text.
    Home,
    /// Moves the cursor to the end of the text.
    End,
}

/// Why an edit was not applied.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum EditRejection {
    /// The edit would exceed the editor's byte limit.
    #[error("the text can be at most {max_bytes} bytes")]
    TooLong {
        /// The editor's byte limit.
        max_bytes: usize,
    },
    /// The character is not accepted by this editor.
    #[error("that character cannot be typed here")]
    InvalidCharacter,
}

/// The result of one edit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditOutcome {
    /// The text changed.
    Changed,
    /// Only the cursor moved.
    Moved,
    /// Nothing changed, for example a deletion at the end of the text.
    Unchanged,
    /// The edit was rejected and nothing changed.
    Rejected(EditRejection),
}

/// The visible part of an editor at a given width.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorView {
    /// The text that fits in the view.
    pub visible: String,
    /// The cursor column within the view.
    pub cursor_column: u16,
}

/// A byte-bounded single-line text editor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextEditor {
    text: String,
    cursor: usize,
    max_bytes: usize,
    filter: CharacterFilter,
}

impl TextEditor {
    /// Creates an empty editor that accepts at most `max_bytes` bytes.
    #[must_use]
    pub const fn new(max_bytes: usize, filter: CharacterFilter) -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            max_bytes,
            filter,
        }
    }

    /// Creates an editor holding the accepted prefix of `text`, with the
    /// cursor at the end.
    #[must_use]
    pub fn with_text(text: &str, max_bytes: usize, filter: CharacterFilter) -> Self {
        let mut editor = Self::new(max_bytes, filter);
        let _ = editor.insert_str(text);
        editor
    }

    /// Returns the text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the cursor position as a character index.
    #[must_use]
    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    /// Returns the byte limit.
    #[must_use]
    pub const fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Returns the character filter.
    #[must_use]
    pub const fn filter(&self) -> CharacterFilter {
        self.filter
    }

    /// Returns whether the text is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Returns the number of characters.
    #[must_use]
    pub fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    /// Removes all text.
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Removes and returns all text.
    pub fn take(&mut self) -> String {
        self.cursor = 0;
        std::mem::take(&mut self.text)
    }

    /// Applies one edit.
    pub fn apply(&mut self, action: EditAction) -> EditOutcome {
        match action {
            EditAction::Insert(character) => self.insert(character),
            EditAction::Backspace => {
                if self.cursor == 0 {
                    return EditOutcome::Unchanged;
                }
                self.cursor -= 1;
                self.remove_at_cursor()
            }
            EditAction::Delete => self.remove_at_cursor(),
            EditAction::Left => self.move_to(self.cursor.saturating_sub(1)),
            EditAction::Right => self.move_to((self.cursor + 1).min(self.char_count())),
            EditAction::WordLeft => self.move_to(self.word_left()),
            EditAction::WordRight => self.move_to(self.word_right()),
            EditAction::Home => self.move_to(0),
            EditAction::End => self.move_to(self.char_count()),
        }
    }

    /// Inserts every accepted character of `text` at the cursor, such as a
    /// paste. Newlines become spaces when the filter accepts spaces.
    ///
    /// Returns [`EditOutcome::Rejected`] when any character was dropped or the
    /// byte limit stopped insertion; accepted characters before that point
    /// remain inserted.
    pub fn insert_str(&mut self, text: &str) -> EditOutcome {
        let mut outcome = EditOutcome::Unchanged;
        for character in text.chars() {
            let character = if character == '\n' { ' ' } else { character };
            if character == '\r' {
                continue;
            }
            match self.insert(character) {
                EditOutcome::Changed => {
                    if outcome == EditOutcome::Unchanged {
                        outcome = EditOutcome::Changed;
                    }
                }
                EditOutcome::Rejected(rejection @ EditRejection::TooLong { .. }) => {
                    return EditOutcome::Rejected(rejection);
                }
                rejected @ EditOutcome::Rejected(_) => outcome = rejected,
                EditOutcome::Moved | EditOutcome::Unchanged => {}
            }
        }
        outcome
    }

    /// Returns the part of the text visible in `width` columns, scrolled so
    /// the cursor is always visible.
    #[must_use]
    pub fn view(&self, width: u16) -> EditorView {
        let width = usize::from(width).max(1);
        let characters: Vec<char> = self.text.chars().collect();
        let cursor = self.cursor.min(characters.len());

        let mut start = cursor;
        let mut before_cursor = 0;
        while let Some(previous) = start.checked_sub(1).and_then(|index| characters.get(index)) {
            let previous_width = char_width(*previous);
            if before_cursor + previous_width > width - 1 {
                break;
            }
            before_cursor += previous_width;
            start -= 1;
        }

        let mut visible = String::new();
        let mut used = 0;
        for character in characters.iter().skip(start) {
            let character_width = char_width(*character);
            if used + character_width > width {
                break;
            }
            visible.push(*character);
            used += character_width;
        }

        EditorView {
            visible,
            cursor_column: u16::try_from(before_cursor).unwrap_or(u16::MAX),
        }
    }

    fn insert(&mut self, character: char) -> EditOutcome {
        if !self.filter.accepts(character) {
            return EditOutcome::Rejected(EditRejection::InvalidCharacter);
        }
        if self.text.len() + character.len_utf8() > self.max_bytes {
            return EditOutcome::Rejected(EditRejection::TooLong {
                max_bytes: self.max_bytes,
            });
        }
        let offset = self.byte_offset(self.cursor);
        self.text.insert(offset, character);
        self.cursor += 1;
        EditOutcome::Changed
    }

    fn remove_at_cursor(&mut self) -> EditOutcome {
        let offset = self.byte_offset(self.cursor);
        if offset >= self.text.len() {
            return EditOutcome::Unchanged;
        }
        self.text.remove(offset);
        EditOutcome::Changed
    }

    fn move_to(&mut self, cursor: usize) -> EditOutcome {
        if cursor == self.cursor {
            EditOutcome::Unchanged
        } else {
            self.cursor = cursor;
            EditOutcome::Moved
        }
    }

    fn byte_offset(&self, cursor: usize) -> usize {
        self.text
            .char_indices()
            .nth(cursor)
            .map_or(self.text.len(), |(offset, _)| offset)
    }

    fn word_left(&self) -> usize {
        let characters: Vec<char> = self.text.chars().collect();
        let mut cursor = self.cursor.min(characters.len());
        while cursor > 0
            && characters
                .get(cursor - 1)
                .is_some_and(|c| c.is_whitespace())
        {
            cursor -= 1;
        }
        while cursor > 0
            && characters
                .get(cursor - 1)
                .is_some_and(|c| !c.is_whitespace())
        {
            cursor -= 1;
        }
        cursor
    }

    fn word_right(&self) -> usize {
        let characters: Vec<char> = self.text.chars().collect();
        let mut cursor = self.cursor.min(characters.len());
        while characters.get(cursor).is_some_and(|c| c.is_whitespace()) {
            cursor += 1;
        }
        while characters.get(cursor).is_some_and(|c| !c.is_whitespace()) {
            cursor += 1;
        }
        cursor
    }
}

#[cfg(test)]
mod tests {
    use super::{CharacterFilter, EditAction, EditOutcome, EditRejection, TextEditor};

    fn typed(text: &str) -> TextEditor {
        TextEditor::with_text(text, 64, CharacterFilter::Text)
    }

    #[test]
    fn insertion_and_cursor_movement_follow_characters() {
        let mut editor = typed("héllo");
        assert_eq!(editor.cursor(), 5);
        assert_eq!(editor.apply(EditAction::Left), EditOutcome::Moved);
        assert_eq!(editor.apply(EditAction::Insert('!')), EditOutcome::Changed);
        assert_eq!(editor.text(), "héll!o");
        assert_eq!(editor.apply(EditAction::Home), EditOutcome::Moved);
        assert_eq!(editor.apply(EditAction::Left), EditOutcome::Unchanged);
        assert_eq!(editor.apply(EditAction::Right), EditOutcome::Moved);
        assert_eq!(editor.apply(EditAction::Insert('X')), EditOutcome::Changed);
        assert_eq!(editor.text(), "hXéll!o");
        assert_eq!(editor.apply(EditAction::End), EditOutcome::Moved);
        assert_eq!(editor.cursor(), editor.char_count());
    }

    #[test]
    fn deletion_removes_one_character_on_either_side() {
        let mut editor = typed("abc");
        assert_eq!(editor.apply(EditAction::Delete), EditOutcome::Unchanged);
        assert_eq!(editor.apply(EditAction::Backspace), EditOutcome::Changed);
        assert_eq!(editor.text(), "ab");
        assert_eq!(editor.apply(EditAction::Home), EditOutcome::Moved);
        assert_eq!(editor.apply(EditAction::Backspace), EditOutcome::Unchanged);
        assert_eq!(editor.apply(EditAction::Delete), EditOutcome::Changed);
        assert_eq!(editor.text(), "b");
        assert_eq!(editor.cursor(), 0);
    }

    #[test]
    fn word_movement_skips_whitespace_and_words() {
        let mut editor = typed("one two  three");
        editor.apply(EditAction::WordLeft);
        assert_eq!(editor.cursor(), 9);
        editor.apply(EditAction::WordLeft);
        assert_eq!(editor.cursor(), 4);
        editor.apply(EditAction::WordRight);
        assert_eq!(editor.cursor(), 7);
    }

    #[test]
    fn limits_and_filters_reject_without_changing_text() {
        let mut pin = TextEditor::new(6, CharacterFilter::Digits);
        assert_eq!(
            pin.apply(EditAction::Insert('a')),
            EditOutcome::Rejected(EditRejection::InvalidCharacter)
        );
        assert_eq!(
            pin.insert_str("1234567"),
            EditOutcome::Rejected(EditRejection::TooLong { max_bytes: 6 })
        );
        assert_eq!(pin.text(), "123456");

        let mut editor = TextEditor::new(4, CharacterFilter::Text);
        assert_eq!(editor.insert_str("éé"), EditOutcome::Changed);
        assert_eq!(
            editor.apply(EditAction::Insert('x')),
            EditOutcome::Rejected(EditRejection::TooLong { max_bytes: 4 })
        );
        assert_eq!(
            editor.apply(EditAction::Insert('\u{1b}')),
            EditOutcome::Rejected(EditRejection::InvalidCharacter)
        );
        assert_eq!(editor.text(), "éé");

        let mut name = TextEditor::new(32, CharacterFilter::NoWhitespace);
        assert_eq!(
            name.insert_str("a b"),
            EditOutcome::Rejected(EditRejection::InvalidCharacter)
        );
        assert_eq!(name.text(), "ab");
    }

    #[test]
    fn pasted_newlines_become_spaces() {
        let mut editor = TextEditor::new(64, CharacterFilter::Text);
        assert_eq!(
            editor.insert_str("line one\r\nline two"),
            EditOutcome::Changed
        );
        assert_eq!(editor.text(), "line one line two");
    }

    #[test]
    fn take_returns_the_text_and_resets_the_cursor() {
        let mut editor = typed("hello");
        assert_eq!(editor.take(), "hello");
        assert!(editor.is_empty());
        assert_eq!(editor.cursor(), 0);
    }

    #[test]
    fn view_keeps_the_cursor_visible() {
        let editor = typed("abcdefghij");
        let view = editor.view(4);
        assert_eq!(view.visible, "hij");
        assert_eq!(view.cursor_column, 3);

        let mut editor = typed("abcdefghij");
        editor.apply(EditAction::Home);
        let view = editor.view(4);
        assert_eq!(view.visible, "abcd");
        assert_eq!(view.cursor_column, 0);

        let wide = typed("界界界");
        let view = wide.view(5);
        assert_eq!(view.visible, "界界");
        assert_eq!(view.cursor_column, 4);
    }
}
