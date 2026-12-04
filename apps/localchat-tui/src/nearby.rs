//! Nearby sessions: the TUI side of opt-in LAN discovery.
//!
//! [`Nearby`] wraps a `skeleton-server` [`LanDiscovery`] adapter. It exists
//! only when the embedded server's configuration enables LAN discovery for
//! local network sessions and the application supplies an adapter for the
//! current LAN; otherwise Nearby sessions stays unavailable. The adapter is
//! off until the user turns it on.
//!
//! While on, a session this device hosts is advertised with the host's
//! display name, and browse results are checked again with the
//! [`DiscoveryFilter`] for the current LAN: hosted web records and records
//! from outside the LAN are discarded. Selecting a result only fills in the
//! Join session form, so the PIN and host approval are still required.
//!
//! The binary supplies the mDNS adapter when `LOCALCHAT_DISCOVERY_ENABLED`
//! is `true` and a current-LAN interface exists; tests use the in-memory
//! adapter.

use skeleton_core::identity::{validate_display_name, DisplayName, NamePolicy};
use skeleton_core::{CapabilitySet, Clock, DiscoveryId, RandomSource};
use skeleton_server::discovery::{DiscoveryFilter, LocalSubnet, SanitizedLabel};
use skeleton_server::{
    require_lan_discovery, DiscoveryError, DiscoveryRecord, LanDiscovery, ValidatedConfig,
};
use skeleton_tui::{HostAddress, NearbySession};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;

/// How long one advertisement stays valid without a refresh.
pub const ADVERTISEMENT_LIFETIME: Duration = Duration::from_secs(15);

/// How often advertisements and the list are refreshed while on.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(5);

/// What the application supplies to offer Nearby sessions.
pub struct NearbySettings {
    /// The discovery adapter for the current LAN.
    pub adapter: Arc<dyn LanDiscovery>,
    /// This device's address on the current LAN.
    pub interface: IpAddr,
    /// The current LAN.
    pub subnet: LocalSubnet,
    /// The wall clock used to issue and check records.
    pub clock: Arc<dyn Clock + Send + Sync>,
}

/// The result of advertising a hosted session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Advertised {
    /// The session is advertised at this endpoint.
    At(SocketAddr),
    /// The server listens only on loopback, so nobody else could join and
    /// nothing was advertised.
    LoopbackOnly,
}

/// Why a hosted session could not be advertised.
#[derive(Debug, Error)]
pub enum NearbyError {
    /// The adapter refused the advertisement.
    #[error(transparent)]
    Discovery(#[from] DiscoveryError),
    /// No advertisement identifier could be generated.
    #[error("no advertisement identifier could be generated")]
    Random,
}

/// Nearby sessions for one LocalChat TUI process.
pub struct Nearby {
    adapter: Arc<dyn LanDiscovery>,
    filter: DiscoveryFilter,
    interface: IpAddr,
    clock: Arc<dyn Clock + Send + Sync>,
    advertised: Option<DiscoveryId>,
}

impl Nearby {
    /// Returns Nearby sessions when `server` enables LAN discovery for local
    /// network sessions and `settings` describes a usable LAN.
    #[must_use]
    pub fn new(settings: NearbySettings, server: &ValidatedConfig) -> Option<Self> {
        let capabilities: CapabilitySet = server.capabilities();
        require_lan_discovery(server.realm(), &capabilities).ok()?;
        if !settings.subnet.contains(settings.interface) {
            return None;
        }
        Some(Self {
            adapter: settings.adapter,
            filter: DiscoveryFilter::new(settings.subnet),
            interface: settings.interface,
            clock: settings.clock,
            advertised: None,
        })
    }

    /// Returns whether discovery is on.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.adapter.status().is_on()
    }

    /// Turns discovery on after the user asked for it.
    pub fn start(&self) -> Result<(), DiscoveryError> {
        self.adapter.start()
    }

    /// Turns discovery off and withdraws every advertisement.
    pub fn stop(&mut self) -> Result<(), DiscoveryError> {
        self.advertised = None;
        self.adapter.stop()
    }

