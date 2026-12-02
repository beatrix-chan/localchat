//! One stored session: its lock, broadcast channel, and publishing.

use super::subscription::{Routed, SessionSubscription, SessionUpdate, UpdateKind};
use skeleton_core::{
    BindingUpdate, CleanupAction, ConnectionId, Delivery, ParticipantId, Pin, ProtocolError, Realm,
    Recipient, RequestId, Session, SessionId,
};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

/// The broadcast channel item type.
pub(super) type UpdateSender = broadcast::Sender<Arc<SessionUpdate>>;

/// One stored session.
#[derive(Debug)]
pub(super) struct SessionEntry {
    /// The session identifier, fixed at creation.
    pub(super) id: SessionId,
    /// A copy of the session PIN, fixed at creation, so PIN lookups need no
    /// session lock.
    pub(super) pin: Pin,
    /// Everything that changes, behind the session-scoped lock.
    pub(super) state: Mutex<EntryState>,
}

impl SessionEntry {
    /// Wraps a newly created session with a broadcast channel of
    /// `broadcast_capacity` updates, which must be from 1 through
    /// [`MAX_BROADCAST_CAPACITY`](super::MAX_BROADCAST_CAPACITY).
    pub(super) fn new(session: Session, broadcast_capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(broadcast_capacity);
        Self {
            id: session.id().clone(),
            pin: session.pin().clone(),
            state: Mutex::new(EntryState {
                session: Some(session),
                sender: Some(sender),
                last_sequence: 0,
            }),
        }
    }
}

/// The state behind one session lock.
#[derive(Debug)]
pub(super) struct EntryState {
    /// The canonical session. `None` once removed.
    session: Option<Session>,
    /// The live-update channel. `None` once removed, which closes every
    /// subscription after it drains.
    sender: Option<UpdateSender>,
    /// The sequence number of the latest published update.
    last_sequence: u64,
}

/// The command whose transition is being published.
pub(super) struct Origin {
    /// The connection that sent the command.
    pub(super) connection_id: ConnectionId,
    /// The command's `request_id`.
    pub(super) request_id: RequestId,
}

/// What one publication did.
#[derive(Debug, Default)]
pub(super) struct Report {
    pub(super) last_sequence: u64,
    pub(super) published: u64,
    pub(super) subscription: Option<SessionSubscription>,
    pub(super) cleanup: Vec<CleanupAction>,
    pub(super) undeliverable: Vec<ProtocolError>,
    pub(super) removed: bool,
}

impl EntryState {
    /// Returns the stored session if it has not been removed and belongs to
    /// `realm`.
    pub(super) fn live_session(&self, realm: Realm) -> Option<&Session> {
        self.session
            .as_ref()
            .filter(|session| session.realm() == realm)
    }

    /// Mutable form of [`EntryState::live_session`].
    pub(super) fn live_session_mut(&mut self, realm: Realm) -> Option<&mut Session> {
        self.session
            .as_mut()
            .filter(|session| session.realm() == realm)
    }

    /// Returns the sequence number of the latest published update.
    pub(super) const fn last_sequence(&self) -> u64 {
        self.last_sequence
    }

    /// Creates a subscription that sees every update published after now.
    /// Returns `None` once the session is removed.
    pub(super) fn subscribe(
        &self,
        session_id: &SessionId,
        connection_id: ConnectionId,
    ) -> Option<SessionSubscription> {
        self.sender.as_ref().map(|sender| {
            SessionSubscription::new(session_id.clone(), connection_id, sender.subscribe())
        })
    }

    /// Drops the session and its broadcast sender. Subscriptions receive
    /// what was already published, then close.
    pub(super) fn tear_down(&mut self) {
        self.session = None;
        self.sender = None;
    }

