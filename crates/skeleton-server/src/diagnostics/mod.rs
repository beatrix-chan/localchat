//! Structured diagnostics for the shared server.
//!
//! Every `tracing` event the shared server emits is built by a function in
//! this module. The functions take only typed, non-content arguments: realms,
//! catalog event types, error codes, close reasons, counts, flags, and
//! server-issued identifiers. No function accepts a string, a payload, an
//! envelope, or a secret wrapper, so a call site cannot attach client text to
//! a diagnostic.
//!
//! This crate never installs a subscriber. The application chooses one, and
//! without one every event here is a no-op. Nothing is sent anywhere: there
//! is no telemetry, analytics, or crash reporting.
//!
//! Every event uses the target [`TARGET`], so an application can filter all
//! shared-server diagnostics with one directive.
//!
//! # Fields
//!
//! Every event carries `kind`, a stable dotted name for the diagnostic, and
//! `realm`. The other fields are drawn from this catalogue:
//!
//! | Field | Values |
//! | --- | --- |
//! | `kind` | The diagnostic name, such as `connection.opened`; see below |
//! | `realm` | `local_network` or `hosted_web` |
//! | `mode` | `local` or `demo` |
//! | `file_transfer`, `lan_discovery`, `public_session_creation` | Whether the capability is enabled |
//! | `connection_id` | The server-issued `con_` identifier, which is never sent to clients |
//! | `session_id` | The canonical server-issued `ses_` identifier |
//! | `route` | `events` or `session_events` |
//! | `frame` | `text` or `binary` |
//! | `event_family` | `identity`, `session`, `presence`, `chat`, `game`, `transfer`, or `system` |
//! | `event_type` | A dotted name from the version 1 catalog |
//! | `event_name_bytes` | The byte length of an unknown event name |
//! | `error_code` | A stable protocol error code, such as `RATE_LIMITED` |
//! | `limited_operation` | The rate-limited operation class, such as `pin_attempt` |
//! | `origin_rejection` | `missing`, `null`, `malformed`, or `mismatch` |
//! | `host_rejection` | `missing`, `repeated`, `malformed`, or `not_allowed` |
//! | `close_reason` | `shutdown`, `message_too_large`, `peer_closed`, or `transport_failed` |
//! | `end_reason` | `host_closed`, `host_left`, `expired`, `shutdown`, or `unspecified` |
//! | `timed_out`, `restored`, `tasks_finished` | Flags |
//! | `published`, `skipped`, `count`, `remaining_tasks`, `sessions_checked`, `sessions_ended`, `sessions_closed`, `updates_published`, `rate_limit_scopes_pruned` | Counts |
//!
//! # Events
//!
//! | `kind` | Level | Fields besides `kind` and `realm` |
//! | --- | --- | --- |
//! | `server.configured` | info | `mode`, the three capability flags |
//! | `server.started` | info | |
//! | `shutdown.started` | info | |
//! | `shutdown.timed_out` | warn | `error_code`, `remaining_tasks` |
//! | `shutdown.finished` | info | `tasks_finished`, `sessions_closed` |
//! | `supervisor.sweep` | debug | the four sweep counts; only when a sweep changed something |
//! | `supervisor.clock_failed` | warn | `error_code` |
//! | `connection.opened` | debug | `connection_id`, `route` |
//! | `connection.closed` | debug | `connection_id`, `close_reason`, `timed_out` |
//! | `connection.refused` | debug | `error_code`, `limited_operation`, `timed_out` |
//! | `connection.origin_rejected` | debug | `mode`, `route`, `origin_rejection` |
//! | `connection.host_rejected` | debug | `mode`, `route`, `host_rejection`; local mode only |
//! | `connection.declined` | debug | `timed_out` |
//! | `connection.resynchronized` | debug | `connection_id`, `session_id`, `skipped`, `restored` |
//! | `connection.disconnect_unrecorded` | warn | `connection_id`, `error_code` |
//! | `frame.rejected` | debug | `connection_id`, `frame`, `error_code` |
//! | `frame.unknown_event` | debug | `connection_id`, `event_name_bytes`, `error_code` |
//! | `frame.encode_failed` | warn | `event_family`, `event_type` |
//! | `command.accepted` | debug | `connection_id`, `event_family`, `event_type`, `session_id`, `published` |
//! | `command.rejected` | debug | `connection_id`, `event_family`, `event_type`, `error_code`, `limited_operation` |
//! | `session.created` | info | `session_id` |
//! | `session.ended` | info | `session_id`, `end_reason` |
//! | `transition.undeliverable` | warn | `session_id`, `count`, `error_code` |
//! | `discovery.started` | info | |
//! | `discovery.stopped` | info | |
//! | `discovery.failed` | warn | |
//! | `discovery.discarded` | debug | |
//!
//! # Exclusions
//!
//! Diagnostics never record PINs, reconnect credentials, upload tokens, file
//! bytes, chat message bodies or fragments, display names, file names, MIME
//! types, peer addresses, `Origin` or `Host` header values, or any other
//! client-supplied text. Secret and
//! content fields that clients submit are omitted entirely rather than
//! replaced with a placeholder.
//!
//! Client-supplied identifiers are not recorded either, even after format
//! validation: a `request_id` or an addressed `session` is attacker-chosen
//! and could carry 128 bits of arbitrary data. An unknown event name is
//! recorded only as its byte length.
//!
//! # Session identifiers
//!
//! Only canonical session identifiers, which the server generated and which
//! name a session that existed, are recorded. A session identifier is not a
//! secret. Joining requires the PIN and the host's approval, reconnecting
//! requires the reconnect credential, and Core treats an addressed session as
//! untrusted, so knowing the identifier grants nothing. It already appears in
//! the `/api/sessions/<session>/events` request path. Core withholds it from
//! join requesters so that a client learns nothing before admission; that
//! concern does not apply to the operator who reads server diagnostics.

