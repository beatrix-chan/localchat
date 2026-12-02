//! Supervisor tests: deterministic sweeps driven by injected clocks, and
//! graceful-shutdown orchestration without sockets.
//!
//! Connections here are [`Connection`] values read by the test, not socket
//! tasks, so they also show what session close plans deliver.

use super::{Supervisor, SWEEP_INTERVAL};
use crate::clock::MonotonicClock;
use crate::config::ValidatedConfig;
use crate::state::{ServerOptions, ServiceState};
use crate::ws::connection::{Connection, RouteScope};
use skeleton_core::protocol::game::{
    GameCommand, GameEvent, GameInvite, GameKind, InvitationReference,
};
use skeleton_core::protocol::identity::RequestedDisplayName;
use skeleton_core::protocol::session::{
    JoinDecision, SessionCommand, SessionCreate, SessionEvent, SessionJoin,
};
use skeleton_core::protocol::system::SystemEvent;
use skeleton_core::protocol::SessionScope;
use skeleton_core::{
    ClientEnvelope, ClientEvent, Clock, ClockError, ConnectionBinding, DomainError, Envelope,
    ErrorCode, EventType, InvitationId, ParticipantId, Pin, ProtocolCodec, RandomError,
    RandomSource, Realm, RequestId, ServerEnvelope, ServerEvent, Session, SessionId, Timestamp,
};
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn Error>>;

const NOW: Timestamp = Timestamp::from_unix_millis(1_700_000_000_000);
const MILLISECOND: Duration = Duration::from_millis(1);
const HOST_NAME: &str = "calm-otter-07";
const GUEST_NAME: &str = "brave-heron-11";

/// An endless xorshift byte stream.
struct TestRandom(u64);

impl RandomSource for TestRandom {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        for byte in output.iter_mut() {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            let [first, ..] = self.0.to_be_bytes();
            *byte = first;
        }
        Ok(())
    }
}

/// A wall clock that moves only when told to.
struct WallClock(Mutex<Timestamp>);

impl WallClock {
    fn set(&self, now: Timestamp) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }
}

