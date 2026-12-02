//! One WebSocket connection's server-held state and its frame handling.
//!
//! [`Connection`] does no I/O. The socket driver feeds it decoded frames and
//! subscription updates, and it returns the envelopes to send, in order.
//! Keeping the logic synchronous means no lock is ever held across an
//! `.await` and the whole command path can be tested without sockets.
//!
//! # Identity
//!
//! The connection's identifier, peer scope, and binding are server-issued.
//! The binding changes only through [`ConnectionUpdate`]s from the session
//! subscription and through resynchronization, never through a client
//! payload. Every command runs with a [`CommandContext`] built from these
//! fields alone.

use crate::diagnostics::{self, ConnectionEnd, FrameKind, Route};
use crate::registry::{ConnectionUpdate, SessionSubscription, SubscriptionError};
use crate::state::{Admission, ServiceState};
use skeleton_core::protocol::system::{ServerShutdown, SystemEvent};
use skeleton_core::{
    ClientEnvelope, CommandContext, ConnectionBinding, ConnectionId, DecodeOutcome, DomainError,
    Envelope, ErrorField, ErrorPayload, ProtocolCodec, ProtocolError, RateScope, ServerEnvelope,
    ServerEvent, SessionError, SessionId,
};

const SESSION_FIELD: ErrorField = ErrorField::from_static("session");

/// Which sessions a connection's route lets it address.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RouteScope {
    /// `/api/events`: any command the protocol allows.
    Any,
    /// `/api/sessions/<session>/events`: only commands addressing this
    /// session.
    Session(SessionId),
}

impl RouteScope {
    /// Returns the route for diagnostics, without the addressed session,
    /// which the client chose.
    const fn route(&self) -> Route {
        match self {
            Self::Any => Route::Events,
            Self::Session(_) => Route::SessionEvents,
        }
    }

    /// Fails with `MALFORMED_MESSAGE` naming `session` when `envelope` does
    /// not address the route's session.
    pub(crate) fn admits(&self, envelope: &ClientEnvelope) -> Result<(), DomainError> {
        match self {
            Self::Any => Ok(()),
            Self::Session(session_id) if envelope.session() == Some(session_id) => Ok(()),
            Self::Session(_) => Err(ProtocolError::MalformedMessage {
                field: Some(SESSION_FIELD),
            }
            .into()),
        }
    }
}

/// Returns an uncorrelated `server.shutdown` notice that names `session`.
pub(crate) fn shutdown_notice(session: Option<SessionId>) -> Option<ServerEnvelope> {
    let event = ServerEvent::System(SystemEvent::ServerShutdown(ServerShutdown {}));
    Envelope::new(session, None, event).ok()
}

/// The server-held state of one WebSocket connection.
pub(crate) struct Connection {
    service: ServiceState,
    id: ConnectionId,
    peer_scope: RateScope,
    route: RouteScope,
    binding: ConnectionBinding,
    subscription: Option<SessionSubscription>,
}

impl Connection {
    /// Starts an unbound connection.
    pub(crate) fn new(service: ServiceState, admission: Admission, route: RouteScope) -> Self {
        let Admission {
            connection_id,
            peer_scope,
        } = admission;
        diagnostics::connection_opened(service.realm(), &connection_id, route.route());
        Self {
            service,
            id: connection_id,
            peer_scope,
            route,
            binding: ConnectionBinding::Unbound,
            subscription: None,
        }
    }

    /// Returns the server-issued connection identifier.
    #[cfg(test)]
    pub(crate) const fn id(&self) -> &ConnectionId {
        &self.id
    }

    /// Returns the connection's current server-issued binding.
    #[cfg(test)]
    pub(crate) const fn binding(&self) -> &ConnectionBinding {
        &self.binding
    }

    /// Returns whether the connection follows a session's live updates.
    pub(crate) const fn is_subscribed(&self) -> bool {
        self.subscription.is_some()
    }

    /// Builds the trusted context for one command from server-held state
    /// only.
    pub(crate) fn context(&self) -> Result<CommandContext, DomainError> {
        Ok(CommandContext {
            realm: self.service.realm(),
            connection_id: self.id.clone(),
            binding: self.binding.clone(),
            peer_scope: self.peer_scope.clone(),
            received_at: self.service.instant(),
            now: self.service.now()?,
        })
    }