#[cfg(test)]
mod tests;

use crate::config::{DeploymentMode, ValidatedConfig};
use crate::supervisor::{ShutdownReport, SweepReport};
use crate::ws::host::HostRejection;
use crate::ws::origin::OriginRejection;
use skeleton_core::{
    CloseReason, ConnectionId, DomainError, ErrorCode, EventType, LimitError, ProtocolError, Realm,
    SessionId,
};

/// The `tracing` target of every shared-server diagnostic.
pub const TARGET: &str = "skeleton_server::diagnostics";

/// The route a WebSocket connection arrived on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Route {
    /// `/api/events`.
    Events,
    /// `/api/sessions/<session>/events`.
    SessionEvents,
    /// The file upload route.
    Upload,
    /// The file download route.
    Download,
}

impl Route {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Events => "events",
            Self::SessionEvents => "session_events",
            Self::Upload => "upload",
            Self::Download => "download",
        }
    }
}

/// Why a served connection ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ConnectionEnd {
    /// Graceful shutdown began.
    Shutdown,
    /// The client sent a message over the configured size limit.
    MessageTooLarge,
    /// The client closed the connection.
    PeerClosed,
    /// The transport failed.
    TransportFailed,
}

impl ConnectionEnd {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Shutdown => "shutdown",
            Self::MessageTooLarge => "message_too_large",
            Self::PeerClosed => "peer_closed",
            Self::TransportFailed => "transport_failed",
        }
    }
}

/// The kind of WebSocket frame a connection rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FrameKind {
    /// A text frame that failed to decode.
    Text,
    /// A binary frame, which the protocol does not use.
    Binary,
}

impl FrameKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Binary => "binary",
        }
    }
}

/// Returns the stable label of a session close reason, or `unspecified`.
const fn end_reason(reason: Option<CloseReason>) -> &'static str {
    match reason {
        Some(CloseReason::HostClosed) => "host_closed",
        Some(CloseReason::HostLeft) => "host_left",
        Some(CloseReason::Expired) => "expired",
        Some(CloseReason::Shutdown) => "shutdown",
        None => "unspecified",
    }
}

