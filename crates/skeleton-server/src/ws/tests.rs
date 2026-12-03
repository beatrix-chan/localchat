//! WebSocket adapter tests.
//!
//! These drive [`Connection`] against a real registry and the Core
//! authority, without sockets, and check the pure decisions of the socket
//! driver.

use super::connection::{Connection, RouteScope};
use super::socket::{encode, inbound, refusal_close_code, Inbound};
use super::{session_events_path, websocket_config, EVENTS_PATH};
use crate::clock::MonotonicClock;
use crate::config::{keys, ValidatedConfig};
use crate::registry::RegistryOptions;
use crate::state::{peer_address, ServerOptions, ServiceState};
use rocket_ws::frame::CloseCode;
use rocket_ws::result::Error as WsError;
use rocket_ws::{Bytes, Message};
use skeleton_core::protocol::chat::{ChatCommand, ChatSend, MessageContent};
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{
    JoinDecision, SessionCommand, SessionCreate, SessionEvent, SessionJoin, SessionReconnect,
};
use skeleton_core::protocol::system::SystemEvent;
use skeleton_core::protocol::SessionScope;
use skeleton_core::{
    ClientEnvelope, ClientEvent, ConnectionBinding, DeterministicClock, DomainError, Envelope,
    ErrorCode, ErrorPayload, EventType, JoinRequestId, LimitError, LimitedOperation, Pin,
    ProtocolCodec, RandomError, RandomSource, RateScope, Realm, ReconnectCredential, RequestId,
    ServerEnvelope, ServerEvent, SessionId, Timestamp,
};
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn Error>>;

const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const HOST_NAME: &str = "calm-otter-07";
const GUEST_NAME: &str = "brave-heron-11";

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

/// A monotonic clock that moves only when told to.
struct ManualClock {
    origin: Instant,
    elapsed: Mutex<Duration>,
}

impl ManualClock {
    fn new() -> Self {
        Self {
            origin: Instant::now(),
            elapsed: Mutex::new(Duration::ZERO),
        }
    }

    fn advance(&self, by: Duration) {
        let mut elapsed = self.elapsed.lock().unwrap_or_else(PoisonError::into_inner);
        *elapsed += by;
    }
}

impl MonotonicClock for ManualClock {
    fn now(&self) -> Instant {
        self.origin + *self.elapsed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn config(realm: Realm, pairs: &[(&str, &str)]) -> Result<ValidatedConfig, Box<dyn Error>> {
    let lookup = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned())
    };
    Ok(ValidatedConfig::from_lookup(realm, &lookup)?)
}

fn peer(n: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(10, 0, 0, n))
}

fn error_payload(envelope: &ServerEnvelope) -> Option<&ErrorPayload> {
    match envelope.event() {
        ServerEvent::System(SystemEvent::Error(payload)) => Some(payload),
        _ => None,
    }
}

/// The one `system.error` in `outbound`.
fn only_error(outbound: &[ServerEnvelope]) -> Result<&ErrorPayload, Box<dyn Error>> {
    match outbound {
        [envelope] => error_payload(envelope).ok_or_else(|| "expected system.error".into()),
        other => Err(format!("expected one error, got {other:?}").into()),
    }
}

fn types(outbound: &[ServerEnvelope]) -> Vec<EventType> {
    outbound.iter().map(Envelope::event_type).collect()
}

fn find(
    outbound: &[ServerEnvelope],
    event_type: EventType,
) -> Result<&ServerEnvelope, Box<dyn Error>> {
    outbound
        .iter()
        .find(|envelope| envelope.event_type() == event_type)
        .ok_or_else(|| format!("expected {event_type} in {:?}", types(outbound)).into())
}

fn chat(text: &str) -> ClientEvent {
    ChatCommand::Send(ChatSend {
        content: MessageContent::new(text),
    })
    .into()
}

/// A created session as its host sees it.
struct Hosted {
    session_id: SessionId,
    pin: Pin,
    credential: ReconnectCredential,
}

