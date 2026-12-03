//! The embedded server that hosts a local network session.
//!
//! Create session starts one `skeleton-server` instance for
//! [`Realm::LocalNetwork`](skeleton_core::Realm::LocalNetwork) inside this
//! process, and the TUI then joins it as the host over a WebSocket like any
//! other participant. The server keeps every session in memory; stopping it
//! runs the shared graceful shutdown, which sends `server.shutdown` to each
//! remaining connection and removes all session state.
//!
//! Three Rocket settings change for the embedded server, because the
//! terminal belongs to the interface:
//!
//! - Rocket's own console log is off. It would draw over the interface, and
//!   the shared server already records redacted `tracing` diagnostics.
//! - Rocket does not handle Ctrl+C or termination signals. The interface
//!   reads Ctrl+C as a key and stops the server itself.
//! - The listener address comes from the validated LocalChat configuration,
//!   as before; tests may pass port 0 to get a free port.

use crate::endpoint::Endpoint;
use rocket::fairing::AdHoc;
use rocket::figment::Figment;
use skeleton_server::{build_server, ServerOptions, ValidatedConfig};
use skeleton_tui::StatusMessage;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use thiserror::Error;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// How long the server may take to start listening.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// Extra time allowed beyond the configured shutdown timeout before the
/// server task is stopped.
const STOP_MARGIN: Duration = Duration::from_secs(2);

/// Why the embedded server could not start.
#[derive(Clone, Debug, Eq, Error, Hash, PartialEq)]
pub enum HostError {
    /// Another program already listens on the port.
    #[error("Port {port} is already in use. Close the other program or start LocalChat TUI with --port.")]
    PortInUse {
        /// The configured port.
        port: u16,
    },
    /// The configured listener address does not belong to this device.
    #[error("This device has no network address {address}. Check --bind.")]
    AddressUnavailable {
        /// The configured address.
        address: IpAddr,
    },
    /// The operating system refused the listener.
    #[error("This device does not allow LocalChat TUI to listen on {address}.")]
    PermissionDenied {
        /// The configured address and port.
        address: SocketAddr,
    },
    /// The server did not start listening in time.
    #[error("The local server did not start in time.")]
    TimedOut,
    /// Any other startup failure.
    #[error("The local server could not start: {0}")]
    Failed(String),
}

impl HostError {
    fn from_rocket(error: &rocket::Error, listen: SocketAddr) -> Self {
        // Reading the kind marks the error as handled, so Rocket does not
        // panic when it is dropped.
        match error.kind() {
            rocket::error::ErrorKind::Bind(source) => match source.kind() {
                io::ErrorKind::AddrInUse => Self::PortInUse {
                    port: listen.port(),
                },
                io::ErrorKind::AddrNotAvailable => Self::AddressUnavailable {
                    address: listen.ip(),
                },
                io::ErrorKind::PermissionDenied => Self::PermissionDenied { address: listen },
                _ => Self::Failed(source.to_string()),
            },
            kind => Self::Failed(kind.to_string()),
        }
    }
}

/// A running embedded server.
pub struct EmbeddedServer {
    bound: SocketAddr,
    shutdown: rocket::Shutdown,
    task: JoinHandle<Result<(), HostError>>,
    stop_timeout: Duration,
}

impl EmbeddedServer {
    /// Starts a server with `config` listening on `listen`, and returns once
    /// it accepts connections.
    pub async fn start(config: ValidatedConfig, listen: SocketAddr) -> Result<Self, HostError> {
        let stop_timeout = config.limits().shutdown_timeout() + STOP_MARGIN;
        let (ready, listening) = oneshot::channel();
        let ready = Mutex::new(Some(ready));
        let rocket = build_server(ServerOptions::new(config));
        let figment = embedded_settings(rocket.figment().clone(), listen);
        let rocket = rocket.configure(figment).attach(AdHoc::on_liftoff(
            "LocalChat TUI listener",
            move |rocket| {
                let config = rocket.config();
                let bound = SocketAddr::new(config.address, config.port);
                let sender = ready.lock().unwrap_or_else(PoisonError::into_inner).take();
                if let Some(sender) = sender {
                    let _ = sender.send(bound);
                }
                Box::pin(async {})
            },
        ));
        let rocket = rocket
            .ignite()
            .await
            .map_err(|error| HostError::from_rocket(&error, listen))?;
        let shutdown = rocket.shutdown();
        let task = tokio::spawn(async move {
            rocket
                .launch()
                .await
                .map(drop)
                .map_err(|error| HostError::from_rocket(&error, listen))
        });
        match tokio::time::timeout(START_TIMEOUT, listening).await {
            Ok(Ok(bound)) => Ok(Self {
                bound,
                shutdown,
                task,
                stop_timeout,
            }),
            // The listener never started, so the launch has ended with the
            // reason.
            Ok(Err(_)) => Err(match task.await {
                Ok(Err(error)) => error,
                Ok(Ok(())) | Err(_) => HostError::Failed("the server stopped".to_owned()),
            }),
            Err(_) => {
                shutdown.notify();
                task.abort();
                Err(HostError::TimedOut)
            }
        }
    }

