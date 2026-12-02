//! The concurrent, in-memory session registry of one server realm.
//!
//! A [`SessionRegistry`] stores the canonical [`Session`] state of one
//! realm. Every registry is built for exactly one [`Realm`], and nothing is
//! shared between registries or kept in process-global state, so a LocalChat
//! TUI server and a LocalChat Web service never see each other's sessions.
//!
//! # Locking
//!
//! The registry map is behind one `RwLock` that is held only to look up,
//! insert, or remove an entry. Each session has its own `std::sync::Mutex`.
//! A transition locks exactly one session, changes it synchronously, and
//! publishes the resulting updates while still holding that lock, so updates
//! appear in the same order as the state changes that produced them. The
//! registry has no `async` methods and its guards are not `Send`, so no lock
//! can be held across a socket send, an HTTP body read, a hash computation,
//! a file operation, or a broadcast receive. Lookups never lock a session
//! while holding the map lock, except to lock a new session that no other
//! thread can reach yet, so locks cannot deadlock.
//!
//! The session PIN never changes, so each entry keeps a copy outside the
//! session lock. PIN lookups and PIN uniqueness checks therefore never wait
//! on a busy session.
//!
//! # Transitions
//!
//! - [`SessionRegistry::execute`] runs one command through the Core
//!   [`CommandDispatcher`](skeleton_core::CommandDispatcher). The command
//!   receives a [`CommandStore`], the registry's
//!   [`SessionStore`](skeleton_core::SessionStore), and keeps the one session
//!   it touched locked until the registry has published the resulting
//!   [`Transition`].
//! - [`SessionRegistry::apply`] runs a server-initiated change, such as an
//!   expiry sweep, a transport disconnect, or shutdown, and publishes its
//!   [`Effects`].
//!
//! Publishing a transition follows the order Core prescribes: binding
//! updates, then deliveries, then the cleanup steps. The registry carries out
//! `Notify`, `DetachConnection`, and `RemoveSession` itself, in order. It
//! returns every other step, such as participant revocation and
//! temporary-file deletion, in [`Committed::cleanup`] for the caller to run
//! after the lock is released, because those steps may need I/O. Notices are
//! therefore queued before those steps run. That is safe because Core has
//! already revoked the reconnect credentials and upload authorizations in
//! session state, and an ended session is already marked closing, holds no
//! participants, history, or games, and is removed in the same critical
//! section, so nothing can use it in between.
//!
//! # Live updates
//!
//! Each session owns a bounded Tokio broadcast channel. Every published
//! update has a per-session sequence number that starts at 1 and increases
//! by one with each update. A connection reads its updates through a
//! [`SessionSubscription`], which yields only the [`ConnectionUpdate`]s
//! addressed to that connection, in sequence order:
//!
//! - [`ConnectionUpdate::Bind`] when the server changes the connection's
//!   binding. Apply it before handling the next update.
//! - [`ConnectionUpdate::Event`] with the envelope to send. A copy for the
//!   connection whose command produced it is already correlated with that
//!   command's `request_id`.
//! - [`ConnectionUpdate::Detach`] when the connection leaves the session.
//!
//! A command that binds its own connection to a session (`session.create`,
//! `session.join`, `session.reconnect`) returns a subscription in
//! [`Committed::subscription`]. It is created before the command's updates
//! are published, so it sees all of them.
//!
//! A subscriber that falls more than the channel capacity behind receives
//! [`SubscriptionError::Lagged`] and keeps receiving it. It must call
//! [`SessionRegistry::resync`], which returns the connection's canonical
//! binding, a canonical snapshot, and a replacement subscription, all taken
//! under the session lock. The replacement sees every update after
//! [`Resync::sequence`]. Publishing never waits for slow subscribers.
//!
//! # Realm isolation
//!
//! Methods that address a session take the realm of the route that asked.
//! When that realm is not the registry's realm, they fail before any lookup
//! with the same [`RegistryError::SessionUnavailable`] as an unknown
//! session, and change nothing. A session from another realm cannot be
//! stored. [`SessionRegistry::execute`] fails a foreign route realm with the
//! command dispatcher's `REALM_MISMATCH` before running the command.

