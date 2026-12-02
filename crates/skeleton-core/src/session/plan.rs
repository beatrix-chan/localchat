//! Declarative outputs of session transitions.
//!
//! Transitions never send, close, or delete anything themselves. They return
//! [`Delivery`] values and ordered [`CleanupAction`] steps that the server
//! executes after releasing the session guard.

use crate::protocol::presence::{ParticipantLeft, PresenceEvent};
use crate::protocol::session::{SessionClosed, SessionEvent};
use crate::protocol::system::{ServerShutdown, SessionExpired, SystemEvent};
use crate::protocol::{Envelope, ServerEnvelope, ServerEvent, SessionScope};
use crate::{ConnectionId, ParticipantId, ProtocolError, Realm, RequestId, SessionId, TransferId};

/// Who receives one server event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Recipient {
    /// Every admitted participant with a live connection, as of the end of
    /// the transition.
    Participants,
    /// Every admitted participant with a live connection except one.
    ParticipantsExcept(ParticipantId),
    /// One admitted participant.
    Participant(ParticipantId),
    /// One connection that is not an admitted participant, such as a join
    /// requester or a participant who has just left or whose session ended.
    Connection(ConnectionId),
}

/// One server event and its recipient.
///
/// `request_id` is set only when Core stored the correlation itself, such as
/// the `session.join` that a later host decision answers. The command
/// dispatcher correlates copies sent to the current command's sender.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Delivery {
    /// The recipient.
    pub recipient: Recipient,
    /// The stored request identifier this event answers, if any.
    pub request_id: Option<RequestId>,
    /// The canonical event.
    pub event: ServerEvent,
}

impl Delivery {
    pub(crate) const fn broadcast(recipient: Recipient, event: ServerEvent) -> Self {
        Self {
            recipient,
            request_id: None,
            event,
        }
    }

    /// Builds the envelope that carries this delivery within `session_id`.
    ///
    /// - `request_id` is the delivery's stored correlation when it has one.
    ///   Otherwise it is `fallback_request_id`, which callers set only for
    ///   the copy sent to the connection whose command produced the
    ///   delivery. Server-initiated deliveries pass `None`.
    /// - `system.error` takes its correlation from its payload.
    /// - `session` is set only for events whose catalog entry requires it,
    ///   so join requesters never learn the session identifier before they
    ///   are admitted.
    ///
    /// [`Transition::envelope_for`](crate::Transition::envelope_for) applies
    /// the same rules. Fails only when the result would break a catalog rule.
    pub fn into_envelope(
        self,
        session_id: &SessionId,
        fallback_request_id: Option<RequestId>,
    ) -> Result<ServerEnvelope, ProtocolError> {
        let session = (self.event.event_type().session_scope() == SessionScope::Required)
            .then(|| session_id.clone());
        if let ServerEvent::System(SystemEvent::Error(payload)) = self.event {
            // An error envelope takes its correlation from its payload.
            return Ok(ServerEnvelope::error(session, payload));
        }
        let request_id = self.request_id.or(fallback_request_id);
        Envelope::new(session, request_id, self.event)
    }
}

/// Why a session ended.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CloseReason {
    /// The host sent `session.close`.
    HostClosed,
    /// The host sent `session.leave` or its connection grace period ended.
    /// No other participant can approve joins or end the session, so the
    /// session ends with the host.
    HostLeft,
    /// The session reached its lifetime or inactivity deadline.
    Expired,
    /// The server is shutting down.
    Shutdown,
}

impl CloseReason {
    /// Returns the lifecycle notice sent to every participant.
    ///
    /// `session.closed` for host actions, `session.expired` for expiry, and
    /// `server.shutdown` for shutdown.
    #[must_use]
    pub const fn notice(self) -> ServerEvent {
        match self {
            Self::HostClosed | Self::HostLeft => {
                ServerEvent::Session(SessionEvent::Closed(SessionClosed {}))
            }
            Self::Expired => ServerEvent::System(SystemEvent::SessionExpired(SessionExpired {})),
            Self::Shutdown => ServerEvent::System(SystemEvent::ServerShutdown(ServerShutdown {})),
        }
    }
}

/// One idempotent step of a cleanup plan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CleanupAction {
    /// Revoke every grant the server holds for this participant and end
    /// anything the participant owns. Core has already revoked or retired
    /// the participant's reconnect credential in session state.
    RevokeParticipant {
        /// The departing participant.
        participant_id: ParticipantId,
    },
    /// Delete every temporary file owned by the session. A server without
    /// file transfer treats this as a no-op.
    DeleteTemporaryFiles {
        /// The owning session.
        session_id: SessionId,
    },
    /// Stop accepting bytes for one transfer: refuse its upload token and
    /// end any upload stream in progress. Core has already removed the
    /// upload authorization from the transfer state.
    RevokeUploadAuthorization {
        /// The transfer whose authorization is revoked.
        transfer_id: TransferId,
    },
    /// Delete the temporary file of one transfer. Nothing to delete is not
    /// an error.
    DeleteTemporaryFile {
        /// The transfer whose temporary file is deleted.
        transfer_id: TransferId,
    },
    /// Send one notice while the connection is still writable.
    Notify(Box<Delivery>),
    /// Stop routing this session's events to the connection and end its
    /// session-scoped connection task.
    DetachConnection {
        /// The connection to detach.
        connection_id: ConnectionId,
    },
    /// Remove the session record from the registry.
    RemoveSession {
        /// The session to remove.
        session_id: SessionId,
    },
}

impl CleanupAction {
    pub(crate) fn notify(delivery: Delivery) -> Self {
        Self::Notify(Box::new(delivery))
    }
}

/// The ordered cleanup for a session that has ended.
///
/// When Core returns a plan, the session is already marked closing, rejects
/// every new operation, and holds no participants, join requests, chat
/// history, game invitations, or games. Run the
/// steps in order: revocations and file deletion come first, then notices,
/// then connection detachment, and finally registry removal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClosePlan {
    /// The session that ended.
    pub session_id: SessionId,
    /// The session's realm.
    pub realm: Realm,
    /// Why the session ended.
    pub reason: CloseReason,
    /// The ordered cleanup steps.
    pub steps: Vec<CleanupAction>,
}

/// Builds the `participant.left` broadcast for one participant.
pub(crate) fn participant_left(participant_id: &ParticipantId) -> ServerEvent {
    ServerEvent::Presence(PresenceEvent::ParticipantLeft(ParticipantLeft {
        participant_id: participant_id.clone(),
    }))
}
