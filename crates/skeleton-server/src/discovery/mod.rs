//! The optional LAN discovery abstraction for Nearby sessions.
//!
//! Discovery is available only to local network sessions served by
//! LocalChat TUI. It is off until the user explicitly starts it, and every
//! adapter starts in [`DiscoveryStatus::Off`]. Hosted web sessions never get
//! discovery: [`require_lan_discovery`] answers them with a typed
//! `FEATURE_UNAVAILABLE` error, and [`lan_discovery_for`] gives them the
//! [`NoopLanDiscovery`] adapter, which refuses every request the same way.
//!
//! [`NoopLanDiscovery`] is the default and [`InMemoryLanDiscovery`]
//! simulates a network for tests. [`MdnsLanDiscovery`] is the concrete
//! mDNS / DNS-SD adapter that only LocalChat TUI constructs; it advertises
//! and browses on one current-LAN IPv4 interface chosen by
//! [`select_lan_interface`].
//!
//! Records carry no PIN, participant list, messages, or hosted endpoint.
//! Every browse result passes [`DiscoveryFilter`]: only unexpired, short-lived
//! local network records on the current local subnet that require host
//! approval are returned.

mod mdns;
mod memory;
mod noop;
mod record;

#[cfg(test)]
mod tests;

pub use mdns::{
    current_lan_interface, select_lan_interface, service_info, translate, LanInterface,
    MdnsLanDiscovery, TranslateError, MAX_ADVERTISEMENTS, MAX_TXT_KEY_BYTES, MAX_TXT_PROPERTIES,
    MAX_TXT_VALUE_BYTES, SERVICE_TYPE,
};
pub use memory::{InMemoryLanDiscovery, InMemoryNetwork, MAX_NETWORK_RECORDS};
pub use noop::NoopLanDiscovery;
pub use record::{
    DiscoveryFilter, DiscoveryRecord, LocalSubnet, RecordRejection, SanitizedLabel, SubnetError,
    MAX_BROWSE_RESULTS, MAX_RECORD_LIFETIME, MIN_IPV4_PREFIX, MIN_IPV6_PREFIX,
};

use skeleton_core::{
    Capability, CapabilitySet, ClockError, DiscoveryId, FeatureUnavailable, Realm, Timestamp,
};
use std::sync::Arc;
use thiserror::Error;

/// A LAN discovery adapter.
///
/// Implementations must not advertise or listen before [`start`] and must
/// stop both on [`stop`]. Browse results must already be filtered with
/// [`DiscoveryFilter`].
///
/// [`start`]: LanDiscovery::start
/// [`stop`]: LanDiscovery::stop
pub trait LanDiscovery: Send + Sync {
    /// Turns discovery on after explicit user activation.
    fn start(&self) -> Result<(), DiscoveryError>;

    /// Turns discovery off and withdraws this adapter's advertisements.
    /// Stopping an adapter that is off succeeds.
    fn stop(&self) -> Result<(), DiscoveryError>;

    /// Returns whether discovery is on.
    fn status(&self) -> DiscoveryStatus;

    /// Advertises one local network session while discovery is on.
    fn advertise(&self, record: DiscoveryRecord) -> Result<Advertisement, DiscoveryError>;

    /// Lists the admitted Nearby sessions while discovery is on.
    fn browse(&self) -> Result<DiscoveryStream, DiscoveryError>;
}

/// Whether an adapter is advertising or listing.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum DiscoveryStatus {
    /// Discovery is off. Every adapter starts here.
    #[default]
    Off,
    /// The user turned discovery on.
    On,
}

impl DiscoveryStatus {
    /// Returns whether discovery is on.
    #[must_use]
    pub const fn is_on(self) -> bool {
        matches!(self, Self::On)
    }
}

/// An accepted advertisement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Advertisement {
    /// The advertised record's identifier.
    pub discovery_id: DiscoveryId,
    /// When the advertisement expires unless it is refreshed.
    pub expires_at: Timestamp,
}

/// The admitted records from one browse.
#[derive(Debug)]
pub struct DiscoveryStream {
    records: std::vec::IntoIter<DiscoveryRecord>,
}

impl DiscoveryStream {
    pub(crate) fn new(records: Vec<DiscoveryRecord>) -> Self {
        Self {
            records: records.into_iter(),
        }
    }

    /// Returns the number of records not yet read.
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Returns whether every record has been read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.len() == 0
    }
}

impl Iterator for DiscoveryStream {
    type Item = DiscoveryRecord;

    fn next(&mut self) -> Option<Self::Item> {
        self.records.next()
    }
}

/// A discovery failure.
#[derive(Debug, Error)]
pub enum DiscoveryError {
    /// Discovery is unsupported here, disabled, or requested for a hosted
    /// web session. Converts to `FEATURE_UNAVAILABLE`.
    #[error(transparent)]
    Unavailable(#[from] FeatureUnavailable),
    /// Discovery is off; the user has not started it.
    #[error("LAN discovery is off")]
    Off,
    /// An advertised record failed the filter for the current LAN.
    #[error(transparent)]
    Rejected(#[from] RecordRejection),
    /// The adapter cannot hold another advertisement.
    #[error("discovery advertisement capacity reached")]
    Full,
    /// The wall clock failed.
    #[error("discovery clock failed")]
    Clock(#[source] ClockError),
}

impl From<ClockError> for DiscoveryError {
    fn from(error: ClockError) -> Self {
        Self::Clock(error)
    }
}

const UNAVAILABLE: FeatureUnavailable = FeatureUnavailable {
    capability: Capability::LanDiscovery,
};

/// Fails with `FEATURE_UNAVAILABLE` unless `realm` is a local network
/// session realm and the server enabled LAN discovery.
///
/// Hosted web sessions always fail, whatever the capability set says.
pub const fn require_lan_discovery(
    realm: Realm,
    capabilities: &CapabilitySet,
) -> Result<(), FeatureUnavailable> {
    match realm {
        Realm::LocalNetwork => capabilities.require_lan_discovery(),
        Realm::HostedWeb => Err(UNAVAILABLE),
    }
}

/// Returns `adapter` when [`require_lan_discovery`] passes and the
/// [`NoopLanDiscovery`] adapter otherwise.
#[must_use]
pub fn lan_discovery_for(
    realm: Realm,
    capabilities: &CapabilitySet,
    adapter: Arc<dyn LanDiscovery>,
) -> Arc<dyn LanDiscovery> {
    match require_lan_discovery(realm, capabilities) {
        Ok(()) => adapter,
        Err(_) => Arc::new(NoopLanDiscovery),
    }
}