    /// Returns the address the server listens on.
    #[must_use]
    pub const fn bound(&self) -> SocketAddr {
        self.bound
    }

    /// Returns the endpoint this device's own client connects to.
    #[must_use]
    pub fn client_endpoint(&self) -> Endpoint {
        Endpoint::for_bound(self.bound)
    }

    /// Runs graceful shutdown and waits for it, stopping the server task if
    /// it takes longer than the configured shutdown timeout.
    pub async fn stop(self) {
        let Self {
            shutdown,
            mut task,
            stop_timeout,
            ..
        } = self;
        shutdown.notify();
        if tokio::time::timeout(stop_timeout, &mut task).await.is_err() {
            task.abort();
        }
    }
}

/// Adjusts Rocket's settings for a server embedded in the terminal
/// interface. See the module documentation.
fn embedded_settings(figment: Figment, listen: SocketAddr) -> Figment {
    let figment = figment
        .merge(("address", listen.ip()))
        .merge(("port", listen.port()))
        .merge(("log_level", "off"))
        .merge(("shutdown.ctrlc", false));
    #[cfg(unix)]
    let figment = figment.merge(("shutdown.signals", Vec::<String>::new()));
    figment
}

/// Returns the status shown to the host once the session exists: how others
/// reach it, or that only this device can.
#[must_use]
pub fn hosting_notice(bound: SocketAddr) -> StatusMessage {
    let ip = bound.ip();
    if ip.is_loopback() {
        StatusMessage::warning(format!(
            "Local network session created on {bound}. Only this device can join. To let others join, start LocalChat TUI with --bind 0.0.0.0."
        ))
    } else if ip.is_unspecified() {
        StatusMessage::success(format!(
            "Local network session created. Others join with this device's network address, port {}, and the PIN.",
            bound.port()
        ))
    } else {
        StatusMessage::success(format!(
            "Local network session created. Others join at {bound} with the PIN."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{hosting_notice, EmbeddedServer, HostError};
    use skeleton_core::Realm;
    use skeleton_server::ValidatedConfig;
    use skeleton_tui::StatusLevel;
    use std::error::Error;
    use std::net::{SocketAddr, TcpListener};

    type TestResult = Result<(), Box<dyn Error>>;

    fn config() -> Result<ValidatedConfig, Box<dyn Error>> {
        Ok(ValidatedConfig::from_lookup(Realm::LocalNetwork, &|_| {
            None
        })?)
    }

    #[test]
    fn the_notice_says_who_can_reach_the_session() -> TestResult {
        let loopback = hosting_notice("127.0.0.1:8787".parse::<SocketAddr>()?);
        assert_eq!(loopback.level(), StatusLevel::Warning);
        assert!(loopback.text().contains("Only this device can join"));
        assert!(loopback.text().contains("--bind 0.0.0.0"));

        let every = hosting_notice("0.0.0.0:8787".parse::<SocketAddr>()?);
        assert_eq!(every.level(), StatusLevel::Success);
        assert!(every.text().contains("port 8787"));

        let lan = hosting_notice("192.168.1.20:9000".parse::<SocketAddr>()?);
        assert!(lan.text().contains("192.168.1.20:9000"));
        for notice in [&loopback, &every, &lan] {
            assert!(notice.text().starts_with("Local network session created"));
        }
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_server_starts_on_a_free_port_and_stops() -> TestResult {
        let server = EmbeddedServer::start(config()?, "127.0.0.1:0".parse()?).await?;
        let bound = server.bound();
        assert!(bound.ip().is_loopback());
        assert_ne!(bound.port(), 0);
        assert_eq!(server.client_endpoint().to_string(), bound.to_string());
        // The port accepts connections while the server runs.
        assert!(tokio::net::TcpStream::connect(bound).await.is_ok());
        server.stop().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_port_in_use_is_reported() -> TestResult {
        let taken = TcpListener::bind("127.0.0.1:0")?;
        let address = taken.local_addr()?;
        let result = EmbeddedServer::start(config()?, address).await;
        assert_eq!(
            result.err(),
            Some(HostError::PortInUse {
                port: address.port()
            })
        );
        Ok(())
    }
}
