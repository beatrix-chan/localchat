//! Application-independent domain foundation for LocalChat.

pub mod clock;
pub mod identifier;
pub mod random;
pub mod secret;

pub use clock::{Clock, ClockError, DeterministicClock, SystemClock, Timestamp, TimestampError};
pub use identifier::{
    ConnectionId, DiscoveryId, GameId, IdentifierError, MessageId, ParticipantId, RequestId,
    SessionId, TransferId,
};
pub use random::{DeterministicRandomSource, RandomError, RandomSource};
pub use secret::{Pin, ReconnectCredential, SecretError, SecretString, UploadToken};