mod effects;
mod entry;
mod store;
mod subscription;

#[cfg(test)]
mod tests;

pub use effects::Effects;
pub use store::CommandStore;
pub use subscription::{ConnectionUpdate, SessionSubscription, SubscriptionError};

use entry::{Report, SessionEntry};
use skeleton_core::protocol::session::SessionEvent;
use skeleton_core::{
    CleanupAction, ConfigurationError, ConnectionBinding, ConnectionId, Delivery, DomainError,
    IsolationError, ProtocolError, Realm, Recipient, ServerEnvelope, ServerEvent, Session,
    SessionError, SessionId, Transition, UnavailableReason,
};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::sync::{Arc, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// The per-session broadcast capacity used by [`RegistryOptions::with_default_broadcast`].
///
/// A subscriber that falls more than this many updates behind must
/// resynchronize.
pub const DEFAULT_BROADCAST_CAPACITY: usize = 256;

/// The largest accepted per-session broadcast capacity. Tokio preallocates
/// the channel's buffer, so the bound also limits per-session memory.
pub const MAX_BROADCAST_CAPACITY: usize = 65_536;

const BROADCAST_CAPACITY_FIELD: &str = "broadcast_capacity";
const BROADCAST_CAPACITY_FORM: &str = "an integer from 1 through 65536";

/// Validated registry settings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegistryOptions {
    broadcast_capacity: usize,
    max_sessions: NonZeroUsize,
}

impl RegistryOptions {
    /// Validates the per-session broadcast capacity and sets the most
    /// sessions the registry stores at once.
    ///
    /// There is deliberately no cap-free or default-capped constructor, so a
    /// registry always has a cap chosen by its caller. Production takes it
    /// from [`SecurityLimits::max_sessions`](crate::config::SecurityLimits::max_sessions).
    ///
    /// Tokio rounds the capacity up to the next power of two, and lag is
    /// detected against that rounded size.
    pub fn new(
        broadcast_capacity: usize,
        max_sessions: NonZeroUsize,
    ) -> Result<Self, ConfigurationError> {
        if (1..=MAX_BROADCAST_CAPACITY).contains(&broadcast_capacity) {
            Ok(Self {
                broadcast_capacity,
                max_sessions,
            })
        } else {
            Err(ConfigurationError::Invalid {
                field: BROADCAST_CAPACITY_FIELD,
                expected: BROADCAST_CAPACITY_FORM,
            })
        }
    }

    /// Uses [`DEFAULT_BROADCAST_CAPACITY`] and the given session cap.
    #[must_use]
    pub const fn with_default_broadcast(max_sessions: NonZeroUsize) -> Self {
        Self {
            broadcast_capacity: DEFAULT_BROADCAST_CAPACITY,
            max_sessions,
        }
    }
    /// Test options: the default broadcast capacity and a roomy session cap.
    #[cfg(test)]
    pub(crate) const fn for_tests() -> Self {
        let max_sessions = match NonZeroUsize::new(64) {
            Some(max_sessions) => max_sessions,
            None => NonZeroUsize::MIN,
        };
        Self::with_default_broadcast(max_sessions)
    }
    /// Returns the per-session broadcast capacity.
    #[must_use]
    pub const fn broadcast_capacity(&self) -> usize {
        self.broadcast_capacity
    }
    /// Returns the most sessions the registry stores at once.
    #[must_use]
    pub const fn max_sessions(&self) -> NonZeroUsize {
        self.max_sessions
    }
}

/// Registry failures.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RegistryError {
    /// No session of the asking realm has this identifier. Also returned for
    /// a route realm that is not the registry's realm and for a session that
    /// has been removed, so the answer reveals nothing about other realms.
    #[error("session is unavailable")]
    SessionUnavailable,
    /// A canonical event could not be framed. This indicates a Core catalog
    /// defect and is never caused by client input.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
}

