//! The offline help overlay.

use crate::help::{HelpItem, HelpSection};
use crate::text::{styled_lines, wrap_ranges};
use crate::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Text};
use ratatui::widgets::{Clear, Paragraph, Widget};

/// The width of the key column in the shortcut list.
const KEY_COLUMN: usize = 20;

/// Builds the help text wrapped to `width` columns.
#[must_use]
pub fn help_lines(sections: &[HelpSection], width: u16, theme: &Theme) -> Vec<Line<'static>> {
    let width = usize::from(width);
    let mut lines = Vec::new();
    for (index, section) in sections.iter().enumerate() {
        if index > 0 {
            lines.push(Line::default());
        }
        push_wrapped(
            &mut lines,
            section.title,
            width,
            &[(0..section.title.len(), theme.accent)],
            theme,
        );
        for item in &section.items {
            match item {
                HelpItem::Text(text) => push_wrapped(&mut lines, text, width, &[], theme),
                HelpItem::Subheading(heading) => {
                    push_wrapped(
                        &mut lines,
                        heading,
                        width,
                        &[(0..heading.len(), theme.title)],
                        theme,
                    );
                }
                HelpItem::Key { keys, label } => {
                    let entry = format!("  {keys:<KEY_COLUMN$} {label}");
                    let key_end = 2 + keys.len();
                    push_wrapped(&mut lines, &entry, width, &[(2..key_end, theme.key)], theme);
                }
            }
        }
    }
    lines
}

/// Returns the number of help lines at `width` columns.
#[must_use]
pub fn help_line_count(sections: &[HelpSection], width: u16) -> usize {
    help_lines(sections, width, &Theme::DEFAULT).len()
}

fn push_wrapped(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    width: usize,
    runs: &[(std::ops::Range<usize>, ratatui::style::Style)],
    theme: &Theme,
) {
    let ranges = wrap_ranges(text, width.max(1));
    lines.extend(styled_lines(text, &ranges, runs, theme.text));
}

/// A centered, scrollable help overlay.
pub struct HelpOverlay<'a> {
    sections: &'a [HelpSection],
    scroll: u16,
    theme: &'a Theme,
}

impl<'a> HelpOverlay<'a> {
    /// Creates the overlay for `sections`, scrolled to line `scroll`.
    #[must_use]
    pub const fn new(sections: &'a [HelpSection], scroll: u16, theme: &'a Theme) -> Self {
        Self {
            sections,
            scroll,
            theme,
        }
    }
}

impl Widget for HelpOverlay<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        Clear.render(area, buffer);
        let block = super::pane(" Help ", true, self.theme).title_bottom(Line::styled(
            " Esc Close · Up/Down Scroll ",
            self.theme.muted,
        ));
        let inner = block.inner(area);
        block.render(area, buffer);
        let lines = help_lines(self.sections, inner.width, self.theme);
        Paragraph::new(Text::from(lines))
            .scroll((self.scroll, 0))
            .render(inner, buffer);
    }
}