    /// Handles one text frame and returns the envelopes to send.
    ///
    /// Malformed frames, unsupported versions, events sent in the wrong
    /// direction, and rejected commands are answered with a `system.error`,
    /// correlated when the frame carried a valid `request_id`. An unknown
    /// event is answered with `FEATURE_UNAVAILABLE` naming `type`. None of
    /// these closes the connection. An accepted command's responses arrive
    /// through the session subscription, which is drained before returning
    /// so the next command sees any binding the command produced.
    pub(crate) fn handle_frame(&mut self, bytes: &[u8]) -> Vec<ServerEnvelope> {
        let mut outbound = Vec::new();
        let realm = self.service.realm();
        match self.service.codec().decode_client(bytes) {
            Err(error) => {
                diagnostics::frame_rejected(realm, &self.id, FrameKind::Text, error.error().code());
                outbound.push(self.error(error.to_payload()));
            }
            Ok(DecodeOutcome::Unknown(unknown)) => {
                // The name is client-chosen, so only its length is recorded.
                let name_bytes = unknown.event_name().as_str().len();
                diagnostics::unknown_event(realm, &self.id, name_bytes);
                outbound.push(self.error(unknown.to_payload()));
            }
            Ok(DecodeOutcome::Known(envelope)) => self.command(envelope, &mut outbound),
        }
        self.drain(&mut outbound);
        outbound
    }

    /// Answers a binary frame. The protocol uses JSON text frames only.
    pub(crate) fn handle_binary_frame(&mut self) -> Vec<ServerEnvelope> {
        let error = DomainError::from(ProtocolError::MalformedMessage { field: None });
        diagnostics::frame_rejected(
            self.service.realm(),
            &self.id,
            FrameKind::Binary,
            error.code(),
        );
        let mut outbound = vec![self.error(error.to_payload(None))];
        self.drain(&mut outbound);
        outbound
    }

    /// Applies one subscription result and everything already queued after
    /// it, and returns the envelopes to send.
    pub(crate) fn handle_update(
        &mut self,
        update: Result<ConnectionUpdate, SubscriptionError>,
    ) -> Vec<ServerEnvelope> {
        let mut outbound = Vec::new();
        if self.apply(update, &mut outbound) {
            self.drain(&mut outbound);
        }
        outbound
    }

    /// Returns every update already queued for this connection without
    /// waiting.
    #[cfg(test)]
    pub(crate) fn pending(&mut self) -> Vec<ServerEnvelope> {
        let mut outbound = Vec::new();
        self.drain(&mut outbound);
        outbound
    }

    /// Waits for the next subscription update. Never completes while the
    /// connection has no subscription. Cancel-safe.
    pub(crate) async fn next_update(&mut self) -> Result<ConnectionUpdate, SubscriptionError> {
        match self.subscription.as_mut() {
            Some(subscription) => subscription.recv().await,
            None => std::future::pending().await,
        }
    }

    /// Returns the `server.shutdown` notice for this connection. It names
    /// the session only for an admitted participant.
    pub(crate) fn shutdown_notice(&self) -> Option<ServerEnvelope> {
        shutdown_notice(self.visible_session())
    }

    /// Builds a `system.error` envelope for this connection.
    pub(crate) fn error(&self, payload: ErrorPayload) -> ServerEnvelope {
        ServerEnvelope::error(self.visible_session(), payload)
    }

    /// Records why the connection ended, then reports the disconnection.
    /// `timed_out` is whether closing the socket exceeded the shutdown
    /// timeout.
    pub(crate) fn close(&mut self, end: ConnectionEnd, timed_out: bool) {
        diagnostics::connection_closed(self.service.realm(), &self.id, end, timed_out);
        self.disconnect();
    }

    /// Reports that the transport closed.
    ///
    /// An admitted participant enters its reconnect grace period and a
    /// pending join request is withdrawn, through the registry like every
    /// other change. The connection is unbound afterwards.
    pub(crate) fn disconnect(&mut self) {
        self.subscription = None;
        let binding = std::mem::replace(&mut self.binding, ConnectionBinding::Unbound);
        let Some(session_id) = binding.session_id() else {
            return;
        };
        let now = match self.service.now() {
            Ok(now) => now,
            Err(error) => {
                diagnostics::disconnect_unrecorded(self.service.realm(), &self.id, error.code());
                return;
            }
        };
        let policy = self.service.dispatcher().policies().reconnect;
        let connection_id = &self.id;
        let applied = self
            .service
            .registry()
            .apply(self.service.realm(), session_id, |session| {
                session.disconnect(connection_id, &policy, now).into()
            });
        // An unavailable session has already ended, so nothing is owed.
        if let Ok(committed) = applied {
            self.service.finish_transition(committed);
        }
    }

