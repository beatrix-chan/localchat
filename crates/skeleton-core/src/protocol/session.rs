//! Session family: creation, PIN joins, host approval, reconnection, and
//! lifecycle.

use super::catalog::EventType;
use super::identity::RequestedDisplayName;
use super::presence::{PendingJoinSnapshot, PresenceSnapshot};
use super::wire;
use crate::{JoinRequestId, ParticipantId, Pin, Realm, ReconnectCredential};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Optional capabilities the serving instance has enabled.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionCapabilities {
    /// Whether consent-based file transfer is enabled.
    pub file_transfer: bool,
}

/// The canonical state a participant receives on admission or resync.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionSnapshot {
    /// Whether this is a local network session or a hosted web session.
    pub realm: Realm,
    /// The optional capabilities enabled on this server.
    pub capabilities: SessionCapabilities,
    /// The canonical presence state.
    pub presence: PresenceSnapshot,
}

/// `session.create`: creates a session with the sender as host.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionCreate {
    /// The realm the client expects; a mismatch is an isolation error.
    pub realm: Realm,
    /// The host's requested display name.
    pub display_name: RequestedDisplayName,
}

/// `session.join`: asks to join the session protected by `pin`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionJoin {
    /// The realm the client expects; a mismatch is an isolation error.
    pub realm: Realm,
    /// The six-digit session PIN.
    #[serde(with = "wire::pin")]
    pub pin: Pin,
    /// The requester's requested display name.
    pub display_name: RequestedDisplayName,
}

/// `session.reconnect`: restores a participant with server-issued state.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionReconnect {
    /// The realm the client expects; a mismatch is an isolation error.
    pub realm: Realm,
    /// The credential issued in `session.created` or `session.joined`.
    #[serde(with = "wire::reconnect_credential")]
    pub reconnect_credential: ReconnectCredential,
}

/// `session.join_approve` and `session.join_reject`: the host's decision on
/// one pending join request.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct JoinDecision {
    /// The pending join request being decided.
    pub join_request_id: JoinRequestId,
}

/// `session.leave`: the sender leaves the session.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionLeave {}

/// `session.close`: the host ends the session for everyone.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionClose {}

/// `session.created`: the new session as seen by its host.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionCreated {
    /// The host's participant identifier.
    pub participant_id: ParticipantId,
    /// The session PIN, sent only to the host.
    #[serde(with = "wire::pin")]
    pub pin: Pin,
    /// The host's reconnect credential.
    #[serde(with = "wire::reconnect_credential")]
    pub reconnect_credential: ReconnectCredential,
    /// The canonical session state.
    pub session: SessionSnapshot,
}

/// `session.join_pending`: the join request awaits host approval.
///
/// The envelope carries no session identifier, because the requester is not
/// yet a participant.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionJoinPending {
    /// The server-generated join request identifier.
    pub join_request_id: JoinRequestId,
}

/// `session.joined`: the sender was admitted or restored.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionJoined {
    /// The sender's participant identifier.
    pub participant_id: ParticipantId,
    /// The sender's reconnect credential.
    #[serde(with = "wire::reconnect_credential")]
    pub reconnect_credential: ReconnectCredential,
    /// Whether a reconnection restored an existing participant identifier.
    pub restored: bool,
    /// The canonical session state.
    pub session: SessionSnapshot,
}

/// `session.closed`: the host ended the session.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionClosed {}

/// Session commands. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SessionCommand {
    /// `session.create`
    Create(SessionCreate),
    /// `session.join`
    Join(SessionJoin),
    /// `session.reconnect`
    Reconnect(SessionReconnect),
    /// `session.join_approve`
    ApproveJoin(JoinDecision),
    /// `session.join_reject`
    RejectJoin(JoinDecision),
    /// `session.leave`
    Leave(SessionLeave),
    /// `session.close`
    Close(SessionClose),
}

impl SessionCommand {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Create(_) => EventType::SessionCreate,
            Self::Join(_) => EventType::SessionJoin,
            Self::Reconnect(_) => EventType::SessionReconnect,
            Self::ApproveJoin(_) => EventType::SessionJoinApprove,
            Self::RejectJoin(_) => EventType::SessionJoinReject,
            Self::Leave(_) => EventType::SessionLeave,
            Self::Close(_) => EventType::SessionClose,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::SessionCreate => serde_json::from_value(payload).map(Self::Create),
            EventType::SessionJoin => serde_json::from_value(payload).map(Self::Join),
            EventType::SessionReconnect => serde_json::from_value(payload).map(Self::Reconnect),
            EventType::SessionJoinApprove => serde_json::from_value(payload).map(Self::ApproveJoin),
            EventType::SessionJoinReject => serde_json::from_value(payload).map(Self::RejectJoin),
            EventType::SessionLeave => serde_json::from_value(payload).map(Self::Leave),
            EventType::SessionClose => serde_json::from_value(payload).map(Self::Close),
            _ => return None,
        })
    }
}