impl Clock for WallClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        Ok(*self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// A monotonic clock that moves only when told to.
struct ManualClock {
    origin: Instant,
    elapsed: Mutex<Duration>,
}

impl ManualClock {
    fn advance(&self, by: Duration) {
        *self.elapsed.lock().unwrap_or_else(PoisonError::into_inner) += by;
    }
}

impl MonotonicClock for ManualClock {
    fn now(&self) -> Instant {
        self.origin + *self.elapsed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `start + offset`.
fn after(start: Timestamp, offset: Duration) -> Result<Timestamp, Box<dyn Error>> {
    start
        .checked_add(offset)
        .ok_or_else(|| "timestamp out of range".into())
}

/// One millisecond before `deadline`.
fn just_before(deadline: Timestamp) -> Result<Timestamp, Box<dyn Error>> {
    deadline
        .as_unix_millis()
        .checked_sub(1)
        .map(Timestamp::from_unix_millis)
        .ok_or_else(|| "timestamp out of range".into())
}

fn types(outbound: &[ServerEnvelope]) -> Vec<EventType> {
    outbound.iter().map(Envelope::event_type).collect()
}

fn error_code(envelope: &ServerEnvelope) -> Option<ErrorCode> {
    match envelope.event() {
        ServerEvent::System(SystemEvent::Error(payload)) => Some(payload.code()),
        _ => None,
    }
}

fn participant_id(connection: &Connection) -> Result<ParticipantId, Box<dyn Error>> {
    connection
        .binding()
        .participant_id()
        .cloned()
        .ok_or_else(|| "expected an admitted participant".into())
}

/// One service with settable clocks, plus helpers that speak the protocol
/// to it.
struct Fixture {
    service: ServiceState,
    wall: Arc<WallClock>,
    monotonic: Arc<ManualClock>,
    next_request: u64,
}

impl Fixture {
    fn local() -> Result<Self, Box<dyn Error>> {
        let config = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|_| None)?;
        let wall = Arc::new(WallClock(Mutex::new(NOW)));
        let monotonic = Arc::new(ManualClock {
            origin: Instant::now(),
            elapsed: Mutex::new(Duration::ZERO),
        });
        let options = ServerOptions::new(config)
            .with_clock(wall.clone())
            .with_monotonic_clock(monotonic.clone())
            .with_random_source(Box::new(TestRandom(0x9e37_79b9_7f4a_7c15)));
        Ok(Self {
            service: ServiceState::new(options),
            wall,
            monotonic,
            next_request: 0,
        })
    }

    fn supervisor(&self) -> Supervisor {
        Supervisor::new(self.service.clone())
    }

    fn connect(&self, n: u8) -> Result<Connection, DomainError> {
        let peer = IpAddr::V4(Ipv4Addr::new(10, 0, 0, n));
        let admission = self.service.admit(Some(peer))?;
        Ok(Connection::new(
            self.service.clone(),
            admission,
            RouteScope::Any,
        ))
    }

    /// Sends `event` from `connection`, addressed to its own session where
    /// the catalog requires one, and returns everything it receives.
    fn send(
        &mut self,
        connection: &mut Connection,
        event: impl Into<ClientEvent>,
    ) -> Result<Vec<ServerEnvelope>, Box<dyn Error>> {
        let event = event.into();
        let session = match event.event_type().session_scope() {
            SessionScope::Absent => None,
            SessionScope::Required | SessionScope::Optional => {
                connection.binding().session_id().cloned()
            }
        };
        self.next_request += 1;
        let request_id = RequestId::parse(format!("req_{:032x}", self.next_request))?;
        let envelope = ClientEnvelope::new(session, Some(request_id), event)?;
        let bytes = self.service.codec().encode_client(&envelope)?;
        Ok(connection.handle_frame(&bytes))
    }

    fn create(&mut self, host: &mut Connection) -> Result<(SessionId, Pin), Box<dyn Error>> {
        let create = SessionCommand::Create(SessionCreate {
            realm: Realm::LocalNetwork,
            display_name: RequestedDisplayName::new(HOST_NAME),
        });
        let outbound = self.send(host, create)?;
        let Some(envelope) = outbound.first() else {
            return Err("expected session.created".into());
        };
        let ServerEvent::Session(SessionEvent::Created(created)) = envelope.event() else {
            return Err(format!("expected session.created, got {:?}", types(&outbound)).into());
        };
        let session_id = envelope.session().cloned().ok_or("expected a session")?;
        Ok((session_id, created.pin.clone()))
    }

    fn join(
        &mut self,
        guest: &mut Connection,
        pin: &Pin,
    ) -> Result<Vec<ServerEnvelope>, Box<dyn Error>> {
        let join = SessionCommand::Join(SessionJoin {
            realm: Realm::LocalNetwork,
            pin: pin.clone(),
            display_name: RequestedDisplayName::new(GUEST_NAME),
        });
        self.send(guest, join)
    }

    /// Admits `guest` through `host`'s approval and drains both.
    fn admit(
        &mut self,
        host: &mut Connection,
        guest: &mut Connection,
        pin: &Pin,
    ) -> Result<(), Box<dyn Error>> {
        let outbound = self.join(guest, pin)?;
        let pending = outbound
            .iter()
            .find_map(|envelope| match envelope.event() {
                ServerEvent::Session(SessionEvent::JoinPending(pending)) => Some(pending),
                _ => None,
            })
            .ok_or("expected session.join_pending")?;
        let approve = SessionCommand::ApproveJoin(JoinDecision {
            join_request_id: pending.join_request_id.clone(),
        });
        host.pending();
        self.send(host, approve)?;
        if !types(&guest.pending()).contains(&EventType::SessionJoined) {
            return Err("expected session.joined".into());
        }
        host.pending();
        Ok(())
    }

    /// Sends a tic-tac-toe invitation from `inviter` to `invitee` and
    /// returns its identifier.
    fn invite(
        &mut self,
        inviter: &mut Connection,
        invitee: &mut Connection,
    ) -> Result<InvitationId, Box<dyn Error>> {
        let invite = GameCommand::Invite(GameInvite {
            game: GameKind::TicTacToe,
            invitee_id: participant_id(invitee)?,
        });
        self.send(inviter, invite)?;
        invitee
            .pending()
            .iter()
            .find_map(|envelope| match envelope.event() {
                ServerEvent::Game(GameEvent::Invited(invitation)) => {
                    Some(invitation.invitation_id.clone())
                }
                _ => None,
            })
            .ok_or_else(|| "expected game.invited".into())
    }

    fn inspect<R>(
        &self,
        session_id: &SessionId,
        read: impl FnOnce(&Session) -> R,
    ) -> Result<R, Box<dyn Error>> {
        Ok(self
            .service
            .registry()
            .inspect(Realm::LocalNetwork, session_id, read)?)
    }
}

#[test]
fn sessions_expire_exactly_at_their_deadline_and_announce_it() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let (session_id, _) = fixture.create(&mut host)?;
    let expires_at = fixture.inspect(&session_id, Session::expires_at)?;
    let supervisor = fixture.supervisor();

    fixture.wall.set(just_before(expires_at)?);
    let early = supervisor.sweep();
    assert_eq!((early.sessions_checked, early.sessions_ended), (1, 0));
    assert_eq!(early.updates_published, 0);
    assert_eq!(fixture.service.registry().len(), 1);
    assert!(host.pending().is_empty());

    fixture.wall.set(expires_at);
    let due = supervisor.sweep();
    assert_eq!((due.sessions_checked, due.sessions_ended), (1, 1));
    assert!(fixture.service.registry().is_empty());
    let outbound = host.pending();
    assert_eq!(types(&outbound), [EventType::SessionExpired]);
    assert_eq!(
        outbound.first().and_then(Envelope::session),
        Some(&session_id)
    );
    assert_eq!(host.binding(), &ConnectionBinding::Unbound);

    // The removed session is not swept again.
    let again = supervisor.sweep();
    assert_eq!((again.sessions_checked, again.sessions_ended), (0, 0));
    Ok(())
}

#[test]
fn grace_periods_lapse_exactly_at_their_deadline() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let mut guest = fixture.connect(2)?;
    let mut watcher = fixture.connect(3)?;
    let (session_id, pin) = fixture.create(&mut host)?;
    fixture.admit(&mut host, &mut guest, &pin)?;
    fixture.admit(&mut host, &mut watcher, &pin)?;
    let grace = fixture
        .service
        .dispatcher()
        .policies()
        .reconnect
        .grace_period();
    let supervisor = fixture.supervisor();

    // A member's grace period ends with participant.left.
    let guest_id = participant_id(&guest)?;
    guest.disconnect();
    host.pending();
    watcher.pending();
    let guest_deadline = after(NOW, grace)?;
    fixture.wall.set(just_before(guest_deadline)?);
    assert_eq!(supervisor.sweep().updates_published, 0);
    assert!(fixture.inspect(&session_id, |session| session
        .participant(&guest_id)
        .is_some())?);

    fixture.wall.set(guest_deadline);
    let lapsed = supervisor.sweep();
    assert_eq!(lapsed.sessions_ended, 0);
    assert!(fixture.inspect(&session_id, |session| session
        .participant(&guest_id)
        .is_none())?);
    assert_eq!(types(&host.pending()), [EventType::ParticipantLeft]);
    assert_eq!(types(&watcher.pending()), [EventType::ParticipantLeft]);

    // The host's grace period ending ends the session for everyone.
    host.disconnect();
    watcher.pending();
    let host_deadline = after(guest_deadline, grace)?;
    fixture.wall.set(just_before(host_deadline)?);
    assert_eq!(supervisor.sweep().sessions_ended, 0);
    assert_eq!(fixture.service.registry().len(), 1);
    assert!(watcher.pending().is_empty());

    fixture.wall.set(host_deadline);
    assert_eq!(supervisor.sweep().sessions_ended, 1);
    assert!(fixture.service.registry().is_empty());
    assert_eq!(types(&watcher.pending()), [EventType::SessionClosed]);
    assert_eq!(watcher.binding(), &ConnectionBinding::Unbound);
    Ok(())
}

