//! Application builder tests, through Rocket's asynchronous local client and
//! through real sockets to a launched server.

use crate::config::{keys, ValidatedConfig};
use crate::server::rocket_config;
use crate::{build_server, ServerOptions, ServiceState, EVENTS_PATH, HEALTH_PATH};
use rocket::fairing::AdHoc;
use rocket::http::{Header, Status};
use rocket::local::asynchronous::Client;
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{SessionCommand, SessionCreate, SessionEvent, SessionJoin};
use skeleton_core::{
    ClientEnvelope, ClientEvent, Clock, ClockError, CommandContext, ConnectionBinding,
    ConnectionId, EventType, ProtocolCodec, RateScope, Realm, RequestId, ServerDecodeOutcome,
    ServerEnvelope, ServerEvent, Timestamp,
};
use std::error::Error;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

type TestResult = Result<(), Box<dyn Error>>;

/// The sample handshake key and accept value from RFC 6455, section 1.3.
const SAMPLE_KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const SAMPLE_ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

fn config(realm: Realm, pairs: &[(&str, &str)]) -> Result<ValidatedConfig, Box<dyn Error>> {
    let lookup = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned())
    };
    Ok(ValidatedConfig::from_lookup(realm, &lookup)?)
}

async fn client(config: ValidatedConfig) -> Result<Client, Box<dyn Error>> {
    Ok(Client::tracked(build_server(ServerOptions::new(config))).await?)
}

fn state(client: &Client) -> Result<ServiceState, Box<dyn Error>> {
    client
        .rocket()
        .state::<ServiceState>()
        .cloned()
        .ok_or_else(|| "ServiceState is not managed".into())
}

