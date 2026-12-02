//! Client-visible protocol error codes and payloads.
//!
//! Every [`ErrorPayload`] is built from a stable [`ErrorCode`] and that code's
//! fixed safe message. Internal causes, secrets, and client-supplied text never
//! enter a payload. A received payload is accepted only when its message equals
//! the safe message for its code, so a peer cannot supply its own error text.
//!
//! On the wire, `code` and `message` are always present. The optional
//! `request_id`, `field`, and `retry_after_ms` fields are omitted when absent
//! and accepted as either missing or `null` when decoding.

use crate::RequestId;
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use std::fmt;
use std::time::Duration;
use thiserror::Error;

/// Largest `retry_after_ms` value a payload carries or accepts (10 minutes).
pub const MAX_RETRY_AFTER_MS: u64 = 600_000;

/// Largest UTF-8 byte length accepted for a payload message.
///
/// A received message must also equal its code's safe message exactly.
pub const MAX_ERROR_MESSAGE_BYTES: usize = 256;

/// Largest byte length of an error field name.
pub const MAX_ERROR_FIELD_BYTES: usize = 64;

macro_rules! define_error_codes {
    ($($variant:ident => $wire:literal, $message:literal;)+) => {
        /// A stable protocol error code.
        ///
        /// Wire names are fixed once released. Each code has one fixed,
        /// user-safe message that never depends on request data.
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum ErrorCode {
            $(
                #[doc = concat!("Wire code `", $wire, "`.")]
                $variant,
            )+
        }

        impl ErrorCode {
            /// Every defined error code in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// Returns the stable wire name.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)+
                }
            }

            /// Returns the fixed user-safe message for this code.
            #[must_use]
            pub const fn safe_message(self) -> &'static str {
                match self {
                    $(Self::$variant => $message,)+
                }
            }

            /// Parses an exact stable wire name.
            #[must_use]
            pub fn from_wire(value: &str) -> Option<Self> {
                match value {
                    $($wire => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

define_error_codes! {
    MalformedMessage => "MALFORMED_MESSAGE",
        "The message could not be read. Check its format and try again.";
    UnsupportedVersion => "UNSUPPORTED_VERSION",
        "This protocol version is not supported. Use protocol version 1.";
    WrongDirection => "WRONG_DIRECTION",
        "This event cannot be sent in this direction.";
    MessageTooLarge => "MESSAGE_TOO_LARGE",
        "The message is too large to process.";
    RealmMismatch => "REALM_MISMATCH",
        "This request is for a different kind of session. Local network sessions and hosted web sessions are separate.";
    CrossServerForbidden => "CROSS_SERVER_FORBIDDEN",
        "This server does not connect or relay to other LocalChat servers.";
    InvalidDisplayName => "INVALID_DISPLAY_NAME",
        "Use only lowercase letters, digits, and hyphens within the display name length limit.";
    NameChangeLimited => "NAME_CHANGE_LIMITED",
        "Display name changes are limited. Wait before trying again.";
    InvalidReconnectState => "INVALID_RECONNECT_STATE",
        "The previous connection could not be restored. Join the session again.";
    SessionUnavailable => "SESSION_UNAVAILABLE",
        "The session is unavailable. Check the PIN and try again.";
    JoinRejected => "JOIN_REJECTED",
        "The host declined the join request.";
    SessionFull => "SESSION_FULL",
        "The session has reached its participant limit.";
    HostRequired => "HOST_REQUIRED",
        "Only the host can do this.";
    SessionClosed => "SESSION_CLOSED",
        "The session has ended.";
    RateLimited => "RATE_LIMITED",
        "Too many requests. Wait before trying again.";
    CapacityExceeded => "CAPACITY_EXCEEDED",
        "The server is at capacity. Try again later.";
    UploadLimitExceeded => "UPLOAD_LIMIT_EXCEEDED",
        "The file transfer exceeds the server's transfer limits.";
    EmptyMessage => "EMPTY_MESSAGE",
        "Enter a message before sending.";
    MessageTooLong => "MESSAGE_TOO_LONG",
        "The message is too long. Shorten it and try again.";
    InactiveGame => "INACTIVE_GAME",
        "This game is no longer active.";
    CellOccupied => "CELL_OCCUPIED",
        "That cell is already taken. Choose an empty cell.";
    CellOutOfRange => "CELL_OUT_OF_RANGE",
        "Choose a cell numbered 0 through 8.";
    NotAPlayer => "NOT_A_PLAYER",
        "Only the two players can make moves in this game.";
    NotYourTurn => "NOT_YOUR_TURN",
        "It is not your turn.";
    InviteeUnavailable => "INVITEE_UNAVAILABLE",
        "That participant cannot be invited right now.";
    FeatureUnavailable => "FEATURE_UNAVAILABLE",
        "This feature is not available on this server.";
    TransferUnavailable => "TRANSFER_UNAVAILABLE",
        "The file transfer is unavailable.";
    TransferNotAuthorized => "TRANSFER_NOT_AUTHORIZED",
        "You are not authorized for this file transfer.";
    TokenInvalid => "TOKEN_INVALID",
        "The upload authorization is not valid.";
    TokenExpired => "TOKEN_EXPIRED",
        "The upload authorization has expired.";
    TokenUsed => "TOKEN_USED",
        "The upload authorization has already been used.";
    SizeMismatch => "SIZE_MISMATCH",
        "The uploaded file size does not match the declared size.";
    HashMismatch => "HASH_MISMATCH",
        "The uploaded file failed integrity verification.";
    TransferExpired => "TRANSFER_EXPIRED",
        "The file transfer has expired.";
    InvalidConfig => "INVALID_CONFIG",
        "The server configuration is invalid.";
    MissingSecurityLimit => "MISSING_SECURITY_LIMIT",
        "The server configuration is missing a required security limit.";
    TemporaryStorageFailure => "TEMPORARY_STORAGE_FAILURE",
        "Temporary file storage failed. Try the transfer again.";
    BroadcastLagged => "BROADCAST_LAGGED",
        "Some updates were missed. The session state will be refreshed.";
    ShutdownTimeout => "SHUTDOWN_TIMEOUT",
        "The server did not shut down in time.";
    Internal => "INTERNAL_ERROR",
        "The server could not complete the request. Try again.";
}

impl ErrorCode {
    /// Returns whether payloads with this code may carry `retry_after_ms`.
    ///
    /// Only limit outcomes permit retry metadata.
    #[must_use]
    pub const fn permits_retry_after(self) -> bool {
        matches!(
            self,
            Self::RateLimited
                | Self::NameChangeLimited
                | Self::CapacityExceeded
                | Self::UploadLimitExceeded
        )
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ErrorCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        // The rejected value is not echoed into the error message.
        Self::from_wire(&value).ok_or_else(|| de::Error::custom("unknown error code"))
    }
}

const fn is_valid_field_name(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() > MAX_ERROR_FIELD_BYTES || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut index = 1;
    while index < bytes.len() {
        let byte = bytes[index];
        if !(byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'.') {
            return false;
        }
        index += 1;
    }
    true
}

/// A bounded, server-chosen protocol field name attached to an error.
///
/// Names start with a lowercase ASCII letter, continue with lowercase ASCII
/// letters, digits, `_`, or `.`, and contain at most
/// [`MAX_ERROR_FIELD_BYTES`] bytes. Field names identify which input failed;
/// they never contain the input itself.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct ErrorField(Cow<'static, str>);

impl ErrorField {
    /// Creates a field name from a server-chosen static name.
    ///
    /// Evaluate this in a const context, such as a `const` item or
    /// `const { ... }` block, so an invalid name fails to compile.
    ///
    /// # Panics
    ///
    /// Panics if `name` does not satisfy the field-name grammar.
    #[must_use]
    pub const fn from_static(name: &'static str) -> Self {
        assert!(
            is_valid_field_name(name.as_bytes()),
            "invalid error field name"
        );
        Self(Cow::Borrowed(name))
    }

    /// Parses a field name received from the wire.
    pub fn parse(name: impl Into<String>) -> Result<Self, InvalidErrorField> {
        let name = name.into();
        if is_valid_field_name(name.as_bytes()) {
            Ok(Self(Cow::Owned(name)))
        } else {
            Err(InvalidErrorField)
        }
    }

    /// Returns the field name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ErrorField {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for ErrorField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl fmt::Debug for ErrorField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("ErrorField")
            .field(&self.as_str())
            .finish()
    }
}

impl Serialize for ErrorField {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ErrorField {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(de::Error::custom)
    }
}

/// A field name that does not satisfy the error field-name grammar.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error(
    "error field must be 1 to {max} bytes of lowercase ASCII letters, digits, `_`, or `.`, starting with a letter",
    max = MAX_ERROR_FIELD_BYTES
)]
pub struct InvalidErrorField;