/// One service plus helpers that speak the protocol to it.
struct Fixture {
    service: ServiceState,
    clock: Arc<ManualClock>,
    next_request: u64,
}

impl Fixture {
    fn new(config: ValidatedConfig, registry: RegistryOptions) -> Self {
        let clock = Arc::new(ManualClock::new());
        let options = ServerOptions::new(config)
            .with_registry_options(registry)
            .with_clock(Arc::new(DeterministicClock::new(NOW)))
            .with_monotonic_clock(clock.clone())
            .with_random_source(Box::new(TestRandom(0x9e37_79b9_7f4a_7c15)));
        Self {
            service: ServiceState::new(options),
            clock,
            next_request: 0,
        }
    }

    fn local() -> Result<Self, Box<dyn Error>> {
        Ok(Self::new(
            config(Realm::LocalNetwork, &[])?,
            RegistryOptions::for_tests(),
        ))
    }

    fn connect_on(&self, n: u8, route: RouteScope) -> Result<Connection, DomainError> {
        let admission = self.service.admit(Some(peer(n)))?;
        Ok(Connection::new(self.service.clone(), admission, route))
    }

    fn connect(&self, n: u8) -> Result<Connection, DomainError> {
        self.connect_on(n, RouteScope::Any)
    }

    fn request_id(&mut self) -> Result<RequestId, Box<dyn Error>> {
        self.next_request += 1;
        Ok(RequestId::parse(format!("req_{:032x}", self.next_request))?)
    }

    /// Encodes `event` with a fresh request identifier, addressed to
    /// `session`.
    fn frame(
        &mut self,
        session: Option<&SessionId>,
        event: impl Into<ClientEvent>,
    ) -> Result<(RequestId, Vec<u8>), Box<dyn Error>> {
        let request_id = self.request_id()?;
        let envelope =
            ClientEnvelope::new(session.cloned(), Some(request_id.clone()), event.into())?;
        Ok((request_id, self.service.codec().encode_client(&envelope)?))
    }

    /// Sends `event` from `connection`, addressing the connection's own
    /// session where the catalog requires one.
    fn send(
        &mut self,
        connection: &mut Connection,
        event: impl Into<ClientEvent>,
    ) -> Result<(RequestId, Vec<ServerEnvelope>), Box<dyn Error>> {
        let event = event.into();
        let session = match event.event_type().session_scope() {
            SessionScope::Absent => None,
            SessionScope::Required | SessionScope::Optional => {
                connection.binding().session_id().cloned()
            }
        };
        let (request_id, bytes) = self.frame(session.as_ref(), event)?;
        Ok((request_id, connection.handle_frame(&bytes)))
    }

    fn create(&mut self, host: &mut Connection) -> Result<Hosted, Box<dyn Error>> {
        let create = SessionCommand::Create(SessionCreate {
            realm: self.service.realm(),
            display_name: RequestedDisplayName::new(HOST_NAME),
        });
        let (request_id, outbound) = self.send(host, create)?;
        let [envelope] = outbound.as_slice() else {
            return Err(format!("expected session.created, got {:?}", types(&outbound)).into());
        };
        assert_eq!(envelope.request_id(), Some(&request_id));
        let ServerEvent::Session(SessionEvent::Created(created)) = envelope.event() else {
            return Err("expected session.created".into());
        };
        let session_id = envelope.session().cloned().ok_or("expected a session")?;
        Ok(Hosted {
            session_id,
            pin: created.pin.clone(),
            credential: created.reconnect_credential.clone(),
        })
    }

    fn join(
        &mut self,
        guest: &mut Connection,
        pin: &Pin,
    ) -> Result<(RequestId, Vec<ServerEnvelope>), Box<dyn Error>> {
        let join = SessionCommand::Join(SessionJoin {
            realm: self.service.realm(),
            pin: pin.clone(),
            display_name: RequestedDisplayName::new(GUEST_NAME),
        });
        self.send(guest, join)
    }

