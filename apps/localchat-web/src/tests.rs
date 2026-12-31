//! LocalChat Web composition tests, through Rocket's local client.

use crate::assets::{
    content_security_policy, names_module, APP_MODULE, CDN_ORIGIN, GENERATED_SUFFIX_VALUES, ICONS,
    STYLESHEET,
};
use crate::branding::{ISOLATION_NOTICE, PUBLIC_DEMO, SESSION_EVENTS_TEMPLATE, STYLING};
use crate::web::{build, BuildError};
use rocket::http::{Header, Status};
use rocket::local::blocking::Client;
use skeleton_core::identity::{validate_display_name, NamePolicy, ADJECTIVES, ANIMALS};
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{SessionCommand, SessionCreate};
use skeleton_core::{
    ClientEnvelope, ClientEvent, CommandContext, ConnectionBinding, ConnectionId, DecodeOutcome,
    DomainError, ErrorCode, EventType, ProtocolCodec, RateScope, Realm, RequestId,
    ServerDecodeOutcome, ServerEnvelope, ServerEvent, SessionId,
};
use skeleton_server::config::keys;
use skeleton_server::{session_events_path, ServiceState, ValidatedConfig};
use skeleton_web::{
    StylingPath, DAISYUI_CDN_STYLESHEET, REQUIRED_LABELS, SHELL_MODULES,
    TAILWIND_BROWSER_CDN_SCRIPT,
};
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr};

type TestResult = Result<(), Box<dyn Error>>;

fn config(realm: Realm, pairs: &[(&str, &str)]) -> Result<ValidatedConfig, Box<dyn Error>> {
    let lookup = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned())
    };
    Ok(ValidatedConfig::from_lookup(realm, &lookup)?)
}

fn client_with(pairs: &[(&str, &str)]) -> Result<Client, Box<dyn Error>> {
    Ok(Client::tracked(build(config(Realm::HostedWeb, pairs)?)?)?)
}

fn client() -> Result<Client, Box<dyn Error>> {
    client_with(&[])
}

fn page(client: &Client) -> Result<String, Box<dyn Error>> {
    let response = client.get("/").dispatch();
    assert_eq!(response.status(), Status::Ok);
    Ok(response.into_string().ok_or("the page has no body")?)
}

fn state(client: &Client) -> Result<ServiceState, Box<dyn Error>> {
    client
        .rocket()
        .state::<ServiceState>()
        .cloned()
        .ok_or_else(|| "ServiceState is not managed".into())
}

#[test]
fn the_page_identifies_the_public_demo_and_shows_every_required_label() -> TestResult {
    let client = client()?;
    let page = page(&client)?;
    for label in REQUIRED_LABELS {
        assert!(page.contains(&format!(">{label}<")), "missing {label}");
    }
    for fragment in [
        "<title>LocalChat Web</title>",
        ">Welcome to LocalChat Web<",
        "<span class=\"lc-context-item\">Hosted web session</span>",
        "<span class=\"lc-context-item\">Public demo</span>",
        "data-realm=\"hosted_web\"",
        "data-feature-tic-tac-toe=\"available\"",
        "data-feature=\"tic-tac-toe\">Tic-tac-toe</button>",
        "data-feature-file-transfer=\"available\"",
        "data-feature=\"file-transfer\">Files</button>",
        "id=\"files-panel\"",
        "id=\"game-panel\"",
        "id=\"invitation-list\"",
        "<dt>LAN discovery</dt><dd>Off</dd>",
        "<dt>Sessions</dt><dd>Temporary, kept in memory only</dd>",
    ] {
        assert!(page.contains(fragment), "missing {fragment}");
    }
    assert!(page.contains(&format!(
        "<p id=\"hosting-notice\" class=\"lc-notice text-sm\">{ISOLATION_NOTICE}</p>"
    )));
    assert_eq!(
        ISOLATION_NOTICE,
        "Hosted web sessions are separate from local network sessions. This service does not \
         discover, connect to, or relay messages to sessions running on your local network."
    );
    assert_eq!(PUBLIC_DEMO, "Public demo");
    let lower = page.to_lowercase();
    for ambiguous in [
        "local session",
        "cloud session",
        "remote session",
        "nearby sessions",
    ] {
        assert!(!lower.contains(ambiguous), "the page says {ambiguous}");
    }
    for fixed_host in ["localhost", "127.0.0.1", "onrender.com", "ws://", "wss://"] {
        assert!(!page.contains(fixed_host), "the page contains {fixed_host}");
    }
    Ok(())
}

#[test]
fn file_transfer_stays_off_unless_configured() -> TestResult {
    assert!(!state(&client()?)?.config().capabilities().file_transfer);
    let hosted = client_with(&[
        (keys::ENV, "demo"),
        (keys::PORT, "10000"),
        (keys::PUBLIC_URL, "https://localchat-web.onrender.com"),
    ])?;
    assert!(!state(&hosted)?.config().capabilities().file_transfer);
    Ok(())
}

