//! WebSocket upgrade routes and connection adapters.
//!
//! # Routes
//!
//! Both routes are relative, so a browser builds its URL from
//! `window.location.origin`, replacing `http` with `ws` or `https` with
//! `wss`, and a terminal client from the server address it was given. No
//! route depends on the host name, port, or scheme.
//!
//! - [`EVENTS_PATH`] (`/api/events`) serves a connection that is not yet in a
//!   session. `session.create` and `session.join` must have a `null` session
//!   because the sender is not a participant yet, so they need a route
//!   without a session identifier. The same connection then carries the
//!   session it creates or is admitted to, and may send any client command.
//! - `/api/sessions/<session>/events`, from [`session_events_path`], serves a
//!   connection for one known session, typically to send
//!   `session.reconnect`. Every known command on it must address that
//!   session; anything else, including `session.create` and `session.join`,
//!   fails with `MALFORMED_MESSAGE` naming `session`. A malformed session
//!   identifier answers the upgrade with `404 Not Found`. A well-formed but
//!   unknown identifier is accepted at upgrade, so the route reveals nothing
//!   about which sessions exist.
//!
//! # Host and Origin checks
//!
//! Both routes check the `Host` and `Origin` headers before any other
//! upgrade work ([`policy`]). The rule follows the deployment mode, not the
//! product realm.
//!
//! - **Local mode** first requires exactly one well-formed `Host` header
//!   whose host is an IPv4 literal, a bracketed IPv6 literal, `localhost`,
//!   or a name in `LOCALCHAT_ALLOWED_HOSTS` ([`host`]). This applies with or
//!   without an `Origin` and stops DNS rebinding. It then applies the
//!   `Origin` rule ([`origin`]): no `Origin`, which is how terminal clients
//!   connect, or an `Origin` whose host and port match the `Host` header.
//! - **Hosted mode** accepts only an `Origin` equal to the Public_Origin
//!   derived from `LOCALCHAT_PUBLIC_URL`, and does not check `Host`.
//!
//! Any other upgrade, including one from the opaque origin `null`, is
//! answered with a plain `403 Forbidden` before the upgrade completes: no
//! WebSocket opens, no `system.error` is sent, no rate-limit or connection
//! budget is spent, and no task is tracked. The refusal is recorded as
//! `connection.host_rejected` or `connection.origin_rejected` with its
//! route, mode, and reason, never with the `Host` or `Origin` value.
//!
//! The HTTP layer below Rocket does not refuse a missing or repeated `Host`
//! header on HTTP/1.1, so those requests reach the route and get its `403`
//! as well.
//!
//! # Limits
//!
//! The WebSocket message and frame limits are set from
//! [`SecurityLimits::max_frame_bytes`](crate::SecurityLimits::max_frame_bytes)
//! before the upgrade completes, so an oversized message is refused before
//! any decoding. Each upgrade that passes the `Host` and `Origin` checks
//! spends one WebSocket-connection token from the peer's address scope.
//! Over budget, the connection is upgraded, sent one
//! uncorrelated `system.error` with `RATE_LIMITED` or `CAPACITY_EXCEEDED`,
//! and closed with close code 1013, so browser and terminal clients both
//! see the typed limit error.
//!
//! # Shutdown
//!
//! An upgrade that arrives after graceful shutdown has begun is not
//! admitted. It is upgraded, sent one uncorrelated `server.shutdown`, and
//! closed with close code 1001 ("going away").

mod client_ip;
pub(crate) mod connection;
pub(crate) mod host;
pub(crate) mod origin;
mod policy;
mod socket;

#[cfg(test)]
mod tests;

use connection::RouteScope;
use origin::HeaderValue;
use policy::{check_upgrade, UpgradePolicy, UpgradeRejection};

use crate::diagnostics::{self, Route};
use crate::state::ServiceState;
use rocket::http::Status;
use rocket::request::{FromRequest, Outcome, Request};
use rocket::State;
use rocket_ws::{Channel, WebSocket};
use skeleton_core::SessionId;
use std::convert::Infallible;
use std::net::IpAddr;
use std::num::NonZeroUsize;

/// The WebSocket route for a connection that is not yet in a session.
pub const EVENTS_PATH: &str = "/api/events";

/// The read buffer each connection allocates. It does not limit message
/// size.
const READ_BUFFER_BYTES: usize = 8 * 1024;

/// Returns the WebSocket route for a connection to `session_id`.
#[must_use]
pub fn session_events_path(session_id: &SessionId) -> String {
    format!("/api/sessions/{session_id}/events")
}

/// Returns the WebSocket settings for a server whose largest accepted
/// message is `max_message_bytes`.
///
/// Both the complete-message limit and the single-frame limit are
/// `max_message_bytes`, and the read buffer stays small so idle connections
/// are cheap.
#[must_use]
pub(crate) fn websocket_config(max_message_bytes: NonZeroUsize) -> rocket_ws::Config {
    rocket_ws::Config::default()
        .read_buffer_size(READ_BUFFER_BYTES)
        .max_message_size(Some(max_message_bytes.get()))
        .max_frame_size(Some(max_message_bytes.get()))
}

