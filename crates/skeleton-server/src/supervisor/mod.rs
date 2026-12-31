//! Expiration and graceful-shutdown supervision.
//!
//! One [`Supervisor`] per server owns every deadline the server enforces on
//! its own and the graceful-shutdown sequence. [`build_server`] starts it on
//! liftoff and runs its shutdown when Rocket shuts down, so applications get
//! both without wiring anything.
//!
//! # Sweeps
//!
//! [`Supervisor::sweep`] is one synchronous, deterministic step. It reads
//! the injected wall clock and monotonic clock once each and applies every
//! deadline that has passed, through Core's transitions and the registry,
//! so it never decides a domain rule itself:
//!
//! | Deadline | Core transition | Result |
//! | --- | --- | --- |
//! | Session lifetime or inactivity | `Session::expire` | `session.expired`, then the session is removed |
//! | Reconnect grace period and lapsed-identity window | `Session::expire_grace_periods` | `participant.left`; a lapsed host ends the session with `session.closed` |
//! | Join request | `Session::expire_join_requests` | `JOIN_REJECTED` to the requester, whose connection is detached |
//! | Game invitation | `Session::expire_game_invitations` | `game.invite_expired` to both parties |
//! | Game move | `Session::expire_games` | `game.finished` to both players |
//! | Transfer lifetime | `Session::expire_transfers` | `file.expired` to both parties; the upload is revoked and its file deleted |
//! | Rate-limit buckets | `RateLimiters::prune` | refilled scopes are forgotten |
//!
//! A deadline applies at exactly its timestamp: a sweep at the deadline
//! applies it and a sweep one millisecond earlier changes nothing. Each sweep
//! also retries temporary-file deletions that failed.
//!
//! [`Supervisor::run`] sweeps every [`SWEEP_INTERVAL`] until shutdown
//! begins. It holds no lock across an `.await`: each sweep is synchronous
//! and locks one session at a time.
//!
//! # Shutdown
//!
//! [`Supervisor::shut_down`] runs these steps in order:
//!
//! 1. Stop admission. [`ServiceState::begin_shutdown`] closes the task
//!    tracker and cancels the shutdown token. From then on `/healthz`
//!    answers `503`, [`ServiceState::execute`] refuses every command, and a
//!    new WebSocket upgrade is not admitted: it receives `server.shutdown`
//!    and a close frame.
//! 2. Announce. Every connection task stops reading its session
//!    subscription as soon as it sees the cancelled token, sends its own
//!    `server.shutdown`, sends a close frame, and reports its disconnection.
//! 3. Wait for every tracked task, including the sweep loop, for at most the
//!    configured shutdown timeout.
//! 4. Close every session that is still stored with `Session::shut_down`.
//!    Core marks it closing, revokes its reconnect credentials, deletes its
//!    participants, join requests, chat history, invitations, and games, and
//!    returns a close plan. The registry detaches its connections, drops its
//!    broadcast sender, and removes it; [`ServiceState::finish_transition`]
//!    runs the remaining revocation and temporary-file steps.
//!
//! Every connection that is open when shutdown begins gets `server.shutdown`
//! exactly once, before its close frame. Step 2 is the only notice a
//! connection task writes. Core's close plans in step 4 also queue
//! `server.shutdown` for connections still bound to a session, but they are
//! published only after step 1, and a connection task never reads its
//! subscription after it has seen the cancelled token, so those copies are
//! never written. A connection whose task outlives the timeout has already
//! stopped reading, and its later disconnect finds its session gone.
//!
//! Every step is idempotent. Shutting down again, or closing a session that
//! a sweep or a host already removed, finds nothing to do and reports no
//! error.
//!
//! [`build_server`]: crate::build_server

#[cfg(test)]
mod tests;

use crate::diagnostics;
use crate::registry::Effects;
use crate::state::ServiceState;
use skeleton_core::{
    CleanupAction, CloseReason, ConnectionId, Departure, JoinRequestId, ReconnectPolicy, Session,
    Timestamp,
};
use std::time::Duration;
use tokio::time::MissedTickBehavior;

