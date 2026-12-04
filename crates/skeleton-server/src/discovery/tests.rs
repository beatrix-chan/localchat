use super::{
    lan_discovery_for, require_lan_discovery, DiscoveryError, DiscoveryFilter, DiscoveryRecord,
    DiscoveryStatus, InMemoryLanDiscovery, InMemoryNetwork, LanDiscovery, LocalSubnet,
    NoopLanDiscovery, RecordRejection, SanitizedLabel, SubnetError, MAX_RECORD_LIFETIME,
};
use skeleton_core::protocol::ErrorCode;
use skeleton_core::{
    Capability, CapabilitySet, Clock, ClockError, DiscoveryId, DomainError, FeatureUnavailable,
    Realm, Timestamp,
};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const START: Timestamp = Timestamp::from_unix_millis(1_000_000);
const LIFETIME: Duration = Duration::from_secs(10);

struct WallClock(Mutex<Timestamp>);

impl WallClock {
    fn advance(&self, by: Duration) {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *now = now.checked_add(by).unwrap_or(*now);
    }
}

impl Clock for WallClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        Ok(*self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn id(n: u8) -> Result<DiscoveryId, skeleton_core::IdentifierError> {
    DiscoveryId::parse(format!("dis_{n:032x}"))
}

fn lan() -> Result<LocalSubnet, SubnetError> {
    LocalSubnet::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)), 24)
}

fn endpoint(a: u8, b: u8, c: u8, d: u8) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(a, b, c, d)), 8787)
}

fn record(n: u8, endpoint: SocketAddr) -> Result<DiscoveryRecord, Box<dyn std::error::Error>> {
    Ok(DiscoveryRecord::local_network(
        id(n)?,
        endpoint,
        SanitizedLabel::parse("brave-otter-42")?,
        START,
        LIFETIME,
    )?)
}

fn adapter(
    network: &InMemoryNetwork,
) -> Result<(InMemoryLanDiscovery, Arc<WallClock>), SubnetError> {
    let clock = Arc::new(WallClock(Mutex::new(START)));
    let adapter =
        InMemoryLanDiscovery::new(network.clone(), DiscoveryFilter::new(lan()?), clock.clone());
    Ok((adapter, clock))
}

#[test]
fn subnet_masks_and_contains_only_same_family_addresses() -> TestResult {
    let subnet = lan()?;
    assert_eq!(subnet.network(), IpAddr::V4(Ipv4Addr::new(192, 168, 1, 0)));
    assert!(subnet.contains(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 254))));
    assert!(!subnet.contains(IpAddr::V4(Ipv4Addr::new(192, 168, 2, 1))));
    assert!(!subnet.contains(IpAddr::V6(Ipv6Addr::LOCALHOST)));

    let v6 = LocalSubnet::new("fd00:1:2:3::9".parse()?, 64)?;
    assert!(v6.contains("fd00:1:2:3::abcd".parse()?));
    assert!(!v6.contains("fd00:1:2:4::1".parse()?));
    Ok(())
}

#[test]
fn subnet_rejects_internet_wide_prefixes_and_non_unicast_addresses() {
    let v4 = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    assert_eq!(LocalSubnet::new(v4, 0), Err(SubnetError::InvalidPrefix));
    assert_eq!(LocalSubnet::new(v4, 7), Err(SubnetError::InvalidPrefix));
    assert_eq!(LocalSubnet::new(v4, 33), Err(SubnetError::InvalidPrefix));
    assert_eq!(
        LocalSubnet::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 47),
        Err(SubnetError::InvalidPrefix)
    );
    assert_eq!(
        LocalSubnet::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 24),
        Err(SubnetError::InvalidAddress)
    );
    assert_eq!(
        LocalSubnet::new(IpAddr::V4(Ipv4Addr::new(224, 0, 0, 251)), 24),
        Err(SubnetError::InvalidAddress)
    );
}

