//! Example tests for session creation, admission, host control, and
//! lifecycle.

use super::{
    generate_pin, prepare_create, prepare_join, CleanupAction, ClosePlan, CloseReason,
    CreatedSession, Delivery, Departure, JoinApproved, JoinAttempt, JoinRequested, JoinRequester,
    Recipient, Session, SessionDirectory, SessionLifecycle, SessionLimits, SessionPolicy,
    SessionPolicyError,
};
use crate::identity::NamePolicy;
use crate::protocol::identity::RequestedDisplayName;
use crate::protocol::presence::{
    ConnectionStatus, ParticipantLeft, ParticipantRole, PendingJoinSnapshot, PresenceEvent,
};
use crate::protocol::session::{
    SessionCapabilities, SessionClosed, SessionCreate, SessionEvent, SessionJoin,
    SessionJoinPending,
};
use crate::protocol::system::{ServerShutdown, SessionExpired, SystemEvent};
use crate::protocol::{ErrorCode, ServerEvent};
use crate::rate_limit::{RateLimiters, RatePolicies, RatePolicy, RateScope};
use crate::{
    ConnectionId, DeterministicRandomSource, DomainError, IdentifierError, JoinRequestId,
    LimitedOperation, ParticipantId, Pin, RandomError, RandomSource, Realm, ReconnectCredential,
    RequestId, SessionId, Timestamp,
};
use std::collections::BTreeSet;
use std::error::Error;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn Error>>;

const MINUTE: Duration = Duration::from_secs(60);
const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const SESSION_ID_BYTE: u8 = 0x5e;
const PIN_VALUE: u32 = 4_217;
const PIN: &str = "004217";
const HOST_NAME: &str = "calm-otter-07";
const GUEST_NAME: &str = "brave-heron-11";
const HOST: u8 = 1;

/// Serves `prefix` first, then an endless xorshift stream, so identifiers do
/// not repeat while chosen PIN bytes stay explicit.
struct TestRandom {
    prefix: Vec<u8>,
    cursor: usize,
    state: u64,
}

impl TestRandom {
    fn with_prefix(prefix: Vec<u8>) -> Self {
        Self {
            prefix,
            cursor: 0,
            state: 0x9e37_79b9_7f4a_7c15,
        }
    }
}

impl RandomSource for TestRandom {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        for byte in output {
            if let Some(next) = self.prefix.get(self.cursor) {
                *byte = *next;
                self.cursor += 1;
            } else {
                self.state ^= self.state << 13;
                self.state ^= self.state >> 7;
                self.state ^= self.state << 17;
                let [first, ..] = self.state.to_be_bytes();
                *byte = first;
            }
        }
        Ok(())
    }
}

struct FailingRandom;

impl RandomSource for FailingRandom {
    fn fill_bytes(&mut self, _output: &mut [u8]) -> Result<(), RandomError> {
        Err(RandomError::Unavailable)
    }
}

/// A registry with no other sessions, or with some PINs already taken.
struct Directory {
    pins: Vec<Pin>,
    every_pin_taken: bool,
}

impl Directory {
    const fn empty() -> Self {
        Self {
            pins: Vec::new(),
            every_pin_taken: false,
        }
    }
}

impl SessionDirectory for Directory {
    fn is_session_id_in_use(&self, _session_id: &SessionId) -> bool {
        false
    }

    fn is_pin_in_use(&self, pin: &Pin) -> bool {
        self.every_pin_taken || self.pins.iter().any(|taken| taken.ct_eq(pin))
    }
}

/// Session identifier bytes followed by the PIN sample.
fn creation_bytes(pin_values: &[u32]) -> Vec<u8> {
    let mut bytes = vec![SESSION_ID_BYTE; 16];
    for value in pin_values {
        bytes.extend_from_slice(&value.to_be_bytes());
    }
    bytes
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
        participant_capacity: 3,
        pending_join_capacity: 2,
        session_lifetime: 60 * MINUTE,
        inactivity_timeout: 10 * MINUTE,
        join_request_timeout: 2 * MINUTE,
    }
}

fn rate_limiters(pin_attempts: u32, joins: u32) -> Result<RateLimiters, Box<dyn Error>> {
    let generous = RatePolicy::new(100, MINUTE)?;
    let policies = RatePolicies {
        pin_attempts: RatePolicy::new(pin_attempts, MINUTE)?,
        joins: RatePolicy::new(joins, MINUTE)?,
        messages: generous,
        websocket_connections: generous,
        uploads: generous,
        name_changes: generous,
        session_creates: generous,
    };
    let scopes = NonZeroUsize::new(64).ok_or("scope bound must be positive")?;
    Ok(RateLimiters::new(policies, scopes))
}

