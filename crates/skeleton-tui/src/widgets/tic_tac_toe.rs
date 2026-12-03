//! The Tic-tac-toe board and its panel.

use crate::game::mark_of;
use crate::model::TuiModel;
use crate::text::truncate_to_width;
use crate::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use skeleton_core::protocol::game::{GameStatus, Mark, TicTacToeSnapshot};
use skeleton_core::ParticipantId;

/// The board width in columns.
pub const BOARD_WIDTH: u16 = 13;
/// The board height in rows.
pub const BOARD_HEIGHT: u16 = 7;

/// A three-by-three board. Empty cells show their number, `0` through `8`.
pub struct TicTacToeBoard<'a> {
    board: &'a [Option<Mark>; 9],
    cursor: Option<u8>,
    box_drawing: bool,
    theme: &'a Theme,
}

impl<'a> TicTacToeBoard<'a> {
    /// Creates the board. `cursor` highlights one cell.
    #[must_use]
    pub const fn new(
        board: &'a [Option<Mark>; 9],
        cursor: Option<u8>,
        box_drawing: bool,
        theme: &'a Theme,
    ) -> Self {
        Self {
            board,
            cursor,
            box_drawing,
            theme,
        }
    }

    /// Returns the board as styled lines.
    #[must_use]
    pub fn lines(&self) -> Vec<Line<'static>> {
        let [top, middle, bottom, vertical] = if self.box_drawing {
            ["┌───┬───┬───┐", "├───┼───┼───┤", "└───┴───┴───┘", "│"]
        } else {
            ["+---+---+---+", "+---+---+---+", "+---+---+---+", "|"]
        };
        let mut lines = vec![Line::styled(top, self.theme.border)];
        for row in 0..3_u8 {
            let mut spans = vec![Span::styled(vertical, self.theme.border)];
            for column in 0..3_u8 {
                let cell = row * 3 + column;
                let (text, style) = match self.board.get(usize::from(cell)).copied().flatten() {
                    Some(Mark::X) => (" X ".to_owned(), self.theme.accent),
                    Some(Mark::O) => (" O ".to_owned(), self.theme.title),
                    None => (format!(" {cell} "), self.theme.muted),
                };
                let style = if self.cursor == Some(cell) {
                    self.theme.selected
                } else {
                    style
                };
                spans.push(Span::styled(text, style));
                spans.push(Span::styled(vertical, self.theme.border));
            }
            lines.push(Line::from(spans));
            lines.push(Line::styled(
                if row < 2 { middle } else { bottom },
                self.theme.border,
            ));
        }
        lines
    }
}

impl Widget for TicTacToeBoard<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        Paragraph::new(Text::from(self.lines())).render(area, buffer);
    }
}

/// The Tic-tac-toe panel: players, turn or result, the board, and
/// invitation choices.
pub struct GamePanel<'a> {
    model: &'a TuiModel,
    focused: bool,
}

impl<'a> GamePanel<'a> {
    /// Creates the panel.
    #[must_use]
    pub const fn new(model: &'a TuiModel, focused: bool) -> Self {
        Self { model, focused }
    }

    fn name(&self, participant: &ParticipantId) -> String {
        let own = self
            .model
            .session()
            .is_some_and(|session| session.participant_id() == participant);
        if own {
            return "you".to_owned();
        }
        self.model
            .session()
            .and_then(|session| session.display_name(participant))
            .map_or_else(|| "a participant".to_owned(), ToString::to_string)
    }

    fn summary(&self, game: &TicTacToeSnapshot) -> Vec<String> {
        let players: Vec<String> = game
            .players
            .iter()
            .map(|player| {
                let mark = match mark_of(game, &player.participant_id) {
                    Some(Mark::X) => "X",
                    Some(Mark::O) => "O",
                    None => "?",
                };
                format!("{mark} {}", self.name(&player.participant_id))
            })
            .collect();
        let state = match &game.status {
            GameStatus::Active => format!("Turn: {}", self.name(&game.turn)),
            GameStatus::Won { winner_id, .. } => format!("Won by {}", self.name(winner_id)),
            GameStatus::Drawn => "Draw".to_owned(),
            GameStatus::Abandoned { participant_id } => {
                format!("Abandoned by {}", self.name(participant_id))
            }
            GameStatus::TimedOut => "Timed out".to_owned(),
        };
        vec![players.join(" vs "), state]
    }
}

