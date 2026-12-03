//! Client-side view of canonical tic-tac-toe state.
//!
//! The server owns every game. This module stores the invitations and the
//! latest canonical snapshot it received, plus the local board cursor. It
//! never decides whether a move is legal; moves are sent as commands and the
//! server answers with canonical state or a typed error.

use skeleton_core::protocol::game::{
    GameEvent, GameInvitationSnapshot, GameSnapshot, InvitationReference, Mark, TicTacToeSnapshot,
};
use skeleton_core::{InvitationId, ParticipantId};

/// The number of cells on a tic-tac-toe board.
pub const BOARD_CELLS: u8 = 9;

/// A cursor movement on the board.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum GridMove {
    /// One row up.
    Up,
    /// One row down.
    Down,
    /// One column left.
    Left,
    /// One column right.
    Right,
}

/// What a game event changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GameChange {
    /// A new invitation involving the local participant.
    Invited(GameInvitationSnapshot),
    /// An invitation was declined.
    Declined(GameInvitationSnapshot),
    /// An invitation expired or was withdrawn.
    InviteExpired(GameInvitationSnapshot),
    /// The active game has new canonical state.
    Updated,
    /// The active game concluded.
    Finished,
    /// The event did not concern the local participant.
    Ignored,
}

/// Invitations and the latest canonical game involving the local participant.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GameView {
    invitations: Vec<GameInvitationSnapshot>,
    active: Option<TicTacToeSnapshot>,
    cursor: u8,
}

impl GameView {
    /// Returns pending invitations involving the local participant.
    #[must_use]
    pub fn invitations(&self) -> &[GameInvitationSnapshot] {
        &self.invitations
    }

    /// Returns the latest canonical game, active or concluded.
    #[must_use]
    pub const fn active(&self) -> Option<&TicTacToeSnapshot> {
        self.active.as_ref()
    }

    /// Returns the selected cell, `0` through `8` in row-major order.
    #[must_use]
    pub const fn cursor(&self) -> u8 {
        self.cursor
    }

    /// Returns the oldest invitation addressed to `own`.
    #[must_use]
    pub fn incoming(&self, own: &ParticipantId) -> Option<&GameInvitationSnapshot> {
        self.invitations
            .iter()
            .find(|invitation| &invitation.invitee_id == own)
    }

    /// Returns the oldest invitation sent by `own`.
    #[must_use]
    pub fn outgoing(&self, own: &ParticipantId) -> Option<&GameInvitationSnapshot> {
        self.invitations
            .iter()
            .find(|invitation| &invitation.inviter_id == own)
    }

    /// Moves the cursor, stopping at the board edges.
    pub fn move_cursor(&mut self, direction: GridMove) {
        let (row, column) = (self.cursor / 3, self.cursor % 3);
        let (row, column) = match direction {
            GridMove::Up => (row.saturating_sub(1), column),
            GridMove::Down => ((row + 1).min(2), column),
            GridMove::Left => (row, column.saturating_sub(1)),
            GridMove::Right => (row, (column + 1).min(2)),
        };
        self.cursor = row * 3 + column;
    }

    /// Moves the cursor to `cell`, `0` through `8`. Larger values select the
    /// last cell.
    pub fn select_cell(&mut self, cell: u8) {
        self.cursor = cell.min(BOARD_CELLS - 1);
    }