/// Creates one session directly through the managed state.
fn create_session(state: &ServiceState) -> TestResult {
    let context = CommandContext {
        realm: state.realm(),
        connection_id: ConnectionId::parse(format!("con_{:032x}", 1))?,
        binding: ConnectionBinding::Unbound,
        peer_scope: RateScope::Address(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        received_at: state.instant(),
        now: state.now()?,
    };
    let event = ClientEvent::from(SessionCommand::Create(SessionCreate {
        realm: state.realm(),
        display_name: RequestedDisplayName::new("calm-otter-07"),
    }));
    let request_id = RequestId::parse(format!("req_{:032x}", 1))?;
    let envelope = ClientEnvelope::new(None, Some(request_id), event)?;
    let committed = state.execute(&context, envelope)?;
    state.finish_transition(committed);
    Ok(())
}

fn upgrade_headers() -> [Header<'static>; 4] {
    [
        Header::new("Connection", "Upgrade"),
        Header::new("Upgrade", "websocket"),
        Header::new("Sec-WebSocket-Version", "13"),
        Header::new("Sec-WebSocket-Key", SAMPLE_KEY),
    ]
}

/// The Public Demo URL the hosted fixtures configure.
const PUBLIC_URL: &str = "https://localchat-web.onrender.com";
/// The `Host` header a browser sends to the Public Demo.
const PUBLIC_HOST: &str = "localchat-web.onrender.com";
/// The `Host` header a browser sends to a local server.
const LOCAL_HOST: &str = "127.0.0.1:8787";
/// The `Origin` of a page served by that local server.
const LOCAL_ORIGIN: &str = "http://127.0.0.1:8787";
/// The `Origin` of an unrelated site.
const CROSS_SITE: &str = "https://evil.example";

/// The settings of a valid hosted-mode configuration.
fn hosted_pairs() -> [(&'static str, &'static str); 3] {
    [
        (keys::ENV, "demo"),
        (keys::PORT, "10000"),
        (keys::PUBLIC_URL, PUBLIC_URL),
    ]
}

/// Sends a WebSocket upgrade for `path` from `remote` with an optional
/// `Origin` and `Host`, and returns the status and whether the server
/// completed the handshake.
async fn upgrade_with(
    client: &Client,
    path: &str,
    remote: SocketAddr,
    origin: Option<&str>,
    host: Option<&str>,
) -> (Status, bool) {
    let mut request = client.get(path.to_owned()).remote(remote);
    for header in upgrade_headers() {
        request = request.header(header);
    }
    if let Some(origin) = origin {
        request = request.header(Header::new("Origin", origin.to_owned()));
    }
    if let Some(host) = host {
        request = request.header(Header::new("Host", host.to_owned()));
    }
    let response = request.dispatch().await;
    let upgraded = response.headers().get_one("Sec-WebSocket-Accept") == Some(SAMPLE_ACCEPT);
    (response.status(), upgraded)
}

/// Asserts that an upgrade completed its handshake, or was refused with
/// `403 Forbidden` and no handshake. Rocket's local client does not switch
/// protocols, so an accepted upgrade is recognized by its
/// `Sec-WebSocket-Accept` value.
fn assert_upgrade((status, upgraded): (Status, bool), accepted: bool, case: &str) {
    if accepted {
        assert!(upgraded && status != Status::Forbidden, "{case}: {status}");
    } else {
        assert_eq!((status, upgraded), (Status::Forbidden, false), "{case}");
    }
}

/// Both upgrade routes, with a well-formed session identifier.
fn upgrade_paths() -> [String; 2] {
    [
        EVENTS_PATH.to_owned(),
        format!("/api/sessions/ses_{:032x}/events", 1),
    ]
}

#[tokio::test]
async fn health_reports_readiness_without_session_details() -> TestResult {
    let client = client(config(Realm::LocalNetwork, &[])?).await?;
    let state = state(&client)?;
    create_session(&state)?;
    assert_eq!(state.registry().len(), 1);

    let response = client.get(HEALTH_PATH).dispatch().await;
    assert_eq!(response.status(), Status::Ok);
    assert_eq!(response.into_string().await.as_deref(), Some("ok"));

    state.begin_shutdown();
    let response = client.get(HEALTH_PATH).dispatch().await;
    assert_eq!(response.status(), Status::ServiceUnavailable);
    assert_eq!(
        response.into_string().await.as_deref(),
        Some("shutting down")
    );
    client.terminate().await;
    Ok(())
}

#[tokio::test]
async fn the_server_manages_one_state_and_uses_the_configured_listener() -> TestResult {
    let hosted = config(Realm::HostedWeb, &hosted_pairs())?;
    let client = client(hosted.clone()).await?;
    let state = state(&client)?;
    assert_eq!(state.realm(), Realm::HostedWeb);
    assert_eq!(state.registry().realm(), Realm::HostedWeb);
    assert_eq!(state.dispatcher().realm(), Realm::HostedWeb);
    assert_eq!(state.config(), &hosted);
    assert!(state.registry().is_empty());

    let rocket = client.rocket().config();
    assert_eq!(rocket.address, hosted.bind().ip());
    assert_eq!(rocket.port, 10000);
    assert_eq!(
        rocket.ip_header, None,
        "forwarding headers are never trusted"
    );
    assert_eq!(
        u64::from(rocket.shutdown.grace),
        hosted.limits().shutdown_timeout().as_secs()
    );
    client.terminate().await;
    Ok(())
}

#[tokio::test]
async fn websocket_routes_upgrade_only_websocket_requests() -> TestResult {
    let client = client(config(Realm::LocalNetwork, &[])?).await?;
    let remote = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 50_000));
    // Returns the status and `Sec-WebSocket-Accept` value for `path`.
    let probe = |path: String, upgrade: bool| {
        let client = &client;
        async move {
            let mut request = client.get(path).remote(remote);
            if upgrade {
                for header in upgrade_headers() {
                    request = request.header(header);
                }
                request = request.header(Header::new("Host", LOCAL_HOST));
            }
            let response = request.dispatch().await;
            let accept = response
                .headers()
                .get_one("Sec-WebSocket-Accept")
                .map(str::to_owned);
            (response.status(), accept)
        }
    };

    // A plain request is not upgraded.
    let (status, accept) = probe(EVENTS_PATH.to_owned(), false).await;
    assert_eq!((status, accept), (Status::BadRequest, None));

    let (_, accept) = probe(EVENTS_PATH.to_owned(), true).await;
    assert_eq!(accept.as_deref(), Some(SAMPLE_ACCEPT));

    // A well-formed session identifier is accepted without revealing
    // whether the session exists; a malformed one is not found.
    let (_, accept) = probe(format!("/api/sessions/ses_{:032x}/events", 1), true).await;
    assert_eq!(accept.as_deref(), Some(SAMPLE_ACCEPT));
    let (status, accept) = probe("/api/sessions/not-a-session/events".to_owned(), true).await;
    assert_eq!((status, accept), (Status::NotFound, None));

    client.terminate().await;
    Ok(())
}