fn create_command(realm: Realm, name: &str) -> SessionCreate {
    SessionCreate {
        realm,
        display_name: RequestedDisplayName::new(name),
    }
}

fn join_command(realm: Realm, pin: &str, name: &str) -> Result<SessionJoin, Box<dyn Error>> {
    Ok(SessionJoin {
        realm,
        pin: Pin::new(pin)?,
        display_name: RequestedDisplayName::new(name),
    })
}

fn requester(n: u8) -> Result<JoinRequester, IdentifierError> {
    Ok(JoinRequester {
        connection_id: connection(n)?,
        request_id: request(n)?,
        rate_scope: RateScope::Connection(connection(n)?),
    })
}

fn create_session(
    limits: SessionLimits,
    directory: &Directory,
    random: &mut dyn RandomSource,
) -> Result<CreatedSession, Box<dyn Error>> {
    let request = prepare_create(
        Realm::LocalNetwork,
        SessionCapabilities::default(),
        &create_command(Realm::LocalNetwork, HOST_NAME),
        connection(HOST)?,
        &NamePolicy::DEFAULT,
    )?;
    Ok(Session::create(
        request,
        SessionPolicy::new(limits)?,
        directory,
        random,
        NOW,
    )?)
}

fn code<T>(result: Result<T, DomainError>) -> Option<ErrorCode> {
    result.err().map(|error| error.code())
}

fn error_event(code: ErrorCode, request_id: &RequestId) -> Option<(ErrorCode, Option<RequestId>)> {
    Some((code, Some(request_id.clone())))
}

/// Returns the code and correlation of a `system.error` event.
fn error_parts(event: &ServerEvent) -> Option<(ErrorCode, Option<RequestId>)> {
    match event {
        ServerEvent::System(SystemEvent::Error(payload)) => {
            Some((payload.code(), payload.request_id().cloned()))
        }
        _ => None,
    }
}

struct Fixture {
    session: Session,
    random: TestRandom,
    limiters: RateLimiters,
    origin: Instant,
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        Self::with_limits(limits())
    }

    fn with_limits(limits: SessionLimits) -> Result<Self, Box<dyn Error>> {
        let mut random = TestRandom::with_prefix(creation_bytes(&[PIN_VALUE]));
        let created = create_session(limits, &Directory::empty(), &mut random)?;
        Ok(Self {
            session: created.into_session(),
            random,
            limiters: rate_limiters(10, 10)?,
            origin: Instant::now(),
        })
    }

    fn host(&self) -> ParticipantId {
        self.session.host_id().clone()
    }

    fn attempt(&mut self, pin: &str, n: u8) -> Result<JoinAttempt, Box<dyn Error>> {
        Ok(prepare_join(
            Realm::LocalNetwork,
            requester(n)?,
            &join_command(Realm::LocalNetwork, pin, GUEST_NAME)?,
            &NamePolicy::DEFAULT,
            &mut self.limiters,
            self.origin,
        )?)
    }

    fn request_at(&mut self, n: u8, now: Timestamp) -> Result<JoinRequested, Box<dyn Error>> {
        let attempt = self.attempt(PIN, n)?;
        Ok(self.session.request_join(attempt, &mut self.random, now)?)
    }

    fn approve(&mut self, join_request_id: &JoinRequestId) -> Result<JoinApproved, DomainError> {
        let host = self.host();
        self.session
            .approve_join(&host, join_request_id, &mut self.random, NOW)
    }

    fn admit(&mut self, n: u8) -> Result<JoinApproved, Box<dyn Error>> {
        let requested = self.request_at(n, NOW)?;
        Ok(self.approve(&requested.join_request_id)?)
    }
}

/// Orders plan steps: revocation and deletion, notices, detachment, removal.
fn stage(step: &CleanupAction) -> u8 {
    match step {
        CleanupAction::RevokeParticipant { .. }
        | CleanupAction::DeleteTemporaryFiles { .. }
        | CleanupAction::RevokeUploadAuthorization { .. }
        | CleanupAction::DeleteTemporaryFile { .. } => 0,
        CleanupAction::Notify(_) => 1,
        CleanupAction::DetachConnection { .. } => 2,
        CleanupAction::RemoveSession { .. } => 3,
    }
}

fn notices(plan: &ClosePlan) -> Vec<&Delivery> {
    plan.steps
        .iter()
        .filter_map(|step| match step {
            CleanupAction::Notify(delivery) => Some(delivery.as_ref()),
            _ => None,
        })
        .collect()
}

