//! Session creation, PIN joins, and host decisions on join requests.

use super::chat::ChatLog;
use super::pin::generate_pin;
use super::plan::{Delivery, Recipient};
use super::policy::SessionPolicy;
use super::presence::ReconnectCredentials;
use super::state::{
    deadline, Participant, ParticipantConnection, PendingJoin, Session, SessionLifecycle,
};
use crate::identity::{DisplayName, NamePolicy};
use crate::protocol::presence::{ParticipantRole, PresenceEvent};
use crate::protocol::session::{
    SessionCapabilities, SessionCreate, SessionCreated, SessionEvent, SessionJoin,
    SessionJoinPending,
};
use crate::protocol::system::SystemEvent;
use crate::protocol::ServerEvent;
use crate::rate_limit::{RateLimiters, RateScope};
use crate::{
    ConnectionId, DomainError, InternalError, IsolationError, JoinRequestId, LimitError,
    LimitedOperation, ParticipantId, Pin, RandomError, RandomSource, Realm, ReconnectCredential,
    RequestId, SessionError, SessionId, Timestamp, UnavailableReason,
};
use std::collections::BTreeMap;
use std::time::Instant;

/// The most candidates drawn when a generated value must be unique.
const MAX_GENERATION_ATTEMPTS: usize = 8;

/// Registry-wide uniqueness checks used while creating a session.
///
/// `session.join` addresses a session by PIN alone, so a PIN must be unique
/// among the active sessions of one registry. The concurrent registry
/// implements this trait.
pub trait SessionDirectory {
    /// Returns whether an active session already uses `session_id`.
    fn is_session_id_in_use(&self, session_id: &SessionId) -> bool;

    /// Returns whether an active session already uses `pin`. Compare with
    /// [`Pin::ct_eq`] or [`Session::matches_pin`].
    fn is_pin_in_use(&self, pin: &Pin) -> bool;
}

/// A validated request to create a session in the server's realm.
///
/// Build it with [`prepare_create`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateSession {
    realm: Realm,
    capabilities: SessionCapabilities,
    host_display_name: DisplayName,
    host_connection_id: ConnectionId,
}

impl CreateSession {
    /// Returns the server's realm.
    #[must_use]
    pub const fn realm(&self) -> Realm {
        self.realm
    }

    /// Returns the host's validated display name.
    #[must_use]
    pub const fn host_display_name(&self) -> &DisplayName {
        &self.host_display_name
    }
}

/// Checks a `session.create` command against the server's realm and the
/// configured display-name policy.
///
/// Fails with `REALM_MISMATCH` when the command targets the other realm and
/// with `INVALID_DISPLAY_NAME` when the host's name fails validation.
pub fn prepare_create(
    realm: Realm,
    capabilities: SessionCapabilities,
    command: &SessionCreate,
    host_connection_id: ConnectionId,
    name_policy: &NamePolicy,
) -> Result<CreateSession, DomainError> {
    if command.realm != realm {
        return Err(IsolationError::RealmMismatch.into());
    }
    let host_display_name = command.display_name.validate(name_policy)?;
    Ok(CreateSession {
        realm,
        capabilities,
        host_display_name,
        host_connection_id,
    })
}

/// A newly created session and the PIN its host receives once.
#[derive(Debug)]
pub struct CreatedSession {
    pub(super) session: Session,
    pin: Pin,
}

impl CreatedSession {
    /// Returns the new session.
    #[must_use]
    pub const fn session(&self) -> &Session {
        &self.session
    }

    /// Returns the PIN. Show it only to the host.
    #[must_use]
    pub const fn pin(&self) -> &Pin {
        &self.pin
    }

    /// Builds the host's `session.created` response.
    ///
    /// Pass the credential from [`CreatedSession::issue_host_credential`]
    /// and correlate the response with the host's `session.create`.
    #[must_use]
    pub fn created_event(&self, reconnect_credential: ReconnectCredential) -> ServerEvent {
        let host_id = self.session.host_id();
        ServerEvent::Session(SessionEvent::Created(SessionCreated {
            participant_id: host_id.clone(),
            pin: self.pin.clone(),
            reconnect_credential,
            session: self.session.snapshot_for(host_id),
        }))
    }

    /// Returns the session for insertion into the registry.
    #[must_use]
    pub fn into_session(self) -> Session {
        self.session
    }
}

/// The trusted transport context of a `session.join`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JoinRequester {
    /// The requester's server-issued connection.
    pub connection_id: ConnectionId,
    /// The `request_id` of the requester's `session.join`.
    pub request_id: RequestId,
    /// The trusted scope that pays for PIN attempts and joins, such as the
    /// requester's address or connection. Never the target session.
    pub rate_scope: RateScope,
}

