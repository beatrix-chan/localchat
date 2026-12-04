//! Nearby sessions tests: explicit activation, on/off status, filtered
//! results, and joining through the normal PIN and host-approval flow.
//!
//! Discovery uses the in-memory adapter from `skeleton-server`; the
//! "current LAN" is the loopback network so the joiner can reach a real
//! embedded server on a free port.

use super::tests::{ctrl, in_session, key, pump, settings, start, type_text, TestResult};
use super::App;
use crate::nearby::{NearbySettings, ADVERTISEMENT_LIFETIME};
use crate::net::NetMessage;
use skeleton_core::{Clock, DiscoveryId, Realm, SystemClock};
use skeleton_server::config::keys;
use skeleton_server::discovery::{
    DiscoveryFilter, InMemoryLanDiscovery, InMemoryNetwork, LocalSubnet, SanitizedLabel,
};
use skeleton_server::{DiscoveryRecord, OsRandomSource, ValidatedConfig};
use skeleton_tui::crossterm::event::KeyCode;
use skeleton_tui::{DiscoveryState, Feature, FeatureStatus, Screen, StatusLevel, Waiting};
use std::error::Error;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::mpsc;

fn discovery_enabled() -> Result<ValidatedConfig, Box<dyn Error>> {
    Ok(ValidatedConfig::from_lookup(Realm::LocalNetwork, &|key| {
        (key == keys::DISCOVERY_ENABLED).then(|| "true".to_owned())
    })?)
}

fn lan() -> Result<LocalSubnet, Box<dyn Error>> {
    Ok(LocalSubnet::new("127.0.0.1".parse()?, 8)?)
}

fn nearby_settings(network: &InMemoryNetwork) -> Result<NearbySettings, Box<dyn Error>> {
    Ok(NearbySettings {
        adapter: Arc::new(InMemoryLanDiscovery::new(
            network.clone(),
            DiscoveryFilter::new(lan()?),
            Arc::new(SystemClock),
        )),
        interface: "127.0.0.1".parse()?,
        subnet: lan()?,
        clock: Arc::new(SystemClock),
    })
}

/// An application on the start screen, with Nearby sessions when
/// `network` is given.
async fn app_with(
    network: Option<&InMemoryNetwork>,
    server: ValidatedConfig,
) -> Result<(App, mpsc::UnboundedReceiver<NetMessage>), Box<dyn Error>> {
    let mut settings = settings(None, None)?;
    settings.tui = super::tui_config(&server, None);
    settings.server = server;
    settings.nearby = network.map(nearby_settings).transpose()?;
    let (mut app, net) = start(settings);
    app.handle_terminal(key(KeyCode::Enter)).await;
    Ok((app, net))
}

fn record(endpoint: SocketAddr, realm: Realm) -> Result<DiscoveryRecord, Box<dyn Error>> {
    let mut record = DiscoveryRecord::local_network(
        DiscoveryId::generate(&mut OsRandomSource)?,
        endpoint,
        SanitizedLabel::parse("calm-fox-07")?,
        SystemClock.now()?,
        ADVERTISEMENT_LIFETIME,
    )?;
    record.realm = realm;
    Ok(record)
}

fn nearby_status(app: &App) -> FeatureStatus {
    app.model().feature_status(Feature::NearbySessions)
}

