//! Example tests for bounded canonical chat.

use super::{
    prepare_create, prepare_join, ChatAccepted, ChatLimits, ChatPolicy, ChatSender, CloseReason,
    Delivery, Disconnection, JoinApproved, JoinRequester, Recipient, ReconnectLimits,
    ReconnectPolicy, Session, SessionDirectory, SessionLimits, SessionPolicy, SessionPolicyError,
};
use crate::identity::NamePolicy;
use crate::protocol::chat::{
    ChatDeleted, ChatEvent, ChatHistory, ChatMessageSnapshot, ChatSend, MessageContent,
};
use crate::protocol::identity::RequestedDisplayName;
use crate::protocol::session::{SessionCapabilities, SessionCreate, SessionJoin, SessionReconnect};
use crate::protocol::{ErrorCode, ServerEvent};
use crate::rate_limit::{RateLimiters, RatePolicies, RatePolicy, RateScope};
use crate::{
    ChatError, ConnectionId, DomainError, IdentifierError, ParticipantId, Pin, RandomError,
    RandomSource, Realm, RequestId, SessionId, Timestamp,
};
use std::collections::BTreeSet;
use std::error::Error;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn Error>>;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const HOST_NAME: &str = "calm-otter-07";
const GUEST_NAME: &str = "brave-heron-11";
const HOST: u8 = 1;
const GUEST: u8 = 2;
const MAX_MESSAGE_BYTES: usize = 16;
const HISTORY: usize = 3;
const GENEROUS: u32 = 100;
/// Message text that must never appear in diagnostic output.
const SENTINEL: &str = "sentinel-7f3a";

/// An endless xorshift byte stream that counts the bytes it hands out.
struct TestRandom {
    state: u64,
    drawn: usize,
}

impl TestRandom {
    const fn new() -> Self {
        Self {
            state: 0x9e37_79b9_7f4a_7c15,
            drawn: 0,
        }
    }
}

impl RandomSource for TestRandom {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        for byte in output.iter_mut() {
            self.state ^= self.state << 13;
            self.state ^= self.state >> 7;
            self.state ^= self.state << 17;
            let [first, ..] = self.state.to_be_bytes();
            *byte = first;
        }
        self.drawn += output.len();
        Ok(())
    }
}

struct FailingRandom;