#[test]
fn session_creation_availability_follows_the_configuration() -> TestResult {
    let off = page(&client()?)?;
    assert!(off.contains("<dt>New sessions</dt><dd>Turned off on this server</dd>"));
    let on = page(&client_with(&[(keys::PUBLIC_SESSIONS_ENABLED, "true")])?)?;
    assert!(on.contains("<dt>New sessions</dt><dd>Allowed</dd>"));
    Ok(())
}

#[test]
fn the_page_links_and_the_server_serves_every_existing_icon() -> TestResult {
    let client = client()?;
    let page = page(&client)?;
    let head = page.split("</head>").next().unwrap_or_default();
    for icon in &ICONS {
        assert!(
            head.contains(&format!("href=\"{}\"", icon.path)),
            "{}",
            icon.path
        );
        let response = client.get(icon.path).dispatch();
        assert_eq!(response.status(), Status::Ok, "{}", icon.path);
        assert_eq!(
            response.headers().get_one("Content-Type"),
            Some(icon.content_type)
        );
        assert_eq!(
            response.headers().get_one("X-Content-Type-Options"),
            Some("nosniff")
        );
        assert_eq!(response.into_bytes().as_deref(), Some(icon.body));
    }
    assert!(head.contains(
        "<link rel=\"apple-touch-icon\" href=\"/apple-touch-icon.png\" sizes=\"180x180\" />"
    ));
    assert!(head.contains(
        "<link rel=\"icon\" href=\"/favicon-32.svg\" type=\"image/svg+xml\" sizes=\"32x32\" />"
    ));
    assert_eq!(
        client.get("/favicon-48.svg").dispatch().status(),
        Status::NotFound
    );
    Ok(())
}

#[test]
fn the_page_carries_a_content_security_policy_for_the_selected_styling() -> TestResult {
    let client = client()?;
    let response = client.get("/").dispatch();
    assert_eq!(
        response.headers().get_one("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    let policy = response
        .headers()
        .get_one("Content-Security-Policy")
        .ok_or("no Content-Security-Policy")?
        .to_owned();
    assert_eq!(policy, content_security_policy(STYLING));
    for directive in [
        "default-src 'none'",
        "connect-src 'self'",
        "frame-ancestors 'none'",
    ] {
        assert!(policy.contains(directive), "{policy}");
    }
    // The policy allows only the exact pinned CDN files, never the whole origin.
    assert!(policy.contains(&format!("script-src 'self' {TAILWIND_BROWSER_CDN_SCRIPT};")));
    assert!(policy.contains(&format!(
        "style-src 'self' 'unsafe-inline' {DAISYUI_CDN_STYLESHEET};"
    )));
    assert!(!policy.contains(&format!("{CDN_ORIGIN};")));
    assert!(!policy.contains(&format!("{CDN_ORIGIN} ")));
    for styling in [StylingPath::DaisyUiTailwindCdn, StylingPath::TailwindCdn] {
        for url in styling
            .head_tags()
            .split('"')
            .filter(|part| part.starts_with("https://"))
        {
            assert!(url.starts_with(&format!("{CDN_ORIGIN}/")), "{url}");
            assert!(content_security_policy(styling).contains(url), "{url}");
        }
    }
    assert!(!content_security_policy(StylingPath::TailwindCdn).contains(DAISYUI_CDN_STYLESHEET));
    assert!(!content_security_policy(StylingPath::PlainCss).contains(CDN_ORIGIN));
    Ok(())
}

/// Returns the value of `name="..."` inside one HTML tag, if present.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let length = tag[start..].find('"')?;
    Some(&tag[start..start + length])
}

/// Every `<script>` and `<link>` start tag in `page`.
fn script_and_link_tags(page: &str) -> Vec<&str> {
    let mut tags = Vec::new();
    let mut rest = page;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let end = rest.find('>').map_or(rest.len(), |end| end + 1);
        let tag = &rest[..end];
        if tag.starts_with("<script") || tag.starts_with("<link") {
            tags.push(tag);
        }
        rest = &rest[end..];
    }
    tags
}

/// True when an npm CDN path names an exact `major.minor.patch` version.
fn is_pinned_npm_url(url: &str) -> bool {
    let Some(path) = url.strip_prefix(&format!("{CDN_ORIGIN}/npm/")) else {
        return false;
    };
    // Scoped packages are `@scope/name@version/...`; skip the leading `@`.
    let Some((_, after)) = path.trim_start_matches('@').split_once('@') else {
        return false;
    };
    let version = after.split('/').next().unwrap_or_default();
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        && after.contains('/')
}