#[test]
fn records_are_short_lived_local_network_records_requiring_approval() -> TestResult {
    let record = record(1, endpoint(192, 168, 1, 30))?;
    assert_eq!(record.realm, Realm::LocalNetwork);
    assert!(record.requires_host_approval);
    assert_eq!(START.checked_add(LIFETIME), Some(record.expires_at));

    let label = SanitizedLabel::parse("brave-otter-42")?;
    for (lifetime, rejection) in [
        (Duration::ZERO, RecordRejection::Expired),
        (
            MAX_RECORD_LIFETIME + Duration::from_millis(1),
            RecordRejection::LifetimeTooLong,
        ),
    ] {
        assert_eq!(
            DiscoveryRecord::local_network(
                id(2)?,
                endpoint(192, 168, 1, 30),
                label.clone(),
                START,
                lifetime
            ),
            Err(rejection)
        );
    }
    Ok(())
}

#[test]
fn labels_use_display_name_validation() {
    assert!(SanitizedLabel::parse("calm-fox-07").is_ok());
    for invalid in ["", "Calm Fox", "fox\u{202e}", "fox\n", &"a".repeat(200)] {
        assert!(SanitizedLabel::parse(invalid).is_err(), "{invalid:?}");
    }
}

#[test]
fn filter_discards_hosted_off_lan_unusable_and_unapproved_records() -> TestResult {
    let filter = DiscoveryFilter::new(lan()?);
    let good = record(1, endpoint(192, 168, 1, 30))?;
    assert_eq!(filter.check(&good, START), Ok(()));

    let hosted = DiscoveryRecord {
        realm: Realm::HostedWeb,
        ..good.clone()
    };
    let unapproved = DiscoveryRecord {
        requires_host_approval: false,
        ..good.clone()
    };
    let cases = [
        (hosted, RecordRejection::NotLocalNetwork),
        (unapproved, RecordRejection::ApprovalNotRequired),
        (
            record(3, endpoint(192, 168, 2, 30))?,
            RecordRejection::OutsideLocalNetwork,
        ),
        (
            record(4, endpoint(203, 0, 113, 7))?,
            RecordRejection::OutsideLocalNetwork,
        ),
        (
            record(5, SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 8787))?,
            RecordRejection::OutsideLocalNetwork,
        ),
        (
            record(6, endpoint(192, 168, 1, 30)).map(|r| DiscoveryRecord {
                endpoint: SocketAddr::new(r.endpoint.ip(), 0),
                ..r
            })?,
            RecordRejection::InvalidEndpoint,
        ),
        (
            record(7, endpoint(255, 255, 255, 255))?,
            RecordRejection::InvalidEndpoint,
        ),
        (
            record(8, endpoint(224, 0, 0, 251))?,
            RecordRejection::InvalidEndpoint,
        ),
    ];
    for (record, rejection) in &cases {
        assert_eq!(filter.check(record, START), Err(*rejection), "{record:?}");
    }
    let kept = filter.retain(
        cases.into_iter().map(|(r, _)| r).chain([good.clone()]),
        START,
    );
    assert_eq!(kept, vec![good]);
    Ok(())
}

#[test]
fn filter_enforces_expiry_and_maximum_lifetime() -> TestResult {
    let filter = DiscoveryFilter::new(lan()?);
    let good = record(1, endpoint(192, 168, 1, 30))?;
    let expires = good.expires_at;
    assert_eq!(filter.check(&good, expires), Err(RecordRejection::Expired));

    let long_lived = DiscoveryRecord {
        expires_at: START
            .checked_add(MAX_RECORD_LIFETIME + Duration::from_secs(1))
            .ok_or("timestamp overflow")?,
        ..good
    };
    assert_eq!(
        filter.check(&long_lived, START),
        Err(RecordRejection::LifetimeTooLong)
    );
    Ok(())
}

#[test]
fn adapters_start_off_and_refuse_work_until_started() -> TestResult {
    let network = InMemoryNetwork::new();
    let (adapter, _) = adapter(&network)?;
    assert_eq!(adapter.status(), DiscoveryStatus::Off);
    assert!(matches!(adapter.browse(), Err(DiscoveryError::Off)));
    assert!(matches!(
        adapter.advertise(record(1, endpoint(192, 168, 1, 30))?),
        Err(DiscoveryError::Off)
    ));
    assert!(network.is_empty());
    Ok(())
}

