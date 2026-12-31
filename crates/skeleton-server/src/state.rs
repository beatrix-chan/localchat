//! Managed service state shared by every route and connection task.
//!
//! [`ServiceState`] is the one value Rocket manages for a server. It owns the
//! realm's [`SessionRegistry`], the Core [`CommandDispatcher`], the injected
//! clocks and random source, the rate limiters, and the shutdown handles.
//! Every field is fixed when the state is built from a [`ValidatedConfig`],
//! so an application cannot change the realm or Core's transition rules.
//!
//! # Locking
//!
//! Command budgets and the random source sit behind their own
//! `std::sync::Mutex`es. [`ServiceState::execute`] takes them inside the
//! registry's synchronous command closure, in this order: command rate
//! limiters, then the random source, then whatever registry locks the
//! dispatcher needs. No code takes the limiters or the random source while
//! holding a registry lock, so the order cannot invert. The WebSocket
//! admission limiter is a separate lock that is never held together with
//! another one. None of these guards is `Send`, so none can be held across an
//! `.await`.
//!
//! The command limiters are shared by every session of the realm, so
//! commands are serialized while they hold them. The critical section is the
//! synchronous, in-memory dispatcher call and never includes I/O.
//!
//! # Shutdown
//!
//! [`ServiceState::shutdown_token`] is cancelled once graceful shutdown
//! begins, and [`ServiceState::execute`] refuses every command from then on.
//! Every WebSocket connection task and the
//! [`Supervisor`](crate::Supervisor) sweep loop run inside
//! [`ServiceState::tasks`] and watch the token. On cancellation a
//! connection sends `server.shutdown`, closes its socket within the
//! configured shutdown timeout, and reports its disconnection to the
//! registry. The supervisor then removes every remaining session.

use crate::clock::{MonotonicClock, SystemMonotonicClock};
use crate::config::ValidatedConfig;
use crate::diagnostics;
use crate::random::OsRandomSource;
use crate::registry::{Committed, RegistryOptions, SessionRegistry};
use crate::transfer::TransferStore;
use skeleton_core::{
    CleanupAction, ClientEnvelope, Clock, CloseReason, CommandContext, CommandDispatcher,
    ConnectionId, DomainError, EventType, JsonCodec, LimitedOperation, RandomError, RandomSource,
    RateLimiter, RateLimiters, RateScope, Realm, SessionError, SystemClock, Timestamp,
    UnavailableReason,
};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

/// The prefix length that groups IPv6 peers into one rate-limit scope. One
/// host normally controls a whole `/64`.
const IPV6_SCOPE_PREFIX_BITS: u32 = 64;

/// Everything needed to build one server.
///
/// [`ServerOptions::new`] selects the production clocks and the operating
/// system's secure random source. Tests replace them with deterministic
/// sources through the `with_` methods. The realm, capabilities, and limits
/// always come from the [`ValidatedConfig`].
pub struct ServerOptions {
    config: ValidatedConfig,
    registry: RegistryOptions,
    clock: Arc<dyn Clock + Send + Sync>,
    monotonic: Arc<dyn MonotonicClock>,
    random: Box<dyn RandomSource + Send>,
}

impl ServerOptions {
    /// Options for a production server with `config`.
    #[must_use]
    pub fn new(config: ValidatedConfig) -> Self {
        Self {
            registry: RegistryOptions::with_default_broadcast(config.limits().max_sessions()),
            config,
            clock: Arc::new(SystemClock),
            monotonic: Arc::new(SystemMonotonicClock),
            random: Box::new(OsRandomSource),
        }
    }

    /// Replaces the session registry settings.
    #[must_use]
    pub fn with_registry_options(mut self, registry: RegistryOptions) -> Self {
        self.registry = registry;
        self
    }

    /// Replaces the wall clock used for canonical timestamps and deadlines.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    /// Replaces the monotonic clock used for rate limits.
    #[must_use]
    pub fn with_monotonic_clock(mut self, monotonic: Arc<dyn MonotonicClock>) -> Self {
        self.monotonic = monotonic;
        self
    }

    /// Replaces the random source. Production servers must keep a
    /// cryptographically secure source.
    #[must_use]
    pub fn with_random_source(mut self, random: Box<dyn RandomSource + Send>) -> Self {
        self.random = random;
        self
    }

    /// Returns the validated configuration.
    #[must_use]
    pub const fn config(&self) -> &ValidatedConfig {
        &self.config
    }
}

