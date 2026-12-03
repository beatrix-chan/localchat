//! Web origins and host authorities, normalized for comparison.
//!
//! The configured Public_Origin and the `Origin` and `Host` headers of a
//! WebSocket upgrade are all parsed here, so they are normalized the same
//! way: the scheme is `http` or `https`, a DNS host name is lowercased, an
//! IPv6 address is written in its canonical bracketed form, and an absent
//! port takes the scheme default (`80` for `http`, `443` for `https`).

use std::fmt;
use std::net::Ipv6Addr;

/// The scheme of a web origin.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Scheme {
    /// `http`.
    Http,
    /// `https`.
    Https,
}

impl Scheme {
    /// Returns the scheme name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }

    /// Returns the port used when an origin names none: `80` for `http`
    /// and `443` for `https`.
    #[must_use]
    pub const fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
        }
    }

    /// Splits a lowercase `http://` or `https://` prefix from `value`.
    fn strip(value: &str) -> Option<(Self, &str)> {
        value
            .strip_prefix("https://")
            .map(|rest| (Self::Https, rest))
            .or_else(|| value.strip_prefix("http://").map(|rest| (Self::Http, rest)))
    }
}

/// A host with an optional port, as written in a URL authority or a `Host`
/// header.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Authority {
    host: String,
    port: Option<u16>,
}

impl Authority {
    /// Parses `host` or `host:port`, where `host` is a DNS name, an IPv4
    /// address, or a bracketed IPv6 address, and `port` is from 1 through
    /// 65535. Returns `None` for anything else, including user information.
    pub(crate) fn parse(authority: &str) -> Option<Self> {
        if let Some(bracketed) = authority.strip_prefix('[') {
            let (address, port) = bracketed.split_once(']')?;
            let address = address.parse::<Ipv6Addr>().ok()?;
            return Some(Self {
                host: format!("[{address}]"),
                port: parse_port_suffix(port)?,
            });
        }
        let (host, port) = authority
            .find(':')
            .map_or((authority, ""), |at| authority.split_at(at));
        if !is_valid_host(host) {
            return None;
        }
        Some(Self {
            host: host.to_ascii_lowercase(),
            port: parse_port_suffix(port)?,
        })
    }

    /// Returns the normalized host.
    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    /// Returns the port, if the authority names one.
    pub(crate) const fn port(&self) -> Option<u16> {
        self.port
    }
}

/// A normalized web origin: scheme, host, and port.
///
/// The Public_Origin derived from `LOCALCHAT_PUBLIC_URL` is a `WebOrigin`,
/// and so is a parsed `Origin` request header. Two origins are equal when
/// their scheme, normalized host, and port are equal, so `https://Example.org`
/// equals `https://example.org:443`.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct WebOrigin {
    scheme: Scheme,
    host: String,
    port: u16,
}

impl WebOrigin {
    /// Builds the origin of `scheme` and `authority`.
    pub(crate) fn new(scheme: Scheme, authority: Authority) -> Self {
        Self {
            scheme,
            port: authority.port.unwrap_or(scheme.default_port()),
            host: authority.host,
        }
    }

    /// Parses a serialized origin, `scheme://host[:port]`, as browsers send
    /// it in an `Origin` header. A path, even a lone `/`, makes the value
    /// malformed, and so does the opaque origin `null`.
    pub(crate) fn parse_header(value: &str) -> Option<Self> {
        let (scheme, authority) = Scheme::strip(value)?;
        Authority::parse(authority).map(|authority| Self::new(scheme, authority))
    }

    /// Returns the scheme.
    #[must_use]
    pub const fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// Returns the normalized host: a lowercase DNS name or IPv4 address,
    /// or a canonical bracketed IPv6 address.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Returns the port, with the scheme default applied.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }
}

/// Writes the origin as a browser serializes it: the port is omitted when
/// it is the scheme default.
impl fmt::Display for WebOrigin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}://{}", self.scheme.as_str(), self.host)?;
        if self.port != self.scheme.default_port() {
            write!(formatter, ":{}", self.port)?;
        }
        Ok(())
    }
}