/// Converts a retry delay to whole milliseconds, rounding up and clamping to
/// [`MAX_RETRY_AFTER_MS`].
#[must_use]
pub fn bounded_retry_after_ms(delay: Duration) -> u64 {
    let millis = delay.as_nanos().div_ceil(1_000_000);
    u64::try_from(millis).map_or(MAX_RETRY_AFTER_MS, |millis| millis.min(MAX_RETRY_AFTER_MS))
}

/// The client-visible form of a typed error.
///
/// Server code builds payloads only through
/// [`DomainError::to_payload`](crate::DomainError::to_payload), so the message
/// is always the code's fixed safe message, the field is server-chosen, and
/// retry metadata is bounded and present only for limit codes. Decoding
/// enforces the same bounds on received payloads and requires the received
/// message to equal the code's safe message, so a payload can never hold
/// peer-supplied text.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ErrorPayload {
    code: ErrorCode,
    message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<RequestId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<ErrorField>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_after_ms: Option<u64>,
}

impl ErrorPayload {
    /// Builds a payload from trusted server-side parts.
    pub(crate) fn from_parts(
        code: ErrorCode,
        request_id: Option<RequestId>,
        field: Option<ErrorField>,
        retry_after: Option<Duration>,
    ) -> Self {
        Self {
            code,
            message: code.safe_message(),
            request_id,
            field,
            retry_after_ms: retry_after
                .filter(|_| code.permits_retry_after())
                .map(bounded_retry_after_ms),
        }
    }

