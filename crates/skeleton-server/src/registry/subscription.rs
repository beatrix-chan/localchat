//! Per-connection views of a session's live updates.

use skeleton_core::{
    ConnectionBinding, ConnectionId, DomainError, InternalError, ServerEnvelope, SessionError,
    SessionId,
};
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

/// One sequenced item on a session's broadcast channel.
#[derive(Debug)]
pub(super) struct SessionUpdate {
    /// The per-session sequence number, starting at 1.
    pub(super) sequence: u64,
    /// What happened.
    pub(super) kind: UpdateKind,
}

/// The payload of one [`SessionUpdate`].
#[derive(Debug)]
pub(super) enum UpdateKind {
    /// A canonical event for some of the session's connections.
    Event(Box<Routed>),
    /// A connection's server-issued binding changed.
    Bind {
        connection_id: ConnectionId,
        binding: ConnectionBinding,
    },
    /// A connection no longer belongs to the session.
    Detach { connection_id: ConnectionId },
}

/// One framed event and the connections that receive it.
#[derive(Debug)]
pub(super) struct Routed {
    /// The copy for the connection whose command produced the event,
    /// correlated with that command.
    pub(super) origin: Option<(ConnectionId, ServerEnvelope)>,
    /// The copy every other recipient receives.
    pub(super) shared: Option<(Vec<ConnectionId>, ServerEnvelope)>,
}

impl Routed {
    fn envelope_for(&self, connection_id: &ConnectionId) -> Option<&ServerEnvelope> {
        if let Some((origin, envelope)) = &self.origin {
            if origin == connection_id {
                return Some(envelope);
            }
        }
        self.shared
            .as_ref()
            .filter(|(targets, _)| targets.contains(connection_id))
            .map(|(_, envelope)| envelope)
    }
}

/// One update addressed to a subscribed connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConnectionUpdate {
    /// An envelope to send to the connection.
    Event {
        /// The update's per-session sequence number.
        sequence: u64,
        /// The framed event, correlated where Core's rules require.
        envelope: ServerEnvelope,
    },
    /// The server changed the connection's binding. Use it for every later
    /// command from this connection.
    Bind {
        /// The update's per-session sequence number.
        sequence: u64,
        /// The connection's new binding.
        binding: ConnectionBinding,
    },
    /// The connection no longer belongs to the session: its binding is
    /// [`ConnectionBinding::Unbound`] and the subscription has ended.
    Detach {
        /// The update's per-session sequence number.
        sequence: u64,
    },
}

impl ConnectionUpdate {
    /// Returns the update's per-session sequence number.
    #[must_use]
    pub const fn sequence(&self) -> u64 {
        match self {
            Self::Event { sequence, .. }
            | Self::Bind { sequence, .. }
            | Self::Detach { sequence } => *sequence,
        }
    }
}

/// Why a subscription yields no further updates.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SubscriptionError {
    /// The connection fell behind and `skipped` updates were dropped. The
    /// subscription keeps failing with this error; replace it through
    /// [`SessionRegistry::resync`](super::SessionRegistry::resync).
    #[error("subscription lagged by {skipped} updates and must resynchronize")]
    Lagged {
        /// How many updates were dropped before the subscription noticed.
        skipped: u64,
    },
    /// The connection was detached or the session was removed, and every
    /// update published before that has been read.
    #[error("session subscription is closed")]
    Closed,
}

impl From<SubscriptionError> for DomainError {
    /// Maps lag to `BROADCAST_LAGGED` and a closed subscription to
    /// `SESSION_CLOSED`.
    fn from(error: SubscriptionError) -> Self {
        match error {
            SubscriptionError::Lagged { skipped } => {
                InternalError::BroadcastLagged { skipped }.into()
            }
            SubscriptionError::Closed => SessionError::Closed.into(),
        }
    }
}

/// One connection's view of one session's live updates.
///
/// It yields only the updates addressed to its connection, in sequence
/// order, and holds no lock while waiting. Get one from
/// [`Committed::subscription`](super::Committed::subscription) or
/// [`Resync::subscription`](super::Resync::subscription).
#[derive(Debug)]
pub struct SessionSubscription {
    session_id: SessionId,
    connection_id: ConnectionId,
    receiver: broadcast::Receiver<Arc<SessionUpdate>>,
    /// Set once lag is seen; every later read fails the same way.
    lagged: Option<u64>,
    /// Set once the connection is detached.
    detached: bool,
}

impl SessionSubscription {
    pub(super) const fn new(
        session_id: SessionId,
        connection_id: ConnectionId,
        receiver: broadcast::Receiver<Arc<SessionUpdate>>,
    ) -> Self {
        Self {
            session_id,
            connection_id,
            receiver,
            lagged: None,
            detached: false,
        }
    }

    /// Returns the subscribed session.
    #[must_use]
    pub const fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    /// Returns the subscribed connection.
    #[must_use]
    pub const fn connection_id(&self) -> &ConnectionId {
        &self.connection_id
    }

    /// Waits for the next update addressed to this connection.
    ///
    /// Cancel-safe: dropping the future loses no update addressed to this
    /// connection.
    pub async fn recv(&mut self) -> Result<ConnectionUpdate, SubscriptionError> {
        loop {
            self.ensure_open()?;
            let update = match self.receiver.recv().await {
                Ok(update) => update,
                Err(RecvError::Lagged(skipped)) => return Err(self.lag(skipped)),
                Err(RecvError::Closed) => return Err(SubscriptionError::Closed),
            };
            if let Some(update) = self.select(&update) {
                return Ok(update);
            }
        }
    }

    /// Returns the next update addressed to this connection without
    /// waiting, or `None` when none has been published yet.
    pub fn try_recv(&mut self) -> Result<Option<ConnectionUpdate>, SubscriptionError> {
        loop {
            self.ensure_open()?;
            let update = match self.receiver.try_recv() {
                Ok(update) => update,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Lagged(skipped)) => return Err(self.lag(skipped)),
                Err(TryRecvError::Closed) => return Err(SubscriptionError::Closed),
            };
            if let Some(update) = self.select(&update) {
                return Ok(Some(update));
            }
        }
    }

    fn ensure_open(&self) -> Result<(), SubscriptionError> {
        if let Some(skipped) = self.lagged {
            Err(SubscriptionError::Lagged { skipped })
        } else if self.detached {
            Err(SubscriptionError::Closed)
        } else {
            Ok(())
        }
    }

    fn lag(&mut self, skipped: u64) -> SubscriptionError {
        self.lagged = Some(skipped);
        SubscriptionError::Lagged { skipped }
    }

    /// Returns this connection's view of `update`, if it is addressed here.
    fn select(&mut self, update: &SessionUpdate) -> Option<ConnectionUpdate> {
        let sequence = update.sequence;
        match &update.kind {
            UpdateKind::Event(routed) => {
                routed
                    .envelope_for(&self.connection_id)
                    .map(|envelope| ConnectionUpdate::Event {
                        sequence,
                        envelope: envelope.clone(),
                    })
            }
            UpdateKind::Bind {
                connection_id,
                binding,
            } if *connection_id == self.connection_id => Some(ConnectionUpdate::Bind {
                sequence,
                binding: binding.clone(),
            }),
            UpdateKind::Detach { connection_id } if *connection_id == self.connection_id => {
                self.detached = true;
                Some(ConnectionUpdate::Detach { sequence })
            }
            UpdateKind::Bind { .. } | UpdateKind::Detach { .. } => None,
        }
    }
}
