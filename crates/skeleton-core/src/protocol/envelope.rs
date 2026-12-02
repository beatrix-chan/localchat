//! Validated protocol envelopes and decode outcomes.
//!
//! On the wire every envelope has the fields `v`, `type`, `session`,
//! `request_id`, and `payload`. `session` is always present and may be
//! `null` where the catalog allows it. `request_id` is omitted when absent.
//! An [`Envelope`] can only be built through [`Envelope::new`], which applies
//! the catalog's correlation and session-scope rules, so every envelope the
//! codec encodes or returns satisfies them.

use super::catalog::{is_valid_event_name, Correlation, EventType, SessionScope};
use super::error::{ErrorCode, ErrorField, ErrorPayload};
use super::event::{ClientEvent, ProtocolEvent, ServerEvent};
use super::system::{SystemEvent, UnrecognizedErrorCode, UNRECOGNIZED_ERROR_MESSAGE};
use crate::{ProtocolError, RequestId, SessionId};
use std::fmt;

/// The current and only supported protocol major version.
pub const PROTOCOL_VERSION: u16 = 1;

pub(crate) const REQUEST_ID_FIELD: ErrorField = ErrorField::from_static("request_id");
pub(crate) const SESSION_FIELD: ErrorField = ErrorField::from_static("session");
pub(crate) const TYPE_FIELD: ErrorField = ErrorField::from_static("type");

/// Applies the catalog's correlation and session-scope rules.
pub(crate) fn check_catalog_rules(
    event_type: EventType,
    session: Option<&SessionId>,
    request_id: Option<&RequestId>,
) -> Result<(), ProtocolError> {
    if event_type.correlation() == Correlation::Required && request_id.is_none() {
        return Err(ProtocolError::MalformedMessage {
            field: Some(REQUEST_ID_FIELD),
        });
    }
    let session_valid = match event_type.session_scope() {
        SessionScope::Required => session.is_some(),
        SessionScope::Absent => session.is_none(),
        SessionScope::Optional => true,
    };
    if session_valid {
        Ok(())
    } else {
        Err(ProtocolError::MalformedMessage {
            field: Some(SESSION_FIELD),
        })
    }
}

/// A version 1 envelope carrying one direction-specific event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Envelope<E> {
    session: Option<SessionId>,
    request_id: Option<RequestId>,
    event: E,
}

/// An envelope carrying a client-to-server command.
pub type ClientEnvelope = Envelope<ClientEvent>;

/// An envelope carrying a server-to-client response or broadcast.
pub type ServerEnvelope = Envelope<ServerEvent>;

impl<E: ProtocolEvent> Envelope<E> {
    /// Builds an envelope after checking the event's catalog rules.
    ///
    /// Fails with a malformed-message error naming `request_id` when a
    /// required correlation is missing, or naming `session` when the session
    /// value violates the event's session scope.
    pub fn new(
        session: Option<SessionId>,
        request_id: Option<RequestId>,
        event: E,
    ) -> Result<Self, ProtocolError> {
        check_catalog_rules(event.event_type(), session.as_ref(), request_id.as_ref())?;
        event.check_envelope(request_id.as_ref())?;
        Ok(Self {
            session,
            request_id,
            event,
        })
    }

    /// Returns the protocol version this envelope is encoded with.
    #[must_use]
    pub const fn version(&self) -> u16 {
        PROTOCOL_VERSION
    }

    /// Returns the catalog entry for the carried event.
    #[must_use]
    pub fn event_type(&self) -> EventType {
        self.event.event_type()
    }

    /// Returns the addressed session, if any.
    #[must_use]
    pub const fn session(&self) -> Option<&SessionId> {
        self.session.as_ref()
    }

    /// Returns the correlated client request identifier, if any.
    #[must_use]
    pub const fn request_id(&self) -> Option<&RequestId> {
        self.request_id.as_ref()
    }

    /// Returns the carried event.
    #[must_use]
    pub const fn event(&self) -> &E {
        &self.event
    }

    /// Returns the carried event, discarding envelope metadata.
    #[must_use]
    pub fn into_event(self) -> E {
        self.event
    }

    /// Returns the session, request identifier, and event.
    #[must_use]
    pub fn into_parts(self) -> (Option<SessionId>, Option<RequestId>, E) {
        (self.session, self.request_id, self.event)
    }
}