    /// Admits `guest` through `host`'s approval.
    fn admit(
        &mut self,
        host: &mut Connection,
        guest: &mut Connection,
        pin: &Pin,
    ) -> Result<(), Box<dyn Error>> {
        let (_, outbound) = self.join(guest, pin)?;
        let pending = find(&outbound, EventType::SessionJoinPending)?;
        let ServerEvent::Session(SessionEvent::JoinPending(pending)) = pending.event() else {
            return Err("expected session.join_pending".into());
        };
        let join_request_id: JoinRequestId = pending.join_request_id.clone();
        host.pending();
        let approve = SessionCommand::ApproveJoin(JoinDecision { join_request_id });
        self.send(host, approve)?;
        let admitted = guest.pending();
        find(&admitted, EventType::SessionJoined)?;
        Ok(())
    }
}

#[test]
fn frame_limits_follow_the_configured_message_limit() -> TestResult {
    let hosted = config(
        Realm::HostedWeb,
        &[
            (keys::ENV, "demo"),
            (keys::PORT, "10000"),
            (keys::PUBLIC_URL, "https://localchat-web.onrender.com"),
        ],
    )?;
    for config in [config(Realm::LocalNetwork, &[])?, hosted] {
        let max = config.limits().max_frame_bytes();
        let ws = websocket_config(max);
        assert_eq!(ws.max_message_size, Some(max.get()));
        assert_eq!(ws.max_frame_size, Some(max.get()));
        assert_eq!(ws.read_buffer_size, 8 * 1024);

        // The codec enforces the same limit, so a message the socket
        // accepts is never refused for size by the decoder, and the other
        // way round.
        let fixture = Fixture::new(config, RegistryOptions::for_tests());
        assert_eq!(fixture.service.codec().max_frame_bytes(), max);
        let mut connection = fixture.connect(1)?;
        let oversized = vec![b' '; max.get() + 1];
        let outbound = connection.handle_frame(&oversized);
        let error = only_error(&outbound)?;
        assert_eq!(error.code(), ErrorCode::MessageTooLarge);
        assert_eq!(error.request_id(), None);
    }
    Ok(())
}

#[test]
fn socket_reads_are_classified_before_decoding() {
    assert!(matches!(
        inbound(Some(Ok(Message::text("{}")))),
        Inbound::Text(text) if text.as_str() == "{}"
    ));
    assert!(matches!(
        inbound(Some(Ok(Message::binary(vec![1_u8])))),
        Inbound::Binary
    ));
    for control in [Message::Ping(Bytes::new()), Message::Pong(Bytes::new())] {
        assert!(matches!(inbound(Some(Ok(control))), Inbound::Control));
    }
    for closed in [
        None,
        Some(Ok(Message::Close(None))),
        Some(Err(WsError::ConnectionClosed)),
        Some(Err(WsError::AlreadyClosed)),
    ] {
        assert!(matches!(inbound(closed), Inbound::Closed));
    }
    let broken = WsError::Io(std::io::Error::other("reset"));
    assert!(matches!(inbound(Some(Err(broken))), Inbound::Failed));
}

