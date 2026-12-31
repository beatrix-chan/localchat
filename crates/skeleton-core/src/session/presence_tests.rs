//! Example tests for canonical presence, connection grace periods, and
//! reconnection.

use super::{
    prepare_create, prepare_join, CleanupAction, CloseReason, Delivery, Departure, Disconnection,
    JoinRequester, Participant, ParticipantConnection, ParticipantDeparture, Recipient,
    ReconnectLimits, ReconnectPolicy, Reconnection, Session, SessionDirectory, SessionLimits,
    SessionPolicy, SessionPolicyError,
};
use crate::identity::NamePolicy;
use crate::protocol::identity::RequestedDisplayName;
use crate::protocol::presence::{
    ConnectionStatus, ParticipantLeft, ParticipantRole, PresenceEvent, PresenceSnapshot,
};
use crate::protocol::session::{
    SessionCapabilities, SessionClosed, SessionCreate, SessionEvent, SessionJoin, SessionJoined,
    SessionReconnect,
};
use crate::protocol::{ErrorCode, ServerEvent};
use crate::rate_limit::{RateLimiters, RatePolicies, RatePolicy, RateScope};
use crate::{
    ConnectionId, DomainError, IdentifierError, JoinRequestId, ParticipantId, Pin, RandomError,
    RandomSource, Realm, ReconnectCredential, RequestId, SessionId, Timestamp,
};
use std::error::Error;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn Error>>;

const MS: Duration = Duration::from_millis(1);
const MINUTE: Duration = Duration::from_secs(60);
const GRACE: Duration = Duration::from_secs(30);
const LAPSED_WINDOW: Duration = Duration::from_secs(5 * 60);
const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const HOST_NAME: &str = "calm-otter-07";
/// A valid custom name that is not in the generated format, so a generated
/// replacement is always distinguishable from it.
const GUEST_NAME: &str = "quiet-guest";
const HOST: u8 = 1;
const GUEST: u8 = 2;
const SEED: u64 = 0x9e37_79b9_7f4a_7c15;

/// An endless xorshift byte stream.
struct TestRandom(u64);

impl RandomSource for TestRandom {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        for byte in output {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            let [first, ..] = self.0.to_be_bytes();
            *byte = first;
        }
        Ok(())
    }
}

struct EmptyDirectory;

impl SessionDirectory for EmptyDirectory {
    fn is_session_id_in_use(&self, _session_id: &SessionId) -> bool {
        false
    }

    fn is_pin_in_use(&self, _pin: &Pin) -> bool {
        false
    }
}

fn at(offset: Duration) -> Timestamp {
    NOW.checked_add(offset).unwrap_or(NOW)
}

fn connection(n: u8) -> Result<ConnectionId, IdentifierError> {
    ConnectionId::parse(format!("con_{n:032x}"))
}

fn request(n: u8) -> Result<RequestId, IdentifierError> {
    RequestId::parse(format!("req_{n:032x}"))
}

fn limits() -> SessionLimits {
    SessionLimits {
        participant_capacity: 4,
        pending_join_capacity: 2,
        session_lifetime: 60 * MINUTE,
        inactivity_timeout: 30 * MINUTE,
        join_request_timeout: 2 * MINUTE,
    }
}

fn policy(restore_role_and_name: bool) -> Result<ReconnectPolicy, SessionPolicyError> {
    ReconnectPolicy::new(ReconnectLimits {
        grace_period: GRACE,
        lapsed_identity_lifetime: LAPSED_WINDOW,
        restore_role_and_name,
    })
}

fn rate_limiters() -> Result<RateLimiters, Box<dyn Error>> {
    let generous = RatePolicy::new(100, MINUTE)?;
    let policies = RatePolicies {
        pin_attempts: generous,
        joins: generous,
        messages: generous,
        websocket_connections: generous,
        uploads: generous,
        name_changes: generous,
        session_creates: generous,
    };
    let scopes = NonZeroUsize::new(64).ok_or("scope bound must be positive")?;
    Ok(RateLimiters::new(policies, scopes))
}

