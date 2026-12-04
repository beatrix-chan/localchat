//! The mDNS / DNS-SD adapter for Nearby sessions in LocalChat TUI.
//!
//! [`MdnsLanDiscovery`] advertises and browses `_localchat._tcp.local.` on
//! one current-LAN IPv4 interface chosen by [`select_lan_interface`]. It
//! opens no socket until [`LanDiscovery::start`], and
//! [`LanDiscovery::stop`] withdraws every advertisement, stops browsing,
//! shuts the daemon down, and joins the thread that drains browse events.
//!
//! Every name in an advertisement derives from the record's random
//! [`DiscoveryId`]. TXT data carries only the protocol version, the realm,
//! the sanitized session label, and the host-approval flag. Every resolved
//! service is untrusted input: [`translate`] validates it before it can
//! become a [`DiscoveryRecord`], and browse results pass the
//! [`DiscoveryFilter`] again.

use super::{
    Advertisement, DiscoveryError, DiscoveryFilter, DiscoveryRecord, DiscoveryStatus,
    DiscoveryStream, LanDiscovery, LocalSubnet, RecordRejection, SanitizedLabel,
    MAX_BROWSE_RESULTS, MAX_RECORD_LIFETIME,
};
use crate::diagnostics::{lan_discovery, DiscoveryStep};
use if_addrs::IfAddr;
use mdns_sd::{
    IfKind, Receiver, RecvTimeoutError, ResolvedService, ServiceDaemon, ServiceEvent, ServiceInfo,
    TxtProperty,
};
use skeleton_core::{
    Capability, Clock, DiscoveryId, FeatureUnavailable, Timestamp, PROTOCOL_VERSION,
};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use thiserror::Error;

/// The DNS-SD service type LocalChat TUI advertises and browses.
pub const SERVICE_TYPE: &str = "_localchat._tcp.local.";

/// The longest TXT key accepted from the network.
pub const MAX_TXT_KEY_BYTES: usize = 32;

/// The longest TXT value accepted from the network.
pub const MAX_TXT_VALUE_BYTES: usize = 64;

/// The most TXT properties accepted from the network.
pub const MAX_TXT_PROPERTIES: usize = 8;

/// The most sessions one adapter advertises at once.
pub const MAX_ADVERTISEMENTS: usize = 4;

const KEY_VERSION: &str = "version";
const KEY_REALM: &str = "realm";
const KEY_LABEL: &str = "session_label";
const KEY_APPROVAL: &str = "requires_host_approval";
const REALM_LOCAL_NETWORK: &str = "local_network";

/// How often the browse thread checks whether discovery stopped.
const DRAIN_POLL: Duration = Duration::from_millis(100);

const UNAVAILABLE: FeatureUnavailable = FeatureUnavailable {
    capability: Capability::LanDiscovery,
};

/// The current-LAN interface: this device's IPv4 address and its subnet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LanInterface {
    /// This device's address on the current LAN.
    pub address: Ipv4Addr,
    /// The current LAN.
    pub subnet: LocalSubnet,
}

/// Picks the first non-loopback, non-link-local IPv4 interface whose
/// address and netmask form a valid [`LocalSubnet`].
#[must_use]
pub fn select_lan_interface<'a>(
    interfaces: impl IntoIterator<Item = &'a IfAddr>,
) -> Option<LanInterface> {
    interfaces.into_iter().find_map(|addr| {
        let IfAddr::V4(v4) = addr else {
            return None;
        };
        if v4.ip.is_loopback() || v4.ip.is_link_local() {
            return None;
        }
        let mask = u32::from(v4.netmask);
        let prefix = u8::try_from(mask.leading_ones()).ok()?;
        if mask.leading_ones() + mask.trailing_zeros() != 32 {
            return None;
        }
        let subnet = LocalSubnet::new(IpAddr::V4(v4.ip), prefix).ok()?;
        Some(LanInterface {
            address: v4.ip,
            subnet,
        })
    })
}

