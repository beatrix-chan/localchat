//! The Participants list.

use crate::events::realm_label;
use crate::model::TuiModel;
use crate::roster::{RosterEntry, RosterState};
use crate::text::truncate_to_width;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Clear, Paragraph, Widget};
use skeleton_core::protocol::presence::ParticipantRole;

/// The Participants list with host, presence, and pending-request markers,
/// followed by the server context.
pub struct ParticipantList<'a> {
    model: &'a TuiModel,
    focused: bool,
    clear: bool,
}

impl<'a> ParticipantList<'a> {
    /// Creates the list. `focused` highlights the selected entry.
    #[must_use]
    pub const fn new(model: &'a TuiModel, focused: bool) -> Self {
        Self {
            model,
            focused,
            clear: false,
        }
    }

    /// Clears the area first, for use as an overlay.
    #[must_use]
    pub const fn overlay(mut self) -> Self {
        self.clear = true;
        self
    }

    fn entry_lines(&self, entry: &RosterEntry, width: usize) -> Vec<Line<'static>> {
        let config = self.model.config();
        let (theme, symbols) = (&config.theme, &config.symbols);
        let selected = self.focused && self.model.selected() == Some(&entry.key());
        let marker_style = |style: Style| if selected { theme.selected } else { style };
        let (symbol, name, detail) = match entry {
            RosterEntry::Participant(participant) => {
                let symbol = match entry.state() {
                    RosterState::GracePeriod => symbols.grace_period,
                    RosterState::Connected | RosterState::Pending => symbols.connected,
                };
                let mut name = participant.label.to_string();
                if participant.is_self {
                    name.push_str(" (you)");
                }
                let mut details = Vec::new();
                if participant.role == ParticipantRole::Host {
                    details.push("host");
                }
                if entry.state() == RosterState::GracePeriod {
                    details.push(RosterState::GracePeriod.label());
                }
                (symbol, name, details.join(", "))
            }
            RosterEntry::Pending(pending) => (
                symbols.pending,
                pending.display_name.to_string(),
                RosterState::Pending.label().to_owned(),
            ),
        };
        let name_width = width.saturating_sub(2);
        let mut lines = vec![Line::from(vec![
            Span::styled(format!("{symbol} "), marker_style(theme.text)),
            Span::styled(
                truncate_to_width(&name, name_width, symbols.ellipsis),
                marker_style(theme.accent),
            ),
        ])];
        if !detail.is_empty() {
            lines.push(Line::styled(
                truncate_to_width(&format!("  {detail}"), width, symbols.ellipsis),
                marker_style(theme.muted),
            ));
        }
        if selected && matches!(entry, RosterEntry::Pending(_)) && self.model.is_host() {
            lines.push(Line::styled("  A approve · R reject", theme.key));
        }
        lines
    }
}

impl Widget for ParticipantList<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        if self.clear {
            Clear.render(area, buffer);
        }
        let model = self.model;
        let config = model.config();
        let theme = &config.theme;
        let roster = model.session().map(|session| session.roster());
        let count = roster.map_or(0, |roster| roster.participant_count());
        let block = super::pane(format!(" Participants ({count}) "), self.focused, theme);
        let inner = block.inner(area);
        block.render(area, buffer);
        if inner.is_empty() {
            return;
        }
        let width = usize::from(inner.width);

        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut selected_line = None;
        let mut pending_heading = false;
        for entry in roster.map(|roster| roster.entries()).unwrap_or_default() {
            if matches!(entry, RosterEntry::Pending(_)) && !pending_heading {
                pending_heading = true;
                lines.push(Line::default());
                lines.push(Line::styled("Join requests", theme.title));
            }
            if self.focused && model.selected() == Some(&entry.key()) {
                selected_line = Some(lines.len());
            }
            lines.extend(self.entry_lines(entry, width));
        }

        let realm = model
            .session()
            .map_or(config.realm, |session| session.realm());
        let footer = [
            Line::default(),
            Line::styled("Server", theme.title),
            Line::styled(
                truncate_to_width(realm_label(realm), width, config.symbols.ellipsis),
                theme.muted,
            ),
            Line::styled(
                format!("Nearby sessions: {}", model.discovery().label()),
                theme.muted,
            ),
        ];
        let height = usize::from(inner.height);
        if lines.len() + footer.len() <= height {
            lines.resize(height - footer.len(), Line::default());
            lines.extend(footer);
        }
        let scroll = selected_line.map_or(0, |line| (line + 3).saturating_sub(height));
        Paragraph::new(Text::from(lines))
            .scroll((u16::try_from(scroll).unwrap_or(u16::MAX), 0))
            .render(inner, buffer);
    }
}
