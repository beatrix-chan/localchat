//! Discovery records, the current local subnet, and record filtering.
//!
//! Every record that reaches a browser is untrusted: it may come from any
//! device on the network. [`DiscoveryFilter`] admits a record only when it
//! is tagged [`Realm::LocalNetwork`], requires host approval, names a usable
//! endpoint inside the current [`LocalSubnet`], and expires soon.

use skeleton_core::{
    validate_display_name, DiscoveryId, DisplayName, NameError, NamePolicy, Realm, Timestamp,
};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use thiserror::Error;

/// The longest time a record may stay valid after it is issued or checked.
///
/// Advertisers refresh records before they expire, so a stopped or crashed
/// host disappears from Nearby sessions within this window.
pub const MAX_RECORD_LIFETIME: Duration = Duration::from_secs(30);

/// The most records one browse returns.
pub const MAX_BROWSE_RESULTS: usize = 64;

/// The shortest IPv4 prefix accepted as a local subnet.
pub const MIN_IPV4_PREFIX: u8 = 8;

/// The shortest IPv6 prefix accepted as a local subnet.
pub const MIN_IPV6_PREFIX: u8 = 48;

/// A session label safe to display in Nearby sessions.
///
/// The label is the host's display name and passes the same validation as
/// every display name: lowercase ASCII letters, digits, and hyphens within
/// the default length limit. It is a public label, never an identity.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct SanitizedLabel(String);

impl SanitizedLabel {
    /// Builds a label from an already validated display name.
    #[must_use]
    pub fn from_display_name(name: &DisplayName) -> Self {
        Self(name.as_str().to_owned())
    }

    /// Validates an untrusted label, such as one read from a datagram.
    pub fn parse(raw: &str) -> Result<Self, NameError> {
        validate_display_name(raw, &NamePolicy::DEFAULT).map(|name| Self::from_display_name(&name))
    }

    /// Returns the label text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SanitizedLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("SanitizedLabel")
            .field(&self.0)
            .finish()
    }
}

impl fmt::Display for SanitizedLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// One advertised Nearby session.
///
/// The record intentionally has no PIN, participant details, messages,
/// files, hosted endpoint, or stable device identity. Selecting a record
/// still enters the normal host-approved join flow.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiscoveryRecord {
    /// The advertisement identifier, unrelated to the session identifier.
    pub discovery_id: DiscoveryId,
    /// The realm the advertiser claims. Only local network records are kept.
    pub realm: Realm,
    /// The WebSocket server address of the hosting LocalChat TUI.
    pub endpoint: SocketAddr,
    /// The label shown in Nearby sessions.
    pub session_label: SanitizedLabel,
    /// Whether joining requires host approval. Records without it are
    /// discarded.
    pub requires_host_approval: bool,
    /// When the record stops being valid.
    pub expires_at: Timestamp,
}

impl DiscoveryRecord {
    /// Builds a local network record that expires `lifetime` after
    /// `issued_at`.
    ///
    /// The lifetime must be positive and at most [`MAX_RECORD_LIFETIME`].
    pub fn local_network(
        discovery_id: DiscoveryId,
        endpoint: SocketAddr,
        session_label: SanitizedLabel,
        issued_at: Timestamp,
        lifetime: Duration,
    ) -> Result<Self, RecordRejection> {
        if lifetime.is_zero() {
            return Err(RecordRejection::Expired);
        }
        if lifetime > MAX_RECORD_LIFETIME {
            return Err(RecordRejection::LifetimeTooLong);
        }
        let expires_at = issued_at
            .checked_add(lifetime)
            .ok_or(RecordRejection::LifetimeTooLong)?;
        Ok(Self {
            discovery_id,
            realm: Realm::LocalNetwork,
            endpoint,
            session_label,
            requires_host_approval: true,
            expires_at,
        })
    }

    /// Returns whether the record has expired at `now`.
    #[must_use]
    pub fn is_expired(&self, now: Timestamp) -> bool {
        self.expires_at <= now
    }
}

/// The current local-area network, as an address prefix.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct LocalSubnet {
    network: IpAddr,
    prefix_len: u8,
}

impl LocalSubnet {
    /// Builds the subnet containing `address` with `prefix_len` leading
    /// network bits.
    ///
    /// The prefix must be at least [`MIN_IPV4_PREFIX`] or
    /// [`MIN_IPV6_PREFIX`] so a subnet can never cover the whole internet,
    /// and the address must not be unspecified or multicast.
    pub fn new(address: IpAddr, prefix_len: u8) -> Result<Self, SubnetError> {
        if address.is_unspecified() || address.is_multicast() {
            return Err(SubnetError::InvalidAddress);
        }
        let network = match address {
            IpAddr::V4(v4) => {
                if !(MIN_IPV4_PREFIX..=32).contains(&prefix_len) {
                    return Err(SubnetError::InvalidPrefix);
                }
                IpAddr::V4(Ipv4Addr::from(u32::from(v4) & ipv4_mask(prefix_len)))
            }
            IpAddr::V6(v6) => {
                if !(MIN_IPV6_PREFIX..=128).contains(&prefix_len) {
                    return Err(SubnetError::InvalidPrefix);
                }
                IpAddr::V6(Ipv6Addr::from(u128::from(v6) & ipv6_mask(prefix_len)))
            }
        };
        Ok(Self {
            network,
            prefix_len,
        })
    }

