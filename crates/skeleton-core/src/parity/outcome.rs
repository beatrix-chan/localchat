//! Normalized logical outcomes and their comparison.
//!
//! A product adapter reduces canonical server events into its own view
//! state. The parity harness compares only what every product must show:
//! participants, connection, chat, games, the transfer capability, and the
//! typed error. Interface details such as cursor position, scroll offset,
//! status wording, or DOM state are left out.

use super::catalog::CanonicalCase;
use crate::protocol::game::{GameStatus, Mark, TicTacToeSnapshot};
use crate::protocol::presence::{ConnectionStatus, ParticipantRole};
use crate::{ErrorCode, ParticipantId, Realm};
use std::fmt;

/// A stable stand-in for a participant identifier in the canonical catalog.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Alias {
    /// The catalog's host participant.
    Host,
    /// The catalog's guest participant.
    Guest,
    /// An identifier the catalog does not use.
    Other,
}

impl Alias {
    /// Returns the alias of a catalog participant identifier.
    #[must_use]
    pub fn of(participant_id: &ParticipantId) -> Self {
        match participant_id.as_str() {
            super::catalog::HOST => Self::Host,
            super::catalog::GUEST => Self::Guest,
            _ => Self::Other,
        }
    }
}

/// Whether the product's connection to its server is usable.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NormalizedConnection {
    /// Commands can be sent.
    Connected,
    /// Offline, connecting, reconnecting, or closed.
    NotConnected,
}

/// One participant as listed in Participants.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedParticipant {
    /// The participant's catalog alias.
    pub alias: Alias,
    /// The displayed name.
    pub display_name: String,
    /// The displayed role.
    pub role: ParticipantRole,
    /// The displayed connection status.
    pub connection: ConnectionStatus,
}

/// The session the product shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedSession {
    /// The realm of the shown session.
    pub realm: Realm,
    /// The local participant's alias.
    pub own: Alias,
    /// Whether the product treats the local participant as host.
    pub is_host: bool,
    /// Whether the PIN is shown.
    pub pin_shown: bool,
    /// Participants, sorted by alias.
    pub participants: Vec<NormalizedParticipant>,
    /// Display names of pending join requests, sorted.
    pub pending_joins: Vec<String>,
    /// Whether the server advertises file transfer.
    pub file_transfer: bool,
}

/// One chat message, in displayed order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedMessage {
    /// The sender's alias.
    pub sender: Alias,
    /// The sender name shown with the message.
    pub sender_name: String,
    /// The message text.
    pub content: String,
    /// The server-assigned sequence number.
    pub sequence: u64,
}

/// One pending game invitation, in displayed order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NormalizedInvitation {
    /// The inviting participant.
    pub inviter: Alias,
    /// The invited participant.
    pub invitee: Alias,
}

/// A game's status with aliases in place of identifiers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NormalizedGameStatus {
    /// The game accepts moves.
    Active,
    /// A player completed `line`.
    Won {
        /// The winner.
        winner: Alias,
        /// The completed line.
        line: [u8; 3],
    },
    /// The board is full without a line.
    Drawn,
    /// A player abandoned the game.
    Abandoned {
        /// The participant who abandoned it.
        by: Alias,
    },
    /// The game timed out.
    TimedOut,
}

/// The shown tic-tac-toe game.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedGame {
    /// The player with `X`.
    pub x: Alias,
    /// The player with `O`.
    pub o: Alias,
    /// Cells 0 through 8 as `X`, `O`, or `.`.
    pub board: String,
    /// The player whose turn it is.
    pub turn: Alias,
    /// The status.
    pub status: NormalizedGameStatus,
}

impl NormalizedGame {
    /// Normalizes a canonical tic-tac-toe snapshot.
    #[must_use]
    pub fn from_snapshot(game: &TicTacToeSnapshot) -> Self {
        let player = |mark: Mark| {
            game.players
                .iter()
                .find(|player| player.mark == mark)
                .map_or(Alias::Other, |player| Alias::of(&player.participant_id))
        };
        let board = game
            .board
            .iter()
            .map(|cell| match cell {
                Some(Mark::X) => 'X',
                Some(Mark::O) => 'O',
                None => '.',
            })
            .collect();
        let status = match &game.status {
            GameStatus::Active => NormalizedGameStatus::Active,
            GameStatus::Won { winner_id, line } => NormalizedGameStatus::Won {
                winner: Alias::of(winner_id),
                line: line.cells(),
            },
            GameStatus::Drawn => NormalizedGameStatus::Drawn,
            GameStatus::Abandoned { participant_id } => NormalizedGameStatus::Abandoned {
                by: Alias::of(participant_id),
            },
            GameStatus::TimedOut => NormalizedGameStatus::TimedOut,
        };
        Self {
            x: player(Mark::X),
            o: player(Mark::O),
            board,
            turn: Alias::of(&game.turn),
            status,
        }
    }
}

/// Everything a product must show after a canonical case, normalized.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedOutcome {
    /// The connection state.
    pub connection: NormalizedConnection,
    /// The shown session, if any.
    pub session: Option<NormalizedSession>,
    /// The chat history, in displayed order.
    pub chat: Vec<NormalizedMessage>,
    /// Pending invitations involving the local participant.
    pub invitations: Vec<NormalizedInvitation>,
    /// The shown game, if any.
    pub game: Option<NormalizedGame>,
    /// The typed error code of the current status, if it shows one.
    pub error: Option<ErrorCode>,
}