/// Splits a URL into its scheme and authority, and the rest from the first
/// `/` on.
pub(crate) fn split_url(value: &str) -> Option<(Scheme, &str, &str)> {
    let (scheme, rest) = Scheme::strip(value)?;
    let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    Some((scheme, authority, path))
}

/// Parses an empty suffix as no port, or `:` followed by a port from 1
/// through 65535 made only of ASCII digits. The outer `None` rejects the
/// suffix.
fn parse_port_suffix(suffix: &str) -> Option<Option<u16>> {
    if suffix.is_empty() {
        return Some(None);
    }
    let port = suffix.strip_prefix(':')?;
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    port.parse::<u16>().ok().filter(|port| *port != 0).map(Some)
}

/// Accepts dot-separated labels of ASCII letters, digits, and inner hyphens.
fn is_valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

#[cfg(test)]
mod tests {
    use super::{Authority, Scheme, WebOrigin};

    #[test]
    fn origins_normalize_case_default_ports_and_ipv6() {
        let cases = [
            ("https://example.org", Scheme::Https, "example.org", 443),
            ("https://Example.ORG:443", Scheme::Https, "example.org", 443),
            (
                "http://192.168.1.42:8787",
                Scheme::Http,
                "192.168.1.42",
                8787,
            ),
            ("http://localhost", Scheme::Http, "localhost", 80),
            ("http://[0:0::1]:8787", Scheme::Http, "[::1]", 8787),
        ];
        for (value, scheme, host, port) in cases {
            let origin = WebOrigin::parse_header(value).ok_or(value);
            assert_eq!(
                origin.as_ref().map(|o| (o.scheme(), o.host(), o.port())),
                Ok((scheme, host, port)),
                "{value}"
            );
        }
        assert_eq!(
            WebOrigin::parse_header("https://Example.org:443"),
            WebOrigin::parse_header("https://example.org")
        );
        assert_ne!(
            WebOrigin::parse_header("http://example.org"),
            WebOrigin::parse_header("https://example.org")
        );
        assert_eq!(
            WebOrigin::parse_header("https://Example.org:443").map(|o| o.to_string()),
            Some("https://example.org".to_owned())
        );
        assert_eq!(
            WebOrigin::parse_header("http://[::1]:8787").map(|o| o.to_string()),
            Some("http://[::1]:8787".to_owned())
        );
    }

    #[test]
    fn malformed_origins_are_rejected() {
        for value in [
            "",
            "null",
            "example.org",
            "HTTPS://example.org",
            "ftp://example.org",
            "chrome-extension://abcdef",
            "file://",
            "https://",
            "https://example.org/",
            "https://example.org/path",
            "https://user@example.org",
            "https://example.org:0",
            "https://example.org:65536",
            "https://example.org:",
            "https://example.org:+1",
            "https://exa mple.org",
            "https://example..org",
            "https://example.org.",
            "https://[::1",
            "https://[nope]",
            " https://example.org",
        ] {
            assert_eq!(WebOrigin::parse_header(value), None, "{value:?}");
        }
    }

    #[test]
    fn authorities_parse_hosts_and_optional_ports() {
        let parsed = |value: &str| {
            Authority::parse(value).map(|authority| (authority.host().to_owned(), authority.port()))
        };
        assert_eq!(parsed("127.0.0.1"), Some(("127.0.0.1".to_owned(), None)));
        assert_eq!(
            parsed("Laptop.Local:8787"),
            Some(("laptop.local".to_owned(), Some(8787)))
        );
        assert_eq!(parsed("[::1]:80"), Some(("[::1]".to_owned(), Some(80))));
        for rejected in ["", ":80", "host:", "host:0", "a@b", "::1", "[::1]x", "a b"] {
            assert_eq!(parsed(rejected), None, "{rejected:?}");
        }
    }
}