    /// Returns the masked network address.
    #[must_use]
    pub const fn network(&self) -> IpAddr {
        self.network
    }

    /// Returns the prefix length.
    #[must_use]
    pub const fn prefix_len(&self) -> u8 {
        self.prefix_len
    }

    /// Returns whether `address` is in this subnet. Addresses of the other
    /// family are never contained.
    #[must_use]
    pub fn contains(&self, address: IpAddr) -> bool {
        match (self.network, address) {
            (IpAddr::V4(network), IpAddr::V4(candidate)) => {
                u32::from(candidate) & ipv4_mask(self.prefix_len) == u32::from(network)
            }
            (IpAddr::V6(network), IpAddr::V6(candidate)) => {
                u128::from(candidate) & ipv6_mask(self.prefix_len) == u128::from(network)
            }
            _ => false,
        }
    }
}

const fn ipv4_mask(prefix_len: u8) -> u32 {
    if prefix_len == 0 {
        0
    } else {
        u32::MAX << (32 - prefix_len as u32)
    }
}

const fn ipv6_mask(prefix_len: u8) -> u128 {
    if prefix_len == 0 {
        0
    } else {
        u128::MAX << (128 - prefix_len as u32)
    }
}

/// An invalid local subnet.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum SubnetError {
    /// The address is unspecified or multicast.
    #[error("local subnet address must be a unicast address")]
    InvalidAddress,
    /// The prefix is too short or longer than the address.
    #[error("local subnet prefix is outside the accepted range")]
    InvalidPrefix,
}

/// Why a discovery record was discarded.
#[derive(Clone, Copy, Debug, Eq, Error, Hash, PartialEq)]
pub enum RecordRejection {
    /// The record names a hosted web session.
    #[error("discovery record is not for a local network session")]
    NotLocalNetwork,
    /// The record claims that joining needs no host approval.
    #[error("discovery record does not require host approval")]
    ApprovalNotRequired,
    /// The endpoint is unspecified, multicast, broadcast, or uses port 0.
    #[error("discovery record endpoint is not usable")]
    InvalidEndpoint,
    /// The endpoint is outside the current local-area network.
    #[error("discovery record endpoint is outside the current local network")]
    OutsideLocalNetwork,
    /// The record has expired.
    #[error("discovery record has expired")]
    Expired,
    /// The record claims to stay valid longer than [`MAX_RECORD_LIFETIME`].
    #[error("discovery record lifetime is too long")]
    LifetimeTooLong,
}

/// Admits only short-lived local network records on the current LAN.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiscoveryFilter {
    subnet: LocalSubnet,
}

impl DiscoveryFilter {
    /// Builds a filter for the current local subnet.
    #[must_use]
    pub const fn new(subnet: LocalSubnet) -> Self {
        Self { subnet }
    }

    /// Returns the current local subnet.
    #[must_use]
    pub const fn subnet(&self) -> LocalSubnet {
        self.subnet
    }

    /// Checks one record at `now`.
    pub fn check(&self, record: &DiscoveryRecord, now: Timestamp) -> Result<(), RecordRejection> {
        if record.realm != Realm::LocalNetwork {
            return Err(RecordRejection::NotLocalNetwork);
        }
        if !record.requires_host_approval {
            return Err(RecordRejection::ApprovalNotRequired);
        }
        if !usable_endpoint(record.endpoint) {
            return Err(RecordRejection::InvalidEndpoint);
        }
        if !self.subnet.contains(record.endpoint.ip()) {
            return Err(RecordRejection::OutsideLocalNetwork);
        }
        if record.is_expired(now) {
            return Err(RecordRejection::Expired);
        }
        match now.checked_add(MAX_RECORD_LIFETIME) {
            Some(latest) if record.expires_at > latest => Err(RecordRejection::LifetimeTooLong),
            _ => Ok(()),
        }
    }

    /// Keeps the admitted records, at most [`MAX_BROWSE_RESULTS`] of them,
    /// in their original order.
    #[must_use]
    pub fn retain(
        &self,
        records: impl IntoIterator<Item = DiscoveryRecord>,
        now: Timestamp,
    ) -> Vec<DiscoveryRecord> {
        records
            .into_iter()
            .filter(|record| self.check(record, now).is_ok())
            .take(MAX_BROWSE_RESULTS)
            .collect()
    }
}

fn usable_endpoint(endpoint: SocketAddr) -> bool {
    let address = endpoint.ip();
    let broadcast = matches!(address, IpAddr::V4(v4) if v4.is_broadcast());
    endpoint.port() != 0 && !address.is_unspecified() && !address.is_multicast() && !broadcast
}
