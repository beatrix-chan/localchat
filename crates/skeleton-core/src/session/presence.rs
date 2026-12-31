//! Canonical presence: connection grace periods and reconnection.
//!
//! An admitted participant is either connected or in a grace period after
//! its transport disconnected. While a session is active, Core holds one
//! opaque [`ReconnectCredential`] per admitted participant, bound to the
//! session's realm, the session, and the participant. The credential is the
//! only way to reclaim an identity: a participant identifier supplied without
//! it is never trusted.
//!
//! - Before the grace deadline, the credential restores the existing
//!   participant identifier and the credential is rotated.
//! - At or after the deadline, the member is removed. Its credential stays
//!   redeemable for a configured window and then yields a new participant
//!   identifier, optionally keeping the prior role and display name.
//! - A host whose grace period ends ends the session, as when the host
//!   leaves, because nobody else can approve joins or end the session.
//!
//! Leaving revokes the member's credential, and ending a session revokes
//! every credential the session issued.

use super::admission::{fresh_identifier, CreatedSession};
use super::lifecycle::{Departure, ParticipantDeparture};
use super::plan::{participant_left, CleanupAction, CloseReason, Delivery, Recipient};
use super::policy::{checked_duration, SessionPolicyError};
use super::state::{deadline, Participant, ParticipantConnection, Session};
use crate::identity::{generate_display_name, DisplayName};
use crate::protocol::presence::{ParticipantRole, PresenceEvent};
use crate::protocol::session::{SessionEvent, SessionJoined, SessionReconnect};
use crate::protocol::ServerEvent;
use crate::{
    ConnectionId, DomainError, IdentityError, IsolationError, JoinRequestId, ParticipantId,
    RandomError, RandomSource, Realm, ReconnectCredential, SessionError, SessionId, Timestamp,
};
use std::collections::BTreeMap;
use std::time::Duration;

/// Random bytes in one reconnect credential.
const CREDENTIAL_RANDOM_BYTES: usize = 32;
const HEX: &[u8; 16] = b"0123456789abcdef";

/// Raw settings for a [`ReconnectPolicy`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReconnectLimits {
    /// The connection grace period: how long a disconnected participant can
    /// reconnect and keep its participant identifier.
    pub grace_period: Duration,
    /// How long after the grace deadline a credential can still obtain a new
    /// participant identifier.
    pub lapsed_identity_lifetime: Duration,
    /// Whether a new participant identifier issued after the grace period
    /// keeps the prior role and display name. When disabled, the new
    /// identity is a member with a freshly generated display name.
    pub restore_role_and_name: bool,
}

/// Validated reconnection settings.
///
/// Both durations are at least one millisecond and fit in a `u64` count of
/// milliseconds.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ReconnectPolicy {
    grace_period: Duration,
    lapsed_identity_lifetime: Duration,
    restore_role_and_name: bool,
}

impl ReconnectPolicy {
    /// Validates `limits`, naming the first field that is out of range.
    pub fn new(limits: ReconnectLimits) -> Result<Self, SessionPolicyError> {
        Ok(Self {
            grace_period: checked_duration(limits.grace_period, "grace_period")?,
            lapsed_identity_lifetime: checked_duration(
                limits.lapsed_identity_lifetime,
                "lapsed_identity_lifetime",
            )?,
            restore_role_and_name: limits.restore_role_and_name,
        })
    }

    /// Returns the connection grace period.
    #[must_use]
    pub const fn grace_period(&self) -> Duration {
        self.grace_period
    }

    /// Returns how long after the grace deadline a credential can still
    /// obtain a new participant identifier.
    #[must_use]
    pub const fn lapsed_identity_lifetime(&self) -> Duration {
        self.lapsed_identity_lifetime
    }

    /// Returns whether a new identity keeps the prior role and display name.
    #[must_use]
    pub const fn restores_role_and_name(&self) -> bool {
        self.restore_role_and_name
    }
}