#[test]
fn the_shell_has_no_unpinned_cdn_url_and_every_external_tag_has_integrity() -> TestResult {
    assert!(is_pinned_npm_url(DAISYUI_CDN_STYLESHEET));
    assert!(is_pinned_npm_url(TAILWIND_BROWSER_CDN_SCRIPT));
    for floating in [
        "https://cdn.jsdelivr.net/npm/daisyui@5",
        "https://cdn.jsdelivr.net/npm/daisyui@5/daisyui.css",
        "https://cdn.jsdelivr.net/npm/daisyui@latest/daisyui.css",
        "https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4",
        "https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4.3/dist/index.global.js",
        "https://cdn.jsdelivr.net/npm/@tailwindcss/browser/dist/index.global.js",
    ] {
        assert!(!is_pinned_npm_url(floating), "{floating}");
    }

    let client = client()?;
    let page = client.get("/").dispatch().into_string().ok_or("no page")?;
    assert!(!page.contains("@latest"));
    let mut external = 0;
    for tag in script_and_link_tags(&page) {
        let url = attribute(tag, "src").or_else(|| attribute(tag, "href"));
        let Some(url) = url.filter(|url| !url.starts_with('/') || url.starts_with("//")) else {
            continue;
        };
        external += 1;
        assert!(is_pinned_npm_url(url), "unpinned CDN URL: {tag}");
        let integrity = attribute(tag, "integrity").ok_or("missing integrity")?;
        assert!(
            integrity.starts_with("sha384-") && integrity.len() == 71,
            "{tag}"
        );
        assert_eq!(attribute(tag, "crossorigin"), Some("anonymous"), "{tag}");
    }
    let expected = match STYLING {
        StylingPath::DaisyUiTailwindCdn => 2,
        StylingPath::TailwindCdn => 1,
        StylingPath::PlainCss => 0,
    };
    assert_eq!(external, expected);
    Ok(())
}