#[test]
fn malformed_frames_get_typed_errors_and_keep_the_connection_usable() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut connection = fixture.connect(1)?;
    let request = fixture.request_id()?;
    let cases: Vec<(String, ErrorCode, Option<&RequestId>, Option<&str>)> = vec![
        (
            "not json".to_owned(),
            ErrorCode::MalformedMessage,
            None,
            None,
        ),
        // The version is checked before every other field, including the
        // request identifier.
        (
            format!(
                r#"{{"v":2,"type":"chat.send","session":null,"request_id":"{request}","payload":{{}}}}"#
            ),
            ErrorCode::UnsupportedVersion,
            None,
            None,
        ),
        (
            format!(
                r#"{{"v":1,"type":"session.create","session":null,"request_id":"{request}","payload":{{"realm":7}}}}"#
            ),
            ErrorCode::MalformedMessage,
            Some(&request),
            Some("payload"),
        ),
        // A server event sent by a client.
        (
            format!(
                r#"{{"v":1,"type":"chat.sent","session":null,"request_id":"{request}","payload":{{}}}}"#
            ),
            ErrorCode::WrongDirection,
            Some(&request),
            None,
        ),
    ];
    for (frame, code, request_id, field) in cases {
        let outbound = connection.handle_frame(frame.as_bytes());
        let error = only_error(&outbound)?;
        assert_eq!(error.code(), code, "{frame}");
        assert_eq!(error.request_id(), request_id, "{frame}");
        assert_eq!(error.field().map(|field| field.as_str()), field, "{frame}");
        assert_eq!(outbound.first().and_then(Envelope::session), None);
    }

    let binary = connection.handle_binary_frame();
    assert_eq!(only_error(&binary)?.code(), ErrorCode::MalformedMessage);

    // Nothing above changed any state, and the connection still works.
    assert!(fixture.service.registry().is_empty());
    assert_eq!(connection.binding(), &ConnectionBinding::Unbound);
    fixture.create(&mut connection)?;
    Ok(())
}

#[test]
fn unknown_events_are_answered_without_closing_the_connection() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut connection = fixture.connect(1)?;
    let request = fixture.request_id()?;
    let frame = format!(
        r#"{{"v":1,"type":"chat.react","session":null,"request_id":"{request}","payload":{{"emoji":"wave"}}}}"#
    );
    let outbound = connection.handle_frame(frame.as_bytes());
    let error = only_error(&outbound)?;
    assert_eq!(error.code(), ErrorCode::FeatureUnavailable);
    assert_eq!(error.request_id(), Some(&request));
    assert_eq!(error.field().map(|field| field.as_str()), Some("type"));

    let uncorrelated =
        connection.handle_frame(br#"{"v":1,"type":"chat.react","session":null,"payload":{}}"#);
    assert_eq!(only_error(&uncorrelated)?.request_id(), None);

    fixture.create(&mut connection)?;
    assert_eq!(fixture.service.registry().len(), 1);
    Ok(())
}

#[test]
fn accepted_commands_flow_through_the_authority_and_bind_connections() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let mut guest = fixture.connect(2)?;

    let hosted = fixture.create(&mut host)?;
    let ConnectionBinding::Participant { session_id, .. } = host.binding() else {
        return Err("the host should be bound to its session".into());
    };
    assert_eq!(session_id, &hosted.session_id);
    assert_eq!(
        fixture.service.registry().session_ids(),
        std::slice::from_ref(&hosted.session_id)
    );

    // The requester learns no session identifier before admission.
    let (request_id, outbound) = fixture.join(&mut guest, &hosted.pin)?;
    let pending = find(&outbound, EventType::SessionJoinPending)?;
    assert_eq!(pending.request_id(), Some(&request_id));
    assert_eq!(pending.session(), None);
    assert_eq!(
        guest.binding(),
        &ConnectionBinding::PendingJoin {
            session_id: hosted.session_id.clone()
        }
    );
    find(&host.pending(), EventType::SessionJoinRequest)?;

    let ServerEvent::Session(SessionEvent::JoinPending(pending)) = pending.event() else {
        return Err("expected session.join_pending".into());
    };
    let approve = SessionCommand::ApproveJoin(JoinDecision {
        join_request_id: pending.join_request_id.clone(),
    });
    fixture.send(&mut host, approve)?;
    let admitted = guest.pending();
    let joined = find(&admitted, EventType::SessionJoined)?;
    assert_eq!(joined.request_id(), Some(&request_id));
    find(&admitted, EventType::ChatHistory)?;
    assert!(matches!(
        guest.binding(),
        ConnectionBinding::Participant { .. }
    ));

    // Responses are correlated for the sender only.
    let (request_id, outbound) = fixture.send(&mut guest, chat("hello"))?;
    assert_eq!(
        find(&outbound, EventType::ChatSent)?.request_id(),
        Some(&request_id)
    );
    assert_eq!(
        find(&host.pending(), EventType::ChatSent)?.request_id(),
        None
    );
    Ok(())
}