/// A reconnect credential and the realm, session, and participant it is
/// bound to.
///
/// Formatting with `Debug` redacts the credential. Equality compares the
/// credential in constant time.
#[derive(Clone, Debug)]
pub(crate) struct ReconnectGrant {
    credential: ReconnectCredential,
    realm: Realm,
    session_id: SessionId,
    participant_id: ParticipantId,
}

impl ReconnectGrant {
    /// Returns whether this grant is bound to the given realm, session, and
    /// participant.
    fn binds(&self, realm: Realm, session_id: &SessionId, participant_id: &ParticipantId) -> bool {
        self.realm == realm
            && self.session_id == *session_id
            && self.participant_id == *participant_id
    }
}

impl PartialEq for ReconnectGrant {
    fn eq(&self, other: &Self) -> bool {
        // Evaluate the credential comparison unconditionally.
        let credential_equal = self.credential.ct_eq(&other.credential);
        credential_equal
            && self.realm == other.realm
            && self.session_id == other.session_id
            && self.participant_id == other.participant_id
    }
}

impl Eq for ReconnectGrant {}

/// What a removed member's credential can still redeem.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LapsedIdentity {
    grant: ReconnectGrant,
    display_name: DisplayName,
    role: ParticipantRole,
    lapsed_at: Timestamp,
    expires_at: Timestamp,
}

/// Where a presented credential matched.
enum CredentialMatch {
    /// The credential of an admitted participant.
    Admitted(ParticipantId),
    /// The credential of a member whose grace period ended, keyed by its
    /// former participant identifier.
    Lapsed(ParticipantId),
}

/// Every reconnect credential one session has issued and not revoked.
///
/// Credentials are held in memory, redacted from formatting, and compared in
/// constant time. Storing a one-way digest instead would need a hash
/// dependency that the core crate does not have.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ReconnectCredentials {
    admitted: BTreeMap<ParticipantId, ReconnectGrant>,
    lapsed: BTreeMap<ParticipantId, LapsedIdentity>,
}

impl ReconnectCredentials {
    /// Returns whether no credential is held.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.admitted.is_empty() && self.lapsed.is_empty()
    }

    /// Returns the number of lapsed identities held.
    #[cfg(test)]
    pub(crate) fn lapsed_count(&self) -> usize {
        self.lapsed.len()
    }

    /// Revokes the credential of one admitted participant.
    pub(crate) fn revoke(&mut self, participant_id: &ParticipantId) {
        self.admitted.remove(participant_id);
    }

    /// Revokes every credential.
    pub(crate) fn clear(&mut self) {
        self.admitted.clear();
        self.lapsed.clear();
    }

    /// Returns whether any held credential equals `credential`.
    fn contains(&self, credential: &ReconnectCredential) -> bool {
        let mut found = false;
        for grant in self.grants() {
            found |= grant.credential.ct_eq(credential);
        }
        found
    }

    fn grants(&self) -> impl Iterator<Item = &ReconnectGrant> {
        self.admitted
            .values()
            .chain(self.lapsed.values().map(|lapsed| &lapsed.grant))
    }

    /// Finds the grant for `presented` that is bound to this realm and
    /// session. Every held credential is compared, so the time taken does not
    /// depend on which one matched.
    fn find(
        &self,
        presented: &ReconnectCredential,
        realm: Realm,
        session_id: &SessionId,
    ) -> Option<CredentialMatch> {
        let mut found = None;
        for (participant_id, grant) in &self.admitted {
            let matched = grant.credential.ct_eq(presented);
            if matched && found.is_none() && grant.binds(realm, session_id, participant_id) {
                found = Some(CredentialMatch::Admitted(participant_id.clone()));
            }
        }
        for (former_id, lapsed) in &self.lapsed {
            let matched = lapsed.grant.credential.ct_eq(presented);
            if matched && found.is_none() && lapsed.grant.binds(realm, session_id, former_id) {
                found = Some(CredentialMatch::Lapsed(former_id.clone()));
            }
        }
        found
    }

    /// Drops the oldest lapsed identities until at most `capacity` remain.
    fn bound_lapsed(&mut self, capacity: usize) {
        while self.lapsed.len() > capacity {
            let oldest = self
                .lapsed
                .iter()
                .min_by(|(left_id, left), (right_id, right)| {
                    (left.lapsed_at, *left_id).cmp(&(right.lapsed_at, *right_id))
                })
                .map(|(former_id, _)| former_id.clone());
            match oldest {
                Some(former_id) => {
                    self.lapsed.remove(&former_id);
                }
                None => break,
            }
        }
    }
}

