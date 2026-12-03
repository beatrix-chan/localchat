use super::{
    canonical_catalog, compare, manifest_dependencies, scan_product_tree, Alias, NormalizedMessage,
    NormalizedOutcome, OutcomeArea, ParityReport,
};
use crate::protocol::session::SessionEvent;
use crate::protocol::{Direction, EventType};
use crate::{JsonCodec, ProtocolCodec, Realm, ServerDecodeOutcome, ServerEvent};
use std::collections::BTreeSet;
use std::path::Path;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn the_catalog_sends_every_server_event_in_both_realms() -> TestResult {
    for realm in Realm::ALL {
        let catalog = canonical_catalog(realm)?;
        let names: BTreeSet<&str> = catalog.iter().map(|case| case.name).collect();
        assert_eq!(names.len(), catalog.len(), "case names are unique");
        let sent: BTreeSet<EventType> =
            catalog.iter().flat_map(|case| case.event_types()).collect();
        for event in EventType::ALL {
            let expected = event.direction() == Direction::ServerToClient;
            assert_eq!(sent.contains(event), expected, "{event} in {realm}");
        }
    }
    Ok(())
}

#[test]
fn every_frame_survives_the_wire_and_carries_the_serving_realm() -> TestResult {
    let codec = JsonCodec::default();
    for realm in Realm::ALL {
        for case in canonical_catalog(realm)? {
            let refused = case.name.contains("other_realm");
            for frame in &case.frames {
                let bytes = codec.encode_server(frame)?;
                match codec.decode_server(&bytes)? {
                    ServerDecodeOutcome::Known(decoded) => assert_eq!(&decoded, frame),
                    other => return Err(format!("{}: {other:?}", case.name).into()),
                }
                let snapshot_realm = match frame.event() {
                    ServerEvent::Session(SessionEvent::Created(created)) => {
                        Some(created.session.realm)
                    }
                    ServerEvent::Session(SessionEvent::Joined(joined)) => {
                        Some(joined.session.realm)
                    }
                    ServerEvent::Session(SessionEvent::Snapshot(snapshot)) => Some(snapshot.realm),
                    _ => None,
                };
                if let Some(snapshot_realm) = snapshot_realm {
                    // Refusal cases end with the other realm's snapshot.
                    let foreign = refused && Some(frame) == case.frames.last();
                    assert_eq!(snapshot_realm == realm, !foreign, "{}", case.name);
                }
            }
            if let Some(session) = &case.expected.session {
                assert_eq!(session.realm, realm, "{}", case.name);
            }
        }
    }
    Ok(())
}

#[test]
fn comparison_names_only_the_area_that_differs() -> TestResult {
    let catalog = canonical_catalog(Realm::LocalNetwork)?;
    let case = catalog
        .iter()
        .find(|case| case.name == "a_joiner_reads_recent_history_and_new_messages")
        .ok_or("missing case")?;
    assert!(compare(case.name, &case.expected, &case.expected).is_empty());

    // Participants listed in another order still match.
    let mut reordered = case.expected.clone();
    if let Some(session) = &mut reordered.session {
        session.participants.reverse();
    }
    assert!(compare(case.name, &case.expected, &reordered).is_empty());

    let mut wrong = case.expected.clone();
    wrong.chat.push(NormalizedMessage {
        sender: Alias::Other,
        sender_name: "x".to_owned(),
        content: "x".to_owned(),
        sequence: 9,
    });
    let areas: Vec<OutcomeArea> = compare(case.name, &case.expected, &wrong)
        .into_iter()
        .map(|mismatch| mismatch.area)
        .collect();
    assert_eq!(areas, [OutcomeArea::Chat]);

    let mut report = ParityReport::new("product", Realm::LocalNetwork);
    report.record(case, &NormalizedOutcome::idle());
    assert!(!report.is_conforming());
    assert_eq!(report.cases(), 1);
    let text = report.to_string();
    assert!(text.contains("a_joiner_reads_recent_history_and_new_messages / chat"));
    assert!(text.contains("/ transfer_capability"));
    Ok(())
}

#[test]
fn manifests_list_their_dependency_names() {
    let manifest = "[package]\nname = \"app\"\n\n[dependencies]\n# note\nrocket.workspace = true\n\
                    core-crate = { path = \"../x\" }\n\n[dev-dependencies]\ntest-crate = \"1\"\n\n\
                    [dependencies.table-crate]\npath = \"../y\"\n\n[features]\nextra = []\n";
    assert_eq!(
        manifest_dependencies(manifest),
        ["core-crate", "rocket", "table-crate", "test-crate"]
    );
}

#[test]
fn core_and_the_harness_name_no_product_or_interface_crate() -> TestResult {
    let manifest = include_str!("../../Cargo.toml");
    for dependency in manifest_dependencies(manifest) {
        assert!(
            !dependency.starts_with("skeleton-") && !dependency.starts_with("localchat-"),
            "skeleton-core depends on {dependency}"
        );
    }
    let forbidden: Vec<String> = [
        ["localchat", "-tui"],
        ["localchat", "-web"],
        ["localchat", "_tui"],
        ["localchat", "_web"],
        ["skeleton", "-tui"],
        ["skeleton", "-web"],
        ["skeleton", "_tui"],
        ["skeleton", "_web"],
    ]
    .iter()
    .map(|parts| parts.concat())
    .collect();
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(scan_product_tree(core, &forbidden)?, Vec::new());
    Ok(())
}

#[test]
fn the_boundary_scan_finds_names_and_embeds_outside_the_product() -> TestResult {
    let root = std::env::temp_dir().join(format!("localchat-parity-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src"))?;
    std::fs::create_dir_all(root.join("assets"))?;
    std::fs::write(
        root.join("src").join("lib.rs"),
        "const A: &str = include_str!(\"../assets/a.txt\");\n\
         const B: &[u8] = include_bytes!(concat!(\"../../other/\", \"b.png\"));\n\
         // uses other-product\n",
    )?;
    std::fs::write(root.join("assets").join("a.txt"), "fine")?;
    std::fs::write(root.join("assets").join("other-product.png"), [0_u8, 1])?;
    let found = scan_product_tree(&root, &["other-product".to_owned()]);
    let _ = std::fs::remove_dir_all(&root);
    let findings: Vec<(String, String)> = found?
        .into_iter()
        .map(|violation| {
            (
                violation.file.to_string_lossy().replace('\\', "/"),
                violation.finding,
            )
        })
        .collect();
    assert_eq!(
        findings,
        [
            (
                "assets/other-product.png".to_owned(),
                "file name contains other-product".to_owned()
            ),
            (
                "src/lib.rs".to_owned(),
                "text names other-product".to_owned()
            ),
            (
                "src/lib.rs".to_owned(),
                "embeds ../../other/ from outside the product".to_owned()
            ),
        ]
    );
    Ok(())
}