    /// Publishes one transition in Core's order: binding updates, then
    /// deliveries, then cleanup steps.
    ///
    /// With an `origin`, a subscription for the origin connection is created
    /// first when one of `bindings` binds it, and the origin's copy of each
    /// delivery is correlated with the command. `RemoveSession` for this
    /// session tears the entry down after every other step.
    pub(super) fn publish(
        &mut self,
        session_id: &SessionId,
        origin: Option<&Origin>,
        bindings: Vec<BindingUpdate>,
        deliveries: Vec<Delivery>,
        cleanup: Vec<CleanupAction>,
    ) -> Report {
        let mut report = Report::default();
        let binds_origin = origin.filter(|origin| {
            bindings
                .iter()
                .any(|update| update.connection_id == origin.connection_id)
        });
        if let Some(origin) = binds_origin {
            report.subscription = self.subscribe(session_id, origin.connection_id.clone());
        }
        for BindingUpdate {
            connection_id,
            binding,
        } in bindings
        {
            self.send(
                UpdateKind::Bind {
                    connection_id,
                    binding,
                },
                &mut report,
            );
        }
        for delivery in deliveries {
            self.deliver(session_id, delivery, origin, &mut report);
        }
        for step in cleanup {
            match step {
                CleanupAction::Notify(delivery) => {
                    self.deliver(session_id, *delivery, origin, &mut report);
                }
                CleanupAction::DetachConnection { connection_id } => {
                    self.send(UpdateKind::Detach { connection_id }, &mut report);
                }
                CleanupAction::RemoveSession {
                    session_id: removed,
                } if removed == *session_id => report.removed = true,
                other => report.cleanup.push(other),
            }
        }
        if report.removed {
            self.tear_down();
        }
        report.last_sequence = self.last_sequence;
        report
    }

    /// Resolves and frames one delivery, then publishes it as one update.
    ///
    /// The origin's copy, when the origin is a recipient, gets its own
    /// correlated envelope; every other recipient shares one envelope.
    fn deliver(
        &mut self,
        session_id: &SessionId,
        delivery: Delivery,
        origin: Option<&Origin>,
        report: &mut Report,
    ) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let mut others = recipients(session, &delivery.recipient);
        let to_origin = origin.filter(|origin| others.contains(&origin.connection_id));
        if let Some(origin) = to_origin {
            others.retain(|connection_id| *connection_id != origin.connection_id);
        }
        let (origin_copy, shared_copy) = match (to_origin.is_some(), others.is_empty()) {
            (true, true) => (Some(delivery), None),
            (true, false) => (Some(delivery.clone()), Some(delivery)),
            (false, false) => (None, Some(delivery)),
            (false, true) => return,
        };
        let origin_envelope = to_origin.zip(origin_copy).and_then(|(origin, delivery)| {
            let framed = delivery.into_envelope(session_id, Some(origin.request_id.clone()));
            keep(framed, report).map(|envelope| (origin.connection_id.clone(), envelope))
        });
        let shared_envelope = shared_copy.and_then(|delivery| {
            keep(delivery.into_envelope(session_id, None), report)
                .map(|envelope| (others, envelope))
        });
        if origin_envelope.is_some() || shared_envelope.is_some() {
            let routed = Routed {
                origin: origin_envelope,
                shared: shared_envelope,
            };
            self.send(UpdateKind::Event(Box::new(routed)), report);
        }
    }

    /// Assigns the next sequence number and broadcasts one update.
    fn send(&mut self, kind: UpdateKind, report: &mut Report) {
        let Some(sender) = self.sender.as_ref() else {
            return;
        };
        self.last_sequence = self.last_sequence.saturating_add(1);
        let update = Arc::new(SessionUpdate {
            sequence: self.last_sequence,
            kind,
        });
        // Sending fails only when no connection is subscribed, in which case
        // nobody is owed this update.
        let _ = sender.send(update);
        report.published = report.published.saturating_add(1);
    }
}

/// Records a framing failure and drops the envelope.
fn keep<T>(framed: Result<T, ProtocolError>, report: &mut Report) -> Option<T> {
    framed
        .map_err(|error| report.undeliverable.push(error))
        .ok()
}

/// Returns the live connections `recipient` names in `session`, as of now.
///
/// Participants are listed in admission order. A participant in its grace
/// period has no live connection and receives nothing.
fn recipients(session: &Session, recipient: &Recipient) -> Vec<ConnectionId> {
    let connected = |excluded: Option<&ParticipantId>| -> Vec<ConnectionId> {
        session
            .participants()
            .into_iter()
            .filter(|participant| Some(participant.id()) != excluded)
            .filter_map(|participant| participant.connection().connection_id().cloned())
            .collect()
    };
    match recipient {
        Recipient::Connection(connection_id) => vec![connection_id.clone()],
        Recipient::Participant(participant_id) => session
            .participant(participant_id)
            .and_then(|participant| participant.connection().connection_id())
            .cloned()
            .into_iter()
            .collect(),
        Recipient::Participants => connected(None),
        Recipient::ParticipantsExcept(participant_id) => connected(Some(participant_id)),
    }
}