fn detached(plan: &ClosePlan) -> BTreeSet<ConnectionId> {
    plan.steps
        .iter()
        .filter_map(|step| match step {
            CleanupAction::DetachConnection { connection_id } => Some(connection_id.clone()),
            _ => None,
        })
        .collect()
}

fn revoked(plan: &ClosePlan) -> BTreeSet<ParticipantId> {
    plan.steps
        .iter()
        .filter_map(|step| match step {
            CleanupAction::RevokeParticipant { participant_id } => Some(participant_id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn creation_generates_identifiers_pin_and_host() -> TestResult {
    let mut random = TestRandom::with_prefix(creation_bytes(&[PIN_VALUE]));
    let created = create_session(limits(), &Directory::empty(), &mut random)?;
    let session = created.session();
    let host_id = session.host_id().clone();

    assert_eq!(session.id().as_str(), format!("ses_{}", "5e".repeat(16)));
    assert_eq!(created.pin().expose_secret(), PIN);
    assert!(session.matches_pin(&Pin::new(PIN)?));
    assert_eq!(session.realm(), Realm::LocalNetwork);
    assert_eq!(session.lifecycle(), SessionLifecycle::Active);
    assert_eq!(session.created_at(), NOW);
    assert_eq!(session.expires_at(), at(10 * MINUTE));
    assert!(session.pending_joins().is_empty());

    let participants = session.participants();
    assert_eq!(participants.len(), 1);
    let host = participants.first().ok_or("missing host")?;
    assert_eq!(host.id(), &host_id);
    assert_eq!(host.role(), ParticipantRole::Host);
    assert_eq!(host.display_name().as_str(), HOST_NAME);
    assert_eq!(host.connection().connection_id(), Some(&connection(HOST)?));
    assert_eq!(host.connection().status(), ConnectionStatus::Connected);

    // The PIN never appears in diagnostic formatting.
    assert!(!format!("{created:?}").contains(PIN));
    assert!(!format!("{session:?}").contains(PIN));

    let credential = ReconnectCredential::new("host-credential")?;
    match created.created_event(credential) {
        ServerEvent::Session(SessionEvent::Created(event)) => {
            assert_eq!(event.participant_id, host_id);
            assert_eq!(event.pin.expose_secret(), PIN);
            assert_eq!(event.session.realm, Realm::LocalNetwork);
            assert_eq!(event.session.presence.participants.len(), 1);
            assert!(event.session.presence.pending_joins.is_empty());
        }
        other => return Err(format!("unexpected event {:?}", other.event_type()).into()),
    }
    Ok(())
}

#[test]
fn pin_generation_is_uniform_and_keeps_leading_zeroes() -> TestResult {
    let mut biased_then_small =
        DeterministicRandomSource::new([u32::MAX.to_be_bytes(), 42_u32.to_be_bytes()].concat());
    assert_eq!(
        generate_pin(&mut biased_then_small)?.expose_secret(),
        "000042"
    );
    assert_eq!(biased_then_small.position(), 8);

    // 4_294_000_000 is the first rejected sample; the value before it is kept.
    let mut boundary = DeterministicRandomSource::new(
        [
            4_294_000_000_u32.to_be_bytes(),
            4_293_999_999_u32.to_be_bytes(),
        ]
        .concat(),
    );
    assert_eq!(generate_pin(&mut boundary)?.expose_secret(), "999999");

    let mut always_biased = DeterministicRandomSource::new(vec![0xff; 4 * 8]);
    assert_eq!(
        generate_pin(&mut always_biased).err(),
        Some(RandomError::Unavailable)
    );
    assert_eq!(
        generate_pin(&mut FailingRandom).err(),
        Some(RandomError::Unavailable)
    );
    Ok(())
}

#[test]
fn creation_redraws_pins_in_use_and_fails_closed() -> TestResult {
    let taken = Directory {
        pins: vec![Pin::new(PIN)?],
        every_pin_taken: false,
    };
    let mut random = TestRandom::with_prefix(creation_bytes(&[PIN_VALUE, 42]));
    let created = create_session(limits(), &taken, &mut random)?;
    assert_eq!(created.pin().expose_secret(), "000042");

    let saturated = Directory {
        pins: Vec::new(),
        every_pin_taken: true,
    };
    let mut random = TestRandom::with_prefix(Vec::new());
    assert_eq!(
        create_session(limits(), &saturated, &mut random)
            .err()
            .and_then(|error| error.downcast::<DomainError>().ok())
            .map(|error| error.code()),
        Some(ErrorCode::CapacityExceeded)
    );

    assert_eq!(
        create_session(limits(), &Directory::empty(), &mut FailingRandom)
            .err()
            .and_then(|error| error.downcast::<DomainError>().ok())
            .map(|error| error.code()),
        Some(ErrorCode::Internal)
    );
    Ok(())
}

#[test]
fn preparation_checks_realm_and_display_name() -> TestResult {
    let mismatched = prepare_create(
        Realm::LocalNetwork,
        SessionCapabilities::default(),
        &create_command(Realm::HostedWeb, HOST_NAME),
        connection(HOST)?,
        &NamePolicy::DEFAULT,
    );
    assert_eq!(code(mismatched), Some(ErrorCode::RealmMismatch));

    let unnamed = prepare_create(
        Realm::LocalNetwork,
        SessionCapabilities::default(),
        &create_command(Realm::LocalNetwork, "Calm Otter"),
        connection(HOST)?,
        &NamePolicy::DEFAULT,
    );
    assert_eq!(code(unnamed), Some(ErrorCode::InvalidDisplayName));

    let mut limiters = rate_limiters(10, 10)?;
    let before = limiters.clone();
    let now = Instant::now();
    let wrong_realm = prepare_join(
        Realm::LocalNetwork,
        requester(2)?,
        &join_command(Realm::HostedWeb, PIN, GUEST_NAME)?,
        &NamePolicy::DEFAULT,
        &mut limiters,
        now,
    );
    assert_eq!(code(wrong_realm), Some(ErrorCode::RealmMismatch));
    assert_eq!(limiters, before);

    let bad_name = prepare_join(
        Realm::LocalNetwork,
        requester(2)?,
        &join_command(Realm::LocalNetwork, PIN, "guest name")?,
        &NamePolicy::DEFAULT,
        &mut limiters,
        now,
    );
    assert_eq!(code(bad_name), Some(ErrorCode::InvalidDisplayName));

    // An attempt prepared for the other realm never reaches this session.
    let mut fixture = Fixture::new()?;
    let hosted = prepare_join(
        Realm::HostedWeb,
        requester(2)?,
        &join_command(Realm::HostedWeb, PIN, GUEST_NAME)?,
        &NamePolicy::DEFAULT,
        &mut limiters,
        now,
    )?;
    let before = fixture.session.clone();
    let crossed = fixture
        .session
        .request_join(hosted, &mut fixture.random, NOW);
    assert_eq!(code(crossed), Some(ErrorCode::RealmMismatch));
    assert_eq!(fixture.session, before);
    Ok(())
}

#[test]
fn join_attempts_spend_both_budgets_or_neither_before_lookup() -> TestResult {
    let now = Instant::now();
    let scope = RateScope::Connection(connection(2)?);
    let attempt = |limiters: &mut RateLimiters, pin: &str| -> Result<_, Box<dyn Error>> {
        Ok(prepare_join(
            Realm::LocalNetwork,
            requester(2)?,
            &join_command(Realm::LocalNetwork, pin, GUEST_NAME)?,
            &NamePolicy::DEFAULT,
            limiters,
            now,
        ))
    };

    // The PIN-attempt budget runs out first; the PIN itself is never consulted.
    let mut limiters = rate_limiters(2, 5)?;
    assert!(attempt(&mut limiters, "000001")?.is_ok());
    assert!(attempt(&mut limiters, PIN)?.is_ok());
    let before = limiters.clone();
    assert_eq!(
        code(attempt(&mut limiters, PIN)?),
        Some(ErrorCode::RateLimited)
    );
    assert_eq!(limiters, before);

    // When the join budget runs out first, no PIN attempt is spent.
    let mut limiters = rate_limiters(5, 1)?;
    assert!(attempt(&mut limiters, PIN)?.is_ok());
    let before = limiters.clone();
    assert_eq!(
        code(attempt(&mut limiters, "999999")?),
        Some(ErrorCode::RateLimited)
    );
    assert_eq!(limiters, before);
    assert_eq!(
        limiters
            .limiter(LimitedOperation::PinAttempt)
            .available(&scope, now),
        4
    );
    Ok(())
}

#[test]
fn valid_pin_creates_a_pending_join_for_host_approval() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let requested = fixture.request_at(2, NOW)?;
    let session = &fixture.session;

    assert_eq!(session.participants().len(), 1);
    let pending = session
        .pending_join(&requested.join_request_id)
        .ok_or("missing pending join")?;
    assert_eq!(pending.display_name().as_str(), GUEST_NAME);
    assert_eq!(pending.connection_id(), &connection(2)?);
    assert_eq!(pending.request_id(), &request(2)?);
    assert_eq!(pending.expires_at(), at(2 * MINUTE));

    assert_eq!(
        requested.deliveries,
        vec![
            Delivery {
                recipient: Recipient::Connection(connection(2)?),
                request_id: Some(request(2)?),
                event: ServerEvent::Session(SessionEvent::JoinPending(SessionJoinPending {
                    join_request_id: requested.join_request_id.clone(),
                })),
            },
            Delivery {
                recipient: Recipient::Participant(host.clone()),
                request_id: None,
                event: ServerEvent::Session(SessionEvent::JoinRequest(PendingJoinSnapshot {
                    join_request_id: requested.join_request_id.clone(),
                    display_name: pending.display_name().clone(),
                })),
            },
        ]
    );
    assert_eq!(session.presence_for(&host).pending_joins.len(), 1);
    Ok(())
}

#[test]
fn unavailable_join_failures_share_one_payload_and_change_nothing() -> TestResult {
    let mut fixture = Fixture::new()?;
    let request_id = request(2)?;
    let mut payloads = Vec::new();

    let before = fixture.session.clone();
    let wrong_pin = fixture.attempt("004218", 2)?;
    let error = fixture
        .session
        .request_join(wrong_pin, &mut fixture.random, NOW)
        .err()
        .ok_or("incorrect PIN was accepted")?;
    payloads.push((
        error.to_string(),
        error.to_payload(Some(request_id.clone())),
    ));
    assert_eq!(fixture.session, before);

    let expiry = fixture.session.expires_at();
    let late = fixture.attempt(PIN, 2)?;
    let error = fixture
        .session
        .request_join(late, &mut fixture.random, expiry)
        .err()
        .ok_or("expired PIN was accepted")?;
    payloads.push((
        error.to_string(),
        error.to_payload(Some(request_id.clone())),
    ));
    assert_eq!(fixture.session, before);

    let host = fixture.host();
    fixture.session.close(&host)?;
    let closed = fixture.session.clone();
    let closing = fixture.attempt(PIN, 2)?;
    let error = fixture
        .session
        .request_join(closing, &mut fixture.random, NOW)
        .err()
        .ok_or("closing session accepted a join")?;
    payloads.push((
        error.to_string(),
        error.to_payload(Some(request_id.clone())),
    ));
    assert_eq!(fixture.session, closed);

    let (first, rest) = payloads.split_first().ok_or("no payloads")?;
    assert_eq!(first.1.code(), ErrorCode::SessionUnavailable);
    for payload in rest {
        assert_eq!(payload, first);
    }
    Ok(())
}

#[test]
fn full_sessions_and_full_join_queues_reject_requests() -> TestResult {
    let mut fixture = Fixture::new()?;
    fixture.admit(2)?;
    fixture.admit(3)?;
    let before = fixture.session.clone();
    let attempt = fixture.attempt(PIN, 4)?;
    let full = fixture
        .session
        .request_join(attempt, &mut fixture.random, NOW);
    assert_eq!(code(full), Some(ErrorCode::SessionFull));
    assert_eq!(fixture.session, before);

    let mut fixture = Fixture::new()?;
    fixture.request_at(2, NOW)?;
    fixture.request_at(3, NOW)?;
    let before = fixture.session.clone();
    let attempt = fixture.attempt(PIN, 4)?;
    let queue_full = fixture
        .session
        .request_join(attempt, &mut fixture.random, NOW);
    assert_eq!(code(queue_full), Some(ErrorCode::CapacityExceeded));
    assert_eq!(fixture.session, before);
    Ok(())
}

#[test]
fn host_approval_admits_the_requester_within_capacity() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let requested = fixture.request_at(2, NOW)?;
    let approved = fixture.session.approve_join(
        &host,
        &requested.join_request_id,
        &mut fixture.random,
        at(MINUTE),
    )?;
    let session = &fixture.session;
    let member = session
        .participant(&approved.participant_id)
        .ok_or("member was not admitted")?;

    assert_eq!(member.role(), ParticipantRole::Member);
    assert_eq!(member.display_name().as_str(), GUEST_NAME);
    assert_eq!(member.connection().connection_id(), Some(&connection(2)?));
    assert_eq!(member.joined_at(), at(MINUTE));
    assert!(session.pending_join(&requested.join_request_id).is_none());
    assert_eq!(session.last_activity_at(), at(MINUTE));
    assert_eq!(approved.connection_id, connection(2)?);
    assert_eq!(approved.request_id, request(2)?);

    assert_eq!(
        approved.deliveries,
        vec![
            Delivery {
                recipient: Recipient::ParticipantsExcept(approved.participant_id.clone()),
                request_id: None,
                event: ServerEvent::Presence(PresenceEvent::ParticipantJoined(member.snapshot())),
            },
            Delivery {
                recipient: Recipient::Participant(host.clone()),
                request_id: None,
                event: ServerEvent::Presence(PresenceEvent::Update(session.presence_for(&host))),
            },
        ]
    );

    let credential = ReconnectCredential::new("member-credential")?;
    match session.joined_event(&approved.participant_id, credential, false)? {
        ServerEvent::Session(SessionEvent::Joined(joined)) => {
            assert_eq!(joined.participant_id, approved.participant_id);
            assert!(!joined.restored);
            assert_eq!(joined.session.presence.participants.len(), 2);
            assert!(joined.session.presence.pending_joins.is_empty());
        }
        other => return Err(format!("unexpected event {:?}", other.event_type()).into()),
    }
    Ok(())
}

#[test]
fn only_the_host_decides_pending_joins() -> TestResult {
    let mut fixture = Fixture::new()?;
    let member = fixture.admit(2)?.participant_id;
    let pending = fixture.request_at(3, NOW)?.join_request_id;
    let before = fixture.session.clone();

    let approval = fixture
        .session
        .approve_join(&member, &pending, &mut fixture.random, NOW);
    assert_eq!(code(approval), Some(ErrorCode::HostRequired));
    let rejection = fixture.session.reject_join(&member, &pending, NOW);
    assert_eq!(code(rejection), Some(ErrorCode::HostRequired));
    let close = fixture.session.close(&member);
    assert_eq!(code(close), Some(ErrorCode::HostRequired));

    let stranger = ParticipantId::parse(format!("par_{:032x}", 9))?;
    let approval = fixture
        .session
        .approve_join(&stranger, &pending, &mut fixture.random, NOW);
    assert_eq!(code(approval), Some(ErrorCode::InvalidReconnectState));

    let unknown = JoinRequestId::parse(format!("jrq_{:032x}", 9))?;
    assert_eq!(
        code(fixture.approve(&unknown)),
        Some(ErrorCode::SessionUnavailable)
    );
    assert_eq!(fixture.session, before);

    // Only the host's view lists pending requests.
    assert!(fixture
        .session
        .presence_for(&member)
        .pending_joins
        .is_empty());
    assert_eq!(
        fixture
            .session
            .presence_for(fixture.session.host_id())
            .pending_joins
            .len(),
        1
    );
    Ok(())
}

#[test]
fn approval_without_capacity_keeps_the_request_pending() -> TestResult {
    let mut fixture = Fixture::new()?;
    let first = fixture.request_at(2, NOW)?.join_request_id;
    let second = fixture.request_at(3, NOW)?.join_request_id;
    fixture.approve(&first)?;
    let third = fixture.request_at(4, NOW)?.join_request_id;
    fixture.approve(&second)?;

    let before = fixture.session.clone();
    assert_eq!(code(fixture.approve(&third)), Some(ErrorCode::SessionFull));
    assert_eq!(fixture.session, before);
    assert!(fixture.session.pending_join(&third).is_some());
    Ok(())
}

#[test]
fn host_rejection_returns_join_rejected_to_the_requester() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let pending = fixture.request_at(2, NOW)?.join_request_id;
    let rejection = fixture.session.reject_join(&host, &pending, NOW)?;

    assert_eq!(rejection.join_request_id, pending);
    assert!(fixture.session.pending_join(&pending).is_none());
    assert_eq!(fixture.session.participants().len(), 1);

    let [to_requester, to_host] = rejection.deliveries.as_slice() else {
        return Err("expected two deliveries".into());
    };
    assert_eq!(
        to_requester.recipient,
        Recipient::Connection(connection(2)?)
    );
    assert_eq!(to_requester.request_id, Some(request(2)?));
    assert_eq!(
        error_parts(&to_requester.event),
        error_event(ErrorCode::JoinRejected, &request(2)?)
    );
    assert_eq!(to_host.recipient, Recipient::Participant(host.clone()));
    assert_eq!(
        to_host.event,
        ServerEvent::Presence(PresenceEvent::Update(fixture.session.presence_for(&host)))
    );

    assert_eq!(
        code(fixture.session.reject_join(&host, &pending, NOW)),
        Some(ErrorCode::SessionUnavailable)
    );
    Ok(())
}

#[test]
fn unanswered_join_requests_lapse_with_join_rejected() -> TestResult {
    let mut fixture = Fixture::new()?;
    let early = fixture.request_at(2, NOW)?.join_request_id;
    let late = fixture.request_at(3, at(MINUTE))?.join_request_id;

    let just_before = at(2 * MINUTE - Duration::from_millis(1));
    assert!(fixture.session.expire_join_requests(just_before).is_empty());

    let deliveries = fixture.session.expire_join_requests(at(2 * MINUTE));
    let [to_requester, to_host] = deliveries.as_slice() else {
        return Err("expected two deliveries".into());
    };
    assert_eq!(
        to_requester.recipient,
        Recipient::Connection(connection(2)?)
    );
    assert_eq!(
        error_parts(&to_requester.event),
        error_event(ErrorCode::JoinRejected, &request(2)?)
    );
    assert_eq!(to_host.recipient, Recipient::Participant(fixture.host()));
    assert!(fixture.session.pending_join(&early).is_none());
    assert!(fixture.session.pending_join(&late).is_some());
    Ok(())
}

#[test]
fn member_departure_broadcasts_participant_left() -> TestResult {
    let mut fixture = Fixture::new()?;
    let member = fixture.admit(2)?.participant_id;
    let left = ServerEvent::Presence(PresenceEvent::ParticipantLeft(ParticipantLeft {
        participant_id: member.clone(),
    }));

    let Departure::Left(departure) = fixture.session.leave(&member, at(MINUTE))? else {
        return Err("a member departure closed the session".into());
    };
    assert_eq!(departure.participant_id, member);
    assert_eq!(
        departure.steps,
        vec![
            CleanupAction::RevokeParticipant {
                participant_id: member.clone(),
            },
            CleanupAction::notify(Delivery {
                recipient: Recipient::Participants,
                request_id: None,
                event: left.clone(),
            }),
            CleanupAction::notify(Delivery {
                recipient: Recipient::Connection(connection(2)?),
                request_id: None,
                event: left,
            }),
            CleanupAction::DetachConnection {
                connection_id: connection(2)?,
            },
        ]
    );
    assert!(fixture.session.participant(&member).is_none());
    assert_eq!(fixture.session.participants().len(), 1);
    assert!(fixture.session.is_active());
    assert_eq!(fixture.session.last_activity_at(), at(MINUTE));

    assert_eq!(
        code(fixture.session.leave(&member, at(MINUTE))),
        Some(ErrorCode::InvalidReconnectState)
    );
    Ok(())
}

#[test]
fn host_close_ends_the_session_with_ordered_cleanup() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    let member = fixture.admit(2)?.participant_id;
    fixture.request_at(3, NOW)?;
    let session_id = fixture.session.id().clone();

    let plan = fixture.session.close(&host)?;
    assert_eq!(plan.session_id, session_id);
    assert_eq!(plan.realm, Realm::LocalNetwork);
    assert_eq!(plan.reason, CloseReason::HostClosed);
    assert!(plan
        .steps
        .windows(2)
        .all(|pair| matches!(pair, [left, right] if stage(left) <= stage(right))));
    assert_eq!(
        plan.steps.last(),
        Some(&CleanupAction::RemoveSession {
            session_id: session_id.clone(),
        })
    );
    assert!(plan.steps.contains(&CleanupAction::DeleteTemporaryFiles {
        session_id: session_id.clone(),
    }));
    assert_eq!(
        revoked(&plan),
        BTreeSet::from([host.clone(), member.clone()])
    );
    assert_eq!(
        detached(&plan),
        BTreeSet::from([connection(1)?, connection(2)?, connection(3)?])
    );

    let closed = ServerEvent::Session(SessionEvent::Closed(SessionClosed {}));
    let notices = notices(&plan);
    assert_eq!(notices.len(), 3);
    for participant in [1, 2] {
        assert!(notices.contains(&&Delivery {
            recipient: Recipient::Connection(connection(participant)?),
            request_id: None,
            event: closed.clone(),
        }));
    }
    let requester_connection = Recipient::Connection(connection(3)?);
    let to_requester = notices
        .iter()
        .find(|delivery| delivery.recipient == requester_connection)
        .ok_or("pending requester was not notified")?;
    assert_eq!(
        error_parts(&to_requester.event),
        error_event(ErrorCode::SessionClosed, &request(3)?)
    );

    // No session-owned state remains and every new operation is rejected.
    let session = &mut fixture.session;
    assert_eq!(
        session.lifecycle(),
        SessionLifecycle::Closing(CloseReason::HostClosed)
    );
    assert!(session.participants().is_empty());
    assert!(session.pending_joins().is_empty());
    assert_eq!(code(session.close(&host)), Some(ErrorCode::SessionClosed));
    assert_eq!(
        code(session.leave(&member, NOW)),
        Some(ErrorCode::SessionClosed)
    );
    let unknown = JoinRequestId::parse(format!("jrq_{:032x}", 9))?;
    assert_eq!(
        code(session.reject_join(&host, &unknown, NOW)),
        Some(ErrorCode::SessionClosed)
    );
    let credential = ReconnectCredential::new("late-credential")?;
    assert_eq!(
        code(session.joined_event(&host, credential, true)),
        Some(ErrorCode::SessionClosed)
    );
    assert!(session.expire(at(24 * 60 * MINUTE)).is_none());
    assert!(session.shut_down().is_none());
    assert!(session
        .expire_join_requests(at(24 * 60 * MINUTE))
        .is_empty());
    assert_eq!(
        code(fixture.approve(&unknown)),
        Some(ErrorCode::SessionClosed)
    );
    Ok(())
}

