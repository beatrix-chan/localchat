//! The validated public base URL.

use super::fields::invalid;
use super::keys;
use super::origin::{split_url, Authority, Scheme, WebOrigin};
use skeleton_core::ConfigurationError;
use std::fmt;

/// The longest accepted public URL, in bytes.
pub const MAX_PUBLIC_URL_BYTES: usize = 2048;

const EXPECTED: &str =
    "an http or https base URL with a host, optional port and path, and no credentials, query, or fragment";

/// The externally reachable base URL of a server.
///
/// Browser clients never use it as a request base; they derive HTTP and
/// WebSocket endpoints from the page origin. Its [`origin`](Self::origin),
/// the Public_Origin, is the only `Origin` a hosted-mode server accepts on a
/// WebSocket upgrade.
///
/// A valid URL uses the `http` or `https` scheme, names a host with an
/// optional port, and has an optional path of visible ASCII characters. It
/// has no user information, query, or fragment, so it cannot carry
/// credentials.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct PublicUrl {
    url: String,
    origin: WebOrigin,
}

impl PublicUrl {
    /// Validates a public base URL and derives its origin.
    ///
    /// Errors name `LOCALCHAT_PUBLIC_URL` and never include the value.
    pub fn parse(value: &str) -> Result<Self, ConfigurationError> {
        let origin = (value.len() <= MAX_PUBLIC_URL_BYTES)
            .then(|| parse_origin(value))
            .flatten()
            .ok_or(invalid(keys::PUBLIC_URL, EXPECTED))?;
        Ok(Self {
            url: value.to_owned(),
            origin,
        })
    }

    /// Returns the URL as supplied.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.url
    }

    /// Returns whether the URL uses the `https` scheme.
    #[must_use]
    pub fn is_https(&self) -> bool {
        self.origin.scheme() == Scheme::Https
    }

    /// Returns the Public_Origin: the URL's scheme, lowercase host, and
    /// port with the scheme default applied. The path is ignored.
    #[must_use]
    pub const fn origin(&self) -> &WebOrigin {
        &self.origin
    }
}

impl fmt::Display for PublicUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.url)
    }
}

/// Returns the origin of a valid base URL, or `None` when it is invalid.
fn parse_origin(value: &str) -> Option<WebOrigin> {
    let (scheme, authority, path) = split_url(value)?;
    if !path.bytes().all(is_path_byte) {
        return None;
    }
    Authority::parse(authority).map(|authority| WebOrigin::new(scheme, authority))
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
    fn the_public_origin_drops_the_path_and_normalizes_host_and_port() {
        for (url, origin, port) in [
            (
                "https://localchat-web.onrender.com",
                "https://localchat-web.onrender.com",
                443,
            ),
            (
                "https://LocalChat.Example.org:443/chat/",
                "https://localchat.example.org",
                443,
            ),
            (
                "https://example.org:8443/a",
                "https://example.org:8443",
                8443,
            ),
            (
                "http://192.168.1.42:8787/",
                "http://192.168.1.42:8787",
                8787,
            ),
            ("http://[::1]:80", "http://[::1]", 80),
        ] {
            let parsed = PublicUrl::parse(url);
            assert_eq!(
                parsed
                    .as_ref()
                    .map(|url| (url.origin().to_string(), url.origin().port())),
                Ok((origin.to_owned(), port)),
                "{url}"
            );
        }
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