impl Widget for GamePanel<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        let config = self.model.config();
        let theme = &config.theme;
        let block = super::pane(" Tic-tac-toe ", self.focused, theme);
        let inner = block.inner(area);
        block.render(area, buffer);
        if inner.is_empty() {
            return;
        }
        let width = usize::from(inner.width);
        let ellipsis = config.symbols.ellipsis;
        let own = self
            .model
            .session()
            .map(|session| session.participant_id().clone());
        let game_view = self.model.game();
        let incoming = own.as_ref().and_then(|own| game_view.incoming(own));
        let outgoing = own.as_ref().and_then(|own| game_view.outgoing(own));

        let Some(game) = game_view.active() else {
            let lines = if let Some(invitation) = incoming {
                vec![
                    Line::raw(format!(
                        "{} invited you to play.",
                        self.name(&invitation.inviter_id)
                    )),
                    Line::from(vec![
                        Span::styled("[Y]", theme.key),
                        Span::raw(" Accept  "),
                        Span::styled("[N]", theme.key),
                        Span::raw(" Decline"),
                    ]),
                ]
            } else if let Some(invitation) = outgoing {
                vec![Line::raw(format!(
                    "Waiting for {} to answer.",
                    self.name(&invitation.invitee_id)
                ))]
            } else {
                vec![Line::styled(
                    "No game. Select a participant and press Ctrl+G to invite them.",
                    theme.muted,
                )]
            };
            Paragraph::new(Text::from(lines))
                .wrap(Wrap { trim: true })
                .render(inner, buffer);
            return;
        };

        let summary: Vec<Line<'static>> = self
            .summary(game)
            .into_iter()
            .map(|line| Line::styled(truncate_to_width(&line, width, ellipsis), theme.text))
            .collect();
        let hint = if game.status.is_concluded() && incoming.is_some() {
            "Y accept new invitation · N decline"
        } else if game.status.is_concluded() {
            "Esc close"
        } else {
            "Arrows or 0-8 · Enter place"
        };
        let [summary_area, board_area, hint_area] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Length(BOARD_HEIGHT),
            Constraint::Fill(1),
        ])
        .areas(inner);
        Paragraph::new(Text::from(summary)).render(summary_area, buffer);
        let board_area = board_area.centered_horizontally(Constraint::Length(BOARD_WIDTH));
        let cursor = (self.focused && !game.status.is_concluded()).then_some(game_view.cursor());
        TicTacToeBoard::new(&game.board, cursor, config.symbols.box_drawing, theme)
            .render(board_area, buffer);
        Paragraph::new(Line::styled(
            truncate_to_width(hint, width, ellipsis),
            theme.muted,
        ))
        .render(hint_area, buffer);
    }
}

#[cfg(test)]
mod tests {
    use super::TicTacToeBoard;
    use crate::theme::Theme;
    use skeleton_core::protocol::game::Mark;

    fn plain(board: &TicTacToeBoard<'_>) -> Vec<String> {
        board
            .lines()
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn boards_show_marks_and_numbered_empty_cells() {
        let mut cells = [None; 9];
        cells[0] = Some(Mark::X);
        cells[4] = Some(Mark::O);
        let theme = Theme::DEFAULT;
        let ascii = TicTacToeBoard::new(&cells, Some(8), false, &theme);
        assert_eq!(
            plain(&ascii),
            [
                "+---+---+---+",
                "| X | 1 | 2 |",
                "+---+---+---+",
                "| 3 | O | 5 |",
                "+---+---+---+",
                "| 6 | 7 | 8 |",
                "+---+---+---+",
            ]
        );
        let unicode = TicTacToeBoard::new(&cells, None, true, &theme);
        assert_eq!(
            plain(&unicode).first().map(String::as_str),
            Some("┌───┬───┬───┐")
        );
    }
}
