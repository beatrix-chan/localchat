//! The local-mode WebSocket upgrade `Host` allowlist.
//!
//! The same-origin `Origin` rule alone does not stop DNS rebinding. An
//! attacker serves a page from a name they control, such as
//! `evil.example`, then points that name at a LAN host's address. The page
//! is then same-origin with itself: the browser sends
//! `Origin: http://evil.example:8787` with `Host: evil.example:8787`, which
//! passes the `Origin` comparison. Requiring the `Host` to be an IP literal,
//! `localhost`, or a name the operator listed refuses that request, because
//! the attacker's name is none of those.
//!
//! In local mode every upgrade, with or without an `Origin`, must carry
//! exactly one `Host` header of the form `host[:port]`, where a port is 1
//! to 5 decimal digits from 1 through 65535. Only the host part is checked;
//! any port is accepted. The host must be:
//!
//! - an IPv4 address in dotted-decimal form;
//! - a bracketed IPv6 address, such as `[::1]` (an unbracketed IPv6 value
//!   is malformed);
//! - exactly `localhost`, compared case-insensitively, so `foo.localhost`
//!   and `localhost.` are refused; or
//! - a name listed in `LOCALCHAT_ALLOWED_HOSTS`, compared case-insensitively.
//!
//! Hosted mode does not apply this check.

use super::origin::HeaderValue;
use crate::config::origin::Authority;
use crate::config::AllowedHostNames;
use std::net::Ipv4Addr;

/// The one host name allowed without configuration.
const LOCALHOST: &str = "localhost";

/// The most digits a `Host` port may have.
const MAX_PORT_DIGITS: usize = 5;

/// Why a local-mode upgrade was refused for its `Host` header. It never
/// carries the header value, so it is safe to record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HostRejection {
    /// The request has no `Host` header.
    Missing,
    /// The request has more than one `Host` header.
    Repeated,
    /// The `Host` header is not `host[:port]`.
    Malformed,
    /// The host is not an IP literal, `localhost`, or a configured name.
    NotAllowed,
}

impl HostRejection {
    /// Returns the stable diagnostic label.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Repeated => "repeated",
            Self::Malformed => "malformed",
            Self::NotAllowed => "not_allowed",
        }
    }
}

/// Decides whether a local-mode upgrade's `Host` header names an
/// Allowed_Host.
pub(crate) fn check_host(
    allowed: &AllowedHostNames,
    host: HeaderValue<'_>,
) -> Result<(), HostRejection> {
    let value = match host {
        HeaderValue::Absent => return Err(HostRejection::Missing),
        HeaderValue::Repeated => return Err(HostRejection::Repeated),
        HeaderValue::One(value) => value,
    };
    if port_digits(value) > MAX_PORT_DIGITS {
        return Err(HostRejection::Malformed);
    }
    let authority = Authority::parse(value).ok_or(HostRejection::Malformed)?;
    let host = authority.host();
    // `Authority` lowercases names and accepts IPv6 only in brackets.
    let is_allowed = host.starts_with('[')
        || host.parse::<Ipv4Addr>().is_ok()
        || host == LOCALHOST
        || allowed.contains(host);
    if is_allowed {
        Ok(())
    } else {
        Err(HostRejection::NotAllowed)
    }
}

/// Returns the length of the text after the port separator of a
/// `host[:port]` value, or zero when it names no port.
fn port_digits(value: &str) -> usize {
    let after_host = match value.strip_prefix('[') {
        Some(bracketed) => bracketed.split_once(']').map_or("", |(_, rest)| rest),
        None => value.find(':').map_or("", |at| &value[at..]),
    };
    after_host.strip_prefix(':').map_or(0, str::len)
}

#[cfg(test)]
mod tests {
    use super::{check_host, HostRejection};
    use crate::config::{keys, AllowedHostNames, ValidatedConfig};
    use crate::ws::origin::HeaderValue;
    use skeleton_core::Realm;
    use std::error::Error;

    fn allowed(value: &str) -> Result<AllowedHostNames, Box<dyn Error>> {
        let value = value.to_owned();
        let config = ValidatedConfig::from_lookup(Realm::LocalNetwork, &|key| {
            (key == keys::ALLOWED_HOSTS).then(|| value.clone())
        })?;
        Ok(config.allowed_hosts().clone())
    }

    fn check(list: &AllowedHostNames, host: &str) -> Result<(), HostRejection> {
        check_host(list, HeaderValue::One(host))
    }

    #[test]
    fn ip_literals_and_localhost_are_always_allowed() -> Result<(), Box<dyn Error>> {
        let none = allowed("")?;
        for host in [
            "127.0.0.1",
            "127.0.0.1:8787",
            "192.168.1.42:65535",
            "10.0.0.1:1",
            "[::1]",
            "[::1]:8787",
            "[fe80::1]:8787",
            "[0:0::1]",
            "localhost",
            "localhost:8787",
            "LocalHost:8787",
            "LOCALHOST",
        ] {
            assert_eq!(check(&none, host), Ok(()), "{host}");
        }
        Ok(())
    }

    #[test]
    fn configured_names_are_allowed_case_insensitively() -> Result<(), Box<dyn Error>> {
        let list = allowed("Laptop.Local, my-host")?;
        for host in [
            "laptop.local",
            "LAPTOP.local:8787",
            "my-host:9000",
            "MY-HOST",
        ] {
            assert_eq!(check(&list, host), Ok(()), "{host}");
        }
        for host in ["laptop", "other.local", "laptop.local.evil.example"] {
            assert_eq!(check(&list, host), Err(HostRejection::NotAllowed), "{host}");
        }
        Ok(())
    }

    #[test]
    fn other_names_are_refused() -> Result<(), Box<dyn Error>> {
        let none = allowed("")?;
        for host in [
            "evil.example:8787",
            "evil.example",
            "foo.localhost",
            "localhost.localdomain",
            "laptop.local:8787",
            "127.1",
            "01.2.3.4",
            "1.2.3.4.5",
        ] {
            assert_eq!(check(&none, host), Err(HostRejection::NotAllowed), "{host}");
        }
        Ok(())
    }

    #[test]
    fn missing_repeated_and_malformed_hosts_are_refused() -> Result<(), Box<dyn Error>> {
        let list = allowed("laptop.local")?;
        assert_eq!(
            check_host(&list, HeaderValue::Absent),
            Err(HostRejection::Missing)
        );
        assert_eq!(
            check_host(&list, HeaderValue::Repeated),
            Err(HostRejection::Repeated)
        );
        for host in [
            "",
            "localhost.",
            "laptop.local.",
            "::1",
            "fe80::1",
            "[::1",
            "[nope]:80",
            "[::1]x",
            "127.0.0.1:",
            "127.0.0.1:0",
            "127.0.0.1:65536",
            "127.0.0.1:008787",
            "[::1]:008787",
            "127.0.0.1:+80",
            "127.0.0.1:80:80",
            "user@127.0.0.1",
            "http://127.0.0.1",
            "127.0.0.1/path",
            "127.0.0.1 8787",
            "*.local",
        ] {
            assert_eq!(
                check(&list, host),
                Err(HostRejection::Malformed),
                "{host:?}"
            );
        }
        Ok(())
    }
}
