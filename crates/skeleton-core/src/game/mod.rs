//! Turn-based games behind one extensible interface.
//!
//! A game is two traits:
//!
//! - [`GameDefinition`] starts a game from an accepted invitation and reads
//!   and projects its canonical state.
//! - [`TurnBasedGame`] applies moves and concludes a game when a player
//!   departs or the game's deadline passes.
//!
//! Sessions hold every game as a [`GameInstance`], which selects the
//! definition by [`GameKind`]. Adding a game adds a [`GameKind`] variant, a
//! protocol snapshot and move variant tagged by that kind, and a
//! [`GameInstance`] variant. Chat and every other event family stay
//! unchanged.
//!
//! Game state is canonical server state. Players come from accepted
//! invitations and are identified by [`ParticipantId`], never by display
//! name.
//!
//! # Deadlines
//!
//! Every game has a deadline for the next move. [`GameInstance`] treats a
//! game whose deadline has passed as concluded even before the timeout
//! sweep marks it timed out: it rejects moves, and a departure after the
//! deadline concludes the game as timed out rather than abandoned.

mod tic_tac_toe;

#[cfg(test)]
mod tests;

pub use tic_tac_toe::TicTacToe;

use crate::protocol::game::{GameKind, GameMove, GameSnapshot, TicTacToeSnapshot};
use crate::{GameError, GameId, ParticipantId, Timestamp};

/// Everything a game needs to start: a fresh identifier, two distinct
/// players in seat order, and the server times that bound the first turn.
///
/// The first seat belongs to the inviting participant and the second to the
/// invited participant who accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GameStart {
    game_id: GameId,
    players: [ParticipantId; 2],
    started_at: Timestamp,
    timeout_at: Timestamp,
}

impl GameStart {
    /// Returns the start of a game between two distinct players, or `None`
    /// when both seats name the same participant.
    #[must_use]
    pub fn new(
        game_id: GameId,
        players: [ParticipantId; 2],
        started_at: Timestamp,
        timeout_at: Timestamp,
    ) -> Option<Self> {
        let [first, second] = &players;
        (first != second).then_some(Self {
            game_id,
            players,
            started_at,
            timeout_at,
        })
    }

    /// Returns the server-generated game identifier.
    #[must_use]
    pub const fn game_id(&self) -> &GameId {
        &self.game_id
    }

    /// Returns the two distinct players in seat order.
    #[must_use]
    pub const fn players(&self) -> &[ParticipantId; 2] {
        &self.players
    }

    /// Returns when the server started the game.
    #[must_use]
    pub const fn started_at(&self) -> Timestamp {
        self.started_at
    }

    /// Returns when the game times out if no move is made.
    #[must_use]
    pub const fn timeout_at(&self) -> Timestamp {
        self.timeout_at
    }
}

/// The server times stamped on an accepted move.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MoveTiming {
    /// When the server accepted the move.
    pub moved_at: Timestamp,
    /// When the game times out if the following move is not made. A move
    /// that concludes the game leaves the previous deadline in place.
    pub timeout_at: Timestamp,
}

/// How a turn-based game starts and how the server reads and projects its
/// canonical state.
pub trait GameDefinition {
    /// The canonical server-side state of one game.
    type State;

    /// The protocol kind this definition implements.
    const KIND: GameKind;

    /// Returns the initial active state of a game. The game assigns any
    /// per-player attributes, such as marks, from the seat order.
    fn start(&self, start: GameStart) -> Self::State;

    /// Returns the two players in seat order.
    fn players<'state>(&self, state: &'state Self::State) -> [&'state ParticipantId; 2];

    /// Returns whether the game still accepts moves.
    fn is_active(&self, state: &Self::State) -> bool;

    /// Returns when the game times out if the next move is not made.
    fn timeout_at(&self, state: &Self::State) -> Timestamp;

    /// Returns the complete canonical state as sent in `game.state` and
    /// `game.finished`.
    fn snapshot(&self, state: &Self::State) -> GameSnapshot;
}

/// The play rules of a turn-based game.
///
/// The acting participant always comes from trusted, server-issued
/// connection state. Client claims about identity or turn are never
/// consulted. Every method returns a new state; a concluded game is
/// immutable.
pub trait TurnBasedGame: GameDefinition {
    /// A move request after protocol decoding.
    type Move;
    /// A typed move rejection.
    type Error;

    /// Validates `game_move` by `actor` against `state` and returns the next
    /// canonical state, stamped with `timing`. A rejected move leaves
    /// `state` unchanged.
    fn apply_move(
        &self,
        state: &Self::State,
        actor: &ParticipantId,
        game_move: Self::Move,
        timing: MoveTiming,
    ) -> Result<Self::State, Self::Error>;