/// The client IP of a request used for requester-scoped rate limits.
///
/// This is the TCP peer address unless hosted mode sets
/// `LOCALCHAT_TRUSTED_PROXY_HOPS`; see [`client_ip`] for the selection rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PeerAddress(pub(crate) Option<IpAddr>);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for PeerAddress {
    type Error = Infallible;

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let socket = request.remote().map(|address| address.ip());
        let proxy_hops = request
            .rocket()
            .state::<ServiceState>()
            .map_or(0, |state| state.config().trusted_proxy_hops());
        // TEMP proxy-test only: remove before merging.
        eprintln!(
            "PROXY-TEST socket={socket:?} xff={:?}",
            request.headers().get(client_ip::FORWARDED_FOR).collect::<Vec<_>>()
        );
        let forwarded = request.headers().get(client_ip::FORWARDED_FOR);
        Outcome::Success(Self(client_ip::client_ip(socket, forwarded, proxy_hops)))
    }
}

/// The `Origin` and `Host` headers of an upgrade request, read raw so that
/// a missing or repeated header stays visible to the policy.
///
/// The guard never fails; [`allow_upgrade`] applies the policy, so the
/// route decides how a refusal is answered and recorded.
pub(crate) struct UpgradeHeaders<'r> {
    origin: HeaderValue<'r>,
    host: HeaderValue<'r>,
}

#[rocket::async_trait]
impl<'r> FromRequest<'r> for UpgradeHeaders<'r> {
    type Error = Infallible;

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let headers = request.headers();
        Outcome::Success(Self {
            origin: HeaderValue::of(headers, "Origin"),
            host: HeaderValue::of(headers, "Host"),
        })
    }
}

/// Applies the `Host` and `Origin` policy for the server's deployment mode,
/// and answers a refused upgrade with `403 Forbidden`.
fn allow_upgrade(
    service: &ServiceState,
    headers: &UpgradeHeaders<'_>,
    route: Route,
) -> Result<(), Status> {
    let config = service.config();
    let policy = UpgradePolicy {
        mode: config.mode(),
        public_origin: config.public_origin(),
        allowed_hosts: config.allowed_hosts(),
    };
    check_upgrade(policy, headers.origin, headers.host).map_err(|rejection| {
        let (realm, mode) = (config.realm(), config.mode());
        match rejection {
            UpgradeRejection::Host(reason) => {
                diagnostics::host_rejected(realm, mode, route, reason)
            }
            UpgradeRejection::Origin(reason) => {
                diagnostics::origin_rejected(realm, mode, route, reason);
            }
        }
        Status::Forbidden
    })
}

/// `GET /api/events`: a connection that is not yet in a session.
#[rocket::get("/api/events")]
pub(crate) fn events(
    ws: WebSocket,
    headers: UpgradeHeaders<'_>,
    peer: PeerAddress,
    state: &State<ServiceState>,
) -> Result<Channel<'static>, Status> {
    allow_upgrade(state.inner(), &headers, Route::Events)?;
    Ok(upgrade(ws, state.inner().clone(), RouteScope::Any, peer))
}

/// `GET /api/sessions/<session>/events`: a connection for one session.
///
/// The `Host` and `Origin` checks run before the session identifier is
/// parsed, so a refused upgrade learns nothing about the identifier's form.
#[rocket::get("/api/sessions/<session>/events")]
pub(crate) fn session_events(
    session: &str,
    ws: WebSocket,
    headers: UpgradeHeaders<'_>,
    peer: PeerAddress,
    state: &State<ServiceState>,
) -> Result<Channel<'static>, Status> {
    allow_upgrade(state.inner(), &headers, Route::SessionEvents)?;
    let session_id = SessionId::parse(session).map_err(|_| Status::NotFound)?;
    Ok(upgrade(
        ws,
        state.inner().clone(),
        RouteScope::Session(session_id),
        peer,
    ))
}

/// Applies the frame limits, admits the peer, and hands the upgraded socket
/// to a tracked connection task.
///
/// The connection counts as a tracked task from the moment the upgrade is
/// accepted, so graceful shutdown also waits for upgrades still in flight.
/// Once shutdown has begun, the peer is not admitted: it spends no budget,
/// receives `server.shutdown`, and is closed.
fn upgrade(
    ws: WebSocket,
    service: ServiceState,
    route: RouteScope,
    peer: PeerAddress,
) -> Channel<'static> {
    let config = websocket_config(service.config().limits().max_frame_bytes());
    let admission = (!service.is_shutting_down()).then(|| service.admit(peer.0));
    let tracked = service.tasks().token();
    ws.config(config).channel(move |stream| {
        Box::pin(async move {
            let _tracked = tracked;
            match admission {
                Some(Ok(admission)) => socket::serve(service, admission, route, stream).await,
                Some(Err(error)) => socket::refuse(&service, &error, stream).await,
                None => socket::decline(&service, stream).await,
            }
            Ok(())
        })
    })
}
