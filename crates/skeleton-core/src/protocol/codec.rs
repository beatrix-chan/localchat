//! The version 1 JSON protocol codec.
//!
//! Decoding runs in two stages. Stage one reads a small raw envelope: it
//! checks the frame size, reads `v`, rejects unsupported major versions
//! before looking at any other field, and validates `request_id`, `type`,
//! `session`, and the `payload` object. Stage two looks up the event name,
//! rejects names that belong to the other direction, reports unknown names as
//! a non-fatal outcome, applies the catalog's correlation and session rules,
//! and decodes the payload for the named event.
//!
//! `system.error` gets one more two-stage step. The codec reads the bounded
//! code token first. A known code must carry its exact canonical message; a
//! mismatched message is malformed and its text is discarded. An unknown code
//! becomes a non-fatal [`UnrecognizedErrorEnvelope`] that keeps only
//! validated correlation metadata.
//!
//! Decode errors never contain received text. When a `request_id` was
//! validated before the failure, [`DecodeError`] carries it so the server can
//! send a correlated error. The codec makes no authorization decisions.

use super::catalog::{is_valid_event_name, Direction, EventType};
use super::envelope::{
    check_catalog_rules, ClientEnvelope, DecodeOutcome, Envelope, ServerDecodeOutcome,
    ServerEnvelope, UnknownEventEnvelope, UnknownEventName, UnrecognizedErrorEnvelope,
    PROTOCOL_VERSION, REQUEST_ID_FIELD, SESSION_FIELD,
};
use super::error::{ErrorCode, ErrorField, ErrorPayload};
use super::event::{ClientEvent, ProtocolEvent, ServerEvent};
use super::system::{is_error_code_token, SystemEvent, UnrecognizedErrorCode};
use crate::{DomainError, ProtocolError, RequestId, SessionId};
use serde::de::{self, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::fmt;
use std::num::NonZeroUsize;
use thiserror::Error;

/// The frame-size limit used by [`JsonCodec::default`] (64 KiB).
pub const DEFAULT_MAX_FRAME_BYTES: usize = 64 * 1024;

const DEFAULT_FRAME_LIMIT: NonZeroUsize =
    NonZeroUsize::MIN.saturating_add(DEFAULT_MAX_FRAME_BYTES - 1);

const VERSION_FIELD: ErrorField = ErrorField::from_static("v");
const TYPE_FIELD: ErrorField = ErrorField::from_static("type");
const PAYLOAD_FIELD: ErrorField = ErrorField::from_static("payload");
const PAYLOAD_CODE_FIELD: ErrorField = ErrorField::from_static("payload.code");
const PAYLOAD_MESSAGE_FIELD: ErrorField = ErrorField::from_static("payload.message");
const PAYLOAD_REQUEST_ID_FIELD: ErrorField = ErrorField::from_static("payload.request_id");

/// Encodes and decodes version 1 protocol envelopes.
///
/// The server uses [`decode_client`](Self::decode_client) and
/// [`encode_server`](Self::encode_server); clients use
/// [`encode_client`](Self::encode_client) and
/// [`decode_server`](Self::decode_server).
pub trait ProtocolCodec {
    /// Decodes a client-to-server frame.
    fn decode_client(&self, bytes: &[u8]) -> Result<DecodeOutcome<ClientEvent>, DecodeError>;

    /// Encodes a server-to-client envelope as JSON.
    fn encode_server(&self, envelope: &ServerEnvelope) -> Result<Vec<u8>, ProtocolError>;

    /// Decodes a server-to-client frame.
    fn decode_server(&self, bytes: &[u8]) -> Result<ServerDecodeOutcome, DecodeError>;

    /// Encodes a client-to-server envelope as JSON.
    fn encode_client(&self, envelope: &ClientEnvelope) -> Result<Vec<u8>, ProtocolError>;
}

/// A decode failure, with the request identifier when one was validated
/// before the failure.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[error("{error}")]
pub struct DecodeError {
    error: ProtocolError,
    request_id: Option<RequestId>,
}

impl DecodeError {
    fn new(error: ProtocolError, request_id: Option<RequestId>) -> Self {
        Self { error, request_id }
    }

    fn malformed(field: Option<ErrorField>, request_id: Option<&RequestId>) -> Self {
        Self::new(
            ProtocolError::MalformedMessage { field },
            request_id.cloned(),
        )
    }

    /// Returns the typed protocol error.
    #[must_use]
    pub const fn error(&self) -> &ProtocolError {
        &self.error
    }

    /// Returns the validated request identifier, if one was read.
    #[must_use]
    pub const fn request_id(&self) -> Option<&RequestId> {
        self.request_id.as_ref()
    }

    /// Returns the typed error and the validated request identifier.
    #[must_use]
    pub fn into_parts(self) -> (ProtocolError, Option<RequestId>) {
        (self.error, self.request_id)
    }

    /// Builds the correlated client-visible error payload.
    #[must_use]
    pub fn to_payload(&self) -> ErrorPayload {
        DomainError::from(self.error.clone()).to_payload(self.request_id.clone())
    }
}

/// The JSON implementation of [`ProtocolCodec`].
///
/// Decoding rejects frames larger than the configured limit before parsing.
/// Encoding produces compact JSON with stable field and event names and does
/// not apply the limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JsonCodec {
    max_frame_bytes: NonZeroUsize,
}

