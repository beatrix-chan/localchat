//! Session registry tests.

use super::{
    Committed, ConnectionUpdate, Effects, RegistryError, RegistryOptions, SessionRegistry,
    SessionSubscription, SubscriptionError, DEFAULT_BROADCAST_CAPACITY, MAX_BROADCAST_CAPACITY,
};
use crate::config::ValidatedConfig;
use skeleton_core::protocol::catalog::{EventType, SessionScope};
use skeleton_core::protocol::chat::{ChatCommand, ChatSend, MessageContent};
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{
    JoinDecision, SessionCapabilities, SessionClose, SessionCommand, SessionCreate, SessionEvent,
    SessionJoin,
};
use skeleton_core::protocol::system::{ServerShutdown, SystemEvent};
use skeleton_core::{
    prepare_create, CleanupAction, ClientEvent, CommandContext, CommandDispatcher,
    ConnectionBinding, ConnectionId, Delivery, DomainError, Envelope, ErrorCode, IdentifierError,
    NamePolicy, ParticipantId, Pin, RandomError, RandomSource, RateLimiters, RateScope, Realm,
    Recipient, RequestId, ServerEnvelope, ServerEvent, Session, SessionError, SessionId, Timestamp,
};
use std::error::Error;
use std::num::NonZeroUsize;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn Error>>;

const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const HOST_NAME: &str = "calm-otter-07";
const GUEST_NAME: &str = "brave-heron-11";
const WAIT: Duration = Duration::from_secs(10);

/// An endless xorshift byte stream.
struct TestRandom(u64);

impl RandomSource for TestRandom {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        for byte in output.iter_mut() {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            let [first, ..] = self.0.to_be_bytes();
            *byte = first;
        }
        Ok(())
    }
}

fn connection(n: u8) -> Result<ConnectionId, IdentifierError> {
    ConnectionId::parse(format!("con_{n:032x}"))
}

fn request(n: u64) -> Result<RequestId, IdentifierError> {
    RequestId::parse(format!("req_{n:032x}"))
}

fn code<T>(result: Result<T, DomainError>) -> Option<ErrorCode> {
    result.err().map(|error| error.code())
}

/// A server-initiated event for `connection_id` whose correlation encodes
/// `marker`, so tests can see the order events were produced in.
fn marker(connection_id: &ConnectionId, marker: u64) -> Result<Delivery, IdentifierError> {
    Ok(Delivery {
        recipient: Recipient::Connection(connection_id.clone()),
        request_id: Some(request(marker)?),
        event: ServerEvent::System(SystemEvent::ServerShutdown(ServerShutdown {})),
    })
}

/// One simulated connection that applies its updates the way a transport
/// adapter does.
struct Client {
    connection_id: ConnectionId,
    binding: ConnectionBinding,
    subscription: Option<SessionSubscription>,
    updates: Vec<ConnectionUpdate>,
}

impl Client {
    fn new(n: u8) -> Result<Self, IdentifierError> {
        Ok(Self {
            connection_id: connection(n)?,
            binding: ConnectionBinding::Unbound,
            subscription: None,
            updates: Vec::new(),
        })
    }

    /// Reads every pending update and applies binding changes. A closed
    /// subscription is dropped.
    fn drain(&mut self) -> Result<(), SubscriptionError> {
        let Some(subscription) = self.subscription.as_mut() else {
            return Ok(());
        };
        let closed = loop {
            match subscription.try_recv() {
                Ok(Some(update)) => {
                    match &update {
                        ConnectionUpdate::Bind { binding, .. } => self.binding = binding.clone(),
                        ConnectionUpdate::Detach { .. } => {
                            self.binding = ConnectionBinding::Unbound
                        }
                        ConnectionUpdate::Event { .. } => {}
                    }
                    self.updates.push(update);
                }
                Ok(None) => break false,
                Err(SubscriptionError::Closed) => break true,
                Err(error) => return Err(error),
            }
        };
        if closed {
            self.subscription = None;
        }
        Ok(())
    }

    /// The envelopes received so far, with their sequence numbers.
    fn events(&self) -> Vec<(u64, &ServerEnvelope)> {
        self.updates
            .iter()
            .filter_map(|update| match update {
                ConnectionUpdate::Event { sequence, envelope } => Some((*sequence, envelope)),
                ConnectionUpdate::Bind { .. } | ConnectionUpdate::Detach { .. } => None,
            })
            .collect()
    }

    /// The first received envelope of `event_type`.
    fn event(&self, event_type: EventType) -> Result<&ServerEnvelope, Box<dyn Error>> {
        self.events()
            .into_iter()
            .map(|(_, envelope)| envelope)
            .find(|envelope| envelope.event_type() == event_type)
            .ok_or_else(|| format!("expected {event_type}").into())
    }

    fn participant_id(&self) -> Result<ParticipantId, Box<dyn Error>> {
        self.binding
            .participant_id()
            .cloned()
            .ok_or_else(|| "expected an admitted participant".into())
    }
}

