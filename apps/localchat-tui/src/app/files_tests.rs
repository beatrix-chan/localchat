//! File transfer between a hosting and a joining application over a real
//! embedded server.

use super::files::FileEvent;
use super::tests::{ctrl, in_session, key, pump, settings, start, type_text, TestResult};
use super::App;
use crate::net::NetMessage;
use skeleton_core::Realm;
use skeleton_server::config::keys;
use skeleton_server::ValidatedConfig;
use skeleton_tui::crossterm::event::{Event, KeyCode};
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;

struct Peer {
    app: App,
    net: mpsc::UnboundedReceiver<NetMessage>,
    files: mpsc::UnboundedReceiver<FileEvent>,
}

/// Delivers both applications' reports until `done`.
async fn pump_both(
    host: &mut Peer,
    guest: &mut Peer,
    done: impl Fn(&App, &App) -> bool,
) -> TestResult {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(&host.app, &guest.app) {
        tokio::select! {
            Some(message) = host.net.recv() => host.app.handle_net(message).await,
            Some(message) = guest.net.recv() => guest.app.handle_net(message).await,
            Some(event) = host.files.recv() => host.app.handle_file_event(event),
            Some(event) = guest.files.recv() => guest.app.handle_file_event(event),
            () = tokio::time::sleep_until(deadline) => return Err("timed out".into()),
        }
    }
    Ok(())
}

fn state(app: &App) -> String {
    app.files
        .entries
        .first()
        .map_or_else(String::new, |entry| format!("{:?}", entry.state))
}

fn peer(mut app: App, net: mpsc::UnboundedReceiver<NetMessage>) -> Result<Peer, &'static str> {
    let files = app.take_file_events().ok_or("no file events")?;
    Ok(Peer { app, net, files })
}

async fn replace_text(app: &mut App, text: &Path) {
    for _ in 0..app
        .files
        .prompt
        .as_ref()
        .map_or(0, |prompt| prompt.editor.char_count())
    {
        app.handle_terminal(key(KeyCode::Backspace)).await;
    }
    app.handle_terminal(Event::Paste(format!("\"{}\"", text.display())))
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_is_saved_only_after_consent_and_a_save_without_overwriting() -> TestResult {
    let scratch = std::env::temp_dir().join(format!("localchat-tui-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let downloads = scratch.join("downloads");
    std::fs::create_dir_all(&downloads)?;
    let source = scratch.join("report.txt");
    let content: Vec<u8> = (0..200_000_u32).map(|n| (n % 251) as u8).collect();
    std::fs::write(&source, &content)?;
    std::fs::write(downloads.join("report.txt"), "already here")?;

    let transfer_dir = scratch.join("server").to_string_lossy().into_owned();
    let mut hosting = settings(None, None)?;
    hosting.server = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|key| match key {
        keys::FILE_TRANSFER_ENABLED => Some("true".to_owned()),
        keys::TRANSFER_DIR => Some(transfer_dir.clone()),
        _ => None,
    })?;
    let (mut app, mut net) = start(hosting);
    app.handle_terminal(key(KeyCode::Enter)).await;
    app.handle_terminal(key(KeyCode::Char('c'))).await;
    pump(&mut app, &mut net, in_session).await?;
    let pin = app
        .model()
        .session()
        .and_then(|session| session.pin().cloned())
        .ok_or("no PIN")?;
    let address = app.host.as_ref().ok_or("no server")?.bound();
    let mut host = peer(app, net)?;

    let (app, net) = start(settings(None, None)?);
    let mut guest = peer(app, net)?;
    guest.app.handle_terminal(key(KeyCode::Enter)).await;
    guest.app.handle_terminal(key(KeyCode::Char('j'))).await;
    type_text(&mut guest.app, &address.to_string()).await;
    guest.app.handle_terminal(key(KeyCode::Tab)).await;
    type_text(&mut guest.app, pin.expose_secret()).await;
    guest.app.handle_terminal(key(KeyCode::Enter)).await;
    pump_both(&mut host, &mut guest, |host, _| {
        host.model()
            .session()
            .is_some_and(|session| session.roster().pending_count() == 1)
    })
    .await?;
    // Select the join request below the host and approve it.
    host.app.handle_terminal(key(KeyCode::Tab)).await;
    host.app.handle_terminal(key(KeyCode::Down)).await;
    host.app.handle_terminal(key(KeyCode::Char('a'))).await;
    pump_both(&mut host, &mut guest, |host, guest| {
        in_session(guest)
            && host
                .model()
                .session()
                .is_some_and(|session| session.roster().participant_count() == 2)
    })
    .await?;

    // Approving moves the selection to the host; the guest is below.
    host.app.handle_terminal(key(KeyCode::Down)).await;
    host.app.handle_terminal(ctrl('f')).await;
    host.app.handle_terminal(key(KeyCode::Char('n'))).await;
    assert!(host.app.files.prompt.is_some(), "no receiver selected");
    replace_text(&mut host.app, &source).await;
    host.app.handle_terminal(key(KeyCode::Enter)).await;
    pump_both(&mut host, &mut guest, |_, guest| {
        state(guest) == "AwaitingAnswer"
    })
    .await?;
    assert_eq!(std::fs::read_dir(&downloads)?.count(), 1);

    guest.app.handle_terminal(ctrl('f')).await;
    guest.app.handle_terminal(key(KeyCode::Char('a'))).await;
    pump_both(&mut host, &mut guest, |host, guest| {
        state(host) == "Sent" && state(guest) == "Ready"
    })
    .await?;
    // Accepting alone saves nothing.
    assert_eq!(std::fs::read_dir(&downloads)?.count(), 1);

    guest.app.handle_terminal(key(KeyCode::Char('s'))).await;
    replace_text(&mut guest.app, &downloads).await;
    guest.app.handle_terminal(key(KeyCode::Enter)).await;
    pump_both(&mut host, &mut guest, |host, guest| {
        state(host) == "Delivered" && state(guest).starts_with("Saved")
    })
    .await?;
    assert_eq!(std::fs::read(downloads.join("report (1).txt"))?, content);
    assert_eq!(
        std::fs::read_to_string(downloads.join("report.txt"))?,
        "already here"
    );

    guest.app.shutdown().await;
    host.app.shutdown().await;
    assert!(host.app.files.entries.is_empty());
    std::fs::remove_dir_all(&scratch)?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_without_file_transfer_answers_with_a_notice() -> TestResult {
    let (mut app, mut net) = start(settings(None, None)?);
    app.handle_terminal(key(KeyCode::Enter)).await;
    app.handle_terminal(key(KeyCode::Char('c'))).await;
    pump(&mut app, &mut net, in_session).await?;

    app.handle_terminal(ctrl('f')).await;
    assert!(!app.files.open);
    let status = app.model().status().ok_or("no status")?;
    assert_eq!(
        status.text(),
        skeleton_core::protocol::ErrorCode::FeatureUnavailable.safe_message()
    );
    app.shutdown().await;
    Ok(())
}