impl JsonCodec {
    /// Creates a codec that rejects frames larger than `max_frame_bytes`.
    #[must_use]
    pub const fn new(max_frame_bytes: NonZeroUsize) -> Self {
        Self { max_frame_bytes }
    }

    /// Returns the decode frame-size limit in bytes.
    #[must_use]
    pub const fn max_frame_bytes(&self) -> NonZeroUsize {
        self.max_frame_bytes
    }

    fn decode_header(&self, bytes: &[u8]) -> Result<Header, DecodeError> {
        if bytes.len() > self.max_frame_bytes.get() {
            return Err(DecodeError::new(ProtocolError::MessageTooLarge, None));
        }
        let raw: RawEnvelope =
            serde_json::from_slice(bytes).map_err(|_| DecodeError::malformed(None, None))?;

        let version = raw
            .v
            .as_ref()
            .and_then(Value::as_u64)
            .ok_or_else(|| DecodeError::malformed(Some(VERSION_FIELD), None))?;
        if version != u64::from(PROTOCOL_VERSION) {
            return Err(DecodeError::new(
                ProtocolError::UnsupportedVersion { received: version },
                None,
            ));
        }

        let request_id = match raw.request_id {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) => Some(
                RequestId::parse(value)
                    .map_err(|_| DecodeError::malformed(Some(REQUEST_ID_FIELD), None))?,
            ),
            Some(_) => return Err(DecodeError::malformed(Some(REQUEST_ID_FIELD), None)),
        };
        let correlation = request_id.as_ref();

        let event_name = match raw.event_type {
            Some(Value::String(name)) if is_valid_event_name(&name) => name,
            _ => return Err(DecodeError::malformed(Some(TYPE_FIELD), correlation)),
        };

        let session = match raw.session {
            Some(Value::Null) => None,
            Some(Value::String(value)) => Some(
                SessionId::parse(value)
                    .map_err(|_| DecodeError::malformed(Some(SESSION_FIELD), correlation))?,
            ),
            _ => return Err(DecodeError::malformed(Some(SESSION_FIELD), correlation)),
        };

        let payload = match raw.payload {
            Some(payload @ Value::Object(_)) => payload,
            _ => return Err(DecodeError::malformed(Some(PAYLOAD_FIELD), correlation)),
        };

        Ok(Header {
            event_name,
            session,
            request_id,
            payload,
        })
    }
}

impl Default for JsonCodec {
    fn default() -> Self {
        Self::new(DEFAULT_FRAME_LIMIT)
    }
}