fn command(realm: Realm, credential: &ReconnectCredential) -> SessionReconnect {
    SessionReconnect {
        realm,
        reconnect_credential: credential.clone(),
    }
}

fn code<T>(result: Result<T, DomainError>) -> Option<ErrorCode> {
    result.err().map(|error| error.code())
}

fn update(snapshot: PresenceSnapshot) -> ServerEvent {
    ServerEvent::Presence(PresenceEvent::Update(snapshot))
}

fn left(participant_id: &ParticipantId) -> ServerEvent {
    ServerEvent::Presence(PresenceEvent::ParticipantLeft(ParticipantLeft {
        participant_id: participant_id.clone(),
    }))
}

fn joined(reconnection: &Reconnection) -> Result<&SessionJoined, Box<dyn Error>> {
    match &reconnection.joined {
        ServerEvent::Session(SessionEvent::Joined(joined)) => Ok(joined),
        other => Err(format!("unexpected event {:?}", other.event_type()).into()),
    }
}

fn notified(steps: &[CleanupAction]) -> Vec<&Delivery> {
    steps
        .iter()
        .filter_map(|step| match step {
            CleanupAction::Notify(delivery) => Some(delivery.as_ref()),
            _ => None,
        })
        .collect()
}

struct Fixture {
    session: Session,
    pin: Pin,
    host_credential: ReconnectCredential,
    random: TestRandom,
    limiters: RateLimiters,
    origin: Instant,
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        Self::seeded(SEED)
    }

    fn seeded(seed: u64) -> Result<Self, Box<dyn Error>> {
        let mut random = TestRandom(seed);
        let request = prepare_create(
            Realm::LocalNetwork,
            SessionCapabilities::default(),
            &SessionCreate {
                realm: Realm::LocalNetwork,
                display_name: RequestedDisplayName::new(HOST_NAME),
            },
            connection(HOST)?,
            &NamePolicy::DEFAULT,
        )?;
        let mut created = Session::create(
            request,
            SessionPolicy::new(limits())?,
            &EmptyDirectory,
            &mut random,
            NOW,
        )?;
        let host_credential = created.issue_host_credential(&mut random)?;
        let pin = created.pin().clone();
        Ok(Self {
            session: created.into_session(),
            pin,
            host_credential,
            random,
            limiters: rate_limiters()?,
            origin: Instant::now(),
        })
    }

    fn host(&self) -> ParticipantId {
        self.session.host_id().clone()
    }

    /// Records a join request from connection `n`.
    fn request(&mut self, n: u8) -> Result<JoinRequestId, Box<dyn Error>> {
        let requester = JoinRequester {
            connection_id: connection(n)?,
            request_id: request(n)?,
            rate_scope: RateScope::Connection(connection(n)?),
        };
        let join = SessionJoin {
            realm: Realm::LocalNetwork,
            pin: self.pin.clone(),
            display_name: RequestedDisplayName::new(GUEST_NAME),
        };
        let attempt = prepare_join(
            Realm::LocalNetwork,
            requester,
            &join,
            &NamePolicy::DEFAULT,
            &mut self.limiters,
            self.origin,
        )?;
        Ok(self
            .session
            .request_join(attempt, &mut self.random, NOW)?
            .join_request_id)
    }

    /// Admits a member on connection `n` and issues its credential.
    fn admit(&mut self, n: u8) -> Result<(ParticipantId, ReconnectCredential), Box<dyn Error>> {
        let join_request_id = self.request(n)?;
        let host = self.host();
        let approved = self
            .session
            .approve_join(&host, &join_request_id, &mut self.random, NOW)?;
        let credential = self
            .session
            .issue_reconnect_credential(&approved.participant_id, &mut self.random)?;
        Ok((approved.participant_id, credential))
    }

    /// Disconnects connection `n` and expects a grace period.
    fn disconnect(&mut self, n: u8, now: Timestamp) -> Result<Timestamp, Box<dyn Error>> {
        match self
            .session
            .disconnect(&connection(n)?, &policy(false)?, now)
        {
            Some(Disconnection::GracePeriod { deadline, .. }) => Ok(deadline),
            other => Err(format!("expected a grace period, got {other:?}").into()),
        }
    }

    fn reconnect(
        &mut self,
        credential: &ReconnectCredential,
        connection_id: ConnectionId,
        policy: &ReconnectPolicy,
        now: Timestamp,
    ) -> Result<Reconnection, DomainError> {
        self.session.reconnect(
            &command(Realm::LocalNetwork, credential),
            connection_id,
            policy,
            &mut self.random,
            now,
        )
    }
}

