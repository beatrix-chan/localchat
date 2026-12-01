//! System family: typed errors and server lifecycle notices.

use super::catalog::EventType;
use super::error::ErrorPayload;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Largest byte length of an error code token the codec reads.
pub const MAX_ERROR_CODE_BYTES: usize = 64;

/// The fixed local text shown for an error code this client does not know.
pub const UNRECOGNIZED_ERROR_MESSAGE: &str =
    "This server returned an error this client does not recognize.";

/// `server.shutdown`: the server is shutting down and will close the
/// connection.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ServerShutdown {}

/// `session.expired`: the session reached its expiration and was removed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionExpired {}

/// System events. Serializes as the payload object only.
///
/// `system.error` is decoded in two stages by the codec, so this type has no
/// payload decoder of its own.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SystemEvent {
    /// `system.error`
    Error(ErrorPayload),
    /// `server.shutdown`
    ServerShutdown(ServerShutdown),
    /// `session.expired`
    SessionExpired(SessionExpired),
}

impl SystemEvent {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Error(_) => EventType::SystemError,
            Self::ServerShutdown(_) => EventType::ServerShutdown,
            Self::SessionExpired(_) => EventType::SessionExpired,
        }
    }
}

/// Returns whether `token` has the error-code form: 1 to
/// [`MAX_ERROR_CODE_BYTES`] bytes, starting with an uppercase ASCII letter
/// and continuing with uppercase ASCII letters, digits, or `_`.
pub(crate) fn is_error_code_token(token: &str) -> bool {
    let mut bytes = token.bytes();
    token.len() <= MAX_ERROR_CODE_BYTES
        && bytes.next().is_some_and(|first| first.is_ascii_uppercase())
        && bytes.all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

/// A well-formed error code that this client does not recognize.
///
/// Keep it only as bounded diagnostic metadata. Never show it to users; show
/// [`UNRECOGNIZED_ERROR_MESSAGE`] instead.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct UnrecognizedErrorCode(String);

impl UnrecognizedErrorCode {
    pub(crate) fn new(token: &str) -> Option<Self> {
        is_error_code_token(token).then(|| Self(token.to_owned()))
    }

    /// Returns the bounded code token for diagnostics.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for UnrecognizedErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("UnrecognizedErrorCode")
            .field(&self.as_str())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::{is_error_code_token, MAX_ERROR_CODE_BYTES};
    use crate::protocol::ErrorCode;

    #[test]
    fn every_known_code_is_a_valid_code_token() {
        for code in ErrorCode::ALL {
            assert!(is_error_code_token(code.as_str()), "{code}");
        }
        let too_long = "A".repeat(MAX_ERROR_CODE_BYTES + 1);
        for invalid in [
            "",
            "rate_limited",
            "_X",
            "1X",
            "X-Y",
            "X Y",
            too_long.as_str(),
        ] {
            assert!(!is_error_code_token(invalid), "{invalid:?}");
        }
    }
}