#[tokio::test]
async fn nearby_sessions_needs_an_adapter_and_the_capability() -> TestResult {
    let network = InMemoryNetwork::new();
    let disabled = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|_| None)?;
    let (app, _net) = app_with(Some(&network), disabled).await?;
    assert_eq!(nearby_status(&app), FeatureStatus::Planned);

    let (app, _net) = app_with(None, discovery_enabled()?).await?;
    assert_eq!(nearby_status(&app), FeatureStatus::Planned);

    let (mut app, _net) = app_with(Some(&network), discovery_enabled()?).await?;
    assert_eq!(nearby_status(&app), FeatureStatus::Available);
    assert_eq!(app.model().discovery(), DiscoveryState::Off);
    assert!(app.nearby_due().is_none());

    // Opening the screen and refreshing do not turn discovery on.
    app.handle_terminal(key(KeyCode::Char('n'))).await;
    app.handle_terminal(key(KeyCode::Char('r'))).await;
    assert_eq!(app.model().screen(), &Screen::Nearby);
    assert_eq!(app.model().discovery(), DiscoveryState::Off);
    assert!(!app
        .nearby
        .as_ref()
        .is_some_and(crate::nearby::Nearby::is_on));
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_nearby_session_is_joined_through_the_pin_and_host_approval() -> TestResult {
    let (mut host, mut host_net) = app_with(None, discovery_enabled()?).await?;
    host.handle_terminal(key(KeyCode::Char('c'))).await;
    pump(&mut host, &mut host_net, in_session).await?;
    let bound = host.host.as_ref().ok_or("no server")?.bound();
    let pin = host
        .model()
        .session()
        .and_then(|session| session.pin())
        .map(|pin| pin.expose_secret().to_owned())
        .ok_or("no PIN")?;

    let network = InMemoryNetwork::new();
    network.deliver(record(bound, Realm::LocalNetwork)?);
    network.deliver(record("127.0.0.2:8787".parse()?, Realm::HostedWeb)?);
    network.deliver(record("192.168.1.20:8787".parse()?, Realm::LocalNetwork)?);

    let (mut joiner, mut joiner_net) = app_with(Some(&network), discovery_enabled()?).await?;
    joiner.handle_terminal(key(KeyCode::Char('n'))).await;
    assert!(
        joiner.model().nearby().is_empty(),
        "nothing is listed while off"
    );
    joiner.handle_terminal(key(KeyCode::Char('o'))).await;
    assert_eq!(joiner.model().discovery(), DiscoveryState::On);
    assert!(joiner.nearby_due().is_some());

    // Only the local network record on the current LAN is listed.
    let listed: Vec<String> = joiner
        .model()
        .nearby()
        .sessions()
        .iter()
        .map(|session| session.host().to_string())
        .collect();
    assert_eq!(listed, [bound.to_string()]);

    // Selecting it opens the PIN form; nothing connects yet.
    joiner.handle_terminal(key(KeyCode::Enter)).await;
    assert!(matches!(joiner.model().screen(), Screen::Join(_)));
    assert!(joiner.connection.is_none());

    type_text(&mut joiner, &pin).await;
    joiner.handle_terminal(key(KeyCode::Enter)).await;
    pump(&mut joiner, &mut joiner_net, |app| {
        matches!(app.model().screen(), Screen::Waiting(Waiting::Approval(_)))
    })
    .await?;
    assert!(joiner.model().session().is_none(), "the host must approve");

    joiner.shutdown().await;
    host.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_loopback_session_is_not_advertised_and_off_stops_refreshing() -> TestResult {
    let network = InMemoryNetwork::new();
    let (mut app, mut net) = app_with(Some(&network), discovery_enabled()?).await?;
    app.handle_terminal(key(KeyCode::Char('c'))).await;
    pump(&mut app, &mut net, in_session).await?;

    app.handle_terminal(ctrl('n')).await;
    assert_eq!(app.model().discovery(), DiscoveryState::On);
    let status = app.model().status().ok_or("no status")?;
    assert_eq!(status.level(), StatusLevel::Warning);
    assert!(status.text().contains("not advertised"), "{status}");
    app.handle_nearby_tick();
    assert!(
        network.is_empty(),
        "a loopback-only session is not advertised"
    );
    assert!(app.nearby_due().is_some());

    app.handle_terminal(ctrl('n')).await;
    assert_eq!(app.model().discovery(), DiscoveryState::Off);
    assert!(app.nearby_due().is_none());
    app.shutdown().await;
    Ok(())
}