#[test]
fn join_requests_lapse_exactly_at_their_deadline() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let mut requester = fixture.connect(2)?;
    let (session_id, pin) = fixture.create(&mut host)?;
    fixture.join(&mut requester, &pin)?;
    host.pending();
    let timeout = fixture
        .service
        .dispatcher()
        .policies()
        .sessions
        .join_request_timeout();
    let deadline = after(NOW, timeout)?;
    let supervisor = fixture.supervisor();

    fixture.wall.set(just_before(deadline)?);
    assert_eq!(supervisor.sweep().updates_published, 0);
    assert_eq!(
        fixture.inspect(&session_id, |s| s.pending_joins().len())?,
        1
    );

    fixture.wall.set(deadline);
    supervisor.sweep();
    assert_eq!(
        fixture.inspect(&session_id, |s| s.pending_joins().len())?,
        0
    );
    let rejected = requester.pending();
    assert_eq!(
        rejected.iter().map(error_code).collect::<Vec<_>>(),
        [Some(ErrorCode::JoinRejected)]
    );
    assert_eq!(types(&host.pending()), [EventType::PresenceUpdate]);
    // As after a host's rejection, the connection may join again.
    assert_eq!(requester.binding(), &ConnectionBinding::Unbound);
    let outbound = fixture.join(&mut requester, &pin)?;
    assert!(types(&outbound).contains(&EventType::SessionJoinPending));
    Ok(())
}