#[test]
fn the_stylesheet_and_every_module_are_served() -> TestResult {
    let client = client()?;
    let response = client.get("/style.css").dispatch();
    assert_eq!(
        response.headers().get_one("Content-Type"),
        Some("text/css; charset=utf-8")
    );
    assert_eq!(response.into_string().as_deref(), Some(STYLESHEET));

    for module in SHELL_MODULES {
        let response = client
            .get(format!("/assets/shell/{}", module.name()))
            .dispatch();
        assert_eq!(response.status(), Status::Ok, "{}", module.name());
        assert_eq!(
            response.headers().get_one("Content-Type"),
            Some(module.content_type())
        );
        assert_eq!(response.into_string().as_deref(), Some(module.body()));
    }
    let app = client.get("/assets/app/app.js").dispatch();
    assert_eq!(
        app.headers().get_one("Content-Type"),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(app.into_string().as_deref(), Some(APP_MODULE));
    let names = client.get("/assets/app/names.js").dispatch();
    assert_eq!(names.into_string(), Some(names_module()));
    assert_eq!(
        client.get("/assets/shell/missing.js").dispatch().status(),
        Status::NotFound
    );
    assert!(page(&client)?.contains("<script type=\"module\" src=\"/assets/app/app.js\"></script>"));
    Ok(())
}

#[test]
fn narrow_screens_keep_chat_history_beside_an_open_board() -> TestResult {
    let narrow = STYLESHEET
        .split("@media (max-width: 767.98px)")
        .nth(1)
        .ok_or("missing the narrow-screen rules")?;
    assert!(narrow.contains(".lc-session[data-game-open] .lc-chat-log"));
    assert!(narrow.contains("max-height: 30dvh"));
    assert!(STYLESHEET.contains(".lc-cell-win"));
    Ok(())
}

#[test]
fn the_names_module_lists_core_words_in_the_generated_format() -> TestResult {
    let module = names_module();
    let list = |name: &str| -> Vec<String> {
        module
            .lines()
            .find(|line| line.starts_with(&format!("export const {name} = ")))
            .and_then(|line| line.split_once('[').map(|(_, rest)| rest.to_owned()))
            .map(|rest| {
                rest.trim_end_matches("]);")
                    .split(", ")
                    .map(|word| word.trim_matches('"').to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(list("ADJECTIVES"), ADJECTIVES);
    assert_eq!(list("ANIMALS"), ANIMALS);
    assert!(module.contains(&format!(
        "export const SUFFIX_VALUES = {GENERATED_SUFFIX_VALUES};"
    )));
    // Every name the browser can draw has Core's generated format.
    for (index, (adjective, animal)) in ADJECTIVES.iter().zip(ANIMALS.iter().cycle()).enumerate() {
        let number = index % usize::from(GENERATED_SUFFIX_VALUES);
        let name = validate_display_name(
            &format!("{adjective}-{animal}-{number:02}"),
            &NamePolicy::DEFAULT,
        )?;
        assert!(name.is_generated_format(), "{name}");
    }
    let edge = validate_display_name(
        &format!("{}-{}-99", ADJECTIVES[0], ANIMALS[0]),
        &NamePolicy::DEFAULT,
    )?;
    assert!(edge.is_generated_format());
    Ok(())
}

#[test]
fn the_entry_module_uses_only_served_modules_and_safe_browser_apis() {
    for line in APP_MODULE
        .lines()
        .filter(|line| line.starts_with("import "))
    {
        let target = line
            .split(" from \"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default();
        let served = target == "./names.js"
            || target
                .strip_prefix("../shell/")
                .is_some_and(|name| SHELL_MODULES.iter().any(|module| module.name() == name));
        assert!(served, "app.js imports {target}");
    }
    assert!(APP_MODULE.contains("crypto.getRandomValues"));
    assert!(APP_MODULE.contains("window.localStorage"));
    for forbidden in [
        "Math.random",
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "eval(",
        "new Function",
        "sessionStorage",
        "indexedDB",
        "document.cookie",
        "http://",
        "https://",
        "ws://",
        "wss://",
        "require(",
    ] {
        assert!(
            !APP_MODULE.contains(forbidden),
            "app.js contains {forbidden}"
        );
    }
}

#[test]
fn the_application_serves_hosted_web_sessions_only() -> TestResult {
    let local = config(Realm::LocalNetwork, &[])?;
    assert_eq!(build(local).err(), Some(BuildError::WrongRealm));

    let client = client_with(&[
        (keys::ENV, "demo"),
        (keys::PORT, "10000"),
        (keys::PUBLIC_URL, "https://localchat-web.onrender.com"),
    ])?;
    let state = state(&client)?;
    assert_eq!(state.realm(), Realm::HostedWeb);
    assert_eq!(state.registry().realm(), Realm::HostedWeb);
    assert!(!state.config().capabilities().lan_discovery);

    let session = SessionId::parse("ses_000102030405060708090a0b0c0d0e0f")?;
    assert_eq!(
        SESSION_EVENTS_TEMPLATE.replace("{session}", session.as_str()),
        session_events_path(&session)
    );
    Ok(())
}

/// The outcome of a browser-style WebSocket upgrade.
#[derive(Debug, Eq, PartialEq)]
enum Upgrade {
    /// The server completed the handshake. Rocket's local client does not
    /// switch protocols, so this is recognized by `Sec-WebSocket-Accept`.
    Accepted,
    /// The server answered `403 Forbidden` without a handshake.
    Forbidden,
    /// Anything else.
    Other(Status),
}

/// Sends a browser-style WebSocket upgrade to the events route.
fn browser_upgrade(client: &Client, origin: &str, host: &str) -> Upgrade {
    let response = client
        .get(skeleton_server::EVENTS_PATH)
        .header(Header::new("Connection", "Upgrade"))
        .header(Header::new("Upgrade", "websocket"))
        .header(Header::new("Sec-WebSocket-Version", "13"))
        .header(Header::new("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="))
        .header(Header::new("Origin", origin.to_owned()))
        .header(Header::new("Host", host.to_owned()))
        .dispatch();
    let handshake = response.headers().get_one("Sec-WebSocket-Accept").is_some();
    match response.status() {
        Status::Forbidden if !handshake => Upgrade::Forbidden,
        _ if handshake => Upgrade::Accepted,
        status => Upgrade::Other(status),
    }
}

#[test]
fn the_page_origin_may_open_websockets_and_other_sites_may_not() -> TestResult {
    // Local development: the page's own origin.
    let local = client()?;
    assert_eq!(
        browser_upgrade(&local, "http://127.0.0.1:8787", "127.0.0.1:8787"),
        Upgrade::Accepted
    );
    assert_eq!(
        browser_upgrade(&local, "https://evil.example", "127.0.0.1:8787"),
        Upgrade::Forbidden
    );
    // A DNS-rebound name is same-origin with itself but not an allowed host.
    assert_eq!(
        browser_upgrade(&local, "http://evil.example:8787", "evil.example:8787"),
        Upgrade::Forbidden
    );

    // The Public Demo: only the configured public origin.
    let public = "https://localchat-web.onrender.com";
    let hosted = client_with(&[
        (keys::ENV, "demo"),
        (keys::PORT, "10000"),
        (keys::PUBLIC_URL, public),
    ])?;
    let host = "localchat-web.onrender.com";
    assert_eq!(browser_upgrade(&hosted, public, host), Upgrade::Accepted);
    assert_eq!(
        browser_upgrade(&hosted, "https://evil.example", host),
        Upgrade::Forbidden
    );
    assert_eq!(browser_upgrade(&hosted, "null", host), Upgrade::Forbidden);
    Ok(())
}

#[test]
fn no_discovery_route_is_mounted_and_discovery_requests_are_unavailable() -> TestResult {
    let client = client()?;
    for route in client.rocket().routes() {
        assert!(
            !route.uri.to_string().contains("discover"),
            "{} is mounted",
            route.uri
        );
    }
    assert_eq!(
        client.get("/api/discovery").dispatch().status(),
        Status::NotFound
    );

    // A discovery request over the WebSocket is an event this server does
    // not support, answered with FEATURE_UNAVAILABLE.
    let state = state(&client)?;
    let frame = br#"{"v":1,"type":"discovery.browse","session":null,"request_id":"req_000102030405060708090a0b0c0d0e0f","payload":{}}"#;
    match state.codec().decode_client(frame) {
        Ok(DecodeOutcome::Unknown(unknown)) => {
            let payload = unknown.to_payload();
            assert_eq!(payload.code(), ErrorCode::FeatureUnavailable);
            assert!(payload.request_id().is_some());
        }
        other => return Err(format!("expected an unknown event, got {other:?}").into()),
    }
    Ok(())
}

/// Sends `session.create` through the composed server's authority. The
/// outer result is a test setup failure; the inner one is the server's
/// answer.
fn create_session(state: &ServiceState) -> Result<Result<(), DomainError>, Box<dyn Error>> {
    let context = CommandContext {
        realm: state.realm(),
        connection_id: ConnectionId::parse(format!("con_{:032x}", 1))?,
        binding: ConnectionBinding::Unbound,
        peer_scope: RateScope::Address(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        received_at: state.instant(),
        now: state.now()?,
    };
    let event = ClientEvent::from(SessionCommand::Create(SessionCreate {
        realm: Realm::HostedWeb,
        display_name: RequestedDisplayName::new("brave-otter-42"),
    }));
    let request_id = RequestId::parse(format!("req_{:032x}", 1))?;
    let envelope = ClientEnvelope::new(None, Some(request_id), event)?;
    Ok(state
        .execute(&context, envelope)
        .map(|committed| state.finish_transition(committed)))
}

#[test]
fn hosted_web_sessions_are_created_only_when_public_creation_is_enabled() -> TestResult {
    let closed = state(&client()?)?;
    assert_eq!(
        create_session(&closed)?.map_err(|error| error.code()),
        Err(ErrorCode::FeatureUnavailable)
    );
    assert!(closed.registry().is_empty());

    let open = state(&client_with(&[(keys::PUBLIC_SESSIONS_ENABLED, "true")])?)?;
    create_session(&open)??;
    assert_eq!(open.registry().len(), 1);
    Ok(())
}

/// Errors that can cross the blocking socket task.
type SendError = Box<dyn Error + Send + Sync>;

/// The public origin of the hosted-mode test configuration.
const PUBLIC_ORIGIN: &str = "https://localchat-web.onrender.com";
/// The longest a socket read or server step may take.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);
const TEXT: u8 = 0x1;
const CLOSE: u8 = 0x8;

/// One browser-like WebSocket client over a plain TCP stream. Rocket's
/// local client cannot switch protocols, so the test speaks RFC 6455
/// framing directly, as the shared server's socket tests do.
struct Peer {
    stream: std::net::TcpStream,
    state: ServiceState,
    next_request: u128,
}

impl Peer {
    /// Opens `/api/events` with the configured public `Origin`.
    fn open(port: u16, state: &ServiceState) -> Result<Self, SendError> {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port))?;
        stream.set_read_timeout(Some(PATIENCE))?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {PUBLIC_ORIGIN}\r\n\
             Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
            path = skeleton_server::EVENTS_PATH
        );
        stream.write_all(request.as_bytes())?;
        let mut head = Vec::new();
        let mut byte = [0_u8; 1];
        while !head.ends_with(b"\r\n\r\n") && head.len() < 4096 {
            stream.read_exact(&mut byte)?;
            head.extend(byte);
        }
        let head = String::from_utf8(head)?;
        if !head.starts_with("HTTP/1.1 101") {
            return Err(format!("upgrade refused: {head}").into());
        }
        Ok(Self {
            stream,
            state: state.clone(),
            next_request: 0,
        })
    }

    /// Sends `event` addressed to `session` and returns its request
    /// identifier.
    fn send(
        &mut self,
        session: Option<&SessionId>,
        event: impl Into<ClientEvent>,
    ) -> Result<RequestId, SendError> {
        use std::io::Write;
        self.next_request += 1;
        let request_id = RequestId::parse(format!("req_{:032x}", self.next_request))?;
        let envelope =
            ClientEnvelope::new(session.cloned(), Some(request_id.clone()), event.into())?;
        let payload = self.state.codec().encode_client(&envelope)?;
        // One masked client text frame.
        let mask = [0x37_u8, 0xfa, 0x21, 0x3d];
        let mut frame = vec![0x80 | TEXT];
        match u8::try_from(payload.len()) {
            Ok(short) if short < 126 => frame.push(0x80 | short),
            _ => {
                frame.push(0x80 | 126);
                frame.extend(u16::try_from(payload.len())?.to_be_bytes());
            }
        }
        frame.extend(mask);
        frame.extend(
            payload
                .iter()
                .zip(mask.iter().cycle())
                .map(|(byte, key)| byte ^ key),
        );
        self.stream.write_all(&frame)?;
        Ok(request_id)
    }

    /// Reads one server text frame, skipping control frames.
    fn next(&mut self) -> Result<ServerEnvelope, SendError> {
        use std::io::Read;
        loop {
            let mut head = [0_u8; 2];
            self.stream.read_exact(&mut head)?;
            let [first, second] = head;
            let length = match second & 0x7f {
                126 => {
                    let mut bytes = [0_u8; 2];
                    self.stream.read_exact(&mut bytes)?;
                    usize::from(u16::from_be_bytes(bytes))
                }
                127 => {
                    let mut bytes = [0_u8; 8];
                    self.stream.read_exact(&mut bytes)?;
                    usize::try_from(u64::from_be_bytes(bytes))?
                }
                short => usize::from(short),
            };
            let mut payload = vec![0_u8; length];
            self.stream.read_exact(&mut payload)?;
            match first & 0x0f {
                TEXT => {
                    return match self.state.codec().decode_server(&payload)? {
                        ServerDecodeOutcome::Known(envelope) => Ok(envelope),
                        other => Err(format!("unexpected frame {other:?}").into()),
                    }
                }
                CLOSE => return Err("the server closed the connection".into()),
                _ => {}
            }
        }
    }

    /// Reads frames until one of type `wanted` arrives, and returns every
    /// frame read; the last one is the match.
    fn until(&mut self, wanted: EventType) -> Result<Vec<ServerEnvelope>, SendError> {
        let mut read = Vec::new();
        for _ in 0..32 {
            let envelope = self.next()?;
            let done = envelope.event_type() == wanted;
            read.push(envelope);
            if done {
                return Ok(read);
            }
        }
        Err(format!("no {wanted:?} within 32 frames").into())
    }

    /// Like [`Peer::until`], returning only the matching frame.
    fn expect(&mut self, wanted: EventType) -> Result<ServerEnvelope, SendError> {
        self.until(wanted)?.pop().ok_or_else(|| "no frame".into())
    }
}

/// The host and guest scenario, run against a launched server on `port`.
fn hosted_session_scenario(port: u16, state: &ServiceState) -> Result<(), SendError> {
    use skeleton_core::protocol::chat::{ChatCommand, ChatEvent, ChatSend, MessageContent};
    use skeleton_core::protocol::presence::{ConnectionStatus, ParticipantRole, PresenceEvent};
    use skeleton_core::protocol::session::{
        JoinDecision, SessionClose, SessionEvent, SessionJoin, SessionLeave,
    };
    use skeleton_core::protocol::system::SystemEvent;

    let host_name = validate_display_name("brave-otter-42", &NamePolicy::DEFAULT)?;
    let guest_name = validate_display_name("calm-fox-07", &NamePolicy::DEFAULT)?;
    let create = |name: &str| {
        SessionCommand::Create(SessionCreate {
            realm: Realm::HostedWeb,
            display_name: RequestedDisplayName::new(name),
        })
    };
    let chat = |text: &str| {
        ChatCommand::Send(ChatSend {
            content: MessageContent::new(text),
        })
    };

    let mut host = Peer::open(port, state)?;

    // An invalid display name is refused and creates nothing.
    let refused = host.send(None, create("Brave Otter!"))?;
    let error = host.expect(EventType::SystemError)?;
    let ServerEvent::System(SystemEvent::Error(payload)) = error.event() else {
        return Err("expected system.error".into());
    };
    assert_eq!(payload.code(), ErrorCode::InvalidDisplayName);
    assert_eq!(payload.request_id(), Some(&refused));
    assert!(state.registry().is_empty());

    // A validated name creates a hosted web session.
    let request = host.send(None, create(host_name.as_str()))?;
    let created = host.expect(EventType::SessionCreated)?;
    assert_eq!(created.request_id(), Some(&request));
    let session_id = created.session().cloned().ok_or("no session identifier")?;
    let ServerEvent::Session(SessionEvent::Created(created)) = created.event() else {
        return Err("expected session.created".into());
    };
    let host_id = created.participant_id.clone();
    let pin = created.pin.clone();
    assert_eq!(created.session.realm, Realm::HostedWeb);
    let [only] = created.session.presence.participants.as_slice() else {
        return Err("the new session should list only its host".into());
    };
    assert_eq!(only.participant_id, host_id);
    assert_eq!(only.display_name, host_name);
    assert_eq!(only.role, ParticipantRole::Host);
    assert_eq!(state.registry().len(), 1);

    // A message sent before the guest joins becomes its history.
    let request = host.send(Some(&session_id), chat("welcome"))?;
    let sent = host.expect(EventType::ChatSent)?;
    assert_eq!(sent.request_id(), Some(&request));
    let ServerEvent::Chat(ChatEvent::Sent(welcome)) = sent.event() else {
        return Err("expected chat.sent".into());
    };
    let welcome = welcome.clone();

    // The guest asks to join with the PIN and waits for approval.
    let mut guest = Peer::open(port, state)?;
    let join = guest.send(
        None,
        SessionCommand::Join(SessionJoin {
            realm: Realm::HostedWeb,
            pin,
            display_name: RequestedDisplayName::new(guest_name.as_str()),
        }),
    )?;
    let pending = guest.expect(EventType::SessionJoinPending)?;
    assert_eq!(
        pending.session(),
        None,
        "no session identifier before approval"
    );
    let asked = host.expect(EventType::SessionJoinRequest)?;
    let ServerEvent::Session(SessionEvent::JoinRequest(asked)) = asked.event() else {
        return Err("expected session.join_request".into());
    };
    assert_eq!(asked.display_name, guest_name);

    // The host approves.
    host.send(
        Some(&session_id),
        SessionCommand::ApproveJoin(JoinDecision {
            join_request_id: asked.join_request_id.clone(),
        }),
    )?;
    let joined = guest.expect(EventType::SessionJoined)?;
    assert_eq!(joined.request_id(), Some(&join));
    assert_eq!(joined.session(), Some(&session_id));
    let ServerEvent::Session(SessionEvent::Joined(joined)) = joined.event() else {
        return Err("expected session.joined".into());
    };
    let guest_id = joined.participant_id.clone();
    assert_ne!(guest_id, host_id);
    let both = &joined.session.presence.participants;
    assert_eq!(both.len(), 2);
    assert!(both
        .iter()
        .all(|participant| participant.connection == ConnectionStatus::Connected));

    // The joiner receives the retained history.
    let history = guest.expect(EventType::ChatHistory)?;
    let ServerEvent::Chat(ChatEvent::History(history)) = history.event() else {
        return Err("expected chat.history".into());
    };
    assert_eq!(history.messages, vec![welcome.clone()]);

    // The host sees the new participant and presence with both.
    let arrived = host.expect(EventType::ParticipantJoined)?;
    let ServerEvent::Presence(PresenceEvent::ParticipantJoined(arrived)) = arrived.event() else {
        return Err("expected participant.joined".into());
    };
    assert_eq!(arrived.participant_id, guest_id);
    assert_eq!(arrived.display_name, guest_name);
    assert_ne!(arrived.role, ParticipantRole::Host);
    let presence = host.expect(EventType::PresenceUpdate)?;
    let ServerEvent::Presence(PresenceEvent::Update(presence)) = presence.event() else {
        return Err("expected presence.update".into());
    };
    let mut ids: Vec<_> = presence
        .participants
        .iter()
        .map(|participant| participant.participant_id.clone())
        .collect();
    ids.sort();
    let mut expected = vec![host_id.clone(), guest_id.clone()];
    expected.sort();
    assert_eq!(ids, expected);
    assert!(presence.pending_joins.is_empty());

    // A guest message reaches both with one server-assigned identity.
    let request = guest.send(Some(&session_id), chat("hello"))?;
    let echoed = guest.expect(EventType::ChatSent)?;
    assert_eq!(echoed.request_id(), Some(&request));
    let delivered = host.expect(EventType::ChatSent)?;
    assert_eq!(
        delivered.request_id(),
        None,
        "only the sender is correlated"
    );
    let (ServerEvent::Chat(ChatEvent::Sent(echoed)), ServerEvent::Chat(ChatEvent::Sent(delivered))) =
        (echoed.event(), delivered.event())
    else {
        return Err("expected chat.sent".into());
    };
    assert_eq!(echoed, delivered);
    assert_eq!(echoed.sender_id, guest_id);
    assert_eq!(echoed.sender_name, guest_name);
    assert_eq!(echoed.content.as_str(), "hello");
    assert_ne!(echoed.message_id, welcome.message_id);
    assert!(echoed.sequence > welcome.sequence);

    // The guest leaves; the session stays open for the host.
    guest.send(Some(&session_id), SessionCommand::Leave(SessionLeave {}))?;
    let left = host.expect(EventType::ParticipantLeft)?;
    let ServerEvent::Presence(PresenceEvent::ParticipantLeft(left)) = left.event() else {
        return Err("expected participant.left".into());
    };
    assert_eq!(left.participant_id, guest_id);
    assert_eq!(state.registry().len(), 1);

    // The host ends the session and every trace of it is removed.
    host.send(Some(&session_id), SessionCommand::Close(SessionClose {}))?;
    host.expect(EventType::SessionClosed)?;
    let deadline = std::time::Instant::now() + PATIENCE;
    while !state.registry().is_empty() {
        if std::time::Instant::now() > deadline {
            return Err("the ended session is still registered".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(())
}

#[rocket::async_test]
async fn hosting_creates_a_session_chats_and_ends_it() -> Result<(), SendError> {
    use rocket::fairing::AdHoc;
    use rocket::tokio;

    let config = config(
        Realm::HostedWeb,
        &[
            (keys::ENV, "demo"),
            (keys::PORT, "10000"),
            (keys::PUBLIC_URL, PUBLIC_ORIGIN),
            (keys::PUBLIC_SESSIONS_ENABLED, "true"),
        ],
    )
    .map_err(|error| error.to_string())?;
    let rocket = build(config)?;
    // Listen on a free loopback port instead of the configured one.
    let listener = rocket
        .figment()
        .clone()
        .merge(("address", "127.0.0.1"))
        .merge(("port", 0));
    let (launched, liftoff) = tokio::sync::oneshot::channel();
    let rocket =
        rocket
            .configure(listener)
            .attach(AdHoc::on_liftoff("test listener", move |rocket| {
                Box::pin(async move {
                    let state = rocket.state::<ServiceState>().cloned();
                    let _ = launched.send((rocket.config().port, rocket.shutdown(), state));
                })
            }));
    let server = tokio::spawn(rocket.launch());
    let (port, shutdown, state) = tokio::time::timeout(PATIENCE, liftoff).await??;
    let state = state.ok_or("ServiceState is not managed")?;
    assert_eq!(state.realm(), Realm::HostedWeb);

    let scenario = {
        let state = state.clone();
        tokio::task::spawn_blocking(move || hosted_session_scenario(port, &state))
    };
    let outcome = tokio::time::timeout(PATIENCE * 3, scenario).await;

    shutdown.notify();
    // Reading the kind marks a launch error as handled.
    tokio::time::timeout(PATIENCE, server)
        .await??
        .map_err(|error| error.kind().to_string())?;
    outcome???;
    assert!(state.registry().is_empty());
    Ok(())
}

/// A unique, empty scratch directory for one docs-mount test.
fn scratch_docs(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("localchat-web-docs-{name}-{}", std::process::id()))
}

fn docs_client(docs: &std::path::Path) -> Result<Client, Box<dyn Error>> {
    let options = skeleton_server::ServerOptions::new(config(Realm::HostedWeb, &[])?);
    Ok(Client::tracked(crate::web::build_with_docs(
        options, docs,
    )?)?)
}

#[test]
fn the_documentation_site_is_served_at_docs() -> TestResult {
    let docs = scratch_docs("built");
    std::fs::create_dir_all(docs.join("developer-guide"))?;
    std::fs::write(docs.join("index.html"), "<h1>LocalChat docs</h1>")?;
    std::fs::write(docs.join("developer-guide/index.html"), "<h1>Guide</h1>")?;
    let client = docs_client(&docs)?;

    let index = client.get("/docs/").dispatch();
    assert_eq!(index.status(), Status::Ok);
    assert_eq!(
        index.into_string().as_deref(),
        Some("<h1>LocalChat docs</h1>")
    );
    // `/docs` reaches the file server, not the icon route, and is
    // normalized to the directory URL.
    let bare = client.get("/docs").dispatch();
    assert_eq!(bare.status(), Status::PermanentRedirect);
    assert_eq!(bare.headers().get_one("Location"), Some("/docs/"));
    let guide = client.get("/docs/developer-guide/").dispatch();
    assert_eq!(guide.into_string().as_deref(), Some("<h1>Guide</h1>"));
    assert_eq!(
        client.get("/docs/missing.html").dispatch().status(),
        Status::NotFound
    );
    // The live application is unchanged and does not link the docs.
    assert!(!page(&client)?.contains("/docs"));
    assert_eq!(client.get("/style.css").dispatch().status(), Status::Ok);

    std::fs::remove_dir_all(&docs)?;
    Ok(())
}

#[test]
fn unbuilt_documentation_answers_not_found_without_failing_startup() -> TestResult {
    let docs = scratch_docs("absent");
    assert!(!docs.exists());
    let client = docs_client(&docs)?;
    for path in ["/docs", "/docs/", "/docs/index.html"] {
        assert_eq!(
            client.get(path).dispatch().status(),
            Status::NotFound,
            "{path}"
        );
    }
    assert_eq!(client.get("/").dispatch().status(), Status::Ok);
    Ok(())
}
