//! The canonical fixture catalog: server event sequences with their
//! approved normalized outcomes.
//!
//! Each case is what one client receives, in order, from a server of the
//! product's realm. Identifiers, names, and timestamps are fixed, so every
//! product can map identifiers to [`Alias`] values. Together the cases send
//! every server-to-client event in the version 1 catalog.

use super::outcome::{
    Alias, NormalizedConnection, NormalizedGame, NormalizedGameStatus, NormalizedInvitation,
    NormalizedMessage, NormalizedOutcome, NormalizedParticipant, NormalizedSession,
};
use crate::identity::{validate_display_name, NamePolicy};
use crate::protocol::catalog::{Correlation, SessionScope};
use crate::protocol::chat::{
    ChatDeleted, ChatEvent, ChatHistory, ChatMessageSnapshot, MessageContent,
};
use crate::protocol::game::{
    GameEvent, GameInvitationSnapshot, GameKind, GamePlayer, GameSnapshot, GameStatus,
    InvitationReference, Mark, TicTacToeSnapshot, WinningLine,
};
use crate::protocol::identity::{IdentityCurrent, IdentityEvent, IdentityUpdated};
use crate::protocol::presence::{
    ConnectionStatus, ParticipantLeft, ParticipantRole, ParticipantSnapshot, PendingJoinSnapshot,
    PresenceEvent, PresenceSnapshot,
};
use crate::protocol::session::{
    SessionCapabilities, SessionClosed, SessionCreated, SessionEvent, SessionJoinPending,
    SessionJoined, SessionSnapshot,
};
use crate::protocol::system::{ServerShutdown, SessionExpired, SystemEvent};
use crate::protocol::transfer::{
    FileAuthorized, FileComplete, FileFailed, FileProgress, FileReady, FileRequestReceived,
    FileRequested, RelativeUrlPath, TransferEvent, TransferFailureReason, TransferReference,
};
use crate::protocol::EventType;
use crate::{
    DomainError, Envelope, ErrorCode, GameId, IdentifierError, IdentityError, InvitationId,
    JoinRequestId, LimitError, LimitedOperation, MessageId, NameError, ParticipantId, Pin,
    ProtocolError, Realm, ReconnectCredential, RequestId, SecretError, ServerEnvelope, ServerEvent,
    SessionError, SessionId, Timestamp, TransferId, UploadToken,
};
use std::time::Duration;
use thiserror::Error;

/// The session every case addresses.
pub const SESSION: &str = "ses_000102030405060708090a0b0c0d0e0f";
/// A different session, used for events a client must ignore.
pub const OTHER_SESSION: &str = "ses_f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff";
/// The host participant, [`Alias::Host`].
pub const HOST: &str = "par_202122232425262728292a2b2c2d2e2f";
/// The guest participant, [`Alias::Guest`].
pub const GUEST: &str = "par_303132333435363738393a3b3c3d3e3f";
/// The host's display name.
pub const HOST_NAME: &str = "calm-otter-07";
/// The guest's display name.
pub const GUEST_NAME: &str = "brisk-heron-42";
/// The guest's name after `identity.updated`.
pub const RENAMED_GUEST: &str = "quiet-lynx-99";

const REQUEST: &str = "req_101112131415161718191a1b1c1d1e1f";
const GAME: &str = "gam_404142434445464748494a4b4c4d4e4f";
const JOIN_REQUEST: &str = "jrq_505152535455565758595a5b5c5d5e5f";
const FIRST_INVITATION: &str = "inv_606162636465666768696a6b6c6d6e6f";
const SECOND_INVITATION: &str = "inv_616263646566676869a6b6c6d6e6f60a";
const TRANSFER: &str = "trn_707172737475767778797a7b7c7d7e7f";
const FIRST_MESSAGE: &str = "msg_808182838485868788898a8b8c8d8e8f";
const SECOND_MESSAGE: &str = "msg_909192939495969798999a9b9c9d9e9f";
const PIN: &str = "004217";
const RECONNECT: &str = "reconnect-credential-sentinel";
const UPLOAD_TOKEN: &str = "upload-token-sentinel";
const NOW_MS: u64 = 1_764_420_000_000;