impl NormalizedOutcome {
    /// The outcome of a product that shows no session and no error.
    #[must_use]
    pub const fn idle() -> Self {
        Self {
            connection: NormalizedConnection::NotConnected,
            session: None,
            chat: Vec::new(),
            invitations: Vec::new(),
            game: None,
            error: None,
        }
    }

    /// Sorts the unordered collections so adapters may list participants
    /// and pending joins in any order.
    #[must_use]
    pub fn canonicalized(mut self) -> Self {
        if let Some(session) = &mut self.session {
            session
                .participants
                .sort_by_key(|participant| participant.alias);
            session.pending_joins.sort();
        }
        self
    }
}

/// The part of an outcome a mismatch is recorded against.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum OutcomeArea {
    /// Realm, local participant, host status, and PIN visibility.
    Session,
    /// Participants and pending join requests.
    Participants,
    /// The connection state.
    Connection,
    /// Chat history.
    Chat,
    /// Invitations and the shown game.
    Game,
    /// The advertised file-transfer capability.
    TransferCapability,
    /// The typed error shown to the user.
    Error,
}

impl OutcomeArea {
    /// Returns a stable label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Participants => "participants",
            Self::Connection => "connection",
            Self::Chat => "chat",
            Self::Game => "game",
            Self::TransferCapability => "transfer_capability",
            Self::Error => "error",
        }
    }
}

/// One area where a product's outcome differs from the approved outcome.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mismatch {
    /// The case that produced it.
    pub case: &'static str,
    /// The area that differs.
    pub area: OutcomeArea,
    /// The approved value, formatted for review.
    pub expected: String,
    /// The product's value, formatted for review.
    pub actual: String,
}

fn session_part(outcome: &NormalizedOutcome) -> Option<(Realm, Alias, bool, bool)> {
    outcome.session.as_ref().map(|session| {
        (
            session.realm,
            session.own,
            session.is_host,
            session.pin_shown,
        )
    })
}

fn participants_part(outcome: &NormalizedOutcome) -> Option<(&[NormalizedParticipant], &[String])> {
    outcome.session.as_ref().map(|session| {
        (
            session.participants.as_slice(),
            session.pending_joins.as_slice(),
        )
    })
}

fn transfer_part(outcome: &NormalizedOutcome) -> Option<bool> {
    outcome
        .session
        .as_ref()
        .map(|session| session.file_transfer)
}

/// Returns every area where `actual` differs from `expected`. Both are
/// canonicalized first.
#[must_use]
pub fn compare(
    case: &'static str,
    expected: &NormalizedOutcome,
    actual: &NormalizedOutcome,
) -> Vec<Mismatch> {
    let expected = expected.clone().canonicalized();
    let actual = actual.clone().canonicalized();
    let mut mismatches = Vec::new();
    let mut check = |area: OutcomeArea, left: String, right: String| {
        if left != right {
            mismatches.push(Mismatch {
                case,
                area,
                expected: left,
                actual: right,
            });
        }
    };
    check(
        OutcomeArea::Session,
        format!("{:?}", session_part(&expected)),
        format!("{:?}", session_part(&actual)),
    );
    check(
        OutcomeArea::Participants,
        format!("{:?}", participants_part(&expected)),
        format!("{:?}", participants_part(&actual)),
    );
    check(
        OutcomeArea::Connection,
        format!("{:?}", expected.connection),
        format!("{:?}", actual.connection),
    );
    check(
        OutcomeArea::Chat,
        format!("{:?}", expected.chat),
        format!("{:?}", actual.chat),
    );
    check(
        OutcomeArea::Game,
        format!("{:?} {:?}", expected.invitations, expected.game),
        format!("{:?} {:?}", actual.invitations, actual.game),
    );
    check(
        OutcomeArea::TransferCapability,
        format!("{:?}", transfer_part(&expected)),
        format!("{:?}", transfer_part(&actual)),
    );
    check(
        OutcomeArea::Error,
        format!("{:?}", expected.error),
        format!("{:?}", actual.error),
    );
    mismatches
}

/// The result of running the canonical catalog through one product.
#[derive(Clone, Debug)]
pub struct ParityReport {
    product: &'static str,
    realm: Realm,
    cases: usize,
    mismatches: Vec<Mismatch>,
}

impl ParityReport {
    /// Starts a report for `product`, which serves `realm`.
    #[must_use]
    pub const fn new(product: &'static str, realm: Realm) -> Self {
        Self {
            product,
            realm,
            cases: 0,
            mismatches: Vec::new(),
        }
    }

    /// Records the product's outcome for `case`.
    pub fn record(&mut self, case: &CanonicalCase, actual: &NormalizedOutcome) {
        self.cases += 1;
        self.mismatches
            .extend(compare(case.name, &case.expected, actual));
    }

    /// Returns the number of recorded cases.
    #[must_use]
    pub const fn cases(&self) -> usize {
        self.cases
    }

    /// Returns every recorded mismatch.
    #[must_use]
    pub fn mismatches(&self) -> &[Mismatch] {
        &self.mismatches
    }

    /// Returns whether every recorded case matched its approved outcome.
    #[must_use]
    pub fn is_conforming(&self) -> bool {
        self.mismatches.is_empty()
    }
}

impl fmt::Display for ParityReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            formatter,
            "{} ({}): {} cases, {} mismatches",
            self.product,
            self.realm,
            self.cases,
            self.mismatches.len()
        )?;
        for mismatch in &self.mismatches {
            writeln!(
                formatter,
                "- {} / {}: expected {}, got {}",
                mismatch.case,
                mismatch.area.as_str(),
                mismatch.expected,
                mismatch.actual
            )?;
        }
        Ok(())
    }
}
