//! Responsive layout policy.
//!
//! Every function here is a pure function of the frame area, so rendering and
//! tests compute the same regions. Wide terminals show Chat and Participants
//! side by side. Narrow terminals collapse Participants into a
//! keyboard-accessible view. An open Tic-tac-toe board sits beside or below
//! Chat and never hides it.

use ratatui::layout::{Constraint, Layout, Rect};

/// Rows used by the session header.
pub const HEADER_ROWS: u16 = 2;
/// Rows used by the bordered message field.
pub const INPUT_ROWS: u16 = 3;
/// Rows used by the status line.
pub const STATUS_ROWS: u16 = 1;
/// Rows used by the action bar.
pub const ACTION_BAR_ROWS: u16 = 1;
/// The fewest Chat rows kept visible while the board is open below Chat.
pub const MIN_CHAT_ROWS_WITH_GAME: u16 = 3;

/// Sizes that decide the responsive layout.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct LayoutPolicy {
    /// The narrowest supported terminal.
    pub min_width: u16,
    /// The shortest supported terminal.
    pub min_height: u16,
    /// The width of the Participants pane.
    pub participants_width: u16,
    /// The narrowest Chat pane shown beside another pane.
    pub min_chat_width: u16,
    /// The width of the Tic-tac-toe panel beside Chat.
    pub game_width: u16,
    /// The height of the Tic-tac-toe panel below Chat.
    pub game_height: u16,
}

impl LayoutPolicy {
    /// The default policy: 40×12 minimum, side by side from 66 columns.
    pub const DEFAULT: Self = Self {
        min_width: 40,
        min_height: 12,
        participants_width: 26,
        min_chat_width: 40,
        game_width: 30,
        game_height: 13,
    };

    /// Returns whether `area` is at least the minimum supported size.
    #[must_use]
    pub const fn supports(&self, area: Rect) -> bool {
        area.width >= self.min_width && area.height >= self.min_height
    }

    /// Returns whether Chat and Participants fit side by side at `width`.
    #[must_use]
    pub const fn participants_beside_chat(&self, width: u16) -> bool {
        width >= self.min_chat_width.saturating_add(self.participants_width)
    }

    /// Splits a screen other than the session view.
    #[must_use]
    pub fn screen(&self, area: Rect) -> ScreenLayout {
        let [body, status, action_bar] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(STATUS_ROWS),
            Constraint::Length(ACTION_BAR_ROWS),
        ])
        .areas(area);
        ScreenLayout {
            body,
            status,
            action_bar,
        }
    }

    /// Splits the session view. `game_open` reserves a Tic-tac-toe panel.
    #[must_use]
    pub fn session(&self, area: Rect, game_open: bool) -> SessionLayout {
        let [header, body, input, status, action_bar] = Layout::vertical([
            Constraint::Length(HEADER_ROWS),
            Constraint::Fill(1),
            Constraint::Length(INPUT_ROWS),
            Constraint::Length(STATUS_ROWS),
            Constraint::Length(ACTION_BAR_ROWS),
        ])
        .areas(area);

        let (chat, participants, game) = if game_open {
            self.split_with_game(body)
        } else if self.participants_beside_chat(body.width) {
            let [chat, participants] = Layout::horizontal([
                Constraint::Fill(1),
                Constraint::Length(self.participants_width),
            ])
            .areas(body);
            (chat, ParticipantsPlacement::Pane(participants), None)
        } else {
            (body, ParticipantsPlacement::Collapsed, None)
        };

        SessionLayout {
            header,
            body,
            chat,
            participants,
            game,
            input,
            status,
            action_bar,
        }
    }

    fn split_with_game(&self, body: Rect) -> (Rect, ParticipantsPlacement, Option<Rect>) {
        let game_and_chat = self.min_chat_width.saturating_add(self.game_width);
        if body.width >= game_and_chat.saturating_add(self.participants_width) {
            let [chat, game, participants] = Layout::horizontal([
                Constraint::Fill(1),
                Constraint::Length(self.game_width),
                Constraint::Length(self.participants_width),
            ])
            .areas(body);
            (chat, ParticipantsPlacement::Pane(participants), Some(game))
        } else if body.width >= game_and_chat {
            let [chat, game] =
                Layout::horizontal([Constraint::Fill(1), Constraint::Length(self.game_width)])
                    .areas(body);
            (chat, ParticipantsPlacement::Collapsed, Some(game))
        } else {
            let chat_rows = MIN_CHAT_ROWS_WITH_GAME.min(body.height);
            let game_rows = body.height.saturating_sub(chat_rows).min(self.game_height);
            let [chat, game] =
                Layout::vertical([Constraint::Fill(1), Constraint::Length(game_rows)]).areas(body);
            (chat, ParticipantsPlacement::Collapsed, Some(game))
        }
    }

    /// Returns a centered overlay area for help.
    #[must_use]
    pub fn overlay(&self, area: Rect) -> Rect {
        let width = area.width.saturating_sub(4).clamp(1, 78).min(area.width);
        let height = area.height.saturating_sub(2).max(1).min(area.height);
        centered(area, width, height)
    }

    /// Returns a centered dialog of at most `width`×`height` inside `area`.
    #[must_use]
    pub fn dialog(&self, area: Rect, width: u16, height: u16) -> Rect {
        centered(area, width.min(area.width), height.min(area.height))
    }
}