/// A created session as its host sees it.
struct Hosted {
    session_id: SessionId,
    pin: Pin,
}

/// A registry with the Core dispatcher and the server's rate limiters.
struct Harness {
    registry: SessionRegistry,
    dispatcher: CommandDispatcher,
    limiters: RateLimiters,
    random: TestRandom,
    request_ids: TestRandom,
    last_request: Option<RequestId>,
    received_at: Instant,
}

impl Harness {
    fn new(realm: Realm, options: RegistryOptions) -> Result<Self, Box<dyn Error>> {
        let config = ValidatedConfig::from_lookup(realm, &|_| None)?;
        let limits = config.limits();
        Ok(Self {
            registry: SessionRegistry::new(realm, options),
            dispatcher: CommandDispatcher::new(
                realm,
                limits.command_policies(),
                config.capabilities(),
            ),
            limiters: RateLimiters::new(limits.rate_policies(), limits.rate_limit_scopes()),
            random: TestRandom(0x9e37_79b9_7f4a_7c15),
            request_ids: TestRandom(0x2545_f491_4f6c_dd1d),
            last_request: None,
            received_at: Instant::now(),
        })
    }

    fn local() -> Result<Self, Box<dyn Error>> {
        Self::new(Realm::LocalNetwork, RegistryOptions::for_tests())
    }

    fn realm(&self) -> Realm {
        self.registry.realm()
    }

    /// The trusted context a transport builds for `client`.
    fn context(&self, client: &Client) -> CommandContext {
        CommandContext {
            realm: self.realm(),
            connection_id: client.connection_id.clone(),
            binding: client.binding.clone(),
            peer_scope: RateScope::Connection(client.connection_id.clone()),
            received_at: self.received_at,
            now: NOW,
        }
    }

    /// Sends `event` from `client` with `context`, addressing the
    /// connection's own session where the catalog allows one, and keeps any
    /// subscription the command returns.
    fn send_with(
        &mut self,
        client: &mut Client,
        context: &CommandContext,
        event: impl Into<ClientEvent>,
    ) -> Result<Committed, DomainError> {
        let event = event.into();
        let session = match event.event_type().session_scope() {
            SessionScope::Absent => None,
            SessionScope::Required | SessionScope::Optional => {
                context.binding.session_id().cloned()
            }
        };
        let request_id = RequestId::generate(&mut self.request_ids)?;
        self.last_request = Some(request_id.clone());
        let envelope = Envelope::new(session, Some(request_id), event)?;
        let Self {
            registry,
            dispatcher,
            limiters,
            random,
            ..
        } = self;
        let mut committed = registry.execute(context.realm, |store| {
            dispatcher.handle(store, limiters, random, context, envelope)
        })?;
        if let Some(subscription) = committed.subscription.take() {
            client.subscription = Some(subscription);
        }
        Ok(committed)
    }

    fn send(
        &mut self,
        client: &mut Client,
        event: impl Into<ClientEvent>,
    ) -> Result<Committed, DomainError> {
        let context = self.context(client);
        self.send_with(client, &context, event)
    }

    fn last_request(&self) -> Result<RequestId, Box<dyn Error>> {
        self.last_request
            .clone()
            .ok_or_else(|| "no command was sent".into())
    }

    fn create(&mut self, host: &mut Client) -> Result<Hosted, Box<dyn Error>> {
        let create = SessionCommand::Create(SessionCreate {
            realm: self.realm(),
            display_name: RequestedDisplayName::new(HOST_NAME),
        });
        let committed = self.send(host, create)?;
        host.drain()?;
        let created = host.event(EventType::SessionCreated)?;
        let ServerEvent::Session(SessionEvent::Created(created)) = created.event() else {
            return Err("expected session.created".into());
        };
        Ok(Hosted {
            session_id: committed.session_id,
            pin: created.pin.clone(),
        })
    }

    fn join(&mut self, guest: &mut Client, pin: &Pin) -> Result<Committed, DomainError> {
        let join = SessionCommand::Join(SessionJoin {
            realm: self.realm(),
            pin: pin.clone(),
            display_name: RequestedDisplayName::new(GUEST_NAME),
        });
        self.send(guest, join)
    }

    /// Admits `guest` through `host`'s approval.
    fn admit(&mut self, host: &mut Client, guest: &mut Client, pin: &Pin) -> TestResult {
        self.join(guest, pin)?;
        guest.drain()?;
        let pending = guest.event(EventType::SessionJoinPending)?;
        let ServerEvent::Session(SessionEvent::JoinPending(pending)) = pending.event() else {
            return Err("expected session.join_pending".into());
        };
        let approve = SessionCommand::ApproveJoin(JoinDecision {
            join_request_id: pending.join_request_id.clone(),
        });
        self.send(host, approve)?;
        host.drain()?;
        guest.drain()?;
        Ok(())
    }