/// Returns this device's current-LAN interface, if any.
///
/// Reads the interface list only; it opens no socket.
#[must_use]
pub fn current_lan_interface() -> Option<LanInterface> {
    let interfaces = if_addrs::get_if_addrs().ok()?;
    let up: Vec<IfAddr> = interfaces
        .into_iter()
        .filter(if_addrs::Interface::is_oper_up)
        .map(|interface| interface.addr)
        .collect();
    select_lan_interface(&up)
}

/// Why a resolved service was not accepted as a Nearby session.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum TranslateError {
    /// The service type or instance name is not a LocalChat discovery name.
    #[error("resolved service is not a LocalChat advertisement")]
    InvalidName,
    /// A TXT key or value is too long, or there are too many properties.
    #[error("resolved service TXT data is too large")]
    TxtTooLarge,
    /// The TXT data has no protocol version.
    #[error("resolved service has no protocol version")]
    MissingVersion,
    /// The TXT data names a protocol version this build does not speak.
    #[error("resolved service uses an unsupported protocol version")]
    UnsupportedVersion,
    /// The realm is missing or not `local_network`.
    #[error("resolved service is not a local network session")]
    NotLocalNetwork,
    /// The session label is missing or fails display-name validation.
    #[error("resolved service has an invalid session label")]
    InvalidLabel,
    /// The host-approval flag is missing or malformed.
    #[error("resolved service has an invalid host-approval flag")]
    InvalidApproval,
    /// The record failed a record rule, such as being outside the LAN.
    #[error(transparent)]
    Rejected(#[from] RecordRejection),
}

/// Builds the advertisement for `record` on `interface`.
///
/// The instance name is the discovery identifier and the mDNS host name is
/// derived from it, so nothing names the device or user.
pub fn service_info(
    record: &DiscoveryRecord,
    interface: Ipv4Addr,
) -> Result<ServiceInfo, mdns_sd::Error> {
    let id = record.discovery_id.as_str();
    let host_name = format!("{}.local.", id.replace('_', "-"));
    let properties = vec![
        TxtProperty::from((KEY_VERSION, PROTOCOL_VERSION.to_string())),
        TxtProperty::from((KEY_REALM, REALM_LOCAL_NETWORK)),
        TxtProperty::from((KEY_LABEL, record.session_label.as_str())),
        TxtProperty::from((
            KEY_APPROVAL,
            if record.requires_host_approval {
                "true"
            } else {
                "false"
            },
        )),
    ];
    let mut info = ServiceInfo::new(
        SERVICE_TYPE,
        id,
        &host_name,
        IpAddr::V4(interface),
        record.endpoint.port(),
        properties,
    )?;
    info.set_interfaces(vec![IfKind::Addr(IpAddr::V4(interface))]);
    let ttl = u32::try_from(MAX_RECORD_LIFETIME.as_secs()).unwrap_or(u32::MAX);
    info.set_host_ttl(ttl)?;
    info.set_other_ttl(ttl)?;
    Ok(info)
}

/// Translates an untrusted resolved service into a record that expires
/// [`MAX_RECORD_LIFETIME`] after `now`.
///
/// Pure: no daemon, socket, or clock access.
pub fn translate(
    service: &ResolvedService,
    subnet: LocalSubnet,
    now: Timestamp,
) -> Result<DiscoveryRecord, TranslateError> {
    let discovery_id = instance_id(service)?;
    let txt = bounded_txt(service)?;
    let version = txt.get(KEY_VERSION).ok_or(TranslateError::MissingVersion)?;
    if version.parse::<u16>().ok() != Some(PROTOCOL_VERSION) {
        return Err(TranslateError::UnsupportedVersion);
    }
    if txt.get(KEY_REALM) != Some(&REALM_LOCAL_NETWORK) {
        return Err(TranslateError::NotLocalNetwork);
    }
    let label = txt
        .get(KEY_LABEL)
        .and_then(|raw| SanitizedLabel::parse(raw).ok())
        .ok_or(TranslateError::InvalidLabel)?;
    let requires_host_approval = match txt.get(KEY_APPROVAL) {
        Some(&"true") => true,
        Some(&"false") => false,
        _ => return Err(TranslateError::InvalidApproval),
    };
    let address = service
        .addresses
        .iter()
        .map(mdns_sd::ScopedIp::to_ip_addr)
        .filter(|ip| subnet.contains(*ip))
        .min()
        .ok_or(RecordRejection::OutsideLocalNetwork)?;
    let endpoint = SocketAddr::new(address, service.port);
    let mut record =
        DiscoveryRecord::local_network(discovery_id, endpoint, label, now, MAX_RECORD_LIFETIME)?;
    record.requires_host_approval = requires_host_approval;
    DiscoveryFilter::new(subnet).check(&record, now)?;
    Ok(record)
}

