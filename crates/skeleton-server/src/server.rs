//! The Rocket application builder.
//!
//! [`build_server`] turns validated [`ServerOptions`] into a Rocket
//! application with the shared routes mounted at `/`:
//!
//! | Route | Purpose |
//! | --- | --- |
//! | `GET /healthz` ([`HEALTH_PATH`]) | Readiness and liveness, without session details |
//! | `GET /api/events` ([`EVENTS_PATH`](crate::EVENTS_PATH)) | WebSocket for a connection not yet in a session |
//! | `GET /api/sessions/<session>/events` ([`session_events_path`](crate::session_events_path)) | WebSocket for one known session |
//!
//! The optional upload and download routes are described in the transfer
//! module; they answer `404` while file transfer is disabled.
//!
//! Applications mount their own static and bootstrap routes on the returned
//! value. They cannot replace the managed [`ServiceState`] or the Core
//! authority inside it.
//!
//! Rocket listens on the configured address and port. Rocket.toml and
//! `ROCKET_` environment variables are not read, so the LocalChat
//! configuration is the only source of listener settings. Rocket's client IP
//! header is disabled because any client could set it.

use crate::config::ValidatedConfig;
use crate::diagnostics;
use crate::state::{ServerOptions, ServiceState};
use crate::supervisor::Supervisor;
use crate::transfer;
use crate::ws;
use rocket::fairing::AdHoc;
use rocket::http::Status;
use rocket::{Build, Rocket, State};

/// The health-check route.
pub const HEALTH_PATH: &str = "/healthz";

/// Builds the shared Rocket application for `options`.
///
/// The application manages one [`ServiceState`] for the configured realm
/// and mounts [`HEALTH_PATH`], [`EVENTS_PATH`](crate::EVENTS_PATH), and the
/// [`session_events_path`](crate::session_events_path) route. Two fairings
/// run the [`Supervisor`]:
///
/// - On liftoff, its sweep loop starts as a tracked task and applies
///   session, reconnect, join-request, game, and rate-limit deadlines.
/// - When Rocket begins graceful shutdown, [`Supervisor::shut_down`] stops
///   admission, lets every WebSocket connection send `server.shutdown`
///   before it closes, waits at most the shutdown timeout for tracked
///   tasks, and removes every remaining session. Rocket's own grace period
///   runs alongside and has the same length.
#[must_use]
pub fn build_server(options: ServerOptions) -> Rocket<Build> {
    let state = ServiceState::new(options);
    rocket::custom(rocket_config(state.config()))
        .manage(state)
        .mount(
            "/",
            rocket::routes![
                healthz,
                ws::events,
                ws::session_events,
                transfer::upload::upload,
                transfer::download::download
            ],
        )
        .attach(AdHoc::on_liftoff("LocalChat supervisor", |rocket| {
            Box::pin(async move {
                if let Some(state) = rocket.state::<ServiceState>() {
                    Supervisor::new(state.clone()).spawn();
                    diagnostics::server_started(state.realm());
                }
            })
        }))
        .attach(AdHoc::on_shutdown(
            "LocalChat graceful shutdown",
            |rocket| {
                Box::pin(async move {
                    if let Some(state) = rocket.state::<ServiceState>() {
                        Supervisor::new(state.clone()).shut_down().await;
                    }
                })
            },
        ))
}

/// Returns Rocket's settings for `config`.
///
/// Rocket's shutdown grace period is the configured shutdown timeout, so
/// connections have that long to deliver `server.shutdown` before Rocket
/// cancels their I/O.
pub(crate) fn rocket_config(config: &ValidatedConfig) -> rocket::Config {
    let grace = u32::try_from(config.limits().shutdown_timeout().as_secs()).unwrap_or(u32::MAX);
    rocket::Config {
        address: config.bind().ip(),
        port: config.bind().port(),
        ip_header: None,
        shutdown: rocket::config::Shutdown {
            grace,
            ..rocket::config::Shutdown::default()
        },
        ..rocket::Config::default()
    }
}

/// `GET /healthz`: `200 ok` while serving, `503 shutting down` once graceful
/// shutdown has begun. Never includes session details.
#[rocket::get("/healthz")]
fn healthz(state: &State<ServiceState>) -> (Status, &'static str) {
    if state.is_shutting_down() {
        (Status::ServiceUnavailable, "shutting down")
    } else {
        (Status::Ok, "ok")
    }
}
