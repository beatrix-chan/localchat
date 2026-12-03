//! Diagnostic output tests.
//!
//! Each test installs a scoped `fmt` subscriber that writes to memory,
//! drives representative server paths through [`Connection`],
//! [`ServiceState`], and the [`Supervisor`] without sockets, and checks the
//! formatted output. Expected bounded metadata must be present; PINs,
//! reconnect credentials, chat bodies, display names, file metadata, and
//! client-chosen identifiers must be absent.

use super::{ConnectionEnd, TARGET};
use crate::config::{keys, ValidatedConfig};
use crate::registry::RegistryOptions;
use crate::state::{ServerOptions, ServiceState};
use crate::supervisor::Supervisor;
use crate::ws::connection::{Connection, RouteScope};
use skeleton_core::protocol::chat::{ChatCommand, ChatSend, MessageContent};
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{
    JoinDecision, SessionClose, SessionCommand, SessionCreate, SessionEvent, SessionJoin,
    SessionReconnect,
};
use skeleton_core::protocol::transfer::{FileRequest, TransferCommand};
use skeleton_core::protocol::SessionScope;
use skeleton_core::{
    ClientEnvelope, ClientEvent, Clock, ClockError, DeterministicClock, DomainError, Envelope,
    EventType, JoinRequestId, Pin, ProtocolCodec, RandomError, RandomSource, Realm,
    ReconnectCredential, RequestId, ServerEnvelope, ServerEvent, SessionId, Timestamp,
};
use std::error::Error;
use std::fmt::Display;
use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

type TestResult = Result<(), Box<dyn Error>>;

const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const HOST_NAME: &str = "calm-otter-07";
const GUEST_NAME: &str = "brave-heron-11";
const CHAT_BODY: &str = "sentinel chat body 5f2c";
const UNKNOWN_EVENT: &str = "leak.sentinel_event";
const FILE_NAME: &str = "sentinel-file-name.txt";
const CONTENT_TYPE: &str = "application/x-sentinel";
/// Every sentinel above contains this, so no fragment of one may appear.
const SENTINEL: &str = "sentinel";

/// The formatted output of one scoped test subscriber.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Capture {
    /// A subscriber that records every level, without colors or timestamps,
    /// into this capture.
    fn subscriber(&self) -> impl tracing::Subscriber + Send + Sync + 'static {
        let writer = self.clone();
        tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .without_time()
            .finish()
    }

    fn output(&self) -> String {
        let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl io::Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Runs `run` with a capturing subscriber as the thread's default and
/// returns its result and the formatted output.
fn capture<T>(run: impl FnOnce() -> T) -> (T, String) {
    let capture = Capture::default();
    let result = tracing::subscriber::with_default(capture.subscriber(), run);
    (result, capture.output())
}

/// A string field as the formatter writes it.
fn text(name: &str, value: &str) -> String {
    format!("{name}={value:?}")
}

/// A numeric or boolean field as the formatter writes it.
fn value(name: &str, value: impl Display) -> String {
    format!("{name}={value}")
}

/// The diagnostic lines whose `kind` is `kind`.
fn events<'a>(output: &'a str, kind: &str) -> Vec<&'a str> {
    let kind = text("kind", kind);
    output
        .lines()
        .filter(|line| line.contains(TARGET) && line.contains(&kind))
        .collect()
}

/// Asserts that some diagnostic of `kind` carries every one of `fields`.
fn assert_recorded(output: &str, kind: &str, fields: &[String]) {
    let found = events(output, kind)
        .iter()
        .any(|line| fields.iter().all(|field| line.contains(field.as_str())));
    assert!(found, "no {kind} with {fields:?} in:\n{output}");
}

/// Asserts that no secret or content value appears in `output`, and that
/// every diagnostic names the local network realm.
fn assert_clean(output: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(
            !output.contains(secret),
            "{secret:?} leaked into:\n{output}"
        );
    }
    for forbidden in [SENTINEL, HOST_NAME, GUEST_NAME, "req_"] {
        assert!(
            !output.contains(forbidden),
            "{forbidden:?} leaked into:\n{output}"
        );
    }
    let realm = text("realm", Realm::LocalNetwork.as_str());
    let lines: Vec<&str> = output
        .lines()
        .filter(|line| line.contains(TARGET))
        .collect();
    assert!(!lines.is_empty(), "nothing was recorded");
    for line in lines {
        assert!(line.contains("kind=") && line.contains(&realm), "{line}");
    }
}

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

