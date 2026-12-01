//! Presence family: canonical participant and pending-join state.

use super::catalog::EventType;
use crate::identity::DisplayName;
use crate::{JoinRequestId, ParticipantId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A participant's server-assigned role.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticipantRole {
    /// The participant who can approve joins and end the session.
    Host,
    /// Any other admitted participant.
    Member,
}

/// A participant's canonical connection state.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    /// The participant has a live connection.
    Connected,
    /// The participant disconnected and may reconnect before the grace
    /// period ends.
    GracePeriod,
}

/// One admitted participant as the server sees it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ParticipantSnapshot {
    /// The stable participant identifier.
    pub participant_id: ParticipantId,
    /// The current public display name.
    pub display_name: DisplayName,
    /// The server-assigned role.
    pub role: ParticipantRole,
    /// The canonical connection state.
    pub connection: ConnectionStatus,
}

/// One join request awaiting host approval.
///
/// Also the payload of `session.join_request`, which only the host receives.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct PendingJoinSnapshot {
    /// The server-generated join request identifier.
    pub join_request_id: JoinRequestId,
    /// The requester's validated display name.
    pub display_name: DisplayName,
}

/// The canonical presence state of one session.
///
/// `pending_joins` is populated only in copies sent to the host.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct PresenceSnapshot {
    /// Admitted participants, including those in a grace period.
    pub participants: Vec<ParticipantSnapshot>,
    /// Join requests awaiting host approval.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_joins: Vec<PendingJoinSnapshot>,
}

/// `participant.left`: a participant was removed from presence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ParticipantLeft {
    /// The participant who left.
    pub participant_id: ParticipantId,
}

/// Presence broadcasts. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PresenceEvent {
    /// `presence.update`
    Update(PresenceSnapshot),
    /// `participant.joined`
    ParticipantJoined(ParticipantSnapshot),
    /// `participant.left`
    ParticipantLeft(ParticipantLeft),
}

impl PresenceEvent {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Update(_) => EventType::PresenceUpdate,
            Self::ParticipantJoined(_) => EventType::ParticipantJoined,
            Self::ParticipantLeft(_) => EventType::ParticipantLeft,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::PresenceUpdate => serde_json::from_value(payload).map(Self::Update),
            EventType::ParticipantJoined => {
                serde_json::from_value(payload).map(Self::ParticipantJoined)
            }
            EventType::ParticipantLeft => {
                serde_json::from_value(payload).map(Self::ParticipantLeft)
            }
            _ => return None,
        })
    }
}