#[test]
fn game_invitations_and_games_time_out_exactly_at_their_deadline() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let mut guest = fixture.connect(2)?;
    let (_, pin) = fixture.create(&mut host)?;
    fixture.admit(&mut host, &mut guest, &pin)?;
    let games = fixture.service.dispatcher().policies().games;
    let supervisor = fixture.supervisor();

    // An unanswered invitation expires for both parties.
    fixture.invite(&mut host, &mut guest)?;
    host.pending();
    let invitation_deadline = after(NOW, games.invitation_timeout())?;
    fixture.wall.set(just_before(invitation_deadline)?);
    assert_eq!(supervisor.sweep().updates_published, 0);
    assert!(host.pending().is_empty() && guest.pending().is_empty());

    fixture.wall.set(invitation_deadline);
    supervisor.sweep();
    assert_eq!(types(&host.pending()), [EventType::GameInviteExpired]);
    assert_eq!(types(&guest.pending()), [EventType::GameInviteExpired]);

    // A game without a move times out for both players.
    let invitation_id = fixture.invite(&mut host, &mut guest)?;
    fixture.send(
        &mut guest,
        GameCommand::Accept(InvitationReference { invitation_id }),
    )?;
    host.pending();
    let game_deadline = after(invitation_deadline, games.game_timeout())?;
    fixture.wall.set(just_before(game_deadline)?);
    assert_eq!(supervisor.sweep().updates_published, 0);
    assert!(host.pending().is_empty() && guest.pending().is_empty());

    fixture.wall.set(game_deadline);
    supervisor.sweep();
    assert_eq!(types(&host.pending()), [EventType::GameFinished]);
    assert_eq!(types(&guest.pending()), [EventType::GameFinished]);
    Ok(())
}

#[test]
fn stale_rate_limit_scopes_are_pruned_exactly_when_refilled() -> TestResult {
    let fixture = Fixture::local()?;
    let refill = fixture
        .service
        .config()
        .limits()
        .rate_policies()
        .websocket_connections
        .refill_interval();
    let supervisor = fixture.supervisor();
    fixture.connect(1)?;

    fixture.monotonic.advance(refill - MILLISECOND);
    assert_eq!(supervisor.sweep().rate_limit_scopes_pruned, 0);
    fixture.monotonic.advance(MILLISECOND);
    assert_eq!(supervisor.sweep().rate_limit_scopes_pruned, 1);
    assert_eq!(supervisor.sweep().rate_limit_scopes_pruned, 0);

    // Pruning changed no decision: the peer still has its full budget.
    fixture.connect(1)?;
    Ok(())
}