#[tokio::test]
async fn local_mode_upgrades_only_terminal_and_same_origin_clients() -> TestResult {
    let remote = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 50_000));
    // The rule follows the deployment mode, so LocalChat Web in local
    // development behaves like the TUI server.
    for realm in Realm::ALL {
        let client = client(config(realm, &[])?).await?;
        for path in upgrade_paths() {
            for (origin, host, accepted) in [
                // Terminal clients send no Origin.
                (None, Some(LOCAL_HOST), true),
                // Every local-mode upgrade needs an allowed Host.
                (None, None, false),
                (Some(LOCAL_ORIGIN), Some(LOCAL_HOST), true),
                (Some("http://LOCALHOST:8787"), Some("localhost:8787"), true),
                (Some(CROSS_SITE), Some(LOCAL_HOST), false),
                (Some("null"), Some(LOCAL_HOST), false),
                (Some("http://127.0.0.1:8787/"), Some(LOCAL_HOST), false),
                (Some("http://127.0.0.1:9999"), Some(LOCAL_HOST), false),
                // Without a Host header nothing can match.
                (Some(LOCAL_ORIGIN), None, false),
            ] {
                let outcome = upgrade_with(&client, &path, remote, origin, host).await;
                assert_upgrade(
                    outcome,
                    accepted,
                    &format!("{realm:?} {path} {origin:?} {host:?}"),
                );
            }
        }
        // The Origin check runs before the session identifier is parsed.
        let malformed = "/api/sessions/not-a-session/events";
        assert_eq!(
            upgrade_with(
                &client,
                malformed,
                remote,
                Some(CROSS_SITE),
                Some(LOCAL_HOST)
            )
            .await,
            (Status::Forbidden, false)
        );
        assert_eq!(
            upgrade_with(&client, malformed, remote, None, Some(LOCAL_HOST)).await,
            (Status::NotFound, false)
        );
        client.terminate().await;
    }
    Ok(())
}

#[tokio::test]
async fn local_mode_upgrades_only_allowed_hosts() -> TestResult {
    let remote = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 50_000));
    let listed = (keys::ALLOWED_HOSTS, "Laptop.Local, desk-01.lan");
    for realm in Realm::ALL {
        let client = client(config(realm, &[listed])?).await?;
        for path in upgrade_paths() {
            for (origin, host, accepted) in [
                // DNS rebinding: the page is same-origin with its own name.
                (
                    Some("http://evil.example:8787"),
                    Some("evil.example:8787"),
                    false,
                ),
                (None, Some("evil.example:8787"), false),
                (None, Some("127.0.0.1:8787"), true),
                (None, Some("192.168.1.42"), true),
                (None, Some("[::1]:8787"), true),
                (None, Some("[fe80::1]"), true),
                (Some("http://[::1]:8787"), Some("[::1]:8787"), true),
                (None, Some("localhost"), true),
                (None, Some("LocalHost:8787"), true),
                (None, Some("laptop.local:8787"), true),
                (None, Some("LAPTOP.LOCAL"), true),
                (
                    Some("http://laptop.local:8787"),
                    Some("Laptop.Local:8787"),
                    true,
                ),
                (None, Some("desk-01.lan:9000"), true),
                (None, Some("foo.localhost:8787"), false),
                (None, Some("localhost."), false),
                (None, Some("other.lan"), false),
                (None, Some("::1"), false),
                (None, Some("127.0.0.1:99999"), false),
                (None, Some("127.0.0.1:008787"), false),
                (None, Some(""), false),
            ] {
                let outcome = upgrade_with(&client, &path, remote, origin, host).await;
                assert_upgrade(
                    outcome,
                    accepted,
                    &format!("{realm:?} {path} {origin:?} {host:?}"),
                );
            }
            // A repeated Host header is refused even when both are allowed.
            let mut request = client.get(path.clone()).remote(remote);
            for header in upgrade_headers() {
                request = request.header(header);
            }
            let response = request
                .header(Header::new("Host", LOCAL_HOST))
                .header(Header::new("Host", LOCAL_HOST))
                .dispatch()
                .await;
            assert_eq!(response.status(), Status::Forbidden, "{realm:?} {path}");
            assert_eq!(response.headers().get_one("Sec-WebSocket-Accept"), None);
        }
        // The Host check also runs before the session identifier is parsed.
        assert_eq!(
            upgrade_with(
                &client,
                "/api/sessions/not-a-session/events",
                remote,
                None,
                Some("evil.example")
            )
            .await,
            (Status::Forbidden, false)
        );
        client.terminate().await;
    }

    // Without configuration only IP literals and localhost are allowed.
    let client = client(config(Realm::LocalNetwork, &[])?).await?;
    let outcome = upgrade_with(&client, EVENTS_PATH, remote, None, Some("laptop.local")).await;
    assert_upgrade(outcome, false, "unlisted laptop.local");
    client.terminate().await;
    Ok(())
}