/// A `session.join` that passed every check that is independent of the
/// target session.
///
/// Build it with [`prepare_join`] before looking up a session by PIN, then
/// pass it to [`Session::request_join`]. When no session matches the PIN,
/// answer with [`SessionError::Unavailable`] and
/// [`UnavailableReason::NotFound`].
#[derive(Clone, Debug)]
pub struct JoinAttempt {
    realm: Realm,
    pin: Pin,
    display_name: DisplayName,
    connection_id: ConnectionId,
    request_id: RequestId,
}

impl JoinAttempt {
    /// Returns the submitted PIN for the registry lookup.
    #[must_use]
    pub const fn pin(&self) -> &Pin {
        &self.pin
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

    /// Returns the `request_id` of the requester's `session.join`.
    #[must_use]
    pub const fn request_id(&self) -> &RequestId {
        &self.request_id
    }
}

/// Runs the checks of a `session.join` that must not depend on whether the
/// PIN selects a session, so their outcome discloses nothing about
/// membership.
///
/// In order: the realm must match (`REALM_MISMATCH`); the requester's scope
/// must have both a PIN-attempt and a join budget (`RATE_LIMITED`), and
/// both are spent only when both are available; the display name must pass
/// `name_policy` (`INVALID_DISPLAY_NAME`).
pub fn prepare_join(
    realm: Realm,
    requester: JoinRequester,
    command: &SessionJoin,
    name_policy: &NamePolicy,
    limiters: &mut RateLimiters,
    now: Instant,
) -> Result<JoinAttempt, DomainError> {
    if command.realm != realm {
        return Err(IsolationError::RealmMismatch.into());
    }
    spend_join_budgets(limiters, &requester.rate_scope, now)?;
    let display_name = command.display_name.validate(name_policy)?;
    Ok(JoinAttempt {
        realm,
        pin: command.pin.clone(),
        display_name,
        connection_id: requester.connection_id,
        request_id: requester.request_id,
    })
}

/// Spends one PIN attempt and one join, or neither.
fn spend_join_budgets(
    limiters: &mut RateLimiters,
    scope: &RateScope,
    now: Instant,
) -> Result<(), LimitError> {
    limiters.check(LimitedOperation::PinAttempt, scope, now)?;
    limiters.check(LimitedOperation::Join, scope, now)?;
    limiters.acquire(LimitedOperation::PinAttempt, scope, now)?;
    limiters.acquire(LimitedOperation::Join, scope, now)?;
    Ok(())
}

/// A join request now awaiting the host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JoinRequested {
    /// The new join request.
    pub join_request_id: JoinRequestId,
    /// `session.join_pending` to the requester and `session.join_request` to
    /// the host.
    pub deliveries: Vec<Delivery>,
}

/// A join request the host approved.
///
/// Send the new participant `session.joined`, built with
/// [`Session::joined_event`] once a reconnect credential is issued, on
/// `connection_id` correlated with `request_id`, then `history`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JoinApproved {
    /// The newly admitted participant.
    pub participant_id: ParticipantId,
    /// The new participant's connection.
    pub connection_id: ConnectionId,
    /// The `request_id` of the new participant's `session.join`.
    pub request_id: RequestId,
    /// `chat.history` with the retained messages, for the new participant
    /// right after `session.joined`.
    pub history: ServerEvent,
    /// `participant.joined` to the other participants and `presence.update`
    /// to the host.
    pub deliveries: Vec<Delivery>,
}

/// A join request the host rejected.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JoinRejection {
    /// The removed join request.
    pub join_request_id: JoinRequestId,
    /// `JOIN_REJECTED` to the requester and `presence.update` to the host.
    pub deliveries: Vec<Delivery>,
}

