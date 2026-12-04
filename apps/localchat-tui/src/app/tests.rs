//! Effect-handling tests for the application around the shared model.
//!
//! Network tests start a real embedded server on a free loopback port and
//! drive the application with the same terminal events and connection
//! reports the event loop delivers.

use super::{tui_config, App, AppSettings, Retry};
use crate::branding::TITLE;
use crate::cli::StartupIntent;
use crate::net::{NetEvent, NetMessage};
use crate::storage::NameStore;
use skeleton_core::identity::{validate_display_name, InitialDisplayName, NamePolicy};
use skeleton_core::protocol::chat::{ChatCommand, ChatSend, MessageContent};
use skeleton_core::{ClientEvent, Realm};
use skeleton_server::config::keys;
use skeleton_server::ValidatedConfig;
use skeleton_tui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use skeleton_tui::join::JoinField;
use skeleton_tui::{
    Availability, ConnectionState, HostAddress, Screen, StatusLevel, TimeDisplay, TuiEffect,
    TuiFeatures, Waiting,
};
use std::error::Error;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;

pub(super) type TestResult = Result<(), Box<dyn Error>>;

/// The longest a test waits for the server.
const PATIENCE: Duration = Duration::from_secs(20);

pub(super) fn settings(
    intent: Option<StartupIntent>,
    names: Option<NameStore>,
) -> Result<AppSettings, Box<dyn Error>> {
    let server = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|_| None)?;
    let initial = InitialDisplayName::Generated(validate_display_name(
        "brave-otter-42",
        &NamePolicy::DEFAULT,
    )?);
    Ok(AppSettings {
        listen: "127.0.0.1:0".parse()?,
        tui: tui_config(&server, None),
        server,
        initial,
        names,
        intent,
        nearby: None,
    })
}

pub(super) fn start(settings: AppSettings) -> (App, mpsc::UnboundedReceiver<NetMessage>) {
    let (events, net) = mpsc::unbounded_channel();
    let mut app = App::new(settings, events);
    app.resize(100, 30);
    (app, net)
}

pub(super) fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

pub(super) fn ctrl(character: char) -> Event {
    Event::Key(KeyEvent::new(
        KeyCode::Char(character),
        KeyModifiers::CONTROL,
    ))
}

pub(super) async fn type_text(app: &mut App, text: &str) {
    for character in text.chars() {
        app.handle_terminal(key(KeyCode::Char(character))).await;
    }
}

/// Delivers connection reports and due reconnection attempts until `done`.
pub(super) async fn pump(
    app: &mut App,
    net: &mut mpsc::UnboundedReceiver<NetMessage>,
    done: impl Fn(&App) -> bool,
) -> TestResult {
    let deadline = Instant::now() + PATIENCE;
    while !done(app) {
        let retry = app.retry_due();
        tokio::select! {
            message = net.recv() => app.handle_net(message.ok_or("the channel closed")?).await,
            () = super::sleep_until(retry) => app.handle_retry(),
            () = tokio::time::sleep_until(deadline) => return Err("timed out".into()),
        }
    }
    Ok(())
}

pub(super) fn in_session(app: &App) -> bool {
    app.model().screen() == &Screen::Session
}