    /// Checks the route and runs one decoded command through the authority.
    fn command(&mut self, envelope: ClientEnvelope, outbound: &mut Vec<ServerEnvelope>) {
        let request_id = envelope.request_id().cloned();
        let event_type = envelope.event_type();
        let realm = self.service.realm();
        let result = self
            .route
            .admits(&envelope)
            .and_then(|()| self.context())
            .and_then(|context| self.service.execute(&context, envelope));
        match result {
            Ok(mut committed) => {
                diagnostics::command_accepted(
                    realm,
                    &self.id,
                    event_type,
                    &committed.session_id,
                    committed.published,
                );
                if let Some(subscription) = committed.subscription.take() {
                    self.subscription = Some(subscription);
                }
                self.service.finish_transition(committed);
            }
            Err(error) => {
                diagnostics::command_rejected(realm, &self.id, event_type, &error);
                outbound.push(self.error(error.to_payload(request_id)));
            }
        }
    }

    /// Applies every update already queued, without waiting.
    ///
    /// Stops after a resynchronization; the replacement subscription's
    /// updates arrive through [`next_update`](Self::next_update).
    fn drain(&mut self, outbound: &mut Vec<ServerEnvelope>) {
        while let Some(subscription) = self.subscription.as_mut() {
            let update = match subscription.try_recv() {
                Ok(None) => return,
                Ok(Some(update)) => Ok(update),
                Err(error) => Err(error),
            };
            if !self.apply(update, outbound) {
                return;
            }
        }
    }

    /// Applies one subscription result. Returns `false` after a
    /// resynchronization or a closed subscription.
    fn apply(
        &mut self,
        update: Result<ConnectionUpdate, SubscriptionError>,
        outbound: &mut Vec<ServerEnvelope>,
    ) -> bool {
        match update {
            Ok(ConnectionUpdate::Event { envelope, .. }) => outbound.push(envelope),
            Ok(ConnectionUpdate::Bind { binding, .. }) => self.binding = binding,
            Ok(ConnectionUpdate::Detach { .. }) => {
                self.binding = ConnectionBinding::Unbound;
                self.subscription = None;
            }
            Err(SubscriptionError::Lagged { skipped }) => {
                self.resync(skipped, outbound);
                return false;
            }
            Err(SubscriptionError::Closed) => {
                self.subscription = None;
                // The session ended without detaching this connection.
                if self.binding != ConnectionBinding::Unbound {
                    self.binding = ConnectionBinding::Unbound;
                    let closed = DomainError::from(SubscriptionError::Closed);
                    outbound.push(self.error(closed.to_payload(None)));
                }
                return false;
            }
        }
        true
    }

    /// Replaces a lagging subscription with the canonical state.
    ///
    /// Sends `BROADCAST_LAGGED`, then the canonical `session.snapshot` and
    /// `chat.history` for an admitted participant, so the client never
    /// continues from an incomplete stream. A session that is gone, or that
    /// detached this connection while it lagged, leaves the connection
    /// unbound and is reported as `SESSION_CLOSED`.
    fn resync(&mut self, skipped: u64, outbound: &mut Vec<ServerEnvelope>) {
        let Some(subscription) = self.subscription.take() else {
            return;
        };
        let realm = self.service.realm();
        let session_id = subscription.session_id().clone();
        let resync = self.service.registry().resync(realm, &session_id, &self.id);
        drop(subscription);
        let lagged = DomainError::from(SubscriptionError::Lagged { skipped });
        let restored = match resync {
            Ok(resync) if resync.binding != ConnectionBinding::Unbound => {
                self.binding = resync.binding;
                self.subscription = resync.subscription;
                outbound.push(self.error(lagged.to_payload(None)));
                outbound.extend(resync.events);
                true
            }
            Ok(_) | Err(_) => {
                self.binding = ConnectionBinding::Unbound;
                outbound.push(self.error(lagged.to_payload(None)));
                let closed = DomainError::from(SessionError::Closed);
                outbound.push(self.error(closed.to_payload(None)));
                false
            }
        };
        diagnostics::connection_resynchronized(realm, &self.id, &session_id, skipped, restored);
    }

    /// The session a `system.error` or notice may name: only an admitted
    /// participant's own session, so join requesters never learn it early.
    fn visible_session(&self) -> Option<SessionId> {
        match &self.binding {
            ConnectionBinding::Participant { session_id, .. } => Some(session_id.clone()),
            ConnectionBinding::PendingJoin { .. } | ConnectionBinding::Unbound => None,
        }
    }
}