/// Session responses and broadcasts. Serializes as the payload object only.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SessionEvent {
    /// `session.created`
    Created(SessionCreated),
    /// `session.join_pending`
    JoinPending(SessionJoinPending),
    /// `session.join_request`
    JoinRequest(PendingJoinSnapshot),
    /// `session.joined`
    Joined(SessionJoined),
    /// `session.snapshot`
    Snapshot(SessionSnapshot),
    /// `session.closed`
    Closed(SessionClosed),
}

impl SessionEvent {
    /// Returns the event type.
    #[must_use]
    pub const fn event_type(&self) -> EventType {
        match self {
            Self::Created(_) => EventType::SessionCreated,
            Self::JoinPending(_) => EventType::SessionJoinPending,
            Self::JoinRequest(_) => EventType::SessionJoinRequest,
            Self::Joined(_) => EventType::SessionJoined,
            Self::Snapshot(_) => EventType::SessionSnapshot,
            Self::Closed(_) => EventType::SessionClosed,
        }
    }

    pub(crate) fn decode(
        event_type: EventType,
        payload: Value,
    ) -> Option<Result<Self, serde_json::Error>> {
        Some(match event_type {
            EventType::SessionCreated => serde_json::from_value(payload).map(Self::Created),
            EventType::SessionJoinPending => serde_json::from_value(payload).map(Self::JoinPending),
            EventType::SessionJoinRequest => serde_json::from_value(payload).map(Self::JoinRequest),
            EventType::SessionJoined => serde_json::from_value(payload).map(Self::Joined),
            EventType::SessionSnapshot => serde_json::from_value(payload).map(Self::Snapshot),
            EventType::SessionClosed => serde_json::from_value(payload).map(Self::Closed),
            _ => return None,
        })
    }
}

impl PartialEq for SessionJoin {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            realm,
            pin,
            display_name,
        } = self;
        let Self {
            realm: other_realm,
            pin: other_pin,
            display_name: other_display_name,
        } = other;
        // Evaluate every field so the PIN comparison is not skipped.
        let pin_equal = pin.ct_eq(other_pin);
        realm == other_realm && display_name == other_display_name && pin_equal
    }
}

impl Eq for SessionJoin {}

impl PartialEq for SessionReconnect {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            realm,
            reconnect_credential,
        } = self;
        let Self {
            realm: other_realm,
            reconnect_credential: other_reconnect_credential,
        } = other;
        let credential_equal = reconnect_credential.ct_eq(other_reconnect_credential);
        realm == other_realm && credential_equal
    }
}

impl Eq for SessionReconnect {}

impl PartialEq for SessionCreated {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            participant_id,
            pin,
            reconnect_credential,
            session,
        } = self;
        let Self {
            participant_id: other_participant_id,
            pin: other_pin,
            reconnect_credential: other_reconnect_credential,
            session: other_session,
        } = other;
        let pin_equal = pin.ct_eq(other_pin);
        let credential_equal = reconnect_credential.ct_eq(other_reconnect_credential);
        participant_id == other_participant_id
            && session == other_session
            && pin_equal
            && credential_equal
    }
}

impl Eq for SessionCreated {}

impl PartialEq for SessionJoined {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            participant_id,
            reconnect_credential,
            restored,
            session,
        } = self;
        let Self {
            participant_id: other_participant_id,
            reconnect_credential: other_reconnect_credential,
            restored: other_restored,
            session: other_session,
        } = other;
        let credential_equal = reconnect_credential.ct_eq(other_reconnect_credential);
        participant_id == other_participant_id
            && restored == other_restored
            && session == other_session
            && credential_equal
    }
}

impl Eq for SessionJoined {}

#[cfg(test)]
mod tests {
    use super::SessionJoin;
    use crate::protocol::identity::RequestedDisplayName;
    use crate::{Pin, Realm, SecretError};

    fn join(pin: &str) -> Result<SessionJoin, SecretError> {
        Ok(SessionJoin {
            realm: Realm::LocalNetwork,
            pin: Pin::new(pin)?,
            display_name: RequestedDisplayName::new("calm-otter-07"),
        })
    }

    #[test]
    fn session_join_equality_depends_on_the_pin() -> Result<(), SecretError> {
        assert_eq!(join("123456")?, join("123456")?);
        assert_ne!(join("123456")?, join("123457")?);
        Ok(())
    }
}