    /// Publishes one marker event for `connection_id` through `apply`.
    fn publish_marker(
        &self,
        session_id: &SessionId,
        connection_id: &ConnectionId,
        value: u64,
    ) -> Result<Committed, Box<dyn Error>> {
        let delivery = marker(connection_id, value)?;
        Ok(self
            .registry
            .apply(self.realm(), session_id, |_| vec![delivery].into())?)
    }
}

fn chat(text: &str) -> ClientEvent {
    ChatCommand::Send(ChatSend {
        content: MessageContent::new(text),
    })
    .into()
}

fn close() -> ClientEvent {
    SessionCommand::Close(SessionClose {}).into()
}

/// Asserts that `updates` have strictly increasing sequence numbers.
fn assert_increasing(updates: &[ConnectionUpdate]) {
    let sequences: Vec<u64> = updates.iter().map(ConnectionUpdate::sequence).collect();
    assert!(
        sequences.windows(2).all(|pair| pair[0] < pair[1]),
        "{sequences:?}"
    );
}

#[test]
fn options_bound_the_broadcast_capacity() {
    assert_eq!(
        RegistryOptions::for_tests().broadcast_capacity(),
        DEFAULT_BROADCAST_CAPACITY
    );
    for invalid in [0, MAX_BROADCAST_CAPACITY + 1] {
        assert!(
            RegistryOptions::new(invalid, RegistryOptions::for_tests().max_sessions()).is_err(),
            "{invalid}"
        );
    }
    for valid in [1, MAX_BROADCAST_CAPACITY] {
        assert_eq!(
            RegistryOptions::new(valid, RegistryOptions::for_tests().max_sessions())
                .map(|options| options.broadcast_capacity()),
            Ok(valid)
        );
    }
}

#[test]
fn registry_types_can_be_shared_across_tasks() {
    fn shareable<T: Send + Sync>() {}
    fn sendable<T: Send>() {}
    shareable::<SessionRegistry>();
    sendable::<SessionSubscription>();
    sendable::<Committed>();
}

#[test]
fn commands_publish_bindings_then_correlated_events() -> TestResult {
    let mut harness = Harness::local()?;
    let mut host = Client::new(1)?;
    let mut guest = Client::new(2)?;

    let create = SessionCommand::Create(SessionCreate {
        realm: harness.realm(),
        display_name: RequestedDisplayName::new(HOST_NAME),
    });
    let committed = harness.send(&mut host, create)?;
    let create_request = harness.last_request()?;
    assert_eq!((committed.published, committed.last_sequence), (2, 2));
    assert!(host.subscription.is_some());
    host.drain()?;
    let [ConnectionUpdate::Bind {
        sequence: 1,
        binding,
    }, ConnectionUpdate::Event {
        sequence: 2,
        envelope,
    }] = host.updates.as_slice()
    else {
        return Err(format!("unexpected updates {:?}", host.updates).into());
    };
    assert_eq!(
        binding.session_id(),
        Some(&committed.session_id),
        "host is bound before its response"
    );
    assert_eq!(envelope.event_type(), EventType::SessionCreated);
    assert_eq!(envelope.request_id(), Some(&create_request));
    let ServerEvent::Session(SessionEvent::Created(created)) = envelope.event() else {
        return Err("expected session.created".into());
    };
    let pin = created.pin.clone();

    harness.join(&mut guest, &pin)?;
    let join_request = harness.last_request()?;
    guest.drain()?;
    host.drain()?;
    assert_eq!(
        guest.binding,
        ConnectionBinding::PendingJoin {
            session_id: committed.session_id.clone()
        }
    );
    let pending = guest.event(EventType::SessionJoinPending)?;
    assert_eq!(pending.request_id(), Some(&join_request));
    assert_eq!(pending.session(), None, "requesters learn no session id");
    let request = host.event(EventType::SessionJoinRequest)?;
    assert_eq!(request.request_id(), None);

    let ServerEvent::Session(SessionEvent::JoinPending(pending)) = pending.event() else {
        return Err("expected session.join_pending".into());
    };
    let approve = SessionCommand::ApproveJoin(JoinDecision {
        join_request_id: pending.join_request_id.clone(),
    });
    harness.send(&mut host, approve)?;
    guest.drain()?;
    host.drain()?;
    assert_eq!(guest.binding.session_id(), Some(&committed.session_id));
    assert!(guest.binding.participant_id().is_some());
    let joined = guest.event(EventType::SessionJoined)?;
    assert_eq!(
        joined.request_id(),
        Some(&join_request),
        "the outcome answers the guest's own join"
    );
    guest.event(EventType::ChatHistory)?;

    harness.send(&mut guest, chat("hello"))?;
    let chat_request = harness.last_request()?;
    guest.drain()?;
    host.drain()?;
    let (guest_sequence, guest_copy) = *guest.events().last().ok_or("expected the guest's copy")?;
    let (host_sequence, host_copy) = *host.events().last().ok_or("expected the host's copy")?;
    assert_eq!(guest_copy.event_type(), EventType::ChatSent);
    assert_eq!(guest_copy.request_id(), Some(&chat_request));
    assert_eq!(host_copy.event_type(), EventType::ChatSent);
    assert_eq!(host_copy.request_id(), None);
    assert_eq!(guest_copy.event(), host_copy.event());
    assert_eq!(guest_sequence, host_sequence, "one update, two views");

    assert_increasing(&host.updates);
    assert_increasing(&guest.updates);
    Ok(())
}

