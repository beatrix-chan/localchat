//! The registry's `SessionStore` for one command.

use super::entry::{EntryState, Origin, SessionEntry};
use super::{Committed, RegistryError, SessionRegistry};
use skeleton_core::{
    DomainError, InternalError, IsolationError, LimitError, Pin, RandomError, Session,
    SessionDirectory, SessionId, SessionStore, Transition,
};
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::sync::{Arc, MutexGuard};

/// The [`SessionStore`] one command runs against.
///
/// Only [`SessionRegistry::execute`] creates one. The first session the
/// command creates or looks up stays locked until the registry has published
/// the command's [`Transition`], so concurrent commands on that session are
/// applied and published in the same order. A command may touch only one
/// session; looking up a second one fails as if it did not exist. Commands on
/// other sessions never wait for this one.
///
/// The store holds a `std::sync::MutexGuard`, so it is not `Send` and cannot
/// be held across an `.await` in a spawned task.
pub struct CommandStore<'a> {
    registry: &'a SessionRegistry,
    slot: &'a OnceCell<Arc<SessionEntry>>,
    held: RefCell<Option<MutexGuard<'a, EntryState>>>,
}

impl<'a> CommandStore<'a> {
    pub(super) const fn new(
        registry: &'a SessionRegistry,
        slot: &'a OnceCell<Arc<SessionEntry>>,
    ) -> Self {
        Self {
            registry,
            slot,
            held: RefCell::new(None),
        }
    }

    /// Publishes `transition` under the held session lock, then releases the
    /// lock and removes the session if the transition ended it.
    ///
    /// Fails with `SESSION_UNAVAILABLE`, publishing nothing, when the command
    /// touched no session or `transition` names a different session than the
    /// one the command touched.
    pub(super) fn commit(self, transition: Transition) -> Result<Committed, DomainError> {
        let Self {
            registry,
            slot,
            held,
        } = self;
        let (Some(entry), Some(mut state)) = (slot.get(), held.into_inner()) else {
            return Err(RegistryError::SessionUnavailable.into());
        };
        if entry.id != transition.session_id {
            return Err(RegistryError::SessionUnavailable.into());
        }
        let Transition {
            session_id,
            origin,
            request_id,
            bindings,
            deliveries,
            cleanup,
        } = transition;
        let origin = Origin {
            connection_id: origin,
            request_id,
        };
        let report = state.publish(&session_id, Some(&origin), bindings, deliveries, cleanup);
        drop(state);
        Ok(registry.finish(entry, report))
    }

    /// Runs `transition` on `entry`'s session when `accept` approves it,
    /// locking the entry on first use and keeping it locked.
    fn transition<R>(
        &self,
        entry: Arc<SessionEntry>,
        accept: impl FnOnce(&Session) -> bool,
        transition: impl FnOnce(&mut Session) -> R,
    ) -> Option<R> {
        let entry = self.claim(entry)?;
        let mut held = self.held.try_borrow_mut().ok()?;
        if held.is_none() {
            *held = Some(self.registry.lock_entry(entry)?);
        }
        let session = held.as_mut()?.live_session_mut(self.registry.realm)?;
        if accept(session) {
            Some(transition(session))
        } else {
            None
        }
    }

    /// Records `entry` as the command's session. Fails when the command
    /// already touched a different session.
    fn claim(&self, entry: Arc<SessionEntry>) -> Option<&'a Arc<SessionEntry>> {
        let slot: &'a OnceCell<Arc<SessionEntry>> = self.slot;
        if let Some(claimed) = slot.get() {
            return Arc::ptr_eq(claimed, &entry).then_some(claimed);
        }
        slot.set(entry).ok()?;
        slot.get()
    }
}

impl<'a> SessionStore for CommandStore<'a> {
    /// Runs `create` and stores its session while holding the registry's
    /// write lock, so identifier and PIN uniqueness hold across concurrent
    /// creations. The new session is locked before it becomes reachable.
    ///
    /// Fails with `REALM_MISMATCH`, storing nothing, when the session belongs
    /// to another realm.
    fn insert_with<R>(
        &self,
        create: impl FnOnce(&dyn SessionDirectory) -> Result<(Session, R), DomainError>,
    ) -> Result<R, DomainError> {
        let unavailable = || DomainError::from(RegistryError::SessionUnavailable);
        if self.slot.get().is_some() {
            return Err(unavailable());
        }
        let mut held = self.held.try_borrow_mut().map_err(|_| unavailable())?;
        let mut sessions = self.registry.write_map();
        // Refuse before `create` draws an identifier, PIN, or credential. The
        // write lock makes the check atomic with the insertion below. Every
        // stored entry counts, including one being removed, like Directory.
        if sessions.len() >= self.registry.options.max_sessions().get() {
            return Err(LimitError::CapacityExceeded { retry_after: None }.into());
        }
        let (session, output) = create(&Directory(&sessions))?;
        if session.realm() != self.registry.realm {
            return Err(IsolationError::RealmMismatch.into());
        }
        if sessions.contains_key(session.id()) {
            // Core already drew a fresh identifier against this same view.
            return Err(InternalError::RandomSource(RandomError::Unavailable).into());
        }
        let capacity = self.registry.options.broadcast_capacity();
        self.slot
            .set(Arc::new(SessionEntry::new(session, capacity)))
            .map_err(|_| unavailable())?;
        let entry: &'a Arc<SessionEntry> = self.slot.get().ok_or_else(unavailable)?;
        let state = entry.state.lock().map_err(|_| unavailable())?;
        sessions.insert(entry.id.clone(), Arc::clone(entry));
        drop(sessions);
        *held = Some(state);
        Ok(output)
    }

    fn update<R>(
        &self,
        session_id: &SessionId,
        transition: impl FnOnce(&mut Session) -> R,
    ) -> Option<R> {
        let entry = self.registry.lookup(session_id)?;
        self.transition(entry, |_| true, transition)
    }

    fn update_by_pin<R>(&self, pin: &Pin, transition: impl FnOnce(&mut Session) -> R) -> Option<R> {
        let entry = self.registry.lookup_by_pin(pin)?;
        self.transition(
            entry,
            |session| session.is_active() && session.matches_pin(pin),
            transition,
        )
    }
}

/// The uniqueness view Core checks while creating a session.
///
/// Every stored entry counts as in use, including one being removed, so a
/// new session never reuses an identifier or PIN that a subscriber or lookup
/// might still associate with an old one.
struct Directory<'m>(&'m BTreeMap<SessionId, Arc<SessionEntry>>);

impl SessionDirectory for Directory<'_> {
    fn is_session_id_in_use(&self, session_id: &SessionId) -> bool {
        self.0.contains_key(session_id)
    }

    fn is_pin_in_use(&self, pin: &Pin) -> bool {
        self.0.values().any(|entry| entry.pin.ct_eq(pin))
    }
}
