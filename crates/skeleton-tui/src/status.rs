//! Typed status messages for the dismissible status area.
//!
//! Errors keep their stable [`ErrorCode`] and show only the code's fixed safe
//! message, so a peer can never place its own text in the status area. An
//! error code this client does not recognize shows a fixed local fallback.

use skeleton_core::protocol::{ErrorCode, ErrorPayload, UnrecognizedErrorEnvelope};
use std::borrow::Cow;
use std::fmt;

/// How important a status message is.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum StatusLevel {
    /// Neutral information.
    Info,
    /// A completed action.
    Success,
    /// Something needs attention but nothing failed.
    Warning,
    /// An operation failed.
    Error,
}

impl StatusLevel {
    /// Returns the visible text prefix, so the level does not depend on color.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Success => "Done",
            Self::Warning => "Warning",
            Self::Error => "Error",
        }
    }
}

/// The group a typed error code belongs to, as listed in TUI help.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ErrorCategory {
    /// Messages that could not be read or used the wrong protocol version.
    Protocol,
    /// Requests that crossed the local network and hosted web boundary.
    Isolation,
    /// Display names and reconnection state.
    Identity,
    /// Joining, approval, capacity, and session lifecycle.
    Session,
    /// Rate and capacity limits.
    Limit,
    /// Chat message validation.
    Chat,
    /// Game invitations and moves.
    Game,
    /// Optional features and file transfers.
    Transfer,
    /// Server configuration.
    Configuration,
    /// Temporary server failures.
    Internal,
}

impl ErrorCategory {
    /// Every category in help order.
    pub const ALL: [Self; 10] = [
        Self::Protocol,
        Self::Isolation,
        Self::Identity,
        Self::Session,
        Self::Limit,
        Self::Chat,
        Self::Game,
        Self::Transfer,
        Self::Configuration,
        Self::Internal,
    ];

    /// Returns the category of `code`.
    #[must_use]
    pub const fn of(code: ErrorCode) -> Self {
        match code {
            ErrorCode::MalformedMessage
            | ErrorCode::UnsupportedVersion
            | ErrorCode::WrongDirection
            | ErrorCode::MessageTooLarge => Self::Protocol,
            ErrorCode::RealmMismatch | ErrorCode::CrossServerForbidden => Self::Isolation,
            ErrorCode::InvalidDisplayName
            | ErrorCode::NameChangeLimited
            | ErrorCode::InvalidReconnectState => Self::Identity,
            ErrorCode::SessionUnavailable
            | ErrorCode::JoinRejected
            | ErrorCode::SessionFull
            | ErrorCode::HostRequired
            | ErrorCode::SessionClosed => Self::Session,
            ErrorCode::RateLimited
            | ErrorCode::CapacityExceeded
            | ErrorCode::UploadLimitExceeded => Self::Limit,
            ErrorCode::EmptyMessage | ErrorCode::MessageTooLong => Self::Chat,
            ErrorCode::InactiveGame
            | ErrorCode::CellOccupied
            | ErrorCode::CellOutOfRange
            | ErrorCode::NotAPlayer
            | ErrorCode::NotYourTurn
            | ErrorCode::InviteeUnavailable => Self::Game,
            ErrorCode::FeatureUnavailable
            | ErrorCode::TransferUnavailable
            | ErrorCode::TransferNotAuthorized
            | ErrorCode::TokenInvalid
            | ErrorCode::TokenExpired
            | ErrorCode::TokenUsed
            | ErrorCode::SizeMismatch
            | ErrorCode::HashMismatch
            | ErrorCode::TransferExpired => Self::Transfer,
            ErrorCode::InvalidConfig | ErrorCode::MissingSecurityLimit => Self::Configuration,
            ErrorCode::TemporaryStorageFailure
            | ErrorCode::BroadcastLagged
            | ErrorCode::ShutdownTimeout
            | ErrorCode::Internal => Self::Internal,
        }
    }

    /// Returns the category name shown in help.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Protocol => "Protocol",
            Self::Isolation => "Isolation",
            Self::Identity => "Identity",
            Self::Session => "Session",
            Self::Limit => "Limits",
            Self::Chat => "Chat",
            Self::Game => "Tic-tac-toe",
            Self::Transfer => "Features and file transfer",
            Self::Configuration => "Configuration",
            Self::Internal => "Server",
        }
    }

    /// Returns a one-sentence explanation shown in help.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Protocol => {
                "A message could not be read or used an unsupported protocol version."
            }
            Self::Isolation => {
                "The request was for a different kind of session or another server."
            }
            Self::Identity => {
                "A display name was invalid, changed too often, or a reconnection could not be restored."
            }
            Self::Session => {
                "The session was unavailable, full, closed, or the host declined the request."
            }
            Self::Limit => "Too many requests were made. Wait before trying again.",
            Self::Chat => "The message was empty or too long.",
            Self::Game => "The game is over, the cell is taken, or it is not your turn.",
            Self::Transfer => {
                "A feature is not available here, or a file transfer failed its checks."
            }
            Self::Configuration => "The server configuration is invalid.",
            Self::Internal => "The server could not complete the request. Try again.",
        }
    }

    /// Returns the codes in this category, in code declaration order.
    pub fn codes(self) -> impl Iterator<Item = ErrorCode> {
        ErrorCode::ALL
            .iter()
            .copied()
            .filter(move |code| Self::of(*code) == self)
    }
}

