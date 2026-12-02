//! Trusted, server-issued command context.

use crate::rate_limit::RateScope;
use crate::{ConnectionId, ParticipantId, Realm, SessionId, Timestamp};
use std::time::Instant;

/// What one connection is bound to, as recorded by the server.
///
/// The server issues and updates bindings from
/// [`Transition::bindings`](super::Transition::bindings) and
/// [`CleanupAction::DetachConnection`](crate::CleanupAction::DetachConnection).
/// Client payloads never set them.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum ConnectionBinding {
    /// The connection is not part of any session. It may create a session,
    /// ask to join one, or reconnect.
    Unbound,
    /// The connection is waiting for the host of `session_id` to decide on
    /// its join request. It is not a participant.
    PendingJoin {
        /// The session the request waits on.
        session_id: SessionId,
    },
    /// The connection carries an admitted participant.
    Participant {
        /// The participant's session.
        session_id: SessionId,
        /// The server-issued participant identifier.
        participant_id: ParticipantId,
    },
}

impl ConnectionBinding {
    /// Returns the bound session, if any.
    #[must_use]
    pub const fn session_id(&self) -> Option<&SessionId> {
        match self {
            Self::Unbound => None,
            Self::PendingJoin { session_id } | Self::Participant { session_id, .. } => {
                Some(session_id)
            }
        }
    }

    /// Returns the bound participant, if any.
    #[must_use]
    pub const fn participant_id(&self) -> Option<&ParticipantId> {
        match self {
            Self::Participant { participant_id, .. } => Some(participant_id),
            Self::Unbound | Self::PendingJoin { .. } => None,
        }
    }
}

/// The trusted context of one decoded command.
///
/// The transport adapter builds this from server-issued connection state
/// only: the realm of the route that received the frame, the connection's
/// identifier and current [`ConnectionBinding`], the trusted peer scope, and
/// the server clocks. Nothing here comes from the command payload or the
/// envelope's client-supplied `session` field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandContext {
    /// The realm of the server route that received the command.
    pub realm: Realm,
    /// The server-issued connection identifier.
    pub connection_id: ConnectionId,
    /// What the connection is currently bound to.
    pub binding: ConnectionBinding,
    /// The trusted scope that pays for operations performed before
    /// admission, namely PIN attempts, joins, and session creations. Normally
    /// [`RateScope::Address`] for the peer. Never the target session.
    pub peer_scope: RateScope,
    /// The monotonic instant at which the server received the command. Rate
    /// limits are evaluated at this instant.
    pub received_at: Instant,
    /// The server wall-clock time used for canonical timestamps and
    /// deadlines.
    pub now: Timestamp,
}