    /// Returns the stable error code.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        self.code
    }

    /// Returns the user-safe message.
    #[must_use]
    pub fn message(&self) -> &str {
        self.message
    }

    /// Returns the correlated command request identifier, if any.
    #[must_use]
    pub const fn request_id(&self) -> Option<&RequestId> {
        self.request_id.as_ref()
    }

    /// Returns the protocol field that failed validation, if any.
    #[must_use]
    pub const fn field(&self) -> Option<&ErrorField> {
        self.field.as_ref()
    }

    /// Returns the bounded retry delay in milliseconds, if any.
    #[must_use]
    pub const fn retry_after_ms(&self) -> Option<u64> {
        self.retry_after_ms
    }
}

// Deserialize is implemented by hand: the &'static str message field would make
// a derived impl require Deserialize<'static>.
impl<'de> Deserialize<'de> for ErrorPayload {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = WireErrorPayload::deserialize(deserializer)?;
        Self::try_from(wire).map_err(de::Error::custom)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
struct WireErrorPayload {
    code: ErrorCode,
    message: String,
    #[serde(default)]
    request_id: Option<RequestId>,
    #[serde(default)]
    field: Option<ErrorField>,
    #[serde(default)]
    retry_after_ms: Option<u64>,
}

impl TryFrom<WireErrorPayload> for ErrorPayload {
    type Error = InvalidErrorPayload;