impl Session {
    /// Creates an active session with a fresh identifier, a fresh six-digit
    /// PIN, and a host participant bound to the creator's connection.
    ///
    /// Identifiers and the PIN come from `random`, which must be
    /// cryptographically secure in production. A PIN already in use is
    /// redrawn; if every bounded attempt collides the server is treated as
    /// full (`CAPACITY_EXCEEDED`).
    pub fn create(
        request: CreateSession,
        policy: SessionPolicy,
        directory: &dyn SessionDirectory,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<CreatedSession, DomainError> {
        let id = fresh_identifier(random, SessionId::generate, |id| {
            directory.is_session_id_in_use(id)
        })?;
        let pin = unique_pin(random, directory)?;
        let host_id = ParticipantId::generate(random)?;
        let host = Participant {
            id: host_id.clone(),
            display_name: request.host_display_name,
            role: ParticipantRole::Host,
            connection: ParticipantConnection::Connected {
                connection_id: request.host_connection_id,
            },
            joined_at: now,
        };
        let session = Self {
            id,
            realm: request.realm,
            capabilities: request.capabilities,
            pin: pin.clone(),
            host_id: host_id.clone(),
            policy,
            lifecycle: SessionLifecycle::Active,
            participants: BTreeMap::from([(host_id, host)]),
            pending_joins: BTreeMap::new(),
            reconnect: ReconnectCredentials::default(),
            chat: ChatLog::default(),
            invitations: BTreeMap::new(),
            games: BTreeMap::new(),
            transfers: BTreeMap::new(),
            created_at: now,
            last_activity_at: now,
        };
        Ok(CreatedSession { session, pin })
    }

    /// Records a join request for the host's decision.
    ///
    /// A closing session, an incorrect PIN, and an expired session all fail
    /// with the same `SESSION_UNAVAILABLE` error. A full session fails with
    /// `SESSION_FULL`, and a full queue of join requests fails with
    /// `CAPACITY_EXCEEDED`. An attempt prepared for the other realm fails
    /// with `REALM_MISMATCH`. Every failure leaves the session unchanged.
    ///
    /// A join request is not participant activity, so it never extends the
    /// session's inactivity deadline.
    pub fn request_join(
        &mut self,
        attempt: JoinAttempt,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<JoinRequested, DomainError> {
        if attempt.realm != self.realm {
            return Err(IsolationError::RealmMismatch.into());
        }
        // Compare first so every unavailable outcome does the same work.
        let pin_matches = self.matches_pin(&attempt.pin);
        if !self.is_active() {
            return Err(unavailable(UnavailableReason::Closing));
        }
        if !pin_matches {
            return Err(unavailable(UnavailableReason::IncorrectPin));
        }
        if now >= self.expires_at() {
            return Err(unavailable(UnavailableReason::PinExpired));
        }
        if self.participants.len() >= self.policy.participant_capacity().get() {
            return Err(SessionError::Full.into());
        }
        if self.pending_joins.len() >= self.policy.pending_join_capacity().get() {
            return Err(LimitError::CapacityExceeded { retry_after: None }.into());
        }
        let join_request_id = fresh_identifier(random, JoinRequestId::generate, |id| {
            self.pending_joins.contains_key(id)
        })?;

        let pending = PendingJoin {
            id: join_request_id.clone(),
            display_name: attempt.display_name,
            connection_id: attempt.connection_id,
            request_id: attempt.request_id,
            requested_at: now,
            expires_at: deadline(now, self.policy.join_request_timeout()),
        };
        let deliveries = vec![
            Delivery {
                recipient: Recipient::Connection(pending.connection_id.clone()),
                request_id: Some(pending.request_id.clone()),
                event: ServerEvent::Session(SessionEvent::JoinPending(SessionJoinPending {
                    join_request_id: join_request_id.clone(),
                })),
            },
            Delivery::broadcast(
                Recipient::Participant(self.host_id.clone()),
                ServerEvent::Session(SessionEvent::JoinRequest(pending.snapshot())),
            ),
        ];
        self.pending_joins.insert(join_request_id.clone(), pending);
        Ok(JoinRequested {
            join_request_id,
            deliveries,
        })
    }

    /// Admits the requester of a pending join on the host's approval.
    ///
    /// Fails with `HOST_REQUIRED` unless `actor` is the host, with
    /// `SESSION_UNAVAILABLE` when the request is no longer pending, and with
    /// `SESSION_FULL` when no capacity remains. A full session keeps the
    /// request pending so the host can approve it later or reject it.
    pub fn approve_join(
        &mut self,
        actor: &ParticipantId,
        join_request_id: &JoinRequestId,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<JoinApproved, DomainError> {
        self.ensure_active()?;
        self.ensure_host(actor)?;
        if !self.pending_joins.contains_key(join_request_id) {
            return Err(unavailable(UnavailableReason::NotFound));
        }
        if self.participants.len() >= self.policy.participant_capacity().get() {
            return Err(SessionError::Full.into());
        }
        let participant_id = fresh_identifier(random, ParticipantId::generate, |id| {
            self.participants.contains_key(id)
        })?;
        let pending = self
            .pending_joins
            .remove(join_request_id)
            .ok_or_else(|| unavailable(UnavailableReason::NotFound))?;

        let participant = Participant {
            id: participant_id.clone(),
            display_name: pending.display_name,
            role: ParticipantRole::Member,
            connection: ParticipantConnection::Connected {
                connection_id: pending.connection_id.clone(),
            },
            joined_at: now,
        };
        let joined =
            ServerEvent::Presence(PresenceEvent::ParticipantJoined(participant.snapshot()));
        self.participants
            .insert(participant_id.clone(), participant);
        self.record_activity(now);

        let deliveries = vec![
            Delivery::broadcast(
                Recipient::ParticipantsExcept(participant_id.clone()),
                joined,
            ),
            self.host_presence_update(),
        ];
        Ok(JoinApproved {
            participant_id,
            connection_id: pending.connection_id,
            request_id: pending.request_id,
            history: self.chat_history_response(),
            deliveries,
        })
    }

    /// Removes a pending join on the host's rejection and tells the
    /// requester with `JOIN_REJECTED`.
    ///
    /// Fails with `HOST_REQUIRED` unless `actor` is the host and with
    /// `SESSION_UNAVAILABLE` when the request is no longer pending.
    pub fn reject_join(
        &mut self,
        actor: &ParticipantId,
        join_request_id: &JoinRequestId,
        now: Timestamp,
    ) -> Result<JoinRejection, DomainError> {
        self.ensure_active()?;
        self.ensure_host(actor)?;
        let pending = self
            .pending_joins
            .remove(join_request_id)
            .ok_or_else(|| unavailable(UnavailableReason::NotFound))?;
        self.record_activity(now);
        Ok(JoinRejection {
            join_request_id: pending.id.clone(),
            deliveries: vec![
                requester_error(&pending, SessionError::JoinRejected),
                self.host_presence_update(),
            ],
        })
    }

    /// Removes every join request whose deadline has passed at `now`.
    ///
    /// Each requester receives `JOIN_REJECTED`, and the host receives one
    /// `presence.update` when anything was removed. A closing session holds
    /// no requests and returns nothing.
    pub fn expire_join_requests(&mut self, now: Timestamp) -> Vec<Delivery> {
        let (expired, kept): (BTreeMap<_, _>, BTreeMap<_, _>) =
            std::mem::take(&mut self.pending_joins)
                .into_iter()
                .partition(|(_, pending)| pending.expires_at <= now);
        self.pending_joins = kept;
        if expired.is_empty() {
            return Vec::new();
        }
        let mut deliveries: Vec<Delivery> = expired
            .values()
            .map(|pending| requester_error(pending, SessionError::JoinRejected))
            .collect();
        deliveries.push(self.host_presence_update());
        deliveries
    }

    /// Returns the host's `presence.update`, including pending joins.
    fn host_presence_update(&self) -> Delivery {
        Delivery::broadcast(
            Recipient::Participant(self.host_id.clone()),
            ServerEvent::Presence(PresenceEvent::Update(self.presence_for(&self.host_id))),
        )
    }
}

/// Returns a `SESSION_UNAVAILABLE` error. Every reason produces the same
/// client-visible payload.
fn unavailable(reason: UnavailableReason) -> DomainError {
    SessionError::Unavailable { reason }.into()
}

/// Returns a `system.error` for a join requester, correlated with its
/// `session.join`.
pub(crate) fn requester_error(pending: &PendingJoin, error: impl Into<DomainError>) -> Delivery {
    let payload = error.into().to_payload(Some(pending.request_id.clone()));
    Delivery {
        recipient: Recipient::Connection(pending.connection_id.clone()),
        request_id: Some(pending.request_id.clone()),
        event: ServerEvent::System(SystemEvent::Error(payload)),
    }
}

/// Draws identifiers until one is not in use.
///
/// Identifiers carry at least 128 random bits, so a repeated collision means
/// the random source is broken and is reported as an internal failure.
pub(super) fn fresh_identifier<T>(
    random: &mut dyn RandomSource,
    generate: impl Fn(&mut dyn RandomSource) -> Result<T, RandomError>,
    in_use: impl Fn(&T) -> bool,
) -> Result<T, DomainError> {
    for _ in 0..MAX_GENERATION_ATTEMPTS {
        let candidate = generate(random)?;
        if !in_use(&candidate) {
            return Ok(candidate);
        }
    }
    Err(InternalError::RandomSource(RandomError::Unavailable).into())
}

/// Draws PINs until one is not used by another active session.
fn unique_pin(
    random: &mut dyn RandomSource,
    directory: &dyn SessionDirectory,
) -> Result<Pin, DomainError> {
    for _ in 0..MAX_GENERATION_ATTEMPTS {
        let pin = generate_pin(random)?;
        if !directory.is_pin_in_use(&pin) {
            return Ok(pin);
        }
    }
    Err(LimitError::CapacityExceeded { retry_after: None }.into())
}