fn instance_id(service: &ResolvedService) -> Result<DiscoveryId, TranslateError> {
    if service.ty_domain != SERVICE_TYPE {
        return Err(TranslateError::InvalidName);
    }
    service
        .fullname
        .strip_suffix(SERVICE_TYPE)
        .and_then(|name| name.strip_suffix('.'))
        .and_then(|name| DiscoveryId::parse(name).ok())
        .ok_or(TranslateError::InvalidName)
}

/// Returns the TXT properties as text, rejecting oversized or non-UTF-8
/// data. The first occurrence of a key wins.
fn bounded_txt(service: &ResolvedService) -> Result<HashMap<&str, &str>, TranslateError> {
    let properties = &service.txt_properties;
    if properties.len() > MAX_TXT_PROPERTIES {
        return Err(TranslateError::TxtTooLarge);
    }
    let mut txt = HashMap::new();
    for property in properties.iter() {
        let value = property.val().unwrap_or_default();
        if property.key().len() > MAX_TXT_KEY_BYTES || value.len() > MAX_TXT_VALUE_BYTES {
            return Err(TranslateError::TxtTooLarge);
        }
        let value = std::str::from_utf8(value).map_err(|_| TranslateError::TxtTooLarge)?;
        txt.entry(property.key()).or_insert(value);
    }
    Ok(txt)
}

type Found = Arc<Mutex<HashMap<String, DiscoveryRecord>>>;

struct Running {
    daemon: ServiceDaemon,
    advertised: HashMap<String, DiscoveryRecord>,
    found: Found,
    stopping: Arc<AtomicBool>,
    drain: Option<JoinHandle<()>>,
}

/// LAN discovery over mDNS / DNS-SD on one current-LAN interface.
pub struct MdnsLanDiscovery {
    lan: LanInterface,
    filter: DiscoveryFilter,
    clock: Arc<dyn Clock + Send + Sync>,
    running: Mutex<Option<Running>>,
}