#[tokio::test]
async fn hosted_mode_upgrades_only_the_public_origin() -> TestResult {
    let client = client(config(Realm::HostedWeb, &hosted_pairs())?).await?;
    let remote = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 50_000));
    for path in upgrade_paths() {
        for (origin, host, accepted) in [
            (Some(PUBLIC_URL), Some(PUBLIC_HOST), true),
            (
                Some("https://LocalChat-Web.onrender.com:443"),
                Some(PUBLIC_HOST),
                true,
            ),
            (None, Some(PUBLIC_HOST), false),
            (Some("null"), Some(PUBLIC_HOST), false),
            (Some(CROSS_SITE), Some(PUBLIC_HOST), false),
            (
                Some("http://localchat-web.onrender.com"),
                Some(PUBLIC_HOST),
                false,
            ),
            // Matching Host is not enough in hosted mode.
            (Some(CROSS_SITE), Some("evil.example"), false),
            (Some("not an origin"), Some(PUBLIC_HOST), false),
            // Hosted mode does not apply the local-mode Host allowlist.
            (Some(PUBLIC_URL), Some("evil.example:8787"), true),
            (Some(PUBLIC_URL), Some("foo.localhost"), true),
            (Some(PUBLIC_URL), None, true),
        ] {
            let outcome = upgrade_with(&client, &path, remote, origin, host).await;
            assert_upgrade(outcome, accepted, &format!("{path} {origin:?} {host:?}"));
        }
    }
    client.terminate().await;
    Ok(())
}

#[tokio::test]
async fn refused_origins_and_hosts_spend_no_connection_budget_and_track_no_task() -> TestResult {
    let one_connection = (keys::MAX_WEBSOCKET_CONNECTIONS, "1");
    let [env, port, url] = hosted_pairs();
    let cases = [
        (
            config(Realm::LocalNetwork, &[one_connection])?,
            Some(CROSS_SITE),
            LOCAL_HOST,
        ),
        // Refused for its Host, with and without an Origin.
        (
            config(Realm::LocalNetwork, &[one_connection])?,
            None,
            "evil.example:8787",
        ),
        (
            config(Realm::LocalNetwork, &[one_connection])?,
            Some("http://evil.example:8787"),
            "evil.example:8787",
        ),
        (
            config(Realm::HostedWeb, &[env, port, url, one_connection])?,
            None,
            PUBLIC_HOST,
        ),
    ];
    for (config, origin, host) in cases {
        let client = client(config).await?;
        let state = state(&client)?;
        let address = Ipv4Addr::new(10, 0, 0, 7);
        let remote = SocketAddr::from((address, 50_000));
        // Only the supervisor started on liftoff is tracked.
        let tracked = state.tasks().len();
        for path in upgrade_paths() {
            for _ in 0..3 {
                let outcome = upgrade_with(&client, &path, remote, origin, Some(host)).await;
                assert_eq!(outcome, (Status::Forbidden, false));
            }
        }
        assert_eq!(
            state.tasks().len(),
            tracked,
            "a refused upgrade was tracked"
        );
        // The peer's single connection token is still unspent.
        let peer = Some(IpAddr::V4(address));
        state.admit(peer)?;
        assert!(state.admit(peer).is_err(), "the budget is one connection");
        client.terminate().await;
    }
    Ok(())
}

#[tokio::test]
async fn rocket_shutdown_runs_graceful_shutdown() -> TestResult {
    let client = client(config(Realm::LocalNetwork, &[])?).await?;
    let state = state(&client)?;
    create_session(&state)?;
    assert!(!state.is_shutting_down());
    assert!(!state.tasks().is_closed());

    client.terminate().await;
    assert!(state.is_shutting_down());
    assert!(state.shutdown_token().is_cancelled());
    assert!(state.tasks().is_closed());
    // Every tracked task has finished and no session is left.
    assert!(state.tasks().is_empty());
    assert!(state.registry().is_empty());
    Ok(())
}