/// The result of a transport disconnect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Disconnection {
    /// An admitted participant entered its grace period.
    GracePeriod {
        /// The disconnected participant.
        participant_id: ParticipantId,
        /// The end of the grace period. A reconnection before this instant
        /// restores the participant identifier.
        deadline: Timestamp,
        /// `presence.update` to the connected participants.
        deliveries: Vec<Delivery>,
    },
    /// A join requester disconnected before the host decided, so its
    /// request was withdrawn.
    JoinWithdrawn {
        /// The withdrawn join request.
        join_request_id: JoinRequestId,
        /// `presence.update` to the host.
        deliveries: Vec<Delivery>,
    },
}

/// An accepted `session.reconnect`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reconnection {
    /// The participant identifier now bound to the reconnecting connection.
    pub participant_id: ParticipantId,
    /// Whether the existing participant identifier was restored. `false`
    /// means a new identifier was issued because the grace period ended.
    pub restored: bool,
    /// `session.joined` for the reconnecting connection, carrying a freshly
    /// issued credential. The command dispatcher correlates it with the
    /// `session.reconnect`.
    pub joined: ServerEvent,
    /// `chat.history` with the retained messages, for the reconnecting
    /// connection right after `joined`.
    pub history: ServerEvent,
    /// Ordered follow-up: the former identity's revocation and
    /// `participant.left` when its grace period ended at this reconnection,
    /// then broadcasts to the other participants.
    pub steps: Vec<CleanupAction>,
}

/// The former identity a reconnection replaces with a new one.
enum Former {
    /// A member still recorded in a grace period whose deadline has passed.
    GraceEnded(ParticipantId),
    /// A member already removed when its grace period ended.
    Lapsed(ParticipantId),
}

impl CreatedSession {
    /// Issues the host's reconnect credential for `session.created`.
    ///
    /// Call before [`CreatedSession::created_event`]. The plaintext is
    /// returned once and should be sent only to the host.
    pub fn issue_host_credential(
        &mut self,
        random: &mut dyn RandomSource,
    ) -> Result<ReconnectCredential, DomainError> {
        let host_id = self.session.host_id.clone();
        self.session.issue_reconnect_credential(&host_id, random)
    }
}

impl Session {
    /// Issues a fresh reconnect credential for a connected participant and
    /// revokes any earlier one.
    ///
    /// The credential is opaque random text from `random`, which must be
    /// cryptographically secure in production. It is bound to this
    /// session's realm, this session, and `participant_id`. Send the
    /// returned plaintext only to that participant, in `session.created` or
    /// `session.joined`.
    ///
    /// Fails with `SESSION_CLOSED` once closing and with
    /// `INVALID_RECONNECT_STATE` unless the participant is admitted and
    /// connected.
    pub fn issue_reconnect_credential(
        &mut self,
        participant_id: &ParticipantId,
        random: &mut dyn RandomSource,
    ) -> Result<ReconnectCredential, DomainError> {
        self.ensure_active()?;
        let participant = self.ensure_participant(participant_id)?;
        if participant.connection.connection_id().is_none() {
            return Err(invalid_reconnect_state());
        }
        let credential = self.fresh_credential(random)?;
        self.grant(participant_id, credential.clone());
        Ok(credential)
    }