    fn try_from(wire: WireErrorPayload) -> Result<Self, Self::Error> {
        if wire.message.is_empty() || wire.message.len() > MAX_ERROR_MESSAGE_BYTES {
            return Err(InvalidErrorPayload::MessageLength);
        }
        if wire.message != wire.code.safe_message() {
            return Err(InvalidErrorPayload::MessageMismatch);
        }
        if let Some(retry_after_ms) = wire.retry_after_ms {
            if !wire.code.permits_retry_after() {
                return Err(InvalidErrorPayload::RetryAfterNotPermitted);
            }
            if retry_after_ms > MAX_RETRY_AFTER_MS {
                return Err(InvalidErrorPayload::RetryAfterTooLarge);
            }
        }
        Ok(Self {
            code: wire.code,
            message: wire.code.safe_message(),
            request_id: wire.request_id,
            field: wire.field,
            retry_after_ms: wire.retry_after_ms,
        })
    }
}

/// A received error payload that violates the payload bounds or whose message
/// is not the safe message for its code.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum InvalidErrorPayload {
    /// The message is empty or longer than [`MAX_ERROR_MESSAGE_BYTES`].
    #[error("error message must contain 1 to {max} bytes", max = MAX_ERROR_MESSAGE_BYTES)]
    MessageLength,
    /// The message is not byte-for-byte the safe message for its code.
    #[error("error message must equal the safe message for its code")]
    MessageMismatch,
    /// The retry delay exceeds [`MAX_RETRY_AFTER_MS`].
    #[error("retry_after_ms must not exceed {max}", max = MAX_RETRY_AFTER_MS)]
    RetryAfterTooLarge,
    /// Retry metadata was attached to a code that does not permit it.
    #[error("retry_after_ms is permitted only for limit errors")]
    RetryAfterNotPermitted,
}

#[cfg(test)]
mod tests {
    use super::{
        bounded_retry_after_ms, ErrorCode, ErrorField, ErrorPayload, InvalidErrorField,
        InvalidErrorPayload, WireErrorPayload, MAX_ERROR_FIELD_BYTES, MAX_ERROR_MESSAGE_BYTES,
        MAX_RETRY_AFTER_MS,
    };
    use crate::RequestId;
    use serde_json::json;
    use std::collections::BTreeSet;
    use std::error::Error;
    use std::time::Duration;

    const REQUEST: &str = "req_000102030405060708090a0b0c0d0e0f";

    const WIRE_NAMES: [(ErrorCode, &str); 40] = [
        (ErrorCode::MalformedMessage, "MALFORMED_MESSAGE"),
        (ErrorCode::UnsupportedVersion, "UNSUPPORTED_VERSION"),
        (ErrorCode::WrongDirection, "WRONG_DIRECTION"),
        (ErrorCode::MessageTooLarge, "MESSAGE_TOO_LARGE"),
        (ErrorCode::RealmMismatch, "REALM_MISMATCH"),
        (ErrorCode::CrossServerForbidden, "CROSS_SERVER_FORBIDDEN"),
        (ErrorCode::InvalidDisplayName, "INVALID_DISPLAY_NAME"),
        (ErrorCode::NameChangeLimited, "NAME_CHANGE_LIMITED"),
        (ErrorCode::InvalidReconnectState, "INVALID_RECONNECT_STATE"),
        (ErrorCode::SessionUnavailable, "SESSION_UNAVAILABLE"),
        (ErrorCode::JoinRejected, "JOIN_REJECTED"),
        (ErrorCode::SessionFull, "SESSION_FULL"),
        (ErrorCode::HostRequired, "HOST_REQUIRED"),
        (ErrorCode::SessionClosed, "SESSION_CLOSED"),
        (ErrorCode::RateLimited, "RATE_LIMITED"),
        (ErrorCode::CapacityExceeded, "CAPACITY_EXCEEDED"),
        (ErrorCode::UploadLimitExceeded, "UPLOAD_LIMIT_EXCEEDED"),
        (ErrorCode::EmptyMessage, "EMPTY_MESSAGE"),
        (ErrorCode::MessageTooLong, "MESSAGE_TOO_LONG"),
        (ErrorCode::InactiveGame, "INACTIVE_GAME"),
        (ErrorCode::CellOccupied, "CELL_OCCUPIED"),
        (ErrorCode::CellOutOfRange, "CELL_OUT_OF_RANGE"),
        (ErrorCode::NotAPlayer, "NOT_A_PLAYER"),
        (ErrorCode::NotYourTurn, "NOT_YOUR_TURN"),
        (ErrorCode::InviteeUnavailable, "INVITEE_UNAVAILABLE"),
        (ErrorCode::FeatureUnavailable, "FEATURE_UNAVAILABLE"),
        (ErrorCode::TransferUnavailable, "TRANSFER_UNAVAILABLE"),
        (ErrorCode::TransferNotAuthorized, "TRANSFER_NOT_AUTHORIZED"),
        (ErrorCode::TokenInvalid, "TOKEN_INVALID"),
        (ErrorCode::TokenExpired, "TOKEN_EXPIRED"),
        (ErrorCode::TokenUsed, "TOKEN_USED"),
        (ErrorCode::SizeMismatch, "SIZE_MISMATCH"),
        (ErrorCode::HashMismatch, "HASH_MISMATCH"),
        (ErrorCode::TransferExpired, "TRANSFER_EXPIRED"),
        (ErrorCode::InvalidConfig, "INVALID_CONFIG"),
        (ErrorCode::MissingSecurityLimit, "MISSING_SECURITY_LIMIT"),
        (
            ErrorCode::TemporaryStorageFailure,
            "TEMPORARY_STORAGE_FAILURE",
        ),
        (ErrorCode::BroadcastLagged, "BROADCAST_LAGGED"),
        (ErrorCode::ShutdownTimeout, "SHUTDOWN_TIMEOUT"),
        (ErrorCode::Internal, "INTERNAL_ERROR"),
    ];