const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);
const TEXT: u8 = 0x1;
const CLOSE: u8 = 0x8;
/// RFC 6455 close code 1001, "going away".
const GOING_AWAY: [u8; 2] = 1001_u16.to_be_bytes();

/// Writes one masked client text frame.
fn write_text(stream: &mut TcpStream, payload: &[u8]) -> io::Result<()> {
    let mask = [0x37_u8, 0xfa, 0x21, 0x3d];
    let mut frame = vec![0x80 | TEXT];
    if let Ok(short) = u8::try_from(payload.len()) {
        if short < 126 {
            frame.push(0x80 | short);
        }
    }
    if frame.len() == 1 {
        let length = u16::try_from(payload.len()).map_err(io::Error::other)?;
        frame.push(0x80 | 126);
        frame.extend(length.to_be_bytes());
    }
    frame.extend(mask);
    frame.extend(
        payload
            .iter()
            .zip(mask.iter().cycle())
            .map(|(byte, key)| byte ^ key),
    );
    stream.write_all(&frame)
}

/// Reads one unmasked server frame and returns its opcode and payload.
fn read_frame(stream: &mut TcpStream) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0_u8; 2];
    stream.read_exact(&mut head)?;
    let [first, second] = head;
    let length = match second & 0x7f {
        126 => {
            let mut bytes = [0_u8; 2];
            stream.read_exact(&mut bytes)?;
            usize::from(u16::from_be_bytes(bytes))
        }
        127 => {
            let mut bytes = [0_u8; 8];
            stream.read_exact(&mut bytes)?;
            usize::try_from(u64::from_be_bytes(bytes)).map_err(io::Error::other)?
        }
        short => usize::from(short),
    };
    let mut payload = vec![0_u8; length];
    stream.read_exact(&mut payload)?;
    Ok((first & 0x0f, payload))
}

/// Performs the opening handshake and returns the response head.
fn handshake(stream: &mut TcpStream, path: &str) -> io::Result<String> {
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {SAMPLE_KEY}\r\n\r\n"
    );
    stream.write_all(request.as_bytes())?;
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 4096 {
        stream.read_exact(&mut byte)?;
        head.extend(byte);
    }
    String::from_utf8(head).map_err(io::Error::other)
}

/// A launched server: its port, its Rocket shutdown handle, its managed
/// state, and the task running it.
struct Launched {
    port: u16,
    shutdown: rocket::Shutdown,
    state: ServiceState,
    server: tokio::task::JoinHandle<Result<rocket::Rocket<rocket::Ignite>, rocket::Error>>,
}

impl Launched {
    /// Shuts the server down through Rocket and waits for it to finish.
    async fn stop(self) -> TestResult {
        self.shutdown.notify();
        tokio::time::timeout(SOCKET_TIMEOUT, self.server).await???;
        Ok(())
    }
}

/// Launches a server for `options` on a free local port.
async fn launch(options: ServerOptions) -> Result<Launched, Box<dyn Error>> {
    let listener = rocket::Config {
        port: 0,
        ..rocket_config(options.config())
    };
    let (launched, liftoff) = tokio::sync::oneshot::channel();
    let rocket = build_server(options)
        .configure(listener)
        .attach(AdHoc::on_liftoff("test listener", move |rocket| {
            Box::pin(async move {
                let state = rocket.state::<ServiceState>().cloned();
                let _ = launched.send((rocket.config().port, rocket.shutdown(), state));
            })
        }));
    let server = tokio::spawn(rocket.launch());
    let (port, shutdown, state) = tokio::time::timeout(SOCKET_TIMEOUT, liftoff).await??;
    Ok(Launched {
        port,
        shutdown,
        state: state.ok_or("ServiceState is not managed")?,
        server,
    })
}

/// Opens a WebSocket connection to `path`.
fn open(port: u16, path: &str) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(SOCKET_TIMEOUT))?;
    let head = handshake(&mut stream, path)?;
    if head.starts_with("HTTP/1.1 101") {
        Ok(stream)
    } else {
        Err(io::Error::other(format!("upgrade refused: {head}")))
    }
}

/// How long to wait for a frame that must not arrive after a close frame.
const AFTER_CLOSE_TIMEOUT: Duration = Duration::from_millis(500);