impl Default for LayoutPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Returns a `width`×`height` area centered in `area`.
#[must_use]
pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    area.centered(Constraint::Length(width), Constraint::Length(height))
}

/// Regions of a screen other than the session view.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ScreenLayout {
    /// The screen content.
    pub body: Rect,
    /// The status line.
    pub status: Rect,
    /// The action bar.
    pub action_bar: Rect,
}

/// Where the Participants list appears.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ParticipantsPlacement {
    /// A pane beside Chat.
    Pane(Rect),
    /// Collapsed into the Participants view, opened with Tab, F2, or Ctrl+P.
    Collapsed,
}

/// Regions of the session view.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SessionLayout {
    /// Session context and connection state.
    pub header: Rect,
    /// The whole area between the header and the message field.
    pub body: Rect,
    /// The Chat pane.
    pub chat: Rect,
    /// The Participants pane, or collapsed.
    pub participants: ParticipantsPlacement,
    /// The Tic-tac-toe panel, when open.
    pub game: Option<Rect>,
    /// The message field.
    pub input: Rect,
    /// The status line.
    pub status: Rect,
    /// The action bar.
    pub action_bar: Rect,
}

#[cfg(test)]
mod tests {
    use super::{LayoutPolicy, ParticipantsPlacement, MIN_CHAT_ROWS_WITH_GAME};
    use ratatui::layout::Rect;

    const POLICY: LayoutPolicy = LayoutPolicy::DEFAULT;

    #[test]
    fn wide_terminals_show_participants_beside_chat() {
        let layout = POLICY.session(Rect::new(0, 0, 100, 30), false);
        let ParticipantsPlacement::Pane(participants) = layout.participants else {
            panic!("participants should be a pane at 100 columns");
        };
        assert_eq!(participants.width, POLICY.participants_width);
        assert_eq!(layout.chat.width + participants.width, 100);
        assert_eq!(participants.x, layout.chat.right());
        assert!(layout.game.is_none());
    }

    #[test]
    fn narrow_terminals_collapse_participants() {
        let layout = POLICY.session(Rect::new(0, 0, 50, 20), false);
        assert_eq!(layout.participants, ParticipantsPlacement::Collapsed);
        assert_eq!(layout.chat.width, 50);
        assert!(layout.chat.height >= 1);
    }

    #[test]
    fn the_board_never_hides_chat() {
        for (width, height) in [(120, 30), (80, 24), (50, 24), (40, 12)] {
            let layout = POLICY.session(Rect::new(0, 0, width, height), true);
            let game = layout.game.unwrap_or_default();
            assert!(game.width > 0 && game.height > 0, "{width}x{height}");
            assert!(layout.chat.width > 0, "{width}x{height}");
            assert!(
                layout.chat.height >= MIN_CHAT_ROWS_WITH_GAME.min(layout.body.height),
                "{width}x{height}"
            );
            assert!(!layout.chat.intersects(game), "{width}x{height}");
        }
    }

    #[test]
    fn rows_add_up_to_the_terminal_height() {
        let area = Rect::new(0, 0, 80, 24);
        let layout = POLICY.session(area, false);
        let total = layout.header.height
            + layout.body.height
            + layout.input.height
            + layout.status.height
            + layout.action_bar.height;
        assert_eq!(total, area.height);
        assert!(POLICY.supports(area));
        assert!(!POLICY.supports(Rect::new(0, 0, 39, 24)));
        assert!(!POLICY.supports(Rect::new(0, 0, 80, 11)));
    }
}
