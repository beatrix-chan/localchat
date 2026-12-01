//! Application-independent domain foundation for LocalChat.

pub mod clock;
pub mod error;
pub mod identifier;
pub mod protocol;
pub mod random;
pub mod secret;

pub use clock::{Clock, ClockError, DeterministicClock, SystemClock, Timestamp, TimestampError};
pub use error::{
    Capability, ChatError, ConfigurationError, DomainError, ErrorCause, FeatureUnavailable,
    GameError, IdentityError, InternalError, IsolationError, LimitError, LimitedOperation,
    ProtocolError, SessionError, TransferError, UnavailableReason,
};
pub use identifier::{
    ConnectionId, DiscoveryId, GameId, IdentifierError, MessageId, ParticipantId, RequestId,
    SessionId, TransferId,
};
pub use protocol::{
    ErrorCode, ErrorField, ErrorPayload, InvalidErrorField, InvalidErrorPayload,
    MAX_ERROR_FIELD_BYTES, MAX_ERROR_MESSAGE_BYTES, MAX_RETRY_AFTER_MS,
};
pub use random::{DeterministicRandomSource, RandomError, RandomSource};
pub use secret::{Pin, ReconnectCredential, SecretError, SecretString, UploadToken};
