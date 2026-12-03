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
    DomainError, ErrorCode, ProtocolCodec, RateScope, Realm, RequestId, SessionId,
};
use skeleton_server::config::keys;
use skeleton_server::{session_events_path, ServiceState, ValidatedConfig};
use skeleton_web::{StylingPath, REQUIRED_LABELS, SHELL_MODULES};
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
        "data-feature-tic-tac-toe=\"planned\"",
        "data-feature-file-transfer=\"planned\"",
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
    assert!(policy.contains(&format!("script-src 'self' {CDN_ORIGIN};")));
    // Every CDN tag the shell can emit loads from the allowed origin.
    for styling in [StylingPath::DaisyUiTailwindCdn, StylingPath::TailwindCdn] {
        for url in styling
            .head_tags()
            .split('"')
            .filter(|part| part.starts_with("https://"))
        {
            assert!(url.starts_with(&format!("{CDN_ORIGIN}/")), "{url}");
        }
    }
    assert!(!content_security_policy(StylingPath::PlainCss).contains(CDN_ORIGIN));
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

#[test]
fn the_application_does_not_depend_on_the_terminal_product() {
    let manifest = include_str!("../Cargo.toml");
    let sources = [
        include_str!("main.rs"),
        include_str!("branding.rs"),
        include_str!("assets.rs"),
        include_str!("web.rs"),
        APP_MODULE,
    ];
    // Built at run time so this file does not match its own search.
    let forbidden = [
        ["skeleton", "-tui"].concat(),
        ["skeleton", "_tui"].concat(),
        ["localchat", "-tui"].concat(),
        ["localchat", "_tui"].concat(),
        ["logo_ascii", ""].concat(),
    ];
    for name in &forbidden {
        assert!(!manifest.contains(name.as_str()), "Cargo.toml names {name}");
        for source in sources {
            assert!(!source.contains(name.as_str()), "a source names {name}");
        }
    }
}
