//! Canonical in-memory session state.

use super::chat::ChatLog;
use super::games::GameInvitation;
use super::plan::CloseReason;
use super::policy::SessionPolicy;
use super::presence::ReconnectCredentials;
use crate::game::GameInstance;
use crate::identity::DisplayName;
use crate::protocol::presence::{
    ConnectionStatus, ParticipantRole, ParticipantSnapshot, PendingJoinSnapshot, PresenceSnapshot,
};
use crate::protocol::session::{SessionCapabilities, SessionEvent, SessionJoined, SessionSnapshot};
use crate::protocol::ServerEvent;
use crate::transfer::TransferState;
use crate::{
    ConnectionId, DomainError, GameId, IdentityError, InvitationId, JoinRequestId, ParticipantId,
    Pin, Realm, ReconnectCredential, RequestId, SessionError, SessionId, Timestamp, TransferId,
};
use std::collections::BTreeMap;
use std::time::Duration;

/// The latest representable timestamp. Deadline arithmetic saturates here.
const LATEST: Timestamp = Timestamp::from_unix_millis(u64::MAX);

/// Returns `start + duration`, saturating at the latest timestamp.
pub(crate) fn deadline(start: Timestamp, duration: Duration) -> Timestamp {
    start.checked_add(duration).unwrap_or(LATEST)
}

/// Whether a session accepts operations.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SessionLifecycle {
    /// The session accepts joins and participant operations.
    Active,
    /// The session has ended and rejects every new operation while the
    /// server runs its cleanup plan.
    Closing(CloseReason),
}

/// How an admitted participant is currently reachable.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum ParticipantConnection {
    /// The participant has a live, server-issued connection.
    Connected {
        /// The server-issued connection identifier.
        connection_id: ConnectionId,
    },
    /// The participant's transport disconnected. It keeps its identifier
    /// and role and can reconnect with its credential before `deadline`.
    GracePeriod {
        /// The end of the connection grace period.
        deadline: Timestamp,
    },
}

impl ParticipantConnection {
    /// Returns the canonical connection status.
    #[must_use]
    pub const fn status(&self) -> ConnectionStatus {
        match self {
            Self::Connected { .. } => ConnectionStatus::Connected,
            Self::GracePeriod { .. } => ConnectionStatus::GracePeriod,
        }
    }

    /// Returns the live connection, if any.
    #[must_use]
    pub const fn connection_id(&self) -> Option<&ConnectionId> {
        match self {
            Self::Connected { connection_id } => Some(connection_id),
            Self::GracePeriod { .. } => None,
        }
    }

    /// Returns the end of the grace period while disconnected.
    #[must_use]
    pub const fn grace_deadline(&self) -> Option<Timestamp> {
        match self {
            Self::Connected { .. } => None,
            Self::GracePeriod { deadline } => Some(*deadline),
        }
    }
}

/// One admitted participant.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Participant {
    pub(crate) id: ParticipantId,
    pub(crate) display_name: DisplayName,
    pub(crate) role: ParticipantRole,
    pub(crate) connection: ParticipantConnection,
    pub(crate) joined_at: Timestamp,
}

impl Participant {
    /// Returns the server-generated participant identifier.
    #[must_use]
    pub const fn id(&self) -> &ParticipantId {
        &self.id
    }

    /// Returns the current public display name.
    #[must_use]
    pub const fn display_name(&self) -> &DisplayName {
        &self.display_name
    }

    /// Returns the server-assigned role.
    #[must_use]
    pub const fn role(&self) -> ParticipantRole {
        self.role
    }

    /// Returns how the participant is currently reachable.
    #[must_use]
    pub const fn connection(&self) -> &ParticipantConnection {
        &self.connection
    }

    /// Returns when the participant was admitted.
    #[must_use]
    pub const fn joined_at(&self) -> Timestamp {
        self.joined_at
    }

    /// Returns the participant's canonical presence projection.
    #[must_use]
    pub fn snapshot(&self) -> ParticipantSnapshot {
        ParticipantSnapshot {
            participant_id: self.id.clone(),
            display_name: self.display_name.clone(),
            role: self.role,
            connection: self.connection.status(),
        }
    }
}

/// One join request awaiting the host's decision.
///
/// The requester is not a participant: it receives no session history or
/// broadcasts, only the outcome of its own request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingJoin {
    pub(crate) id: JoinRequestId,
    pub(crate) display_name: DisplayName,
    pub(crate) connection_id: ConnectionId,
    pub(crate) request_id: RequestId,
    pub(crate) requested_at: Timestamp,
    pub(crate) expires_at: Timestamp,
}

impl PendingJoin {
    /// Returns the server-generated join request identifier.
    #[must_use]
    pub const fn id(&self) -> &JoinRequestId {
        &self.id
    }

