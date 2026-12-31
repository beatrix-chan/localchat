//! The LocalChat TUI application: the event loop and the effects the shared
//! model asks for.
//!
//! [`TuiModel`] from `skeleton-tui` owns all interface state and never
//! performs I/O. [`App`] feeds it terminal input and decoded server
//! messages, and carries out each [`TuiEffect`] it returns:
//!
//! - Create session starts the embedded server for local network sessions,
//!   then connects to it and sends `session.create`.
//! - Join session connects to the typed host address and sends
//!   `session.join` with the PIN. The host approves or rejects the request.
//! - Commands from the model are wrapped in envelopes by [`SessionLink`].
//! - A dropped connection inside a session is retried with
//!   `session.reconnect` during the server's grace period.
//! - Leave session, End session, and Quit close the connection, and stop
//!   the embedded server when this device hosts the session.
//! - Nearby sessions starts and stops the LAN discovery adapter only when
//!   the user asks, advertises a hosted session while on, and lists results
//!   for the Nearby sessions screen. See [`crate::nearby`].
//! - File transfer adds a Files view, opened with `Ctrl+F` when the host
//!   enables it. See [`files`].
//!
//! Nothing here logs PINs, reconnect credentials, or message bodies.

use self::files::Files;
use crate::cli::StartupIntent;
use crate::endpoint::Endpoint;
use crate::host::{hosting_notice, EmbeddedServer};
use crate::link::{encode, LinkError, SessionLink};
use crate::nearby::{Advertised, Nearby, NearbySettings, REFRESH_INTERVAL};
use crate::net::{ConnectFailure, Connection, NetEvent, NetMessage};
use crate::storage::NameStore;
use crate::terminal::{InputEvent, InputThread, TerminalSession};
use skeleton_core::identity::{generate_display_name, DisplayName, InitialDisplayName};
use skeleton_core::protocol::session::{SessionCommand, SessionEvent, SessionLeave};
use skeleton_core::protocol::system::SystemEvent;
use skeleton_core::{
    ClientEnvelope, ClientEvent, ErrorCode, JsonCodec, Pin, ServerDecodeOutcome, ServerEvent,
};
use skeleton_server::config::DEFAULT_LOCAL_PORT;
use skeleton_server::{DiscoveryError, OsRandomSource, ValidatedConfig};
use skeleton_tui::crossterm::event::Event;
use skeleton_tui::features::{Availability, Feature};
use skeleton_tui::{
    ConnectionEvent, DiscoveryState, FeatureStatus, HostAddress, Screen, StatusLevel,
    StatusMessage, TimeDisplay, TuiAction, TuiConfig, TuiEffect, TuiModel,
};
use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;

/// Delays before each reconnection attempt. Together they stay well inside
/// the default 60-second connection grace period.
const RECONNECT_DELAYS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
];

/// Everything the application needs at startup.
pub struct AppSettings {
    /// The validated configuration of the embedded server.
    pub server: ValidatedConfig,
    /// Where the embedded server listens. Normally the configured address.
    pub listen: SocketAddr,
    /// The interface configuration.
    pub tui: TuiConfig,
    /// The display name offered on the first-run screen.
    pub initial: InitialDisplayName,
    /// Where the confirmed display name is saved, if anywhere.
    pub names: Option<NameStore>,
    /// What to do once the display name is confirmed.
    pub intent: Option<StartupIntent>,
    /// The LAN discovery adapter for Nearby sessions, if any. Nearby
    /// sessions is offered only with an adapter and only when the server
    /// configuration enables LAN discovery.
    pub nearby: Option<NearbySettings>,
}

/// Returns the interface configuration for a server configured with
/// `server`, so local validation matches the limits the server enforces.
#[must_use]
pub fn tui_config(server: &ValidatedConfig, utc_offset_minutes: Option<i16>) -> TuiConfig {
    let mut config = TuiConfig::new(crate::link::REALM, crate::branding::branding());
    let policies = server.limits().command_policies();
    config.name_policy = policies.names;
    config.chat_capacity = policies.chat.history_capacity();
    config.message_max_bytes = policies.chat.max_message_bytes();
    // The embedded server runs games; the model only renders canonical
    // game state and sends commands.
    config.features.tic_tac_toe = Availability::Available;
    // Offered only while the host's snapshot also advertises it.
    config.features.file_transfer = Availability::Available;
    if let Some(minutes) = utc_offset_minutes {
        config.time_display = TimeDisplay::FixedOffset(minutes);
    }
    config
}

