//! Reusable server components for LocalChat applications.

pub mod clock;
pub mod config;
pub mod diagnostics;
pub mod discovery;
pub mod random;
pub mod registry;
mod server;
mod state;
mod supervisor;
mod transfer;
mod ws;

#[cfg(test)]
mod tests;

pub use clock::{MonotonicClock, SystemMonotonicClock};
pub use config::{
    AllowedHostNames, DeploymentMode, PathConfig, PublicUrl, SecurityLimits, ValidatedConfig,
    WebOrigin,
};
pub use discovery::{
    lan_discovery_for, require_lan_discovery, DiscoveryError, DiscoveryRecord, DiscoveryStatus,
    LanDiscovery, NoopLanDiscovery,
};
pub use random::OsRandomSource;
pub use registry::{
    CommandStore, Committed, ConnectionUpdate, Effects, RegistryError, RegistryOptions, Resync,
    SessionRegistry, SessionSubscription, SubscriptionError, DEFAULT_BROADCAST_CAPACITY,
    MAX_BROADCAST_CAPACITY,
};
pub use server::{build_server, HEALTH_PATH};
pub use state::{ServerOptions, ServiceState};
pub use supervisor::{ShutdownReport, Supervisor, SweepReport, SWEEP_INTERVAL};
pub use ws::{session_events_path, EVENTS_PATH};
