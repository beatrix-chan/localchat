//! Secret value wrappers with safe formatting behavior.

use std::error::Error;
use std::fmt;

const REDACTED: &str = "[REDACTED]";

/// A heap-owned secret that never reveals its value through formatting.
#[derive(Clone, Eq, PartialEq)]
pub struct SecretString(Box<str>);

impl SecretString {
    fn new(value: impl Into<Box<str>>) -> Self {
        Self(value.into())
    }

    /// Returns the secret value through an explicitly named access path.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.0
    }

    /// Consumes the wrapper and returns the secret value.
    #[must_use]
    pub fn into_secret(self) -> Box<str> {
        self.0
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(REDACTED)
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretString([REDACTED])")
    }
}

/// A six-digit session convenience code.
#[derive(Clone, Eq, PartialEq)]
pub struct Pin(SecretString);

impl Pin {
    /// Validates and wraps a six-digit PIN.
    pub fn new(value: impl Into<Box<str>>) -> Result<Self, SecretError> {
        let value = value.into();
        if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(SecretError::InvalidPin);
        }
        Ok(Self(SecretString::new(value)))
    }

    /// Returns the PIN only through an explicitly named access path.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }

    /// Consumes the wrapper and returns the PIN.
    #[must_use]
    pub fn into_secret(self) -> Box<str> {
        self.0.into_secret()
    }
}

impl fmt::Display for Pin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(REDACTED)
    }
}

impl fmt::Debug for Pin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Pin([REDACTED])")
    }
}

macro_rules! define_opaque_secret {
    ($name:ident, $description:literal) => {
        #[doc = $description]
        #[derive(Clone, Eq, PartialEq)]
        pub struct $name(SecretString);

        impl $name {
            /// Wraps a non-empty opaque secret.
            pub fn new(value: impl Into<Box<str>>) -> Result<Self, SecretError> {
                let value = value.into();
                if value.is_empty() {
                    return Err(SecretError::Empty);
                }
                Ok(Self(SecretString::new(value)))
            }

            /// Returns the value only through an explicitly named access path.
            #[must_use]
            pub fn expose_secret(&self) -> &str {
                self.0.expose_secret()
            }

            /// Consumes the wrapper and returns the secret value.
            #[must_use]
            pub fn into_secret(self) -> Box<str> {
                self.0.into_secret()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(REDACTED)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(concat!(stringify!($name), "([REDACTED])"))
            }
        }
    };
}

define_opaque_secret!(
    ReconnectCredential,
    "An opaque server-issued participant reconnection credential."
);
define_opaque_secret!(UploadToken, "An opaque one-time file upload token.");

/// Validation failures for secret wrappers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecretError {
    /// An opaque credential or token was empty.
    Empty,
    /// A PIN was not exactly six ASCII digits.
    InvalidPin,
}

impl fmt::Display for SecretError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("secret must not be empty"),
            Self::InvalidPin => formatter.write_str("PIN must contain exactly six ASCII digits"),
        }
    }
}

impl Error for SecretError {}

#[cfg(test)]
mod tests {
    use super::{Pin, ReconnectCredential, SecretError, UploadToken, REDACTED};

    #[test]
    fn display_and_debug_never_expose_secret_values() {
        let sentinel = "highly-sensitive-value";
        let pin = Pin::new("042731");
        let reconnect = ReconnectCredential::new(sentinel);
        let upload = UploadToken::new(sentinel);

        let formatted = [
            pin.as_ref().map(ToString::to_string),
            pin.as_ref().map(|value| format!("{value:?}")),
            reconnect.as_ref().map(ToString::to_string),
            reconnect.as_ref().map(|value| format!("{value:?}")),
            upload.as_ref().map(ToString::to_string),
            upload.as_ref().map(|value| format!("{value:?}")),
        ];

        for result in formatted {
            assert!(result.is_ok());
            assert!(!result.as_deref().unwrap_or_default().contains(sentinel));
            assert!(!result.as_deref().unwrap_or_default().contains("042731"));
            assert!(result.as_deref().unwrap_or_default().contains(REDACTED));
        }
    }

    #[test]
    fn secrets_are_available_only_through_explicit_accessors() {
        let pin = Pin::new("000007");
        let reconnect = ReconnectCredential::new("reconnect-secret");
        let upload = UploadToken::new("upload-secret");

        assert_eq!(
            pin.as_ref().map(|value| value.expose_secret()),
            Ok("000007")
        );
        assert_eq!(
            reconnect.as_ref().map(|value| value.expose_secret()),
            Ok("reconnect-secret")
        );
        assert_eq!(
            upload.as_ref().map(|value| value.expose_secret()),
            Ok("upload-secret")
        );
    }

    #[test]
    fn pin_and_opaque_secret_validation_is_explicit() {
        assert_eq!(Pin::new("12345"), Err(SecretError::InvalidPin));
        assert_eq!(Pin::new("12345x"), Err(SecretError::InvalidPin));
        assert_eq!(ReconnectCredential::new(""), Err(SecretError::Empty));
        assert_eq!(UploadToken::new(""), Err(SecretError::Empty));
    }
}
