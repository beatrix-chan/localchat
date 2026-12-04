//! The parity harness for LocalChat Web.
//!
//! The browser reduces server events in `reducer.js`, and this workspace
//! has no JavaScript runtime or test runner (none may be added), so this
//! suite cannot execute the reducer and normalize its state the way the
//! terminal suite normalizes its model. It runs the same canonical catalog
//! from `skeleton-core` through everything on the Rust side of this product
//! and checks the browser reducer against the catalog by inspection:
//!
//! - every frame goes through this service's own codec and frame limit and
//!   reaches the browser unchanged;
//! - the reducer has a handler for every event the catalog sends, accepts
//!   before a session exactly the events the catalog sends before one, and
//!   reads every payload field the approved outcomes depend on;
//! - the page tells the reducer this product's realm, which is how the
//!   other realm's snapshots are refused.
//!
//! The terminology check fetches the page and every script and stylesheet
//! this service serves and checks the served text against the approved
//! labels for hosted web sessions.
//!
//! Nothing here reads LocalChat TUI or its results.

use crate::assets::{APP_ENTRY_PATH, SHELL_MODULE_BASE, STYLESHEET_PATH};
use crate::branding::{self, shell_options, REALM};
use crate::web::build;
use rocket::http::Status;
use rocket::local::blocking::Client;
use skeleton_core::parity::{
    canonical_catalog, check_terminology, manifest_dependencies, normalize_whitespace,
    scan_product_tree, TerminologyProfile, TextSurface, HOSTED_WEB_SESSION, ISOLATION_NOTICE,
    PUBLIC_DEMO, SHARED_LABELS,
};
use skeleton_core::protocol::session::SessionEvent;
use skeleton_core::{EventType, ProtocolCodec, ServerDecodeOutcome, ServerEvent};
use skeleton_server::{ServiceState, ValidatedConfig};
use skeleton_web::{render_shell, shell_module, SHELL_MODULES};
use std::collections::BTreeSet;
use std::error::Error;
use std::path::Path;

type TestResult = Result<(), Box<dyn Error>>;

/// Payload fields the browser does not need to read: game timing metadata
/// outside the approved outcomes and the error's field hint. Transfer
/// payloads are skipped separately, because this product does not reduce
/// transfer events yet.
const NOT_SHOWN: [&str; 3] = ["updated_at", "timeout_at", "field"];

fn config() -> Result<ValidatedConfig, Box<dyn Error>> {
    Ok(ValidatedConfig::from_lookup(REALM, &|_| None)?)
}

fn reducer() -> Result<&'static str, Box<dyn Error>> {
    Ok(shell_module("reducer.js")
        .ok_or("reducer.js is not shipped")?
        .body())
}

/// Returns the JSON object keys in one encoded frame's payload.
fn payload_keys(frame: &str) -> BTreeSet<String> {
    let payload = frame
        .split_once("\"payload\":")
        .map_or("", |(_, rest)| rest);
    payload
        .split('"')
        .collect::<Vec<_>>()
        .windows(2)
        .filter(|pair| pair[1].starts_with(':'))
        .map(|pair| pair[0].to_owned())
        .collect()
}

#[test]
fn the_canonical_catalog_reaches_the_browser_through_this_service() -> TestResult {
    let client = Client::tracked(build(config()?)?)?;
    let state = client
        .rocket()
        .state::<ServiceState>()
        .ok_or("ServiceState is not managed")?;
    assert_eq!(state.realm(), REALM);
    let limit = state.config().limits().max_frame_bytes().get();
    let catalog = canonical_catalog(REALM)?;
    assert!(!catalog.is_empty());
    for case in &catalog {
        for frame in &case.frames {
            let bytes = state.codec().encode_server(frame)?;
            assert!(bytes.len() <= limit, "{}: frame over the limit", case.name);
            match state.codec().decode_server(&bytes)? {
                ServerDecodeOutcome::Known(decoded) => assert_eq!(&decoded, frame, "{}", case.name),
                other => return Err(format!("{}: {other:?}", case.name).into()),
            }
        }
    }
    Ok(())
}

