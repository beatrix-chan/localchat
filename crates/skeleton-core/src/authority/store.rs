//! The session storage the command dispatcher transitions.

use crate::session::{Session, SessionDirectory};
use crate::{DomainError, Pin, SessionId};

/// Exclusive access to the sessions of one server realm.
///
/// The concurrent registry in the shared server implements this trait. Every
/// method runs its closure while holding exclusive access to the affected
/// session, or to the registry for creation, and must not await or perform
/// I/O while doing so. The dispatcher keeps each closure synchronous and
/// returns all outputs declaratively.
///
/// A store holds sessions of one realm only. The dispatcher still checks
/// every session's realm and fails closed on a mismatch.
pub trait SessionStore {
    /// Runs `create` with a view of the active sessions, then stores the
    /// session it returns and passes its other output through.
    ///
    /// The view and the insertion must be atomic, so the new session's
    /// identifier and PIN stay unique among active sessions. When `create`
    /// fails, nothing is stored.
    fn insert_with<R>(
        &self,
        create: impl FnOnce(&dyn SessionDirectory) -> Result<(Session, R), DomainError>,
    ) -> Result<R, DomainError>;

    /// Runs `transition` on the session stored under `session_id`.
    ///
    /// Returns `None`, without running `transition`, when no session is
    /// stored under that identifier.
    fn update<R>(
        &self,
        session_id: &SessionId,
        transition: impl FnOnce(&mut Session) -> R,
    ) -> Option<R>;

    /// Runs `transition` on the active session whose PIN matches `pin`.
    ///
    /// Compare PINs with [`Session::matches_pin`]. Returns `None`, without
    /// running `transition`, when no active session matches.
    fn update_by_pin<R>(&self, pin: &Pin, transition: impl FnOnce(&mut Session) -> R) -> Option<R>;
}