#[test]
fn command_context_comes_only_from_server_held_state() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let hosted = fixture.create(&mut host)?;
    let mut stranger = fixture.connect(9)?;

    let context = stranger.context()?;
    assert_eq!(context.realm, Realm::LocalNetwork);
    assert_eq!(&context.connection_id, stranger.id());
    assert_eq!(context.binding, ConnectionBinding::Unbound);
    assert_eq!(context.peer_scope, RateScope::Address(peer(9)));
    assert_eq!(context.now, NOW);

    // Addressing the host's session grants nothing to an unbound connection.
    let (request_id, bytes) = fixture.frame(Some(&hosted.session_id), chat("forged"))?;
    let error_outbound = stranger.handle_frame(&bytes);
    let error = only_error(&error_outbound)?;
    assert_eq!(error.code(), ErrorCode::InvalidReconnectState);
    assert_eq!(error.request_id(), Some(&request_id));

    // Neither does a credential the server never issued.
    let forged = SessionCommand::Reconnect(SessionReconnect {
        realm: Realm::LocalNetwork,
        reconnect_credential: ReconnectCredential::new("a".repeat(64))?,
    });
    let (_, bytes) = fixture.frame(Some(&hosted.session_id), forged)?;
    let error_outbound = stranger.handle_frame(&bytes);
    assert_eq!(
        only_error(&error_outbound)?.code(),
        ErrorCode::InvalidReconnectState
    );

    let history =
        fixture
            .service
            .registry()
            .inspect(Realm::LocalNetwork, &hosted.session_id, |session| {
                session.chat_messages().count()
            })?;
    assert_eq!(history, 0);
    assert_eq!(stranger.binding(), &ConnectionBinding::Unbound);
    assert!(host.pending().is_empty(), "nothing was broadcast");
    Ok(())
}

#[test]
fn session_routes_accept_only_their_own_session() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let hosted = fixture.create(&mut host)?;

    // A session route cannot create or join, because those commands carry
    // no session.
    let other = SessionId::parse(format!("ses_{:032x}", 7))?;
    let mut scoped = fixture.connect_on(2, RouteScope::Session(other))?;
    let create = SessionCommand::Create(SessionCreate {
        realm: Realm::LocalNetwork,
        display_name: RequestedDisplayName::new(GUEST_NAME),
    });
    let (request_id, bytes) = fixture.frame(None, create)?;
    let outbound = scoped.handle_frame(&bytes);
    let error = only_error(&outbound)?;
    assert_eq!(error.code(), ErrorCode::MalformedMessage);
    assert_eq!(error.field().map(|field| field.as_str()), Some("session"));
    assert_eq!(error.request_id(), Some(&request_id));
    assert_eq!(fixture.service.registry().len(), 1);

    // The host's transport closes; its own session route restores it.
    host.disconnect();
    let mut restored = fixture.connect_on(3, RouteScope::Session(hosted.session_id.clone()))?;
    let reconnect = SessionCommand::Reconnect(SessionReconnect {
        realm: Realm::LocalNetwork,
        reconnect_credential: hosted.credential.clone(),
    });
    let (request_id, bytes) = fixture.frame(Some(&hosted.session_id), reconnect)?;
    let outbound = restored.handle_frame(&bytes);
    let joined = find(&outbound, EventType::SessionJoined)?;
    assert_eq!(joined.request_id(), Some(&request_id));
    let ServerEvent::Session(SessionEvent::Joined(joined)) = joined.event() else {
        return Err("expected session.joined".into());
    };
    assert!(joined.restored);
    assert!(matches!(
        restored.binding(),
        ConnectionBinding::Participant { .. }
    ));
    Ok(())
}