    /// Advertises, or refreshes, the session hosted by the server bound to
    /// `bound`, labelled with the host's display name.
    pub fn advertise(
        &mut self,
        bound: SocketAddr,
        host_name: &DisplayName,
        random: &mut dyn RandomSource,
    ) -> Result<Advertised, NearbyError> {
        let Some(endpoint) = self.advertised_endpoint(bound) else {
            return Ok(Advertised::LoopbackOnly);
        };
        // A new identifier for each hosted session, so advertisements do not
        // identify the device across sessions.
        let discovery_id = match &self.advertised {
            Some(id) => id.clone(),
            None => DiscoveryId::generate(random).map_err(|_| NearbyError::Random)?,
        };
        let issued_at = self.clock.now().map_err(DiscoveryError::from)?;
        let record = DiscoveryRecord::local_network(
            discovery_id.clone(),
            endpoint,
            SanitizedLabel::from_display_name(host_name),
            issued_at,
            ADVERTISEMENT_LIFETIME,
        )
        .map_err(DiscoveryError::from)?;
        self.adapter.advertise(record)?;
        self.advertised = Some(discovery_id);
        Ok(Advertised::At(endpoint))
    }

    /// Withdraws the hosted session's advertisement and leaves discovery as
    /// it was. Does nothing when nothing is advertised.
    pub fn withdraw(&mut self) -> Result<(), DiscoveryError> {
        if self.advertised.take().is_none() {
            return Ok(());
        }
        // The adapter withdraws advertisements only when it stops.
        let was_on = self.is_on();
        self.adapter.stop()?;
        if was_on {
            self.adapter.start()?;
        }
        Ok(())
    }

    /// Lists the Nearby sessions on the current LAN, other than this
    /// device's own advertisement.
    pub fn browse(&self) -> Result<Vec<NearbySession>, DiscoveryError> {
        let now = self.clock.now()?;
        let records = self.adapter.browse()?;
        Ok(records
            .filter(|record| self.advertised.as_ref() != Some(&record.discovery_id))
            .filter_map(|record| nearby_session(&self.filter, &record, now))
            .collect())
    }

    /// Returns where others reach a server bound to `bound`, or `None` when
    /// only this device can.
    fn advertised_endpoint(&self, bound: SocketAddr) -> Option<SocketAddr> {
        let ip = if bound.ip().is_unspecified() {
            self.interface
        } else {
            bound.ip()
        };
        (!ip.is_loopback()).then(|| SocketAddr::new(ip, bound.port()))
    }
}

/// Converts one browse result into a list entry, or discards it when it is
/// not a short-lived local network record on the current LAN.
#[must_use]
pub fn nearby_session(
    filter: &DiscoveryFilter,
    record: &DiscoveryRecord,
    now: skeleton_core::Timestamp,
) -> Option<NearbySession> {
    filter.check(record, now).ok()?;
    let label = validate_display_name(record.session_label.as_str(), &NamePolicy::DEFAULT).ok()?;
    let host = HostAddress::parse(&record.endpoint.to_string()).ok()?;
    Some(NearbySession::new(label, host, record.realm))
}

#[cfg(test)]
mod tests {
    use super::{nearby_session, Advertised, Nearby, NearbySettings, ADVERTISEMENT_LIFETIME};
    use skeleton_core::identity::{validate_display_name, NamePolicy};
    use skeleton_core::{Clock, DiscoveryId, Realm, SystemClock};
    use skeleton_server::config::keys;
    use skeleton_server::discovery::{
        DiscoveryFilter, InMemoryLanDiscovery, InMemoryNetwork, LocalSubnet, SanitizedLabel,
    };
    use skeleton_server::{DiscoveryRecord, OsRandomSource, ValidatedConfig};
    use std::error::Error;
    use std::net::{IpAddr, SocketAddr};
    use std::sync::Arc;

    type TestResult = Result<(), Box<dyn Error>>;

    fn enabled() -> Result<ValidatedConfig, Box<dyn Error>> {
        Ok(ValidatedConfig::from_lookup(Realm::LocalNetwork, &|key| {
            (key == keys::DISCOVERY_ENABLED).then(|| "true".to_owned())
        })?)
    }

    fn subnet() -> Result<LocalSubnet, Box<dyn Error>> {
        Ok(LocalSubnet::new("192.168.1.0".parse()?, 24)?)
    }

    fn adapter(network: &InMemoryNetwork) -> Result<Arc<InMemoryLanDiscovery>, Box<dyn Error>> {
        Ok(Arc::new(InMemoryLanDiscovery::new(
            network.clone(),
            DiscoveryFilter::new(subnet()?),
            Arc::new(SystemClock),
        )))
    }