#[tokio::test]
async fn shutdown_closes_every_session_once_and_stops_admission() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut first_host = fixture.connect(1)?;
    let mut second_host = fixture.connect(2)?;
    let mut requester = fixture.connect(3)?;
    let (_, pin) = fixture.create(&mut first_host)?;
    fixture.create(&mut second_host)?;
    fixture.join(&mut requester, &pin)?;
    first_host.pending();
    let supervisor = fixture.supervisor();

    let report = supervisor.shut_down().await;
    assert!(report.tasks_finished);
    assert_eq!(report.sessions_closed, 2);
    assert!(fixture.service.is_shutting_down());
    assert!(fixture.service.registry().is_empty());

    // These connections are not socket tasks, so they still read their
    // subscriptions and receive the close plans' notices.
    assert_eq!(types(&first_host.pending()), [EventType::ServerShutdown]);
    assert_eq!(types(&second_host.pending()), [EventType::ServerShutdown]);
    let closed = requester.pending();
    assert_eq!(
        closed.iter().map(error_code).collect::<Vec<_>>(),
        [Some(ErrorCode::SessionClosed)]
    );

    // No command is accepted any more.
    let mut late = fixture.connect(4)?;
    let create = SessionCommand::Create(SessionCreate {
        realm: Realm::LocalNetwork,
        display_name: RequestedDisplayName::new(HOST_NAME),
    });
    let refused = fixture.send(&mut late, create)?;
    assert_eq!(
        refused.iter().map(error_code).collect::<Vec<_>>(),
        [Some(ErrorCode::SessionUnavailable)]
    );
    assert!(fixture.service.registry().is_empty());

    // Shutting down again finds nothing to do.
    let again = supervisor.shut_down().await;
    assert!(again.tasks_finished);
    assert_eq!(again.sessions_closed, 0);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn shutdown_waits_for_tasks_at_most_the_shutdown_timeout() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    fixture.create(&mut host)?;
    let tasks = fixture.service.tasks().clone();
    // One task stops when shutdown begins; the other never does.
    let token = fixture.service.shutdown_token().clone();
    tasks.spawn(async move { token.cancelled().await });
    tasks.spawn(std::future::pending::<()>());
    let timeout = fixture.service.config().limits().shutdown_timeout();

    let started = tokio::time::Instant::now();
    let report = fixture.supervisor().shut_down().await;
    let waited = started.elapsed();
    assert!(!report.tasks_finished);
    assert!(
        waited >= timeout && waited < timeout + Duration::from_millis(10),
        "waited {waited:?} for a {timeout:?} timeout"
    );
    assert_eq!(tasks.len(), 1, "only the stuck task is left");
    // The sessions are removed even though a task is still running.
    assert_eq!(report.sessions_closed, 1);
    assert!(fixture.service.registry().is_empty());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn the_sweep_loop_runs_periodically_until_shutdown() -> TestResult {
    let mut fixture = Fixture::local()?;
    let mut host = fixture.connect(1)?;
    let (session_id, _) = fixture.create(&mut host)?;
    let expires_at = fixture.inspect(&session_id, Session::expires_at)?;
    fixture.supervisor().spawn();
    assert_eq!(fixture.service.tasks().len(), 1);

    // The first sweep runs at once, before the deadline.
    tokio::time::sleep(SWEEP_INTERVAL / 2).await;
    assert_eq!(fixture.service.registry().len(), 1);

    // The next sweep applies the deadline.
    fixture.wall.set(expires_at);
    tokio::time::sleep(SWEEP_INTERVAL).await;
    assert!(fixture.service.registry().is_empty());
    assert_eq!(types(&host.pending()), [EventType::SessionExpired]);

    // The loop stops as soon as shutdown begins.
    let started = tokio::time::Instant::now();
    let report = fixture.supervisor().shut_down().await;
    assert!(report.tasks_finished);
    assert!(started.elapsed() < SWEEP_INTERVAL);
    assert!(fixture.service.tasks().is_empty());
    Ok(())
}
