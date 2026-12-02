//! Closed domain error hierarchy shared by every LocalChat product.
//!
//! [`DomainError`] values carry diagnostic detail for server-side tracing.
//! Their `Display` output never includes secrets, client-supplied text, or the
//! text of an internal cause; causes stay reachable only through
//! [`std::error::Error::source`]. Clients receive only the [`ErrorPayload`]
//! built by [`DomainError::to_payload`].

use crate::identity::NameError;
use crate::protocol::error::{ErrorCode, ErrorField, ErrorPayload};
use crate::transfer::FileRequestError;
use crate::{ClockError, RandomError, RequestId};
use std::fmt;
use std::time::Duration;
use thiserror::Error;

/// An opaque internal cause kept for server-side diagnostics only.
pub type ErrorCause = Box<dyn std::error::Error + Send + Sync + 'static>;

const DISPLAY_NAME_FIELD: ErrorField = ErrorField::from_static("display_name");
const CHAT_CONTENT_FIELD: ErrorField = ErrorField::from_static("content");
const GAME_CELL_FIELD: ErrorField = ErrorField::from_static("cell");
const GAME_INVITEE_FIELD: ErrorField = ErrorField::from_static("invitee_id");
const GAME_INVITATION_FIELD: ErrorField = ErrorField::from_static("invitation_id");
const TRANSFER_RECEIVER_FIELD: ErrorField = ErrorField::from_static("receiver_id");
const TRANSFER_FILE_NAME_FIELD: ErrorField = ErrorField::from_static("file_name");
const TRANSFER_CONTENT_TYPE_FIELD: ErrorField = ErrorField::from_static("content_type");