/// Reads every frame up to and including the close frame, and checks that
/// nothing follows it. Returns the text payloads and the close payload.
fn read_until_close(stream: &mut TcpStream) -> io::Result<(Vec<Vec<u8>>, Vec<u8>)> {
    let mut texts = Vec::new();
    for _ in 0..32 {
        let (opcode, payload) = read_frame(stream)?;
        match opcode {
            TEXT => texts.push(payload),
            CLOSE => {
                // The stream ends, or stays silent, after the close frame.
                stream.set_read_timeout(Some(AFTER_CLOSE_TIMEOUT))?;
                return match read_frame(stream) {
                    Ok((opcode, _)) => Err(io::Error::other(format!(
                        "frame with opcode {opcode} followed the close frame"
                    ))),
                    Err(_) => Ok((texts, payload)),
                };
            }
            _ => {}
        }
    }
    Err(io::Error::other("no close frame"))
}

/// Decodes one server text frame.
fn decode(state: &ServiceState, payload: &[u8]) -> Result<ServerEnvelope, Box<dyn Error>> {
    match state.codec().decode_server(payload)? {
        ServerDecodeOutcome::Known(envelope) => Ok(envelope),
        other => Err(format!("unexpected frame {other:?}").into()),
    }
}

fn event_types(state: &ServiceState, texts: &[Vec<u8>]) -> Result<Vec<EventType>, Box<dyn Error>> {
    texts
        .iter()
        .map(|payload| Ok(decode(state, payload)?.event_type()))
        .collect()
}

/// Encodes one client command with request identifier `n`.
fn command(
    state: &ServiceState,
    n: u128,
    event: impl Into<ClientEvent>,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let request_id = RequestId::parse(format!("req_{n:032x}"))?;
    let envelope = ClientEnvelope::new(None, Some(request_id), event.into())?;
    Ok(state.codec().encode_client(&envelope)?)
}

fn create_command(state: &ServiceState) -> Result<Vec<u8>, Box<dyn Error>> {
    let create = SessionCommand::Create(SessionCreate {
        realm: Realm::LocalNetwork,
        display_name: RequestedDisplayName::new("calm-otter-07"),
    });
    command(state, 1, create)
}

/// Opens a connection, creates a session on it, and returns the connection
/// and the `session.created` payload.
async fn host(port: u16, create: Vec<u8>) -> Result<(TcpStream, Vec<u8>), Box<dyn Error>> {
    let hosted = tokio::task::spawn_blocking(move || -> io::Result<_> {
        let mut stream = open(port, EVENTS_PATH)?;
        write_text(&mut stream, &create)?;
        let (_, created) = read_frame(&mut stream)?;
        Ok((stream, created))
    });
    Ok(tokio::time::timeout(SOCKET_TIMEOUT, hosted).await???)
}

/// A wall clock that moves only when told to.
struct WallClock(Mutex<Timestamp>);

