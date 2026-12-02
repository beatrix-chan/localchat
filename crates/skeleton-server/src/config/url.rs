//! The validated public base URL.

use super::fields::invalid;
use super::keys;
use skeleton_core::ConfigurationError;
use std::fmt;
use std::net::Ipv6Addr;

/// The longest accepted public URL, in bytes.
pub const MAX_PUBLIC_URL_BYTES: usize = 2048;

const EXPECTED: &str =
    "an http or https base URL with a host, optional port and path, and no credentials, query, or fragment";

/// The externally reachable base URL of a server.
///
/// The URL is deployment metadata, such as the Render service URL. Browser
/// clients never use it as a request base; they derive HTTP and WebSocket
/// endpoints from the page origin.
///
/// A valid URL uses the `http` or `https` scheme, names a host with an
/// optional port, and has an optional path of visible ASCII characters. It
/// has no user information, query, or fragment, so it cannot carry
/// credentials.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct PublicUrl(String);

impl PublicUrl {
    /// Validates a public base URL.
    ///
    /// Errors name `LOCALCHAT_PUBLIC_URL` and never include the value.
    pub fn parse(value: &str) -> Result<Self, ConfigurationError> {
        if value.len() > MAX_PUBLIC_URL_BYTES || !is_valid(value) {
            return Err(invalid(keys::PUBLIC_URL, EXPECTED));
        }
        Ok(Self(value.to_owned()))
    }

    /// Returns the URL as supplied.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns whether the URL uses the `https` scheme.
    #[must_use]
    pub fn is_https(&self) -> bool {
        self.0.starts_with("https://")
    }
}

impl fmt::Display for PublicUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

fn is_valid(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    is_valid_authority(authority) && path.bytes().all(is_path_byte)
}

/// Accepts `host` or `host:port`, where `host` is a DNS name, an IPv4
/// address, or a bracketed IPv6 address.
fn is_valid_authority(authority: &str) -> bool {
    if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((address, port)) = bracketed.split_once(']') else {
            return false;
        };
        return address.parse::<Ipv6Addr>().is_ok() && is_valid_port_suffix(port);
    }
    let (host, port) = authority
        .find(':')
        .map_or((authority, ""), |at| authority.split_at(at));
    is_valid_host(host) && is_valid_port_suffix(port)
}

/// Accepts an empty suffix or `:` followed by a port from 1 through 65535.
fn is_valid_port_suffix(suffix: &str) -> bool {
    if suffix.is_empty() {
        return true;
    }
    suffix.strip_prefix(':').is_some_and(|port| {
        !port.is_empty()
            && port.bytes().all(|byte| byte.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|port| port != 0)
    })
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

/// Visible ASCII other than the query and fragment delimiters.
const fn is_path_byte(byte: u8) -> bool {
    byte.is_ascii_graphic() && byte != b'?' && byte != b'#'
}

#[cfg(test)]
mod tests {
    use super::{PublicUrl, MAX_PUBLIC_URL_BYTES};

    #[test]
    fn accepts_http_and_https_base_urls() {
        for accepted in [
            "https://localchat-web.onrender.com",
            "https://localchat-web.onrender.com/",
            "https://example.org/chat/base",
            "http://192.168.1.42:8787",
            "http://[::1]:8787/",
            "https://[2001:db8::1]",
        ] {
            let url = PublicUrl::parse(accepted);
            assert_eq!(
                url.as_ref().map(PublicUrl::as_str),
                Ok(accepted),
                "{accepted}"
            );
        }
        assert_eq!(
            PublicUrl::parse("https://example.org").map(|url| url.is_https()),
            Ok(true)
        );
        assert_eq!(
            PublicUrl::parse("http://example.org").map(|url| url.is_https()),
            Ok(false)
        );
    }

    #[test]
    fn rejects_malformed_or_credential_bearing_urls() {
        let too_long = format!("https://example.org/{}", "a".repeat(MAX_PUBLIC_URL_BYTES));
        for rejected in [
            "",
            "example.org",
            "ftp://example.org",
            "HTTPS://example.org",
            "https://",
            "https:///path",
            "https://user:secret@example.org",
            "https://example.org?token=secret",
            "https://example.org/#fragment",
            "https://example.org/a b",
            "https://exa mple.org",
            "https://example..org",
            "https://-example.org",
            "https://example.org:",
            "https://example.org:0",
            "https://example.org:65536",
            "https://example.org:+80",
            "https://[::1",
            "https://[not-ipv6]",
            "https://example.org/\u{e9}",
            too_long.as_str(),
        ] {
            assert!(PublicUrl::parse(rejected).is_err(), "{rejected:?}");
        }
    }
}
