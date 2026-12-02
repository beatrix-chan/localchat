//! Game family: invitations, moves, and canonical game state.
//!
//! Moves and snapshots are tagged by a `game` field, so a new turn-based game
//! adds a variant here without changing chat or any other family.

use super::catalog::EventType;
use crate::{GameId, InvitationId, ParticipantId, Timestamp};
use serde::{de, Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// A turn-based game the protocol supports.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GameKind {
    /// Two-player tic-tac-toe on a three-by-three board.
    TicTacToe,
}

/// A tic-tac-toe mark.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Mark {
    /// The `X` mark.
    X,
    /// The `O` mark.
    O,
}

/// One player and the mark the server assigned to them.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct GamePlayer {
    /// The player's participant identifier.
    pub participant_id: ParticipantId,
    /// The player's mark.
    pub mark: Mark,
}

/// One of the eight tic-tac-toe winning lines, as ascending cell indexes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct WinningLine([u8; 3]);

impl WinningLine {
    /// Every winning line: rows, columns, then diagonals.
    pub const ALL: [Self; 8] = [
        Self([0, 1, 2]),
        Self([3, 4, 5]),
        Self([6, 7, 8]),
        Self([0, 3, 6]),
        Self([1, 4, 7]),
        Self([2, 5, 8]),
        Self([0, 4, 8]),
        Self([2, 4, 6]),
    ];

    /// Returns the winning line with exactly these cells, if any.
    #[must_use]
    pub fn new(cells: [u8; 3]) -> Option<Self> {
        Self::ALL.into_iter().find(|line| line.0 == cells)
    }

    /// Returns the line's cell indexes.
    #[must_use]
    pub const fn cells(self) -> [u8; 3] {
        self.0
    }
}

impl<'de> Deserialize<'de> for WinningLine {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let cells = <[u8; 3]>::deserialize(deserializer)?;
        Self::new(cells).ok_or_else(|| de::Error::custom("not a tic-tac-toe winning line"))
    }
}

/// A game's canonical status. On the wire the variant is the `status` field.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum GameStatus {
    /// The game accepts moves.
    Active,
    /// One player completed a winning line.
    Won {
        /// The winning participant.
        winner_id: ParticipantId,
        /// The completed line.
        line: WinningLine,
    },
    /// Every cell is occupied and no line was completed.
    Drawn,
    /// A player left or declined to continue.
    Abandoned {
        /// The participant who abandoned the game.
        participant_id: ParticipantId,
    },
    /// The configured game timeout elapsed.
    TimedOut,
}

impl GameStatus {
    /// Returns whether the game has concluded.
    #[must_use]
    pub const fn is_concluded(&self) -> bool {
        !matches!(self, Self::Active)
    }
}

/// The complete canonical state of one tic-tac-toe game.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct TicTacToeSnapshot {
    /// The server-generated game identifier.
    pub game_id: GameId,
    /// The two players and their distinct marks.
    pub players: [GamePlayer; 2],
    /// Cells 0 through 8 in row-major order.
    pub board: [Option<Mark>; 9],
    /// The participant who owns the current turn.
    pub turn: ParticipantId,
    /// The canonical status, flattened into `status` and its fields.
    #[serde(flatten)]
    pub status: GameStatus,
    /// When the server last changed this game.
    pub updated_at: Timestamp,
    /// When the game times out if no move is made.
    pub timeout_at: Timestamp,
}

/// The canonical state of one game, tagged by its `game` kind.
///
/// Also the payload of `game.state` and `game.finished`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "game", rename_all = "snake_case")]
pub enum GameSnapshot {
    /// A tic-tac-toe game.
    TicTacToe(TicTacToeSnapshot),
}

impl GameSnapshot {
    /// Returns the game kind.
    #[must_use]
    pub const fn kind(&self) -> GameKind {
        match self {
            Self::TicTacToe(_) => GameKind::TicTacToe,
        }
    }
}

