//! Secret value wrappers with safe formatting behavior.

use std::error::Error;
use std::fmt;

use subtle::ConstantTimeEq;

const REDACTED: &str = "[REDACTED]";

/// A heap-owned secret that never reveals its value through formatting.
///
/// Secrets deliberately do not implement `PartialEq`; compare them with
/// [`SecretString::ct_eq`].
#[derive(Clone)]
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

    /// Compares two secrets without short-circuiting on the first differing
    /// byte.
    ///
    /// The comparison is constant-time for equal-length inputs. Lengths are
    /// not treated as secret, so inputs of different lengths compare unequal
    /// immediately.
    #[must_use]
    pub fn ct_eq(&self, other: &Self) -> bool {
        self.0.as_bytes().ct_eq(other.0.as_bytes()).into()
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
///
/// Compare PINs with [`Pin::ct_eq`]; `==` is intentionally unsupported.
///
/// ```
/// use skeleton_core::Pin;
/// # fn main() -> Result<(), skeleton_core::SecretError> {
/// let (a, b) = (Pin::new("123456")?, Pin::new("123456")?);
/// assert!(a.ct_eq(&b));
/// # Ok(())
/// # }
/// ```
///
/// ```compile_fail
/// use skeleton_core::Pin;
/// # fn main() -> Result<(), skeleton_core::SecretError> {
/// let (a, b) = (Pin::new("123456")?, Pin::new("123456")?);
/// assert!(a == b);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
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

    /// Compares PINs in constant time. See [`SecretString::ct_eq`].
    #[must_use]
    pub fn ct_eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0)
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
        ///
        /// Compare with `ct_eq`; `==` is intentionally unsupported.
        ///
        #[doc = concat!(
                            "```\nuse skeleton_core::", stringify!($name), ";\n",
                            "# fn main() -> Result<(), skeleton_core::SecretError> {\n",
                            "let (a, b) = (", stringify!($name), "::new(\"abc\")?, ",
                            stringify!($name), "::new(\"abc\")?);\n",
                            "assert!(a.ct_eq(&b));\n# Ok(())\n# }\n```"
                        )]
        ///
        #[doc = concat!(
                            "```compile_fail\nuse skeleton_core::", stringify!($name), ";\n",
                            "# fn main() -> Result<(), skeleton_core::SecretError> {\n",
                            "let (a, b) = (", stringify!($name), "::new(\"abc\")?, ",
                            stringify!($name), "::new(\"abc\")?);\n",
                            "assert!(a == b);\n# Ok(())\n# }\n```"
                        )]
        #[derive(Clone)]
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

            /// Compares secrets in constant time for equal-length inputs;
            /// lengths are not treated as secret. See [`SecretString::ct_eq`].
            #[must_use]
            pub fn ct_eq(&self, other: &Self) -> bool {
                self.0.ct_eq(&other.0)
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
    use super::{Pin, ReconnectCredential, SecretError, SecretString, UploadToken, REDACTED};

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
        assert_eq!(Pin::new("12345").err(), Some(SecretError::InvalidPin));
        assert_eq!(Pin::new("12345x").err(), Some(SecretError::InvalidPin));
        assert_eq!(ReconnectCredential::new("").err(), Some(SecretError::Empty));
        assert_eq!(UploadToken::new("").err(), Some(SecretError::Empty));
    }

    #[test]
    fn secret_string_ct_eq_handles_equal_different_and_unequal_lengths() {
        let secret = SecretString::new("secret-aaaa");
        assert!(secret.ct_eq(&SecretString::new("secret-aaaa")));
        assert!(!secret.ct_eq(&SecretString::new("secret-aaab")));
        assert!(!secret.ct_eq(&SecretString::new("secret-aaa")));
    }

    #[test]
    fn opaque_secrets_ct_eq_handles_equal_different_and_unequal_lengths() -> Result<(), SecretError>
    {
        let credential = ReconnectCredential::new("credential-1")?;
        assert!(credential.ct_eq(&ReconnectCredential::new("credential-1")?));
        assert!(!credential.ct_eq(&ReconnectCredential::new("credential-2")?));
        assert!(!credential.ct_eq(&ReconnectCredential::new("credential-12")?));

        let token = UploadToken::new("token-1")?;
        assert!(token.ct_eq(&UploadToken::new("token-1")?));
        assert!(!token.ct_eq(&UploadToken::new("token-2")?));
        assert!(!token.ct_eq(&UploadToken::new("token-11")?));
        Ok(())
    }

    #[test]
    fn pin_ct_eq_handles_equal_and_different_values() -> Result<(), SecretError> {
        // `Pin::new` only accepts six digits, so a different-length Pin cannot be built.
        let pin = Pin::new("123456")?;
        assert!(pin.ct_eq(&Pin::new("123456")?));
        assert!(!pin.ct_eq(&Pin::new("123457")?));
        Ok(())
    }
}
