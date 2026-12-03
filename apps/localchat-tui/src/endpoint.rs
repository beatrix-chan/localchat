//! Host addresses and the WebSocket URLs built from them.
//!
//! A user joins a local network session by typing the host's address, such
//! as `192.168.1.20:8787`, `[fe80::1]:8787`, or `laptop.local`. Only a host
//! and an optional port are accepted: no scheme, path, query, or user
//! information, so the typed text cannot point the client at another route.
//! The client always connects with plain `ws://` to the shared events route.

use skeleton_server::EVENTS_PATH;
use skeleton_tui::HostAddress;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use thiserror::Error;

/// The longest host name accepted, in bytes.
const MAX_HOST_NAME_BYTES: usize = 253;

/// The longest host-name label accepted, in bytes.
const MAX_LABEL_BYTES: usize = 63;

/// Why a typed host address cannot be used.
#[derive(Clone, Copy, Debug, Eq, Error, Hash, PartialEq)]
pub enum EndpointError {
    /// The text has a scheme, path, query, fragment, or user information.
    #[error("Enter only the host address and port, for example 192.168.1.20:8787.")]
    NotAnAddress,
    /// The port is not a number from 1 through 65535.
    #[error("The port must be a number from 1 through 65535.")]
    InvalidPort,
    /// The host is not an IP address or a valid host name.
    #[error(
        "The host must be an IP address or a name made of letters, digits, hyphens, and dots."
    )]
    InvalidHost,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Host {
    Ip(IpAddr),
    Name(String),
}

/// A host and port that a LocalChat TUI server may listen on.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Endpoint {
    host: Host,
    port: u16,
}

impl Endpoint {
    /// Parses a typed host address, using `default_port` when none is given.
    pub fn parse(address: &HostAddress, default_port: u16) -> Result<Self, EndpointError> {
        let text = address.as_str();
        if text.contains(['/', '\\', '?', '#', '@']) {
            return Err(EndpointError::NotAnAddress);
        }
        if let Ok(socket) = text.parse::<SocketAddr>() {
            return Self::ip(socket.ip(), socket.port());
        }
        if let Ok(ip) = text.parse::<IpAddr>() {
            return Self::ip(ip, default_port);
        }
        if let Some(rest) = text.strip_prefix('[') {
            let (inside, after) = rest.split_once(']').ok_or(EndpointError::InvalidHost)?;
            let ip = inside
                .parse::<Ipv6Addr>()
                .map_err(|_| EndpointError::InvalidHost)?;
            let port = match after {
                "" => default_port,
                _ => parse_port(after.strip_prefix(':').ok_or(EndpointError::InvalidHost)?)?,
            };
            return Self::ip(IpAddr::V6(ip), port);
        }
        let (name, port) = match text.split_once(':') {
            Some((name, port)) => (name, parse_port(port)?),
            None => (text, default_port),
        };
        if !is_host_name(name) {
            return Err(EndpointError::InvalidHost);
        }
        Ok(Self {
            host: Host::Name(name.to_ascii_lowercase()),
            port,
        })
    }

    /// The endpoint for connecting to a server bound to `bound`.
    ///
    /// A server bound to every interface (`0.0.0.0` or `::`) is reached
    /// through the loopback address of the same family.
    #[must_use]
    pub fn for_bound(bound: SocketAddr) -> Self {
        let ip = match bound.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            ip => ip,
        };
        Self {
            host: Host::Ip(ip),
            port: bound.port(),
        }
    }

    /// Returns the WebSocket URL of the events route on this endpoint.
    #[must_use]
    pub fn events_url(&self) -> String {
        format!("ws://{self}{EVENTS_PATH}")
    }

    fn ip(ip: IpAddr, port: u16) -> Result<Self, EndpointError> {
        if port == 0 {
            return Err(EndpointError::InvalidPort);
        }
        Ok(Self {
            host: Host::Ip(ip),
            port,
        })
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.host {
            Host::Ip(IpAddr::V6(ip)) => write!(formatter, "[{ip}]:{}", self.port),
            Host::Ip(IpAddr::V4(ip)) => write!(formatter, "{ip}:{}", self.port),
            Host::Name(name) => write!(formatter, "{name}:{}", self.port),
        }
    }
}

/// Parses a port from 1 through 65535 written as ASCII digits.
fn parse_port(text: &str) -> Result<u16, EndpointError> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(EndpointError::InvalidPort);
    }
    match text.parse::<u16>() {
        Ok(port) if port > 0 => Ok(port),
        _ => Err(EndpointError::InvalidPort),
    }
}

/// Returns whether `name` is a host name of dot-separated labels made of
/// ASCII letters, digits, and inner hyphens.
fn is_host_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_HOST_NAME_BYTES
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= MAX_LABEL_BYTES
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::{Endpoint, EndpointError};
    use skeleton_tui::HostAddress;
    use std::error::Error;
    use std::net::SocketAddr;

    type TestResult = Result<(), Box<dyn Error>>;

    fn parse(text: &str) -> Result<Endpoint, EndpointError> {
        let address = HostAddress::parse(text).map_err(|_| EndpointError::InvalidHost)?;
        Endpoint::parse(&address, 8787)
    }

    #[test]
    fn addresses_with_and_without_ports_become_event_urls() -> TestResult {
        for (typed, url) in [
            ("192.168.1.20:9000", "ws://192.168.1.20:9000/api/events"),
            ("192.168.1.20", "ws://192.168.1.20:8787/api/events"),
            ("[fe80::1]:9000", "ws://[fe80::1]:9000/api/events"),
            ("[fe80::1]", "ws://[fe80::1]:8787/api/events"),
            ("fe80::1", "ws://[fe80::1]:8787/api/events"),
            ("Laptop.local", "ws://laptop.local:8787/api/events"),
            ("my-host:8788", "ws://my-host:8788/api/events"),
        ] {
            assert_eq!(parse(typed)?.events_url(), url, "{typed}");
        }
        Ok(())
    }

    #[test]
    fn urls_paths_and_bad_ports_are_rejected() {
        for (typed, error) in [
            ("ws://192.168.1.20:8787", EndpointError::NotAnAddress),
            ("http://host", EndpointError::NotAnAddress),
            ("host/api", EndpointError::NotAnAddress),
            ("user@host", EndpointError::NotAnAddress),
            ("host?x=1", EndpointError::NotAnAddress),
            ("host:0", EndpointError::InvalidPort),
            ("192.168.1.20:0", EndpointError::InvalidPort),
            ("host:65536", EndpointError::InvalidPort),
            ("host:", EndpointError::InvalidPort),
            ("host:+80", EndpointError::InvalidPort),
            ("[fe80::1]x", EndpointError::InvalidHost),
            ("[nope]:80", EndpointError::InvalidHost),
            ("-host", EndpointError::InvalidHost),
            ("a..b", EndpointError::InvalidHost),
            ("h_st", EndpointError::InvalidHost),
        ] {
            assert_eq!(parse(typed), Err(error), "{typed}");
        }
    }

    #[test]
    fn servers_on_every_interface_are_reached_through_loopback() -> TestResult {
        let cases = [
            ("0.0.0.0:8787", "127.0.0.1:8787"),
            ("[::]:8787", "[::1]:8787"),
            ("127.0.0.1:9000", "127.0.0.1:9000"),
            ("192.168.1.20:8787", "192.168.1.20:8787"),
        ];
        for (bound, expected) in cases {
            let endpoint = Endpoint::for_bound(bound.parse::<SocketAddr>()?);
            assert_eq!(endpoint.to_string(), expected, "{bound}");
        }
        Ok(())
    }
}