/// Every typed failure a LocalChat server or client can report.
#[derive(Debug, Error)]
pub enum DomainError {
    /// A protocol frame or envelope failure.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    /// A session-realm or cross-server isolation failure.
    #[error(transparent)]
    Isolation(#[from] IsolationError),
    /// A display-name or participant-identity failure.
    #[error(transparent)]
    Identity(#[from] IdentityError),
    /// A session admission or lifecycle failure.
    #[error(transparent)]
    Session(#[from] SessionError),
    /// A rate or capacity limit rejection.
    #[error(transparent)]
    Limit(#[from] LimitError),
    /// A chat submission failure.
    #[error(transparent)]
    Chat(#[from] ChatError),
    /// A game move or lifecycle failure.
    #[error(transparent)]
    Game(#[from] GameError),
    /// A request for a disabled or unsupported capability.
    #[error(transparent)]
    FeatureUnavailable(#[from] FeatureUnavailable),
    /// A file-transfer authorization or verification failure.
    #[error(transparent)]
    Transfer(#[from] TransferError),
    /// A configuration failure detected before startup.
    #[error(transparent)]
    Configuration(#[from] ConfigurationError),
    /// An internal failure whose cause is never sent to clients.
    #[error(transparent)]
    Internal(#[from] InternalError),
}

impl DomainError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Protocol(error) => error.code(),
            Self::Isolation(error) => error.code(),
            Self::Identity(error) => error.code(),
            Self::Session(error) => error.code(),
            Self::Limit(error) => error.code(),
            Self::Chat(error) => error.code(),
            Self::Game(error) => error.code(),
            Self::FeatureUnavailable(error) => error.code(),
            Self::Transfer(error) => error.code(),
            Self::Configuration(error) => error.code(),
            Self::Internal(error) => error.code(),
        }
    }

    /// Returns the server-chosen protocol field that failed, if any.
    #[must_use]
    pub fn field(&self) -> Option<ErrorField> {
        match self {
            Self::Protocol(error) => error.field(),
            Self::Identity(error) => error.field(),
            Self::Chat(error) => Some(error.field()),
            Self::Game(error) => error.field(),
            Self::Transfer(error) => error.field(),
            Self::Isolation(_)
            | Self::Session(_)
            | Self::Limit(_)
            | Self::FeatureUnavailable(_)
            | Self::Configuration(_)
            | Self::Internal(_) => None,
        }
    }

    /// Returns the retry delay for limit errors that chose to expose one.
    #[must_use]
    pub const fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Limit(error) => error.retry_after(),
            _ => None,
        }
    }

    /// Builds the client-visible payload for this error.
    ///
    /// The payload contains only the stable code, the code's fixed safe
    /// message, the caller-validated `request_id`, server-chosen field
    /// metadata, and bounded retry metadata for limit errors.
    #[must_use]
    pub fn to_payload(&self, request_id: Option<RequestId>) -> ErrorPayload {
        ErrorPayload::from_parts(self.code(), request_id, self.field(), self.retry_after())
    }
}

impl From<RandomError> for DomainError {
    fn from(error: RandomError) -> Self {
        Self::Internal(InternalError::RandomSource(error))
    }
}

impl From<ClockError> for DomainError {
    fn from(error: ClockError) -> Self {
        Self::Internal(InternalError::Clock(error))
    }
}

impl From<NameError> for DomainError {
    /// Maps validation failures to `INVALID_DISPLAY_NAME` and random-source
    /// failures to an internal error. The detailed reason stays local.
    fn from(error: NameError) -> Self {
        match error {
            NameError::Empty | NameError::TooLong { .. } | NameError::InvalidCharacter { .. } => {
                Self::Identity(IdentityError::InvalidDisplayName)
            }
            NameError::RandomSource(source) => Self::from(source),
        }
    }
}

impl From<FileRequestError> for DomainError {
    /// Maps `file.request` rejections to existing protocol codes. The
    /// detailed reason stays local.
    fn from(error: FileRequestError) -> Self {
        let malformed =
            |field| Self::Protocol(ProtocolError::MalformedMessage { field: Some(field) });
        match error {
            FileRequestError::TooManyTransfers | FileRequestError::FileTooLarge => {
                Self::Limit(LimitError::UploadLimitExceeded { retry_after: None })
            }
            FileRequestError::EmptyFileName | FileRequestError::FileNameTooLong => {
                malformed(TRANSFER_FILE_NAME_FIELD)
            }
            FileRequestError::InvalidContentType => malformed(TRANSFER_CONTENT_TYPE_FIELD),
            FileRequestError::ReceiverUnavailable => {
                Self::Transfer(TransferError::ReceiverUnavailable)
            }
        }
    }
}

/// Protocol frame and envelope failures.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum ProtocolError {
    /// The frame is not valid JSON or a required field is missing or invalid.
    #[error("malformed protocol message")]
    MalformedMessage {
        /// The protocol field that failed, when the codec can identify it.
        field: Option<ErrorField>,
    },
    /// The envelope uses an unsupported major protocol version.
    #[error("unsupported protocol major version {received}")]
    UnsupportedVersion {
        /// The version number received in the envelope.
        received: u64,
    },
    /// A known event was sent in the wrong direction.
    #[error("protocol event sent in the wrong direction")]
    WrongDirection,
    /// The frame exceeds the configured size limit.
    #[error("protocol message exceeds the frame size limit")]
    MessageTooLarge,
}

impl ProtocolError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::MalformedMessage { .. } => ErrorCode::MalformedMessage,
            Self::UnsupportedVersion { .. } => ErrorCode::UnsupportedVersion,
            Self::WrongDirection => ErrorCode::WrongDirection,
            Self::MessageTooLarge => ErrorCode::MessageTooLarge,
        }
    }

    fn field(&self) -> Option<ErrorField> {
        match self {
            Self::MalformedMessage { field } => field.clone(),
            _ => None,
        }
    }
}

/// Session-realm and cross-server isolation failures.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum IsolationError {
    /// The request targets a session realm other than the server's realm.
    #[error("request targets a different session realm")]
    RealmMismatch,
    /// The request asks for a connection or relay to another server.
    #[error("cross-server connection or relay is forbidden")]
    CrossServerForbidden,
}

impl IsolationError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::RealmMismatch => ErrorCode::RealmMismatch,
            Self::CrossServerForbidden => ErrorCode::CrossServerForbidden,
        }
    }
}

/// Display-name and participant-identity failures.
///
/// Display-name change rate limits are reported through
/// [`LimitError::RateLimited`] with [`LimitedOperation::NameChange`], which
/// maps to `NAME_CHANGE_LIMITED`.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum IdentityError {
    /// A submitted display name failed validation.
    #[error("display name failed validation")]
    InvalidDisplayName,
    /// Claimed identity or reconnect state is missing, invalid, or unbound.
    #[error("reconnect state is missing, invalid, or not bound to this connection")]
    InvalidReconnectState,
}