impl fmt::Debug for ServerOptions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerOptions")
            .field("config", &self.config)
            .field("registry", &self.registry)
            .finish_non_exhaustive()
    }
}

/// A connection the server agreed to serve.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Admission {
    /// The server-issued connection identifier.
    pub(crate) connection_id: ConnectionId,
    /// The trusted peer scope that pays for pre-admission operations.
    pub(crate) peer_scope: RateScope,
}

/// The thread-safe state Rocket manages for one server.
///
/// Cloning is cheap and every clone refers to the same state.
#[derive(Clone)]
pub struct ServiceState {
    inner: Arc<Inner>,
}

struct Inner {
    config: ValidatedConfig,
    registry: Arc<SessionRegistry>,
    dispatcher: CommandDispatcher,
    codec: JsonCodec,
    clock: Arc<dyn Clock + Send + Sync>,
    monotonic: Arc<dyn MonotonicClock>,
    random: Mutex<Box<dyn RandomSource + Send>>,
    limiters: Mutex<RateLimiters>,
    admission: Mutex<RateLimiter>,
    /// Limits upload requests per peer address.
    uploads: Mutex<RateLimiter>,
    /// Limits download requests separately, with the upload policy.
    downloads: Mutex<RateLimiter>,
    /// Present exactly when file transfer is enabled.
    transfers: Option<Arc<TransferStore>>,
    shutdown: CancellationToken,
    tasks: TaskTracker,
}

impl ServiceState {
    /// Builds the state for `options`, with an empty registry.
    #[must_use]
    pub fn new(options: ServerOptions) -> Self {
        let ServerOptions {
            config,
            registry,
            clock,
            monotonic,
            random,
        } = options;
        let realm = config.realm();
        let limits = config.limits();
        let mut dispatcher =
            CommandDispatcher::new(realm, limits.command_policies(), config.capabilities());
        if config.capabilities().file_transfer {
            dispatcher = dispatcher.with_transfer_policy(limits.transfer_policy());
        }
        let uploads = RateLimiter::new(
            LimitedOperation::Upload,
            limits.rate_policies().uploads,
            limits.rate_limit_scopes(),
        );
        let downloads = uploads.clone();
        let transfers = config
            .paths()
            .transfer_dir()
            .map(|dir| Arc::new(TransferStore::new(dir)));
        let limiters = RateLimiters::new(limits.rate_policies(), limits.rate_limit_scopes());
        let admission = RateLimiter::new(
            LimitedOperation::WebSocketConnection,
            limits.rate_policies().websocket_connections,
            limits.rate_limit_scopes(),
        );
        let codec = JsonCodec::new(limits.max_frame_bytes());
        diagnostics::server_configured(&config);
        Self {
            inner: Arc::new(Inner {
                registry: Arc::new(SessionRegistry::new(realm, registry)),
                dispatcher,
                codec,
                clock,
                monotonic,
                random: Mutex::new(random),
                limiters: Mutex::new(limiters),
                admission: Mutex::new(admission),
                uploads: Mutex::new(uploads),
                downloads: Mutex::new(downloads),
                transfers,
                shutdown: CancellationToken::new(),
                tasks: TaskTracker::new(),
                config,
            }),
        }
    }

    /// Returns the session realm this server serves.
    #[must_use]
    pub fn realm(&self) -> Realm {
        self.inner.config.realm()
    }

    /// Returns the validated configuration.
    #[must_use]
    pub fn config(&self) -> &ValidatedConfig {
        &self.inner.config
    }

    /// Returns the realm's session registry.
    #[must_use]
    pub fn registry(&self) -> &Arc<SessionRegistry> {
        &self.inner.registry
    }

    /// Returns the Core authority for this realm.
    #[must_use]
    pub fn dispatcher(&self) -> &CommandDispatcher {
        &self.inner.dispatcher
    }

    /// Returns the protocol codec, which rejects frames larger than the
    /// configured WebSocket message limit.
    #[must_use]
    pub fn codec(&self) -> &JsonCodec {
        &self.inner.codec
    }

    /// Returns the current canonical wall-clock time, or `INTERNAL_ERROR`
    /// when the clock fails.
    pub fn now(&self) -> Result<Timestamp, DomainError> {
        Ok(self.inner.clock.now()?)
    }

    /// Returns the current monotonic instant.
    #[must_use]
    pub fn instant(&self) -> Instant {
        self.inner.monotonic.now()
    }

