//! Builders for canonical protocol values used by unit tests.

use skeleton_core::identity::{validate_display_name, DisplayName, NamePolicy};
use skeleton_core::protocol::chat::{ChatMessageSnapshot, MessageContent};
use skeleton_core::protocol::game::{
    GameInvitationSnapshot, GameKind, GamePlayer, GameStatus, Mark, TicTacToeSnapshot,
};
use skeleton_core::protocol::presence::{ConnectionStatus, ParticipantRole, ParticipantSnapshot};
use skeleton_core::{GameId, InvitationId, JoinRequestId, MessageId, ParticipantId, Timestamp};

pub(crate) type TestResult = Result<(), Box<dyn std::error::Error>>;
type Built<T> = Result<T, Box<dyn std::error::Error>>;

/// Returns a 32-digit identifier body whose leading digits are `number`, so
/// short participant-ID suffixes differ.
fn digits(number: u64) -> String {
    format!("{:0<32}", format!("{number:x}"))
}

pub(crate) fn participant(number: u64) -> Built<ParticipantId> {
    Ok(ParticipantId::parse(format!("par_{}", digits(number)))?)
}

pub(crate) fn join_request(number: u64) -> Built<JoinRequestId> {
    Ok(JoinRequestId::parse(format!("jrq_{}", digits(number)))?)
}

pub(crate) fn invitation_id(number: u64) -> Built<InvitationId> {
    Ok(InvitationId::parse(format!("inv_{}", digits(number)))?)
}

pub(crate) fn game_id(number: u64) -> Built<GameId> {
    Ok(GameId::parse(format!("gam_{}", digits(number)))?)
}

pub(crate) fn name(raw: &str) -> Built<DisplayName> {
    Ok(validate_display_name(raw, &NamePolicy::DEFAULT)?)
}

pub(crate) fn snapshot(
    number: u64,
    display_name: &str,
    role: ParticipantRole,
    connection: ConnectionStatus,
) -> Built<ParticipantSnapshot> {
    Ok(ParticipantSnapshot {
        participant_id: participant(number)?,
        display_name: name(display_name)?,
        role,
        connection,
    })
}

/// Builds message `number` from participant 1 at `timestamp` with `sequence`.
pub(crate) fn message(number: u64, timestamp: u64, sequence: u64) -> Built<ChatMessageSnapshot> {
    sent_by(number, timestamp, sequence, 1, "brave-otter-42", "hello")
}

pub(crate) fn sent_by(
    number: u64,
    timestamp: u64,
    sequence: u64,
    sender: u64,
    sender_name: &str,
    content: &str,
) -> Built<ChatMessageSnapshot> {
    Ok(ChatMessageSnapshot {
        message_id: MessageId::parse(format!("msg_{}", digits(number)))?,
        sender_id: participant(sender)?,
        sender_name: name(sender_name)?,
        content: MessageContent::new(content),
        server_timestamp: Timestamp::from_unix_millis(timestamp),
        sequence,
    })
}

pub(crate) fn invitation(
    number: u64,
    inviter: &ParticipantId,
    invitee: &ParticipantId,
) -> Built<GameInvitationSnapshot> {
    Ok(GameInvitationSnapshot {
        invitation_id: invitation_id(number)?,
        game: GameKind::TicTacToe,
        inviter_id: inviter.clone(),
        invitee_id: invitee.clone(),
        expires_at: Timestamp::from_unix_millis(60_000),
    })
}

pub(crate) fn tic_tac_toe(
    number: u64,
    x: &ParticipantId,
    o: &ParticipantId,
) -> Built<TicTacToeSnapshot> {
    Ok(TicTacToeSnapshot {
        game_id: game_id(number)?,
        players: [
            GamePlayer {
                participant_id: x.clone(),
                mark: Mark::X,
            },
            GamePlayer {
                participant_id: o.clone(),
                mark: Mark::O,
            },
        ],
        board: [None; 9],
        turn: x.clone(),
        status: GameStatus::Active,
        updated_at: Timestamp::from_unix_millis(1_000),
        timeout_at: Timestamp::from_unix_millis(61_000),
    })
}