impl IdentityError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidDisplayName => ErrorCode::InvalidDisplayName,
            Self::InvalidReconnectState => ErrorCode::InvalidReconnectState,
        }
    }

    fn field(&self) -> Option<ErrorField> {
        match self {
            Self::InvalidDisplayName => Some(DISPLAY_NAME_FIELD),
            Self::InvalidReconnectState => None,
        }
    }
}

/// The internal reason a join target is unavailable.
///
/// Every reason produces the same code, message, and `Display` text so a
/// requester cannot learn whether a session exists or which check failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnavailableReason {
    /// No session matches the submitted PIN or identifier.
    NotFound,
    /// The submitted PIN does not match.
    IncorrectPin,
    /// The submitted PIN is no longer valid.
    PinExpired,
    /// The session is closing and admits no new participants.
    Closing,
}

/// Session admission and lifecycle failures.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum SessionError {
    /// The join target is unavailable; the reason is never disclosed.
    #[error("session is unavailable")]
    Unavailable {
        /// The internal reason, kept for server-side diagnostics only.
        reason: UnavailableReason,
    },
    /// The host rejected the pending join request.
    #[error("host rejected the join request")]
    JoinRejected,
    /// Admitting the participant would exceed the participant limit.
    #[error("session participant limit reached")]
    Full,
    /// The operation requires the host role.
    #[error("operation requires the host role")]
    HostRequired,
    /// The session has ended.
    #[error("session is closed")]
    Closed,
}

impl SessionError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Unavailable { .. } => ErrorCode::SessionUnavailable,
            Self::JoinRejected => ErrorCode::JoinRejected,
            Self::Full => ErrorCode::SessionFull,
            Self::HostRequired => ErrorCode::HostRequired,
            Self::Closed => ErrorCode::SessionClosed,
        }
    }
}

/// An operation class with an independent rate-limit budget.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum LimitedOperation {
    /// A PIN submission.
    PinAttempt,
    /// A join request.
    Join,
    /// A chat message.
    Message,
    /// A WebSocket connection attempt.
    WebSocketConnection,
    /// A file upload.
    Upload,
    /// A display-name change.
    NameChange,
    /// A session creation.
    SessionCreate,
}

impl LimitedOperation {
    /// Every operation class in declaration order.
    pub const ALL: [Self; 7] = [
        Self::PinAttempt,
        Self::Join,
        Self::Message,
        Self::WebSocketConnection,
        Self::Upload,
        Self::NameChange,
        Self::SessionCreate,
    ];

    /// Returns a stable diagnostic label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PinAttempt => "pin_attempt",
            Self::Join => "join",
            Self::Message => "message",
            Self::WebSocketConnection => "websocket_connection",
            Self::Upload => "upload",
            Self::NameChange => "name_change",
            Self::SessionCreate => "session_create",
        }
    }
}

impl fmt::Display for LimitedOperation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Rate and capacity limit rejections.
///
/// A rejected operation has no domain effect. Set `retry_after` only when
/// revealing the delay is safe; payloads clamp it to
/// [`MAX_RETRY_AFTER_MS`](crate::protocol::MAX_RETRY_AFTER_MS).
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum LimitError {
    /// The operation exceeded its configured rate.
    #[error("rate limit exceeded for {operation}")]
    RateLimited {
        /// The operation class whose budget was exhausted.
        operation: LimitedOperation,
        /// The delay before the budget replenishes, when safe to expose.
        retry_after: Option<Duration>,
    },
    /// A configured server capacity was exceeded.
    #[error("server capacity exceeded")]
    CapacityExceeded {
        /// The delay before capacity may be available, when safe to expose.
        retry_after: Option<Duration>,
    },
    /// A configured upload size, concurrency, or duration limit was exceeded.
    #[error("upload limit exceeded")]
    UploadLimitExceeded {
        /// The delay before another upload may be accepted, when safe to expose.
        retry_after: Option<Duration>,
    },
}