#[test]
fn same_session_transitions_are_atomic_and_strictly_sequenced() -> TestResult {
    const THREADS: u64 = 8;
    const ROUNDS: u64 = 25;
    let options = RegistryOptions::new(1024, RegistryOptions::for_tests().max_sessions())?;
    let mut harness = Harness::new(Realm::LocalNetwork, options)?;
    let mut host = Client::new(1)?;
    let hosted = harness.create(&mut host)?;
    let before = host.updates.len();
    let realm = harness.realm();
    let registry = &harness.registry;
    let start = NOW.as_unix_millis();

    thread::scope(|scope| {
        let workers: Vec<_> = (0..THREADS)
            .map(|_| {
                let session_id = &hosted.session_id;
                let host_connection = &host.connection_id;
                scope.spawn(move || -> Result<(), RegistryError> {
                    for _ in 0..ROUNDS {
                        registry.apply(realm, session_id, |session| {
                            // A read-modify-write that loses updates unless
                            // the session lock covers the whole transition.
                            let seen = session.last_activity_at().as_unix_millis();
                            thread::yield_now();
                            let next = seen + 1;
                            session.record_activity(Timestamp::from_unix_millis(next));
                            marker(host_connection, next)
                                .map(|delivery| Effects::from(vec![delivery]))
                                .unwrap_or_default()
                        })?;
                    }
                    Ok(())
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().map_err(|_| "worker panicked"))
            .collect::<Result<Vec<_>, _>>()
    })?
    .into_iter()
    .collect::<Result<Vec<()>, _>>()?;

    let total = THREADS * ROUNDS;
    let last_activity = harness
        .registry
        .inspect(realm, &hosted.session_id, |session| {
            session.last_activity_at().as_unix_millis()
        })?;
    assert_eq!(last_activity, start + total, "no transition was lost");

    host.drain()?;
    let published = host.updates.get(before..).ok_or("missing updates")?;
    assert_eq!(published.len(), usize::try_from(total)?);
    for (offset, update) in (1..).zip(published) {
        let ConnectionUpdate::Event { sequence, envelope } = update else {
            return Err("expected an event".into());
        };
        assert_eq!(*sequence, 2 + offset, "contiguous sequence numbers");
        assert_eq!(
            envelope.request_id(),
            Some(&request(start + offset)?),
            "updates are published in the order the state changed"
        );
    }
    Ok(())
}

#[test]
fn transitions_on_different_sessions_do_not_wait_for_each_other() -> TestResult {
    let mut harness = Harness::local()?;
    let mut first_host = Client::new(1)?;
    let mut second_host = Client::new(2)?;
    let first = harness.create(&mut first_host)?;
    let second = harness.create(&mut second_host)?;
    let realm = harness.realm();
    let mut guest = Client::new(3)?;
    let join_context = harness.context(&guest);
    let join = Envelope::new(
        None,
        Some(request(1)?),
        ClientEvent::from(SessionCommand::Join(SessionJoin {
            realm,
            pin: second.pin.clone(),
            display_name: RequestedDisplayName::new(GUEST_NAME),
        })),
    )?;
    let second_marker = marker(&second_host.connection_id, 7)?;
    let Harness {
        registry,
        dispatcher,
        limiters,
        random,
        ..
    } = &mut harness;
    let registry: &SessionRegistry = registry;
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel();

    let subscription = thread::scope(|scope| -> Result<_, Box<dyn Error + Send + Sync>> {
        let blocker = scope.spawn(|| {
            registry.apply(realm, &first.session_id, move |_| {
                // Hold the first session's lock until released.
                let _ = entered_tx.send(());
                let _ = release_rx.recv_timeout(WAIT);
                Effects::default()
            })
        });
        entered_rx.recv_timeout(WAIT)?;

        let other = scope.spawn(|| {
            let applied = registry.apply(realm, &second.session_id, |_| vec![second_marker].into());
            let joined = registry.execute(realm, |store| {
                dispatcher.handle(store, limiters, random, &join_context, join)
            });
            let ids = registry.session_ids();
            let _ = done_tx.send(());
            (applied, joined, ids)
        });
        let finished = done_rx.recv_timeout(WAIT);
        let _ = release_tx.send(());
        let blocked = blocker.join().map_err(|_| "blocker panicked")?;
        let (applied, joined, ids) = other.join().map_err(|_| "worker panicked")?;
        finished.map_err(|_| "the second session waited for the first")?;
        blocked?;
        applied?;
        assert_eq!(ids.len(), 2);
        Ok(joined.map_err(|error| error.to_string())?.subscription)
    })
    .map_err(|error| error.to_string())?;

    guest.subscription = subscription;
    guest.drain()?;
    second_host.drain()?;
    assert_eq!(
        guest.binding,
        ConnectionBinding::PendingJoin {
            session_id: second.session_id.clone()
        }
    );
    second_host.event(EventType::ServerShutdown)?;
    second_host.event(EventType::SessionJoinRequest)?;
    first_host.drain()?;
    assert_eq!(first_host.events().len(), 1, "only session.created");
    Ok(())
}

#[test]
fn lagging_subscribers_are_detected_and_resynchronize() -> TestResult {
    let mut harness = Harness::new(
        Realm::LocalNetwork,
        RegistryOptions::new(4, RegistryOptions::for_tests().max_sessions())?,
    )?;
    let mut host = Client::new(1)?;
    let create = SessionCommand::Create(SessionCreate {
        realm: harness.realm(),
        display_name: RequestedDisplayName::new(HOST_NAME),
    });
    let session_id = harness.send(&mut host, create)?.session_id;
    let host_connection = host.connection_id.clone();

    // Two updates from creation plus ten more overflow a buffer of four.
    for value in 0..10 {
        let committed = harness.publish_marker(&session_id, &host_connection, value)?;
        assert_eq!(committed.published, 1, "publishing never waits");
    }
    let subscription = host
        .subscription
        .as_mut()
        .ok_or("expected a subscription")?;
    assert_eq!(
        subscription.try_recv(),
        Err(SubscriptionError::Lagged { skipped: 8 })
    );
    assert_eq!(
        subscription.try_recv(),
        Err(SubscriptionError::Lagged { skipped: 8 }),
        "a lagged subscription stays unusable"
    );
    assert_eq!(
        code::<()>(Err(SubscriptionError::Lagged { skipped: 8 }.into())),
        Some(ErrorCode::BroadcastLagged)
    );

    let resync = harness
        .registry
        .resync(harness.realm(), &session_id, &host_connection)?;
    assert_eq!(resync.sequence, 12);
    let ConnectionBinding::Participant {
        session_id: bound, ..
    } = &resync.binding
    else {
        return Err("expected the host's participant binding".into());
    };
    assert_eq!(bound, &session_id);
    let types: Vec<EventType> = resync.events.iter().map(Envelope::event_type).collect();
    assert_eq!(types, [EventType::SessionSnapshot, EventType::ChatHistory]);
    assert!(resync
        .events
        .iter()
        .all(|envelope| envelope.request_id().is_none()));

    let mut replacement = resync.subscription.ok_or("expected a subscription")?;
    assert_eq!(replacement.try_recv(), Ok(None));
    harness.publish_marker(&session_id, &host_connection, 99)?;
    let next = replacement.try_recv()?.ok_or("expected the next update")?;
    assert_eq!(next.sequence(), 13, "no gap after the snapshot");
    Ok(())
}

#[test]
fn resync_reports_pending_and_detached_connections() -> TestResult {
    let mut harness = Harness::local()?;
    let mut host = Client::new(1)?;
    let mut guest = Client::new(2)?;
    let hosted = harness.create(&mut host)?;
    harness.join(&mut guest, &hosted.pin)?;
    guest.drain()?;

    let realm = harness.realm();
    let pending = harness
        .registry
        .resync(realm, &hosted.session_id, &guest.connection_id)?;
    assert_eq!(
        pending.binding,
        ConnectionBinding::PendingJoin {
            session_id: hosted.session_id.clone()
        }
    );
    assert!(pending.events.is_empty());
    assert!(pending.subscription.is_some());

    let ServerEvent::Session(SessionEvent::JoinPending(request)) =
        guest.event(EventType::SessionJoinPending)?.event()
    else {
        return Err("expected session.join_pending".into());
    };
    let reject = SessionCommand::RejectJoin(JoinDecision {
        join_request_id: request.join_request_id.clone(),
    });
    harness.send(&mut host, reject)?;
    guest.drain()?;
    assert!(matches!(
        guest.updates.last(),
        Some(ConnectionUpdate::Detach { .. })
    ));
    assert!(guest.subscription.is_none(), "detached subscriptions close");

    let detached = harness
        .registry
        .resync(realm, &hosted.session_id, &guest.connection_id)?;
    assert_eq!(detached.binding, ConnectionBinding::Unbound);
    assert!(detached.events.is_empty());
    assert!(detached.subscription.is_none());
    Ok(())
}

#[test]
fn realm_mismatch_is_indistinguishable_from_an_unknown_session() -> TestResult {
    let mut local = Harness::local()?;
    let mut hosted = Harness::new(Realm::HostedWeb, RegistryOptions::for_tests())?;
    let mut host = Client::new(1)?;
    let session = local.create(&mut host)?;
    let id = &session.session_id;
    let unknown = SessionId::parse(format!("ses_{:032x}", u128::MAX))?;
    let before = local
        .registry
        .inspect(Realm::LocalNetwork, id, Session::clone)?;
    let unavailable = Err(RegistryError::SessionUnavailable);

    let lookups = [
        (&local.registry, Realm::HostedWeb, id),
        (&local.registry, Realm::LocalNetwork, &unknown),
        (&hosted.registry, Realm::HostedWeb, id),
        (&hosted.registry, Realm::LocalNetwork, id),
    ];
    for (registry, realm, session_id) in lookups {
        let mut ran = false;
        let applied = registry.apply(realm, session_id, |_| {
            ran = true;
            Effects::default()
        });
        assert_eq!(applied.map(|committed| committed.published), unavailable);
        assert!(!ran, "no session was touched");
        assert_eq!(registry.inspect(realm, session_id, |_| 0), unavailable);
        assert_eq!(
            registry
                .resync(realm, session_id, &host.connection_id)
                .map(|resync| resync.sequence),
            unavailable
        );
    }

    // The command path fails before any lookup.
    let mut ran = false;
    let foreign = local.registry.execute(Realm::HostedWeb, |_| {
        ran = true;
        Err(SessionError::Closed.into())
    });
    assert_eq!(code(foreign), Some(ErrorCode::RealmMismatch));
    assert!(!ran);

    // A local PIN finds nothing in the hosted registry, exactly like a PIN
    // that matches no session at all.
    let mut visitor = Client::new(2)?;
    assert_eq!(
        code(hosted.join(&mut visitor, &session.pin)),
        Some(ErrorCode::SessionUnavailable)
    );
    let mut stranger = Client::new(3)?;
    let wrong = Pin::new(if session.pin.expose_secret() == "000000" {
        "000001"
    } else {
        "000000"
    })?;
    assert_eq!(
        code(local.join(&mut stranger, &wrong)),
        Some(ErrorCode::SessionUnavailable)
    );
    assert!(hosted.registry.is_empty());

    // A session of the other realm cannot be stored.
    let policy = local.dispatcher.policies().sessions;
    let foreign_create = SessionCreate {
        realm: Realm::HostedWeb,
        display_name: RequestedDisplayName::new(HOST_NAME),
    };
    let foreign_host = connection(9)?;
    let mut random = TestRandom(7);
    let stored = local.registry.execute(Realm::LocalNetwork, |store| {
        skeleton_core::SessionStore::insert_with(store, |directory| {
            let request = prepare_create(
                Realm::HostedWeb,
                SessionCapabilities::default(),
                &foreign_create,
                foreign_host,
                &NamePolicy::DEFAULT,
            )?;
            let created = Session::create(request, policy, directory, &mut random, NOW)?;
            Ok((created.into_session(), ()))
        })?;
        Err(SessionError::Closed.into())
    });
    assert_eq!(code(stored), Some(ErrorCode::RealmMismatch));

    assert_eq!(local.registry.session_ids(), std::slice::from_ref(id));
    let after = local
        .registry
        .inspect(Realm::LocalNetwork, id, Session::clone)?;
    assert_eq!(after, before, "the local session is unchanged");
    let subscription = host
        .subscription
        .as_mut()
        .ok_or("expected a subscription")?;
    assert_eq!(subscription.try_recv(), Ok(None), "nothing was published");
    Ok(())
}

#[test]
fn closing_a_session_removes_all_state_and_rejects_later_operations() -> TestResult {
    let mut harness = Harness::local()?;
    let mut host = Client::new(1)?;
    let mut guest = Client::new(2)?;
    let hosted = harness.create(&mut host)?;
    harness.admit(&mut host, &mut guest, &hosted.pin)?;
    harness.send(&mut guest, chat("before the end"))?;
    host.drain()?;
    guest.drain()?;
    let host_id = host.participant_id()?;
    let guest_id = guest.participant_id()?;
    let entry = harness
        .registry
        .read_map()
        .get(&hosted.session_id)
        .map(Arc::downgrade)
        .ok_or("expected a stored entry")?;
    let stale_guest = harness.context(&guest);

    let committed = harness.send(&mut host, close())?;
    assert!(committed.removed);
    let mut revoked: Vec<&ParticipantId> = committed
        .cleanup
        .iter()
        .filter_map(|step| match step {
            CleanupAction::RevokeParticipant { participant_id } => Some(participant_id),
            _ => None,
        })
        .collect();
    revoked.sort();
    let mut expected = vec![&host_id, &guest_id];
    expected.sort();
    assert_eq!(revoked, expected);
    assert!(committed.cleanup.iter().all(|step| matches!(
        step,
        CleanupAction::RevokeParticipant { .. } | CleanupAction::DeleteTemporaryFiles { .. }
    )));
    assert!(committed
        .cleanup
        .contains(&CleanupAction::DeleteTemporaryFiles {
            session_id: hosted.session_id.clone()
        }));

    for client in [&mut host, &mut guest] {
        client.drain()?;
        let tail: Vec<&ConnectionUpdate> = client.updates.iter().rev().take(2).collect();
        let [ConnectionUpdate::Detach { .. }, ConnectionUpdate::Event { envelope, .. }] =
            tail.as_slice()
        else {
            return Err(format!("unexpected tail {tail:?}").into());
        };
        assert_eq!(envelope.event_type(), EventType::SessionClosed);
        assert_eq!(client.binding, ConnectionBinding::Unbound);
        assert!(client.subscription.is_none(), "the channel closed");
    }

    assert!(harness.registry.is_empty());
    assert!(entry.upgrade().is_none(), "no state outlives the session");
    let realm = harness.realm();
    assert_eq!(
        harness.registry.inspect(realm, &hosted.session_id, |_| ()),
        Err(RegistryError::SessionUnavailable)
    );
    assert_eq!(
        harness
            .registry
            .apply(realm, &hosted.session_id, |_| Effects::default())
            .map(|committed| committed.published),
        Err(RegistryError::SessionUnavailable)
    );
    assert_eq!(
        code(harness.send_with(&mut guest, &stale_guest, chat("after the end"))),
        Some(ErrorCode::SessionClosed)
    );
    let mut late = Client::new(3)?;
    assert_eq!(
        code(harness.join(&mut late, &hosted.pin)),
        Some(ErrorCode::SessionUnavailable)
    );
    assert!(harness.registry.is_empty());
    Ok(())
}

#[test]
fn expiry_and_shutdown_through_apply_follow_the_close_plan() -> TestResult {
    let mut harness = Harness::local()?;
    let mut first_host = Client::new(1)?;
    let mut second_host = Client::new(2)?;
    let first = harness.create(&mut first_host)?;
    let second = harness.create(&mut second_host)?;
    let realm = harness.realm();

    let early = harness
        .registry
        .apply(realm, &first.session_id, |session| {
            session.expire(NOW).into()
        })?;
    assert_eq!((early.published, early.removed), (0, false));

    let far_future = Timestamp::from_unix_millis(u64::MAX);
    let expired = harness
        .registry
        .apply(realm, &first.session_id, |session| {
            session.expire(far_future).into()
        })?;
    assert!(expired.removed);
    let shut_down = harness
        .registry
        .apply(realm, &second.session_id, |session| {
            session.shut_down().into()
        })?;
    assert!(shut_down.removed);

    first_host.drain()?;
    second_host.drain()?;
    first_host.event(EventType::SessionExpired)?;
    second_host.event(EventType::ServerShutdown)?;
    for client in [&first_host, &second_host] {
        assert!(matches!(
            client.updates.last(),
            Some(ConnectionUpdate::Detach { .. })
        ));
        assert!(client.subscription.is_none());
    }
    assert!(harness.registry.is_empty());
    Ok(())
}

fn capped_harness(max_sessions: usize) -> Result<Harness, Box<dyn Error>> {
    let cap = NonZeroUsize::new(max_sessions).ok_or("cap must be positive")?;
    Harness::new(
        Realm::LocalNetwork,
        RegistryOptions::new(DEFAULT_BROADCAST_CAPACITY, cap)?,
    )
}

fn create_command(realm: Realm) -> ClientEvent {
    SessionCommand::Create(SessionCreate {
        realm,
        display_name: RequestedDisplayName::new(HOST_NAME),
    })
    .into()
}

#[test]
fn options_carry_the_session_cap() -> TestResult {
    let cap = NonZeroUsize::new(3).ok_or("cap")?;
    assert_eq!(
        RegistryOptions::new(1, cap)?.max_sessions(),
        cap,
        "explicit cap"
    );
    assert_eq!(
        RegistryOptions::with_default_broadcast(cap).max_sessions(),
        cap
    );
    assert_eq!(capped_harness(3)?.registry.options().max_sessions(), cap);
    Ok(())
}

#[test]
fn creating_sessions_up_to_the_cap_works() -> TestResult {
    let mut harness = capped_harness(2)?;
    for n in 1..=2 {
        let mut host = Client::new(n)?;
        harness.create(&mut host)?;
        assert!(host.subscription.is_some());
    }
    assert_eq!(harness.registry.len(), 2);
    Ok(())
}

#[test]
fn a_create_over_the_cap_is_refused_before_anything_is_made() -> TestResult {
    let mut harness = capped_harness(2)?;
    let mut first = Client::new(1)?;
    let mut second = Client::new(2)?;
    harness.create(&mut first)?;
    harness.create(&mut second)?;
    let ids_before = harness.registry.session_ids();
    let random_before = harness.random.0;
    let mut refused = Client::new(3)?;
    let outcome = harness.send(&mut refused, create_command(harness.realm()));
    assert_eq!(code(outcome), Some(ErrorCode::CapacityExceeded));
    assert_eq!(harness.registry.len(), 2);
    assert_eq!(harness.registry.session_ids(), ids_before);
    // No identifier, PIN, or host credential was drawn.
    assert_eq!(harness.random.0, random_before);
    assert!(refused.subscription.is_none());
    refused.drain()?;
    assert!(matches!(refused.binding, ConnectionBinding::Unbound));
    assert!(refused.updates.is_empty());
    Ok(())
}

#[test]
fn ending_a_session_frees_a_slot_for_the_next_create() -> TestResult {
    let mut harness = capped_harness(2)?;
    let mut first = Client::new(1)?;
    let mut second = Client::new(2)?;
    harness.create(&mut first)?;
    let kept = harness.create(&mut second)?;
    let mut blocked = Client::new(3)?;
    assert_eq!(
        code(harness.send(&mut blocked, create_command(harness.realm()))),
        Some(ErrorCode::CapacityExceeded)
    );
    // Host close through the dispatcher.
    assert!(harness.send(&mut first, close())?.removed);
    let mut third = Client::new(4)?;
    harness.create(&mut third)?;
    assert_eq!(harness.registry.len(), 2);
    // Expiry through `apply`.
    let realm = harness.realm();
    assert!(
        harness
            .registry
            .apply(realm, &kept.session_id, |session| session
                .expire(Timestamp::from_unix_millis(u64::MAX))
                .into())?
            .removed
    );
    let mut fourth = Client::new(5)?;
    harness.create(&mut fourth)?;
    assert_eq!(harness.registry.len(), 2);
    Ok(())
}

#[test]
fn racing_creates_never_exceed_the_cap() -> TestResult {
    const CAP: usize = 3;
    const THREADS: u8 = 16;
    let harness = capped_harness(CAP)?;
    let registry = &harness.registry;
    let realm = harness.realm();
    let outcomes: Vec<Result<bool, String>> = thread::scope(|scope| {
        let workers: Vec<_> = (1..=THREADS)
            .map(|n| {
                scope.spawn(move || -> Result<bool, String> {
                    let config = ValidatedConfig::from_lookup(realm, &|_| None)
                        .map_err(|error| error.to_string())?;
                    let limits = config.limits();
                    let dispatcher = CommandDispatcher::new(
                        realm,
                        limits.command_policies(),
                        config.capabilities(),
                    );
                    let mut limiters =
                        RateLimiters::new(limits.rate_policies(), limits.rate_limit_scopes());
                    let seed = u64::from(n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    let mut random = TestRandom(seed | 1);
                    let mut ids = TestRandom(seed ^ 0x2545_f491_4f6c_dd1d | 1);
                    let connection_id = connection(n).map_err(|error| error.to_string())?;
                    let context = CommandContext {
                        realm,
                        connection_id: connection_id.clone(),
                        binding: ConnectionBinding::Unbound,
                        peer_scope: RateScope::Connection(connection_id),
                        received_at: Instant::now(),
                        now: NOW,
                    };
                    let request_id =
                        RequestId::generate(&mut ids).map_err(|error| error.to_string())?;
                    let envelope = Envelope::new(None, Some(request_id), create_command(realm))
                        .map_err(|error| error.to_string())?;
                    match registry.execute(realm, |store| {
                        dispatcher.handle(store, &mut limiters, &mut random, &context, envelope)
                    }) {
                        Ok(_) => Ok(true),
                        Err(error) if error.code() == ErrorCode::CapacityExceeded => Ok(false),
                        Err(error) => Err(error.to_string()),
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|_| Err("worker panicked".to_owned()))
            })
            .collect()
    });
    let created = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Ok(true)))
        .count();
    let refused = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Ok(false)))
        .count();
    assert_eq!(created, CAP, "{outcomes:?}");
    assert_eq!(refused, usize::from(THREADS) - CAP, "{outcomes:?}");
    assert_eq!(harness.registry.len(), CAP);
    Ok(())
}
#[tokio::test]
async fn subscribers_wait_without_blocking_publishers() -> TestResult {
    let mut harness = Harness::local()?;
    let mut host = Client::new(1)?;
    let hosted = harness.create(&mut host)?;
    let mut subscription = host.subscription.take().ok_or("expected a subscription")?;
    let waiting = tokio::spawn(async move { subscription.recv().await });
    tokio::task::yield_now().await;

    harness.publish_marker(&hosted.session_id, &host.connection_id, 1)?;
    let received = waiting.await??;
    assert_eq!(received.sequence(), 3);
    let ConnectionUpdate::Event { envelope, .. } = received else {
        return Err("expected an event".into());
    };
    assert_eq!(envelope.request_id(), Some(&request(1)?));
    Ok(())
}