impl From<RegistryError> for DomainError {
    /// Maps an unavailable session to `SESSION_UNAVAILABLE`, which does not
    /// say why.
    fn from(error: RegistryError) -> Self {
        match error {
            RegistryError::SessionUnavailable => SessionError::Unavailable {
                reason: UnavailableReason::NotFound,
            }
            .into(),
            RegistryError::Protocol(error) => error.into(),
        }
    }
}

/// What one published transition produced.
#[derive(Debug)]
pub struct Committed {
    /// The session the transition changed.
    pub session_id: SessionId,
    /// The sequence number of the session's latest update after this
    /// transition. A subscriber has seen every update of this transition
    /// once it has seen this sequence number.
    pub last_sequence: u64,
    /// How many updates this transition published.
    pub published: u64,
    /// A subscription for the command's own connection when the command
    /// bound that connection to the session. Always `None` from
    /// [`SessionRegistry::apply`].
    pub subscription: Option<SessionSubscription>,
    /// Cleanup steps the registry does not carry out, in their original
    /// order: [`CleanupAction::RevokeParticipant`],
    /// [`CleanupAction::DeleteTemporaryFiles`],
    /// [`CleanupAction::RevokeUploadAuthorization`], and
    /// [`CleanupAction::DeleteTemporaryFile`]. Run them after this returns.
    pub cleanup: Vec<CleanupAction>,
    /// Deliveries that could not be framed and were not published. Always
    /// empty unless Core produced an event that breaks a catalog rule.
    pub undeliverable: Vec<ProtocolError>,
    /// Whether the transition ended the session and removed it.
    pub removed: bool,
}

/// A lagging connection's canonical state and replacement subscription.
#[derive(Debug)]
pub struct Resync {
    /// The connection's binding in canonical session state. `Unbound` means
    /// the connection was detached while it lagged.
    pub binding: ConnectionBinding,
    /// The latest sequence number the snapshot reflects. The replacement
    /// subscription yields only later updates.
    pub sequence: u64,
    /// For an admitted participant, `session.snapshot` and then
    /// `chat.history`, the canonical state Core defines for admission and
    /// resync. Empty otherwise.
    pub events: Vec<ServerEnvelope>,
    /// The replacement subscription, unless the connection is unbound.
    pub subscription: Option<SessionSubscription>,
}

/// The concurrent in-memory sessions of one realm.
///
/// Share it behind an `Arc`. All state lives in memory for the life of the
/// registry; removing a session drops its state, its broadcast sender, and
/// its PIN.
#[derive(Debug)]
pub struct SessionRegistry {
    realm: Realm,
    options: RegistryOptions,
    sessions: RwLock<BTreeMap<SessionId, Arc<SessionEntry>>>,
}

impl SessionRegistry {
    /// Creates an empty registry for `realm`.
    #[must_use]
    pub fn new(realm: Realm, options: RegistryOptions) -> Self {
        Self {
            realm,
            options,
            sessions: RwLock::new(BTreeMap::new()),
        }
    }

    /// Returns the realm this registry serves.
    #[must_use]
    pub const fn realm(&self) -> Realm {
        self.realm
    }

    /// Returns the registry settings.
    #[must_use]
    pub const fn options(&self) -> RegistryOptions {
        self.options
    }