impl LimitError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::RateLimited {
                operation: LimitedOperation::NameChange,
                ..
            } => ErrorCode::NameChangeLimited,
            Self::RateLimited { .. } => ErrorCode::RateLimited,
            Self::CapacityExceeded { .. } => ErrorCode::CapacityExceeded,
            Self::UploadLimitExceeded { .. } => ErrorCode::UploadLimitExceeded,
        }
    }

    /// Returns the retry delay, if one was chosen.
    #[must_use]
    pub const fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::RateLimited { retry_after, .. }
            | Self::CapacityExceeded { retry_after }
            | Self::UploadLimitExceeded { retry_after } => *retry_after,
        }
    }
}

/// Chat submission failures.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ChatError {
    /// The message content is empty.
    #[error("chat message is empty")]
    EmptyMessage,
    /// The message content exceeds the configured byte limit.
    #[error("chat message exceeds the byte limit")]
    MessageTooLong,
}

impl ChatError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::EmptyMessage => ErrorCode::EmptyMessage,
            Self::MessageTooLong => ErrorCode::MessageTooLong,
        }
    }

    fn field(&self) -> ErrorField {
        match self {
            Self::EmptyMessage | Self::MessageTooLong => CHAT_CONTENT_FIELD,
        }
    }
}

/// Game move, invitation, and lifecycle failures.
///
/// The move failures, from [`GameError::NotAPlayer`] through
/// [`GameError::NotYourTurn`], are listed in validation precedence order.
/// Player membership comes first, so a participant who is not a player gets
/// the same error whatever the game's state, cell, or identifier.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum GameError {
    /// The participant is not one of the game's players. Also reported when
    /// no game has the named identifier, so the answer does not reveal
    /// whether it exists.
    #[error("participant is not a player in this game")]
    NotAPlayer,
    /// The game has concluded or is past its deadline.
    #[error("game is not active")]
    InactiveGame,
    /// The selected cell is outside 0 through 8.
    #[error("cell is outside 0 through 8")]
    CellOutOfRange,
    /// The selected cell is already occupied.
    #[error("cell is occupied")]
    CellOccupied,
    /// The participant does not own the current turn.
    #[error("participant does not own the current turn")]
    NotYourTurn,
    /// The invited participant is the inviter, is not a connected
    /// participant of the session, or already shares a pending invitation or
    /// an active game with the inviter.
    #[error("participant cannot be invited")]
    InviteeUnavailable,
    /// The invitation does not exist, has expired or been answered, or is
    /// addressed to another participant. Reported as `INACTIVE_GAME`, so the
    /// answer does not reveal which.
    #[error("invitation is unavailable")]
    InvitationUnavailable,
}

impl GameError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::InactiveGame | Self::InvitationUnavailable => ErrorCode::InactiveGame,
            Self::CellOccupied => ErrorCode::CellOccupied,
            Self::CellOutOfRange => ErrorCode::CellOutOfRange,
            Self::NotAPlayer => ErrorCode::NotAPlayer,
            Self::NotYourTurn => ErrorCode::NotYourTurn,
            Self::InviteeUnavailable => ErrorCode::InviteeUnavailable,
        }
    }

    fn field(&self) -> Option<ErrorField> {
        match self {
            Self::CellOccupied | Self::CellOutOfRange => Some(GAME_CELL_FIELD),
            Self::InviteeUnavailable => Some(GAME_INVITEE_FIELD),
            Self::InvitationUnavailable => Some(GAME_INVITATION_FIELD),
            Self::InactiveGame | Self::NotAPlayer | Self::NotYourTurn => None,
        }
    }
}

/// A server capability that a request can find disabled or unsupported.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Capability {
    /// Consent-based file transfer.
    FileTransfer,
    /// TUI-only LAN discovery of nearby sessions.
    LanDiscovery,
    /// Public hosted session creation.
    PublicSessionCreation,
    /// Turn-based games such as tic-tac-toe.
    Games,
}

impl Capability {
    /// Returns a stable diagnostic label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FileTransfer => "file_transfer",
            Self::LanDiscovery => "lan_discovery",
            Self::PublicSessionCreation => "public_session_creation",
            Self::Games => "games",
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A request for a capability that is disabled or unsupported here.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error("capability {capability} is unavailable")]
pub struct FeatureUnavailable {
    /// The requested capability.
    pub capability: Capability,
}

impl FeatureUnavailable {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        ErrorCode::FeatureUnavailable
    }
}