impl ProtocolCodec for JsonCodec {
    fn decode_client(&self, bytes: &[u8]) -> Result<DecodeOutcome<ClientEvent>, DecodeError> {
        let (event_type, header) =
            match classify(self.decode_header(bytes)?, Direction::ClientToServer)? {
                Classified::Known(event_type, header) => (event_type, header),
                Classified::Unknown(unknown) => return Ok(DecodeOutcome::Unknown(unknown)),
            };
        let Header {
            session,
            request_id,
            payload,
            ..
        } = header;
        let event = decode_payload(
            ClientEvent::decode(event_type, payload),
            request_id.as_ref(),
        )?;
        build(session, request_id, event).map(DecodeOutcome::Known)
    }

    fn encode_server(&self, envelope: &ServerEnvelope) -> Result<Vec<u8>, ProtocolError> {
        encode(envelope)
    }

    fn decode_server(&self, bytes: &[u8]) -> Result<ServerDecodeOutcome, DecodeError> {
        let (event_type, header) =
            match classify(self.decode_header(bytes)?, Direction::ServerToClient)? {
                Classified::Known(event_type, header) => (event_type, header),
                Classified::Unknown(unknown) => return Ok(ServerDecodeOutcome::Unknown(unknown)),
            };
        if event_type == EventType::SystemError {
            return decode_system_error(header);
        }
        let Header {
            session,
            request_id,
            payload,
            ..
        } = header;
        let event = decode_payload(
            ServerEvent::decode(event_type, payload),
            request_id.as_ref(),
        )?;
        build(session, request_id, event).map(ServerDecodeOutcome::Known)
    }

    fn encode_client(&self, envelope: &ClientEnvelope) -> Result<Vec<u8>, ProtocolError> {
        encode(envelope)
    }
}

/// The validated stage-one envelope fields.
struct Header {
    event_name: String,
    session: Option<SessionId>,
    request_id: Option<RequestId>,
    payload: Value,
}

enum Classified {
    Known(EventType, Header),
    Unknown(UnknownEventEnvelope),
}

/// Looks up the event name and applies direction and catalog rules.
fn classify(header: Header, direction: Direction) -> Result<Classified, DecodeError> {
    let Some(event_type) = EventType::from_wire(&header.event_name) else {
        let event_name = UnknownEventName::new(header.event_name)
            .ok_or_else(|| DecodeError::malformed(Some(TYPE_FIELD), header.request_id.as_ref()))?;
        return Ok(Classified::Unknown(UnknownEventEnvelope {
            event_name,
            session: header.session,
            request_id: header.request_id,
        }));
    };
    if event_type.direction() != direction {
        return Err(DecodeError::new(
            ProtocolError::WrongDirection,
            header.request_id,
        ));
    }
    check_catalog_rules(
        event_type,
        header.session.as_ref(),
        header.request_id.as_ref(),
    )
    .map_err(|error| DecodeError::new(error, header.request_id.clone()))?;
    Ok(Classified::Known(event_type, header))
}

fn decode_payload<E>(
    decoded: Option<Result<E, serde_json::Error>>,
    request_id: Option<&RequestId>,
) -> Result<E, DecodeError> {
    match decoded {
        Some(Ok(event)) => Ok(event),
        // The serde error may quote received values, so it is dropped.
        Some(Err(_)) => Err(DecodeError::malformed(Some(PAYLOAD_FIELD), request_id)),
        None => Err(DecodeError::new(
            ProtocolError::WrongDirection,
            request_id.cloned(),
        )),
    }
}

fn build<E: ProtocolEvent>(
    session: Option<SessionId>,
    request_id: Option<RequestId>,
    event: E,
) -> Result<Envelope<E>, DecodeError> {
    let correlation = request_id.clone();
    Envelope::new(session, request_id, event).map_err(|error| DecodeError::new(error, correlation))
}

