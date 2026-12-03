//! The dismissible status line.

use crate::status::{StatusLevel, StatusMessage};
use crate::text::{display_width, truncate_to_width};
use crate::theme::{Symbols, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

const DISMISS_HINT: &str = "  Esc Dismiss";

/// One line showing the current status message with its level and code.
pub struct StatusLine<'a> {
    status: Option<&'a StatusMessage>,
    dismissible: bool,
    theme: &'a Theme,
    symbols: &'a Symbols,
}

impl<'a> StatusLine<'a> {
    /// Creates the line. `dismissible` shows the Esc hint.
    #[must_use]
    pub const fn new(
        status: Option<&'a StatusMessage>,
        dismissible: bool,
        theme: &'a Theme,
        symbols: &'a Symbols,
    ) -> Self {
        Self {
            status,
            dismissible,
            theme,
            symbols,
        }
    }
}

impl Widget for StatusLine<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let Some(status) = self.status else {
            return;
        };
        let style = match status.level() {
            StatusLevel::Info => self.theme.info,
            StatusLevel::Success => self.theme.success,
            StatusLevel::Warning => self.theme.warning,
            StatusLevel::Error => self.theme.error,
        };
        let width = usize::from(area.width);
        let hint_width = display_width(DISMISS_HINT);
        let show_hint = self.dismissible && width > hint_width + 10;
        let text_width = if show_hint { width - hint_width } else { width };
        let mut spans = vec![Span::styled(
            truncate_to_width(&status.to_string(), text_width, self.symbols.ellipsis),
            style,
        )];
        if show_hint {
            spans.push(Span::styled(DISMISS_HINT, self.theme.muted));
        }
        Paragraph::new(Line::from(spans)).render(area, buffer);
    }
}
