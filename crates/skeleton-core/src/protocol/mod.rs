//! Version 1 protocol contract shared by every LocalChat product.
//!
//! The [`catalog`] lists every event with its stable dotted name, direction,
//! family, correlation rule, and session scope. [`ClientEvent`] and
//! [`ServerEvent`] hold the direction-specific payload types, [`Envelope`]
//! applies the catalog rules, and [`JsonCodec`] encodes and decodes the
//! readable JSON wire form.

pub mod catalog;
pub mod chat;
mod codec;
mod envelope;
pub mod error;
mod event;
pub mod game;
pub mod identity;
pub mod presence;
pub mod reference;
pub mod session;
pub mod system;
pub mod transfer;
mod wire;

#[cfg(test)]
pub(crate) mod fixtures;

pub use catalog::{
    is_valid_event_name, Correlation, Direction, EventFamily, EventType, SessionScope,
    MAX_EVENT_NAME_BYTES,
};
pub use codec::{DecodeError, JsonCodec, ProtocolCodec, DEFAULT_MAX_FRAME_BYTES};
pub use envelope::{
    ClientEnvelope, DecodeOutcome, Envelope, ServerDecodeOutcome, ServerEnvelope,
    UnknownEventEnvelope, UnknownEventName, UnrecognizedErrorEnvelope, PROTOCOL_VERSION,
};
pub use error::{
    bounded_retry_after_ms, ErrorCode, ErrorField, ErrorPayload, InvalidErrorField,
    InvalidErrorPayload, MAX_ERROR_FIELD_BYTES, MAX_ERROR_MESSAGE_BYTES, MAX_RETRY_AFTER_MS,
};
pub use event::{ClientEvent, ProtocolEvent, ServerEvent};
pub use wire::MAX_OPAQUE_SECRET_BYTES;
