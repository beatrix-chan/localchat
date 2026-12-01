//! Identity family: display-name commands and broadcasts.

use super::catalog::EventType;
use crate::identity::{validate_display_name, DisplayName, NameError, NamePolicy};
use crate::ParticipantId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A display name submitted by a client and not yet validated.
///
/// Commands carry the raw text so the server authority can apply the
/// configured [`NamePolicy`] and answer with `INVALID_DISPLAY_NAME` instead
/// of a generic malformed-message error. Server events always carry a
/// validated [`DisplayName`].
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct RequestedDisplayName(String);

impl RequestedDisplayName {
    /// Wraps raw display-name text.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the raw, unvalidated text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Validates the text against `policy`.
    pub fn validate(&self, policy: &NamePolicy) -> Result<DisplayName, NameError> {
        validate_display_name(&self.0, policy)
    }
}

impl From<DisplayName> for RequestedDisplayName {
    fn from(name: DisplayName) -> Self {
        Self(name.as_str().to_owned())
    }
}

/// `identity.get`: requests the sender's current participant identity.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IdentityGet {}

/// `identity.set`: requests a display-name change within the session.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct IdentitySet {
    /// The requested display name.
    pub display_name: RequestedDisplayName,
}

/// `identity.current`: the sender's canonical participant identity.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct IdentityCurrent {
    /// The sender's participant identifier.
    pub participant_id: ParticipantId,
    /// The sender's accepted display name.
    pub display_name: DisplayName,
}

/// `identity.updated`: a participant's accepted display-name change.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct IdentityUpdated {
    /// The participant whose name changed.
    pub participant_id: ParticipantId,
    /// The accepted display name.
    pub display_name: DisplayName,
}

/// Identity commands. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum IdentityCommand {
    /// `identity.get`
    Get(IdentityGet),
    /// `identity.set`
    Set(IdentitySet),
}

impl IdentityCommand {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Get(_) => EventType::IdentityGet,
            Self::Set(_) => EventType::IdentitySet,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::IdentityGet => serde_json::from_value(payload).map(Self::Get),
            EventType::IdentitySet => serde_json::from_value(payload).map(Self::Set),
            _ => return None,
        })
    }
}

/// Identity responses and broadcasts. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum IdentityEvent {
    /// `identity.current`
    Current(IdentityCurrent),
    /// `identity.updated`
    Updated(IdentityUpdated),
}

impl IdentityEvent {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Current(_) => EventType::IdentityCurrent,
            Self::Updated(_) => EventType::IdentityUpdated,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::IdentityCurrent => serde_json::from_value(payload).map(Self::Current),
            EventType::IdentityUpdated => serde_json::from_value(payload).map(Self::Updated),
            _ => return None,
        })
    }
}