    /// Returns how many sessions are stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.read_map().len()
    }

    /// Returns whether no session is stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.read_map().is_empty()
    }

    /// Returns the stored session identifiers in ascending order, for
    /// deterministic sweeps.
    #[must_use]
    pub fn session_ids(&self) -> Vec<SessionId> {
        self.read_map().keys().cloned().collect()
    }

    /// Runs one command against this registry and publishes its result.
    ///
    /// `command` receives the [`CommandStore`] to pass to
    /// [`CommandDispatcher::handle`](skeleton_core::CommandDispatcher::handle)
    /// and must return that call's result. The store keeps the one session
    /// the command touched locked until the transition is published.
    ///
    /// Fails with `REALM_MISMATCH` before running `command` when `realm`, the
    /// realm of the route that received the command, is not this registry's
    /// realm. Otherwise returns the command's own error, in which case no
    /// session changed and nothing was published.
    pub fn execute<F>(&self, realm: Realm, command: F) -> Result<Committed, DomainError>
    where
        F: FnOnce(&CommandStore<'_>) -> Result<Transition, DomainError>,
    {
        if realm != self.realm {
            return Err(IsolationError::RealmMismatch.into());
        }
        let slot = OnceCell::new();
        let store = CommandStore::new(self, &slot);
        let transition = command(&store)?;
        store.commit(transition)
    }

    /// Runs a server-initiated change on one session and publishes its
    /// effects.
    ///
    /// Use it for expiry sweeps, transport disconnects, and shutdown, for
    /// example `|session| session.expire(now).into()`. Deliveries carry only
    /// their own stored correlation. Fails with
    /// [`RegistryError::SessionUnavailable`], without running `change`, for
    /// a foreign route realm or an unknown session.
    pub fn apply<F>(
        &self,
        realm: Realm,
        session_id: &SessionId,
        change: F,
    ) -> Result<Committed, RegistryError>
    where
        F: FnOnce(&mut Session) -> Effects,
    {
        let entry = self.entry(realm, session_id)?;
        let mut state = self
            .lock_entry(&entry)
            .ok_or(RegistryError::SessionUnavailable)?;
        let session = state
            .live_session_mut(self.realm)
            .ok_or(RegistryError::SessionUnavailable)?;
        let Effects {
            deliveries,
            cleanup,
        } = change(session);
        let report = state.publish(&entry.id, None, Vec::new(), deliveries, cleanup);
        drop(state);
        Ok(self.finish(&entry, report))
    }

    /// Reads one session under its lock.
    ///
    /// Fails with [`RegistryError::SessionUnavailable`], without running
    /// `read`, for a foreign route realm or an unknown session.
    pub fn inspect<R>(
        &self,
        realm: Realm,
        session_id: &SessionId,
        read: impl FnOnce(&Session) -> R,
    ) -> Result<R, RegistryError> {
        let entry = self.entry(realm, session_id)?;
        let state = self
            .lock_entry(&entry)
            .ok_or(RegistryError::SessionUnavailable)?;
        let session = state
            .live_session(self.realm)
            .ok_or(RegistryError::SessionUnavailable)?;
        Ok(read(session))
    }

    /// Rebuilds a lagging connection's view of one session.
    ///
    /// Under the session lock this reads the connection's canonical binding,
    /// builds the canonical snapshot for an admitted participant, and creates
    /// a replacement subscription, so the snapshot and the subscription meet
    /// at [`Resync::sequence`] with no gap. Drop the lagging subscription.
    ///
    /// Fails with [`RegistryError::SessionUnavailable`] for a foreign route
    /// realm or an unknown or removed session. The connection then belongs to
    /// no session.
    pub fn resync(
        &self,
        realm: Realm,
        session_id: &SessionId,
        connection_id: &ConnectionId,
    ) -> Result<Resync, RegistryError> {
        let entry = self.entry(realm, session_id)?;
        let state = self
            .lock_entry(&entry)
            .ok_or(RegistryError::SessionUnavailable)?;
        let session = state
            .live_session(self.realm)
            .ok_or(RegistryError::SessionUnavailable)?;
        let binding = canonical_binding(session, connection_id);
        let events = match &binding {
            ConnectionBinding::Participant { participant_id, .. } => {
                let snapshot = SessionEvent::Snapshot(session.snapshot_for(participant_id));
                let history = session
                    .chat_history_event(participant_id)
                    .map_err(|_| RegistryError::SessionUnavailable)?;
                [ServerEvent::Session(snapshot), history]
                    .into_iter()
                    .map(|event| frame(session.id(), connection_id, event))
                    .collect::<Result<Vec<_>, _>>()?
            }
            ConnectionBinding::PendingJoin { .. } | ConnectionBinding::Unbound => Vec::new(),
        };
        let subscription = match binding {
            ConnectionBinding::Unbound => None,
            ConnectionBinding::PendingJoin { .. } | ConnectionBinding::Participant { .. } => {
                state.subscribe(&entry.id, connection_id.clone())
            }
        };
        Ok(Resync {
            binding,
            sequence: state.last_sequence(),
            events,
            subscription,
        })
    }

    /// Returns the entry for `session_id`, checking the route realm first.
    fn entry(
        &self,
        realm: Realm,
        session_id: &SessionId,
    ) -> Result<Arc<SessionEntry>, RegistryError> {
        if realm != self.realm {
            return Err(RegistryError::SessionUnavailable);
        }
        self.lookup(session_id)
            .ok_or(RegistryError::SessionUnavailable)
    }

    fn lookup(&self, session_id: &SessionId) -> Option<Arc<SessionEntry>> {
        self.read_map().get(session_id).cloned()
    }

    /// Finds the entry whose PIN matches, comparing in constant time.
    fn lookup_by_pin(&self, pin: &skeleton_core::Pin) -> Option<Arc<SessionEntry>> {
        self.read_map()
            .values()
            .find(|entry| entry.pin.ct_eq(pin))
            .cloned()
    }

    /// Locks one entry. A poisoned entry, left by a panic during a
    /// transition, may hold inconsistent state: it is torn down and removed,
    /// and `None` is returned, so it fails closed.
    fn lock_entry<'e>(&self, entry: &'e SessionEntry) -> Option<MutexGuard<'e, entry::EntryState>> {
        match entry.state.lock() {
            Ok(state) => Some(state),
            Err(poisoned) => {
                poisoned.into_inner().tear_down();
                self.unmap(entry);
                None
            }
        }
    }

    /// Removes `entry` from the map if it is still the stored entry for its
    /// identifier. Call only without holding the entry's lock.
    fn unmap(&self, entry: &SessionEntry) {
        let mut sessions = self.write_map();
        let stored = sessions
            .get(&entry.id)
            .is_some_and(|stored| std::ptr::eq(Arc::as_ptr(stored), entry));
        if stored {
            sessions.remove(&entry.id);
        }
    }

    /// Completes a publication after the entry's lock is released.
    fn finish(&self, entry: &SessionEntry, report: Report) -> Committed {
        if report.removed {
            self.unmap(entry);
        }
        Committed {
            session_id: entry.id.clone(),
            last_sequence: report.last_sequence,
            published: report.published,
            subscription: report.subscription,
            cleanup: report.cleanup,
            undeliverable: report.undeliverable,
            removed: report.removed,
        }
    }

    // The map is changed only after every fallible step, so a panic while
    // the lock was held cannot leave it inconsistent and a poisoned lock is
    // safe to use.
    fn read_map(&self) -> RwLockReadGuard<'_, BTreeMap<SessionId, Arc<SessionEntry>>> {
        self.sessions.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_map(&self) -> RwLockWriteGuard<'_, BTreeMap<SessionId, Arc<SessionEntry>>> {
        self.sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Returns what `connection_id` is bound to in `session`'s canonical state.
fn canonical_binding(session: &Session, connection_id: &ConnectionId) -> ConnectionBinding {
    let participant = session
        .participants()
        .into_iter()
        .find(|participant| participant.connection().connection_id() == Some(connection_id));
    if let Some(participant) = participant {
        return ConnectionBinding::Participant {
            session_id: session.id().clone(),
            participant_id: participant.id().clone(),
        };
    }
    let pending = session
        .pending_joins()
        .into_iter()
        .any(|pending| pending.connection_id() == connection_id);
    if pending {
        ConnectionBinding::PendingJoin {
            session_id: session.id().clone(),
        }
    } else {
        ConnectionBinding::Unbound
    }
}

/// Frames a server-initiated event for one connection.
fn frame(
    session_id: &SessionId,
    connection_id: &ConnectionId,
    event: ServerEvent,
) -> Result<ServerEnvelope, RegistryError> {
    let delivery = Delivery {
        recipient: Recipient::Connection(connection_id.clone()),
        request_id: None,
        event,
    };
    Ok(delivery.into_envelope(session_id, None)?)
}