    #[test]
    fn every_error_code_has_its_exact_stable_wire_name() -> Result<(), Box<dyn Error>> {
        let listed: BTreeSet<ErrorCode> = WIRE_NAMES.iter().map(|(code, _)| *code).collect();
        let defined: BTreeSet<ErrorCode> = ErrorCode::ALL.iter().copied().collect();
        assert_eq!(listed, defined);
        assert_eq!(ErrorCode::ALL.len(), WIRE_NAMES.len());

        for (code, wire) in WIRE_NAMES {
            assert_eq!(code.as_str(), wire);
            assert_eq!(code.to_string(), wire);
            assert_eq!(ErrorCode::from_wire(wire), Some(code));

            let json = serde_json::to_string(&code)?;
            assert_eq!(json, format!("\"{wire}\""));
            assert_eq!(serde_json::from_str::<ErrorCode>(&json)?, code);
        }
        Ok(())
    }

    #[test]
    fn unknown_or_noncanonical_codes_are_rejected_without_echo() {
        for candidate in ["\"NOT_A_CODE\"", "\"rate_limited\"", "\"RateLimited\"", "7"] {
            let result = serde_json::from_str::<ErrorCode>(candidate);
            assert!(result.is_err());
            let message = result.map_or_else(|error| error.to_string(), |_| String::new());
            assert!(!message.contains("NOT_A_CODE"));
        }
    }

    #[test]
    fn safe_messages_are_fixed_bounded_and_plain() {
        for code in ErrorCode::ALL {
            let message = code.safe_message();
            assert!(!message.is_empty());
            assert!(message.len() <= MAX_ERROR_MESSAGE_BYTES);
            assert!(message.is_ascii());
            assert!(!message.contains('{'));
        }
    }