impl RandomSource for FailingRandom {
    fn fill_bytes(&mut self, _output: &mut [u8]) -> Result<(), RandomError> {
        Err(RandomError::Unavailable)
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

fn stranger() -> Result<ParticipantId, IdentifierError> {
    ParticipantId::parse(format!("par_{:032x}", 0xdead_u32))
}

fn session_limits() -> SessionLimits {
    SessionLimits {
        participant_capacity: 4,
        pending_join_capacity: 2,
        session_lifetime: 60 * MINUTE,
        inactivity_timeout: 10 * MINUTE,
        join_request_timeout: 2 * MINUTE,
    }
}

fn chat_policy(history_capacity: usize) -> Result<ChatPolicy, SessionPolicyError> {
    ChatPolicy::new(ChatLimits {
        max_message_bytes: MAX_MESSAGE_BYTES,
        history_capacity,
    })
}

/// Generous budgets everywhere except chat messages, which allow
/// `messages` per minute.
fn rate_limiters(messages: u32) -> Result<RateLimiters, Box<dyn Error>> {
    let generous = RatePolicy::new(GENEROUS, MINUTE)?;
    let policies = RatePolicies {
        pin_attempts: generous,
        joins: generous,
        messages: RatePolicy::new(messages, MINUTE)?,
        websocket_connections: generous,
        uploads: generous,
        name_changes: generous,
        session_creates: generous,
    };
    let scopes = NonZeroUsize::new(64).ok_or("scope bound must be positive")?;
    Ok(RateLimiters::new(policies, scopes))
}

fn send(text: &str) -> ChatSend {
    ChatSend {
        content: MessageContent::new(text),
    }
}

fn code<T>(result: Result<T, DomainError>) -> Option<ErrorCode> {
    result.err().map(|error| error.code())
}

fn history_event(messages: Vec<ChatMessageSnapshot>) -> ServerEvent {
    ServerEvent::Chat(ChatEvent::History(ChatHistory { messages }))
}

fn retained(session: &Session) -> Vec<ChatMessageSnapshot> {
    session.chat_messages().cloned().collect()
}

struct Fixture {
    session: Session,
    pin: Pin,
    policy: ChatPolicy,
    limiters: RateLimiters,
    random: TestRandom,
    origin: Instant,
}

impl Fixture {
    fn new(history_capacity: usize, message_budget: u32) -> Result<Self, Box<dyn Error>> {
        let mut random = TestRandom::new();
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
        let created = Session::create(
            request,
            SessionPolicy::new(session_limits())?,
            &EmptyDirectory,
            &mut random,
            NOW,
        )?;
        Ok(Self {
            pin: created.pin().clone(),
            session: created.into_session(),
            policy: chat_policy(history_capacity)?,
            limiters: rate_limiters(message_budget)?,
            random,
            origin: Instant::now(),
        })
    }

    fn host(&self) -> ParticipantId {
        self.session.host_id().clone()
    }

    /// The trusted context of a message received `elapsed` after the origin.
    fn sender(&self, participant_id: &ParticipantId, elapsed: Duration) -> ChatSender {
        ChatSender {
            participant_id: participant_id.clone(),
            rate_scope: RateScope::Participant(participant_id.clone()),
            received_at: self.origin + elapsed,
        }
    }

    fn send_at(
        &mut self,
        participant_id: &ParticipantId,
        text: &str,
        now: Timestamp,
        elapsed: Duration,
    ) -> Result<ChatAccepted, DomainError> {
        let sender = self.sender(participant_id, elapsed);
        self.session.send_chat(
            &sender,
            &send(text),
            &self.policy,
            &mut self.limiters,
            &mut self.random,
            now,
        )
    }

    fn chat(
        &mut self,
        participant_id: &ParticipantId,
        text: &str,
        now: Timestamp,
    ) -> Result<ChatAccepted, DomainError> {
        self.send_at(participant_id, text, now, Duration::ZERO)
    }

    /// Admits a member on connection `n` through host approval.
    fn admit(&mut self, n: u8) -> Result<JoinApproved, Box<dyn Error>> {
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
        let requested = self.session.request_join(attempt, &mut self.random, NOW)?;
        let host = self.host();
        Ok(self
            .session
            .approve_join(&host, &requested.join_request_id, &mut self.random, NOW)?)
    }
}

#[test]
fn chat_policy_requires_positive_limits_and_bounds_content_in_bytes() -> TestResult {
    let policy = chat_policy(HISTORY)?;
    assert_eq!(policy.max_message_bytes().get(), MAX_MESSAGE_BYTES);
    assert_eq!(policy.history_capacity().get(), HISTORY);

    assert_eq!(
        ChatPolicy::new(ChatLimits {
            max_message_bytes: 0,
            history_capacity: HISTORY,
        }),
        Err(SessionPolicyError::NotPositive {
            field: "max_message_bytes",
        })
    );
    assert_eq!(
        ChatPolicy::new(ChatLimits {
            max_message_bytes: MAX_MESSAGE_BYTES,
            history_capacity: 0,
        }),
        Err(SessionPolicyError::NotPositive {
            field: "history_capacity",
        })
    );

    let check = |text: String| policy.validate_content(&MessageContent::new(text));
    assert_eq!(check(String::new()), Err(ChatError::EmptyMessage));
    assert_eq!(check("a".repeat(MAX_MESSAGE_BYTES)), Ok(()));
    assert_eq!(
        check("a".repeat(MAX_MESSAGE_BYTES + 1)),
        Err(ChatError::MessageTooLong)
    );
    // The limit counts UTF-8 bytes, not characters.
    assert_eq!(check("é".repeat(MAX_MESSAGE_BYTES / 2)), Ok(()));
    assert_eq!(
        check("é".repeat(MAX_MESSAGE_BYTES / 2 + 1)),
        Err(ChatError::MessageTooLong)
    );
    Ok(())
}

#[test]
fn accepted_messages_get_server_metadata_and_reach_every_participant() -> TestResult {
    let mut fixture = Fixture::new(HISTORY, GENEROUS)?;
    let guest = fixture.admit(GUEST)?.participant_id;
    let sender_name = fixture
        .session
        .participant(&guest)
        .ok_or("missing guest")?
        .display_name()
        .clone();
    assert_eq!(sender_name.as_str(), GUEST_NAME);

    let later = at(MINUTE);
    let accepted = fixture.chat(&guest, "hello", later)?;
    assert!(accepted.message_id.as_str().starts_with("msg_"));

    let expected = ChatMessageSnapshot {
        message_id: accepted.message_id.clone(),
        sender_id: guest,
        sender_name,
        content: MessageContent::new("hello"),
        server_timestamp: later,
        sequence: 1,
    };
    assert_eq!(
        accepted.deliveries,
        vec![Delivery {
            recipient: Recipient::Participants,
            request_id: None,
            event: ServerEvent::Chat(ChatEvent::Sent(expected.clone())),
        }]
    );
    assert_eq!(retained(&fixture.session), vec![expected]);
    // A message is participant activity.
    assert_eq!(fixture.session.last_activity_at(), later);
    Ok(())
}

#[test]
fn messages_are_ordered_by_server_timestamp_then_sequence() -> TestResult {
    let mut fixture = Fixture::new(10, GENEROUS)?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?.participant_id;
    let first = at(SECOND);
    let last = at(2 * SECOND);

    let ids = vec![
        fixture.chat(&host, "one", first)?.message_id,
        // Equal timestamps are ordered by sequence.
        fixture.chat(&guest, "two", first)?.message_id,
        // A wall clock that steps backward reuses the newest timestamp.
        fixture.chat(&host, "three", NOW)?.message_id,
        fixture.chat(&guest, "four", last)?.message_id,
    ];

    let messages = retained(&fixture.session);
    let order: Vec<(Timestamp, u64)> = messages
        .iter()
        .map(|message| (message.server_timestamp, message.sequence))
        .collect();
    assert_eq!(order, vec![(first, 1), (first, 2), (first, 3), (last, 4)]);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, order);

    let stored: Vec<_> = messages
        .into_iter()
        .map(|message| message.message_id)
        .collect();
    assert_eq!(stored, ids);
    assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len());
    Ok(())
}