/// File-transfer authorization and verification failures.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum TransferError {
    /// The transfer does not exist or is not visible to the requester.
    #[error("transfer is unavailable")]
    Unavailable,
    /// The requested receiver is the sender or is not a connected
    /// participant of the sender's session. Reported as
    /// `TRANSFER_UNAVAILABLE`.
    #[error("transfer receiver is unavailable")]
    ReceiverUnavailable,
    /// The requester is not a party authorized for this transfer operation.
    #[error("participant is not authorized for this transfer")]
    NotAuthorized,
    /// The upload token is missing, malformed, or bound to other state.
    #[error("upload token is invalid")]
    TokenInvalid,
    /// The upload token has expired.
    #[error("upload token has expired")]
    TokenExpired,
    /// The upload token was already used.
    #[error("upload token was already used")]
    TokenUsed,
    /// The uploaded byte count differs from the declared size.
    #[error("uploaded size does not match the declared size")]
    SizeMismatch,
    /// The computed digest differs from the declared digest.
    #[error("uploaded digest does not match the declared digest")]
    HashMismatch,
    /// The transfer expired before completion.
    #[error("transfer has expired")]
    Expired,
}

impl TransferError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Unavailable | Self::ReceiverUnavailable => ErrorCode::TransferUnavailable,
            Self::NotAuthorized => ErrorCode::TransferNotAuthorized,
            Self::TokenInvalid => ErrorCode::TokenInvalid,
            Self::TokenExpired => ErrorCode::TokenExpired,
            Self::TokenUsed => ErrorCode::TokenUsed,
            Self::SizeMismatch => ErrorCode::SizeMismatch,
            Self::HashMismatch => ErrorCode::HashMismatch,
            Self::Expired => ErrorCode::TransferExpired,
        }
    }

    fn field(&self) -> Option<ErrorField> {
        match self {
            Self::ReceiverUnavailable => Some(TRANSFER_RECEIVER_FIELD),
            Self::Unavailable
            | Self::NotAuthorized
            | Self::TokenInvalid
            | Self::TokenExpired
            | Self::TokenUsed
            | Self::SizeMismatch
            | Self::HashMismatch
            | Self::Expired => None,
        }
    }
}

/// Configuration failures that prevent startup.
///
/// Errors name the configuration field and its expected form but never the
/// supplied value.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ConfigurationError {
    /// A configuration value is malformed or out of range.
    #[error("invalid configuration value for {field}: expected {expected}")]
    Invalid {
        /// The configuration field name.
        field: &'static str,
        /// A description of the accepted form.
        expected: &'static str,
    },
    /// A required security limit is absent.
    #[error("missing required security limit {field}")]
    MissingSecurityLimit {
        /// The configuration field name.
        field: &'static str,
    },
}

impl ConfigurationError {
    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Invalid { .. } => ErrorCode::InvalidConfig,
            Self::MissingSecurityLimit { .. } => ErrorCode::MissingSecurityLimit,
        }
    }
}