/// How often [`Supervisor::run`] sweeps. A deadline is applied at most this
/// long after it passes.
pub const SWEEP_INTERVAL: Duration = Duration::from_secs(1);

/// What one [`Supervisor::sweep`] did.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SweepReport {
    /// Sessions the sweep examined.
    pub sessions_checked: usize,
    /// Sessions that ended because they expired or their host's grace period
    /// ended.
    pub sessions_ended: usize,
    /// Updates published to the sessions' connections.
    pub updates_published: u64,
    /// Rate-limit scopes forgotten because their budgets had refilled.
    pub rate_limit_scopes_pruned: usize,
}

/// What one [`Supervisor::shut_down`] did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShutdownReport {
    /// Whether every tracked task finished within the shutdown timeout.
    pub tasks_finished: bool,
    /// Sessions that were still stored and were closed and removed.
    pub sessions_closed: usize,
}

/// The expiration and shutdown supervisor of one server.
///
/// Cloning is cheap; every clone supervises the same [`ServiceState`].
#[derive(Clone, Debug)]
pub struct Supervisor {
    service: ServiceState,
}

impl Supervisor {
    /// Creates the supervisor for `service`.
    #[must_use]
    pub const fn new(service: ServiceState) -> Self {
        Self { service }
    }

    /// Applies every deadline that has passed, at the injected clocks'
    /// current times, and prunes refilled rate-limit scopes.
    ///
    /// When the wall clock fails, sessions are left unchanged until the next
    /// sweep; rate limits are still pruned.
    pub fn sweep(&self) -> SweepReport {
        let mut report = SweepReport::default();
        let realm = self.service.realm();
        match self.service.now() {
            Ok(now) => self.expire_sessions(now, &mut report),
            Err(error) => diagnostics::sweep_clock_failed(realm, error.code()),
        }
        if let Some(store) = self.service.transfer_store() {
            store.retry_deletions();
        }
        report.rate_limit_scopes_pruned = self.service.prune_rate_limits();
        diagnostics::sweep_finished(realm, &report);
        report
    }

    /// Sweeps every [`SWEEP_INTERVAL`], starting at once, until graceful
    /// shutdown begins.
    pub async fn run(self) {
        let shutdown = self.service.shutdown_token().clone();
        let mut ticks = tokio::time::interval(SWEEP_INTERVAL);
        // A slow sweep postpones the next one instead of causing a burst.
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => return,
                _ = ticks.tick() => {}
            }
            self.sweep();
        }
    }

    /// Runs [`run`](Self::run) as a task tracked by the service, so graceful
    /// shutdown waits for it to stop. Call it from within a Tokio runtime.
    pub fn spawn(self) {
        let tasks = self.service.tasks().clone();
        tasks.spawn(self.run());
    }

    /// Shuts the server down gracefully and returns what it did.
    ///
    /// In order: [`ServiceState::begin_shutdown`] stops admission and makes
    /// every connection send `server.shutdown` and close; tracked tasks get
    /// at most the configured shutdown timeout to finish; then every session
    /// still stored is closed and removed. Calling it again, or
    /// concurrently, is safe and closes nothing twice.
    pub async fn shut_down(&self) -> ShutdownReport {
        let realm = self.service.realm();
        diagnostics::shutdown_started(realm);
        self.service.begin_shutdown();
        let timeout = self.service.config().limits().shutdown_timeout();
        let tasks = self.service.tasks();
        let tasks_finished = tokio::time::timeout(timeout, tasks.wait()).await.is_ok();
        if !tasks_finished {
            diagnostics::shutdown_timed_out(realm, tasks.len());
        }
        let report = ShutdownReport {
            tasks_finished,
            sessions_closed: self.close_sessions(),
        };
        diagnostics::shutdown_finished(realm, &report);
        report
    }

    /// Applies every deadline that has passed at `now` to each stored
    /// session, one session lock at a time.
    fn expire_sessions(&self, now: Timestamp, report: &mut SweepReport) {
        let realm = self.service.realm();
        let registry = self.service.registry();
        let reconnect = self.service.dispatcher().policies().reconnect;
        for session_id in registry.session_ids() {
            let mut reason = None;
            let applied = registry.apply(realm, &session_id, |session| {
                let (effects, ended) = due_effects(session, &reconnect, now);
                reason = ended;
                effects
            });
            // A session removed since the listing has already been cleaned
            // up.
            let Ok(committed) = applied else {
                continue;
            };
            report.sessions_checked += 1;
            report.updates_published = report.updates_published.saturating_add(committed.published);
            if committed.removed {
                report.sessions_ended += 1;
                diagnostics::session_ended(realm, &committed.session_id, reason);
            }
            self.service.finish_transition(committed);
        }
    }

    /// Closes and removes every stored session for shutdown and returns how
    /// many it removed.
    ///
    /// Call only after [`ServiceState::begin_shutdown`]; see the module
    /// documentation for why its notices are then never written twice.
    fn close_sessions(&self) -> usize {
        let realm = self.service.realm();
        let registry = self.service.registry();
        let mut closed = 0;
        for session_id in registry.session_ids() {
            let mut reason = None;
            let applied = registry.apply(realm, &session_id, |session| {
                let plan = session.shut_down();
                reason = plan.as_ref().map(|plan| plan.reason);
                plan.into()
            });
            // A session removed since the listing needs nothing more.
            if let Ok(committed) = applied {
                if committed.removed {
                    closed += 1;
                    diagnostics::session_ended(realm, &committed.session_id, reason);
                }
                self.service.finish_transition(committed);
            }
        }
        closed
    }
}