    /// Runs one decoded command through the Core authority and publishes the
    /// result.
    ///
    /// `context` must be built from server-held connection state. The
    /// transport never changes sessions itself: this is the only command
    /// path. On success, pass the result to
    /// [`finish_transition`](Self::finish_transition) after taking its
    /// subscription.
    ///
    /// Once graceful shutdown has begun, every command fails with
    /// `SESSION_UNAVAILABLE` and changes nothing, so no session is created,
    /// joined, or changed while the server is closing them.
    ///
    /// A command that creates or ends a session records `session.created`
    /// or `session.ended` diagnostics.
    pub fn execute(
        &self,
        context: &CommandContext,
        envelope: ClientEnvelope,
    ) -> Result<Committed, DomainError> {
        if self.is_shutting_down() {
            return Err(SessionError::Unavailable {
                reason: UnavailableReason::Closing,
            }
            .into());
        }
        let event_type = envelope.event_type();
        let inner = &*self.inner;
        let committed = inner.registry.execute(context.realm, |store| {
            let mut limiters = lock(&inner.limiters);
            let mut random = lock(&inner.random);
            inner
                .dispatcher
                .handle(store, &mut limiters, &mut **random, context, envelope)
        })?;
        let realm = self.realm();
        if event_type == EventType::SessionCreate {
            diagnostics::session_created(realm, &committed.session_id);
        }
        if committed.removed {
            let reason = command_close_reason(event_type);
            diagnostics::session_ended(realm, &committed.session_id, reason);
        }
        Ok(committed)
    }

    /// Runs the cleanup steps a published transition left to the server.
    ///
    /// The registry has already sent notices, detached connections, and
    /// removed ended sessions. The remaining steps stop uploads and delete
    /// temporary files. This server issues no per-participant grant beyond
    /// the connection binding, which detachment already ended.
    pub fn finish_transition(&self, committed: Committed) {
        diagnostics::events_undeliverable(
            self.realm(),
            &committed.session_id,
            &committed.undeliverable,
        );
        // The match is exhaustive so that a new cleanup step cannot be
        // skipped silently.
        for step in &committed.cleanup {
            match step {
                CleanupAction::DeleteTemporaryFiles { session_id } => {
                    if let Some(store) = self.transfer_store() {
                        store.delete_session(session_id);
                    }
                }
                CleanupAction::RevokeUploadAuthorization { transfer_id } => {
                    if let Some(store) = self.transfer_store() {
                        store.revoke(transfer_id);
                    }
                }
                CleanupAction::DeleteTemporaryFile { transfer_id } => {
                    if let Some(store) = self.transfer_store() {
                        store.delete(transfer_id);
                    }
                }
                // Nothing to revoke; see above. The registry carries out the
                // rest itself.
                CleanupAction::RevokeParticipant { .. }
                | CleanupAction::Notify(_)
                | CleanupAction::DetachConnection { .. }
                | CleanupAction::RemoveSession { .. } => {}
            }
        }
    }

    /// Admits one WebSocket connection from `peer`.
    ///
    /// Spends one WebSocket-connection token from the peer's address scope,
    /// then issues a fresh connection identifier. Fails with `RATE_LIMITED`
    /// or `CAPACITY_EXCEEDED` when the budget is spent, and with
    /// `INTERNAL_ERROR` when the random source fails.
    pub(crate) fn admit(&self, peer: Option<IpAddr>) -> Result<Admission, DomainError> {
        let peer_scope = RateScope::Address(peer_address(peer));
        let now = self.instant();
        lock(&self.inner.admission).acquire(&peer_scope, now)?;
        let connection_id = self.issue_connection_id()?;
        Ok(Admission {
            connection_id,
            peer_scope,
        })
    }

    /// Returns the temporary-file store when file transfer is enabled.
    pub(crate) fn transfer_store(&self) -> Option<&Arc<TransferStore>> {
        self.inner.transfers.as_ref()
    }

    /// Spends one upload token from the peer's address scope.
    pub(crate) fn admit_upload(&self, peer: Option<IpAddr>) -> Result<(), DomainError> {
        let scope = RateScope::Address(peer_address(peer));
        let now = self.instant();
        lock(&self.inner.uploads).acquire(&scope, now)?;
        Ok(())
    }

    /// Spends one download token from the peer's address scope.
    pub(crate) fn admit_download(&self, peer: Option<IpAddr>) -> Result<(), DomainError> {
        let scope = RateScope::Address(peer_address(peer));
        let now = self.instant();
        lock(&self.inner.downloads).acquire(&scope, now)?;
        Ok(())
    }

