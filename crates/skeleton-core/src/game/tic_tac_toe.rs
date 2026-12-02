//! Tic-tac-toe: two players with distinct marks on a fixed nine-cell board.

use super::{GameDefinition, GameStart, MoveTiming, TurnBasedGame};
use crate::protocol::game::{
    GameKind, GamePlayer, GameSnapshot, GameStatus, Mark, TicTacToeMove, TicTacToeSnapshot,
    WinningLine,
};
use crate::{GameError, ParticipantId, Timestamp};

/// Cells on the board, numbered 0 through 8 in row-major order.
const CELLS: usize = 9;

type Board = [Option<Mark>; CELLS];

/// The tic-tac-toe rules.
///
/// The canonical state is the complete [`TicTacToeSnapshot`] that both
/// players receive. The first seat, the inviting participant, plays
/// [`Mark::X`] and owns the first turn. The second seat plays [`Mark::O`].
///
/// # Moves
///
/// [`TurnBasedGame::apply_move`] returns the first failure in this order:
///
/// 1. [`GameError::InactiveGame`] when the game has concluded or the move
///    names another game.
/// 2. [`GameError::CellOccupied`] when the cell is on the board and taken.
///    A cell outside the board is never looked up.
/// 3. [`GameError::CellOutOfRange`] when the cell is outside 0 through 8.
/// 4. [`GameError::NotAPlayer`] when the actor is not one of the players.
/// 5. [`GameError::NotYourTurn`] when the other player owns the turn.
///
/// An accepted move places the actor's mark and then checks for a win
/// before a draw. The game is won when the mark completes a row, column, or
/// diagonal, reported as the first completed line in [`WinningLine::ALL`]
/// order, and drawn when the board is full without one. Only a game that
/// stays active passes the turn to the other player and moves its deadline.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TicTacToe;

impl GameDefinition for TicTacToe {
    type State = TicTacToeSnapshot;

    const KIND: GameKind = GameKind::TicTacToe;

    fn start(&self, start: GameStart) -> Self::State {
        let GameStart {
            game_id,
            players: [first, second],
            started_at,
            timeout_at,
        } = start;
        TicTacToeSnapshot {
            game_id,
            turn: first.clone(),
            players: [
                GamePlayer {
                    participant_id: first,
                    mark: Mark::X,
                },
                GamePlayer {
                    participant_id: second,
                    mark: Mark::O,
                },
            ],
            board: [None; CELLS],
            status: GameStatus::Active,
            updated_at: started_at,
            timeout_at,
        }
    }

    fn players<'state>(&self, state: &'state Self::State) -> [&'state ParticipantId; 2] {
        let [first, second] = &state.players;
        [&first.participant_id, &second.participant_id]
    }

    fn is_active(&self, state: &Self::State) -> bool {
        !state.status.is_concluded()
    }

    fn timeout_at(&self, state: &Self::State) -> Timestamp {
        state.timeout_at
    }

    fn snapshot(&self, state: &Self::State) -> GameSnapshot {
        GameSnapshot::TicTacToe(state.clone())
    }
}

impl TurnBasedGame for TicTacToe {
    type Move = TicTacToeMove;
    type Error = GameError;

    fn apply_move(
        &self,
        state: &Self::State,
        actor: &ParticipantId,
        game_move: Self::Move,
        timing: MoveTiming,
    ) -> Result<Self::State, Self::Error> {
        if state.status.is_concluded() || game_move.game_id != state.game_id {
            return Err(GameError::InactiveGame);
        }
        let cell = addressable_cell(game_move.cell);
        if cell.is_some_and(|index| is_occupied(&state.board, index)) {
            return Err(GameError::CellOccupied);
        }
        let index = cell.ok_or(GameError::CellOutOfRange)?;
        let mark = mark_of(state, actor).ok_or(GameError::NotAPlayer)?;
        if state.turn != *actor {
            return Err(GameError::NotYourTurn);
        }
        let opponent = state
            .players
            .iter()
            .map(|player| &player.participant_id)
            .find(|participant_id| *participant_id != actor)
            // Unreachable: the two players are distinct.
            .ok_or(GameError::NotAPlayer)?;

        let mut next = state.clone();
        let slot = next
            .board
            .get_mut(index)
            // Unreachable: `addressable_cell` admits only board cells.
            .ok_or(GameError::CellOutOfRange)?;
        *slot = Some(mark);
        next.status = outcome(&next.board, actor, mark);
        next.updated_at = timing.moved_at;
        if !next.status.is_concluded() {
            next.turn = opponent.clone();
            next.timeout_at = timing.timeout_at;
        }
        Ok(next)
    }

    fn conclude_for_departure(
        &self,
        state: &Self::State,
        actor: &ParticipantId,
        now: Timestamp,
    ) -> Self::State {
        if state.status.is_concluded() || mark_of(state, actor).is_none() {
            return state.clone();
        }
        let mut next = state.clone();
        next.status = GameStatus::Abandoned {
            participant_id: actor.clone(),
        };
        next.updated_at = now;
        next
    }

    fn conclude_for_timeout(&self, state: &Self::State, now: Timestamp) -> Self::State {
        if state.status.is_concluded() || now < state.timeout_at {
            return state.clone();
        }
        let mut next = state.clone();
        next.status = GameStatus::TimedOut;
        next.updated_at = now;
        next
    }
}

/// Returns the board index of `cell`, or `None` when it is outside 0
/// through 8.
fn addressable_cell(cell: i64) -> Option<usize> {
    usize::try_from(cell).ok().filter(|index| *index < CELLS)
}

fn is_occupied(board: &Board, index: usize) -> bool {
    board.get(index).is_some_and(Option::is_some)
}

/// Returns the mark `actor` plays, or `None` when `actor` is not a player.
fn mark_of(state: &TicTacToeSnapshot, actor: &ParticipantId) -> Option<Mark> {
    state
        .players
        .iter()
        .find(|player| player.participant_id == *actor)
        .map(|player| player.mark)
}

/// Returns the status after `mover` placed `mark`: a win before a draw.
fn outcome(board: &Board, mover: &ParticipantId, mark: Mark) -> GameStatus {
    let completed = WinningLine::ALL.into_iter().find(|line| {
        line.cells()
            .iter()
            .all(|cell| board.get(usize::from(*cell)) == Some(&Some(mark)))
    });
    if let Some(line) = completed {
        GameStatus::Won {
            winner_id: mover.clone(),
            line,
        }
    } else if board.iter().all(Option::is_some) {
        GameStatus::Drawn
    } else {
        GameStatus::Active
    }
}