impl MdnsLanDiscovery {
    /// Builds an adapter, initially off, for `lan`. Opens no socket.
    #[must_use]
    pub fn new(lan: LanInterface, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            lan,
            filter: DiscoveryFilter::new(lan.subnet),
            clock,
            running: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn launch(&self) -> Result<Running, DiscoveryError> {
        let daemon = ServiceDaemon::new().map_err(unavailable)?;
        let interface = IfKind::Addr(IpAddr::V4(self.lan.address));
        let events = daemon
            .disable_interface(IfKind::All)
            .and_then(|()| daemon.enable_interface(interface))
            .and_then(|()| daemon.browse(SERVICE_TYPE));
        let events = match events {
            Ok(events) => events,
            Err(error) => {
                let _ = daemon.shutdown();
                return Err(unavailable(error));
            }
        };
        let found: Found = Arc::default();
        let stopping = Arc::new(AtomicBool::new(false));
        let drain = {
            let (found, stopping) = (Arc::clone(&found), Arc::clone(&stopping));
            let (subnet, clock) = (self.lan.subnet, Arc::clone(&self.clock));
            std::thread::Builder::new()
                .name("localchat-mdns-browse".to_owned())
                .spawn(move || drain(&events, &found, &stopping, subnet, clock.as_ref()))
        };
        match drain {
            Ok(drain) => Ok(Running {
                daemon,
                advertised: HashMap::new(),
                found,
                stopping,
                drain: Some(drain),
            }),
            Err(_) => {
                let _ = daemon.shutdown();
                lan_discovery(DiscoveryStep::Failed);
                Err(DiscoveryError::Unavailable(UNAVAILABLE))
            }
        }
    }
}

impl Drop for MdnsLanDiscovery {
    fn drop(&mut self) {
        if let Some(running) = self.lock().take() {
            shut_down(running);
        }
    }
}

impl LanDiscovery for MdnsLanDiscovery {
    fn start(&self) -> Result<(), DiscoveryError> {
        let mut running = self.lock();
        if running.is_none() {
            *running = Some(self.launch()?);
            lan_discovery(DiscoveryStep::Started);
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), DiscoveryError> {
        if let Some(running) = self.lock().take() {
            shut_down(running);
            lan_discovery(DiscoveryStep::Stopped);
        }
        Ok(())
    }

    fn status(&self) -> DiscoveryStatus {
        if self.lock().is_some() {
            DiscoveryStatus::On
        } else {
            DiscoveryStatus::Off
        }
    }

    fn advertise(&self, record: DiscoveryRecord) -> Result<Advertisement, DiscoveryError> {
        let mut guard = self.lock();
        let running = guard.as_mut().ok_or(DiscoveryError::Off)?;
        let now = self.clock.now()?;
        self.filter.check(&record, now)?;
        let info = service_info(&record, self.lan.address).map_err(unavailable)?;
        let fullname = info.get_fullname().to_owned();
        let advertisement = Advertisement {
            discovery_id: record.discovery_id.clone(),
            expires_at: record.expires_at,
        };
        // The daemon keeps announcing a registered service, so a refresh
        // with unchanged content needs no new registration.
        let unchanged = running.advertised.get(&fullname).is_some_and(|previous| {
            previous.endpoint == record.endpoint
                && previous.session_label == record.session_label
                && previous.requires_host_approval == record.requires_host_approval
        });
        if unchanged {
            return Ok(advertisement);
        }
        if !running.advertised.contains_key(&fullname)
            && running.advertised.len() >= MAX_ADVERTISEMENTS
        {
            return Err(DiscoveryError::Full);
        }
        running.daemon.register(info).map_err(unavailable)?;
        running.advertised.insert(fullname, record);
        Ok(advertisement)
    }

    fn browse(&self) -> Result<DiscoveryStream, DiscoveryError> {
        let guard = self.lock();
        let running = guard.as_ref().ok_or(DiscoveryError::Off)?;
        let now = self.clock.now()?;
        let expires_at = now
            .checked_add(MAX_RECORD_LIFETIME)
            .ok_or(RecordRejection::LifetimeTooLong)?;
        // The daemon's cache drops services whose TTL lapses or that say
        // goodbye; each listed record is valid for one short window.
        let records: Vec<DiscoveryRecord> = lock_found(&running.found)
            .values()
            .cloned()
            .map(|mut record| {
                record.expires_at = expires_at;
                record
            })
            .collect();
        Ok(DiscoveryStream::new(self.filter.retain(records, now)))
    }
}

/// Withdraws every advertisement, stops browsing, shuts the daemon down,
/// and waits for the browse thread to end.
fn shut_down(mut running: Running) {
    // The daemon handles commands in order, so the goodbye packets for
    // every advertisement go out before it shuts down.
    let mut ok = true;
    for fullname in running.advertised.keys() {
        ok &= running.daemon.unregister(fullname).is_ok();
    }
    ok &= running.daemon.stop_browse(SERVICE_TYPE).is_ok();
    ok &= running.daemon.shutdown().is_ok();
    if !ok {
        lan_discovery(DiscoveryStep::Failed);
    }
    running.stopping.store(true, Ordering::Release);
    if let Some(drain) = running.drain.take() {
        if drain.join().is_err() {
            lan_discovery(DiscoveryStep::Failed);
        }
    }
}

/// Runs on a dedicated thread, never a Tokio worker: receives browse
/// events until discovery stops or the daemon goes away.
fn drain(
    events: &Receiver<ServiceEvent>,
    found: &Found,
    stopping: &AtomicBool,
    subnet: LocalSubnet,
    clock: &(dyn Clock + Send + Sync),
) {
    while !stopping.load(Ordering::Acquire) {
        match events.recv_timeout(DRAIN_POLL) {
            Ok(event) => handle_event(event, found, subnet, clock),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn handle_event(
    event: ServiceEvent,
    found: &Found,
    subnet: LocalSubnet,
    clock: &(dyn Clock + Send + Sync),
) {
    match event {
        ServiceEvent::ServiceResolved(service) => {
            let Ok(now) = clock.now() else {
                return;
            };
            let mut found = lock_found(found);
            match translate(&service, subnet, now) {
                Ok(record) => {
                    if found.len() < MAX_BROWSE_RESULTS || found.contains_key(&service.fullname) {
                        found.insert(service.fullname.clone(), record);
                    }
                }
                Err(_) => {
                    found.remove(&service.fullname);
                    lan_discovery(DiscoveryStep::Discarded);
                }
            }
        }
        ServiceEvent::ServiceRemoved(_, fullname) => {
            lock_found(found).remove(&fullname);
        }
        _ => {}
    }
}

fn lock_found(found: &Found) -> MutexGuard<'_, HashMap<String, DiscoveryRecord>> {
    found.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Daemon error text can name interfaces and addresses, so it is not logged.
fn unavailable(_: mdns_sd::Error) -> DiscoveryError {
    lan_discovery(DiscoveryStep::Failed);
    DiscoveryError::Unavailable(UNAVAILABLE)
}

#[cfg(test)]
mod tests {
    use super::{
        select_lan_interface, service_info, translate, TranslateError, MAX_TXT_VALUE_BYTES,
        SERVICE_TYPE,
    };
    use crate::discovery::{
        DiscoveryRecord, LocalSubnet, RecordRejection, SanitizedLabel, MAX_RECORD_LIFETIME,
    };
    use if_addrs::{IfAddr, Ifv4Addr, Ifv6Addr};
    use mdns_sd::{IntoTxtProperties, ResolvedService, TxtProperty};
    use skeleton_core::{DiscoveryId, Realm, Timestamp};
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
    use std::time::Duration;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const NOW: Timestamp = Timestamp::from_unix_millis(1_000_000);
    const HOST: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 20);

    fn v4(ip: Ipv4Addr, netmask: Ipv4Addr) -> IfAddr {
        IfAddr::V4(Ifv4Addr {
            ip,
            netmask,
            prefixlen: 0,
            broadcast: None,
        })
    }

    fn lan() -> Result<LocalSubnet, Box<dyn std::error::Error>> {
        Ok(LocalSubnet::new(IpAddr::V4(HOST), 24)?)
    }

    fn record() -> Result<DiscoveryRecord, Box<dyn std::error::Error>> {
        Ok(DiscoveryRecord::local_network(
            DiscoveryId::parse(format!("dis_{:032x}", 7))?,
            SocketAddr::new(IpAddr::V4(HOST), 8787),
            SanitizedLabel::parse("brave-otter-42")?,
            NOW,
            Duration::from_secs(10),
        )?)
    }

    fn resolved() -> Result<ResolvedService, Box<dyn std::error::Error>> {
        Ok(service_info(&record()?, HOST)?.as_resolved_service())
    }

    type Txt = Vec<(&'static str, String)>;

    fn with_txt(txt: Txt) -> Result<ResolvedService, Box<dyn std::error::Error>> {
        let properties: Vec<TxtProperty> = txt.into_iter().map(TxtProperty::from).collect();
        let mut service = resolved()?;
        service.txt_properties = properties.into_txt_properties();
        Ok(service)
    }

    fn valid_txt() -> Txt {
        vec![
            ("version", "1".to_owned()),
            ("realm", "local_network".to_owned()),
            ("session_label", "brave-otter-42".to_owned()),
            ("requires_host_approval", "true".to_owned()),
        ]
    }

    fn replaced(key: &str, value: &str) -> Txt {
        valid_txt()
            .into_iter()
            .map(|(k, v)| (k, if k == key { value.to_owned() } else { v }))
            .collect()
    }

    #[test]
    fn interface_selection_skips_loopback_and_ipv6() {
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        let loopback = [v4(Ipv4Addr::LOCALHOST, Ipv4Addr::new(255, 0, 0, 0))];
        assert_eq!(select_lan_interface(&loopback), None);
        let ipv6_only = [IfAddr::V6(Ifv6Addr {
            ip: Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 1),
            netmask: Ipv6Addr::new(0xffff, 0xffff, 0xffff, 0xffff, 0, 0, 0, 0),
            prefixlen: 64,
            broadcast: None,
        })];
        assert_eq!(select_lan_interface(&ipv6_only), None);
        let lan = [loopback[0].clone(), v4(HOST, mask)];
        let selected = select_lan_interface(&lan);
        assert_eq!(selected.map(|lan| lan.address), Some(HOST));
        assert_eq!(selected.map(|lan| lan.subnet.prefix_len()), Some(24));
    }

    #[test]
    fn advertisements_name_only_the_discovery_id() -> TestResult {
        let info = service_info(&record()?, HOST)?;
        let id = format!("dis_{:032x}", 7);
        assert_eq!(info.get_fullname(), format!("{id}.{SERVICE_TYPE}"));
        assert_eq!(
            info.get_hostname(),
            format!("{}.local.", id.replace('_', "-"))
        );
        let keys: Vec<String> = info
            .get_properties()
            .iter()
            .map(|p| p.key().to_owned())
            .collect();
        assert_eq!(
            keys,
            [
                "version",
                "realm",
                "session_label",
                "requires_host_approval"
            ]
        );
        Ok(())
    }

    #[test]
    fn encoding_then_translating_round_trips() -> TestResult {
        let original = record()?;
        let translated = translate(&resolved()?, lan()?, NOW)?;
        assert_eq!(translated.discovery_id, original.discovery_id);
        assert_eq!(translated.endpoint, original.endpoint);
        assert_eq!(translated.session_label, original.session_label);
        assert_eq!(translated.realm, Realm::LocalNetwork);
        assert!(translated.requires_host_approval);
        let latest = NOW.checked_add(MAX_RECORD_LIFETIME).ok_or("overflow")?;
        assert!(translated.expires_at > NOW && translated.expires_at <= latest);
        Ok(())
    }

    #[test]
    fn translation_rejects_untrusted_txt_data() -> TestResult {
        let subnet = lan()?;
        let check = |txt: Txt| -> Result<TranslateError, String> {
            let service = with_txt(txt).map_err(|e| e.to_string())?;
            translate(&service, subnet, NOW)
                .err()
                .ok_or_else(|| "expected a rejection".to_owned())
        };
        let long = "a".repeat(MAX_TXT_VALUE_BYTES + 1);
        assert_eq!(
            check(replaced("session_label", &long))?,
            TranslateError::TxtTooLarge
        );
        let no_version: Vec<_> = valid_txt().into_iter().skip(1).collect();
        assert_eq!(check(no_version)?, TranslateError::MissingVersion);
        assert_eq!(
            check(replaced("version", "2"))?,
            TranslateError::UnsupportedVersion
        );
        assert_eq!(
            check(replaced("realm", "hosted_web"))?,
            TranslateError::NotLocalNetwork
        );
        assert_eq!(
            check(replaced("session_label", "Bad Name!"))?,
            TranslateError::InvalidLabel
        );
        assert_eq!(
            check(replaced("requires_host_approval", "false"))?,
            TranslateError::Rejected(RecordRejection::ApprovalNotRequired)
        );
        Ok(())
    }

    #[test]
    fn translation_rejects_addresses_outside_the_lan() -> TestResult {
        let elsewhere = service_info(&record()?, Ipv4Addr::new(10, 0, 0, 5))?.as_resolved_service();
        assert_eq!(
            translate(&elsewhere, lan()?, NOW),
            Err(TranslateError::Rejected(
                RecordRejection::OutsideLocalNetwork
            ))
        );
        Ok(())
    }
}
