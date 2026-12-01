//! Test-only sample events: one per catalog entry, with valid envelopes.

use super::catalog::{Correlation, EventType, SessionScope};
use super::chat::{
    ChatCommand, ChatDeleted, ChatEvent, ChatHistory, ChatMessageSnapshot, ChatSend, MessageContent,
};
use super::envelope::Envelope;
use super::event::{ClientEvent, ProtocolEvent, ServerEvent};
use super::game::{
    GameCommand, GameEvent, GameInvitationSnapshot, GameInvite, GameKind, GameLeave, GameMove,
    GamePlayer, GameSnapshot, GameStatus, InvitationReference, Mark, TicTacToeMove,
    TicTacToeSnapshot, WinningLine,
};
use super::identity::{
    IdentityCommand, IdentityCurrent, IdentityEvent, IdentityGet, IdentitySet, IdentityUpdated,
    RequestedDisplayName,
};
use super::presence::{
    ConnectionStatus, ParticipantLeft, ParticipantRole, ParticipantSnapshot, PendingJoinSnapshot,
    PresenceEvent, PresenceSnapshot,
};
use super::session::{
    JoinDecision, SessionCapabilities, SessionClose, SessionClosed, SessionCommand, SessionCreate,
    SessionCreated, SessionEvent, SessionJoin, SessionJoinPending, SessionJoined, SessionLeave,
    SessionReconnect, SessionSnapshot,
};
use super::system::{ServerShutdown, SessionExpired, SystemEvent};
use super::transfer::{
    FileAuthorized, FileComplete, FileFailed, FileProgress, FileReady, FileRequest,
    FileRequestReceived, FileRequested, RelativeUrlPath, Sha256Digest, TransferCommand,
    TransferEvent, TransferFailureReason, TransferReference,
};
use crate::identity::{validate_display_name, DisplayName, NamePolicy};
use crate::{
    DomainError, GameId, InvitationId, JoinRequestId, MessageId, ParticipantId, Pin, Realm,
    ReconnectCredential, RequestId, SessionError, SessionId, Timestamp, TransferId, UploadToken,
};

pub(crate) type FixtureResult<T> = Result<T, Box<dyn std::error::Error>>;

pub(crate) const SESSION: &str = "ses_000102030405060708090a0b0c0d0e0f";
pub(crate) const REQUEST: &str = "req_101112131415161718191a1b1c1d1e1f";
pub(crate) const HOST: &str = "par_202122232425262728292a2b2c2d2e2f";
pub(crate) const GUEST: &str = "par_303132333435363738393a3b3c3d3e3f";
pub(crate) const GAME: &str = "gam_404142434445464748494a4b4c4d4e4f";
pub(crate) const PIN: &str = "004217";
pub(crate) const RECONNECT: &str = "reconnect-credential-sentinel";
pub(crate) const UPLOAD_TOKEN: &str = "upload-token-sentinel";
const JOIN_REQUEST: &str = "jrq_505152535455565758595a5b5c5d5e5f";
const INVITATION: &str = "inv_606162636465666768696a6b6c6d6e6f";
const TRANSFER: &str = "trn_707172737475767778797a7b7c7d7e7f";
const MESSAGE: &str = "msg_808182838485868788898a8b8c8d8e8f";
const DIGEST: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

pub(crate) fn session_id() -> FixtureResult<SessionId> {
    Ok(SessionId::parse(SESSION)?)
}

pub(crate) fn request_id() -> FixtureResult<RequestId> {
    Ok(RequestId::parse(REQUEST)?)
}

fn host() -> FixtureResult<ParticipantId> {
    Ok(ParticipantId::parse(HOST)?)
}

fn guest() -> FixtureResult<ParticipantId> {
    Ok(ParticipantId::parse(GUEST)?)
}

fn name(value: &str) -> FixtureResult<DisplayName> {
    Ok(validate_display_name(value, &NamePolicy::DEFAULT)?)
}

fn transfer() -> FixtureResult<TransferReference> {
    Ok(TransferReference {
        transfer_id: TransferId::parse(TRANSFER)?,
    })
}

fn invitation() -> FixtureResult<InvitationReference> {
    Ok(InvitationReference {
        invitation_id: InvitationId::parse(INVITATION)?,
    })
}

fn pending_join() -> FixtureResult<PendingJoinSnapshot> {
    Ok(PendingJoinSnapshot {
        join_request_id: JoinRequestId::parse(JOIN_REQUEST)?,
        display_name: name("brisk-heron-42")?,
    })
}

fn host_participant() -> FixtureResult<ParticipantSnapshot> {
    Ok(ParticipantSnapshot {
        participant_id: host()?,
        display_name: name("calm-otter-07")?,
        role: ParticipantRole::Host,
        connection: ConnectionStatus::Connected,
    })
}

fn presence() -> FixtureResult<PresenceSnapshot> {
    Ok(PresenceSnapshot {
        participants: vec![
            host_participant()?,
            ParticipantSnapshot {
                participant_id: guest()?,
                display_name: name("calm-otter-07")?,
                role: ParticipantRole::Member,
                connection: ConnectionStatus::GracePeriod,
            },
        ],
        pending_joins: vec![pending_join()?],
    })
}