    /// Returns the requester's validated display name.
    #[must_use]
    pub const fn display_name(&self) -> &DisplayName {
        &self.display_name
    }

    /// Returns the requester's server-issued connection.
    #[must_use]
    pub const fn connection_id(&self) -> &ConnectionId {
        &self.connection_id
    }

    /// Returns the `request_id` of the requester's `session.join`, which
    /// correlates the eventual outcome.
    #[must_use]
    pub const fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    /// Returns when the request was made.
    #[must_use]
    pub const fn requested_at(&self) -> Timestamp {
        self.requested_at
    }

    /// Returns when the request lapses without a host decision.
    #[must_use]
    pub const fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// Returns the host-only projection of this request.
    #[must_use]
    pub fn snapshot(&self) -> PendingJoinSnapshot {
        PendingJoinSnapshot {
            join_request_id: self.id.clone(),
            display_name: self.display_name.clone(),
        }
    }
}

/// The canonical in-memory state of one session.
///
/// Every field, including game invitations and games, lives only in memory
/// for the life of the session. Formatting with `Debug` redacts the PIN and
/// reconnect credentials and prints chat message lengths instead of message
/// text.
#[derive(Clone, Debug)]
pub struct Session {
    pub(crate) id: SessionId,
    pub(crate) realm: Realm,
    pub(crate) capabilities: SessionCapabilities,
    pub(crate) pin: Pin,
    pub(crate) host_id: ParticipantId,
    pub(crate) policy: SessionPolicy,
    pub(crate) lifecycle: SessionLifecycle,
    pub(crate) participants: BTreeMap<ParticipantId, Participant>,
    pub(crate) pending_joins: BTreeMap<JoinRequestId, PendingJoin>,
    pub(crate) reconnect: ReconnectCredentials,
    pub(crate) chat: ChatLog,
    pub(crate) invitations: BTreeMap<InvitationId, GameInvitation>,
    pub(crate) games: BTreeMap<GameId, GameInstance>,
    pub(crate) transfers: BTreeMap<TransferId, TransferState>,
    pub(crate) created_at: Timestamp,
    pub(crate) last_activity_at: Timestamp,
}

impl Session {
    /// Returns the server-generated session identifier.
    #[must_use]
    pub const fn id(&self) -> &SessionId {
        &self.id
    }

    /// Returns the realm this session belongs to.
    #[must_use]
    pub const fn realm(&self) -> Realm {
        self.realm
    }

    /// Returns the optional capabilities enabled for this session.
    #[must_use]
    pub const fn capabilities(&self) -> SessionCapabilities {
        self.capabilities
    }

    /// Returns the host's participant identifier.
    #[must_use]
    pub const fn host_id(&self) -> &ParticipantId {
        &self.host_id
    }

    /// Returns the policy this session enforces.
    #[must_use]
    pub const fn policy(&self) -> &SessionPolicy {
        &self.policy
    }

    /// Returns the lifecycle state.
    #[must_use]
    pub const fn lifecycle(&self) -> SessionLifecycle {
        self.lifecycle
    }

