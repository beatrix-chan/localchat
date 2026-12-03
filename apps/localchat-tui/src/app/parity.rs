//! The parity harness for LocalChat TUI.
//!
//! Runs the canonical catalog from `skeleton-core` through this
//! application's own adapter: each frame is encoded, decoded, and handed to
//! [`App`] exactly as a frame from the embedded server would be, and the
//! resulting [`TuiModel`] is normalized and compared with the approved
//! outcome. Nothing here reads LocalChat Web or its results; both products
//! are compared with the same approved outcomes in their own suites.

use super::{tui_config, App, AppSettings};
use crate::link::REALM;
use skeleton_core::identity::{validate_display_name, InitialDisplayName, NamePolicy};
use skeleton_core::parity::{
    canonical_catalog, manifest_dependencies, scan_product_tree, Alias, CanonicalCase,
    NormalizedConnection, NormalizedGame, NormalizedInvitation, NormalizedMessage,
    NormalizedOutcome, NormalizedParticipant, NormalizedSession, ParityReport, HOST_NAME,
};
use skeleton_core::{JsonCodec, ProtocolCodec};
use skeleton_server::ValidatedConfig;
use skeleton_tui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use skeleton_tui::TuiModel;
use std::error::Error;
use std::path::Path;
use tokio::sync::mpsc;

type TestResult = Result<(), Box<dyn Error>>;

/// Normalizes what the terminal interface shows.
fn normalize(model: &TuiModel) -> NormalizedOutcome {
    let connection = if model.connection().is_connected() {
        NormalizedConnection::Connected
    } else {
        NormalizedConnection::NotConnected
    };
    let session = model.session().map(|session| NormalizedSession {
        realm: session.realm(),
        own: Alias::of(session.participant_id()),
        is_host: model.is_host(),
        pin_shown: session.pin().is_some(),
        participants: session
            .presence()
            .participants
            .iter()
            .map(|participant| NormalizedParticipant {
                alias: Alias::of(&participant.participant_id),
                display_name: participant.display_name.to_string(),
                role: participant.role,
                connection: participant.connection,
            })
            .collect(),
        pending_joins: session
            .presence()
            .pending_joins
            .iter()
            .map(|pending| pending.display_name.to_string())
            .collect(),
        file_transfer: session.capabilities().file_transfer,
    });
    NormalizedOutcome {
        connection,
        session,
        chat: model
            .chat()
            .messages()
            .iter()
            .map(|message| NormalizedMessage {
                sender: Alias::of(&message.sender_id),
                sender_name: message.sender_name.to_string(),
                content: message.content.as_str().to_owned(),
                sequence: message.sequence,
            })
            .collect(),
        invitations: model
            .game()
            .invitations()
            .iter()
            .map(|invitation| NormalizedInvitation {
                inviter: Alias::of(&invitation.inviter_id),
                invitee: Alias::of(&invitation.invitee_id),
            })
            .collect(),
        game: model.game().active().map(NormalizedGame::from_snapshot),
        error: model.status().and_then(|status| status.code()),
    }
}

/// Runs one case through a fresh application on its start screen.
async fn run(case: &CanonicalCase) -> Result<NormalizedOutcome, Box<dyn Error>> {
    let server = ValidatedConfig::from_lookup(REALM, &|_| None)?;
    let initial =
        InitialDisplayName::Generated(validate_display_name(HOST_NAME, &NamePolicy::DEFAULT)?);
    let settings = AppSettings {
        listen: "127.0.0.1:0".parse()?,
        tui: tui_config(&server, None),
        server,
        initial,
        names: None,
        intent: None,
    };
    let (events, _net) = mpsc::unbounded_channel();
    let mut app = App::new(settings, events);
    app.resize(100, 30);
    app.handle_terminal(Event::Key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::NONE,
    )))
    .await;
    let codec = JsonCodec::default();
    for frame in &case.frames {
        let bytes = codec.encode_server(frame)?;
        match codec.decode_server(&bytes) {
            Ok(outcome) => app.frame(outcome).await,
            Err(error) => app.model.apply_decode_error(&error),
        }
    }
    Ok(normalize(app.model()))
}

#[tokio::test]
async fn the_canonical_catalog_projects_to_the_approved_outcomes() -> TestResult {
    let catalog = canonical_catalog(REALM)?;
    let mut report = ParityReport::new("LocalChat TUI", REALM);
    for case in &catalog {
        report.record(case, &run(case).await?);
    }
    assert_eq!(report.cases(), catalog.len());
    assert!(report.is_conforming(), "{report}");
    Ok(())
}

/// Names of the browser product, its interface crate, and its assets, built
/// at run time so this file does not match its own scan.
fn browser_product_names() -> Vec<String> {
    [
        ["localchat", "-web"].as_slice(),
        &["localchat", "_web"],
        &["skeleton", "-web"],
        &["skeleton", "_web"],
        &["fav", "icon"],
        &["apple-touch", "-icon"],
        &["style", ".css"],
    ]
    .iter()
    .map(|parts| parts.concat())
    .collect()
}

#[test]
fn the_application_does_not_depend_on_the_browser_product() -> TestResult {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let violations = scan_product_tree(root, &browser_product_names())?;
    assert!(violations.is_empty(), "{violations:#?}");

    let manifest = std::fs::read_to_string(root.join("Cargo.toml"))?;
    let workspace: Vec<String> = manifest_dependencies(&manifest)
        .into_iter()
        .filter(|name| name.starts_with("skeleton-") || name.starts_with("localchat-"))
        .collect();
    assert_eq!(
        workspace,
        ["skeleton-core", "skeleton-server", "skeleton-tui"]
    );
    Ok(())
}