#[test]
fn reconnect_policy_rejects_out_of_range_durations() {
    let valid = ReconnectLimits {
        grace_period: GRACE,
        lapsed_identity_lifetime: LAPSED_WINDOW,
        restore_role_and_name: true,
    };
    let accepted = ReconnectPolicy::new(valid);
    assert_eq!(accepted.map(|policy| policy.grace_period()), Ok(GRACE));
    assert_eq!(
        accepted.map(|policy| policy.lapsed_identity_lifetime()),
        Ok(LAPSED_WINDOW)
    );
    assert_eq!(
        accepted.map(|policy| policy.restores_role_and_name()),
        Ok(true)
    );

    assert_eq!(
        ReconnectPolicy::new(ReconnectLimits {
            grace_period: Duration::ZERO,
            ..valid
        }),
        Err(SessionPolicyError::NotPositive {
            field: "grace_period",
        })
    );
    assert_eq!(
        ReconnectPolicy::new(ReconnectLimits {
            lapsed_identity_lifetime: Duration::MAX,
            ..valid
        }),
        Err(SessionPolicyError::OutOfRange {
            field: "lapsed_identity_lifetime",
        })
    );
}

#[test]
fn disconnect_starts_a_grace_period_and_broadcasts_canonical_presence() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let (second, _) = fixture.admit(GUEST)?;
    let (third, _) = fixture.admit(3)?;
    fixture.request(4)?;
    let activity = fixture.session.last_activity_at();

    let Some(Disconnection::GracePeriod {
        participant_id,
        deadline,
        deliveries,
    }) = fixture
        .session
        .disconnect(&connection(GUEST)?, &policy(false)?, at(MINUTE))
    else {
        return Err("member did not enter its grace period".into());
    };
    assert_eq!(participant_id, second);
    assert_eq!(deadline, at(MINUTE + GRACE));

    let member = fixture
        .session
        .participant(&second)
        .ok_or("member was removed")?;
    assert_eq!(
        member.connection(),
        &ParticipantConnection::GracePeriod { deadline }
    );
    assert_eq!(member.connection().status(), ConnectionStatus::GracePeriod);
    assert_eq!(member.role(), ParticipantRole::Member);
    assert_eq!(member.display_name().as_str(), GUEST_NAME);
    // A disconnect is not participant activity.
    assert_eq!(fixture.session.last_activity_at(), activity);

    // Each copy equals the canonical presence state after the transition;
    // only the host's copy lists the pending join.
    let host_view = fixture.session.presence_for(&host);
    let member_view = fixture.session.presence_for(&third);
    assert_eq!(host_view.pending_joins.len(), 1);
    assert!(member_view.pending_joins.is_empty());
    assert_eq!(
        host_view
            .participants
            .iter()
            .find(|snapshot| snapshot.participant_id == second)
            .map(|snapshot| snapshot.connection),
        Some(ConnectionStatus::GracePeriod)
    );
    assert_eq!(
        deliveries,
        vec![
            Delivery {
                recipient: Recipient::Participant(host.clone()),
                request_id: None,
                event: update(host_view),
            },
            Delivery {
                recipient: Recipient::ParticipantsExcept(host),
                request_id: None,
                event: update(member_view),
            },
        ]
    );

    // A connection that is already gone or unknown changes nothing.
    let before = fixture.session.clone();
    assert!(fixture
        .session
        .disconnect(&connection(GUEST)?, &policy(false)?, at(MINUTE))
        .is_none());
    assert!(fixture
        .session
        .disconnect(&connection(9)?, &policy(false)?, at(MINUTE))
        .is_none());
    assert_eq!(fixture.session, before);
    Ok(())
}

