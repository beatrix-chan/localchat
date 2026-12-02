//! The server authority: trusted command dispatch for one realm.
//!
//! Transport adapters never change session state themselves. For each
//! decoded command they build a [`CommandContext`] from server-issued
//! connection state and call [`CommandDispatcher::handle`] with the
//! [`SessionStore`] of their realm. The dispatcher returns either a typed
//! [`DomainError`](crate::DomainError) with no session change, or a
//! [`Transition`] describing the change it applied and what to deliver and
//! clean up.
//!
//! # Trust
//!
//! The context is trusted; the command is not. The acting participant is the
//! one bound to the sending connection, and the dispatcher verifies that
//! binding against canonical session state before every participant command.
//! The envelope's `session` field may only name the connection's own
//! session. Roles, ownership, and turns are read from session state. Payload
//! fields that claim them are not part of the protocol types and are dropped
//! during decoding. Display names never take part in authorization.
//!
//! # Validation order
//!
//! Each command is checked in this order, and the first failure is returned:
//!
//! 1. The route realm in the context must be the dispatcher's realm
//!    (`REALM_MISMATCH`).
//! 2. Transfer commands are answered with `FEATURE_UNAVAILABLE`. File
//!    transfer is not implemented yet, so these commands never change
//!    state. Every game command is available.
//! 3. A realm named by `session.create`, `session.join`, or
//!    `session.reconnect` must be the dispatcher's realm (`REALM_MISMATCH`).
//! 4. The connection's binding must allow the command
//!    (`INVALID_RECONNECT_STATE`): creating, joining, and reconnecting need
//!    an unbound connection, and every other command needs an admitted
//!    participant whose session the envelope addresses.
//! 5. Session lookup. A participant's own session must exist, belong to this
//!    realm (`REALM_MISMATCH`), and be active and unexpired
//!    (`SESSION_CLOSED`). The participant must still be bound to the
//!    connection (`INVALID_RECONNECT_STATE`).
//! 6. Rate and capacity limits for the operation (`RATE_LIMITED`,
//!    `NAME_CHANGE_LIMITED`, `CAPACITY_EXCEEDED`).
//! 7. Field validation (`INVALID_DISPLAY_NAME`, `EMPTY_MESSAGE`,
//!    `MESSAGE_TOO_LONG`).
//! 8. Authorization against canonical state, such as `HOST_REQUIRED`,
//!    `INVITEE_UNAVAILABLE`, or `INACTIVE_GAME` for an invitation the
//!    sender cannot answer. Game moves check, in order, `INACTIVE_GAME`,
//!    `CELL_OCCUPIED`, `CELL_OUT_OF_RANGE`, `NOT_A_PLAYER`, and
//!    `NOT_YOUR_TURN`.
//! 9. One atomic session transition.
//!
//! `session.join` runs steps 6 and 7 before it looks up the session by PIN,
//! so a rejection never reveals whether the PIN matched. Its PIN-attempt
//! budget is spent even when the PIN is wrong.

mod context;
mod dispatcher;
mod store;
mod transition;

#[cfg(test)]
pub(crate) mod memory_store;
#[cfg(test)]
mod tests;

pub use context::{CommandContext, ConnectionBinding};
pub use dispatcher::{CommandDispatcher, CommandPolicies};
pub use store::SessionStore;
pub use transition::{BindingUpdate, Transition};
