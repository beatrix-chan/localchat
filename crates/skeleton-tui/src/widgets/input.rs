//! A bordered single-line text field with a visible cursor.

use crate::editor::TextEditor;
use crate::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget};

/// A bordered text field, such as the message field.
pub struct MessageInput<'a> {
    editor: &'a TextEditor,
    title: &'a str,
    placeholder: &'a str,
    focused: bool,
    theme: &'a Theme,
}

impl<'a> MessageInput<'a> {
    /// Creates the field.
    #[must_use]
    pub const fn new(
        editor: &'a TextEditor,
        title: &'a str,
        placeholder: &'a str,
        focused: bool,
        theme: &'a Theme,
    ) -> Self {
        Self {
            editor,
            title,
            placeholder,
            focused,
            theme,
        }
    }

    /// Returns the terminal cursor position when the field is focused and
    /// drawn in `area`.
    #[must_use]
    pub fn cursor_position(&self, area: Rect) -> Option<Position> {
        if !self.focused {
            return None;
        }
        let inner = area.inner(ratatui::layout::Margin::new(1, 1));
        if inner.is_empty() {
            return None;
        }
        let view = self.editor.view(inner.width);
        Some(Position::new(
            inner.x + view.cursor_column.min(inner.width.saturating_sub(1)),
            inner.y,
        ))
    }
}

impl Widget for MessageInput<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let block = super::pane(format!(" {} ", self.title), self.focused, self.theme);
        let inner = block.inner(area);
        block.render(area, buffer);
        if inner.is_empty() {
            return;
        }
        let line = if self.editor.is_empty() {
            Line::styled(self.placeholder.to_owned(), self.theme.muted)
        } else {
            Line::styled(self.editor.view(inner.width).visible, self.theme.text)
        };
        Paragraph::new(line).render(inner, buffer);
    }
}