impl ServerEnvelope {
    /// Builds a `system.error` envelope correlated by the payload's own
    /// `request_id`.
    #[must_use]
    pub fn error(session: Option<SessionId>, payload: ErrorPayload) -> Self {
        Self {
            session,
            request_id: payload.request_id().cloned(),
            event: ServerEvent::System(SystemEvent::Error(payload)),
        }
    }
}

/// A well-formed event name that is not in the version 1 catalog.
///
/// The name satisfies the event-name grammar, so it is safe to record as
/// bounded diagnostic metadata.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct UnknownEventName(String);

impl UnknownEventName {
    pub(crate) fn new(name: String) -> Option<Self> {
        (is_valid_event_name(&name) && EventType::from_wire(&name).is_none()).then_some(Self(name))
    }

    /// Returns the event name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UnknownEventName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl fmt::Debug for UnknownEventName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("UnknownEventName")
            .field(&self.as_str())
            .finish()
    }
}

/// A version 1 envelope whose event name is not in the catalog.
///
/// This is a non-fatal outcome: record it as bounded metadata and keep the
/// connection open. The payload is discarded.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnknownEventEnvelope {
    pub(crate) event_name: UnknownEventName,
    pub(crate) session: Option<SessionId>,
    pub(crate) request_id: Option<RequestId>,
}

impl UnknownEventEnvelope {
    /// Returns the unknown event name.
    #[must_use]
    pub const fn event_name(&self) -> &UnknownEventName {
        &self.event_name
    }

    /// Returns the validated session identifier, if any.
    #[must_use]
    pub const fn session(&self) -> Option<&SessionId> {
        self.session.as_ref()
    }

    /// Returns the validated request identifier, if any.
    #[must_use]
    pub const fn request_id(&self) -> Option<&RequestId> {
        self.request_id.as_ref()
    }

    /// Builds the non-fatal answer a server sends for this event:
    /// `FEATURE_UNAVAILABLE` naming the `type` field, correlated with the
    /// validated `request_id` when the envelope had one.
    ///
    /// The answer reports that this server does not support the event. It
    /// carries no part of the received envelope except the validated
    /// correlation, and the connection stays open.
    #[must_use]
    pub fn to_payload(&self) -> ErrorPayload {
        ErrorPayload::from_parts(
            ErrorCode::FeatureUnavailable,
            self.request_id.clone(),
            Some(TYPE_FIELD),
            None,
        )
    }
}

/// A version 1 `system.error` whose code this client does not recognize.
///
/// This is a non-fatal compatibility outcome, distinct from
/// [`UnknownEventEnvelope`]. Only validated correlation metadata and the
/// bounded code token are kept; the peer's message and every other field are
/// discarded. Show [`UnrecognizedErrorEnvelope::fallback_message`] to users.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnrecognizedErrorEnvelope {
    pub(crate) code: UnrecognizedErrorCode,
    pub(crate) session: Option<SessionId>,
    pub(crate) request_id: Option<RequestId>,
}

impl UnrecognizedErrorEnvelope {
    /// Returns the unrecognized code for diagnostics only.
    #[must_use]
    pub const fn code(&self) -> &UnrecognizedErrorCode {
        &self.code
    }

    /// Returns the validated session identifier, if any.
    #[must_use]
    pub const fn session(&self) -> Option<&SessionId> {
        self.session.as_ref()
    }

    /// Returns the validated request identifier, if any.
    #[must_use]
    pub const fn request_id(&self) -> Option<&RequestId> {
        self.request_id.as_ref()
    }

    /// Returns the fixed local text to show instead of peer text.
    #[must_use]
    pub const fn fallback_message(&self) -> &'static str {
        UNRECOGNIZED_ERROR_MESSAGE
    }
}

/// The non-error outcomes of decoding a client-to-server frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DecodeOutcome<E> {
    /// A supported version and a known event.
    Known(Envelope<E>),
    /// A supported version and an unknown event name. Non-fatal.
    Unknown(UnknownEventEnvelope),
}

/// The non-error outcomes of decoding a server-to-client frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServerDecodeOutcome {
    /// A supported version and a known event, including `system.error` with
    /// a known code and its exact canonical message.
    Known(ServerEnvelope),
    /// A supported version and an unknown event name. Non-fatal.
    Unknown(UnknownEventEnvelope),
    /// A `system.error` with an unrecognized code. Non-fatal.
    UnrecognizedError(UnrecognizedErrorEnvelope),
}
