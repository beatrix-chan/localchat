//! Session creation, admission, host control, and lifecycle.
//!
//! A [`Session`] is canonical in-memory state for one local network session
//! or hosted web session. Its transitions are pure and deterministic: they
//! take the current [`Timestamp`](crate::Timestamp) and an injected
//! [`RandomSource`](crate::RandomSource), validate against canonical state,
//! and either fail with a typed [`DomainError`](crate::DomainError) and no
//! state change or apply one change and return declarative outputs.
//! Transitions never perform I/O. The concurrent registry in the shared
//! server owns locking, PIN lookup, delivery, and cleanup execution.
//!
//! # Flow
//!
//! 1. [`prepare_create`] validates `session.create`; [`Session::create`]
//!    generates the session identifier, a six-digit PIN, and the host.
//! 2. [`prepare_join`] runs the `session.join` checks that must not depend on
//!    the target session. The registry then finds the session by PIN and
//!    calls [`Session::request_join`], which records a [`PendingJoin`].
//! 3. The host approves or rejects with [`Session::approve_join`] or
//!    [`Session::reject_join`]. Unanswered requests lapse through
//!    [`Session::expire_join_requests`].
//! 4. Admitted participants receive a reconnect credential from
//!    [`CreatedSession::issue_host_credential`] or
//!    [`Session::issue_reconnect_credential`]. [`Session::disconnect`] starts
//!    a grace period, [`Session::reconnect`] restores the identity or issues
//!    a new one, and [`Session::expire_grace_periods`] removes participants
//!    whose grace period ended.
//! 5. [`Session::send_chat`] accepts a `chat.send` from an admitted
//!    participant, assigns the server message identifier, timestamp, and
//!    sequence, and keeps only the newest [`ChatPolicy::history_capacity`]
//!    messages. [`JoinApproved`] and [`Reconnection`] carry the retained
//!    history as `chat.history`. [`Session::change_display_name`] accepts an
//!    `identity.set` and broadcasts `identity.updated`.
//! 6. [`Session::leave`], [`Session::close`], [`Session::expire`], and
//!    [`Session::shut_down`] end participation. Ending a session marks it
//!    closing, removes all participants and join requests, revokes every
//!    reconnect credential, deletes the chat history, and returns a
//!    [`ClosePlan`] of ordered [`CleanupAction`] steps.
//!
//! # Privacy
//!
//! Incorrect PINs, expired sessions, and closing sessions fail with one
//! `SESSION_UNAVAILABLE` payload. Rate limits, realm checks, and display-name
//! validation run in [`prepare_join`] before lookup, so their outcome never
//! reveals whether a PIN matched.

mod admission;
mod chat;
mod display_name;
mod lifecycle;
mod pin;
mod plan;
mod policy;
mod presence;
mod state;

#[cfg(test)]
mod chat_tests;
#[cfg(test)]
mod presence_tests;
#[cfg(test)]
mod tests;

pub use admission::{
    prepare_create, prepare_join, CreateSession, CreatedSession, JoinApproved, JoinAttempt,
    JoinRejection, JoinRequested, JoinRequester, SessionDirectory,
};
pub use chat::{ChatAccepted, ChatLimits, ChatPolicy, ChatSender};
pub use display_name::{NameChangeRequest, NameChanged};
pub use lifecycle::{Departure, ParticipantDeparture};
pub use pin::generate_pin;
pub use plan::{CleanupAction, ClosePlan, CloseReason, Delivery, Recipient};
pub use policy::{SessionLimits, SessionPolicy, SessionPolicyError};
pub use presence::{Disconnection, ReconnectLimits, ReconnectPolicy, Reconnection};
pub use state::{Participant, ParticipantConnection, PendingJoin, Session, SessionLifecycle};