#[test]
fn host_departure_closes_the_session_for_everyone() -> TestResult {
    let mut fixture = Fixture::new()?;
    let host = fixture.host();
    fixture.admit(2)?;

    let Departure::SessionClosed(plan) = fixture.session.leave(&host, NOW)? else {
        return Err("the host left without closing the session".into());
    };
    assert_eq!(plan.reason, CloseReason::HostLeft);
    let closed = ServerEvent::Session(SessionEvent::Closed(SessionClosed {}));
    assert!(notices(&plan)
        .iter()
        .all(|delivery| delivery.event == closed));
    assert_eq!(notices(&plan).len(), 2);
    assert!(!fixture.session.is_active());
    Ok(())
}

#[test]
fn expiry_uses_the_earlier_of_lifetime_and_inactivity_deadlines() -> TestResult {
    let mut fixture = Fixture::new()?;
    let session = &mut fixture.session;
    assert_eq!(session.expires_at(), at(10 * MINUTE));
    assert!(session
        .expire(at(10 * MINUTE - Duration::from_millis(1)))
        .is_none());

    session.record_activity(at(5 * MINUTE));
    assert_eq!(session.expires_at(), at(15 * MINUTE));
    // Earlier activity never moves the deadline back.
    session.record_activity(at(MINUTE));
    assert_eq!(session.expires_at(), at(15 * MINUTE));
    // Regular activity cannot extend the session past its lifetime.
    for minute in [14, 23, 32, 41, 50, 55] {
        session.record_activity(at(minute * MINUTE));
    }
    assert_eq!(session.expires_at(), at(60 * MINUTE));

    let plan = session
        .expire(at(60 * MINUTE))
        .ok_or("session did not expire")?;
    assert_eq!(plan.reason, CloseReason::Expired);
    assert_eq!(
        notices(&plan),
        vec![&Delivery {
            recipient: Recipient::Connection(connection(HOST)?),
            request_id: None,
            event: ServerEvent::System(SystemEvent::SessionExpired(SessionExpired {})),
        }]
    );
    assert_eq!(
        session.lifecycle(),
        SessionLifecycle::Closing(CloseReason::Expired)
    );
    assert!(session.participants().is_empty());
    Ok(())
}

