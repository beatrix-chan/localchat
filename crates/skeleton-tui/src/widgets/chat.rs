//! The Chat pane.

use crate::model::TuiModel;
use crate::text::{styled_lines, terminal_safe, wrap_ranges};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Text};
use ratatui::widgets::{Paragraph, Widget};
use skeleton_core::identity::{label_participants, DisplayName};
use skeleton_core::protocol::chat::ChatMessageSnapshot;
use skeleton_core::ParticipantId;
use std::collections::{BTreeSet, HashMap};

/// Builds sender labels that add a participant-ID suffix to every display
/// name shared by more than one participant, across current participants and
/// retained message senders.
#[must_use]
pub fn sender_labels(model: &TuiModel) -> HashMap<(ParticipantId, DisplayName), String> {
    let mut pairs: BTreeSet<(&ParticipantId, &DisplayName)> = model
        .chat()
        .messages()
        .iter()
        .map(|message| (&message.sender_id, &message.sender_name))
        .collect();
    if let Some(session) = model.session() {
        pairs.extend(
            session
                .presence()
                .participants
                .iter()
                .map(|participant| (&participant.participant_id, &participant.display_name)),
        );
    }
    label_participants(pairs.iter().copied())
        .into_iter()
        .map(|label| {
            (
                (label.participant_id().clone(), label.display_name().clone()),
                label.to_string(),
            )
        })
        .collect()
}

/// Renders one message as wrapped, styled lines.
#[must_use]
pub fn message_lines(
    model: &TuiModel,
    message: &ChatMessageSnapshot,
    sender: &str,
    width: u16,
) -> Vec<Line<'static>> {
    let theme = &model.config().theme;
    let own = model
        .session()
        .is_some_and(|session| session.participant_id() == &message.sender_id);
    let mut text = String::new();
    let mut runs = Vec::new();
    if let Some(time) = model.config().time_display.format(message.server_timestamp) {
        text.push_str(&time);
        runs.push((0..text.len(), theme.muted));
        text.push(' ');
    }
    let name_start = text.len();
    text.push_str(sender);
    let name_style = if own { theme.title } else { theme.accent };
    runs.push((name_start..text.len(), name_style));
    text.push_str(": ");
    text.push_str(&terminal_safe(message.content.as_str(), true));
    let ranges = wrap_ranges(&text, usize::from(width));
    styled_lines(&text, &ranges, &runs, theme.text)
}

/// The Chat pane: retained messages, bottom-aligned at the viewport anchor.
pub struct ChatPane<'a> {
    model: &'a TuiModel,
}

impl<'a> ChatPane<'a> {
    /// Creates the pane.
    #[must_use]
    pub const fn new(model: &'a TuiModel) -> Self {
        Self { model }
    }
}

impl Widget for ChatPane<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let model = self.model;
        let theme = &model.config().theme;
        let newer = model.viewport().newer_count(model.chat());
        let mut block = super::pane(" Chat ", false, theme);
        if newer > 0 {
            let plural = if newer == 1 { "" } else { "s" };
            block = block.title_bottom(Line::styled(
                format!(" {newer} newer message{plural} below · Ctrl+End "),
                theme.warning,
            ));
        }
        let inner = block.inner(area);
        block.render(area, buffer);
        if inner.is_empty() {
            return;
        }

        let Some(bottom) = model.viewport().bottom_index(model.chat()) else {
            Paragraph::new(Line::styled("No messages yet.", theme.muted)).render(inner, buffer);
            return;
        };

        let labels = sender_labels(model);
        let height = usize::from(inner.height);
        let mut lines: Vec<Line<'static>> = Vec::new();
        for message in model.chat().messages().iter().take(bottom + 1).rev() {
            let sender = labels
                .get(&(message.sender_id.clone(), message.sender_name.clone()))
                .cloned()
                .unwrap_or_else(|| message.sender_name.to_string());
            let mut message_lines = message_lines(model, message, &sender, inner.width);
            message_lines.append(&mut lines);
            lines = message_lines;
            if lines.len() >= height {
                break;
            }
        }
        let skip = lines.len().saturating_sub(height);
        let visible: Vec<Line<'static>> = lines.into_iter().skip(skip).collect();
        let padding = height.saturating_sub(visible.len());
        let mut padded: Vec<Line<'static>> = vec![Line::default(); padding];
        padded.extend(visible);
        Paragraph::new(Text::from(padded)).render(inner, buffer);
    }
}