/// An invitation awaiting the invitee's answer.
///
/// Also the payload of `game.invited`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct GameInvitationSnapshot {
    /// The server-generated invitation identifier.
    pub invitation_id: InvitationId,
    /// The game being offered.
    pub game: GameKind,
    /// The inviting participant.
    pub inviter_id: ParticipantId,
    /// The invited participant.
    pub invitee_id: ParticipantId,
    /// When the invitation stops accepting answers.
    pub expires_at: Timestamp,
}

/// `game.invite`: invites another participant to a game.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct GameInvite {
    /// The game being offered.
    pub game: GameKind,
    /// The participant being invited.
    pub invitee_id: ParticipantId,
}

/// A reference to one invitation. Used by `game.accept`, `game.decline`,
/// `game.declined`, and `game.invite_expired`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct InvitationReference {
    /// The referenced invitation.
    pub invitation_id: InvitationId,
}

/// A tic-tac-toe move request.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct TicTacToeMove {
    /// The game being played.
    pub game_id: GameId,
    /// The requested cell. Any integer decodes; the server authority rejects
    /// values outside 0 through 8 with `CELL_OUT_OF_RANGE`.
    pub cell: i64,
}

/// `game.move`: a move request, tagged by its `game` kind.
///
/// The acting player comes from server-issued connection state, never from
/// the payload.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "game", rename_all = "snake_case")]
pub enum GameMove {
    /// A tic-tac-toe move.
    TicTacToe(TicTacToeMove),
}

impl GameMove {
    /// Returns the game kind.
    #[must_use]
    pub const fn kind(&self) -> GameKind {
        match self {
            Self::TicTacToe(_) => GameKind::TicTacToe,
        }
    }

    /// Returns the game being played.
    #[must_use]
    pub const fn game_id(&self) -> &GameId {
        match self {
            Self::TicTacToe(game_move) => &game_move.game_id,
        }
    }
}

/// `game.leave`: the sender declines continued participation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct GameLeave {
    /// The game being left.
    pub game_id: GameId,
}

/// Game commands. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum GameCommand {
    /// `game.invite`
    Invite(GameInvite),
    /// `game.accept`
    Accept(InvitationReference),
    /// `game.decline`
    Decline(InvitationReference),
    /// `game.move`
    Move(GameMove),
    /// `game.leave`
    Leave(GameLeave),
}

impl GameCommand {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Invite(_) => EventType::GameInvite,
            Self::Accept(_) => EventType::GameAccept,
            Self::Decline(_) => EventType::GameDecline,
            Self::Move(_) => EventType::GameMove,
            Self::Leave(_) => EventType::GameLeave,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::GameInvite => serde_json::from_value(payload).map(Self::Invite),
            EventType::GameAccept => serde_json::from_value(payload).map(Self::Accept),
            EventType::GameDecline => serde_json::from_value(payload).map(Self::Decline),
            EventType::GameMove => serde_json::from_value(payload).map(Self::Move),
            EventType::GameLeave => serde_json::from_value(payload).map(Self::Leave),
            _ => return None,
        })
    }
}

/// Game broadcasts. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum GameEvent {
    /// `game.invited`
    Invited(GameInvitationSnapshot),
    /// `game.declined`
    Declined(InvitationReference),
    /// `game.invite_expired`
    InviteExpired(InvitationReference),
    /// `game.state`
    State(GameSnapshot),
    /// `game.finished`
    Finished(GameSnapshot),
}

impl GameEvent {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Invited(_) => EventType::GameInvited,
            Self::Declined(_) => EventType::GameDeclined,
            Self::InviteExpired(_) => EventType::GameInviteExpired,
            Self::State(_) => EventType::GameState,
            Self::Finished(_) => EventType::GameFinished,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::GameInvited => serde_json::from_value(payload).map(Self::Invited),
            EventType::GameDeclined => serde_json::from_value(payload).map(Self::Declined),
            EventType::GameInviteExpired => {
                serde_json::from_value(payload).map(Self::InviteExpired)
            }
            EventType::GameState => serde_json::from_value(payload).map(Self::State),
            EventType::GameFinished => serde_json::from_value(payload).map(Self::Finished),
            _ => return None,
        })
    }
}
