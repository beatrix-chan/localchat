//! The Join session form: a host address and a six-digit PIN.

use crate::editor::{CharacterFilter, TextEditor};
use skeleton_core::Pin;
use std::fmt;
use thiserror::Error;

/// The longest host address the form accepts, in bytes.
pub const MAX_HOST_ADDRESS_BYTES: usize = 255;

/// The number of digits in a PIN.
pub const PIN_DIGITS: usize = 6;

/// A host address typed by the user, such as `192.168.1.20:8787`.
///
/// The form only checks that the value is non-empty, bounded, and free of
/// whitespace and control characters. The application resolves it and
/// connects only to a LocalChat TUI server on the local network.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct HostAddress(String);

impl HostAddress {
    /// Validates a typed host address.
    pub fn parse(value: &str) -> Result<Self, JoinFormError> {
        let value = value.trim();
        if value.is_empty() {
            return Err(JoinFormError::MissingHost);
        }
        if value.len() > MAX_HOST_ADDRESS_BYTES
            || value
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(JoinFormError::InvalidHost);
        }
        Ok(Self(value.to_owned()))
    }

    /// Returns the address text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for HostAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Debug for HostAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("HostAddress").field(&self.0).finish()
    }
}

/// A Join session form value that cannot be submitted.
#[derive(Clone, Copy, Debug, Eq, Error, Hash, PartialEq)]
pub enum JoinFormError {
    /// The host address is empty.
    #[error("Enter the host address, for example 192.168.1.20:8787.")]
    MissingHost,
    /// The host address is too long or contains spaces.
    #[error("The host address cannot contain spaces and must be at most 255 characters.")]
    InvalidHost,
    /// The PIN is not six digits.
    #[error("Enter the six-digit PIN from the host.")]
    InvalidPin,
}

/// The focused field of the form.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum JoinField {
    /// The host address field.
    #[default]
    Host,
    /// The PIN field.
    Pin,
}

/// The Join session form.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JoinForm {
    host: TextEditor,
    pin: TextEditor,
    focus: JoinField,
    error: Option<JoinFormError>,
}

impl Default for JoinForm {
    fn default() -> Self {
        Self::new()
    }
}

impl JoinForm {
    /// Creates an empty form focused on the host address.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            host: TextEditor::new(MAX_HOST_ADDRESS_BYTES, CharacterFilter::NoWhitespace),
            pin: TextEditor::new(PIN_DIGITS, CharacterFilter::Digits),
            focus: JoinField::Host,
            error: None,
        }
    }

    /// Creates a form with the host address filled in and the PIN focused.
    #[must_use]
    pub fn with_host(host: &HostAddress) -> Self {
        Self {
            host: TextEditor::with_text(
                host.as_str(),
                MAX_HOST_ADDRESS_BYTES,
                CharacterFilter::NoWhitespace,
            ),
            focus: JoinField::Pin,
            ..Self::new()
        }
    }

    /// Returns the host address editor.
    #[must_use]
    pub const fn host(&self) -> &TextEditor {
        &self.host
    }

    /// Returns the PIN editor.
    #[must_use]
    pub const fn pin(&self) -> &TextEditor {
        &self.pin
    }

    /// Returns the focused field.
    #[must_use]
    pub const fn focus(&self) -> JoinField {
        self.focus
    }

    /// Returns the last submission error.
    #[must_use]
    pub const fn error(&self) -> Option<JoinFormError> {
        self.error
    }

    /// Moves focus to the other field.
    pub fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            JoinField::Host => JoinField::Pin,
            JoinField::Pin => JoinField::Host,
        };
    }

    /// Returns the focused editor.
    pub fn focused_editor_mut(&mut self) -> &mut TextEditor {
        match self.focus {
            JoinField::Host => &mut self.host,
            JoinField::Pin => &mut self.pin,
        }
    }

    /// Validates the form. On success the PIN field is cleared, so the PIN
    /// is held only in the returned value.
    pub fn submit(&mut self) -> Result<(HostAddress, Pin), JoinFormError> {
        let result = HostAddress::parse(self.host.text()).and_then(|host| {
            Pin::new(self.pin.text())
                .map(|pin| (host, pin))
                .map_err(|_| JoinFormError::InvalidPin)
        });
        match &result {
            Ok(_) => {
                self.pin.clear();
                self.error = None;
            }
            Err(error) => {
                self.error = Some(*error);
                self.focus = match error {
                    JoinFormError::MissingHost | JoinFormError::InvalidHost => JoinField::Host,
                    JoinFormError::InvalidPin => JoinField::Pin,
                };
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{HostAddress, JoinField, JoinForm, JoinFormError};
    use crate::test_support::TestResult;

    #[test]
    fn submission_requires_a_host_and_six_digits() -> TestResult {
        let mut form = JoinForm::new();
        assert_eq!(form.submit().err(), Some(JoinFormError::MissingHost));
        let _ = form.focused_editor_mut().insert_str("192.168.1.20:8787");
        form.toggle_focus();
        assert_eq!(form.focus(), JoinField::Pin);
        let _ = form.focused_editor_mut().insert_str("12a34");
        assert_eq!(form.pin().text(), "1234");
        assert_eq!(form.submit().err(), Some(JoinFormError::InvalidPin));
        let _ = form.focused_editor_mut().insert_str("56");
        let (host, pin) = form.submit()?;
        assert_eq!(host.as_str(), "192.168.1.20:8787");
        assert_eq!(pin.expose_secret(), "123456");
        assert!(form.pin().is_empty());
        Ok(())
    }

    #[test]
    fn host_addresses_are_bounded_and_space_free() -> TestResult {
        assert_eq!(HostAddress::parse("  "), Err(JoinFormError::MissingHost));
        assert_eq!(HostAddress::parse("a b"), Err(JoinFormError::InvalidHost));
        assert_eq!(
            HostAddress::parse(&"a".repeat(256)),
            Err(JoinFormError::InvalidHost)
        );
        assert_eq!(
            HostAddress::parse(" host.local:8787 ")?.to_string(),
            "host.local:8787"
        );
        assert_eq!(
            JoinForm::with_host(&HostAddress::parse("host:1")?).focus(),
            JoinField::Pin
        );
        Ok(())
    }
}