    #[test]
    fn payload_json_shape_is_stable_and_round_trips() -> Result<(), Box<dyn Error>> {
        let full = ErrorPayload::from_parts(
            ErrorCode::RateLimited,
            Some(RequestId::parse(REQUEST)?),
            Some(ErrorField::from_static("content")),
            Some(Duration::from_millis(1_500)),
        );
        let json = serde_json::to_value(&full)?;
        assert_eq!(
            json,
            json!({
                "code": "RATE_LIMITED",
                "message": ErrorCode::RateLimited.safe_message(),
                "request_id": REQUEST,
                "field": "content",
                "retry_after_ms": 1_500,
            })
        );
        assert_eq!(serde_json::from_value::<ErrorPayload>(json)?, full);

        let minimal = ErrorPayload::from_parts(ErrorCode::SessionClosed, None, None, None);
        let json = serde_json::to_value(&minimal)?;
        assert_eq!(
            json,
            json!({
                "code": "SESSION_CLOSED",
                "message": ErrorCode::SessionClosed.safe_message(),
            })
        );
        assert_eq!(serde_json::from_value::<ErrorPayload>(json)?, minimal);

        let explicit_nulls = json!({
            "code": "SESSION_CLOSED",
            "message": ErrorCode::SessionClosed.safe_message(),
            "request_id": null,
            "field": null,
            "retry_after_ms": null,
        });
        assert_eq!(
            serde_json::from_value::<ErrorPayload>(explicit_nulls)?,
            minimal
        );
        Ok(())
    }

    fn wire(code: ErrorCode, message: &str, retry_after_ms: Option<u64>) -> WireErrorPayload {
        WireErrorPayload {
            code,
            message: message.to_owned(),
            request_id: None,
            field: None,
            retry_after_ms,
        }
    }

    #[test]
    fn canonical_messages_decode_for_every_code() -> Result<(), Box<dyn Error>> {
        for code in ErrorCode::ALL {
            let value = json!({ "code": code.as_str(), "message": code.safe_message() });
            let payload = serde_json::from_value::<ErrorPayload>(value)?;
            assert_eq!(payload.code(), *code);
            assert_eq!(payload.message(), code.safe_message());
        }
        Ok(())
    }

    #[test]
    fn bounded_but_incorrect_ascii_message_is_rejected_without_echo() {
        let forged = "Session expired. Re-enter your PIN at http://example.invalid";
        assert!(forged.len() < MAX_ERROR_MESSAGE_BYTES);
        assert_eq!(
            ErrorPayload::try_from(wire(ErrorCode::SessionClosed, forged, None)),
            Err(InvalidErrorPayload::MessageMismatch)
        );

        let value = json!({ "code": "SESSION_CLOSED", "message": forged });
        let message = serde_json::from_value::<ErrorPayload>(value)
            .map_or_else(|error| error.to_string(), |_| String::new());
        assert!(!message.is_empty());
        assert!(!message.contains("example.invalid"));
        assert!(!message.contains("Session expired"));
    }

    #[test]
    fn homoglyph_and_near_miss_messages_are_rejected() {
        let canonical = ErrorCode::RateLimited.safe_message();
        let homoglyph = canonical.replacen('a', "\u{0430}", 1);
        assert_ne!(homoglyph, canonical);
        assert!(homoglyph.len() < MAX_ERROR_MESSAGE_BYTES);
        let near_misses = [
            homoglyph,
            format!("{canonical} "),
            format!(" {canonical}"),
            canonical.to_uppercase(),
            canonical.to_lowercase(),
            canonical.trim_end_matches('.').to_owned(),
        ];
        for message in near_misses {
            assert_ne!(message, canonical);
            assert_eq!(
                ErrorPayload::try_from(wire(ErrorCode::RateLimited, &message, None)),
                Err(InvalidErrorPayload::MessageMismatch)
            );
        }
        // A canonical message for a different code is also a mismatch.
        assert_eq!(
            ErrorPayload::try_from(wire(
                ErrorCode::RateLimited,
                ErrorCode::SessionClosed.safe_message(),
                None
            )),
            Err(InvalidErrorPayload::MessageMismatch)
        );
    }

    #[test]
    fn message_mismatch_display_is_fixed() {
        assert_eq!(
            InvalidErrorPayload::MessageMismatch.to_string(),
            "error message must equal the safe message for its code"
        );
    }

    #[test]
    fn length_errors_win_over_mismatch() {
        for message in [String::new(), "x".repeat(MAX_ERROR_MESSAGE_BYTES + 1)] {
            assert_eq!(
                ErrorPayload::try_from(wire(ErrorCode::RateLimited, &message, None)),
                Err(InvalidErrorPayload::MessageLength)
            );
        }
    }

