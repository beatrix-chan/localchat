//! The parity harness for LocalChat TUI.
//!
//! Runs the canonical catalog from `skeleton-core` through this
//! application's own adapter: each frame is encoded, decoded, and handed to
//! [`App`] exactly as a frame from the embedded server would be, and the
//! resulting [`TuiModel`] is normalized and compared with the approved
//! outcome. Nothing here reads LocalChat Web or its results; both products
//! are compared with the same approved outcomes in their own suites.
//!
//! The terminology check draws the screens a host and a guest pass through
//! into a Ratatui test terminal and checks the drawn text, with the full
//! help text, against the approved labels for local network sessions.

use super::{tui_config, App, AppSettings};
use crate::link::REALM;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use skeleton_core::identity::{validate_display_name, InitialDisplayName, NamePolicy};
use skeleton_core::parity::{
    canonical_catalog, check_terminology, manifest_dependencies, normalize_whitespace,
    scan_product_tree, Alias, CanonicalCase, NormalizedConnection, NormalizedGame,
    NormalizedInvitation, NormalizedMessage, NormalizedOutcome, NormalizedParticipant,
    NormalizedSession, ParityReport, TerminologyProfile, TextSurface, HOST_NAME,
    LOCAL_NETWORK_SESSION, NEARBY_SESSIONS,
};
use skeleton_core::{JsonCodec, ProtocolCodec};
use skeleton_server::ValidatedConfig;
use skeleton_tui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use skeleton_tui::help::{help_sections, HelpItem};
use skeleton_tui::{render, TuiModel};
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
    Ok(normalize(replay(case).await?.model()))
}

/// Returns a fresh application on its first-run name screen.
fn fresh_app() -> Result<App, Box<dyn Error>> {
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
        nearby: None,
    };
    // The receiver is dropped: no case opens a connection.
    let (events, _net) = mpsc::unbounded_channel();
    let mut app = App::new(settings, events);
    app.resize(100, 30);
    Ok(app)
}

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}

/// Accepts the generated name and delivers the case's frames.
async fn replay(case: &CanonicalCase) -> Result<App, Box<dyn Error>> {
    let mut app = fresh_app()?;
    app.handle_terminal(key(KeyCode::Enter, KeyModifiers::NONE))
        .await;
    let codec = JsonCodec::default();
    for frame in &case.frames {
        let bytes = codec.encode_server(frame)?;
        match codec.decode_server(&bytes) {
            Ok(outcome) => app.frame(outcome).await,
            Err(error) => app.model.apply_decode_error(&error),
        }
    }
    Ok(app)
}

/// The size every terminology screen is drawn at, wide enough that the
/// action bar drops no entries.
const SCREEN: (u16, u16) = (160, 45);

/// Draws the application into a test terminal and returns what it shows.
///
/// Box-drawing characters become spaces, so a phrase wrapped inside a
/// bordered pane still reads as one phrase once whitespace is collapsed.
fn shown(app: &mut App, surface: &str) -> Result<TextSurface, Box<dyn Error>> {
    let (width, height) = SCREEN;
    app.resize(width, height);
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| render(frame, app.model()))?;
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            let symbol = buffer[(x, y)].symbol();
            let boxed = symbol
                .chars()
                .all(|character| ('\u{2500}'..='\u{257f}').contains(&character));
            text.push_str(if boxed { " " } else { symbol });
        }
        text.push('\n');
    }
    Ok(TextSurface::new(surface, text))
}

fn case(catalog: &[CanonicalCase], name: &str) -> Result<CanonicalCase, Box<dyn Error>> {
    catalog
        .iter()
        .find(|case| case.name == name)
        .cloned()
        .ok_or_else(|| format!("the catalog has no case {name}").into())
}

/// Every screen a host and a guest pass through, drawn as the terminal
/// shows it, plus the complete help text, which scrolls past one screen.
async fn rendered_surfaces() -> Result<Vec<TextSurface>, Box<dyn Error>> {
    let catalog = canonical_catalog(REALM)?;
    let none = KeyModifiers::NONE;
    let mut surfaces = Vec::new();

    let mut app = fresh_app()?;
    surfaces.push(shown(&mut app, "name screen")?);
    app.handle_terminal(key(KeyCode::Enter, none)).await;
    surfaces.push(shown(&mut app, "start screen")?);
    app.handle_terminal(key(KeyCode::Char('j'), none)).await;
    surfaces.push(shown(&mut app, "join form")?);

    let mut host = replay(&case(&catalog, "host_admits_the_guest")?).await?;
    assert!(host.model().is_host());
    surfaces.push(shown(&mut host, "host session")?);
    host.handle_terminal(key(KeyCode::Char('e'), KeyModifiers::CONTROL))
        .await;
    surfaces.push(shown(&mut host, "end session confirmation")?);
    host.handle_terminal(key(KeyCode::Esc, none)).await;
    host.handle_terminal(key(KeyCode::Char('l'), KeyModifiers::CONTROL))
        .await;
    surfaces.push(shown(&mut host, "leave session confirmation")?);
    host.handle_terminal(key(KeyCode::Esc, none)).await;
    host.handle_terminal(key(KeyCode::F(1), none)).await;
    surfaces.push(shown(&mut host, "help overlay")?);
    let help: Vec<String> = help_sections(&host.model().help_context())
        .iter()
        .flat_map(|section| {
            std::iter::once(section.title.to_owned()).chain(section.items.iter().map(|item| {
                match item {
                    HelpItem::Text(text) => text.to_string(),
                    HelpItem::Key { keys, label } => format!("{keys} {label}"),
                    HelpItem::Subheading(heading) => (*heading).to_owned(),
                }
            }))
        })
        .collect();
    surfaces.push(TextSurface::new("help sections", help.join("\n")));

    let mut player = replay(&case(&catalog, "an_accepted_game_replaces_its_invitation")?).await?;
    if !player.model().game_open() {
        player
            .handle_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL))
            .await;
    }
    assert!(player.model().game_open());
    surfaces.push(shown(&mut player, "game view")?);
    Ok(surfaces)
}

#[tokio::test]
async fn the_terminal_shows_the_approved_terminology() -> TestResult {
    let surfaces = rendered_surfaces().await?;
    let report = check_terminology(&TerminologyProfile::for_realm(REALM), &surfaces);
    assert!(report.is_conforming(), "{report}");

    // Where each label must be shown, not only somewhere.
    let on = |name: &str, label: &str| {
        surfaces
            .iter()
            .find(|surface| surface.name == name)
            .is_some_and(|surface| normalize_whitespace(&surface.text).contains(label))
    };
    for label in ["Create session", "Join session", NEARBY_SESSIONS] {
        assert!(on("start screen", label), "the start screen lacks {label}");
    }
    for label in [
        LOCAL_NETWORK_SESSION,
        "Chat",
        "Participants",
        "Send",
        "Leave session",
        "End session",
        "Tic-tac-toe",
    ] {
        assert!(on("host session", label), "the session lacks {label}");
    }
    assert!(on("game view", "Tic-tac-toe"));
    assert!(on("game view", LOCAL_NETWORK_SESSION));
    Ok(())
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