    fn settings(
        network: &InMemoryNetwork,
        interface: &str,
    ) -> Result<NearbySettings, Box<dyn Error>> {
        Ok(NearbySettings {
            adapter: adapter(network)?,
            interface: interface.parse()?,
            subnet: subnet()?,
            clock: Arc::new(SystemClock),
        })
    }

    fn record(endpoint: &str, realm: Realm) -> Result<DiscoveryRecord, Box<dyn Error>> {
        let mut record = DiscoveryRecord::local_network(
            DiscoveryId::generate(&mut OsRandomSource)?,
            endpoint.parse()?,
            SanitizedLabel::parse("calm-fox-07")?,
            SystemClock.now()?,
            ADVERTISEMENT_LIFETIME,
        )?;
        record.realm = realm;
        Ok(record)
    }

    #[test]
    fn nearby_sessions_needs_the_capability_and_a_lan_address() -> TestResult {
        let network = InMemoryNetwork::new();
        let disabled = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|_| None)?;
        assert!(Nearby::new(settings(&network, "192.168.1.5")?, &disabled).is_none());
        assert!(Nearby::new(settings(&network, "10.0.0.5")?, &enabled()?).is_none());
        let nearby = Nearby::new(settings(&network, "192.168.1.5")?, &enabled()?)
            .ok_or("Nearby sessions should be offered")?;
        assert!(!nearby.is_on(), "discovery starts off");
        assert!(nearby.browse().is_err(), "browsing needs activation");
        Ok(())
    }

    #[test]
    fn browse_results_keep_only_local_network_records_on_this_lan() -> TestResult {
        let filter = DiscoveryFilter::new(subnet()?);
        let now = SystemClock.now()?;
        let kept = nearby_session(
            &filter,
            &record("192.168.1.20:8787", Realm::LocalNetwork)?,
            now,
        )
        .ok_or("the LAN record should be kept")?;
        assert_eq!(kept.host().as_str(), "192.168.1.20:8787");
        assert_eq!(kept.label().as_str(), "calm-fox-07");
        assert_eq!(kept.realm(), Realm::LocalNetwork);
        let hosted = record("192.168.1.30:8787", Realm::HostedWeb)?;
        assert!(nearby_session(&filter, &hosted, now).is_none());
        let off_lan = record("10.0.0.20:8787", Realm::LocalNetwork)?;
        assert!(nearby_session(&filter, &off_lan, now).is_none());
        Ok(())
    }

    #[test]
    fn a_hosted_session_is_advertised_while_on_and_withdrawn() -> TestResult {
        let network = InMemoryNetwork::new();
        let config = enabled()?;
        let mut host = Nearby::new(settings(&network, "192.168.1.5")?, &config)
            .ok_or("Nearby sessions should be offered")?;
        let viewer = Nearby::new(settings(&network, "192.168.1.6")?, &config)
            .ok_or("Nearby sessions should be offered")?;
        let name = validate_display_name("brave-otter-42", &NamePolicy::DEFAULT)?;
        let mut random = OsRandomSource;

        let bound: SocketAddr = "0.0.0.0:8787".parse()?;
        assert!(host.advertise(bound, &name, &mut random).is_err(), "off");
        host.start()?;
        viewer.start()?;
        let loopback: SocketAddr = "127.0.0.1:8787".parse()?;
        assert_eq!(
            host.advertise(loopback, &name, &mut random)?,
            Advertised::LoopbackOnly
        );
        assert!(network.is_empty());

        let expected = SocketAddr::new("192.168.1.5".parse::<IpAddr>()?, 8787);
        assert_eq!(
            host.advertise(bound, &name, &mut random)?,
            Advertised::At(expected)
        );
        // A refresh replaces the same advertisement.
        host.advertise(bound, &name, &mut random)?;
        assert_eq!(network.len(), 1);
        assert!(host.browse()?.is_empty(), "the own session is not listed");
        let listed = viewer.browse()?;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].host().as_str(), "192.168.1.5:8787");
        assert_eq!(listed[0].label().as_str(), "brave-otter-42");

        host.withdraw()?;
        assert!(host.is_on(), "withdrawing keeps discovery on");
        assert!(viewer.browse()?.is_empty());
        host.stop()?;
        assert!(!host.is_on());
        Ok(())
    }
}
