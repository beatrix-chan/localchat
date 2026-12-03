//! The action bar listing the most common shortcuts.

use crate::shortcuts::ActionHint;
use crate::text::display_width;
use crate::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

const GAP: &str = "  ";

/// One line of `[keys] label` entries; unavailable entries are dimmed.
///
/// Pinned entries, such as Help and Quit, always keep their room. Other
/// entries appear in priority order until the next one does not fit, so a
/// narrow bar drops the least important entries whole.
pub struct ActionBar<'a> {
    hints: &'a [ActionHint],
    theme: &'a Theme,
}

impl<'a> ActionBar<'a> {
    /// Creates the bar.
    #[must_use]
    pub const fn new(hints: &'a [ActionHint], theme: &'a Theme) -> Self {
        Self { hints, theme }
    }

    /// Returns the entries that fit in `width` columns, in order.
    #[must_use]
    pub fn visible(&self, width: u16) -> Vec<&'a ActionHint> {
        let width = usize::from(width);
        let mut pinned_width = 0;
        let mut pinned = Vec::new();
        for hint in self.hints.iter().filter(|hint| hint.pinned) {
            let needed = GAP.len() + entry_width(hint);
            if pinned_width + needed <= width {
                pinned_width += needed;
                pinned.push(hint);
            }
        }

        let mut used = pinned_width;
        let mut visible = Vec::new();
        for hint in self.hints.iter().filter(|hint| !hint.pinned) {
            let needed = GAP.len() + entry_width(hint);
            if used + needed > width {
                break;
            }
            used += needed;
            visible.push(hint);
        }
        visible.extend(pinned);
        visible
    }
}

fn entry_width(hint: &ActionHint) -> usize {
    display_width(hint.keys) + display_width(hint.label) + 3
}

impl Widget for ActionBar<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let mut spans = Vec::new();
        for (index, hint) in self.visible(area.width).into_iter().enumerate() {
            if index > 0 {
                spans.push(Span::raw(GAP));
            }
            let (key_style, label_style) = if hint.enabled {
                (self.theme.key, self.theme.text)
            } else {
                (self.theme.disabled, self.theme.disabled)
            };
            spans.push(Span::styled(format!("[{}]", hint.keys), key_style));
            spans.push(Span::styled(format!(" {}", hint.label), label_style));
        }
        Paragraph::new(Line::from(spans)).render(area, buffer);
    }
}

#[cfg(test)]
mod tests {
    use super::ActionBar;
    use crate::shortcuts::ActionHint;
    use crate::theme::Theme;

    const fn hint(keys: &'static str, label: &'static str, pinned: bool) -> ActionHint {
        ActionHint {
            keys,
            label,
            enabled: true,
            pinned,
        }
    }

    #[test]
    fn pinned_entries_keep_their_room_and_others_drop_in_priority_order() {
        let hints = [
            hint("Enter", "Send", false),
            hint("Ctrl+L", "Leave session", false),
            hint("Ctrl+G", "Tic-tac-toe", false),
            hint("F1", "Help", true),
            hint("Ctrl+C", "Quit", true),
        ];
        let theme = Theme::DEFAULT;
        let bar = ActionBar::new(&hints, &theme);
        let labels = |width| -> Vec<&str> {
            bar.visible(width)
                .into_iter()
                .map(|hint| hint.label)
                .collect()
        };
        assert_eq!(
            labels(200),
            ["Send", "Leave session", "Tic-tac-toe", "Help", "Quit"]
        );
        assert_eq!(labels(70), ["Send", "Leave session", "Help", "Quit"]);
        assert_eq!(labels(40), ["Send", "Help", "Quit"]);
        assert_eq!(labels(12), ["Help"]);
    }
}
