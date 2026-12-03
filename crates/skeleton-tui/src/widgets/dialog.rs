//! The confirmation dialog for Leave session and End session.

use crate::model::Confirmation;
use crate::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Clear, Paragraph, Widget, Wrap};

/// The width of the dialog, including borders.
pub const DIALOG_WIDTH: u16 = 44;
/// The height of the dialog, including borders.
pub const DIALOG_HEIGHT: u16 = 7;

/// A centered yes-or-no dialog.
pub struct ConfirmDialog<'a> {
    confirmation: Confirmation,
    theme: &'a Theme,
}

impl<'a> ConfirmDialog<'a> {
    /// Creates the dialog.
    #[must_use]
    pub const fn new(confirmation: Confirmation, theme: &'a Theme) -> Self {
        Self {
            confirmation,
            theme,
        }
    }
}

impl Widget for ConfirmDialog<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        Clear.render(area, buffer);
        let block = super::pane(format!(" {} ", self.confirmation.title()), true, self.theme);
        let inner = block.inner(area);
        block.render(area, buffer);
        let text = Text::from(vec![
            Line::styled(self.confirmation.question(), self.theme.text),
            Line::default(),
            Line::from(vec![
                Span::styled("[Y]", self.theme.key),
                Span::raw(" Yes   "),
                Span::styled("[N]", self.theme.key),
                Span::raw(" No"),
            ]),
        ]);
        Paragraph::new(text)
            .wrap(Wrap { trim: true })
            .render(inner, buffer);
    }
}
