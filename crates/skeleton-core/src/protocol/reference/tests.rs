use super::{command_errors, render_event_catalog};
use crate::protocol::catalog::{Direction, EventType};
use crate::protocol::codec::{JsonCodec, ProtocolCodec};
use crate::protocol::envelope::{DecodeOutcome, ServerDecodeOutcome};
use crate::protocol::fixtures::{self, FixtureResult};
use serde_json::Value;
use std::collections::BTreeMap;

const CATALOG_PAGE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/content/developer-guide/event-catalog.md"
);

/// One encoded example envelope per event, keyed by event, from the shared
/// fixtures and serialized with the production codec.
fn encoded_examples() -> FixtureResult<BTreeMap<EventType, Vec<u8>>> {
    let codec = JsonCodec::default();
    let mut examples = BTreeMap::new();
    for event in fixtures::client_events()? {
        let event_type = event.event_type();
        let bytes = codec.encode_client(&fixtures::envelope(event, false)?)?;
        examples.entry(event_type).or_insert(bytes);
    }
    for event in fixtures::server_events(false)? {
        let event_type = event.event_type();
        let bytes = codec.encode_server(&fixtures::envelope(event, false)?)?;
        examples.entry(event_type).or_insert(bytes);
    }
    Ok(examples)
}

fn rendered() -> FixtureResult<String> {
    let examples = encoded_examples()?;
    let mut ordered = Vec::new();
    for event in EventType::ALL {
        let bytes = examples
            .get(event)
            .ok_or_else(|| format!("no example for {event}"))?;
        ordered.push((*event, serde_json::from_slice::<Value>(bytes)?));
    }
    Ok(render_event_catalog(&ordered))
}

#[test]
fn event_catalog_has_an_example_for_every_event() -> FixtureResult<()> {
    let examples = encoded_examples()?;
    for event in EventType::ALL {
        assert!(examples.contains_key(event), "missing example for {event}");
    }
    assert_eq!(examples.len(), EventType::ALL.len());
    Ok(())
}

#[test]
fn event_catalog_examples_round_trip_through_the_decoder() -> FixtureResult<()> {
    let codec = JsonCodec::default();
    for (event, bytes) in encoded_examples()? {
        let decoded = match event.direction() {
            Direction::ClientToServer => match codec.decode_client(&bytes)? {
                DecodeOutcome::Known(envelope) => codec.encode_client(&envelope)?,
                other => panic!("{event} decoded as {other:?}"),
            },
            Direction::ServerToClient => match codec.decode_server(&bytes)? {
                ServerDecodeOutcome::Known(envelope) => codec.encode_server(&envelope)?,
                other => panic!("{event} decoded as {other:?}"),
            },
        };
        assert_eq!(decoded, bytes, "{event} did not round-trip");
    }
    Ok(())
}

#[test]
fn event_catalog_commands_list_errors_and_page_covers_every_event() -> FixtureResult<()> {
    for event in EventType::ALL {
        let errors = command_errors(*event);
        match event.direction() {
            Direction::ClientToServer => assert!(!errors.is_empty(), "{event} lists no errors"),
            Direction::ServerToClient => assert!(errors.is_empty(), "{event} lists errors"),
        }
    }
    let page = rendered()?;
    for event in EventType::ALL {
        assert!(
            page.contains(&format!("\n## `{}`\n", event.as_str())),
            "{event}"
        );
    }
    assert_eq!(page.matches("- Direction: ").count(), EventType::ALL.len());
    Ok(())
}

/// Fails when the committed page is stale. Set `LOCALCHAT_BLESS_DOCS=1` to
/// rewrite it from the current protocol types.
#[test]
fn event_catalog_page_is_current() -> FixtureResult<()> {
    let page = rendered()?;
    if std::env::var_os("LOCALCHAT_BLESS_DOCS").is_some() {
        std::fs::write(CATALOG_PAGE, &page)?;
        return Ok(());
    }
    let committed = std::fs::read_to_string(CATALOG_PAGE)?.replace("\r\n", "\n");
    assert!(
        committed == page,
        "docs/content/developer-guide/event-catalog.md is stale; \
         regenerate with LOCALCHAT_BLESS_DOCS=1 cargo test -p skeleton-core event_catalog"
    );
    Ok(())
}