    /// Draws a random storage name for one temporary file.
    pub(crate) fn temporary_file_name(&self) -> Result<String, RandomError> {
        let mut bytes = [0_u8; 16];
        lock(&self.inner.random).fill_bytes(&mut bytes)?;
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(format!("upload-{hex}.part"))
    }

    /// Draws a fresh server-issued connection identifier.
    pub(crate) fn issue_connection_id(&self) -> Result<ConnectionId, RandomError> {
        ConnectionId::generate(&mut **lock(&self.inner.random))
    }

    /// Forgets every rate-limit scope whose budget has fully refilled and
    /// returns how many were removed. Later decisions are unchanged.
    pub fn prune_rate_limits(&self) -> usize {
        let now = self.instant();
        let commands = lock(&self.inner.limiters).prune(now);
        let admissions = lock(&self.inner.admission).prune(now);
        let uploads = lock(&self.inner.uploads).prune(now);
        let downloads = lock(&self.inner.downloads).prune(now);
        commands
            .saturating_add(admissions)
            .saturating_add(uploads)
            .saturating_add(downloads)
    }

    /// Returns the token that is cancelled when graceful shutdown begins.
    #[must_use]
    pub fn shutdown_token(&self) -> &CancellationToken {
        &self.inner.shutdown
    }

    /// Returns the tracker that holds every WebSocket connection task and
    /// the supervisor's sweep loop.
    ///
    /// A connection is tracked from the moment its upgrade is accepted.
    /// After [`begin_shutdown`](Self::begin_shutdown), `tasks().wait()`
    /// completes once every tracked task has finished.
    #[must_use]
    pub fn tasks(&self) -> &TaskTracker {
        &self.inner.tasks
    }

    /// Begins graceful shutdown: closes the task tracker and cancels the
    /// shutdown token, so commands are refused, new connections are turned
    /// away, the sweep loop stops, and every connection sends
    /// `server.shutdown` and closes. Calling it again has no further effect.
    ///
    /// It does not remove sessions;
    /// [`Supervisor::shut_down`](crate::Supervisor::shut_down) calls it and
    /// then does.
    pub fn begin_shutdown(&self) {
        self.inner.tasks.close();
        self.inner.shutdown.cancel();
    }

    /// Returns whether graceful shutdown has begun.
    #[must_use]
    pub fn is_shutting_down(&self) -> bool {
        self.inner.shutdown.is_cancelled()
    }
}

impl fmt::Debug for ServiceState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceState")
            .field("realm", &self.realm())
            .field("sessions", &self.inner.registry.len())
            .field("shutting_down", &self.is_shutting_down())
            .finish_non_exhaustive()
    }
}

/// Returns the address whose budget a peer spends.
///
/// IPv4-mapped IPv6 addresses count as their IPv4 address, and other IPv6
/// addresses are grouped by their `/64` prefix. A peer whose address the
/// transport does not report shares the unspecified IPv4 address with every
/// other such peer, so it still has a bounded budget.
///
/// The address is the client IP chosen by the WebSocket request guard: the
/// TCP peer, or in hosted mode with `LOCALCHAT_TRUSTED_PROXY_HOPS` set to `N`,
/// the `N`th `X-Forwarded-For` entry from the right. With the setting off,
/// every client behind a proxy shares the proxy's budget.
pub(crate) fn peer_address(peer: Option<IpAddr>) -> IpAddr {
    match peer {
        None => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        Some(IpAddr::V4(address)) => IpAddr::V4(address),
        Some(IpAddr::V6(address)) => match address.to_ipv4_mapped() {
            Some(mapped) => IpAddr::V4(mapped),
            None => {
                let prefix = u128::MAX << (128 - IPV6_SCOPE_PREFIX_BITS);
                IpAddr::V6(Ipv6Addr::from(u128::from(address) & prefix))
            }
        },
    }
}

/// Returns why a command that removed its session ended it.
///
/// Core ends a session from a command only for `session.close`, and for
/// `session.leave` sent by the host. Any other command reports no reason.
const fn command_close_reason(event_type: EventType) -> Option<CloseReason> {
    match event_type {
        EventType::SessionClose => Some(CloseReason::HostClosed),
        EventType::SessionLeave => Some(CloseReason::HostLeft),
        _ => None,
    }
}

/// Locks `mutex`, recovering the value if a panic poisoned it.
///
/// The guarded values stay consistent across a panic: rate limiters change
/// a bucket only after deciding, and a random source has no invariants.
fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