/// Internal failures. Causes are available through `source()` for tracing and
/// never appear in `Display` output or client payloads.
#[derive(Debug, Error)]
pub enum InternalError {
    /// A temporary-file operation failed.
    #[error("temporary storage operation failed")]
    TemporaryStorage {
        /// The underlying I/O or storage cause.
        #[source]
        source: ErrorCause,
    },
    /// A broadcast receiver fell behind and must resynchronize.
    #[error("broadcast receiver lagged by {skipped} events")]
    BroadcastLagged {
        /// The number of skipped events.
        skipped: u64,
    },
    /// Graceful shutdown exceeded its deadline.
    #[error("graceful shutdown exceeded its deadline")]
    ShutdownTimeout,
    /// The secure random source failed.
    #[error("secure random source failed")]
    RandomSource(#[source] RandomError),
    /// The server wall clock could not produce a canonical timestamp.
    #[error("server clock failed")]
    Clock(#[source] ClockError),
}

impl InternalError {
    /// Wraps a temporary-storage cause.
    #[must_use]
    pub fn temporary_storage(source: impl Into<ErrorCause>) -> Self {
        Self::TemporaryStorage {
            source: source.into(),
        }
    }

    /// Returns the stable protocol error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::TemporaryStorage { .. } => ErrorCode::TemporaryStorageFailure,
            Self::BroadcastLagged { .. } => ErrorCode::BroadcastLagged,
            Self::ShutdownTimeout => ErrorCode::ShutdownTimeout,
            Self::RandomSource(_) | Self::Clock(_) => ErrorCode::Internal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Capability, ChatError, ConfigurationError, DomainError, FeatureUnavailable, GameError,
        IdentityError, InternalError, IsolationError, LimitError, LimitedOperation, ProtocolError,
        SessionError, TransferError, UnavailableReason,
    };
    use crate::protocol::error::{ErrorCode, ErrorField, ErrorPayload, MAX_RETRY_AFTER_MS};
    use crate::{ClockError, Pin, RandomError, RequestId, UploadToken};
    use std::collections::BTreeSet;
    use std::error::Error;
    use std::time::Duration;

    const REQUEST: &str = "req_000102030405060708090a0b0c0d0e0f";

    fn rate_limited(operation: LimitedOperation, retry_after: Option<Duration>) -> DomainError {
        LimitError::RateLimited {
            operation,
            retry_after,
        }
        .into()
    }

    fn unavailable(reason: UnavailableReason) -> DomainError {
        SessionError::Unavailable { reason }.into()
    }

    fn one_error_per_code() -> Vec<DomainError> {
        vec![
            ProtocolError::MalformedMessage { field: None }.into(),
            ProtocolError::UnsupportedVersion { received: 2 }.into(),
            ProtocolError::WrongDirection.into(),
            ProtocolError::MessageTooLarge.into(),
            IsolationError::RealmMismatch.into(),
            IsolationError::CrossServerForbidden.into(),
            IdentityError::InvalidDisplayName.into(),
            rate_limited(LimitedOperation::NameChange, None),
            IdentityError::InvalidReconnectState.into(),
            unavailable(UnavailableReason::NotFound),
            SessionError::JoinRejected.into(),
            SessionError::Full.into(),
            SessionError::HostRequired.into(),
            SessionError::Closed.into(),
            rate_limited(LimitedOperation::Message, None),
            LimitError::CapacityExceeded { retry_after: None }.into(),
            LimitError::UploadLimitExceeded { retry_after: None }.into(),
            ChatError::EmptyMessage.into(),
            ChatError::MessageTooLong.into(),
            GameError::InactiveGame.into(),
            GameError::CellOccupied.into(),
            GameError::CellOutOfRange.into(),
            GameError::NotAPlayer.into(),
            GameError::NotYourTurn.into(),
            GameError::InviteeUnavailable.into(),
            FeatureUnavailable {
                capability: Capability::FileTransfer,
            }
            .into(),
            TransferError::Unavailable.into(),
            TransferError::NotAuthorized.into(),
            TransferError::TokenInvalid.into(),
            TransferError::TokenExpired.into(),
            TransferError::TokenUsed.into(),
            TransferError::SizeMismatch.into(),
            TransferError::HashMismatch.into(),
            TransferError::Expired.into(),
            ConfigurationError::Invalid {
                field: "LOCALCHAT_MAX_PARTICIPANTS",
                expected: "a positive integer",
            }
            .into(),
            ConfigurationError::MissingSecurityLimit {
                field: "LOCALCHAT_MAX_MESSAGE_BYTES",
            }
            .into(),
            InternalError::temporary_storage("disk full").into(),
            InternalError::BroadcastLagged { skipped: 3 }.into(),
            InternalError::ShutdownTimeout.into(),
            RandomError::Unavailable.into(),
            ClockError::OutOfRange.into(),
        ]
    }

    #[test]
    fn every_error_code_is_produced_by_the_closed_hierarchy() {
        let produced: BTreeSet<ErrorCode> =
            one_error_per_code().iter().map(DomainError::code).collect();
        let defined: BTreeSet<ErrorCode> = ErrorCode::ALL.iter().copied().collect();
        assert_eq!(produced, defined);
    }

    #[test]
    fn every_payload_uses_the_code_and_its_fixed_safe_message() {
        for error in one_error_per_code() {
            let payload = error.to_payload(None);
            assert_eq!(payload.code(), error.code());
            assert_eq!(payload.message(), error.code().safe_message());
            assert_eq!(payload.request_id(), None);
        }
    }

    #[test]
    fn requirement_outcomes_map_to_typed_codes_and_fields() -> Result<(), Box<dyn Error>> {
        let request_id = RequestId::parse(REQUEST)?;
        let cases: Vec<(DomainError, ErrorCode, Option<&str>)> = vec![
            // Requirement 1.5: cross-realm or relay requests.
            (
                IsolationError::RealmMismatch.into(),
                ErrorCode::RealmMismatch,
                None,
            ),
            (
                IsolationError::CrossServerForbidden.into(),
                ErrorCode::CrossServerForbidden,
                None,
            ),
            // Requirement 4.6: unsupported major protocol version.
            (
                ProtocolError::UnsupportedVersion { received: 2 }.into(),
                ErrorCode::UnsupportedVersion,
                None,
            ),
            (
                ProtocolError::MalformedMessage {
                    field: Some(ErrorField::from_static("payload.content")),
                }
                .into(),
                ErrorCode::MalformedMessage,
                Some("payload.content"),
            ),
            // Requirement 5.4: host rejection.
            (
                SessionError::JoinRejected.into(),
                ErrorCode::JoinRejected,
                None,
            ),
            // Requirement 5.6: participant capacity.
            (SessionError::Full.into(), ErrorCode::SessionFull, None),
            // Requirement 7.6: empty, over-limit, or rate-exceeding chat.
            (
                ChatError::EmptyMessage.into(),
                ErrorCode::EmptyMessage,
                Some("content"),
            ),
            (
                ChatError::MessageTooLong.into(),
                ErrorCode::MessageTooLong,
                Some("content"),
            ),
            (
                rate_limited(LimitedOperation::Message, None),
                ErrorCode::RateLimited,
                None,
            ),
            // Requirement 11.5: moves on a concluded game.
            (
                GameError::InactiveGame.into(),
                ErrorCode::InactiveGame,
                None,
            ),
            (
                GameError::CellOutOfRange.into(),
                ErrorCode::CellOutOfRange,
                Some("cell"),
            ),
            // Requirements 11.1 through 11.3: invitations scoped to another
            // participant and answered only while active.
            (
                GameError::InviteeUnavailable.into(),
                ErrorCode::InviteeUnavailable,
                Some("invitee_id"),
            ),
            (
                GameError::InvitationUnavailable.into(),
                ErrorCode::InactiveGame,
                Some("invitation_id"),
            ),
            // Requirement 14.4: rate and capacity limits.
            (
                LimitError::CapacityExceeded { retry_after: None }.into(),
                ErrorCode::CapacityExceeded,
                None,
            ),
            (
                rate_limited(LimitedOperation::NameChange, None),
                ErrorCode::NameChangeLimited,
                None,
            ),
            (
                IdentityError::InvalidDisplayName.into(),
                ErrorCode::InvalidDisplayName,
                Some("display_name"),
            ),
        ];

        for (error, code, field) in cases {
            let payload = error.to_payload(Some(request_id.clone()));
            assert_eq!(payload.code(), code);
            assert_eq!(payload.field().map(ErrorField::as_str), field);
            assert_eq!(payload.request_id(), Some(&request_id));
        }
        Ok(())
    }

    #[test]
    fn payloads_exclude_internal_causes_and_sensitive_inputs() -> Result<(), Box<dyn Error>> {
        const SENTINEL: &str = "sentinel-cause-7f3a";
        let pin = Pin::new("042731")?;
        let token = UploadToken::new("upload-token-sentinel")?;
        let cause = format!(
            "{SENTINEL} pin={} token={} path=/tmp/{SENTINEL}/report.pdf body=hello-secret-chat",
            pin.expose_secret(),
            token.expose_secret(),
        );
        let forbidden = [
            SENTINEL,
            "042731",
            "upload-token-sentinel",
            "report.pdf",
            "hello-secret-chat",
            "/tmp",
        ];

        let errors: Vec<DomainError> = vec![
            InternalError::temporary_storage(std::io::Error::other(cause.clone())).into(),
            InternalError::temporary_storage(cause.clone()).into(),
            unavailable(UnavailableReason::IncorrectPin),
            rate_limited(LimitedOperation::PinAttempt, Some(Duration::from_secs(3))),
            ChatError::MessageTooLong.into(),
        ];

        for error in &errors {
            let payload = error.to_payload(None);
            let json = serde_json::to_string(&payload)?;
            let display = error.to_string();
            for secret in forbidden {
                assert!(!payload.message().contains(secret));
                assert!(!json.contains(secret));
                assert!(!display.contains(secret));
            }
        }

        // The cause stays available for server-side tracing only.
        let traced = errors
            .first()
            .and_then(|error| error.source())
            .map(ToString::to_string);
        assert!(traced.is_some_and(|text| text.contains(SENTINEL)));
        Ok(())
    }

    #[test]
    fn pin_failures_do_not_reveal_session_membership() {
        let reasons = [
            UnavailableReason::NotFound,
            UnavailableReason::IncorrectPin,
            UnavailableReason::PinExpired,
            UnavailableReason::Closing,
        ];
        let payloads: Vec<ErrorPayload> = reasons
            .iter()
            .map(|reason| unavailable(*reason).to_payload(None))
            .collect();
        let displays: BTreeSet<String> = reasons
            .iter()
            .map(|reason| unavailable(*reason).to_string())
            .collect();

        let incorrect = unavailable(UnavailableReason::IncorrectPin).to_payload(None);
        let expired = unavailable(UnavailableReason::PinExpired).to_payload(None);
        assert_eq!(incorrect, expired);
        assert_eq!(incorrect.code(), ErrorCode::SessionUnavailable);
        assert!(payloads.iter().all(|payload| *payload == incorrect));
        assert_eq!(displays.len(), 1);
        assert_eq!(incorrect.field(), None);
        assert_eq!(incorrect.retry_after_ms(), None);

        // A rate-limited PIN attempt is indistinguishable from any other
        // rate-limited operation with the same delay.
        let retry = Some(Duration::from_secs(5));
        let limited_pin = rate_limited(LimitedOperation::PinAttempt, retry).to_payload(None);
        let limited_join = rate_limited(LimitedOperation::Join, retry).to_payload(None);
        let limited_chat = rate_limited(LimitedOperation::Message, retry).to_payload(None);
        let limited_create = rate_limited(LimitedOperation::SessionCreate, retry).to_payload(None);
        assert_eq!(limited_pin, limited_create);
        assert_eq!(limited_pin, limited_join);
        assert_eq!(limited_pin, limited_chat);
        assert_eq!(limited_pin.code(), ErrorCode::RateLimited);
        assert_eq!(limited_pin.field(), None);
        assert!(!limited_pin.message().to_lowercase().contains("session"));
    }

    #[test]
    fn retry_metadata_is_bounded_and_limited_to_limit_errors() {
        let retry_ms = |retry_after| {
            rate_limited(LimitedOperation::Message, retry_after)
                .to_payload(None)
                .retry_after_ms()
        };
        assert_eq!(retry_ms(Some(Duration::from_millis(1_500))), Some(1_500));
        assert_eq!(retry_ms(Some(Duration::from_micros(1_001))), Some(2));
        assert_eq!(
            retry_ms(Some(Duration::from_secs(86_400))),
            Some(MAX_RETRY_AFTER_MS)
        );
        assert_eq!(retry_ms(Some(Duration::MAX)), Some(MAX_RETRY_AFTER_MS));
        assert_eq!(retry_ms(None), None);

        let delay = Some(Duration::from_secs(2));
        let capacity = DomainError::from(LimitError::CapacityExceeded { retry_after: delay });
        let upload = DomainError::from(LimitError::UploadLimitExceeded { retry_after: delay });
        let rename = rate_limited(LimitedOperation::NameChange, delay);
        for error in [capacity, upload, rename] {
            assert_eq!(error.to_payload(None).retry_after_ms(), Some(2_000));
        }

        for error in one_error_per_code() {
            if !error.code().permits_retry_after() {
                assert_eq!(error.retry_after(), None);
                assert_eq!(error.to_payload(None).retry_after_ms(), None);
            }
        }
    }

    #[test]
    fn configuration_errors_name_the_field_without_a_value() {
        let error = DomainError::from(ConfigurationError::Invalid {
            field: "LOCALCHAT_MAX_PARTICIPANTS",
            expected: "a positive integer",
        });
        assert_eq!(
            error.to_string(),
            "invalid configuration value for LOCALCHAT_MAX_PARTICIPANTS: expected a positive integer"
        );
        assert_eq!(error.code(), ErrorCode::InvalidConfig);
        assert_eq!(error.to_payload(None).field(), None);
    }
}