#[test]
fn the_browser_reducer_handles_every_canonical_event() -> TestResult {
    let reducer = reducer()?;
    let sessionless = reducer
        .split_once("const SESSIONLESS_EVENTS = new Set([")
        .and_then(|(_, rest)| rest.split_once("]);"))
        .map(|(list, _)| list)
        .ok_or("reducer.js has no SESSIONLESS_EVENTS")?;
    let mut before_session = BTreeSet::new();
    for case in canonical_catalog(REALM)? {
        let mut in_session = false;
        for event in case.event_types() {
            assert!(
                reducer.contains(&format!("\"{}\": ", event.as_str())),
                "{}: reducer.js has no handler for {event}",
                case.name
            );
            if !in_session {
                before_session.insert(event);
            }
            in_session |= matches!(event, EventType::SessionCreated | EventType::SessionJoined);
        }
    }
    for event in &before_session {
        assert!(
            sessionless.contains(&format!("\"{}\"", event.as_str())),
            "reducer.js ignores {event} before a session"
        );
    }
    Ok(())
}

#[test]
fn the_browser_reducer_reads_every_field_the_outcomes_depend_on() -> TestResult {
    let reducer = reducer()?;
    let client = Client::tracked(build(config()?)?)?;
    let state = client
        .rocket()
        .state::<ServiceState>()
        .ok_or("ServiceState is not managed")?;
    let mut fields = BTreeSet::new();
    for case in canonical_catalog(REALM)? {
        for frame in &case.frames {
            if matches!(frame.event(), ServerEvent::Transfer(_)) {
                continue;
            }
            let text = String::from_utf8(state.codec().encode_server(frame)?)?;
            fields.extend(payload_keys(&text));
        }
    }
    for field in [
        "participant_id",
        "role",
        "connection",
        "file_transfer",
        "board",
        "code",
    ] {
        assert!(fields.contains(field), "the catalog never sends {field}");
    }
    for field in fields
        .iter()
        .filter(|field| !NOT_SHOWN.contains(&field.as_str()))
    {
        assert!(
            reducer.contains(&format!(".{field}")),
            "reducer.js never reads {field}"
        );
    }
    for value in [
        "\"host\"",
        "\"member\"",
        "\"connected\"",
        "\"grace_period\"",
        "\"active\"",
        "\"won\"",
        "\"drawn\"",
        "\"abandoned\"",
        "\"timed_out\"",
    ] {
        assert!(
            reducer.contains(value),
            "reducer.js does not accept {value}"
        );
    }
    // The checks behind the isolation, duplicate, and other-session cases.
    for rule in [
        "snapshot.realm === state.config.realm",
        "envelope.session !== next.session.id",
        "new Map(messages.map((message) => [message.messageId, message]))",
    ] {
        assert!(reducer.contains(rule), "reducer.js is missing {rule}");
    }
    Ok(())
}

#[test]
fn the_page_gives_the_reducer_this_products_realm() -> TestResult {
    let page = render_shell(&shell_options(&config()?)?)?;
    assert!(page.contains(&format!("data-realm=\"{}\"", REALM.as_str())));
    // Every catalog session snapshot carries the same wire realm, except
    // the frames the browser must refuse.
    for case in canonical_catalog(REALM)? {
        for frame in &case.frames {
            let realm = match frame.event() {
                ServerEvent::Session(SessionEvent::Created(created)) => created.session.realm,
                ServerEvent::Session(SessionEvent::Joined(joined)) => joined.session.realm,
                ServerEvent::Session(SessionEvent::Snapshot(snapshot)) => snapshot.realm,
                _ => continue,
            };
            let refused = case.expected.error == Some(skeleton_core::ErrorCode::RealmMismatch)
                && Some(frame) == case.frames.last();
            assert_eq!(realm == REALM, !refused, "{}", case.name);
        }
    }
    Ok(())
}