impl Clock for WallClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        Ok(*self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[tokio::test]
async fn shutdown_notifies_every_open_connection_once_and_empties_the_registry() -> TestResult {
    let launched = launch(ServerOptions::new(config(Realm::LocalNetwork, &[])?)).await?;
    let (port, state) = (launched.port, launched.state.clone());

    // A host with a session, a requester waiting for approval, and a
    // connection that is in no session.
    let (host, created) = host(port, create_command(&state)?).await?;
    let created = decode(&state, &created)?;
    let ServerEvent::Session(SessionEvent::Created(created)) = created.event() else {
        return Err("expected session.created".into());
    };
    let join = command(
        &state,
        2,
        SessionCommand::Join(SessionJoin {
            realm: Realm::LocalNetwork,
            pin: created.pin.clone(),
            display_name: RequestedDisplayName::new("brave-heron-11"),
        }),
    )?;
    let opened = tokio::task::spawn_blocking(move || -> io::Result<_> {
        let mut requester = open(port, EVENTS_PATH)?;
        write_text(&mut requester, &join)?;
        let (_, pending) = read_frame(&mut requester)?;
        let idle = open(port, EVENTS_PATH)?;
        Ok((requester, pending, idle))
    });
    let (requester, pending, idle) = tokio::time::timeout(SOCKET_TIMEOUT, opened).await???;
    assert_eq!(
        decode(&state, &pending)?.event_type(),
        EventType::SessionJoinPending
    );

    // Graceful shutdown through Rocket runs the supervisor's shutdown.
    launched.shutdown.notify();
    let read = tokio::task::spawn_blocking(move || -> io::Result<Vec<_>> {
        [host, requester, idle]
            .into_iter()
            .map(|mut stream| read_until_close(&mut stream))
            .collect()
    });
    let connections = tokio::time::timeout(SOCKET_TIMEOUT, read).await???;
    assert_eq!(connections.len(), 3);
    for (texts, close) in &connections {
        let types = event_types(&state, texts)?;
        let notices = types
            .iter()
            .filter(|event_type| **event_type == EventType::ServerShutdown)
            .count();
        assert_eq!(notices, 1, "{types:?}");
        assert_eq!(types.last(), Some(&EventType::ServerShutdown), "{types:?}");
        assert_eq!(close.get(..2), Some(GOING_AWAY.as_slice()));
    }

    tokio::time::timeout(SOCKET_TIMEOUT, launched.server).await???;
    assert!(state.is_shutting_down());
    assert!(state.tasks().is_empty());
    assert!(state.registry().is_empty());
    Ok(())
}

#[tokio::test]
async fn upgrades_after_shutdown_begins_are_turned_away_without_admission() -> TestResult {
    // One connection per peer: a second admission would be rate limited.
    let config = config(
        Realm::LocalNetwork,
        &[(keys::MAX_WEBSOCKET_CONNECTIONS, "1")],
    )?;
    let launched = launch(ServerOptions::new(config)).await?;
    let (port, state) = (launched.port, launched.state.clone());
    state.begin_shutdown();

    let turned_away = tokio::task::spawn_blocking(move || -> io::Result<Vec<_>> {
        (0..2)
            .map(|_| read_until_close(&mut open(port, EVENTS_PATH)?))
            .collect()
    });
    let connections = tokio::time::timeout(SOCKET_TIMEOUT, turned_away).await???;
    for (texts, close) in &connections {
        let [notice] = texts.as_slice() else {
            return Err(format!("expected one notice, got {}", texts.len()).into());
        };
        let notice = decode(&state, notice)?;
        assert_eq!(notice.event_type(), EventType::ServerShutdown);
        assert_eq!(notice.session(), None);
        assert_eq!(close.get(..2), Some(GOING_AWAY.as_slice()));
    }
    launched.stop().await
}

/// Sends an upgrade request with `Host: 127.0.0.1:<port>` and the optional
/// `Origin`, and returns the response head.
fn raw_upgrade(port: u16, origin: Option<&str>) -> io::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(SOCKET_TIMEOUT))?;
    let origin = origin.map_or_else(String::new, |origin| format!("Origin: {origin}\r\n"));
    let request = format!(
        "GET {EVENTS_PATH} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{origin}Connection: Upgrade\r\n\
         Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {SAMPLE_KEY}\r\n\r\n"
    );
    stream.write_all(request.as_bytes())?;
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 4096 {
        stream.read_exact(&mut byte)?;
        head.extend(byte);
    }
    String::from_utf8(head).map_err(io::Error::other)
}

#[tokio::test]
async fn a_refused_origin_gets_a_plain_403_before_the_upgrade() -> TestResult {
    let launched = launch(ServerOptions::new(config(Realm::LocalNetwork, &[])?)).await?;
    let port = launched.port;
    let heads = tokio::task::spawn_blocking(move || -> io::Result<Vec<String>> {
        let same_origin = format!("http://127.0.0.1:{port}");
        [
            Some(CROSS_SITE),
            Some("null"),
            Some(same_origin.as_str()),
            None,
        ]
        .into_iter()
        .map(|origin| raw_upgrade(port, origin))
        .collect()
    });
    let heads = tokio::time::timeout(SOCKET_TIMEOUT, heads).await???;
    let [cross_site, null, same_origin, terminal] = heads.as_slice() else {
        return Err("expected four responses".into());
    };
    for refused in [cross_site, null] {
        assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
        assert!(!refused.contains("Sec-WebSocket-Accept"), "{refused}");
        assert!(!refused.to_ascii_lowercase().contains("upgrade: websocket"));
    }
    for accepted in [same_origin, terminal] {
        assert!(accepted.starts_with("HTTP/1.1 101"), "{accepted}");
    }
    assert!(launched.state.registry().is_empty());
    launched.stop().await
}

/// Sends an upgrade request to the events route whose `Host` and `Origin`
/// lines are exactly `lines`, and returns the response head.
fn raw_upgrade_lines(port: u16, lines: &str) -> io::Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(SOCKET_TIMEOUT))?;
    let request = format!(
        "GET {EVENTS_PATH} HTTP/1.1\r\n{lines}Connection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {SAMPLE_KEY}\r\n\r\n"
    );
    stream.write_all(request.as_bytes())?;
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 4096 {
        stream.read_exact(&mut byte)?;
        head.extend(byte);
    }
    String::from_utf8(head).map_err(io::Error::other)
}