fn snapshot() -> FixtureResult<SessionSnapshot> {
    Ok(SessionSnapshot {
        realm: Realm::LocalNetwork,
        capabilities: SessionCapabilities::default(),
        presence: presence()?,
    })
}

fn message() -> FixtureResult<ChatMessageSnapshot> {
    Ok(ChatMessageSnapshot {
        message_id: MessageId::parse(MESSAGE)?,
        sender_id: host()?,
        sender_name: name("calm-otter-07")?,
        content: MessageContent::new("hello, nearby friends"),
        server_timestamp: Timestamp::from_unix_millis(1_764_420_000_000),
        sequence: 7,
    })
}

/// A tic-tac-toe snapshot with the board X . O / . X . / . . . and `status`.
pub(crate) fn tic_tac_toe(status: GameStatus) -> FixtureResult<GameSnapshot> {
    Ok(GameSnapshot::TicTacToe(TicTacToeSnapshot {
        game_id: GameId::parse(GAME)?,
        players: [
            GamePlayer {
                participant_id: host()?,
                mark: Mark::X,
            },
            GamePlayer {
                participant_id: guest()?,
                mark: Mark::O,
            },
        ],
        board: [
            Some(Mark::X),
            None,
            Some(Mark::O),
            None,
            Some(Mark::X),
            None,
            None,
            None,
            None,
        ],
        turn: guest()?,
        status,
        updated_at: Timestamp::from_unix_millis(1_764_420_001_000),
        timeout_at: Timestamp::from_unix_millis(1_764_420_061_000),
    }))
}

pub(crate) fn won_status() -> FixtureResult<GameStatus> {
    Ok(GameStatus::Won {
        winner_id: host()?,
        line: WinningLine::new([0, 4, 8]).ok_or("winning line")?,
    })
}

fn digest() -> FixtureResult<Sha256Digest> {
    Ok(Sha256Digest::parse_hex(DIGEST)?)
}

/// One sample command for every client-to-server catalog entry.
pub(crate) fn client_events() -> FixtureResult<Vec<ClientEvent>> {
    let display_name = RequestedDisplayName::new("calm-otter-07");
    Ok(vec![
        IdentityCommand::Get(IdentityGet {}).into(),
        IdentityCommand::Set(IdentitySet {
            display_name: display_name.clone(),
        })
        .into(),
        SessionCommand::Create(SessionCreate {
            realm: Realm::LocalNetwork,
            display_name: display_name.clone(),
        })
        .into(),
        SessionCommand::Join(SessionJoin {
            realm: Realm::HostedWeb,
            pin: Pin::new(PIN)?,
            display_name,
        })
        .into(),
        SessionCommand::Reconnect(SessionReconnect {
            realm: Realm::LocalNetwork,
            reconnect_credential: ReconnectCredential::new(RECONNECT)?,
        })
        .into(),
        SessionCommand::ApproveJoin(JoinDecision {
            join_request_id: JoinRequestId::parse(JOIN_REQUEST)?,
        })
        .into(),
        SessionCommand::RejectJoin(JoinDecision {
            join_request_id: JoinRequestId::parse(JOIN_REQUEST)?,
        })
        .into(),
        SessionCommand::Leave(SessionLeave {}).into(),
        SessionCommand::Close(SessionClose {}).into(),
        ChatCommand::Send(ChatSend {
            content: MessageContent::new("hello, nearby friends"),
        })
        .into(),
        GameCommand::Invite(GameInvite {
            game: GameKind::TicTacToe,
            invitee_id: guest()?,
        })
        .into(),
        GameCommand::Accept(invitation()?).into(),
        GameCommand::Decline(invitation()?).into(),
        GameCommand::Move(GameMove::TicTacToe(TicTacToeMove {
            game_id: GameId::parse(GAME)?,
            cell: 4,
        }))
        .into(),
        GameCommand::Leave(GameLeave {
            game_id: GameId::parse(GAME)?,
        })
        .into(),
        TransferCommand::Request(FileRequest {
            receiver_id: guest()?,
            file_name: "holiday-photo.jpg".to_owned(),
            content_type: "image/jpeg".to_owned(),
            size_bytes: 2_457_600,
            sha256: Some(digest()?),
        })
        .into(),
        TransferCommand::Accept(transfer()?).into(),
        TransferCommand::Reject(transfer()?).into(),
        TransferCommand::Cancel(transfer()?).into(),
    ])
}

