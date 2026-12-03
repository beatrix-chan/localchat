//! Application-independent domain foundation for LocalChat.

pub mod authority;
pub mod capability;
pub mod clock;
pub mod error;
pub mod game;
pub mod identifier;
pub mod identity;
#[cfg(any(test, feature = "parity"))]
pub mod parity;
pub mod protocol;
pub mod random;
pub mod rate_limit;
pub mod realm;
pub mod secret;
pub mod session;
pub mod transfer;

pub use authority::{
    BindingUpdate, CommandContext, CommandDispatcher, CommandPolicies, ConnectionBinding,
    SessionStore, Transition,
};
pub use capability::CapabilitySet;
pub use clock::{Clock, ClockError, DeterministicClock, SystemClock, Timestamp, TimestampError};
pub use error::{
    Capability, ChatError, ConfigurationError, DomainError, ErrorCause, FeatureUnavailable,
    GameError, IdentityError, InternalError, IsolationError, LimitError, LimitedOperation,
    ProtocolError, SessionError, TransferError, UnavailableReason,
};
pub use game::{GameDefinition, GameInstance, GameStart, MoveTiming, TicTacToe, TurnBasedGame};
pub use identifier::{
    ConnectionId, DiscoveryId, GameId, IdentifierError, InvitationId, JoinRequestId, MessageId,
    ParticipantId, RequestId, SessionId, TransferId,
};
pub use identity::{
    generate_display_name, initial_display_name, label_participants, sanitize_display_name,
    validate_display_name, DisplayName, InitialDisplayName, InvalidCharacterClass, NameError,
    NamePolicy, NamePolicyError, ParticipantLabel,
};
pub use protocol::{
    ClientEnvelope, ClientEvent, DecodeError, DecodeOutcome, Envelope, ErrorCode, ErrorField,
    ErrorPayload, EventType, InvalidErrorField, InvalidErrorPayload, JsonCodec, ProtocolCodec,
    ServerDecodeOutcome, ServerEnvelope, ServerEvent, MAX_ERROR_FIELD_BYTES,
    MAX_ERROR_MESSAGE_BYTES, MAX_RETRY_AFTER_MS, PROTOCOL_VERSION,
};
#[cfg(test)]
pub use random::DeterministicRandomSource;
pub use random::{RandomError, RandomSource};
pub use rate_limit::{
    RateAdmission, RateLimiter, RateLimiters, RatePolicies, RatePolicy, RatePolicyError, RateScope,
};
pub use realm::Realm;
pub use secret::{Pin, ReconnectCredential, SecretError, SecretString, UploadToken};
pub use session::{
    generate_pin, prepare_create, prepare_join, ChatAccepted, ChatLimits, ChatPolicy, ChatSender,
    CleanupAction, ClosePlan, CloseReason, CreateSession, CreatedSession, Delivery, Departure,
    Disconnection, GameInvitation, GameLeft, GameLimits, GamePolicy, InvitationAccepted,
    InvitationDeclined, InvitationSent, JoinApproved, JoinAttempt, JoinRejection, JoinRequested,
    JoinRequester, MoveAccepted, NameChangeRequest, NameChanged, Participant,
    ParticipantConnection, ParticipantDeparture, PendingJoin, Recipient, ReconnectLimits,
    ReconnectPolicy, Reconnection, Session, SessionDirectory, SessionLifecycle, SessionLimits,
    SessionPolicy, SessionPolicyError,
};
pub use transfer::{
    validate_file_request, DeclaredFile, FileRequestError, RequestConditions, SanitizedFileName,
    TransferFailure, TransferLimits, TransferOutcome, TransferPolicy, TransferState,
    TransferStatus, TransferTermination, UntrustedContentType, UploadAuthorization, UploadBinding,
    ValidatedFileRequest,
};