#[tokio::test]
async fn a_refused_host_gets_a_plain_403_from_a_real_listener() -> TestResult {
    // One connection token, so a refused upgrade that spent it would show.
    let config = config(
        Realm::LocalNetwork,
        &[(keys::MAX_WEBSOCKET_CONNECTIONS, "1")],
    )?;
    let launched = launch(ServerOptions::new(config)).await?;
    let (port, state) = (launched.port, launched.state.clone());
    let tracked = state.tasks().len();
    let heads = tokio::task::spawn_blocking(move || -> io::Result<Vec<(String, String)>> {
        let refused = [
            String::new(),
            format!("Host: 127.0.0.1:{port}\r\nHost: 127.0.0.1:{port}\r\n"),
            format!("Host: evil.example:{port}\r\nOrigin: http://evil.example:{port}\r\n"),
            format!("Host: evil.example:{port}\r\n"),
            "Host: 127.0.0.1:99999\r\n".to_owned(),
            format!("Host: foo.localhost:{port}\r\n"),
        ];
        refused
            .into_iter()
            .map(|lines| Ok((raw_upgrade_lines(port, &lines)?, lines)))
            .collect()
    });
    let heads = tokio::time::timeout(SOCKET_TIMEOUT, heads).await???;
    for (head, lines) in &heads {
        assert!(head.starts_with("HTTP/1.1 403"), "{lines:?}: {head}");
        assert!(!head.contains("Sec-WebSocket-Accept"), "{lines:?}: {head}");
    }
    assert_eq!(
        state.tasks().len(),
        tracked,
        "a refused upgrade was tracked"
    );
    // The loopback peer's single connection token is still unspent.
    let peer = Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
    state.admit(peer)?;
    assert!(state.admit(peer).is_err(), "the budget is one connection");

    let accepted = tokio::task::spawn_blocking(move || {
        raw_upgrade_lines(port, &format!("Host: localhost:{port}\r\n"))
    });
    let accepted = tokio::time::timeout(SOCKET_TIMEOUT, accepted).await???;
    assert!(accepted.starts_with("HTTP/1.1 101"), "{accepted}");
    assert!(state.registry().is_empty());
    launched.stop().await
}

#[tokio::test]
async fn the_launched_server_expires_sessions_on_its_own() -> TestResult {
    let config = config(Realm::LocalNetwork, &[])?;
    let created_at = Timestamp::from_unix_millis(1_700_000_000_000);
    let clock = Arc::new(WallClock(Mutex::new(created_at)));
    let options = ServerOptions::new(config).with_clock(clock.clone());
    let launched = launch(options).await?;
    let (port, state) = (launched.port, launched.state.clone());

    let (mut host, _) = host(port, create_command(&state)?).await?;
    let session_id = state
        .registry()
        .session_ids()
        .into_iter()
        .next()
        .ok_or("expected the created session")?;
    let expires_at = state
        .registry()
        .inspect(Realm::LocalNetwork, &session_id, |session| {
            session.expires_at()
        })?;

    // The supervisor started on liftoff applies the deadline within one
    // sweep interval.
    *clock.0.lock().unwrap_or_else(PoisonError::into_inner) = expires_at;
    let expired = tokio::task::spawn_blocking(move || -> io::Result<_> {
        let (_, expired) = read_frame(&mut host)?;
        Ok((host, expired))
    });
    let (mut host, expired) = tokio::time::timeout(SOCKET_TIMEOUT, expired).await???;
    let expired = decode(&state, &expired)?;
    assert_eq!(expired.event_type(), EventType::SessionExpired);
    assert_eq!(expired.session(), Some(&session_id));
    assert!(state.registry().is_empty());

    // The detached connection still gets the shutdown notice.
    launched.shutdown.notify();
    let read = tokio::task::spawn_blocking(move || read_until_close(&mut host));
    let (texts, _) = tokio::time::timeout(SOCKET_TIMEOUT, read).await???;
    assert_eq!(event_types(&state, &texts)?, [EventType::ServerShutdown]);
    tokio::time::timeout(SOCKET_TIMEOUT, launched.server).await???;
    Ok(())
}
