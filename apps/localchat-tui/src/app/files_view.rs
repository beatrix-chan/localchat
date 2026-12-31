//! Drawing the Files view.

use super::files::{Entry, PromptKind, Side, State};
use super::App;
use ratatui::layout::{Constraint, Layout, Position};
use ratatui::text::{Line, Text};
use ratatui::widgets::{Block, Paragraph, Wrap};
use ratatui::Frame;
use skeleton_tui::render;
use skeleton_tui::text::terminal_safe;

const KEYS: &str =
    "N send  A accept  R reject  S save  C cancel  Up/Down select  Esc close  F1 help";
const EMPTY: &str = "No files in this session. To send one, select another participant (Tab, then Up or Down), press Ctrl+F, then N.";
const NOTE: &str = "Nothing is saved until you choose to. Saved files are never opened or run.";

impl App {
    /// Draws the Files view while it is shown, and the shared interface
    /// otherwise.
    pub fn draw(&self, frame: &mut Frame<'_>) {
        let area = frame.area();
        let config = self.model.config();
        if !self.files_shown() || !config.layout.supports(area) {
            render(frame, &self.model);
            return;
        }
        let theme = &config.theme;
        let block = Block::bordered()
            .border_style(theme.focused_border)
            .title(Line::styled(" Files ", theme.title));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let [list, prompt, status, keys] = Layout::vertical([
            Constraint::Min(3),
            Constraint::Length(2),
            Constraint::Length(3),
            Constraint::Length(2),
        ])
        .areas(inner);

        let files = &self.files;
        let mut lines = Vec::new();
        // Start just above the selection so it stays in view.
        let first = files.selected.saturating_sub(1);
        for (index, entry) in files.entries.iter().enumerate().skip(first) {
            let (marker, style) = if index == files.selected {
                ("> ", theme.selected)
            } else {
                ("  ", theme.text)
            };
            lines.push(Line::styled(format!("{marker}{}", describe(entry)), style));
        }
        if lines.is_empty() {
            lines.push(Line::styled(EMPTY, theme.muted));
        }
        frame.render_widget(wrapped(Text::from(lines)), list);

        match &files.prompt {
            Some(open) => {
                let label = match open.kind {
                    PromptKind::Send(_) => "Path of the file to send (Enter sends the request):",
                    PromptKind::Save(_) => "Folder to save into (Enter saves):",
                };
                let view = open.editor.view(prompt.width);
                let text = vec![Line::styled(label, theme.title), Line::raw(view.visible)];
                frame.render_widget(Paragraph::new(text), prompt);
                frame.set_cursor_position(Position::new(
                    prompt.x.saturating_add(view.cursor_column),
                    prompt.y.saturating_add(1),
                ));
            }
            None => frame.render_widget(wrapped(Text::styled(NOTE, theme.muted)), prompt),
        }
        if let Some(message) = self.model.status() {
            let message = terminal_safe(&message.to_string(), false);
            frame.render_widget(wrapped(Text::raw(message)), status);
        }
        frame.render_widget(wrapped(Text::styled(KEYS, theme.key)), keys);
    }
}

fn wrapped(text: Text<'_>) -> Paragraph<'_> {
    Paragraph::new(text).wrap(Wrap { trim: false })
}

/// One transfer in words. The whole file name is shown, so its type is never
/// hidden before the receiver accepts.
fn describe(entry: &Entry) -> String {
    let direction = match entry.side {
        Side::Send { .. } => "To",
        Side::Receive { .. } => "From",
    };
    let sending = matches!(entry.side, Side::Send { .. });
    let state = match &entry.state {
        State::Preparing => "reading the file".to_owned(),
        State::AwaitingAnswer if sending => "waiting for them to accept".to_owned(),
        State::AwaitingAnswer => "waiting for your answer: A accept, R reject".to_owned(),
        State::Accepted => "accepted, waiting for the upload".to_owned(),
        State::Sending(percent) => format!("sending {percent}%"),
        State::UploadFailed(reason) => format!("upload failed: {reason}; C cancels"),
        State::Sent => "sent, waiting for them to save it".to_owned(),
        State::Ready => "ready: S save, R reject".to_owned(),
        State::Saving(percent) => format!("saving {percent}%"),
        State::Saved(path) => format!("saved to {}", path.display()),
        State::Delivered => "delivered".to_owned(),
        State::Ended(reason) => format!("ended: {reason}"),
        State::Failed(reason) => format!("failed: {reason}"),
    };
    terminal_safe(
        &format!(
            "{direction} {}: {} ({}) - {state}",
            entry.peer_label,
            entry.name,
            size_text(entry.size)
        ),
        false,
    )
}

fn size_text(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    match bytes {
        0..KIB => format!("{bytes} B"),
        KIB..MIB => format!("{}.{} KiB", bytes / KIB, bytes % KIB * 10 / KIB),
        _ => format!("{}.{} MiB", bytes / MIB, bytes % MIB * 10 / MIB),
    }
}