/// Runs the interface until the user quits.
pub async fn run(settings: AppSettings) -> io::Result<()> {
    let mut terminal = TerminalSession::start()?;
    let (net_events, mut net) = mpsc::unbounded_channel();
    let (input_events, mut input) = mpsc::unbounded_channel();
    let reader = InputThread::spawn(input_events)?;
    let mut app = App::new(settings, net_events);
    let mut files = app
        .take_file_events()
        .ok_or_else(|| io::Error::from(io::ErrorKind::Other))?;
    let (width, height) = terminal.size()?;
    app.resize(width, height);

    let result = loop {
        if let Err(error) = terminal.draw(|frame| app.draw(frame)) {
            break Err(error);
        }
        if app.should_quit() {
            break Ok(());
        }
        let retry = app.retry_due();
        let nearby = app.nearby_due();
        tokio::select! {
            event = input.recv() => match event {
                Some(InputEvent::Event(event)) => app.handle_terminal(event).await,
                Some(InputEvent::Failed(kind)) => break Err(kind.into()),
                None => break Err(io::ErrorKind::BrokenPipe.into()),
            },
            Some(message) = net.recv() => app.handle_net(message).await,
            Some(event) = files.recv() => app.handle_file_event(event),
            () = sleep_until(retry) => app.handle_retry(),
            () = sleep_until(nearby) => app.handle_nearby_tick(),
        }
    };
    app.shutdown().await;
    reader.stop();
    drop(terminal);
    result
}

/// Waits until `due`, or forever when there is nothing to wait for.
async fn sleep_until(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due).await,
        None => std::future::pending().await,
    }
}

/// What to send once a new connection opens.
enum Opening {
    Create(DisplayName),
    Join { pin: Pin, display_name: DisplayName },
    Reconnect,
}

/// Progress of restoring a dropped session connection.
#[derive(Clone, Copy, Debug)]
struct Retry {
    /// Attempts started so far.
    attempts: usize,
    /// When the next attempt starts, if one is scheduled.
    due: Option<Instant>,
}

/// The application state around the shared model.
pub struct App {
    model: TuiModel,
    server_config: ValidatedConfig,
    listen: SocketAddr,
    names: Option<NameStore>,
    intent: Option<StartupIntent>,
    random: OsRandomSource,
    codec: JsonCodec,
    link: SessionLink,
    host: Option<EmbeddedServer>,
    connection: Option<Connection>,
    target: Option<Endpoint>,
    opening: Option<Opening>,
    retry: Option<Retry>,
    generation: u64,
    net: mpsc::UnboundedSender<NetMessage>,
    nearby: Option<Nearby>,
    nearby_due: Option<Instant>,
    files: Files,
    quit: bool,
}

impl App {
    /// Creates the application on the first-run display-name screen.
    /// Connections report to `net`.
    #[must_use]
    pub fn new(settings: AppSettings, net: mpsc::UnboundedSender<NetMessage>) -> Self {
        let AppSettings {
            server,
            listen,
            tui,
            initial,
            names,
            intent,
            nearby,
        } = settings;
        let mut tui = tui;
        let nearby = nearby.and_then(|settings| Nearby::new(settings, &server));
        if nearby.is_some() {
            tui.features.nearby_sessions = Availability::Available;
        }
        Self {
            model: TuiModel::new(tui, initial),
            server_config: server,
            listen,
            names,
            intent,
            random: OsRandomSource,
            codec: JsonCodec::default(),
            link: SessionLink::new(),
            host: None,
            connection: None,
            target: None,
            opening: None,
            retry: None,
            generation: 0,
            net,
            nearby,
            nearby_due: None,
            files: Files::new(),
            quit: false,
        }
    }

    /// Returns the interface model.
    #[cfg(test)]
    #[must_use]
    pub const fn model(&self) -> &TuiModel {
        &self.model
    }