/// A wall clock that moves only when told to.
struct WallClock(Mutex<Timestamp>);

impl WallClock {
    fn set(&self, now: Timestamp) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }
}

impl Clock for WallClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        Ok(*self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn config(pairs: &[(&str, &str)]) -> Result<ValidatedConfig, Box<dyn Error>> {
    let lookup = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned())
    };
    Ok(ValidatedConfig::from_lookup(Realm::LocalNetwork, &lookup)?)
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
    next_request: u64,
}

impl Fixture {
    fn new(
        config: ValidatedConfig,
        registry: RegistryOptions,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        let options = ServerOptions::new(config)
            .with_registry_options(registry)
            .with_clock(clock)
            .with_random_source(Box::new(TestRandom(0x9e37_79b9_7f4a_7c15)));
        Self {
            service: ServiceState::new(options),
            next_request: 0,
        }
    }

    fn local() -> Result<Self, Box<dyn Error>> {
        Ok(Self::new(
            config(&[])?,
            RegistryOptions::for_tests(),
            Arc::new(DeterministicClock::new(NOW)),
        ))
    }

    fn connect_on(&self, n: u8, route: RouteScope) -> Result<Connection, DomainError> {
        let peer = IpAddr::V4(Ipv4Addr::new(10, 0, 0, n));
        let admission = self.service.admit(Some(peer))?;
        Ok(Connection::new(self.service.clone(), admission, route))
    }

    fn connect(&self, n: u8) -> Result<Connection, DomainError> {
        self.connect_on(n, RouteScope::Any)
    }

    /// Encodes `event` with a fresh request identifier, addressed to
    /// `session`.
    fn frame(
        &mut self,
        session: Option<&SessionId>,
        event: impl Into<ClientEvent>,
    ) -> Result<Vec<u8>, Box<dyn Error>> {
        self.next_request += 1;
        let request_id = RequestId::parse(format!("req_{:032x}", self.next_request))?;
        let envelope = ClientEnvelope::new(session.cloned(), Some(request_id), event.into())?;
        Ok(self.service.codec().encode_client(&envelope)?)
    }

    /// Sends `event` from `connection`, addressing the connection's own
    /// session where the catalog requires one.
    fn send(
        &mut self,
        connection: &mut Connection,
        event: impl Into<ClientEvent>,
    ) -> Result<Vec<ServerEnvelope>, Box<dyn Error>> {
        let event = event.into();
        let session = match event.event_type().session_scope() {
            SessionScope::Absent => None,
            SessionScope::Required | SessionScope::Optional => {
                connection.binding().session_id().cloned()
            }
        };
        let bytes = self.frame(session.as_ref(), event)?;
        Ok(connection.handle_frame(&bytes))
    }

    fn create(&mut self, host: &mut Connection) -> Result<Hosted, Box<dyn Error>> {
        let create = SessionCommand::Create(SessionCreate {
            realm: Realm::LocalNetwork,
            display_name: RequestedDisplayName::new(HOST_NAME),
        });
        let outbound = self.send(host, create)?;
        let [envelope] = outbound.as_slice() else {
            return Err("expected session.created".into());
        };
        let ServerEvent::Session(SessionEvent::Created(created)) = envelope.event() else {
            return Err("expected session.created".into());
        };
        Ok(Hosted {
            session_id: envelope.session().cloned().ok_or("expected a session")?,
            pin: created.pin.clone(),
            credential: created.reconnect_credential.clone(),
        })
    }

