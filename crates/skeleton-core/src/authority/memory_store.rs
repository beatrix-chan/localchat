//! A single-threaded, in-memory [`SessionStore`] for Core tests.

use super::store::SessionStore;
use crate::session::{Session, SessionDirectory};
use crate::{DomainError, InternalError, Pin, RandomError, SessionId};
use std::cell::RefCell;
use std::collections::BTreeMap;

/// Sessions keyed by identifier, behind a `RefCell`.
#[derive(Debug, Default)]
pub(crate) struct MemoryStore {
    sessions: RefCell<BTreeMap<SessionId, Session>>,
}

impl MemoryStore {
    /// Returns a copy of every stored session.
    pub(crate) fn snapshot(&self) -> BTreeMap<SessionId, Session> {
        self.sessions.borrow().clone()
    }

    /// Returns a copy of one stored session.
    pub(crate) fn session(&self, session_id: &SessionId) -> Option<Session> {
        self.sessions.borrow().get(session_id).cloned()
    }

    /// Stores `session` directly, bypassing the dispatcher.
    pub(crate) fn insert(&self, session: Session) {
        self.sessions
            .borrow_mut()
            .insert(session.id().clone(), session);
    }

    /// Removes one session, as the server does for
    /// [`CleanupAction::RemoveSession`](crate::CleanupAction::RemoveSession).
    pub(crate) fn remove(&self, session_id: &SessionId) {
        self.sessions.borrow_mut().remove(session_id);
    }
}

struct Directory<'a>(&'a BTreeMap<SessionId, Session>);

impl SessionDirectory for Directory<'_> {
    fn is_session_id_in_use(&self, session_id: &SessionId) -> bool {
        self.0.contains_key(session_id)
    }

    fn is_pin_in_use(&self, pin: &Pin) -> bool {
        self.0
            .values()
            .any(|session| session.is_active() && session.matches_pin(pin))
    }
}

impl SessionStore for MemoryStore {
    fn insert_with<R>(
        &self,
        create: impl FnOnce(&dyn SessionDirectory) -> Result<(Session, R), DomainError>,
    ) -> Result<R, DomainError> {
        let mut sessions = self.sessions.borrow_mut();
        let (session, output) = create(&Directory(&sessions))?;
        if sessions.contains_key(session.id()) {
            return Err(InternalError::RandomSource(RandomError::Unavailable).into());
        }
        sessions.insert(session.id().clone(), session);
        Ok(output)
    }

    fn update<R>(
        &self,
        session_id: &SessionId,
        transition: impl FnOnce(&mut Session) -> R,
    ) -> Option<R> {
        self.sessions
            .borrow_mut()
            .get_mut(session_id)
            .map(transition)
    }

    fn update_by_pin<R>(&self, pin: &Pin, transition: impl FnOnce(&mut Session) -> R) -> Option<R> {
        self.sessions
            .borrow_mut()
            .values_mut()
            .find(|session| session.is_active() && session.matches_pin(pin))
            .map(transition)
    }
}