#[test]
fn history_keeps_the_newest_messages_and_announces_evictions() -> TestResult {
    let mut fixture = Fixture::new(2, GENEROUS)?;
    let host = fixture.host();

    let first = fixture.chat(&host, "one", NOW)?;
    let second = fixture.chat(&host, "two", NOW)?;
    assert_eq!(first.deliveries.len(), 1);
    assert_eq!(second.deliveries.len(), 1);

    let third = fixture.chat(&host, "three", NOW)?;
    let [sent, deleted] = third.deliveries.as_slice() else {
        return Err("expected chat.sent then chat.deleted".into());
    };
    assert!(matches!(
        &sent.event,
        ServerEvent::Chat(ChatEvent::Sent(message)) if message.message_id == third.message_id
    ));
    assert_eq!(
        deleted,
        &Delivery {
            recipient: Recipient::Participants,
            request_id: None,
            event: ServerEvent::Chat(ChatEvent::Deleted(ChatDeleted {
                message_ids: vec![first.message_id],
            })),
        }
    );

    let kept: Vec<_> = fixture
        .session
        .chat_messages()
        .map(|message| (message.message_id.clone(), message.sequence))
        .collect();
    assert_eq!(kept, vec![(second.message_id, 2), (third.message_id, 3)]);
    Ok(())
}

#[test]
fn invalid_submissions_change_nothing() -> TestResult {
    let mut fixture = Fixture::new(HISTORY, 1)?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?.participant_id;
    // The host spends its only message; the guest's budget is untouched.
    fixture.chat(&host, "hi", NOW)?;

    let cases = [
        (guest.clone(), String::new(), ErrorCode::EmptyMessage),
        (
            guest.clone(),
            "a".repeat(MAX_MESSAGE_BYTES + 1),
            ErrorCode::MessageTooLong,
        ),
        (
            stranger()?,
            "hello".into(),
            ErrorCode::InvalidReconnectState,
        ),
        (host, "again".into(), ErrorCode::RateLimited),
    ];
    for (sender, text, expected) in cases {
        let session_before = fixture.session.clone();
        let limiters_before = fixture.limiters.clone();
        let drawn_before = fixture.random.drawn;

        assert_eq!(
            code(fixture.chat(&sender, &text, at(SECOND))),
            Some(expected)
        );
        assert_eq!(fixture.session, session_before);
        assert_eq!(fixture.limiters, limiters_before);
        assert_eq!(fixture.random.drawn, drawn_before);
    }

    // Rejected content spent none of the guest's budget.
    fixture.chat(&guest, "ok", at(SECOND))?;
    let sequences: Vec<u64> = fixture
        .session
        .chat_messages()
        .map(|message| message.sequence)
        .collect();
    assert_eq!(sequences, vec![1, 2]);
    Ok(())
}

#[test]
fn message_budgets_refill_and_are_independent_per_scope() -> TestResult {
    let mut fixture = Fixture::new(HISTORY, 2)?;
    let host = fixture.host();
    let guest = fixture.admit(GUEST)?.participant_id;

    fixture.send_at(&host, "a", NOW, Duration::ZERO)?;
    fixture.send_at(&host, "b", NOW, Duration::ZERO)?;
    let limited = fixture.send_at(&host, "c", NOW, Duration::ZERO);
    assert_eq!(
        limited.as_ref().err().map(DomainError::code),
        Some(ErrorCode::RateLimited)
    );
    assert_eq!(
        limited.err().and_then(|error| error.retry_after()),
        Some(MINUTE)
    );

    // Another participant pays from its own budget.
    fixture.send_at(&guest, "d", NOW, Duration::ZERO)?;
    // One message returns to the host after the refill interval.
    fixture.send_at(&host, "c", NOW, MINUTE)?;
    assert_eq!(
        code(fixture.send_at(&host, "e", NOW, MINUTE)),
        Some(ErrorCode::RateLimited)
    );
    Ok(())
}