/// One message in the status area.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatusMessage {
    level: StatusLevel,
    text: Cow<'static, str>,
    code: Option<ErrorCode>,
}

impl StatusMessage {
    /// Creates a message with local text.
    #[must_use]
    pub fn new(level: StatusLevel, text: impl Into<Cow<'static, str>>) -> Self {
        Self {
            level,
            text: text.into(),
            code: None,
        }
    }

    /// Creates an informational message.
    #[must_use]
    pub fn info(text: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusLevel::Info, text)
    }

    /// Creates a success message.
    #[must_use]
    pub fn success(text: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusLevel::Success, text)
    }

    /// Creates a warning.
    #[must_use]
    pub fn warning(text: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusLevel::Warning, text)
    }

    /// Creates an error showing the safe message for `code`.
    #[must_use]
    pub fn error(code: ErrorCode) -> Self {
        Self {
            level: StatusLevel::Error,
            text: Cow::Borrowed(code.safe_message()),
            code: Some(code),
        }
    }

    /// Creates an error for `code` with local, non-secret detail appended.
    #[must_use]
    pub fn error_with_detail(code: ErrorCode, detail: impl fmt::Display) -> Self {
        Self {
            level: StatusLevel::Error,
            text: Cow::Owned(format!("{} ({detail})", code.safe_message())),
            code: Some(code),
        }
    }

    /// Creates an error from a received `system.error` payload.
    #[must_use]
    pub fn from_payload(payload: &ErrorPayload) -> Self {
        let code = payload.code();
        match payload.retry_after_ms() {
            Some(retry_after_ms) => {
                let seconds = retry_after_ms.div_ceil(1_000).max(1);
                Self {
                    level: StatusLevel::Error,
                    text: Cow::Owned(format!("{} Try again in {seconds} s.", code.safe_message())),
                    code: Some(code),
                }
            }
            None => Self::error(code),
        }
    }

    /// Creates an error for an error code this client does not recognize.
    ///
    /// Shows only the fixed local fallback text; the unrecognized code stays
    /// out of the visible message.
    #[must_use]
    pub fn unrecognized(envelope: &UnrecognizedErrorEnvelope) -> Self {
        Self::new(StatusLevel::Error, envelope.fallback_message())
    }

    /// Returns the level.
    #[must_use]
    pub const fn level(&self) -> StatusLevel {
        self.level
    }

    /// Returns the message text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the typed error code, if any.
    #[must_use]
    pub const fn code(&self) -> Option<ErrorCode> {
        self.code
    }

    /// Returns the error category, if this is a typed error.
    #[must_use]
    pub fn category(&self) -> Option<ErrorCategory> {
        self.code.map(ErrorCategory::of)
    }
}

impl fmt::Display for StatusMessage {
    /// Formats as `Level: text` or `Error CODE: text`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(code) => write!(formatter, "{} {code}: {}", self.level.label(), self.text),
            None => write!(formatter, "{}: {}", self.level.label(), self.text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ErrorCategory, StatusLevel, StatusMessage};
    use skeleton_core::protocol::ErrorCode;
    use std::collections::BTreeSet;

    #[test]
    fn every_error_code_belongs_to_exactly_one_listed_category() {
        let listed: BTreeSet<ErrorCode> = ErrorCategory::ALL
            .iter()
            .flat_map(|category| category.codes())
            .collect();
        let defined: BTreeSet<ErrorCode> = ErrorCode::ALL.iter().copied().collect();
        assert_eq!(listed, defined);
        let total: usize = ErrorCategory::ALL
            .iter()
            .map(|category| category.codes().count())
            .sum();
        assert_eq!(total, ErrorCode::ALL.len());
    }

    #[test]
    fn errors_show_the_code_and_its_safe_message() {
        let status = StatusMessage::error(ErrorCode::SessionUnavailable);
        assert_eq!(status.level(), StatusLevel::Error);
        assert_eq!(status.text(), ErrorCode::SessionUnavailable.safe_message());
        assert_eq!(status.category(), Some(ErrorCategory::Session));
        assert_eq!(
            status.to_string(),
            format!(
                "Error SESSION_UNAVAILABLE: {}",
                ErrorCode::SessionUnavailable.safe_message()
            )
        );
        assert_eq!(StatusMessage::info("Hello").to_string(), "Info: Hello");
    }
}