    /// Returns whether the user asked to quit and cleanup is done.
    #[must_use]
    pub const fn should_quit(&self) -> bool {
        self.quit
    }

    /// Returns when the next reconnection attempt is due.
    #[must_use]
    pub fn retry_due(&self) -> Option<Instant> {
        self.retry.and_then(|retry| retry.due)
    }

    /// Returns when Nearby sessions next refreshes its advertisement and
    /// list.
    #[must_use]
    pub const fn nearby_due(&self) -> Option<Instant> {
        self.nearby_due
    }

    /// Refreshes the hosted session's advertisement and the Nearby
    /// sessions list while discovery is on.
    pub fn handle_nearby_tick(&mut self) {
        self.nearby_due = None;
        if !self.nearby.as_ref().is_some_and(Nearby::is_on) {
            return;
        }
        self.advertise_hosted(false);
        if self.model.screen() == &Screen::Nearby {
            self.refresh_nearby();
        }
        self.nearby_due = Some(Instant::now() + REFRESH_INTERVAL);
    }

    /// Records the terminal size.
    pub fn resize(&mut self, width: u16, height: u16) {
        self.model.set_terminal_size(width, height);
    }

    /// Handles one terminal event.
    pub async fn handle_terminal(&mut self, event: Event) {
        if self.files_input(&event) {
            return;
        }
        let effects = match event {
            Event::Key(key) => self.model.handle_key(key),
            Event::Paste(text) => self.model.handle_paste(&text),
            Event::Resize(width, height) => {
                self.resize(width, height);
                Vec::new()
            }
            _ => Vec::new(),
        };
        self.perform(effects).await;
    }

    /// Handles one report from a connection. Reports from a connection that
    /// was already replaced or closed are ignored.
    pub async fn handle_net(&mut self, message: NetMessage) {
        let current = self.connection.as_ref().map(Connection::generation);
        if current != Some(message.generation) {
            return;
        }
        match message.event {
            NetEvent::Opened => self.opened(),
            NetEvent::Frame(frame) => match *frame {
                Ok(outcome) => self.frame(outcome).await,
                Err(error) => self.model.apply_decode_error(&error),
            },
            NetEvent::Failed(failure) => self.failed(failure).await,
            NetEvent::Lost => self.lost().await,
            NetEvent::Closed => self.connection = None,
        }
    }

    /// Starts the reconnection attempt that is due.
    pub fn handle_retry(&mut self) {
        let Some(retry) = &mut self.retry else {
            return;
        };
        retry.due = None;
        match self.target.clone() {
            Some(endpoint) => self.open(endpoint, Opening::Reconnect),
            None => self.retry = None,
        }
    }

    /// Performs effects from the model, and every effect they lead to.
    pub async fn perform(&mut self, effects: Vec<TuiEffect>) {
        let mut queue = VecDeque::from(effects);
        while let Some(effect) = queue.pop_front() {
            queue.extend(self.perform_one(effect).await);
        }
    }

    /// Closes the connection and stops the embedded server.
    pub async fn shutdown(&mut self) {
        self.retry = None;
        self.opening = None;
        self.files.reset();
        self.close_connection().await;
        self.stop_host().await;
    }

    async fn perform_one(&mut self, effect: TuiEffect) -> Vec<TuiEffect> {
        match effect {
            TuiEffect::Quit => self.quit().await,
            TuiEffect::PreserveDisplayName(name) => return self.preserve(name).await,
            TuiEffect::GenerateDisplayName => self.generate_name(),
            TuiEffect::CreateSession { display_name } => self.create(display_name).await,
            TuiEffect::JoinSession {
                host,
                pin,
                display_name,
            } => self.join(&host, pin, display_name).await,
            TuiEffect::CancelConnection => self.cancel().await,
            TuiEffect::Send(event) => self.send(event),
            TuiEffect::Disconnect => self.disconnect().await,
            TuiEffect::SetNearbySessions(on) => self.set_nearby(on),
            TuiEffect::RefreshNearbySessions => self.refresh_nearby(),
            TuiEffect::OpenFileTransfer => self.open_files(),
        }
        Vec::new()
    }