#[test]
fn shutdown_notifies_with_server_shutdown_once() -> TestResult {
    let mut fixture = Fixture::new()?;
    let plan = fixture
        .session
        .shut_down()
        .ok_or("shutdown produced no plan")?;
    assert_eq!(plan.reason, CloseReason::Shutdown);
    assert_eq!(
        notices(&plan),
        vec![&Delivery {
            recipient: Recipient::Connection(connection(HOST)?),
            request_id: None,
            event: ServerEvent::System(SystemEvent::ServerShutdown(ServerShutdown {})),
        }]
    );
    assert!(fixture.session.shut_down().is_none());
    Ok(())
}

#[test]
fn session_policy_rejects_zero_and_unrepresentable_values() {
    let cases = [
        (
            SessionLimits {
                participant_capacity: 0,
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "participant_capacity",
            },
        ),
        (
            SessionLimits {
                pending_join_capacity: 0,
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "pending_join_capacity",
            },
        ),
        (
            SessionLimits {
                session_lifetime: Duration::ZERO,
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "session_lifetime",
            },
        ),
        (
            SessionLimits {
                inactivity_timeout: Duration::from_micros(999),
                ..limits()
            },
            SessionPolicyError::NotPositive {
                field: "inactivity_timeout",
            },
        ),
        (
            SessionLimits {
                join_request_timeout: Duration::MAX,
                ..limits()
            },
            SessionPolicyError::OutOfRange {
                field: "join_request_timeout",
            },
        ),
    ];
    for (limits, expected) in cases {
        assert_eq!(SessionPolicy::new(limits), Err(expected));
    }
    assert!(SessionPolicy::new(limits()).is_ok());
}