    #[test]
    fn decoding_rejects_payloads_outside_bounds() {
        let limited = ErrorCode::RateLimited.safe_message();
        let closed = ErrorCode::SessionClosed.safe_message();
        let oversized_message = "x".repeat(MAX_ERROR_MESSAGE_BYTES + 1);
        let invalid = [
            json!({ "code": "SESSION_CLOSED", "message": closed, "retry_after_ms": 5 }),
            json!({ "code": "RATE_LIMITED", "message": limited, "retry_after_ms": MAX_RETRY_AFTER_MS + 1 }),
            json!({ "code": "RATE_LIMITED", "message": "" }),
            json!({ "code": "RATE_LIMITED", "message": oversized_message }),
            json!({ "code": "RATE_LIMITED", "message": limited, "field": "Bad Field" }),
            json!({ "code": "RATE_LIMITED", "message": limited, "request_id": "ses_000102030405060708090a0b0c0d0e0f" }),
            json!({ "code": "RATE_LIMITED" }),
        ];
        for value in invalid {
            assert!(serde_json::from_value::<ErrorPayload>(value).is_err());
        }

        assert_eq!(
            ErrorPayload::try_from(wire(ErrorCode::SessionClosed, closed, Some(5))),
            Err(InvalidErrorPayload::RetryAfterNotPermitted)
        );
        assert_eq!(
            ErrorPayload::try_from(wire(
                ErrorCode::RateLimited,
                limited,
                Some(MAX_RETRY_AFTER_MS + 1)
            )),
            Err(InvalidErrorPayload::RetryAfterTooLarge)
        );
        assert!(ErrorPayload::try_from(wire(
            ErrorCode::RateLimited,
            limited,
            Some(MAX_RETRY_AFTER_MS)
        ))
        .is_ok());
    }
    #[test]
    fn server_payloads_drop_retry_metadata_for_non_limit_codes() {
        let payload = ErrorPayload::from_parts(
            ErrorCode::SessionUnavailable,
            None,
            None,
            Some(Duration::from_secs(5)),
        );
        assert_eq!(payload.retry_after_ms(), None);
        assert_eq!(
            payload.message(),
            ErrorCode::SessionUnavailable.safe_message()
        );
    }

    #[test]
    fn retry_delays_round_up_and_clamp() {
        assert_eq!(bounded_retry_after_ms(Duration::ZERO), 0);
        assert_eq!(bounded_retry_after_ms(Duration::from_micros(1)), 1);
        assert_eq!(bounded_retry_after_ms(Duration::from_micros(1_001)), 2);
        assert_eq!(bounded_retry_after_ms(Duration::from_millis(1_500)), 1_500);
        assert_eq!(
            bounded_retry_after_ms(Duration::from_millis(MAX_RETRY_AFTER_MS)),
            MAX_RETRY_AFTER_MS
        );
        assert_eq!(
            bounded_retry_after_ms(Duration::from_secs(86_400)),
            MAX_RETRY_AFTER_MS
        );
        assert_eq!(bounded_retry_after_ms(Duration::MAX), MAX_RETRY_AFTER_MS);
    }

    #[test]
    fn error_field_grammar_is_bounded() {
        const STATIC_FIELD: ErrorField = ErrorField::from_static("payload.cell");
        assert_eq!(STATIC_FIELD.as_str(), "payload.cell");

        for valid in ["display_name", "content", "a1", "payload.cell"] {
            assert_eq!(
                ErrorField::parse(valid).map(|field| field.to_string()),
                Ok(valid.to_owned())
            );
        }
        let too_long = "a".repeat(MAX_ERROR_FIELD_BYTES + 1);
        for invalid in [
            "",
            "Display",
            "1abc",
            "_name",
            "bad field",
            "naïve",
            "name\n",
            too_long.as_str(),
        ] {
            assert_eq!(ErrorField::parse(invalid), Err(InvalidErrorField));
        }
        assert!(ErrorField::parse("a".repeat(MAX_ERROR_FIELD_BYTES)).is_ok());
    }
}