    /// Accepts a claimed participant identifier only when it is admitted
    /// and bound to the server-issued connection `connection_id`.
    ///
    /// Fails with `SESSION_CLOSED` once closing and with
    /// `INVALID_RECONNECT_STATE` for any other claim.
    pub fn verify_identity(
        &self,
        connection_id: &ConnectionId,
        claimed: &ParticipantId,
    ) -> Result<&Participant, DomainError> {
        self.ensure_active()?;
        let participant = self.ensure_participant(claimed)?;
        if participant.connection.connection_id() == Some(connection_id) {
            Ok(participant)
        } else {
            Err(invalid_reconnect_state())
        }
    }

    /// Returns the admitted participant that `presented` proves, without
    /// rotating the credential or changing anything. For requests outside
    /// the participant's connection, such as HTTP downloads.
    ///
    /// Returns `None` once closing and for an unknown, revoked, rotated, or
    /// lapsed credential.
    #[must_use]
    pub fn participant_for_credential(
        &self,
        presented: &ReconnectCredential,
    ) -> Option<ParticipantId> {
        if !self.is_active() {
            return None;
        }
        match self.reconnect.find(presented, self.realm, &self.id) {
            Some(CredentialMatch::Admitted(participant_id)) => Some(participant_id),
            Some(CredentialMatch::Lapsed(_)) | None => None,
        }
    }

    /// Records that the transport of `connection_id` closed.
    ///
    /// An admitted participant on that connection enters its grace period,
    /// keeps its identifier, role, and credential, and the connected
    /// participants receive `presence.update`. A join requester on that
    /// connection has its request withdrawn. Returns `None` when the
    /// connection belongs to neither or the session is closing.
    ///
    /// A disconnect is not participant activity.
    pub fn disconnect(
        &mut self,
        connection_id: &ConnectionId,
        policy: &ReconnectPolicy,
        now: Timestamp,
    ) -> Option<Disconnection> {
        if !self.is_active() {
            return None;
        }
        if let Some(participant) = self
            .participants
            .values_mut()
            .find(|participant| participant.connection.connection_id() == Some(connection_id))
        {
            let grace_deadline = deadline(now, policy.grace_period());
            participant.connection = ParticipantConnection::GracePeriod {
                deadline: grace_deadline,
            };
            let participant_id = participant.id.clone();
            return Some(Disconnection::GracePeriod {
                participant_id,
                deadline: grace_deadline,
                deliveries: self.presence_broadcast(),
            });
        }
        let join_request_id = self
            .pending_joins
            .values()
            .find(|pending| pending.connection_id == *connection_id)
            .map(|pending| pending.id.clone())?;
        self.pending_joins.remove(&join_request_id);
        Some(Disconnection::JoinWithdrawn {
            join_request_id,
            deliveries: self.host_presence_delivery().into_iter().collect(),
        })
    }

    /// Ends every grace period whose deadline has passed at `now` and drops
    /// lapsed identities whose redemption window has closed.
    ///
    /// Each lapsed member is removed with `participant.left`, its game
    /// invitations are withdrawn with `game.invite_expired` to each other
    /// party, its active games are abandoned with `game.finished` to the
    /// other player, and its credential stays redeemable for a new identity
    /// until [`ReconnectPolicy::lapsed_identity_lifetime`] after its grace
    /// deadline. At most the session's participant capacity of lapsed
    /// identities is kept; the oldest are dropped first.
    ///
    /// When the host's grace period has ended, the session ends with
    /// [`CloseReason::HostLeft`] and the only result is that close plan. A
    /// closing session returns nothing.
    pub fn expire_grace_periods(
        &mut self,
        policy: &ReconnectPolicy,
        now: Timestamp,
    ) -> Vec<Departure> {
        if !self.is_active() {
            return Vec::new();
        }
        self.reconnect
            .lapsed
            .retain(|_, lapsed| lapsed.expires_at > now);
        let host_lapsed = self
            .participants
            .get(&self.host_id)
            .and_then(|host| host.connection.grace_deadline())
            .is_some_and(|grace_deadline| grace_deadline <= now);
        if host_lapsed {
            return vec![Departure::SessionClosed(self.end(CloseReason::HostLeft))];
        }

        let mut due: Vec<(Timestamp, ParticipantId)> = self
            .participants
            .values()
            .filter_map(|participant| {
                participant
                    .connection
                    .grace_deadline()
                    .filter(|grace_deadline| *grace_deadline <= now)
                    .map(|grace_deadline| (grace_deadline, participant.id.clone()))
            })
            .collect();
        due.sort();
        due.into_iter()
            .filter_map(|(grace_deadline, participant_id)| {
                self.lapse(&participant_id, grace_deadline, policy, now)
            })
            .map(Departure::Left)
            .collect()
    }