#[test]
fn random_failure_allocates_and_spends_nothing() -> TestResult {
    let mut fixture = Fixture::new(HISTORY, 1)?;
    let host = fixture.host();
    let session_before = fixture.session.clone();
    let limiters_before = fixture.limiters.clone();

    let sender = fixture.sender(&host, Duration::ZERO);
    let result = fixture.session.send_chat(
        &sender,
        &send("hi"),
        &fixture.policy,
        &mut fixture.limiters,
        &mut FailingRandom,
        NOW,
    );
    assert_eq!(code(result), Some(ErrorCode::Internal));
    assert_eq!(fixture.session, session_before);
    assert_eq!(fixture.limiters, limiters_before);

    // The unspent budget still admits the message.
    fixture.chat(&host, "hi", NOW)?;
    Ok(())
}

#[test]
fn expired_or_ended_sessions_reject_chat_and_delete_history() -> TestResult {
    let mut fixture = Fixture::new(HISTORY, GENEROUS)?;
    let host = fixture.host();
    fixture.chat(&host, "before", NOW)?;

    // Past the deadline, chat fails even before the expiry sweep runs.
    let deadline = fixture.session.expires_at();
    let before = fixture.session.clone();
    assert_eq!(
        code(fixture.chat(&host, "late", deadline)),
        Some(ErrorCode::SessionClosed)
    );
    assert_eq!(fixture.session, before);

    let plan = fixture
        .session
        .expire(deadline)
        .ok_or("session should expire")?;
    assert_eq!(plan.reason, CloseReason::Expired);
    assert!(retained(&fixture.session).is_empty());
    assert_eq!(
        code(fixture.session.chat_history_event(&host)),
        Some(ErrorCode::SessionClosed)
    );

    let mut fixture = Fixture::new(HISTORY, GENEROUS)?;
    let host = fixture.host();
    fixture.chat(&host, "bye", NOW)?;
    let plan = fixture.session.close(&host)?;
    assert_eq!(plan.reason, CloseReason::HostClosed);
    assert!(retained(&fixture.session).is_empty());
    assert_eq!(
        code(fixture.chat(&host, "more", NOW)),
        Some(ErrorCode::SessionClosed)
    );
    Ok(())
}

#[test]
fn joining_and_reconnecting_participants_receive_the_current_history() -> TestResult {
    let mut fixture = Fixture::new(HISTORY, GENEROUS)?;
    let host = fixture.host();
    fixture.chat(&host, "one", NOW)?;
    fixture.chat(&host, "two", NOW)?;

    let approved = fixture.admit(GUEST)?;
    let guest = approved.participant_id.clone();
    let current = retained(&fixture.session);
    assert_eq!(current.len(), 2);
    assert_eq!(approved.history, history_event(current));
    assert_eq!(
        fixture.session.chat_history_event(&guest)?,
        approved.history
    );
    assert_eq!(
        code(fixture.session.chat_history_event(&stranger()?)),
        Some(ErrorCode::InvalidReconnectState)
    );

    // A participant in its grace period misses live broadcasts and catches
    // up when it reconnects.
    let credential = fixture
        .session
        .issue_reconnect_credential(&guest, &mut fixture.random)?;
    let policy = ReconnectPolicy::new(ReconnectLimits {
        grace_period: MINUTE,
        lapsed_identity_lifetime: MINUTE,
        restore_role_and_name: true,
    })?;
    let disconnected = fixture
        .session
        .disconnect(&connection(GUEST)?, &policy, NOW);
    assert!(matches!(
        disconnected,
        Some(Disconnection::GracePeriod { .. })
    ));
    fixture.chat(&host, "three", NOW)?;

    let reconnection = fixture.session.reconnect(
        &SessionReconnect {
            realm: Realm::LocalNetwork,
            reconnect_credential: credential,
        },
        connection(3)?,
        &policy,
        &mut fixture.random,
        at(SECOND),
    )?;
    assert!(reconnection.restored);
    let current = retained(&fixture.session);
    assert_eq!(current.len(), 3);
    assert_eq!(reconnection.history, history_event(current));
    Ok(())
}

#[test]
fn diagnostics_never_show_message_text() -> TestResult {
    let mut fixture = Fixture::new(HISTORY, GENEROUS)?;
    let host = fixture.host();
    let accepted = fixture.chat(&host, SENTINEL, NOW)?;

    assert!(!format!("{:?}", fixture.session).contains(SENTINEL));
    assert!(!format!("{accepted:?}").contains(SENTINEL));
    let history = fixture.session.chat_history_event(&host)?;
    assert!(!format!("{history:?}").contains(SENTINEL));
    Ok(())
}