/// Returns the rate-limited operation class of `error`, if it is a rate
/// limit.
const fn limited_operation(error: &DomainError) -> Option<&'static str> {
    match error {
        DomainError::Limit(LimitError::RateLimited { operation, .. }) => Some(operation.as_str()),
        _ => None,
    }
}

/// The server state was built from a validated configuration.
pub(crate) fn server_configured(config: &ValidatedConfig) {
    let capabilities = config.capabilities();
    tracing::info!(
        target: TARGET,
        kind = "server.configured",
        realm = config.realm().as_str(),
        mode = config.mode().env_value(),
        file_transfer = capabilities.file_transfer,
        lan_discovery = capabilities.lan_discovery,
        public_session_creation = capabilities.public_session_creation,
        "server configured"
    );
}

/// The server is listening and its supervisor is running.
pub(crate) fn server_started(realm: Realm) {
    tracing::info!(
        target: TARGET,
        kind = "server.started",
        realm = realm.as_str(),
        "server started"
    );
}

/// Graceful shutdown began.
pub(crate) fn shutdown_started(realm: Realm) {
    tracing::info!(
        target: TARGET,
        kind = "shutdown.started",
        realm = realm.as_str(),
        "graceful shutdown started"
    );
}

/// Tracked tasks were still running when the shutdown timeout elapsed.
pub(crate) fn shutdown_timed_out(realm: Realm, remaining_tasks: usize) {
    tracing::warn!(
        target: TARGET,
        kind = "shutdown.timed_out",
        realm = realm.as_str(),
        error_code = ErrorCode::ShutdownTimeout.as_str(),
        remaining_tasks,
        "tasks were still running at the shutdown timeout"
    );
}

/// Graceful shutdown finished.
pub(crate) fn shutdown_finished(realm: Realm, report: &ShutdownReport) {
    tracing::info!(
        target: TARGET,
        kind = "shutdown.finished",
        realm = realm.as_str(),
        tasks_finished = report.tasks_finished,
        sessions_closed = report.sessions_closed,
        "graceful shutdown finished"
    );
}

/// One supervisor sweep finished. Records nothing for a sweep that changed
/// nothing, so an idle server stays quiet.
pub(crate) fn sweep_finished(realm: Realm, report: &SweepReport) {
    let changed = report.sessions_ended > 0
        || report.updates_published > 0
        || report.rate_limit_scopes_pruned > 0;
    if !changed {
        return;
    }
    tracing::debug!(
        target: TARGET,
        kind = "supervisor.sweep",
        realm = realm.as_str(),
        sessions_checked = report.sessions_checked,
        sessions_ended = report.sessions_ended,
        updates_published = report.updates_published,
        rate_limit_scopes_pruned = report.rate_limit_scopes_pruned,
        "sweep applied deadlines"
    );
}

/// A sweep skipped session expiry because the wall clock failed.
pub(crate) fn sweep_clock_failed(realm: Realm, code: ErrorCode) {
    tracing::warn!(
        target: TARGET,
        kind = "supervisor.clock_failed",
        realm = realm.as_str(),
        error_code = code.as_str(),
        "skipped session expiry because the clock failed"
    );
}

/// A WebSocket connection was admitted.
pub(crate) fn connection_opened(realm: Realm, connection: &ConnectionId, route: Route) {
    tracing::debug!(
        target: TARGET,
        kind = "connection.opened",
        realm = realm.as_str(),
        connection_id = connection.as_str(),
        route = route.as_str(),
        "connection opened"
    );
}

/// An admitted connection ended. `timed_out` reports whether closing it
/// exceeded the shutdown timeout.
pub(crate) fn connection_closed(
    realm: Realm,
    connection: &ConnectionId,
    end: ConnectionEnd,
    timed_out: bool,
) {
    tracing::debug!(
        target: TARGET,
        kind = "connection.closed",
        realm = realm.as_str(),
        connection_id = connection.as_str(),
        close_reason = end.as_str(),
        timed_out,
        "connection closed"
    );
}