/// Decodes `system.error` by reading the code token before the payload.
fn decode_system_error(header: Header) -> Result<ServerDecodeOutcome, DecodeError> {
    let Header {
        session,
        request_id,
        payload,
        ..
    } = header;
    let correlation = request_id.as_ref();

    // Stage one: a bounded code token.
    let token = payload
        .get("code")
        .and_then(Value::as_str)
        .filter(|token| is_error_code_token(token))
        .ok_or_else(|| DecodeError::malformed(Some(PAYLOAD_CODE_FIELD), correlation))?;

    // Stage two: map the token to a local code.
    if let Some(code) = ErrorCode::from_wire(token) {
        if payload.get("message").and_then(Value::as_str) != Some(code.safe_message()) {
            // The peer text is discarded, never displayed or logged.
            return Err(DecodeError::malformed(
                Some(PAYLOAD_MESSAGE_FIELD),
                correlation,
            ));
        }
        let error_payload: ErrorPayload = serde_json::from_value(payload)
            .map_err(|_| DecodeError::malformed(Some(PAYLOAD_FIELD), correlation))?;
        let event = ServerEvent::System(SystemEvent::Error(error_payload));
        return build(session, request_id, event).map(ServerDecodeOutcome::Known);
    }

    let code = UnrecognizedErrorCode::new(token)
        .ok_or_else(|| DecodeError::malformed(Some(PAYLOAD_CODE_FIELD), correlation))?;
    let payload_request_id = match payload.get("request_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(
            RequestId::parse(value.as_str())
                .map_err(|_| DecodeError::malformed(Some(PAYLOAD_REQUEST_ID_FIELD), correlation))?,
        ),
        Some(_) => {
            return Err(DecodeError::malformed(
                Some(PAYLOAD_REQUEST_ID_FIELD),
                correlation,
            ))
        }
    };
    if payload_request_id != request_id {
        return Err(DecodeError::malformed(Some(REQUEST_ID_FIELD), correlation));
    }
    Ok(ServerDecodeOutcome::UnrecognizedError(
        UnrecognizedErrorEnvelope {
            code,
            session,
            request_id,
        },
    ))
}

#[derive(Serialize)]
struct WireEnvelope<'a, E> {
    v: u16,
    #[serde(rename = "type")]
    event_type: &'static str,
    session: Option<&'a SessionId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<&'a RequestId>,
    payload: &'a E,
}

fn encode<E: ProtocolEvent>(envelope: &Envelope<E>) -> Result<Vec<u8>, ProtocolError> {
    let wire = WireEnvelope {
        v: PROTOCOL_VERSION,
        event_type: envelope.event_type().as_str(),
        session: envelope.session(),
        request_id: envelope.request_id(),
        payload: envelope.event(),
    };
    serde_json::to_vec(&wire).map_err(|_| ProtocolError::MalformedMessage { field: None })
}

/// The stage-one envelope: each known top-level field as an unparsed value.
///
/// Only a JSON object is accepted, duplicate known fields are rejected, and
/// unknown top-level fields are ignored for forward compatibility.
#[derive(Default)]
struct RawEnvelope {
    v: Option<Value>,
    event_type: Option<Value>,
    session: Option<Value>,
    request_id: Option<Value>,
    payload: Option<Value>,
}

impl<'de> Deserialize<'de> for RawEnvelope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(RawEnvelopeVisitor)
    }
}

struct RawEnvelopeVisitor;

impl<'de> Visitor<'de> for RawEnvelopeVisitor {
    type Value = RawEnvelope;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a protocol envelope object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut raw = RawEnvelope::default();
        while let Some(key) = map.next_key::<String>()? {
            let slot = match key.as_str() {
                "v" => &mut raw.v,
                "type" => &mut raw.event_type,
                "session" => &mut raw.session,
                "request_id" => &mut raw.request_id,
                "payload" => &mut raw.payload,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                    continue;
                }
            };
            if slot.is_some() {
                return Err(de::Error::custom("duplicate envelope field"));
            }
            *slot = Some(map.next_value()?);
        }
        Ok(raw)
    }
}

#[cfg(test)]
mod tests;