/// Fetches `path` from this service and returns it as a text surface.
fn served(client: &Client, path: &str) -> Result<TextSurface, Box<dyn Error>> {
    let response = client.get(path.to_owned()).dispatch();
    assert_eq!(response.status(), Status::Ok, "{path}");
    let body = response
        .into_string()
        .ok_or_else(|| format!("{path} has no body"))?;
    Ok(TextSurface::new(path, body))
}

#[test]
fn the_served_page_and_scripts_show_the_approved_terminology() -> TestResult {
    let client = Client::tracked(build(config()?)?)?;
    let mut paths = vec![
        "/".to_owned(),
        APP_ENTRY_PATH.to_owned(),
        "/assets/app/names.js".to_owned(),
        STYLESHEET_PATH.to_owned(),
    ];
    paths.extend(
        SHELL_MODULES
            .iter()
            .map(|module| format!("{SHELL_MODULE_BASE}/{}", module.name())),
    );
    let surfaces = paths
        .iter()
        .map(|path| served(&client, path))
        .collect::<Result<Vec<_>, _>>()?;
    let report = check_terminology(&TerminologyProfile::for_realm(REALM), &surfaces);
    assert!(report.is_conforming(), "{report}");

    // The page itself, not only a script, carries the hosting context,
    // the Public demo label, and the verbatim notice.
    let page = normalize_whitespace(&surfaces[0].text);
    for label in [HOSTED_WEB_SESSION, PUBLIC_DEMO, ISOLATION_NOTICE] {
        assert!(page.contains(label), "the page lacks {label}");
    }
    for label in SHARED_LABELS {
        assert!(
            page.contains(&format!(">{label}<")),
            "the page lacks {label}"
        );
    }
    assert_eq!(branding::ISOLATION_NOTICE, ISOLATION_NOTICE);
    assert_eq!(branding::PUBLIC_DEMO, PUBLIC_DEMO);
    Ok(())
}

/// Names of the terminal product, its interface crate, its rendering
/// libraries, and its assets, built at run time so this file does not match
/// its own scan.
fn terminal_product_names() -> Vec<String> {
    [
        ["localchat", "-tui"].as_slice(),
        &["localchat", "_tui"],
        &["skeleton", "-tui"],
        &["skeleton", "_tui"],
        &["rata", "tui"],
        &["cross", "term"],
        &["logo", "_ascii"],
    ]
    .iter()
    .map(|parts| parts.concat())
    .collect()
}

#[test]
fn the_application_does_not_depend_on_the_terminal_product() -> TestResult {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    // Generated Zola output describes both products by design; it is
    // served as static files, not imported or embedded by this product.
    let generated_docs = Path::new("public").join("docs");
    let violations: Vec<_> = scan_product_tree(root, &terminal_product_names())?
        .into_iter()
        .filter(|violation| !violation.file.starts_with(&generated_docs))
        .collect();
    assert!(violations.is_empty(), "{violations:#?}");

    let manifest = std::fs::read_to_string(root.join("Cargo.toml"))?;
    let workspace: Vec<String> = manifest_dependencies(&manifest)
        .into_iter()
        .filter(|name| name.starts_with("skeleton-") || name.starts_with("localchat-"))
        .collect();
    assert_eq!(
        workspace,
        ["skeleton-core", "skeleton-server", "skeleton-web"]
    );
    Ok(())
}

#[test]
fn the_application_does_not_depend_on_the_mdns_adapter_crates() -> TestResult {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml"))?;
    let dependencies = manifest_dependencies(&manifest);
    assert!(!dependencies.is_empty(), "the manifest should be parsed");
    for crate_name in ["mdns-sd", "if-addrs"] {
        assert!(
            !dependencies.iter().any(|name| name == crate_name),
            "LocalChat Web must not depend on {crate_name}"
        );
    }
    Ok(())
}