#[test]
fn lagging_connections_resynchronize_with_canonical_state() -> TestResult {
    let mut fixture = Fixture::new(
        config(Realm::LocalNetwork, &[])?,
        RegistryOptions::new(8, RegistryOptions::for_tests().max_sessions())?,
    );
    let mut host = fixture.connect(1)?;
    let mut guest = fixture.connect(2)?;
    let hosted = fixture.create(&mut host)?;
    fixture.admit(&mut host, &mut guest, &hosted.pin)?;
    host.pending();

    // The guest reads nothing while the host sends more than its channel
    // holds.
    for n in 0..10 {
        fixture.send(&mut host, chat(&format!("message {n}")))?;
    }
    let resynced = guest.pending();
    assert_eq!(
        types(&resynced),
        [
            EventType::SystemError,
            EventType::SessionSnapshot,
            EventType::ChatHistory
        ]
    );
    let notice = resynced
        .first()
        .and_then(error_payload)
        .ok_or("expected a notice")?;
    assert_eq!(notice.code(), ErrorCode::BroadcastLagged);
    assert_eq!(
        resynced.first().and_then(Envelope::session),
        Some(&hosted.session_id)
    );
    assert!(matches!(
        guest.binding(),
        ConnectionBinding::Participant { .. }
    ));

    // The replacement subscription continues from the snapshot.
    fixture.send(&mut host, chat("after"))?;
    assert_eq!(types(&guest.pending()), [EventType::ChatSent]);
    Ok(())
}

#[test]
fn closed_transports_start_grace_periods_and_withdraw_join_requests() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let mut guest = fixture.connect(2)?;
    let mut requester = fixture.connect(3)?;
    let hosted = fixture.create(&mut host)?;
    fixture.admit(&mut host, &mut guest, &hosted.pin)?;
    fixture.join(&mut requester, &hosted.pin)?;
    host.pending();

    let guest_id = guest
        .context()?
        .binding
        .participant_id()
        .cloned()
        .ok_or("guest")?;
    guest.disconnect();
    requester.disconnect();
    assert_eq!(guest.binding(), &ConnectionBinding::Unbound);
    assert_eq!(requester.binding(), &ConnectionBinding::Unbound);

    let (live, pending) =
        fixture
            .service
            .registry()
            .inspect(Realm::LocalNetwork, &hosted.session_id, |session| {
                let live = session
                    .participant(&guest_id)
                    .map(|participant| participant.connection().connection_id().is_some());
                (live, session.pending_joins().len())
            })?;
    assert_eq!(live, Some(false), "the guest is in its grace period");
    assert_eq!(pending, 0, "the join request was withdrawn");
    find(&host.pending(), EventType::PresenceUpdate)?;

    // Disconnecting twice, or while unbound, changes nothing.
    guest.disconnect();
    let mut idle = fixture.connect(4)?;
    idle.disconnect();
    assert!(host.pending().is_empty());
    Ok(())
}