#[test]
fn lifecycle_advertises_lists_and_withdraws_on_stop() -> TestResult {
    let network = InMemoryNetwork::new();
    let (host, _) = adapter(&network)?;
    let (browser, _) = adapter(&network)?;
    host.start()?;
    browser.start()?;
    assert_eq!(host.status(), DiscoveryStatus::On);

    let advertised = record(1, endpoint(192, 168, 1, 30))?;
    let advertisement = host.advertise(advertised.clone())?;
    assert_eq!(advertisement.discovery_id, advertised.discovery_id);
    assert_eq!(advertisement.expires_at, advertised.expires_at);
    assert_eq!(browser.browse()?.collect::<Vec<_>>(), vec![advertised]);

    host.stop()?;
    host.stop()?;
    assert_eq!(host.status(), DiscoveryStatus::Off);
    assert!(browser.browse()?.is_empty());
    Ok(())
}

#[test]
fn advertising_rejects_hosted_and_off_lan_records() -> TestResult {
    let network = InMemoryNetwork::new();
    let (host, _) = adapter(&network)?;
    host.start()?;
    let hosted = DiscoveryRecord {
        realm: Realm::HostedWeb,
        ..record(1, endpoint(192, 168, 1, 30))?
    };
    assert!(matches!(
        host.advertise(hosted),
        Err(DiscoveryError::Rejected(RecordRejection::NotLocalNetwork))
    ));
    assert!(matches!(
        host.advertise(record(2, endpoint(10, 0, 0, 5))?),
        Err(DiscoveryError::Rejected(
            RecordRejection::OutsideLocalNetwork
        ))
    ));
    assert!(network.is_empty());
    Ok(())
}

#[test]
fn browsing_discards_injected_untrusted_and_expired_records() -> TestResult {
    let network = InMemoryNetwork::new();
    let (browser, clock) = adapter(&network)?;
    browser.start()?;
    let nearby = record(1, endpoint(192, 168, 1, 31))?;
    network.deliver(nearby.clone());
    network.deliver(DiscoveryRecord {
        realm: Realm::HostedWeb,
        ..record(2, endpoint(192, 168, 1, 32))?
    });
    network.deliver(record(3, endpoint(172, 16, 0, 9))?);
    assert_eq!(browser.browse()?.collect::<Vec<_>>(), vec![nearby]);

    clock.advance(LIFETIME);
    assert!(browser.browse()?.is_empty());
    assert!(network.is_empty());
    Ok(())
}

#[test]
fn noop_adapter_is_off_and_answers_feature_unavailable() -> TestResult {
    let noop = NoopLanDiscovery;
    assert_eq!(noop.status(), DiscoveryStatus::Off);
    noop.stop()?;
    let unavailable = FeatureUnavailable {
        capability: Capability::LanDiscovery,
    };
    for outcome in [
        noop.start().err(),
        noop.browse().err(),
        noop.advertise(record(1, endpoint(192, 168, 1, 30))?).err(),
    ] {
        assert!(matches!(
            outcome,
            Some(DiscoveryError::Unavailable(error)) if error == unavailable
        ));
    }
    Ok(())
}

#[test]
fn hosted_and_disabled_contexts_get_typed_unavailable_errors() -> TestResult {
    let enabled = CapabilitySet {
        lan_discovery: true,
        ..CapabilitySet::DISABLED
    };
    assert_eq!(require_lan_discovery(Realm::LocalNetwork, &enabled), Ok(()));
    for (realm, capabilities) in [
        (Realm::HostedWeb, enabled),
        (Realm::HostedWeb, CapabilitySet::DISABLED),
        (Realm::LocalNetwork, CapabilitySet::DISABLED),
    ] {
        let error = require_lan_discovery(realm, &capabilities)
            .err()
            .ok_or("discovery should be unavailable")?;
        assert_eq!(error.capability, Capability::LanDiscovery);
        assert_eq!(
            DomainError::from(error).code(),
            ErrorCode::FeatureUnavailable
        );

        let network = InMemoryNetwork::new();
        let (memory, _) = adapter(&network)?;
        let selected = lan_discovery_for(realm, &capabilities, Arc::new(memory));
        assert!(matches!(
            selected.start(),
            Err(DiscoveryError::Unavailable(_))
        ));
        assert_eq!(selected.status(), DiscoveryStatus::Off);
    }

    let network = InMemoryNetwork::new();
    let (memory, _) = adapter(&network)?;
    let selected = lan_discovery_for(Realm::LocalNetwork, &enabled, Arc::new(memory));
    assert_eq!(selected.status(), DiscoveryStatus::Off);
    selected.start()?;
    assert_eq!(selected.status(), DiscoveryStatus::On);
    Ok(())
}