#[test]
fn requester_disconnect_withdraws_the_pending_join() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let pending = fixture.request(GUEST)?;

    let Some(Disconnection::JoinWithdrawn {
        join_request_id,
        deliveries,
    }) = fixture
        .session
        .disconnect(&connection(GUEST)?, &policy(false)?, NOW)
    else {
        return Err("join request was not withdrawn".into());
    };
    assert_eq!(join_request_id, pending);
    assert!(fixture.session.pending_join(&pending).is_none());
    assert_eq!(
        deliveries,
        vec![Delivery {
            recipient: Recipient::Participant(host.clone()),
            request_id: None,
            event: update(fixture.session.presence_for(&host)),
        }]
    );
    Ok(())
}

#[test]
fn reconnect_before_the_deadline_restores_the_participant_id() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let (member, first_credential) = fixture.admit(GUEST)?;
    let policy = policy(false)?;
    let deadline = fixture.disconnect(GUEST, NOW)?;
    let just_before = at(GRACE - MS);

    let restored = fixture.reconnect(&first_credential, connection(5)?, &policy, just_before)?;
    assert!(restored.restored);
    assert_eq!(restored.participant_id, member);

    let participant = fixture
        .session
        .participant(&member)
        .ok_or("member was not restored")?;
    assert_eq!(
        participant.connection(),
        &ParticipantConnection::Connected {
            connection_id: connection(5)?,
        }
    );
    assert_eq!(participant.role(), ParticipantRole::Member);
    assert_eq!(participant.display_name().as_str(), GUEST_NAME);
    assert_eq!(participant.joined_at(), NOW);
    assert_eq!(fixture.session.last_activity_at(), just_before);
    assert!(just_before < deadline);

    let response = joined(&restored)?;
    assert_eq!(response.participant_id, member);
    assert!(response.restored);
    assert_eq!(response.session, fixture.session.snapshot_for(&member));
    assert!(!response.reconnect_credential.ct_eq(&first_credential));
    let rotated = response.reconnect_credential.clone();

    // Every connected participant receives the canonical presence state.
    assert_eq!(
        notified(&restored.steps),
        vec![
            &Delivery {
                recipient: Recipient::Participant(host.clone()),
                request_id: None,
                event: update(fixture.session.presence_for(&host)),
            },
            &Delivery {
                recipient: Recipient::ParticipantsExcept(host),
                request_id: None,
                event: update(fixture.session.presence_for(&member)),
            },
        ]
    );
    assert_eq!(restored.steps.len(), 2);

    // The presented credential was rotated and no longer works.
    fixture.disconnect(5, at(MINUTE))?;
    let before = fixture.session.clone();
    assert_eq!(
        code(fixture.reconnect(&first_credential, connection(6)?, &policy, at(MINUTE))),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(fixture.session, before);
    let again = fixture.reconnect(&rotated, connection(6)?, &policy, at(MINUTE))?;
    assert!(again.restored);
    assert_eq!(again.participant_id, member);
    Ok(())
}