/// A connection was refused at admission and closed.
pub(crate) fn connection_refused(realm: Realm, error: &DomainError, timed_out: bool) {
    tracing::debug!(
        target: TARGET,
        kind = "connection.refused",
        realm = realm.as_str(),
        error_code = error.code().as_str(),
        limited_operation = limited_operation(error),
        timed_out,
        "connection refused"
    );
}

/// A WebSocket upgrade was refused with `403 Forbidden` because of its
/// `Origin` header. Only the reason is recorded, never the header value.
pub(crate) fn origin_rejected(
    realm: Realm,
    mode: DeploymentMode,
    route: Route,
    rejection: OriginRejection,
) {
    tracing::debug!(
        target: TARGET,
        kind = "connection.origin_rejected",
        realm = realm.as_str(),
        mode = mode.env_value(),
        route = route.as_str(),
        origin_rejection = rejection.as_str(),
        "upgrade refused for its origin"
    );
}

/// A local-mode WebSocket upgrade was refused with `403 Forbidden` because
/// of its `Host` header. Only the reason is recorded, never the header
/// value.
pub(crate) fn host_rejected(
    realm: Realm,
    mode: DeploymentMode,
    route: Route,
    rejection: HostRejection,
) {
    tracing::debug!(
        target: TARGET,
        kind = "connection.host_rejected",
        realm = realm.as_str(),
        mode = mode.env_value(),
        route = route.as_str(),
        host_rejection = rejection.as_str(),
        "upgrade refused for its host"
    );
}

/// A connection that arrived after shutdown began was turned away.
pub(crate) fn connection_declined(realm: Realm, timed_out: bool) {
    tracing::debug!(
        target: TARGET,
        kind = "connection.declined",
        realm = realm.as_str(),
        timed_out,
        "connection declined during shutdown"
    );
}

/// A lagging connection was resynchronized. `restored` is `false` when the
/// session had ended or had detached the connection.
pub(crate) fn connection_resynchronized(
    realm: Realm,
    connection: &ConnectionId,
    session: &SessionId,
    skipped: u64,
    restored: bool,
) {
    tracing::debug!(
        target: TARGET,
        kind = "connection.resynchronized",
        realm = realm.as_str(),
        connection_id = connection.as_str(),
        session_id = session.as_str(),
        skipped,
        restored,
        "connection resynchronized"
    );
}

/// A closed transport could not be reported to its session.
pub(crate) fn disconnect_unrecorded(realm: Realm, connection: &ConnectionId, code: ErrorCode) {
    tracing::warn!(
        target: TARGET,
        kind = "connection.disconnect_unrecorded",
        realm = realm.as_str(),
        connection_id = connection.as_str(),
        error_code = code.as_str(),
        "could not record a disconnect"
    );
}

/// A frame was answered with an error before it became a command.
pub(crate) fn frame_rejected(
    realm: Realm,
    connection: &ConnectionId,
    frame: FrameKind,
    code: ErrorCode,
) {
    tracing::debug!(
        target: TARGET,
        kind = "frame.rejected",
        realm = realm.as_str(),
        connection_id = connection.as_str(),
        frame = frame.as_str(),
        error_code = code.as_str(),
        "frame rejected"
    );
}

/// A frame named an event outside the catalog. The name is client-chosen,
/// so only its length is recorded.
pub(crate) fn unknown_event(realm: Realm, connection: &ConnectionId, event_name_bytes: usize) {
    tracing::debug!(
        target: TARGET,
        kind = "frame.unknown_event",
        realm = realm.as_str(),
        connection_id = connection.as_str(),
        event_name_bytes,
        error_code = ErrorCode::FeatureUnavailable.as_str(),
        "unknown client event"
    );
}

/// A server envelope could not be encoded and was dropped.
pub(crate) fn encode_failed(realm: Realm, event_type: EventType) {
    tracing::warn!(
        target: TARGET,
        kind = "frame.encode_failed",
        realm = realm.as_str(),
        event_family = event_type.family().as_str(),
        event_type = event_type.as_str(),
        "dropped an event that could not be encoded"
    );
}