    async fn quit(&mut self) {
        if self.model.session().is_some() && self.model.connection().is_connected() {
            let leave = ClientEvent::Session(SessionCommand::Leave(SessionLeave {}));
            let envelope = self.link.command(leave, &mut self.random);
            // The close below is queued after this message, so it is sent.
            self.transmit(envelope);
        }
        self.shutdown().await;
        if let Some(nearby) = &mut self.nearby {
            // Quitting stops advertising and listening; there is nobody
            // left to tell if that fails.
            let _ = nearby.stop();
        }
        self.nearby_due = None;
        self.quit = true;
    }

    async fn preserve(&mut self, name: DisplayName) -> Vec<TuiEffect> {
        let saved = match self.names.clone() {
            Some(store) => matches!(
                tokio::task::spawn_blocking(move || store.save(&name)).await,
                Ok(Ok(()))
            ),
            None => false,
        };
        if !saved {
            self.model.report(StatusMessage::warning(
                "Your display name could not be saved on this device for next time.",
            ));
        }
        self.continue_with_intent()
    }

    /// Continues with the startup subcommand once the confirmed name leads
    /// to the start screen.
    fn continue_with_intent(&mut self) -> Vec<TuiEffect> {
        if self.model.screen() != &Screen::Home {
            return Vec::new();
        }
        match self.intent.take() {
            Some(StartupIntent::Create) => self.model.update(TuiAction::CreateSession),
            Some(StartupIntent::Join(host)) => {
                let mut effects = self.model.update(TuiAction::JoinSession);
                effects.extend(self.model.handle_paste(host.as_str()));
                effects.extend(self.model.update(TuiAction::FocusNext));
                effects
            }
            None => Vec::new(),
        }
    }

    fn generate_name(&mut self) {
        match generate_display_name(&mut self.random) {
            Ok(name) => self.model.offer_display_name(name),
            Err(_) => self.model.report(StatusMessage::warning(
                "A new name could not be generated. Try again.",
            )),
        }
    }

    async fn create(&mut self, display_name: DisplayName) {
        self.shutdown().await;
        self.link.clear();
        self.model.apply_connection(ConnectionEvent::Connecting);
        match EmbeddedServer::start(self.server_config.clone(), self.listen).await {
            Ok(host) => {
                let endpoint = host.client_endpoint();
                self.host = Some(host);
                self.open(endpoint, Opening::Create(display_name));
            }
            Err(error) => {
                self.model.apply_connection(ConnectionEvent::Closed);
                self.model
                    .report(StatusMessage::new(StatusLevel::Error, error.to_string()));
            }
        }
    }

    async fn join(&mut self, host: &HostAddress, pin: Pin, display_name: DisplayName) {
        self.shutdown().await;
        self.link.clear();
        match Endpoint::parse(host, DEFAULT_LOCAL_PORT) {
            Ok(endpoint) => {
                self.model.apply_connection(ConnectionEvent::Connecting);
                self.open(endpoint, Opening::Join { pin, display_name });
            }
            Err(error) => self
                .model
                .report(StatusMessage::new(StatusLevel::Error, error.to_string())),
        }
    }

    async fn cancel(&mut self) {
        self.shutdown().await;
        self.link.clear();
        self.model.apply_connection(ConnectionEvent::Closed);
    }

    async fn disconnect(&mut self) {
        self.shutdown().await;
        self.link.clear();
        self.model.apply_connection(ConnectionEvent::Closed);
    }

    fn send(&mut self, event: ClientEvent) {
        if self.connection.is_none() {
            self.model.report(StatusMessage::warning(
                "Not connected to the host. Wait for the connection to return, or leave the session.",
            ));
            return;
        }
        let envelope = self.link.command(event, &mut self.random);
        self.transmit(envelope);
    }

    /// Turns Nearby sessions on or off at the user's request.
    fn set_nearby(&mut self, on: bool) {
        let Some(nearby) = &mut self.nearby else {
            self.not_available(Feature::NearbySessions);
            return;
        };
        let result = if on { nearby.start() } else { nearby.stop() };
        if let Err(error) = result {
            self.model.report(discovery_failure(&error));
            return;
        }
        if !on {
            self.nearby_due = None;
            self.model.set_discovery(DiscoveryState::Off);
            return;
        }
        self.model.set_discovery(DiscoveryState::On);
        self.advertise_hosted(true);
        if self.model.screen() == &Screen::Nearby {
            self.refresh_nearby();
        }
        self.nearby_due = Some(Instant::now() + REFRESH_INTERVAL);
    }