#[test]
fn reconnect_at_the_exact_deadline_issues_a_new_identity() -> TestResult {
    let mut fixture = Fixture::new()?;
    let (former, credential) = fixture.admit(GUEST)?;
    let policy = policy(false)?;
    let deadline = fixture.disconnect(GUEST, NOW)?;

    // The sweep has not run yet; the deadline alone decides.
    let replaced = fixture.reconnect(&credential, connection(5)?, &policy, deadline)?;
    assert!(!replaced.restored);
    let fresh = replaced.participant_id.clone();
    assert_ne!(fresh, former);
    assert!(fixture.session.participant(&former).is_none());

    let participant = fixture
        .session
        .participant(&fresh)
        .ok_or("new identity was not admitted")?;
    // Without the restoration policy the new identity is a member with a
    // generated display name.
    assert_eq!(participant.role(), ParticipantRole::Member);
    assert!(participant.display_name().is_generated_format());
    assert_ne!(participant.display_name().as_str(), GUEST_NAME);
    assert_eq!(participant.joined_at(), deadline);
    assert_eq!(
        participant.connection().connection_id(),
        Some(&connection(5)?)
    );

    let response = joined(&replaced)?;
    assert_eq!(response.participant_id, fresh);
    assert!(!response.restored);
    assert_eq!(response.session, fixture.session.snapshot_for(&fresh));

    // The former identity leaves, then the new one joins with its
    // canonical projection.
    assert_eq!(
        replaced.steps,
        vec![
            CleanupAction::RevokeParticipant {
                participant_id: former.clone(),
            },
            CleanupAction::notify(Delivery {
                recipient: Recipient::Participants,
                request_id: None,
                event: left(&former),
            }),
            CleanupAction::notify(Delivery {
                recipient: Recipient::ParticipantsExcept(fresh.clone()),
                request_id: None,
                event: ServerEvent::Presence(PresenceEvent::ParticipantJoined(
                    participant.snapshot(),
                )),
            }),
        ]
    );

    // The old credential was single-use.
    let before = fixture.session.clone();
    assert_eq!(
        code(fixture.reconnect(&credential, connection(6)?, &policy, deadline)),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(fixture.session, before);
    Ok(())
}

#[test]
fn grace_sweep_removes_members_at_the_deadline() -> TestResult {
    let mut fixture = Fixture::new()?;
    let (member, credential) = fixture.admit(GUEST)?;
    let policy = policy(false)?;
    let deadline = fixture.disconnect(GUEST, NOW)?;

    assert!(fixture
        .session
        .expire_grace_periods(&policy, at(GRACE - MS))
        .is_empty());
    assert!(fixture.session.participant(&member).is_some());

    assert_eq!(
        fixture.session.expire_grace_periods(&policy, deadline),
        vec![Departure::Left(ParticipantDeparture {
            participant_id: member.clone(),
            steps: vec![
                CleanupAction::RevokeParticipant {
                    participant_id: member.clone(),
                },
                CleanupAction::notify(Delivery {
                    recipient: Recipient::Participants,
                    request_id: None,
                    event: left(&member),
                }),
            ],
        })]
    );
    assert!(fixture.session.participant(&member).is_none());
    assert_eq!(fixture.session.reconnect.lapsed_count(), 1);

    // The removed member's credential still yields a new identity, and only
    // `participant.joined` follows because it has already left.
    let replaced = fixture.reconnect(&credential, connection(5)?, &policy, at(GRACE + MINUTE))?;
    assert!(!replaced.restored);
    assert_ne!(replaced.participant_id, member);
    assert_eq!(fixture.session.reconnect.lapsed_count(), 0);
    let participant = fixture
        .session
        .participant(&replaced.participant_id)
        .ok_or("new identity was not admitted")?;
    assert_eq!(
        replaced.steps,
        vec![CleanupAction::notify(Delivery {
            recipient: Recipient::ParticipantsExcept(replaced.participant_id.clone()),
            request_id: None,
            event: ServerEvent::Presence(PresenceEvent::ParticipantJoined(participant.snapshot())),
        })]
    );
    Ok(())
}

#[test]
fn restoration_policy_keeps_role_and_name_under_a_new_identifier() -> TestResult {
    let mut fixture = Fixture::new()?;
    let (former, credential) = fixture.admit(GUEST)?;
    let policy = policy(true)?;
    let deadline = fixture.disconnect(GUEST, NOW)?;
    fixture.session.expire_grace_periods(&policy, deadline);

    let replaced = fixture.reconnect(&credential, connection(5)?, &policy, at(GRACE + MINUTE))?;
    assert!(!replaced.restored);
    assert_ne!(replaced.participant_id, former);
    let participant = fixture
        .session
        .participant(&replaced.participant_id)
        .ok_or("new identity was not admitted")?;
    assert_eq!(participant.role(), ParticipantRole::Member);
    assert_eq!(participant.display_name().as_str(), GUEST_NAME);

    // Authorization follows the new identifier only.
    assert_eq!(
        fixture
            .session
            .verify_identity(&connection(5)?, &replaced.participant_id)?
            .id(),
        &replaced.participant_id
    );
    assert_eq!(
        code(fixture.session.verify_identity(&connection(5)?, &former)),
        Some(ErrorCode::InvalidReconnectState)
    );
    Ok(())
}

#[test]
fn credentials_stop_working_when_the_lapsed_window_closes() -> TestResult {
    let policy = policy(false)?;
    let window_end = at(GRACE + LAPSED_WINDOW);

    // Swept: the member was removed at its grace deadline.
    let mut swept = Fixture::new()?;
    let (_, credential) = swept.admit(GUEST)?;
    let deadline = swept.disconnect(GUEST, NOW)?;
    swept.session.expire_grace_periods(&policy, deadline);

    let mut just_in_time = swept.session.clone();
    let accepted = just_in_time.reconnect(
        &command(Realm::LocalNetwork, &credential),
        connection(5)?,
        &policy,
        &mut swept.random,
        at(GRACE + LAPSED_WINDOW - MS),
    )?;
    assert!(!accepted.restored);

    let before = swept.session.clone();
    assert_eq!(
        code(swept.reconnect(&credential, connection(5)?, &policy, window_end)),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(swept.session, before);
    swept.session.expire_grace_periods(&policy, window_end);
    assert_eq!(swept.session.reconnect.lapsed_count(), 0);

    // Unswept: the member is still recorded, and the window still closes.
    let mut unswept = Fixture::new()?;
    let (member, credential) = unswept.admit(GUEST)?;
    unswept.disconnect(GUEST, NOW)?;
    let before = unswept.session.clone();
    assert_eq!(
        code(unswept.reconnect(&credential, connection(5)?, &policy, window_end)),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(unswept.session, before);
    assert!(unswept.session.participant(&member).is_some());
    Ok(())
}

#[test]
fn forged_and_mismatched_credentials_are_rejected() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let (first, first_credential) = fixture.admit(GUEST)?;
    let (second, _) = fixture.admit(3)?;
    let policy = policy(false)?;
    fixture.disconnect(GUEST, NOW)?;
    fixture.disconnect(3, NOW)?;
    let later = at(GRACE / 2);
    let before = fixture.session.clone();

    let forged = ReconnectCredential::new("f".repeat(64))?;
    let host_credential = fixture.host_credential.clone();
    let rejected = [
        // Unknown credential.
        code(fixture.reconnect(&forged, connection(5)?, &policy, later)),
        // The host is still connected, so its credential restores nothing.
        code(fixture.reconnect(&host_credential, connection(5)?, &policy, later)),
        // The new connection already carries the host.
        code(fixture.reconnect(&first_credential, connection(HOST)?, &policy, later)),
    ];
    assert_eq!(rejected, [Some(ErrorCode::InvalidReconnectState); 3]);
    // A command for the other realm is an isolation error.
    let crossed = fixture.session.reconnect(
        &command(Realm::HostedWeb, &first_credential),
        connection(5)?,
        &policy,
        &mut fixture.random,
        later,
    );
    assert_eq!(code(crossed), Some(ErrorCode::RealmMismatch));
    assert_eq!(fixture.session, before);

    // A credential issued by another session is unknown here, both ways.
    let mut other = Fixture::seeded(SEED ^ 0xa5a5_a5a5)?;
    let (_, other_credential) = other.admit(GUEST)?;
    other.disconnect(GUEST, NOW)?;
    assert_ne!(other.session.id(), fixture.session.id());
    assert_eq!(
        code(fixture.reconnect(&other_credential, connection(5)?, &policy, later)),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(
        code(other.reconnect(&first_credential, connection(5)?, &policy, later)),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(fixture.session, before);

    // Credentials are bound to the issuing session and realm, so copying
    // the store into a different session or realm does not transfer them.
    let mut moved = fixture.session.clone();
    moved.id = SessionId::parse(format!("ses_{:032x}", 7))?;
    let unchanged = moved.clone();
    let result = moved.reconnect(
        &command(Realm::LocalNetwork, &first_credential),
        connection(5)?,
        &policy,
        &mut fixture.random,
        later,
    );
    assert_eq!(code(result), Some(ErrorCode::InvalidReconnectState));
    assert_eq!(moved, unchanged);

    let mut rehomed = fixture.session.clone();
    rehomed.realm = Realm::HostedWeb;
    let unchanged = rehomed.clone();
    let result = rehomed.reconnect(
        &command(Realm::HostedWeb, &first_credential),
        connection(5)?,
        &policy,
        &mut fixture.random,
        later,
    );
    assert_eq!(code(result), Some(ErrorCode::InvalidReconnectState));
    assert_eq!(rehomed, unchanged);

    // A credential restores only the participant it was issued to.
    let restored = fixture.reconnect(&first_credential, connection(5)?, &policy, later)?;
    assert_eq!(restored.participant_id, first);
    assert_eq!(
        fixture
            .session
            .participant(&second)
            .map(|participant| participant.connection().status()),
        Some(ConnectionStatus::GracePeriod)
    );

    // A claimed participant identifier needs its own server-issued
    // connection.
    let claims = [
        code(fixture.session.verify_identity(&connection(5)?, &second)),
        code(fixture.session.verify_identity(&connection(3)?, &second)),
        code(fixture.session.verify_identity(&connection(HOST)?, &first)),
        code(fixture.session.verify_identity(&connection(5)?, &host)),
    ];
    assert_eq!(claims, [Some(ErrorCode::InvalidReconnectState); 4]);
    assert_eq!(
        fixture
            .session
            .verify_identity(&connection(5)?, &first)?
            .id(),
        &first
    );

    // Credentials are issued only to connected participants.
    let stranger = ParticipantId::parse(format!("par_{:032x}", 9))?;
    assert_eq!(
        code(
            fixture
                .session
                .issue_reconnect_credential(&second, &mut fixture.random)
        ),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(
        code(
            fixture
                .session
                .issue_reconnect_credential(&stranger, &mut fixture.random)
        ),
        Some(ErrorCode::InvalidReconnectState)
    );
    Ok(())
}

#[test]
fn new_identity_respects_participant_capacity() -> TestResult {
    let mut fixture = Fixture::new()?;
    let (_, credential) = fixture.admit(GUEST)?;
    fixture.admit(3)?;
    fixture.admit(4)?;
    let policy = policy(true)?;
    let deadline = fixture.disconnect(GUEST, NOW)?;
    fixture.session.expire_grace_periods(&policy, deadline);
    fixture.admit(5)?;

    let before = fixture.session.clone();
    assert_eq!(
        code(fixture.reconnect(&credential, connection(6)?, &policy, at(MINUTE))),
        Some(ErrorCode::SessionFull)
    );
    assert_eq!(fixture.session, before);
    Ok(())
}

#[test]
fn leaving_and_closing_revoke_reconnect_credentials() -> TestResult {
    let policy = policy(true)?;

    // Leaving revokes the member's credential.
    let mut fixture = Fixture::new()?;
    let (member, credential) = fixture.admit(GUEST)?;
    fixture.session.leave(&member, NOW)?;
    let before = fixture.session.clone();
    assert_eq!(
        code(fixture.reconnect(&credential, connection(5)?, &policy, NOW)),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(fixture.session, before);

    // Closing revokes every credential, including lapsed ones.
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let (_, lapsed_credential) = fixture.admit(GUEST)?;
    let (waiting, waiting_credential) = fixture.admit(3)?;
    let deadline = fixture.disconnect(GUEST, NOW)?;
    fixture.session.expire_grace_periods(&policy, deadline);
    fixture.disconnect(3, deadline)?;
    assert_eq!(fixture.session.reconnect.lapsed_count(), 1);

    let plan = fixture.session.close(&host)?;
    assert_eq!(plan.reason, CloseReason::HostClosed);
    assert!(plan.steps.contains(&CleanupAction::RevokeParticipant {
        participant_id: waiting,
    }));
    assert!(fixture.session.reconnect.is_empty());

    let host_credential = fixture.host_credential.clone();
    for credential in [lapsed_credential, waiting_credential, host_credential] {
        assert_eq!(
            code(fixture.reconnect(&credential, connection(5)?, &policy, deadline)),
            Some(ErrorCode::SessionClosed)
        );
    }
    assert_eq!(
        code(
            fixture
                .session
                .issue_reconnect_credential(&host, &mut fixture.random)
        ),
        Some(ErrorCode::SessionClosed)
    );
    assert!(fixture
        .session
        .disconnect(&connection(HOST)?, &policy, deadline)
        .is_none());
    assert!(fixture
        .session
        .expire_grace_periods(&policy, at(60 * MINUTE))
        .is_empty());
    Ok(())
}

#[test]
fn host_grace_expiry_ends_the_session() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    fixture.admit(GUEST)?;
    let policy = policy(true)?;

    // Before its deadline the host is restored with its role.
    fixture.disconnect(HOST, NOW)?;
    let host_credential = fixture.host_credential.clone();
    let restored = fixture.reconnect(&host_credential, connection(5)?, &policy, at(GRACE - MS))?;
    assert!(restored.restored);
    assert_eq!(restored.participant_id, host);
    assert_eq!(
        fixture.session.participant(&host).map(Participant::role),
        Some(ParticipantRole::Host)
    );
    let credential = joined(&restored)?.reconnect_credential.clone();

    // After its deadline the host cannot take a new identity.
    let deadline = fixture.disconnect(5, at(MINUTE))?;
    let before = fixture.session.clone();
    assert_eq!(
        code(fixture.reconnect(&credential, connection(6)?, &policy, deadline)),
        Some(ErrorCode::InvalidReconnectState)
    );
    assert_eq!(fixture.session, before);

    assert!(fixture
        .session
        .expire_grace_periods(&policy, at(MINUTE + GRACE - MS))
        .is_empty());
    let departures = fixture.session.expire_grace_periods(&policy, deadline);
    let [Departure::SessionClosed(plan)] = departures.as_slice() else {
        return Err("host grace expiry did not end the session".into());
    };
    assert_eq!(plan.reason, CloseReason::HostLeft);
    assert_eq!(
        notified(&plan.steps),
        vec![&Delivery {
            recipient: Recipient::Connection(connection(GUEST)?),
            request_id: None,
            event: ServerEvent::Session(SessionEvent::Closed(SessionClosed {})),
        }]
    );
    assert!(fixture.session.participants().is_empty());
    assert!(fixture.session.reconnect.is_empty());
    Ok(())
}

#[test]
fn credentials_are_opaque_and_redacted() -> TestResult {
    let mut fixture = Fixture::new()?;
    let (_, credential) = fixture.admit(GUEST)?;
    let secret = credential.expose_secret().to_owned();
    assert_eq!(secret.len(), 64);
    assert!(secret
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)));
    assert!(!fixture.host_credential.ct_eq(&credential));

    fixture.disconnect(GUEST, NOW)?;
    let restored = fixture.reconnect(&credential, connection(5)?, &policy(false)?, NOW)?;
    let rotated = joined(&restored)?
        .reconnect_credential
        .expose_secret()
        .to_owned();
    for formatted in [format!("{:?}", fixture.session), format!("{restored:?}")] {
        assert!(!formatted.contains(&secret));
        assert!(!formatted.contains(&rotated));
        assert!(!formatted.contains(fixture.host_credential.expose_secret()));
    }
    Ok(())
}

#[test]
fn a_current_credential_identifies_its_participant_without_rotating() -> TestResult {
    let mut fixture = Fixture::new()?;
    let (guest, credential) = fixture.admit(GUEST)?;
    let before = fixture.session.clone();
    let found = fixture.session.participant_for_credential(&credential);
    assert_eq!(found, Some(guest.clone()));
    assert_eq!(fixture.session, before);

    let unknown = ReconnectCredential::new("a".repeat(64))?;
    assert_eq!(fixture.session.participant_for_credential(&unknown), None);

    fixture
        .session
        .issue_reconnect_credential(&guest, &mut fixture.random)?;
    assert_eq!(
        fixture.session.participant_for_credential(&credential),
        None
    );
    Ok(())
}