    /// Returns whether the session accepts operations.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        matches!(self.lifecycle, SessionLifecycle::Active)
    }

    /// Returns whether `pin` matches this session's PIN, comparing in
    /// constant time.
    #[must_use]
    pub fn matches_pin(&self, pin: &Pin) -> bool {
        self.pin.ct_eq(pin)
    }

    /// Returns the session PIN, which never changes.
    ///
    /// The concurrent registry keeps a copy beside the session so it can
    /// find a session by PIN, and keep PINs unique, without locking every
    /// session. Compare it only with [`Pin::ct_eq`]. Never log it or send it
    /// anywhere except the host's `session.created`.
    #[must_use]
    pub const fn pin(&self) -> &Pin {
        &self.pin
    }

    /// Returns one admitted participant.
    #[must_use]
    pub fn participant(&self, participant_id: &ParticipantId) -> Option<&Participant> {
        self.participants.get(participant_id)
    }

    /// Returns the admitted participants ordered by admission time, then by
    /// identifier.
    #[must_use]
    pub fn participants(&self) -> Vec<&Participant> {
        let mut participants: Vec<&Participant> = self.participants.values().collect();
        participants
            .sort_by(|left, right| (left.joined_at, &left.id).cmp(&(right.joined_at, &right.id)));
        participants
    }

    /// Returns one join request awaiting the host.
    #[must_use]
    pub fn pending_join(&self, join_request_id: &JoinRequestId) -> Option<&PendingJoin> {
        self.pending_joins.get(join_request_id)
    }

    /// Returns the join requests ordered by request time, then by identifier.
    #[must_use]
    pub fn pending_joins(&self) -> Vec<&PendingJoin> {
        let mut pending: Vec<&PendingJoin> = self.pending_joins.values().collect();
        pending.sort_by(|left, right| {
            (left.requested_at, &left.id).cmp(&(right.requested_at, &right.id))
        });
        pending
    }

    /// Returns when the session was created.
    #[must_use]
    pub const fn created_at(&self) -> Timestamp {
        self.created_at
    }

    /// Returns the latest recorded participant activity.
    #[must_use]
    pub const fn last_activity_at(&self) -> Timestamp {
        self.last_activity_at
    }

    /// Returns the session expiration: the earlier of the lifetime deadline
    /// and the inactivity deadline.
    #[must_use]
    pub fn expires_at(&self) -> Timestamp {
        let lifetime_end = deadline(self.created_at, self.policy.session_lifetime());
        let idle_end = deadline(self.last_activity_at, self.policy.inactivity_timeout());
        lifetime_end.min(idle_end)
    }

    /// Records participant activity at `now`, extending the inactivity
    /// deadline but never the lifetime deadline. Earlier times are ignored.
    pub fn record_activity(&mut self, now: Timestamp) {
        self.last_activity_at = self.last_activity_at.max(now);
    }

    /// Returns the canonical presence state as `viewer` may see it.
    ///
    /// Pending join requests are included only for the host.
    #[must_use]
    pub fn presence_for(&self, viewer: &ParticipantId) -> PresenceSnapshot {
        let pending_joins = if *viewer == self.host_id {
            self.pending_joins()
                .into_iter()
                .map(PendingJoin::snapshot)
                .collect()
        } else {
            Vec::new()
        };
        PresenceSnapshot {
            participants: self
                .participants()
                .into_iter()
                .map(Participant::snapshot)
                .collect(),
            pending_joins,
        }
    }

    /// Returns the canonical session state as `viewer` may see it.
    #[must_use]
    pub fn snapshot_for(&self, viewer: &ParticipantId) -> SessionSnapshot {
        SessionSnapshot {
            realm: self.realm,
            capabilities: self.capabilities,
            presence: self.presence_for(viewer),
        }
    }

    /// Builds the `session.joined` response for an admitted participant.
    ///
    /// Pass the credential from [`Session::issue_reconnect_credential`] and
    /// correlate the response with the participant's `session.join`.
    /// [`Session::reconnect`] builds its own response.
    pub fn joined_event(
        &self,
        participant_id: &ParticipantId,
        reconnect_credential: ReconnectCredential,
        restored: bool,
    ) -> Result<ServerEvent, DomainError> {
        self.ensure_active()?;
        self.ensure_participant(participant_id)?;
        Ok(ServerEvent::Session(SessionEvent::Joined(SessionJoined {
            participant_id: participant_id.clone(),
            reconnect_credential,
            restored,
            session: self.snapshot_for(participant_id),
        })))
    }

    /// Fails with `SESSION_CLOSED` once the session is closing.
    pub(crate) fn ensure_active(&self) -> Result<(), DomainError> {
        if self.is_active() {
            Ok(())
        } else {
            Err(SessionError::Closed.into())
        }
    }

    /// Fails with `INVALID_RECONNECT_STATE` unless `actor` is admitted.
    pub(crate) fn ensure_participant(
        &self,
        actor: &ParticipantId,
    ) -> Result<&Participant, DomainError> {
        self.participants
            .get(actor)
            .ok_or_else(|| IdentityError::InvalidReconnectState.into())
    }

    /// Fails unless `actor` is the admitted host.
    pub(crate) fn ensure_host(&self, actor: &ParticipantId) -> Result<(), DomainError> {
        let participant = self.ensure_participant(actor)?;
        if *actor == self.host_id && participant.role == ParticipantRole::Host {
            Ok(())
        } else {
            Err(SessionError::HostRequired.into())
        }
    }
}

impl PartialEq for Session {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            id,
            realm,
            capabilities,
            pin,
            host_id,
            policy,
            lifecycle,
            participants,
            pending_joins,
            reconnect,
            chat,
            invitations,
            games,
            transfers,
            created_at,
            last_activity_at,
        } = self;
        // Evaluate the PIN comparison unconditionally.
        let pin_equal = pin.ct_eq(&other.pin);
        pin_equal
            && *id == other.id
            && *realm == other.realm
            && *capabilities == other.capabilities
            && *host_id == other.host_id
            && *policy == other.policy
            && *lifecycle == other.lifecycle
            && *participants == other.participants
            && *pending_joins == other.pending_joins
            && *reconnect == other.reconnect
            && *chat == other.chat
            && *invitations == other.invitations
            && *games == other.games
            && *transfers == other.transfers
            && *created_at == other.created_at
            && *last_activity_at == other.last_activity_at
    }
}

impl Eq for Session {}