/// Returns the effects of every deadline in `session` that has passed at
/// `now`, and the reason the session ended if one of them ended it.
///
/// Session expiry comes first: an expired session ends with
/// `session.expired`, and ending it concludes its grace periods, join
/// requests, invitations, and games, so nothing else applies. Otherwise
/// grace periods lapse, which ends the session when the host's has lapsed,
/// and then join requests, invitations, and games time out. Core returns
/// nothing for a session that is already closing, so the result is empty
/// when nothing is due.
fn due_effects(
    session: &mut Session,
    reconnect: &ReconnectPolicy,
    now: Timestamp,
) -> (Effects, Option<CloseReason>) {
    if let Some(plan) = session.expire(now) {
        let reason = plan.reason;
        return (plan.into(), Some(reason));
    }
    let departures = session.expire_grace_periods(reconnect, now);
    let ended = departures.iter().find_map(|departure| match departure {
        Departure::SessionClosed(plan) => Some(plan.reason),
        Departure::Left(_) => None,
    });
    let mut effects = Effects::from(departures);
    effects.extend(expire_join_requests(session, now));
    effects.extend(session.expire_game_invitations(now));
    effects.extend(session.expire_games(now));
    effects.cleanup.extend(session.expire_transfers(now));
    (effects, ended)
}

/// Lapses every join request whose deadline has passed at `now`, and
/// detaches each lapsed requester's connection after its `JOIN_REJECTED`,
/// as a host's rejection does, so the connection can join again.
///
/// Core decides which requests lapse; the requesters are found by comparing
/// the requests before and after.
fn expire_join_requests(session: &mut Session, now: Timestamp) -> Effects {
    let requesters: Vec<(JoinRequestId, ConnectionId)> = session
        .pending_joins()
        .into_iter()
        .map(|pending| (pending.id().clone(), pending.connection_id().clone()))
        .collect();
    let mut effects = Effects::from(session.expire_join_requests(now));
    effects.cleanup.extend(
        requesters
            .into_iter()
            .filter(|(join_request_id, _)| session.pending_join(join_request_id).is_none())
            .map(|(_, connection_id)| CleanupAction::DetachConnection { connection_id }),
    );
    effects
}