#[test]
fn shutdown_notices_name_only_a_participants_session() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let mut requester = fixture.connect(2)?;
    let unbound = fixture.connect(3)?;
    let hosted = fixture.create(&mut host)?;
    fixture.join(&mut requester, &hosted.pin)?;

    for (connection, session) in [
        (&host, Some(&hosted.session_id)),
        (&requester, None),
        (&unbound, None),
    ] {
        let notice = connection.shutdown_notice().ok_or("expected a notice")?;
        assert_eq!(notice.event_type(), EventType::ServerShutdown);
        assert_eq!(notice.session(), session);
        assert_eq!(notice.request_id(), None);
    }

    let message = encode(
        fixture.service.codec(),
        fixture.service.realm(),
        &unbound.shutdown_notice().ok_or("notice")?,
    )
    .ok_or("expected an encoded notice")?;
    let Message::Text(text) = message else {
        return Err("expected a text frame".into());
    };
    assert!(text.as_str().contains(r#""type":"server.shutdown""#));
    Ok(())
}

#[test]
fn connection_admission_is_rate_limited_per_peer() -> TestResult {
    let fixture = Fixture::local()?;
    let policy = fixture
        .service
        .config()
        .limits()
        .rate_policies()
        .websocket_connections;
    let burst = policy.capacity().get();

    let mut issued = std::collections::BTreeSet::new();
    for _ in 0..burst {
        issued.insert(fixture.service.admit(Some(peer(1)))?.connection_id);
    }
    assert_eq!(
        issued.len(),
        usize::try_from(burst)?,
        "connection identifiers are unique"
    );

    let refused = fixture.service.admit(Some(peer(1)));
    let Err(DomainError::Limit(LimitError::RateLimited {
        operation,
        retry_after,
    })) = &refused
    else {
        return Err(format!("expected a rate limit, got {refused:?}").into());
    };
    assert_eq!(*operation, LimitedOperation::WebSocketConnection);
    assert!(retry_after.is_some());
    let error = refused.err().ok_or("expected an error")?;
    assert_eq!(error.code(), ErrorCode::RateLimited);
    assert_eq!(refusal_close_code(&error), CloseCode::Again);

    // An IPv4-mapped IPv6 address spends the same budget; other peers do
    // not.
    let mapped = IpAddr::V6(Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped());
    assert!(fixture.service.admit(Some(mapped)).is_err());
    fixture.service.admit(Some(peer(2)))?;

    // The budget refills with the injected monotonic clock.
    fixture.clock.advance(policy.refill_interval());
    fixture.service.admit(Some(peer(1)))?;

    let internal = DomainError::from(RandomError::Unavailable);
    assert_eq!(refusal_close_code(&internal), CloseCode::Error);
    Ok(())
}

#[test]
fn peer_addresses_group_ipv6_prefixes_and_unknown_peers() {
    let v4 = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42));
    assert_eq!(peer_address(Some(v4)), v4);
    let mapped = IpAddr::V6(Ipv4Addr::new(192, 168, 1, 42).to_ipv6_mapped());
    assert_eq!(peer_address(Some(mapped)), v4);

    let host = |last: u16| IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 2, 3, 4, 5, last));
    let prefix = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 2, 0, 0, 0, 0));
    assert_eq!(peer_address(Some(host(6))), prefix);
    assert_eq!(peer_address(Some(host(7))), prefix);
    let elsewhere = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 3, 3, 4, 5, 6));
    assert_ne!(peer_address(Some(elsewhere)), prefix);

    assert_eq!(peer_address(None), IpAddr::V4(Ipv4Addr::UNSPECIFIED));
}

#[test]
fn hosted_session_creation_requires_public_session_creation() -> TestResult {
    let create = SessionCommand::Create(SessionCreate {
        realm: Realm::HostedWeb,
        display_name: RequestedDisplayName::new(HOST_NAME),
    });

    let mut closed = Fixture::new(config(Realm::HostedWeb, &[])?, RegistryOptions::for_tests());
    let mut connection = closed.connect(1)?;
    let (request_id, outbound) = closed.send(&mut connection, create.clone())?;
    let error = only_error(&outbound)?;
    assert_eq!(error.code(), ErrorCode::FeatureUnavailable);
    assert_eq!(error.request_id(), Some(&request_id));
    assert!(closed.service.registry().is_empty());

    let enabled = config(Realm::HostedWeb, &[(keys::PUBLIC_SESSIONS_ENABLED, "true")])?;
    let mut open = Fixture::new(enabled, RegistryOptions::for_tests());
    let mut connection = open.connect(1)?;
    let (_, outbound) = open.send(&mut connection, create)?;
    find(&outbound, EventType::SessionCreated)?;
    assert_eq!(open.service.registry().len(), 1);
    Ok(())
}

#[test]
fn routes_are_relative_paths() -> TestResult {
    let session_id = SessionId::parse(format!("ses_{:032x}", 1))?;
    assert_eq!(EVENTS_PATH, "/api/events");
    assert_eq!(
        session_events_path(&session_id),
        format!("/api/sessions/{session_id}/events")
    );
    Ok(())
}
