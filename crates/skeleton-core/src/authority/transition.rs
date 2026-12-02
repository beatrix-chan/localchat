//! Declarative results of accepted commands.

use super::context::ConnectionBinding;
use crate::protocol::system::SystemEvent;
use crate::protocol::{Envelope, ServerEnvelope, ServerEvent, SessionScope};
use crate::session::{CleanupAction, Delivery};
use crate::{ConnectionId, ProtocolError, RequestId, SessionId};

/// A connection's new server-issued binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingUpdate {
    /// The connection whose binding changes.
    pub connection_id: ConnectionId,
    /// The new binding.
    pub binding: ConnectionBinding,
}

/// The result of one accepted command.
///
/// The dispatcher has already applied the canonical state change to the
/// session. The server then executes the rest in order, after releasing the
/// session:
///
/// 1. Record every entry of [`bindings`](Self::bindings).
/// 2. Send every entry of [`deliveries`](Self::deliveries) in order.
/// 3. Run every step of [`cleanup`](Self::cleanup) in order. A
///    [`CleanupAction::DetachConnection`] step returns that connection to
///    [`ConnectionBinding::Unbound`].
///
/// Build each outgoing envelope with [`Transition::envelope_for`], which
/// applies the correlation and session-field rules.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transition {
    /// The session the command acted on.
    pub session_id: SessionId,
    /// The connection that sent the command.
    pub origin: ConnectionId,
    /// The command's `request_id`.
    pub request_id: RequestId,
    /// New connection bindings.
    pub bindings: Vec<BindingUpdate>,
    /// Responses and broadcasts.
    pub deliveries: Vec<Delivery>,
    /// Ordered follow-up steps, such as departure or session-close cleanup.
    pub cleanup: Vec<CleanupAction>,
}

impl Transition {
    pub(crate) const fn new(
        session_id: SessionId,
        origin: ConnectionId,
        request_id: RequestId,
    ) -> Self {
        Self {
            session_id,
            origin,
            request_id,
            bindings: Vec::new(),
            deliveries: Vec::new(),
            cleanup: Vec::new(),
        }
    }

    /// Builds the envelope that carries `delivery` to `connection_id`.
    ///
    /// - `request_id` is the delivery's stored correlation when it has one,
    ///   such as a host decision answering a requester's `session.join`.
    ///   Otherwise a copy that reaches [`origin`](Self::origin) is correlated
    ///   with this command's [`request_id`](Self::request_id), and copies for
    ///   other connections are uncorrelated.
    /// - `session` is set only for events whose catalog entry requires it.
    ///   Join requesters therefore never learn the session identifier before
    ///   they are admitted.
    ///
    /// Fails only when the result would break a catalog rule.
    pub fn envelope_for(
        &self,
        delivery: &Delivery,
        connection_id: &ConnectionId,
    ) -> Result<ServerEnvelope, ProtocolError> {
        let session = (delivery.event.event_type().session_scope() == SessionScope::Required)
            .then(|| self.session_id.clone());
        if let ServerEvent::System(SystemEvent::Error(payload)) = &delivery.event {
            // An error envelope takes its correlation from its payload.
            return Ok(ServerEnvelope::error(session, payload.clone()));
        }
        let request_id = delivery
            .request_id
            .clone()
            .or_else(|| (*connection_id == self.origin).then(|| self.request_id.clone()));
        Envelope::new(session, request_id, delivery.event.clone())
    }
}