/// The authority accepted a command and published its result.
pub(crate) fn command_accepted(
    realm: Realm,
    connection: &ConnectionId,
    event_type: EventType,
    session: &SessionId,
    published: u64,
) {
    tracing::debug!(
        target: TARGET,
        kind = "command.accepted",
        realm = realm.as_str(),
        connection_id = connection.as_str(),
        event_family = event_type.family().as_str(),
        event_type = event_type.as_str(),
        session_id = session.as_str(),
        published,
        "command accepted"
    );
}

/// A decoded command was rejected and changed nothing.
pub(crate) fn command_rejected(
    realm: Realm,
    connection: &ConnectionId,
    event_type: EventType,
    error: &DomainError,
) {
    tracing::debug!(
        target: TARGET,
        kind = "command.rejected",
        realm = realm.as_str(),
        connection_id = connection.as_str(),
        event_family = event_type.family().as_str(),
        event_type = event_type.as_str(),
        error_code = error.code().as_str(),
        limited_operation = limited_operation(error),
        "command rejected"
    );
}

/// A session was created.
pub(crate) fn session_created(realm: Realm, session: &SessionId) {
    tracing::info!(
        target: TARGET,
        kind = "session.created",
        realm = realm.as_str(),
        session_id = session.as_str(),
        "session created"
    );
}

/// A session ended and its state was removed.
pub(crate) fn session_ended(realm: Realm, session: &SessionId, reason: Option<CloseReason>) {
    tracing::info!(
        target: TARGET,
        kind = "session.ended",
        realm = realm.as_str(),
        session_id = session.as_str(),
        end_reason = end_reason(reason),
        "session ended"
    );
}

/// A transition produced events that could not be framed. Records how many
/// and the first one's error code.
pub(crate) fn events_undeliverable(realm: Realm, session: &SessionId, errors: &[ProtocolError]) {
    let Some(first) = errors.first() else {
        return;
    };
    tracing::warn!(
        target: TARGET,
        kind = "transition.undeliverable",
        realm = realm.as_str(),
        session_id = session.as_str(),
        count = errors.len(),
        error_code = first.code().as_str(),
        "dropped events that could not be framed"
    );
}

/// A step of the mDNS LAN discovery adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DiscoveryStep {
    /// The user turned Nearby sessions on and the daemon started.
    Started,
    /// Nearby sessions was turned off and the daemon shut down.
    Stopped,
    /// The daemon, an advertisement, or the browse thread failed.
    Failed,
    /// A resolved service failed validation and was discarded.
    Discarded,
}

/// A temporary upload file could not be deleted; a sweep retries.
pub(crate) fn temporary_file_not_deleted(kind: std::io::ErrorKind) {
    // The path is omitted: only the error kind is recorded.
    tracing::warn!(target: TARGET, error_kind = ?kind, "transfer.cleanup_failed");
}

/// The mDNS LAN discovery adapter changed state or discarded input. Records
/// no addresses, names, labels, or daemon error text.
pub(crate) fn lan_discovery(step: DiscoveryStep) {
    let realm = Realm::LocalNetwork.as_str();
    match step {
        DiscoveryStep::Started => tracing::info!(
            target: TARGET,
            kind = "discovery.started",
            realm,
            "LAN discovery started"
        ),
        DiscoveryStep::Stopped => tracing::info!(
            target: TARGET,
            kind = "discovery.stopped",
            realm,
            "LAN discovery stopped"
        ),
        DiscoveryStep::Failed => tracing::warn!(
            target: TARGET,
            kind = "discovery.failed",
            realm,
            "LAN discovery failed"
        ),
        DiscoveryStep::Discarded => tracing::debug!(
            target: TARGET,
            kind = "discovery.discarded",
            realm,
            "discarded a LAN discovery advertisement"
        ),
    }
}