    fn join(
        &mut self,
        guest: &mut Connection,
        pin: &Pin,
    ) -> Result<Vec<ServerEnvelope>, Box<dyn Error>> {
        let join = SessionCommand::Join(SessionJoin {
            realm: Realm::LocalNetwork,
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
        let outbound = self.join(guest, pin)?;
        let join_request_id: JoinRequestId = outbound
            .iter()
            .find_map(|envelope| match envelope.event() {
                ServerEvent::Session(SessionEvent::JoinPending(pending)) => {
                    Some(pending.join_request_id.clone())
                }
                _ => None,
            })
            .ok_or("expected session.join_pending")?;
        host.pending();
        let approve = SessionCommand::ApproveJoin(JoinDecision { join_request_id });
        self.send(host, approve)?;
        let admitted = guest.pending();
        if !admitted
            .iter()
            .any(|envelope| envelope.event_type() == EventType::SessionJoined)
        {
            return Err("expected session.joined".into());
        }
        Ok(())
    }
}

#[test]
fn session_lifecycle_records_metadata_without_secrets_or_content() -> TestResult {
    let (run, output) = capture(|| -> Result<_, Box<dyn Error>> {
        let mut fixture = Fixture::local()?;
        let mut host = fixture.connect(1)?;
        let mut guest = fixture.connect(2)?;
        let hosted = fixture.create(&mut host)?;
        fixture.admit(&mut host, &mut guest, &hosted.pin)?;
        host.pending();
        fixture.send(&mut guest, chat(CHAT_BODY))?;
        host.pending();

        // The host's transport closes; its credential restores it on the
        // session route, which issues a new credential.
        host.close(ConnectionEnd::PeerClosed, false);
        let route = RouteScope::Session(hosted.session_id.clone());
        let mut restored = fixture.connect_on(3, route)?;
        let reconnect = SessionCommand::Reconnect(SessionReconnect {
            realm: Realm::LocalNetwork,
            reconnect_credential: hosted.credential.clone(),
        });
        let bytes = fixture.frame(Some(&hosted.session_id), reconnect)?;
        let reissued = restored
            .handle_frame(&bytes)
            .iter()
            .find_map(|envelope| match envelope.event() {
                ServerEvent::Session(SessionEvent::Joined(joined)) => {
                    Some(joined.reconnect_credential.clone())
                }
                _ => None,
            })
            .ok_or("expected session.joined")?;

        fixture.send(&mut restored, SessionCommand::Close(SessionClose {}))?;
        assert!(fixture.service.registry().is_empty());
        Ok((hosted, reissued))
    });
    let (hosted, reissued) = run?;

    assert_clean(
        &output,
        &[
            hosted.pin.expose_secret(),
            hosted.credential.expose_secret(),
            reissued.expose_secret(),
            CHAT_BODY,
        ],
    );
    let session = text("session_id", hosted.session_id.as_str());
    assert_recorded(
        &output,
        "server.configured",
        &[
            text("mode", "local"),
            value("file_transfer", false),
            value("lan_discovery", false),
        ],
    );
    assert_recorded(&output, "connection.opened", &[text("route", "events")]);
    assert_recorded(
        &output,
        "connection.opened",
        &[text("route", "session_events")],
    );
    assert_recorded(&output, "session.created", std::slice::from_ref(&session));
    for (family, event_type) in [
        ("session", "session.join"),
        ("session", "session.join_approve"),
        ("chat", "chat.send"),
        ("session", "session.reconnect"),
        ("session", "session.close"),
    ] {
        assert_recorded(
            &output,
            "command.accepted",
            &[
                text("event_family", family),
                text("event_type", event_type),
                session.clone(),
            ],
        );
    }
    assert_recorded(
        &output,
        "connection.closed",
        &[
            text("close_reason", "peer_closed"),
            value("timed_out", false),
        ],
    );
    assert_recorded(
        &output,
        "session.ended",
        &[session, text("end_reason", "host_closed")],
    );
    Ok(())
}

#[test]
fn rejections_record_error_codes_without_client_text() -> TestResult {
    let (run, output) = capture(|| -> Result<_, Box<dyn Error>> {
        let mut fixture = Fixture::new(
            config(&[(keys::MAX_PIN_ATTEMPTS, "1")])?,
            RegistryOptions::for_tests(),
            Arc::new(DeterministicClock::new(NOW)),
        );
        let mut host = fixture.connect(1)?;
        let hosted = fixture.create(&mut host)?;

        // A connection that is not a participant addresses the session.
        let mut stranger = fixture.connect(2)?;
        let bytes = fixture.frame(Some(&hosted.session_id), chat(CHAT_BODY))?;
        stranger.handle_frame(&bytes);

        // A wrong PIN, then a second attempt over the PIN-attempt budget.
        let wrong = if hosted.pin.expose_secret() == "731946" {
            "731947"
        } else {
            "731946"
        };
        let wrong_pin = Pin::new(wrong)?;
        let mut requester = fixture.connect(3)?;
        fixture.join(&mut requester, &wrong_pin)?;
        fixture.join(&mut requester, &wrong_pin)?;

        // Frames that never become commands.
        let unknown =
            format!(r#"{{"v":1,"type":"{UNKNOWN_EVENT}","session":null,"payload":{{}}}}"#);
        stranger.handle_frame(unknown.as_bytes());
        stranger.handle_frame(b"not json: sentinel frame text");
        stranger.handle_binary_frame();

        // File transfer is disabled, so file metadata is refused unread.
        let receiver_id = host
            .binding()
            .participant_id()
            .cloned()
            .ok_or("expected the host's participant")?;
        let request = TransferCommand::Request(FileRequest {
            receiver_id,
            file_name: FILE_NAME.to_owned(),
            content_type: CONTENT_TYPE.to_owned(),
            size_bytes: 12,
            sha256: None,
        });
        fixture.send(&mut host, request)?;
        Ok((hosted, wrong))
    });
    let (hosted, wrong) = run?;

    assert_clean(
        &output,
        &[
            hosted.pin.expose_secret(),
            hosted.credential.expose_secret(),
            wrong,
            CHAT_BODY,
            UNKNOWN_EVENT,
            FILE_NAME,
            CONTENT_TYPE,
        ],
    );
    assert_recorded(
        &output,
        "command.rejected",
        &[
            text("event_family", "chat"),
            text("event_type", "chat.send"),
            text("error_code", "INVALID_RECONNECT_STATE"),
        ],
    );
    assert_recorded(
        &output,
        "command.rejected",
        &[
            text("event_type", "session.join"),
            text("error_code", "RATE_LIMITED"),
            text("limited_operation", "pin_attempt"),
        ],
    );
    assert_recorded(
        &output,
        "frame.unknown_event",
        &[
            value("event_name_bytes", UNKNOWN_EVENT.len()),
            text("error_code", "FEATURE_UNAVAILABLE"),
        ],
    );
    for frame in ["text", "binary"] {
        assert_recorded(
            &output,
            "frame.rejected",
            &[
                text("frame", frame),
                text("error_code", "MALFORMED_MESSAGE"),
            ],
        );
    }
    assert_recorded(
        &output,
        "command.rejected",
        &[
            text("event_family", "transfer"),
            text("event_type", "file.request"),
            text("error_code", "FEATURE_UNAVAILABLE"),
        ],
    );
    // A rejected command's addressed session is client-chosen, so only the
    // canonical session identifier of the accepted creation is recorded.
    let session = text("session_id", hosted.session_id.as_str());
    assert!(events(&output, "command.rejected")
        .iter()
        .all(|line| !line.contains(&session)));
    Ok(())
}

#[test]
fn lagging_connections_record_skipped_counts_without_chat_bodies() -> TestResult {
    let (run, output) = capture(|| -> Result<_, Box<dyn Error>> {
        let mut fixture = Fixture::new(
            config(&[])?,
            RegistryOptions::new(8, RegistryOptions::for_tests().max_sessions())?,
            Arc::new(DeterministicClock::new(NOW)),
        );
        let mut host = fixture.connect(1)?;
        let mut guest = fixture.connect(2)?;
        let hosted = fixture.create(&mut host)?;
        fixture.admit(&mut host, &mut guest, &hosted.pin)?;
        host.pending();
        // The guest reads nothing while the host sends more than its
        // channel holds.
        for n in 0..10 {
            fixture.send(&mut host, chat(&format!("{CHAT_BODY} {n}")))?;
        }
        let resynced = guest.pending();
        assert_eq!(
            resynced.first().map(Envelope::event_type),
            Some(EventType::SystemError)
        );
        Ok(hosted)
    });
    let hosted = run?;

    assert_clean(&output, &[hosted.pin.expose_secret(), CHAT_BODY]);
    let lines = events(&output, "connection.resynchronized");
    let [line] = lines.as_slice() else {
        return Err(format!("expected one resynchronization in:\n{output}").into());
    };
    assert!(line.contains(&text("session_id", hosted.session_id.as_str())));
    assert!(line.contains(&value("restored", true)));
    assert!(line.contains("skipped="));
    assert!(!line.contains("skipped=0"));
    Ok(())
}

#[tokio::test]
async fn shutdown_records_its_phases_and_closed_sessions() -> TestResult {
    let capture = Capture::default();
    let guard = tracing::subscriber::set_default(capture.subscriber());
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let hosted = fixture.create(&mut host)?;

    let report = Supervisor::new(fixture.service.clone()).shut_down().await;
    assert!(report.tasks_finished);
    assert_eq!(report.sessions_closed, 1);
    host.close(ConnectionEnd::Shutdown, false);
    let mut late = fixture.connect(2)?;
    assert!(
        fixture.create(&mut late).is_err(),
        "creation after shutdown"
    );
    drop(guard);
    let output = capture.output();

    assert_clean(
        &output,
        &[
            hosted.pin.expose_secret(),
            hosted.credential.expose_secret(),
        ],
    );
    let session = text("session_id", hosted.session_id.as_str());
    assert_recorded(&output, "shutdown.started", &[]);
    assert_recorded(
        &output,
        "session.ended",
        &[session, text("end_reason", "shutdown")],
    );
    assert_recorded(
        &output,
        "shutdown.finished",
        &[value("tasks_finished", true), value("sessions_closed", 1)],
    );
    assert!(events(&output, "shutdown.timed_out").is_empty());
    assert_recorded(
        &output,
        "connection.closed",
        &[text("close_reason", "shutdown")],
    );
    assert_recorded(
        &output,
        "command.rejected",
        &[
            text("event_type", "session.create"),
            text("error_code", "SESSION_UNAVAILABLE"),
        ],
    );
    Ok(())
}

#[test]
fn sweeps_record_expired_sessions() -> TestResult {
    let clock = Arc::new(WallClock(Mutex::new(NOW)));
    let (run, output) = capture(|| -> Result<_, Box<dyn Error>> {
        let mut fixture = Fixture::new(config(&[])?, RegistryOptions::for_tests(), clock.clone());
        let mut host = fixture.connect(1)?;
        let hosted = fixture.create(&mut host)?;
        let supervisor = Supervisor::new(fixture.service.clone());
        // A sweep that changes nothing records nothing.
        supervisor.sweep();
        let expires_at = fixture.service.registry().inspect(
            Realm::LocalNetwork,
            &hosted.session_id,
            |session| session.expires_at(),
        )?;
        clock.set(expires_at);
        let report = supervisor.sweep();
        assert_eq!(report.sessions_ended, 1);
        Ok(hosted)
    });
    let hosted = run?;

    assert_clean(
        &output,
        &[
            hosted.pin.expose_secret(),
            hosted.credential.expose_secret(),
        ],
    );
    assert_recorded(
        &output,
        "session.ended",
        &[
            text("session_id", hosted.session_id.as_str()),
            text("end_reason", "expired"),
        ],
    );
    let sweeps = events(&output, "supervisor.sweep");
    let [sweep] = sweeps.as_slice() else {
        return Err(format!("expected one sweep record in:\n{output}").into());
    };
    assert!(sweep.contains(&value("sessions_ended", 1)));
    Ok(())
}

#[tokio::test]
async fn origin_refusals_record_the_reason_without_the_header_value() -> TestResult {
    use rocket::http::{Header, Status};
    use rocket::local::asynchronous::Client;

    let capture = Capture::default();
    let guard = tracing::subscriber::set_default(capture.subscriber());
    let client = Client::tracked(crate::build_server(ServerOptions::new(config(&[])?))).await?;
    let cases = [
        (
            "/api/events",
            "https://sentinel-origin.example",
            "events",
            "mismatch",
        ),
        (
            "/api/sessions/ses_000102030405060708090a0b0c0d0e0f/events",
            "null",
            "session_events",
            "null",
        ),
        ("/api/events", "sentinel://garbage", "events", "malformed"),
    ];
    for (path, origin, _, _) in cases {
        let response = client
            .get(path)
            .header(Header::new("Connection", "Upgrade"))
            .header(Header::new("Upgrade", "websocket"))
            .header(Header::new("Sec-WebSocket-Version", "13"))
            .header(Header::new("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="))
            .header(Header::new("Origin", origin))
            .header(Header::new("Host", "127.0.0.1:8787"))
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Forbidden, "{origin}");
    }
    client.terminate().await;
    drop(guard);
    let output = capture.output();

    assert_clean(&output, &["sentinel-origin", "garbage", "127.0.0.1"]);
    for (_, _, route, reason) in cases {
        assert_recorded(
            &output,
            "connection.origin_rejected",
            &[
                text("mode", "local"),
                text("route", route),
                text("origin_rejection", reason),
            ],
        );
    }
    Ok(())
}

#[tokio::test]
async fn host_refusals_record_the_reason_without_the_header_values() -> TestResult {
    use rocket::http::{Header, Status};
    use rocket::local::asynchronous::Client;

    let capture = Capture::default();
    let guard = tracing::subscriber::set_default(capture.subscriber());
    let client = Client::tracked(crate::build_server(ServerOptions::new(config(&[])?))).await?;
    let session_path = "/api/sessions/ses_000102030405060708090a0b0c0d0e0f/events";
    let cases = [
        (
            "/api/events",
            vec!["sentinel-host.example:8787"],
            Some("http://sentinel-host.example:8787"),
            "events",
            "not_allowed",
        ),
        (
            session_path,
            vec!["sentinel-host.example"],
            None,
            "session_events",
            "not_allowed",
        ),
        (
            "/api/events",
            vec!["127.0.0.1:8787", "sentinel-twin.example"],
            Some("https://sentinel-origin.example"),
            "events",
            "repeated",
        ),
        (
            session_path,
            vec!["sentinel-bad::host"],
            None,
            "session_events",
            "malformed",
        ),
    ];
    for (path, hosts, origin, _, _) in &cases {
        let mut request = client
            .get(*path)
            .header(Header::new("Connection", "Upgrade"))
            .header(Header::new("Upgrade", "websocket"))
            .header(Header::new("Sec-WebSocket-Version", "13"))
            .header(Header::new("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="));
        for host in hosts {
            request = request.header(Header::new("Host", *host));
        }
        if let Some(origin) = *origin {
            request = request.header(Header::new("Origin", origin));
        }
        let response = request.dispatch().await;
        assert_eq!(response.status(), Status::Forbidden, "{hosts:?}");
    }
    // Without any Host header.
    let response = client
        .get("/api/events")
        .header(Header::new("Connection", "Upgrade"))
        .header(Header::new("Upgrade", "websocket"))
        .header(Header::new("Sec-WebSocket-Version", "13"))
        .header(Header::new("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="))
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::Forbidden);
    drop(response);
    client.terminate().await;
    drop(guard);
    let output = capture.output();

    assert_clean(&output, &["sentinel", "127.0.0.1", "8787"]);
    assert!(
        events(&output, "connection.origin_rejected").is_empty(),
        "the Host check runs first:\n{output}"
    );
    for (_, _, _, route, reason) in cases {
        assert_recorded(
            &output,
            "connection.host_rejected",
            &[
                text("mode", "local"),
                text("route", route),
                text("host_rejection", reason),
            ],
        );
    }
    assert_recorded(
        &output,
        "connection.host_rejected",
        &[text("route", "events"), text("host_rejection", "missing")],
    );
    Ok(())
}

#[test]
fn only_the_diagnostics_module_emits_tracing_events() -> TestResult {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let diagnostics = source.join("diagnostics");
    let mut offenders = Vec::new();
    let mut directories = vec![source];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let path = entry?.path();
            if path.is_dir() {
                if path != diagnostics {
                    directories.push(path);
                }
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path)?;
            if text.contains("tracing::") || text.contains("use tracing") {
                offenders.push(path);
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "tracing used outside diagnostics: {offenders:?}"
    );
    Ok(())
}
