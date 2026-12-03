//! The LocalChat Web Rocket application.
//!
//! [`build`] composes the shared `skeleton-server` application for
//! [`Realm::HostedWeb`](skeleton_core::Realm::HostedWeb) and mounts the
//! browser client on it. The shared server supplies `/healthz`, the
//! WebSocket routes, the session registry, and graceful shutdown; this
//! module adds only the page and its static files (see [`crate::assets`]).
//!
//! No LAN discovery route is mounted. The configuration refuses to enable
//! discovery for hosted web sessions, and a discovery request sent over the
//! WebSocket is an event this server does not support, so the shared
//! server answers it with `FEATURE_UNAVAILABLE`.

use crate::assets::{content_security_policy, icon, names_module, StaticFile, APP_MODULE};
use crate::branding::{shell_options, REALM, STYLING};
use rocket::{Build, Rocket, State};
use skeleton_server::{build_server, ServerOptions, ValidatedConfig};
use skeleton_web::{render_shell, shell_module, EndpointError, ShellError};
use std::sync::Arc;
use thiserror::Error;

/// Why the application could not be built.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum BuildError {
    /// The configuration is for local network sessions.
    #[error("LocalChat Web serves hosted web sessions only")]
    WrongRealm,
    /// A WebSocket route is not a valid browser endpoint.
    #[error("invalid browser endpoint: {0}")]
    Endpoint(#[from] EndpointError),
    /// The shell could not be rendered.
    #[error("invalid browser shell: {0}")]
    Shell(#[from] ShellError),
}

/// Files rendered once at startup.
struct Rendered {
    page: Arc<[u8]>,
    policy: Arc<str>,
    names: Arc<[u8]>,
}

/// Builds LocalChat Web for `config`.
pub fn build(config: ValidatedConfig) -> Result<Rocket<Build>, BuildError> {
    build_with(ServerOptions::new(config))
}

/// Builds LocalChat Web from prepared server options, so tests can inject
/// deterministic clocks and random sources.
pub fn build_with(options: ServerOptions) -> Result<Rocket<Build>, BuildError> {
    if options.config().realm() != REALM {
        return Err(BuildError::WrongRealm);
    }
    let page = render_shell(&shell_options(options.config())?)?;
    let rendered = Rendered {
        page: Arc::from(page.into_bytes()),
        policy: Arc::from(content_security_policy(STYLING)),
        names: Arc::from(names_module().into_bytes()),
    };
    Ok(build_server(options).manage(rendered).mount(
        "/",
        rocket::routes![index, stylesheet, shell, app_module, names, icon_file],
    ))
}

/// `GET /`: the browser shell.
#[rocket::get("/")]
fn index(rendered: &State<Rendered>) -> StaticFile {
    StaticFile::page(Arc::clone(&rendered.page), Arc::clone(&rendered.policy))
}

/// `GET /style.css`: the application stylesheet.
#[rocket::get("/style.css")]
fn stylesheet() -> StaticFile {
    StaticFile::stylesheet()
}

/// `GET /assets/shell/<name>`: one shared shell module.
#[rocket::get("/assets/shell/<name>")]
fn shell(name: &str) -> Option<StaticFile> {
    shell_module(name).map(|module| StaticFile::module(module.body()))
}

/// `GET /assets/app/app.js`: the entry module.
#[rocket::get("/assets/app/app.js")]
fn app_module() -> StaticFile {
    StaticFile::module(APP_MODULE)
}

/// `GET /assets/app/names.js`: Core's curated word lists.
#[rocket::get("/assets/app/names.js")]
fn names(rendered: &State<Rendered>) -> StaticFile {
    StaticFile::built_module(Arc::clone(&rendered.names))
}

/// `GET /<file>`: one of the existing icons.
#[rocket::get("/<file>")]
fn icon_file(file: &str) -> Option<StaticFile> {
    icon(file).map(StaticFile::icon)
}