    /// Lists Nearby sessions again.
    fn refresh_nearby(&mut self) {
        let Some(nearby) = &self.nearby else {
            self.not_available(Feature::NearbySessions);
            return;
        };
        match nearby.browse() {
            Ok(sessions) => self.model.set_nearby_sessions(sessions),
            Err(error) => self.model.report(discovery_failure(&error)),
        }
    }

    /// Advertises the session this device hosts while Nearby sessions is
    /// on. `explain` reports when the session cannot be advertised because
    /// only this device can join it.
    fn advertise_hosted(&mut self, explain: bool) {
        let (Some(nearby), Some(host)) = (&mut self.nearby, &self.host) else {
            return;
        };
        if !nearby.is_on() || !self.model.is_host() {
            return;
        }
        match nearby.advertise(host.bound(), self.model.display_name(), &mut self.random) {
            Ok(Advertised::At(_)) => {}
            Ok(Advertised::LoopbackOnly) if explain => {
                self.model.report(StatusMessage::warning(
                    "Nearby sessions is on, but this session is not advertised because only this device can join it. Start LocalChat TUI with --bind 0.0.0.0 to let others join.",
                ));
            }
            Ok(Advertised::LoopbackOnly) => {}
            Err(_) => self.model.report(StatusMessage::warning(
                "This session could not be advertised to Nearby sessions. Others can still join with the address and PIN.",
            )),
        }
    }

    fn not_available(&mut self, feature: Feature) {
        if let Some(notice) = FeatureStatus::Planned.unavailable_notice(feature) {
            self.model.report(StatusMessage::info(notice));
        }
    }

    /// Starts a new connection to `endpoint` that sends `opening` once open.
    fn open(&mut self, endpoint: Endpoint, opening: Opening) {
        self.generation += 1;
        let connection = Connection::open(self.generation, endpoint.events_url(), self.net.clone());
        self.connection = Some(connection);
        self.target = Some(endpoint);
        self.opening = Some(opening);
    }

    fn opened(&mut self) {
        self.model.apply_connection(ConnectionEvent::Connected);
        let envelope = match self.opening.take() {
            Some(Opening::Create(name)) => SessionLink::create(&name, &mut self.random),
            Some(Opening::Join { pin, display_name }) => {
                SessionLink::join(pin, &display_name, &mut self.random)
            }
            Some(Opening::Reconnect) => self.link.reconnect(&mut self.random),
            None => return,
        };
        self.transmit(envelope);
    }

    async fn frame(&mut self, outcome: ServerDecodeOutcome) {
        if self.retry.is_some() && rejects_reconnection(&outcome) {
            // The server may not have noticed that the old connection
            // dropped, and it refuses to restore a participant it still sees
            // as connected. Try again later; once every attempt is used, the
            // connection is reported as lost.
            self.close_connection().await;
            self.model.apply_connection(ConnectionEvent::Reconnecting);
            self.schedule_retry();
            return;
        }
        let mut created = false;
        if let ServerDecodeOutcome::Known(envelope) = &outcome {
            if self.link.addressed_elsewhere(envelope) {
                return;
            }
            self.link.observe(envelope);
            match envelope.event() {
                ServerEvent::Session(SessionEvent::Created(_)) => created = true,
                // The session is back, so reconnection is over.
                ServerEvent::Session(SessionEvent::Joined(_)) => self.retry = None,
                _ => {}
            }
        }
        if let ServerDecodeOutcome::Known(envelope) = &outcome {
            self.files_frame(envelope);
        }
        let effects = self.model.apply_decode_outcome(outcome);
        if created && self.model.screen() == &Screen::Session {
            if let Some(host) = &self.host {
                self.model.report(hosting_notice(host.bound()));
            }
            self.advertise_hosted(false);
        }
        self.perform(effects).await;
    }