    /// Binds `connection_id` to the identity that `command`'s credential
    /// proves.
    ///
    /// - Before the grace deadline, restores the existing participant
    ///   identifier and broadcasts `presence.update`.
    /// - At or after a member's grace deadline, and within the lapsed
    ///   identity window, issues a new participant identifier and broadcasts
    ///   `participant.joined`. The prior role and display name carry over
    ///   only when [`ReconnectPolicy::restores_role_and_name`] is set;
    ///   otherwise the new identity is a member with a generated name.
    ///   Authorization always uses the new identifier.
    ///
    /// Every success rotates the credential, so the presented one stops
    /// working. Fails with `REALM_MISMATCH` when the command targets the
    /// other realm, with `SESSION_CLOSED` once closing, with
    /// `SESSION_FULL` when a new identity would exceed capacity, and with
    /// `INVALID_RECONNECT_STATE` when the credential is unknown, revoked,
    /// past its window, bound elsewhere, or belongs to a participant who is
    /// still connected, when the host's grace period has ended, or when
    /// `connection_id` is already bound in this session. Every failure leaves
    /// the session unchanged.
    pub fn reconnect(
        &mut self,
        command: &SessionReconnect,
        connection_id: ConnectionId,
        policy: &ReconnectPolicy,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<Reconnection, DomainError> {
        if command.realm != self.realm {
            return Err(IsolationError::RealmMismatch.into());
        }
        self.ensure_active()?;
        if self.is_connection_bound(&connection_id) {
            return Err(invalid_reconnect_state());
        }
        let found = self
            .reconnect
            .find(&command.reconnect_credential, self.realm, &self.id);
        match found {
            Some(CredentialMatch::Admitted(participant_id)) => {
                let grace_deadline = self
                    .participants
                    .get(&participant_id)
                    .and_then(|participant| participant.connection.grace_deadline())
                    .ok_or_else(invalid_reconnect_state)?;
                if now < grace_deadline {
                    self.restore(participant_id, connection_id, random, now)
                } else if participant_id == self.host_id
                    || now >= deadline(grace_deadline, policy.lapsed_identity_lifetime())
                {
                    // The window closes on time even before the sweep runs.
                    Err(invalid_reconnect_state())
                } else {
                    self.replace_identity(
                        Former::GraceEnded(participant_id),
                        connection_id,
                        policy,
                        random,
                        now,
                    )
                }
            }
            Some(CredentialMatch::Lapsed(former_id)) => self.replace_identity(
                Former::Lapsed(former_id),
                connection_id,
                policy,
                random,
                now,
            ),
            None => Err(invalid_reconnect_state()),
        }
    }

    /// Reconnects a participant in its grace period under its existing
    /// identifier.
    fn restore(
        &mut self,
        participant_id: ParticipantId,
        connection_id: ConnectionId,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<Reconnection, DomainError> {
        let credential = self.fresh_credential(random)?;
        let participant = self
            .participants
            .get_mut(&participant_id)
            .ok_or_else(invalid_reconnect_state)?;
        participant.connection = ParticipantConnection::Connected { connection_id };
        self.grant(&participant_id, credential.clone());
        self.record_activity(now);
        Ok(Reconnection {
            joined: self.joined_response(&participant_id, credential, true),
            history: self.chat_history_response(),
            steps: self
                .presence_broadcast()
                .into_iter()
                .map(CleanupAction::notify)
                .collect(),
            participant_id,
            restored: true,
        })
    }

    /// Admits a reconnecting member under a new identifier after its grace
    /// period ended. Everything fallible runs before any state changes.
    fn replace_identity(
        &mut self,
        former: Former,
        connection_id: ConnectionId,
        policy: &ReconnectPolicy,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<Reconnection, DomainError> {
        let (prior_role, prior_name) = match &former {
            Former::GraceEnded(participant_id) => self
                .participants
                .get(participant_id)
                .map(|participant| (participant.role, participant.display_name.clone())),
            Former::Lapsed(former_id) => self
                .reconnect
                .lapsed
                .get(former_id)
                .filter(|lapsed| lapsed.expires_at > now)
                .map(|lapsed| (lapsed.role, lapsed.display_name.clone())),
        }
        .ok_or_else(invalid_reconnect_state)?;
        // A member still in its grace period frees its own slot.
        if matches!(former, Former::Lapsed(_))
            && self.participants.len() >= self.policy.participant_capacity().get()
        {
            return Err(SessionError::Full.into());
        }
        let (role, display_name) = if policy.restores_role_and_name() {
            (prior_role, prior_name)
        } else {
            (ParticipantRole::Member, generate_display_name(random)?)
        };
        let participant_id = fresh_identifier(random, ParticipantId::generate, |id| {
            self.participants.contains_key(id) || self.reconnect.lapsed.contains_key(id)
        })?;
        let credential = self.fresh_credential(random)?;

        let mut steps = Vec::new();
        match former {
            Former::GraceEnded(former_id) => {
                self.participants.remove(&former_id);
                self.reconnect.revoke(&former_id);
                steps.extend(departure_steps(&former_id));
                steps.extend(
                    self.release_games(&former_id, now)
                        .into_iter()
                        .map(CleanupAction::notify),
                );
                steps.extend(self.release_transfers(&former_id, now));
            }
            Former::Lapsed(former_id) => {
                self.reconnect.lapsed.remove(&former_id);
            }
        }
        let participant = Participant {
            id: participant_id.clone(),
            display_name,
            role,
            connection: ParticipantConnection::Connected { connection_id },
            joined_at: now,
        };
        let joined_broadcast =
            ServerEvent::Presence(PresenceEvent::ParticipantJoined(participant.snapshot()));
        self.participants
            .insert(participant_id.clone(), participant);
        self.grant(&participant_id, credential.clone());
        self.record_activity(now);
        steps.push(CleanupAction::notify(Delivery::broadcast(
            Recipient::ParticipantsExcept(participant_id.clone()),
            joined_broadcast,
        )));
        Ok(Reconnection {
            joined: self.joined_response(&participant_id, credential, false),
            history: self.chat_history_response(),
            steps,
            participant_id,
            restored: false,
        })
    }

    /// Removes a member whose grace period ended, as noticed at `now`, and
    /// keeps its credential redeemable for a new identity. Hosts never lapse
    /// this way; their grace expiry ends the session.
    fn lapse(
        &mut self,
        participant_id: &ParticipantId,
        grace_deadline: Timestamp,
        policy: &ReconnectPolicy,
        now: Timestamp,
    ) -> Option<ParticipantDeparture> {
        if *participant_id == self.host_id {
            return None;
        }
        let participant = self.participants.remove(participant_id)?;
        if let Some(grant) = self.reconnect.admitted.remove(participant_id) {
            self.reconnect.lapsed.insert(
                participant_id.clone(),
                LapsedIdentity {
                    grant,
                    display_name: participant.display_name,
                    role: participant.role,
                    lapsed_at: grace_deadline,
                    expires_at: deadline(grace_deadline, policy.lapsed_identity_lifetime()),
                },
            );
            self.reconnect
                .bound_lapsed(self.policy.participant_capacity().get());
        }
        let mut steps = departure_steps(participant_id);
        steps.extend(
            self.release_games(participant_id, now)
                .into_iter()
                .map(CleanupAction::notify),
        );
        steps.extend(self.release_transfers(participant_id, now));
        Some(ParticipantDeparture {
            participant_id: participant.id,
            steps,
        })
    }

    /// Stores `credential` as the only grant for `participant_id`.
    fn grant(&mut self, participant_id: &ParticipantId, credential: ReconnectCredential) {
        let grant = ReconnectGrant {
            credential,
            realm: self.realm,
            session_id: self.id.clone(),
            participant_id: participant_id.clone(),
        };
        self.reconnect
            .admitted
            .insert(participant_id.clone(), grant);
    }

    /// Draws a credential that no grant in this session holds.
    fn fresh_credential(
        &self,
        random: &mut dyn RandomSource,
    ) -> Result<ReconnectCredential, DomainError> {
        fresh_identifier(random, generate_credential, |credential| {
            self.reconnect.contains(credential)
        })
    }

    /// Returns whether `connection_id` already carries an admitted
    /// participant or a join request.
    fn is_connection_bound(&self, connection_id: &ConnectionId) -> bool {
        self.participants
            .values()
            .any(|participant| participant.connection.connection_id() == Some(connection_id))
            || self
                .pending_joins
                .values()
                .any(|pending| pending.connection_id == *connection_id)
    }

    /// Builds `session.joined` for a participant this transition admitted or
    /// restored.
    fn joined_response(
        &self,
        participant_id: &ParticipantId,
        reconnect_credential: ReconnectCredential,
        restored: bool,
    ) -> ServerEvent {
        ServerEvent::Session(SessionEvent::Joined(SessionJoined {
            participant_id: participant_id.clone(),
            reconnect_credential,
            restored,
            session: self.snapshot_for(participant_id),
        }))
    }

    /// Returns `presence.update` for every connected participant: the host's
    /// copy lists pending joins and the members' copy does not.
    fn presence_broadcast(&self) -> Vec<Delivery> {
        let mut deliveries: Vec<Delivery> = self.host_presence_delivery().into_iter().collect();
        if let Some(member) = self.participants.values().find(|participant| {
            participant.id != self.host_id && participant.connection.connection_id().is_some()
        }) {
            deliveries.push(Delivery::broadcast(
                Recipient::ParticipantsExcept(self.host_id.clone()),
                ServerEvent::Presence(PresenceEvent::Update(self.presence_for(&member.id))),
            ));
        }
        deliveries
    }

    /// Returns the host's `presence.update` while the host is connected.
    fn host_presence_delivery(&self) -> Option<Delivery> {
        self.participants
            .get(&self.host_id)
            .filter(|host| host.connection.connection_id().is_some())
            .map(|_| {
                Delivery::broadcast(
                    Recipient::Participant(self.host_id.clone()),
                    ServerEvent::Presence(PresenceEvent::Update(self.presence_for(&self.host_id))),
                )
            })
    }
}

/// Revocation and `participant.left` for a member removed from presence.
fn departure_steps(participant_id: &ParticipantId) -> Vec<CleanupAction> {
    vec![
        CleanupAction::RevokeParticipant {
            participant_id: participant_id.clone(),
        },
        CleanupAction::notify(Delivery::broadcast(
            Recipient::Participants,
            participant_left(participant_id),
        )),
    ]
}

/// Generates an opaque credential: 256 random bits as lowercase hex.
fn generate_credential(random: &mut dyn RandomSource) -> Result<ReconnectCredential, RandomError> {
    let mut bytes = [0_u8; CREDENTIAL_RANDOM_BYTES];
    random.fill_bytes(&mut bytes)?;
    let mut encoded = String::with_capacity(CREDENTIAL_RANDOM_BYTES * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    // Sixty-four hex digits always satisfy `ReconnectCredential::new`.
    ReconnectCredential::new(encoded).map_err(|_| RandomError::Unavailable)
}

fn invalid_reconnect_state() -> DomainError {
    IdentityError::InvalidReconnectState.into()
}