    /// Returns whether the latest game is still being played.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|game| !game.status.is_concluded())
    }

    /// Removes every invitation and game.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Removes the invitation with `invitation_id`.
    pub fn remove_invitation(&mut self, invitation_id: &InvitationId) {
        self.invitations
            .retain(|invitation| &invitation.invitation_id != invitation_id);
    }

    /// Applies one canonical game event for the local participant `own`.
    pub fn apply(&mut self, own: &ParticipantId, event: GameEvent) -> GameChange {
        match event {
            GameEvent::Invited(invitation) => {
                let involved = &invitation.inviter_id == own || &invitation.invitee_id == own;
                let known = self
                    .invitations
                    .iter()
                    .any(|existing| existing.invitation_id == invitation.invitation_id);
                if !involved || known {
                    return GameChange::Ignored;
                }
                self.invitations.push(invitation.clone());
                GameChange::Invited(invitation)
            }
            GameEvent::Declined(reference) => self
                .take_invitation(&reference)
                .map_or(GameChange::Ignored, GameChange::Declined),
            GameEvent::InviteExpired(reference) => self
                .take_invitation(&reference)
                .map_or(GameChange::Ignored, GameChange::InviteExpired),
            GameEvent::State(GameSnapshot::TicTacToe(snapshot)) => {
                self.store(own, snapshot, GameChange::Updated)
            }
            GameEvent::Finished(GameSnapshot::TicTacToe(snapshot)) => {
                self.store(own, snapshot, GameChange::Finished)
            }
        }
    }

    fn take_invitation(
        &mut self,
        reference: &InvitationReference,
    ) -> Option<GameInvitationSnapshot> {
        let index = self
            .invitations
            .iter()
            .position(|invitation| invitation.invitation_id == reference.invitation_id)?;
        Some(self.invitations.remove(index))
    }

    fn store(
        &mut self,
        own: &ParticipantId,
        snapshot: TicTacToeSnapshot,
        change: GameChange,
    ) -> GameChange {
        if !snapshot
            .players
            .iter()
            .any(|player| &player.participant_id == own)
        {
            return GameChange::Ignored;
        }
        let players: Vec<&ParticipantId> = snapshot
            .players
            .iter()
            .map(|player| &player.participant_id)
            .collect();
        self.invitations.retain(|invitation| {
            !(players.contains(&&invitation.inviter_id)
                && players.contains(&&invitation.invitee_id))
        });
        let new_game = self
            .active
            .as_ref()
            .is_none_or(|current| current.game_id != snapshot.game_id);
        if new_game {
            self.cursor = 4;
        }
        self.active = Some(snapshot);
        change
    }
}

/// Returns the mark of `participant` in `game`.
#[must_use]
pub fn mark_of(game: &TicTacToeSnapshot, participant: &ParticipantId) -> Option<Mark> {
    game.players
        .iter()
        .find(|player| &player.participant_id == participant)
        .map(|player| player.mark)
}

#[cfg(test)]
mod tests {
    use super::{GameChange, GameView, GridMove};
    use crate::test_support::{invitation, invitation_id, participant, tic_tac_toe, TestResult};
    use skeleton_core::protocol::game::{GameEvent, GameSnapshot, InvitationReference};

    #[test]
    fn the_cursor_stays_on_the_board() {
        let mut view = GameView::default();
        assert_eq!(view.cursor(), 0);
        view.move_cursor(GridMove::Up);
        view.move_cursor(GridMove::Left);
        assert_eq!(view.cursor(), 0);
        for _ in 0..5 {
            view.move_cursor(GridMove::Down);
            view.move_cursor(GridMove::Right);
        }
        assert_eq!(view.cursor(), 8);
        view.move_cursor(GridMove::Up);
        assert_eq!(view.cursor(), 5);
    }

    #[test]
    fn invitations_are_tracked_until_answered() -> TestResult {
        let (own, other, stranger) = (participant(1)?, participant(2)?, participant(3)?);
        let mut view = GameView::default();
        let incoming = invitation(1, &other, &own)?;
        assert_eq!(
            view.apply(&own, GameEvent::Invited(incoming.clone())),
            GameChange::Invited(incoming.clone())
        );
        assert_eq!(view.incoming(&own), Some(&incoming));
        assert_eq!(
            view.apply(&own, GameEvent::Invited(invitation(2, &other, &stranger)?)),
            GameChange::Ignored
        );
        assert_eq!(
            view.apply(
                &own,
                GameEvent::InviteExpired(InvitationReference {
                    invitation_id: invitation_id(1)?,
                })
            ),
            GameChange::InviteExpired(incoming)
        );
        assert!(view.invitations().is_empty());
        Ok(())
    }

    #[test]
    fn canonical_state_replaces_the_game_and_clears_its_invitation() -> TestResult {
        let (own, other) = (participant(1)?, participant(2)?);
        let mut view = GameView::default();
        view.apply(&own, GameEvent::Invited(invitation(1, &own, &other)?));
        let game = tic_tac_toe(1, &own, &other)?;
        assert_eq!(
            view.apply(
                &own,
                GameEvent::State(GameSnapshot::TicTacToe(game.clone()))
            ),
            GameChange::Updated
        );
        assert_eq!(view.active(), Some(&game));
        assert_eq!(view.cursor(), 4);
        assert!(view.invitations().is_empty());

        let unrelated = tic_tac_toe(2, &other, &participant(3)?)?;
        assert_eq!(
            view.apply(
                &own,
                GameEvent::Finished(GameSnapshot::TicTacToe(unrelated))
            ),
            GameChange::Ignored
        );
        assert_eq!(view.active(), Some(&game));
        Ok(())
    }
}