    async fn failed(&mut self, failure: ConnectFailure) {
        self.connection = None;
        if self.retry.is_some() {
            self.schedule_retry();
            return;
        }
        self.opening = None;
        self.stop_host().await;
        self.link.clear();
        let target = self
            .target
            .take()
            .map_or_else(|| "the host".to_owned(), |endpoint| endpoint.to_string());
        self.model.apply_connection(ConnectionEvent::Closed);
        self.model.report(StatusMessage::new(
            StatusLevel::Error,
            failure_text(failure, &target),
        ));
    }

    async fn lost(&mut self) {
        self.connection = None;
        self.opening = None;
        if self.model.session().is_some() && self.link.can_reconnect() {
            self.retry.get_or_insert(Retry {
                attempts: 0,
                due: None,
            });
            self.model.apply_connection(ConnectionEvent::Reconnecting);
            self.schedule_retry();
            return;
        }
        self.retry = None;
        self.model.apply_connection(ConnectionEvent::Lost);
        if self.model.session().is_none() {
            self.stop_host().await;
            self.link.clear();
        }
    }

    /// Schedules the next reconnection attempt, or reports the connection
    /// as lost once every attempt is used. The session stays on screen, so
    /// the user can still read it and leave.
    fn schedule_retry(&mut self) {
        let Some(retry) = &mut self.retry else {
            return;
        };
        match RECONNECT_DELAYS.get(retry.attempts) {
            Some(delay) => {
                retry.attempts += 1;
                retry.due = Some(Instant::now() + *delay);
            }
            None => {
                self.retry = None;
                self.model.apply_connection(ConnectionEvent::Lost);
            }
        }
    }

    /// Encodes and sends one envelope, reporting a failure in the status
    /// line.
    fn transmit(&mut self, envelope: Result<ClientEnvelope, LinkError>) {
        let text = envelope.and_then(|envelope| encode(&self.codec, &envelope));
        let sent = match (text, &self.connection) {
            (Ok(text), Some(connection)) => connection.send(text),
            _ => false,
        };
        if !sent {
            self.model.report(StatusMessage::warning(
                "The command could not be sent. Check the connection.",
            ));
        }
    }

    async fn close_connection(&mut self) {
        if let Some(connection) = self.connection.take() {
            connection.close().await;
        }
    }

    async fn stop_host(&mut self) {
        if let Some(nearby) = &mut self.nearby {
            if let Err(error) = nearby.withdraw() {
                self.model.report(discovery_failure(&error));
            }
        }
        if let Some(host) = self.host.take() {
            host.stop().await;
        }
    }
}

/// Returns the status for a Nearby sessions failure.
fn discovery_failure(error: &DiscoveryError) -> StatusMessage {
    match error {
        DiscoveryError::Unavailable(_) => StatusMessage::error(ErrorCode::FeatureUnavailable),
        DiscoveryError::Off => {
            StatusMessage::info("Nearby sessions is off. Press O to turn it on.")
        }
        DiscoveryError::Rejected(_) | DiscoveryError::Full | DiscoveryError::Clock(_) => {
            StatusMessage::warning("Nearby sessions could not be updated. Try again.")
        }
    }
}

/// Returns whether `outcome` is the server refusing `session.reconnect`.
fn rejects_reconnection(outcome: &ServerDecodeOutcome) -> bool {
    matches!(
        outcome,
        ServerDecodeOutcome::Known(envelope)
            if matches!(
                envelope.event(),
                ServerEvent::System(SystemEvent::Error(payload))
                    if payload.code() == ErrorCode::InvalidReconnectState
            )
    )
}

/// Returns the status text for a connection that could not be opened.
fn failure_text(failure: ConnectFailure, target: &str) -> String {
    match failure {
        ConnectFailure::TimedOut => {
            format!("Could not connect to {target}: the host did not answer in time.")
        }
        ConnectFailure::Unreachable => format!(
            "Could not connect to {target}. Check the address and that the host is running LocalChat TUI."
        ),
        ConnectFailure::NotLocalChat => {
            format!("{target} did not answer as a LocalChat TUI server.")
        }
    }
}

mod files;
mod files_view;

#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod nearby_tests;
#[cfg(test)]
mod parity;
#[cfg(test)]
mod tests;