    /// Returns the state after `actor` leaves the session or declines to
    /// continue at `now`. A concluded game, or one `actor` does not play, is
    /// returned unchanged.
    fn conclude_for_departure(
        &self,
        state: &Self::State,
        actor: &ParticipantId,
        now: Timestamp,
    ) -> Self::State;

    /// Returns the state after the game's deadline passes, timed out at
    /// `now`. A concluded game, or one whose deadline is after `now`, is
    /// returned unchanged.
    fn conclude_for_timeout(&self, state: &Self::State, now: Timestamp) -> Self::State;
}

/// One game held by a session, tagged by its kind.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GameInstance {
    /// A tic-tac-toe game.
    TicTacToe(TicTacToeSnapshot),
}

impl GameInstance {
    /// Starts a game of `kind`.
    #[must_use]
    pub fn start(kind: GameKind, start: GameStart) -> Self {
        match kind {
            GameKind::TicTacToe => Self::TicTacToe(TicTacToe.start(start)),
        }
    }

    /// Returns the game kind.
    #[must_use]
    pub const fn kind(&self) -> GameKind {
        match self {
            Self::TicTacToe(_) => TicTacToe::KIND,
        }
    }

    /// Returns the two players in seat order.
    #[must_use]
    pub fn players(&self) -> [&ParticipantId; 2] {
        match self {
            Self::TicTacToe(state) => TicTacToe.players(state),
        }
    }

    /// Returns whether `first` and `second` are this game's two players, in
    /// either seat.
    #[must_use]
    pub fn is_between(&self, first: &ParticipantId, second: &ParticipantId) -> bool {
        let [seat_one, seat_two] = self.players();
        (seat_one == first && seat_two == second) || (seat_one == second && seat_two == first)
    }

    /// Returns whether `participant_id` is one of the two players.
    #[must_use]
    pub fn is_player(&self, participant_id: &ParticipantId) -> bool {
        self.players().contains(&participant_id)
    }

    /// Returns whether the game's status still accepts moves. See
    /// [`GameInstance::is_active_at`] for the deadline.
    #[must_use]
    pub fn is_active(&self) -> bool {
        match self {
            Self::TicTacToe(state) => TicTacToe.is_active(state),
        }
    }

    /// Returns when the game times out if the next move is not made.
    #[must_use]
    pub fn timeout_at(&self) -> Timestamp {
        match self {
            Self::TicTacToe(state) => TicTacToe.timeout_at(state),
        }
    }

    /// Returns whether the game accepts moves at `now`: its status is active
    /// and its deadline has not passed.
    #[must_use]
    pub fn is_active_at(&self, now: Timestamp) -> bool {
        self.is_active() && now < self.timeout_at()
    }

    /// Validates `game_move` by `actor` and returns the next state.
    ///
    /// An actor who is not one of the players fails with
    /// [`GameError::NotAPlayer`] first, whatever the game's state. A game
    /// that is not active at `timing.moved_at` then fails with
    /// [`GameError::InactiveGame`] before any rule of the game is checked.
    /// A rejected move leaves the game unchanged.
    pub fn apply_move(
        &self,
        actor: &ParticipantId,
        game_move: &GameMove,
        timing: MoveTiming,
    ) -> Result<Self, GameError> {
        if !self.is_player(actor) {
            return Err(GameError::NotAPlayer);
        }
        if !self.is_active_at(timing.moved_at) {
            return Err(GameError::InactiveGame);
        }
        match (self, game_move) {
            (Self::TicTacToe(state), GameMove::TicTacToe(game_move)) => TicTacToe
                .apply_move(state, actor, game_move.clone(), timing)
                .map(Self::TicTacToe),
        }
    }

    /// Returns the game after `actor` leaves the session or declines to
    /// continue at `now`.
    ///
    /// An active game is abandoned by `actor`, unless its deadline has
    /// already passed at `now`, in which case it times out instead. A
    /// concluded game, or one `actor` does not play, is returned unchanged.
    #[must_use]
    pub fn conclude_for_departure(&self, actor: &ParticipantId, now: Timestamp) -> Self {
        if now >= self.timeout_at() {
            return self.conclude_for_timeout(now);
        }
        match self {
            Self::TicTacToe(state) => {
                Self::TicTacToe(TicTacToe.conclude_for_departure(state, actor, now))
            }
        }
    }

    /// Returns the game timed out at `now` once its deadline has passed. A
    /// concluded game, or one whose deadline is after `now`, is returned
    /// unchanged.
    #[must_use]
    pub fn conclude_for_timeout(&self, now: Timestamp) -> Self {
        match self {
            Self::TicTacToe(state) => Self::TicTacToe(TicTacToe.conclude_for_timeout(state, now)),
        }
    }

    /// Returns the complete canonical state.
    #[must_use]
    pub fn snapshot(&self) -> GameSnapshot {
        match self {
            Self::TicTacToe(state) => TicTacToe.snapshot(state),
        }
    }
}