/// A catalog value could not be built. This is a defect in the catalog.
#[derive(Debug, Error)]
pub enum CatalogError {
    /// A fixed identifier is malformed.
    #[error(transparent)]
    Identifier(#[from] IdentifierError),
    /// A fixed display name is invalid.
    #[error(transparent)]
    Name(#[from] NameError),
    /// A fixed secret is invalid.
    #[error(transparent)]
    Secret(#[from] SecretError),
    /// An envelope breaks a catalog rule.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    /// Another fixed value is invalid.
    #[error("invalid catalog value: {0}")]
    Invalid(&'static str),
}

type Built<T> = Result<T, CatalogError>;

/// One approved scenario: the frames a client receives and what it must
/// show afterwards.
#[derive(Clone, Debug)]
pub struct CanonicalCase {
    /// A stable case name.
    pub name: &'static str,
    /// The frames, in delivery order.
    pub frames: Vec<ServerEnvelope>,
    /// The approved normalized outcome.
    pub expected: NormalizedOutcome,
}

impl CanonicalCase {
    /// Returns the event types the case delivers, in order.
    pub fn event_types(&self) -> impl Iterator<Item = EventType> + '_ {
        self.frames.iter().map(ServerEnvelope::event_type)
    }
}

/// Returns the canonical catalog as served by a server of `realm`.
///
/// Every case except the realm-mismatch cases carries `realm` snapshots; those
/// carry the other realm and expect `REALM_MISMATCH`.
pub fn canonical_catalog(realm: Realm) -> Built<Vec<CanonicalCase>> {
    Fixtures { realm }.cases()
}

fn other_realm(realm: Realm) -> Realm {
    match realm {
        Realm::LocalNetwork => Realm::HostedWeb,
        Realm::HostedWeb => Realm::LocalNetwork,
    }
}

fn participant_id(alias: Alias) -> Built<ParticipantId> {
    match alias {
        Alias::Host => Ok(ParticipantId::parse(HOST)?),
        Alias::Guest => Ok(ParticipantId::parse(GUEST)?),
        Alias::Other => Err(CatalogError::Invalid(
            "the catalog has no other participant",
        )),
    }
}

fn name_of(alias: Alias) -> &'static str {
    match alias {
        Alias::Guest => GUEST_NAME,
        Alias::Host | Alias::Other => HOST_NAME,
    }
}

fn role_of(alias: Alias) -> ParticipantRole {
    if alias == Alias::Host {
        ParticipantRole::Host
    } else {
        ParticipantRole::Member
    }
}

fn display_name(value: &str) -> Built<crate::DisplayName> {
    Ok(validate_display_name(value, &NamePolicy::DEFAULT)?)
}

fn participant(alias: Alias, connection: ConnectionStatus) -> Built<ParticipantSnapshot> {
    Ok(ParticipantSnapshot {
        participant_id: participant_id(alias)?,
        display_name: display_name(name_of(alias))?,
        role: role_of(alias),
        connection,
    })
}

fn connected(alias: Alias) -> Built<ParticipantSnapshot> {
    participant(alias, ConnectionStatus::Connected)
}

fn pending_join() -> Built<PendingJoinSnapshot> {
    Ok(PendingJoinSnapshot {
        join_request_id: JoinRequestId::parse(JOIN_REQUEST)?,
        display_name: display_name(GUEST_NAME)?,
    })
}

fn message(id: &str, sender: Alias, content: &str, sequence: u64) -> Built<ChatMessageSnapshot> {
    Ok(ChatMessageSnapshot {
        message_id: MessageId::parse(id)?,
        sender_id: participant_id(sender)?,
        sender_name: display_name(name_of(sender))?,
        content: MessageContent::new(content),
        server_timestamp: Timestamp::from_unix_millis(NOW_MS + sequence * 1_000),
        sequence,
    })
}

fn invitation(id: &str) -> Built<GameInvitationSnapshot> {
    Ok(GameInvitationSnapshot {
        invitation_id: InvitationId::parse(id)?,
        game: GameKind::TicTacToe,
        inviter_id: participant_id(Alias::Host)?,
        invitee_id: participant_id(Alias::Guest)?,
        expires_at: Timestamp::from_unix_millis(NOW_MS + 60_000),
    })
}

fn invitation_reference(id: &str) -> Built<InvitationReference> {
    Ok(InvitationReference {
        invitation_id: InvitationId::parse(id)?,
    })
}

/// Parses a board written as nine `X`, `O`, or `.` characters.
fn board(cells: &str) -> Built<[Option<Mark>; 9]> {
    let mut board = [None; 9];
    if cells.len() != board.len() {
        return Err(CatalogError::Invalid("a board has nine cells"));
    }
    for (cell, value) in board.iter_mut().zip(cells.chars()) {
        *cell = match value {
            'X' => Some(Mark::X),
            'O' => Some(Mark::O),
            '.' => None,
            _ => return Err(CatalogError::Invalid("a board cell is X, O, or .")),
        };
    }
    Ok(board)
}

fn game(cells: &str, turn: Alias, status: GameStatus) -> Built<GameSnapshot> {
    Ok(GameSnapshot::TicTacToe(TicTacToeSnapshot {
        game_id: GameId::parse(GAME)?,
        players: [
            GamePlayer {
                participant_id: participant_id(Alias::Host)?,
                mark: Mark::X,
            },
            GamePlayer {
                participant_id: participant_id(Alias::Guest)?,
                mark: Mark::O,
            },
        ],
        board: board(cells)?,
        turn: participant_id(turn)?,
        status,
        updated_at: Timestamp::from_unix_millis(NOW_MS + 5_000),
        timeout_at: Timestamp::from_unix_millis(NOW_MS + 65_000),
    }))
}

fn error(error: impl Into<DomainError>) -> ServerEvent {
    SystemEvent::Error(error.into().to_payload(None)).into()
}

/// Wraps `event` for `session`, adding the fixed request identifier when the
/// catalog requires correlation.
fn envelope(session: Option<&str>, event: ServerEvent) -> Built<ServerEnvelope> {
    let event_type = event.event_type();
    let session = match (event_type.session_scope(), session) {
        (SessionScope::Absent, _) | (_, None) => None,
        (_, Some(session)) => Some(SessionId::parse(session)?),
    };
    let request_id = match event_type.correlation() {
        Correlation::Required => Some(RequestId::parse(REQUEST)?),
        Correlation::Optional => None,
    };
    Ok(Envelope::new(session, request_id, event)?)
}

/// Expected-outcome builders.
fn shown(alias: Alias, connection: ConnectionStatus) -> NormalizedParticipant {
    NormalizedParticipant {
        alias,
        display_name: name_of(alias).to_owned(),
        role: role_of(alias),
        connection,
    }
}

fn in_session(
    realm: Realm,
    own: Alias,
    participants: Vec<NormalizedParticipant>,
) -> NormalizedOutcome {
    NormalizedOutcome {
        connection: NormalizedConnection::Connected,
        session: Some(NormalizedSession {
            realm,
            own,
            is_host: own == Alias::Host,
            pin_shown: own == Alias::Host,
            participants,
            pending_joins: Vec::new(),
            file_transfer: false,
        }),
        ..NormalizedOutcome::idle()
    }
}

fn shown_message(sender: Alias, content: &str, sequence: u64) -> NormalizedMessage {
    NormalizedMessage {
        sender,
        sender_name: name_of(sender).to_owned(),
        content: content.to_owned(),
        sequence,
    }
}

fn with_session(
    mut outcome: NormalizedOutcome,
    change: impl FnOnce(&mut NormalizedSession),
) -> NormalizedOutcome {
    if let Some(session) = &mut outcome.session {
        change(session);
    }
    outcome
}

struct Fixtures {
    realm: Realm,
}

impl Fixtures {
    fn frame(&self, event: impl Into<ServerEvent>) -> Built<ServerEnvelope> {
        envelope(Some(SESSION), event.into())
    }

    fn sessionless(&self, event: impl Into<ServerEvent>) -> Built<ServerEnvelope> {
        envelope(None, event.into())
    }

    fn snapshot(
        &self,
        realm: Realm,
        participants: Vec<ParticipantSnapshot>,
        file_transfer: bool,
    ) -> SessionSnapshot {
        SessionSnapshot {
            realm,
            capabilities: SessionCapabilities { file_transfer },
            presence: PresenceSnapshot {
                participants,
                pending_joins: Vec::new(),
            },
        }
    }

    /// `session.created` for the host in `realm`.
    fn created_in(&self, realm: Realm) -> Built<ServerEnvelope> {
        self.frame(SessionEvent::Created(SessionCreated {
            participant_id: participant_id(Alias::Host)?,
            pin: Pin::new(PIN)?,
            reconnect_credential: ReconnectCredential::new(RECONNECT)?,
            session: self.snapshot(realm, vec![connected(Alias::Host)?], false),
        }))
    }

    fn created(&self) -> Built<ServerEnvelope> {
        self.created_in(self.realm)
    }

    /// `session.joined` for the guest, with the host already present.
    fn joined(&self, file_transfer: bool) -> Built<ServerEnvelope> {
        self.frame(SessionEvent::Joined(SessionJoined {
            participant_id: participant_id(Alias::Guest)?,
            reconnect_credential: ReconnectCredential::new(RECONNECT)?,
            restored: false,
            session: self.snapshot(
                self.realm,
                vec![connected(Alias::Host)?, connected(Alias::Guest)?],
                file_transfer,
            ),
        }))
    }

    fn host_view(&self) -> NormalizedOutcome {
        in_session(
            self.realm,
            Alias::Host,
            vec![shown(Alias::Host, ConnectionStatus::Connected)],
        )
    }

    fn both(&self, own: Alias) -> NormalizedOutcome {
        in_session(
            self.realm,
            own,
            vec![
                shown(Alias::Host, ConnectionStatus::Connected),
                shown(Alias::Guest, ConnectionStatus::Connected),
            ],
        )
    }

    fn cases(&self) -> Built<Vec<CanonicalCase>> {
        let mut cases = self.session_cases()?;
        cases.extend(self.presence_cases()?);
        cases.extend(self.chat_cases()?);
        cases.extend(self.game_cases()?);
        cases.extend(self.transfer_cases()?);
        cases.extend(self.error_cases()?);
        cases.extend(self.ending_cases()?);
        cases.extend(self.isolation_cases()?);
        Ok(cases)
    }

    fn session_cases(&self) -> Built<Vec<CanonicalCase>> {
        Ok(vec![
            CanonicalCase {
                name: "host_creates_a_session",
                frames: vec![
                    self.created()?,
                    self.frame(IdentityEvent::Current(IdentityCurrent {
                        participant_id: participant_id(Alias::Host)?,
                        display_name: display_name(HOST_NAME)?,
                    }))?,
                ],
                expected: self.host_view(),
            },
            CanonicalCase {
                name: "host_sees_a_pending_join_request",
                frames: vec![
                    self.created()?,
                    self.frame(SessionEvent::JoinRequest(pending_join()?))?,
                ],
                expected: with_session(self.host_view(), |session| {
                    session.pending_joins = vec![GUEST_NAME.to_owned()];
                }),
            },
            CanonicalCase {
                name: "host_admits_the_guest",
                frames: vec![
                    self.created()?,
                    self.frame(SessionEvent::JoinRequest(pending_join()?))?,
                    self.frame(PresenceEvent::ParticipantJoined(connected(Alias::Guest)?))?,
                    self.frame(PresenceEvent::Update(PresenceSnapshot {
                        participants: vec![connected(Alias::Host)?, connected(Alias::Guest)?],
                        pending_joins: Vec::new(),
                    }))?,
                ],
                expected: self.both(Alias::Host),
            },
            CanonicalCase {
                name: "guest_waits_for_approval_and_joins",
                frames: vec![
                    self.sessionless(SessionEvent::JoinPending(SessionJoinPending {
                        join_request_id: JoinRequestId::parse(JOIN_REQUEST)?,
                    }))?,
                    self.joined(false)?,
                ],
                expected: self.both(Alias::Guest),
            },
        ])
    }

    fn presence_cases(&self) -> Built<Vec<CanonicalCase>> {
        let mut renamed = shown(Alias::Guest, ConnectionStatus::GracePeriod);
        RENAMED_GUEST.clone_into(&mut renamed.display_name);
        Ok(vec![
            CanonicalCase {
                name: "presence_shows_grace_periods_and_new_names",
                frames: vec![
                    self.created()?,
                    self.frame(PresenceEvent::ParticipantJoined(connected(Alias::Guest)?))?,
                    self.frame(PresenceEvent::Update(PresenceSnapshot {
                        participants: vec![
                            connected(Alias::Host)?,
                            participant(Alias::Guest, ConnectionStatus::GracePeriod)?,
                        ],
                        pending_joins: Vec::new(),
                    }))?,
                    self.frame(IdentityEvent::Updated(IdentityUpdated {
                        participant_id: participant_id(Alias::Guest)?,
                        display_name: display_name(RENAMED_GUEST)?,
                    }))?,
                ],
                expected: in_session(
                    self.realm,
                    Alias::Host,
                    vec![shown(Alias::Host, ConnectionStatus::Connected), renamed],
                ),
            },
            CanonicalCase {
                name: "a_departing_participant_is_removed",
                frames: vec![
                    self.created()?,
                    self.frame(PresenceEvent::ParticipantJoined(connected(Alias::Guest)?))?,
                    self.frame(PresenceEvent::ParticipantLeft(ParticipantLeft {
                        participant_id: participant_id(Alias::Guest)?,
                    }))?,
                ],
                expected: self.host_view(),
            },
        ])
    }

    fn chat_cases(&self) -> Built<Vec<CanonicalCase>> {
        let history = |messages| self.frame(ChatEvent::History(ChatHistory { messages }));
        Ok(vec![
            CanonicalCase {
                name: "a_joiner_reads_recent_history_and_new_messages",
                frames: vec![
                    self.joined(false)?,
                    history(vec![message(FIRST_MESSAGE, Alias::Host, "welcome", 1)?])?,
                    self.frame(ChatEvent::Sent(message(
                        SECOND_MESSAGE,
                        Alias::Guest,
                        "hello",
                        2,
                    )?))?,
                    // A repeated delivery is shown once.
                    self.frame(ChatEvent::Sent(message(
                        SECOND_MESSAGE,
                        Alias::Guest,
                        "hello",
                        2,
                    )?))?,
                ],
                expected: NormalizedOutcome {
                    chat: vec![
                        shown_message(Alias::Host, "welcome", 1),
                        shown_message(Alias::Guest, "hello", 2),
                    ],
                    ..self.both(Alias::Guest)
                },
            },
            CanonicalCase {
                name: "deleted_messages_are_removed",
                frames: vec![
                    self.joined(false)?,
                    history(vec![
                        message(FIRST_MESSAGE, Alias::Host, "welcome", 1)?,
                        message(SECOND_MESSAGE, Alias::Guest, "hello", 2)?,
                    ])?,
                    self.frame(ChatEvent::Deleted(ChatDeleted {
                        message_ids: vec![MessageId::parse(FIRST_MESSAGE)?],
                    }))?,
                ],
                expected: NormalizedOutcome {
                    chat: vec![shown_message(Alias::Guest, "hello", 2)],
                    ..self.both(Alias::Guest)
                },
            },
        ])
    }

    fn game_cases(&self) -> Built<Vec<CanonicalCase>> {
        let invited =
            |id| -> Built<ServerEnvelope> { self.frame(GameEvent::Invited(invitation(id)?)) };
        let won = GameStatus::Won {
            winner_id: participant_id(Alias::Host)?,
            line: WinningLine::new([0, 4, 8]).ok_or(CatalogError::Invalid("winning line"))?,
        };
        Ok(vec![
            CanonicalCase {
                name: "an_invitation_is_shown_to_the_invitee",
                frames: vec![self.joined(false)?, invited(FIRST_INVITATION)?],
                expected: NormalizedOutcome {
                    invitations: vec![NormalizedInvitation {
                        inviter: Alias::Host,
                        invitee: Alias::Guest,
                    }],
                    ..self.both(Alias::Guest)
                },
            },
            CanonicalCase {
                name: "declined_and_expired_invitations_are_removed",
                frames: vec![
                    self.created()?,
                    self.frame(PresenceEvent::ParticipantJoined(connected(Alias::Guest)?))?,
                    invited(FIRST_INVITATION)?,
                    self.frame(GameEvent::Declined(invitation_reference(FIRST_INVITATION)?))?,
                    invited(SECOND_INVITATION)?,
                    self.frame(GameEvent::InviteExpired(invitation_reference(
                        SECOND_INVITATION,
                    )?))?,
                ],
                expected: self.both(Alias::Host),
            },
            CanonicalCase {
                name: "an_accepted_game_replaces_its_invitation",
                frames: vec![
                    self.joined(false)?,
                    invited(FIRST_INVITATION)?,
                    self.frame(GameEvent::State(game(
                        "X.O.X....",
                        Alias::Guest,
                        GameStatus::Active,
                    )?))?,
                ],
                expected: NormalizedOutcome {
                    game: Some(NormalizedGame {
                        x: Alias::Host,
                        o: Alias::Guest,
                        board: "X.O.X....".to_owned(),
                        turn: Alias::Guest,
                        status: NormalizedGameStatus::Active,
                    }),
                    ..self.both(Alias::Guest)
                },
            },
            CanonicalCase {
                name: "a_finished_game_stays_visible",
                frames: vec![
                    self.joined(false)?,
                    self.frame(GameEvent::State(game(
                        "X.O.X....",
                        Alias::Guest,
                        GameStatus::Active,
                    )?))?,
                    self.frame(GameEvent::Finished(game("X.O.XO..X", Alias::Guest, won)?))?,
                ],
                expected: NormalizedOutcome {
                    game: Some(NormalizedGame {
                        x: Alias::Host,
                        o: Alias::Guest,
                        board: "X.O.XO..X".to_owned(),
                        turn: Alias::Guest,
                        status: NormalizedGameStatus::Won {
                            winner: Alias::Host,
                            line: [0, 4, 8],
                        },
                    }),
                    ..self.both(Alias::Guest)
                },
            },
        ])
    }

    fn transfer_cases(&self) -> Built<Vec<CanonicalCase>> {
        let transfer_id = TransferId::parse(TRANSFER)?;
        let expires_at = Timestamp::from_unix_millis(NOW_MS + 300_000);
        let reference = || -> Built<TransferReference> {
            Ok(TransferReference {
                transfer_id: TransferId::parse(TRANSFER)?,
            })
        };
        let events: Vec<ServerEvent> = vec![
            TransferEvent::Requested(FileRequested {
                transfer_id: transfer_id.clone(),
                receiver_id: participant_id(Alias::Host)?,
                expires_at,
            })
            .into(),
            TransferEvent::RequestReceived(FileRequestReceived {
                transfer_id: transfer_id.clone(),
                sender_id: participant_id(Alias::Host)?,
                file_name: "notes.txt".to_owned(),
                content_type: "text/plain".to_owned(),
                size_bytes: 2_048,
                sha256: None,
                expires_at,
            })
            .into(),
            TransferEvent::Authorized(FileAuthorized {
                transfer_id: transfer_id.clone(),
                upload_url: RelativeUrlPath::parse(format!("/api/transfers/{TRANSFER}/upload"))
                    .map_err(|_| CatalogError::Invalid("upload path"))?,
                upload_token: UploadToken::new(UPLOAD_TOKEN)?,
                expires_at,
            })
            .into(),
            TransferEvent::Progress(FileProgress {
                transfer_id: transfer_id.clone(),
                transferred_bytes: 1_024,
                total_bytes: 2_048,
            })
            .into(),
            TransferEvent::Ready(FileReady {
                transfer_id: transfer_id.clone(),
                download_url: RelativeUrlPath::parse(format!("/api/transfers/{TRANSFER}/download"))
                    .map_err(|_| CatalogError::Invalid("download path"))?,
                file_name: "notes.txt".to_owned(),
                content_type: "text/plain".to_owned(),
                size_bytes: 2_048,
                sha256: None,
            })
            .into(),
            TransferEvent::Complete(FileComplete {
                transfer_id: transfer_id.clone(),
                file_name: "notes.txt".to_owned(),
                size_bytes: 2_048,
                sha256: None,
            })
            .into(),
            TransferEvent::Failed(FileFailed {
                transfer_id,
                reason: TransferFailureReason::Rejected,
            })
            .into(),
            TransferEvent::Expired(reference()?).into(),
        ];
        let mut frames = vec![self.joined(true)?];
        for event in events {
            frames.push(self.frame(event)?);
        }
        Ok(vec![
            CanonicalCase {
                name: "transfer_events_leave_session_state_unchanged",
                frames,
                expected: with_session(self.both(Alias::Guest), |session| {
                    session.file_transfer = true;
                }),
            },
            CanonicalCase {
                name: "the_transfer_capability_follows_the_latest_snapshot",
                frames: vec![
                    self.joined(true)?,
                    self.frame(SessionEvent::Snapshot(self.snapshot(
                        self.realm,
                        vec![connected(Alias::Host)?, connected(Alias::Guest)?],
                        false,
                    )))?,
                ],
                expected: self.both(Alias::Guest),
            },
        ])
    }

    fn error_cases(&self) -> Built<Vec<CanonicalCase>> {
        Ok(vec![
            CanonicalCase {
                name: "an_error_in_a_session_keeps_the_session",
                frames: vec![
                    self.created()?,
                    self.frame(error(LimitError::RateLimited {
                        operation: LimitedOperation::Message,
                        retry_after: Some(Duration::from_secs(2)),
                    }))?,
                ],
                expected: NormalizedOutcome {
                    error: Some(ErrorCode::RateLimited),
                    ..self.host_view()
                },
            },
            CanonicalCase {
                name: "an_error_before_a_session_creates_none",
                frames: vec![self.sessionless(error(IdentityError::InvalidDisplayName))?],
                expected: NormalizedOutcome {
                    error: Some(ErrorCode::InvalidDisplayName),
                    ..NormalizedOutcome::idle()
                },
            },
            CanonicalCase {
                name: "a_session_ending_error_clears_the_session",
                frames: vec![
                    self.joined(false)?,
                    self.frame(error(SessionError::Closed))?,
                ],
                expected: NormalizedOutcome {
                    error: Some(ErrorCode::SessionClosed),
                    ..NormalizedOutcome::idle()
                },
            },
        ])
    }

    fn ending_cases(&self) -> Built<Vec<CanonicalCase>> {
        Ok(vec![
            CanonicalCase {
                name: "the_host_ends_the_session",
                frames: vec![
                    self.joined(false)?,
                    self.frame(ChatEvent::Sent(message(
                        FIRST_MESSAGE,
                        Alias::Host,
                        "bye",
                        1,
                    )?))?,
                    self.frame(SessionEvent::Closed(SessionClosed {}))?,
                ],
                expected: NormalizedOutcome::idle(),
            },
            CanonicalCase {
                name: "leaving_ends_the_session",
                frames: vec![
                    self.joined(false)?,
                    self.frame(PresenceEvent::ParticipantLeft(ParticipantLeft {
                        participant_id: participant_id(Alias::Guest)?,
                    }))?,
                ],
                expected: NormalizedOutcome::idle(),
            },
            CanonicalCase {
                name: "the_session_expires",
                frames: vec![
                    self.created()?,
                    self.frame(SystemEvent::SessionExpired(SessionExpired {}))?,
                ],
                expected: NormalizedOutcome::idle(),
            },
            CanonicalCase {
                name: "server_shutdown_ends_the_session",
                frames: vec![
                    self.joined(false)?,
                    self.frame(SystemEvent::ServerShutdown(ServerShutdown {}))?,
                ],
                expected: NormalizedOutcome::idle(),
            },
        ])
    }

    fn isolation_cases(&self) -> Built<Vec<CanonicalCase>> {
        let foreign = other_realm(self.realm);
        Ok(vec![
            CanonicalCase {
                name: "a_session_from_the_other_realm_is_refused",
                frames: vec![self.created_in(foreign)?],
                expected: NormalizedOutcome {
                    error: Some(ErrorCode::RealmMismatch),
                    ..NormalizedOutcome::idle()
                },
            },
            CanonicalCase {
                name: "a_snapshot_from_the_other_realm_changes_nothing",
                frames: vec![
                    self.created()?,
                    self.frame(SessionEvent::Snapshot(self.snapshot(
                        foreign,
                        vec![connected(Alias::Host)?, connected(Alias::Guest)?],
                        true,
                    )))?,
                ],
                expected: NormalizedOutcome {
                    error: Some(ErrorCode::RealmMismatch),
                    ..self.host_view()
                },
            },
            CanonicalCase {
                name: "events_for_another_session_are_ignored",
                frames: vec![
                    self.created()?,
                    envelope(
                        Some(OTHER_SESSION),
                        PresenceEvent::ParticipantJoined(connected(Alias::Guest)?).into(),
                    )?,
                    envelope(
                        Some(OTHER_SESSION),
                        ChatEvent::Sent(message(FIRST_MESSAGE, Alias::Guest, "hi", 1)?).into(),
                    )?,
                ],
                expected: self.host_view(),
            },
        ])
    }
}
