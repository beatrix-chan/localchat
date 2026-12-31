//! LocalChat TUI: temporary terminal chat for local network sessions.
//!
//! The binary composes `skeleton-core`, `skeleton-server`, and
//! `skeleton-tui` for [`Realm::LocalNetwork`](skeleton_core::Realm) only.
//! Configuration is validated, and the display name is chosen, before the
//! terminal switches to the interface, so startup errors print normally.

mod app;
mod branding;
mod cli;
mod endpoint;
mod host;
mod http;
mod link;
mod nearby;
mod net;
mod save;
mod storage;
mod terminal;

use crate::app::AppSettings;
use crate::cli::{Cli, ConfigError};
use crate::nearby::NearbySettings;
use crate::storage::NameStore;
use clap::Parser;
use skeleton_core::identity::{initial_display_name, NameError};
use skeleton_core::{Clock, SystemClock};
use skeleton_server::discovery::{current_lan_interface, MdnsLanDiscovery};
use skeleton_server::{require_lan_discovery, OsRandomSource, ValidatedConfig};
use std::io;
use std::net::IpAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;

/// How long background tasks get to finish after the interface exits.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(1);

/// A failure that stops LocalChat TUI.
#[derive(Debug, Error)]
enum StartupError {
    /// The server configuration is invalid.
    #[error("{0}")]
    Config(#[from] ConfigError),
    /// No display name could be offered.
    #[error("could not choose a display name: {0}")]
    Name(#[from] NameError),
    /// The async runtime could not start.
    #[error("could not start: {0}")]
    Runtime(#[source] io::Error),
    /// The terminal could not be used.
    #[error("terminal error: {0}")]
    Terminal(#[source] io::Error),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match start(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("localchat-tui: {error}");
            ExitCode::FAILURE
        }
    }
}

fn start(cli: &Cli) -> Result<(), StartupError> {
    let server = cli::load_config(&cli.config_overrides(), &|key| std::env::var_os(key))?;
    let names = NameStore::from_env();
    let preserved = names.as_ref().and_then(NameStore::load);
    let policy = server.limits().command_policies().names;
    let initial = initial_display_name(preserved.as_deref(), &policy, &mut OsRandomSource)?;
    let settings = AppSettings {
        listen: server.bind(),
        tui: app::tui_config(&server, cli.utc_offset),
        nearby: nearby_settings(&server),
        server,
        initial,
        names,
        intent: cli.intent(),
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(StartupError::Runtime)?;
    let result = runtime.block_on(app::run(settings));
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
    result.map_err(StartupError::Terminal)
}

/// Returns the mDNS adapter for Nearby sessions when the configuration
/// enables LAN discovery and this device has a current-LAN interface.
/// Building the adapter opens no socket; it stays off until the user turns
/// Nearby sessions on.
fn nearby_settings(server: &ValidatedConfig) -> Option<NearbySettings> {
    require_lan_discovery(server.realm(), &server.capabilities()).ok()?;
    let lan = current_lan_interface()?;
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(SystemClock);
    Some(NearbySettings {
        adapter: Arc::new(MdnsLanDiscovery::new(lan, Arc::clone(&clock))),
        interface: IpAddr::V4(lan.address),
        subnet: lan.subnet,
        clock,
    })
}