/// A folder for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("localchat-tui-app-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hosting_creates_a_session_chats_and_ends_it() -> TestResult {
    let scratch = Scratch::new("hosting");
    let store = NameStore::new(scratch.0.join("display-name"));
    let (mut app, mut net) = start(settings(None, Some(store.clone()))?);

    app.handle_terminal(key(KeyCode::Enter)).await;
    assert_eq!(app.model().screen(), &Screen::Home);
    assert_eq!(store.load().as_deref(), Some("brave-otter-42"));

    app.handle_terminal(key(KeyCode::Char('c'))).await;
    assert!(app.host.is_some());
    pump(&mut app, &mut net, in_session).await?;

    let model = app.model();
    let session = model.session().ok_or("no session")?;
    assert!(model.is_host());
    assert_eq!(session.realm(), Realm::LocalNetwork);
    assert!(session.pin().is_some(), "the host sees the PIN");
    assert_eq!(model.connection(), ConnectionState::Connected);
    let status = model.status().ok_or("no status")?;
    assert!(
        status.text().contains("Only this device can join"),
        "{status}"
    );

    type_text(&mut app, "hello").await;
    app.handle_terminal(key(KeyCode::Enter)).await;
    pump(&mut app, &mut net, |app| app.model().chat().len() == 1).await?;
    let message = app.model().chat().get(0).ok_or("no message")?;
    assert_eq!(message.content.as_str(), "hello");
    assert_eq!(message.sender_name.as_str(), "brave-otter-42");

    app.handle_terminal(ctrl('e')).await;
    app.handle_terminal(key(KeyCode::Char('y'))).await;
    pump(&mut app, &mut net, |app| {
        app.model().screen() == &Screen::Home
    })
    .await?;
    assert!(app.model().session().is_none());
    assert!(app.model().chat().is_empty());
    assert!(app.host.is_none(), "ending the session stops the server");
    assert!(app.connection.is_none());
    assert_eq!(app.model().connection(), ConnectionState::Offline);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_create_subcommand_hosts_after_the_name_and_quit_cleans_up() -> TestResult {
    let (mut app, mut net) = start(settings(Some(StartupIntent::Create), None)?);
    app.handle_terminal(key(KeyCode::Enter)).await;
    assert!(matches!(
        app.model().screen(),
        Screen::Waiting(Waiting::Creating)
    ));
    pump(&mut app, &mut net, in_session).await?;
    assert!(app.model().is_host());

    app.handle_terminal(ctrl('c')).await;
    assert!(app.should_quit());
    assert!(app.host.is_none());
    assert!(app.connection.is_none());
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_connection_is_restored_with_the_same_identity() -> TestResult {
    let (mut app, mut net) = start(settings(None, None)?);
    app.handle_terminal(key(KeyCode::Enter)).await;
    app.handle_terminal(key(KeyCode::Char('c'))).await;
    pump(&mut app, &mut net, in_session).await?;
    let participant = app
        .model()
        .session()
        .map(|session| session.participant_id().clone())
        .ok_or("no session")?;

    // Report a drop for the current connection, as its task would.
    let generation = app.generation;
    app.handle_net(NetMessage {
        generation,
        event: NetEvent::Lost,
    })
    .await;
    assert_eq!(app.model().connection(), ConnectionState::Reconnecting);
    assert!(app.retry_due().is_some());
    assert!(in_session(&app), "the session stays on screen");

    pump(&mut app, &mut net, |app| {
        app.retry.is_none() && app.model().connection() == ConnectionState::Connected
    })
    .await?;
    let session = app.model().session().ok_or("no session")?;
    assert_eq!(session.participant_id(), &participant);
    assert!(session.pin().is_some(), "the host keeps the PIN");
    assert!(app.generation > generation);

    app.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_join_subcommand_fills_the_form_and_unreachable_hosts_are_reported() -> TestResult {
    // A port that was free a moment ago has no listener.
    let closed = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let host = HostAddress::parse(&closed.to_string())?;
    let (mut app, mut net) = start(settings(Some(StartupIntent::Join(host)), None)?);

    app.handle_terminal(key(KeyCode::Enter)).await;
    match app.model().screen() {
        Screen::Join(form) => {
            assert_eq!(form.host().text(), closed.to_string());
            assert_eq!(form.focus(), JoinField::Pin);
        }
        other => return Err(format!("unexpected screen {other:?}").into()),
    }

    type_text(&mut app, "123456").await;
    app.handle_terminal(key(KeyCode::Enter)).await;
    assert!(matches!(
        app.model().screen(),
        Screen::Waiting(Waiting::Joining(_))
    ));
    assert_eq!(app.model().connection(), ConnectionState::Connecting);

    pump(&mut app, &mut net, |app| {
        matches!(app.model().screen(), Screen::Join(_))
    })
    .await?;
    let status = app.model().status().ok_or("no status")?;
    assert_eq!(status.level(), StatusLevel::Error);
    assert!(status.text().contains("Could not connect to"), "{status}");
    assert!(app.connection.is_none());
    assert_eq!(app.model().connection(), ConnectionState::Offline);
    Ok(())
}

#[tokio::test]
async fn gated_features_and_offline_commands_answer_with_a_notice() -> TestResult {
    let (mut app, _net) = start(settings(None, None)?);
    for (effect, notice) in [
        (
            TuiEffect::SetNearbySessions(true),
            "Nearby sessions is not available in this version.",
        ),
        (
            TuiEffect::OpenFileTransfer,
            "File transfer is not available in this version.",
        ),
    ] {
        app.perform(vec![effect]).await;
        let status = app.model().status().ok_or("no status")?;
        assert_eq!(status.text(), notice);
    }

    let chat = ClientEvent::Chat(ChatCommand::Send(ChatSend {
        content: MessageContent::new("hello"),
    }));
    app.perform(vec![TuiEffect::Send(chat)]).await;
    let status = app.model().status().ok_or("no status")?;
    assert_eq!(status.level(), StatusLevel::Warning);
    assert!(status.text().starts_with("Not connected"), "{status}");

    app.perform(vec![TuiEffect::GenerateDisplayName]).await;
    assert!(matches!(app.model().screen(), Screen::Onboarding(_)));
    Ok(())
}

#[tokio::test]
async fn an_unsaved_name_is_reported_without_blocking_the_start_screen() -> TestResult {
    let (mut app, _net) = start(settings(None, None)?);
    app.handle_terminal(key(KeyCode::Enter)).await;
    assert_eq!(app.model().screen(), &Screen::Home);
    let status = app.model().status().ok_or("no status")?;
    assert_eq!(status.level(), StatusLevel::Warning);
    assert!(status.text().contains("could not be saved"), "{status}");
    Ok(())
}

#[test]
fn the_interface_uses_the_server_limits() -> TestResult {
    let pairs = [
        (keys::MAX_MESSAGE_BYTES, "100"),
        (keys::MAX_CHAT_HISTORY, "10"),
        (keys::MAX_DISPLAY_NAME_BYTES, "30"),
    ];
    let lookup = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned())
    };
    let server = ValidatedConfig::from_lookup(Realm::LocalNetwork, &lookup)?;
    let config = tui_config(&server, Some(-90));
    assert_eq!(config.realm, Realm::LocalNetwork);
    assert_eq!(config.message_max_bytes.get(), 100);
    assert_eq!(config.chat_capacity.get(), 10);
    assert_eq!(config.name_policy.max_bytes(), 30);
    assert_eq!(config.time_display, TimeDisplay::FixedOffset(-90));
    assert_eq!(
        config.features,
        TuiFeatures {
            tic_tac_toe: Availability::Available,
            ..TuiFeatures::PLANNED
        }
    );
    assert_eq!(config.branding.title, TITLE);
    assert!(!config.branding.logo.is_empty());
    assert_eq!(tui_config(&server, None).time_display, TimeDisplay::Utc);
    Ok(())
}

#[test]
fn retries_stop_after_the_last_delay() -> TestResult {
    let (events, _net) = mpsc::unbounded_channel();
    let mut app = App::new(settings(None, None)?, events);
    app.retry = Some(Retry {
        attempts: super::RECONNECT_DELAYS.len(),
        due: None,
    });
    app.schedule_retry();
    assert!(app.retry.is_none());
    assert_eq!(app.model().connection(), ConnectionState::Disconnected);

    app.retry = Some(Retry {
        attempts: 0,
        due: None,
    });
    app.schedule_retry();
    assert!(app.retry_due().is_some());
    Ok(())
}