/// One sample event for every server-to-client catalog entry. The
/// `system.error` payload carries the fixture request identifier only when
/// `correlated` is set.
pub(crate) fn server_events(correlated: bool) -> FixtureResult<Vec<ServerEvent>> {
    let error_request = if correlated {
        Some(request_id()?)
    } else {
        None
    };
    let expires_at = Timestamp::from_unix_millis(1_764_420_300_000);
    let transfer_id = TransferId::parse(TRANSFER)?;
    Ok(vec![
        IdentityEvent::Current(IdentityCurrent {
            participant_id: host()?,
            display_name: name("calm-otter-07")?,
        })
        .into(),
        IdentityEvent::Updated(IdentityUpdated {
            participant_id: guest()?,
            display_name: name("quiet-lynx-99")?,
        })
        .into(),
        SessionEvent::Created(SessionCreated {
            participant_id: host()?,
            pin: Pin::new(PIN)?,
            reconnect_credential: ReconnectCredential::new(RECONNECT)?,
            session: snapshot()?,
        })
        .into(),
        SessionEvent::JoinPending(SessionJoinPending {
            join_request_id: JoinRequestId::parse(JOIN_REQUEST)?,
        })
        .into(),
        SessionEvent::JoinRequest(pending_join()?).into(),
        SessionEvent::Joined(SessionJoined {
            participant_id: guest()?,
            reconnect_credential: ReconnectCredential::new(RECONNECT)?,
            restored: true,
            session: SessionSnapshot {
                realm: Realm::HostedWeb,
                capabilities: SessionCapabilities {
                    file_transfer: true,
                },
                presence: PresenceSnapshot {
                    participants: vec![host_participant()?],
                    pending_joins: Vec::new(),
                },
            },
        })
        .into(),
        SessionEvent::Snapshot(snapshot()?).into(),
        SessionEvent::Closed(SessionClosed {}).into(),
        PresenceEvent::Update(presence()?).into(),
        PresenceEvent::ParticipantJoined(host_participant()?).into(),
        PresenceEvent::ParticipantLeft(ParticipantLeft {
            participant_id: guest()?,
        })
        .into(),
        ChatEvent::Sent(message()?).into(),
        ChatEvent::History(ChatHistory {
            messages: vec![message()?],
        })
        .into(),
        ChatEvent::Deleted(ChatDeleted {
            message_ids: vec![MessageId::parse(MESSAGE)?],
        })
        .into(),
        GameEvent::Invited(GameInvitationSnapshot {
            invitation_id: InvitationId::parse(INVITATION)?,
            game: GameKind::TicTacToe,
            inviter_id: host()?,
            invitee_id: guest()?,
            expires_at,
        })
        .into(),
        GameEvent::Declined(invitation()?).into(),
        GameEvent::InviteExpired(invitation()?).into(),
        GameEvent::State(tic_tac_toe(GameStatus::Active)?).into(),
        GameEvent::Finished(tic_tac_toe(won_status()?)?).into(),
        TransferEvent::Requested(FileRequested {
            transfer_id: transfer_id.clone(),
            receiver_id: guest()?,
            expires_at,
        })
        .into(),
        TransferEvent::RequestReceived(FileRequestReceived {
            transfer_id: transfer_id.clone(),
            sender_id: host()?,
            file_name: "holiday-photo.jpg".to_owned(),
            content_type: "image/jpeg".to_owned(),
            size_bytes: 2_457_600,
            sha256: Some(digest()?),
            expires_at,
        })
        .into(),
        TransferEvent::Authorized(FileAuthorized {
            transfer_id: transfer_id.clone(),
            upload_url: RelativeUrlPath::parse(format!("/api/transfers/{TRANSFER}/upload"))?,
            upload_token: UploadToken::new(UPLOAD_TOKEN)?,
            expires_at,
        })
        .into(),
        TransferEvent::Progress(FileProgress {
            transfer_id: transfer_id.clone(),
            transferred_bytes: 1_024,
            total_bytes: 2_457_600,
        })
        .into(),
        TransferEvent::Ready(FileReady {
            transfer_id: transfer_id.clone(),
            download_url: RelativeUrlPath::parse(format!("/api/transfers/{TRANSFER}/download"))?,
            file_name: "holiday-photo.jpg".to_owned(),
            content_type: "image/jpeg".to_owned(),
            size_bytes: 2_457_600,
            sha256: None,
        })
        .into(),
        TransferEvent::Complete(FileComplete {
            transfer_id: transfer_id.clone(),
            file_name: "holiday-photo.jpg".to_owned(),
            size_bytes: 2_457_600,
            sha256: Some(digest()?),
        })
        .into(),
        TransferEvent::Failed(FileFailed {
            transfer_id,
            reason: TransferFailureReason::HashMismatch,
        })
        .into(),
        TransferEvent::Expired(transfer()?).into(),
        SystemEvent::Error(DomainError::from(SessionError::Full).to_payload(error_request)).into(),
        SystemEvent::ServerShutdown(ServerShutdown {}).into(),
        SystemEvent::SessionExpired(SessionExpired {}).into(),
    ])
}

/// Wraps `event` in an envelope that satisfies its catalog rules. The
/// fixture request identifier is attached when `correlated` is set or the
/// event requires correlation.
pub(crate) fn envelope<E: ProtocolEvent>(event: E, correlated: bool) -> FixtureResult<Envelope<E>> {
    let event_type: EventType = event.event_type();
    let session = match event_type.session_scope() {
        SessionScope::Absent => None,
        SessionScope::Required | SessionScope::Optional => Some(session_id()?),
    };
    let request_id = if correlated || event_type.correlation() == Correlation::Required {
        Some(request_id()?)
    } else {
        None
    };
    Ok(Envelope::new(session, request_id, event)?)
}
