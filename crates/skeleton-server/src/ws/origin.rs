//! The WebSocket upgrade `Origin` policy.
//!
//! A browser attaches the page's origin to every WebSocket upgrade, so the
//! server can refuse upgrades started by pages it does not serve. Terminal
//! clients send no `Origin`. The rule depends on the deployment mode, not
//! on the product realm:
//!
//! - **Local mode** accepts an upgrade with no `Origin`, or with an
//!   `Origin` whose host and port equal the `Host` header's host and port.
//!   Hosts compare case-insensitively. An absent port takes the default of
//!   the `Origin` scheme (`80` for `http`, `443` for `https`) on both sides.
//!   Schemes are not compared, because a proxy may have terminated TLS. A
//!   missing, repeated, or malformed `Host` header fails the comparison.
//! - **Hosted mode** accepts only an `Origin` equal to the Public_Origin
//!   derived from `LOCALCHAT_PUBLIC_URL`. A missing `Origin` is refused.
//!
//! In both modes the opaque origin `null`, a malformed value, and a
//! repeated `Origin` header are refused.
//!
//! [`check_origin`] is a pure function of the mode, the Public_Origin, and
//! the two headers. In local mode it runs only after the `Host` allowlist
//! in [`host`](super::host) passed; [`policy`](super::policy) combines
//! the two. The routes apply the policy before admission, so a refused
//! upgrade spends no rate-limit budget and starts no tracked task.

use crate::config::origin::Authority;
use crate::config::{DeploymentMode, WebOrigin};
use rocket::http::HeaderMap;

/// The literal value browsers send for an opaque origin.
const NULL_ORIGIN: &str = "null";

/// One request header as the policy sees it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HeaderValue<'a> {
    /// The request has no such header.
    Absent,
    /// The request has exactly one such header.
    One(&'a str),
    /// The request repeats the header, which the policy never trusts.
    Repeated,
}

impl<'a> HeaderValue<'a> {
    /// Reads the header `name` from `headers`.
    pub(crate) fn of(headers: &'a HeaderMap<'_>, name: &str) -> Self {
        let mut values = headers.get(name);
        match (values.next(), values.next()) {
            (None, _) => Self::Absent,
            (Some(value), None) => Self::One(value),
            (Some(_), Some(_)) => Self::Repeated,
        }
    }
}

/// Why an upgrade was refused. It never carries the header value, so it is
/// safe to record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OriginRejection {
    /// Hosted mode received no `Origin`.
    Missing,
    /// The `Origin` was the opaque origin `null`.
    Null,
    /// The `Origin` was not a `scheme://host[:port]` origin, or was
    /// repeated.
    Malformed,
    /// The `Origin` named another site.
    Mismatch,
}

impl OriginRejection {
    /// Returns the stable diagnostic label.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Null => "null",
            Self::Malformed => "malformed",
            Self::Mismatch => "mismatch",
        }
    }
}

/// Decides whether an upgrade with these `Origin` and `Host` headers may
/// proceed in `mode`.
///
/// `public_origin` is the configured Public_Origin. Validated hosted
/// configurations always have one; without it hosted mode refuses every
/// `Origin`.
pub(crate) fn check_origin(
    mode: DeploymentMode,
    public_origin: Option<&WebOrigin>,
    origin: HeaderValue<'_>,
    host: HeaderValue<'_>,
) -> Result<(), OriginRejection> {
    let value = match origin {
        HeaderValue::Absent => {
            return match mode {
                DeploymentMode::Local => Ok(()),
                DeploymentMode::Hosted => Err(OriginRejection::Missing),
            }
        }
        HeaderValue::Repeated => return Err(OriginRejection::Malformed),
        HeaderValue::One(value) => value,
    };
    if value == NULL_ORIGIN {
        return Err(OriginRejection::Null);
    }
    let origin = WebOrigin::parse_header(value).ok_or(OriginRejection::Malformed)?;
    let allowed = match mode {
        DeploymentMode::Local => is_same_origin(&origin, host),
        DeploymentMode::Hosted => public_origin == Some(&origin),
    };
    if allowed {
        Ok(())
    } else {
        Err(OriginRejection::Mismatch)
    }
}

/// Returns whether `origin` names the host and port in the `Host` header.
fn is_same_origin(origin: &WebOrigin, host: HeaderValue<'_>) -> bool {
    let HeaderValue::One(host) = host else {
        return false;
    };
    Authority::parse(host).is_some_and(|authority| {
        authority.host() == origin.host()
            && authority.port().unwrap_or(origin.scheme().default_port()) == origin.port()
    })
}

#[cfg(test)]
mod tests {
    use super::{check_origin, HeaderValue, OriginRejection};
    use crate::config::{DeploymentMode, WebOrigin};
    use rocket::http::{Header, HeaderMap};

    const LOCAL: DeploymentMode = DeploymentMode::Local;
    const HOSTED: DeploymentMode = DeploymentMode::Hosted;
    const RENDER: &str = "https://localchat-web.onrender.com";

    fn one(value: &str) -> HeaderValue<'_> {
        HeaderValue::One(value)
    }

    fn local(origin: HeaderValue<'_>, host: HeaderValue<'_>) -> Result<(), OriginRejection> {
        check_origin(LOCAL, None, origin, host)
    }

    fn hosted(origin: HeaderValue<'_>) -> Result<(), OriginRejection> {
        let public = WebOrigin::parse_header(RENDER);
        check_origin(
            HOSTED,
            public.as_ref(),
            origin,
            one("localchat-web.onrender.com"),
        )
    }

    #[test]
    fn local_mode_accepts_a_missing_or_same_origin_origin() {
        assert_eq!(local(HeaderValue::Absent, HeaderValue::Absent), Ok(()));
        for (origin, host) in [
            ("http://127.0.0.1:8787", "127.0.0.1:8787"),
            ("http://192.168.1.42:8787", "192.168.1.42:8787"),
            ("http://Laptop.Local:8787", "laptop.local:8787"),
            ("http://laptop.local:8787", "LAPTOP.local:8787"),
            ("http://example.org", "example.org"),
            ("http://example.org:80", "example.org"),
            ("http://example.org", "example.org:80"),
            ("https://example.org", "example.org"),
            ("https://example.org", "example.org:443"),
            // A proxy that terminated TLS forwards an https origin to an
            // http listener; schemes are not compared.
            ("https://example.org:8443", "example.org:8443"),
            ("http://[::1]:8787", "[0:0::1]:8787"),
        ] {
            assert_eq!(local(one(origin), one(host)), Ok(()), "{origin} {host}");
        }
    }

    #[test]
    fn local_mode_refuses_cross_site_null_and_malformed_origins() {
        let host = one("127.0.0.1:8787");
        for (origin, rejection) in [
            ("https://evil.example", OriginRejection::Mismatch),
            ("http://127.0.0.1:8788", OriginRejection::Mismatch),
            ("http://127.0.0.1", OriginRejection::Mismatch),
            ("http://localhost:8787", OriginRejection::Mismatch),
            ("null", OriginRejection::Null),
            ("", OriginRejection::Malformed),
            ("NULL", OriginRejection::Malformed),
            ("http://127.0.0.1:8787/", OriginRejection::Malformed),
            ("file://", OriginRejection::Malformed),
            ("127.0.0.1:8787", OriginRejection::Malformed),
        ] {
            assert_eq!(local(one(origin), host), Err(rejection), "{origin:?}");
        }
        // A default port on one side must match the other side's port.
        assert_eq!(
            local(one("https://example.org"), one("example.org:80")),
            Err(OriginRejection::Mismatch)
        );
        assert_eq!(
            local(HeaderValue::Repeated, host),
            Err(OriginRejection::Malformed)
        );
    }

    #[test]
    fn local_mode_fails_closed_without_a_usable_host_header() {
        let origin = one("http://127.0.0.1:8787");
        for host in [
            HeaderValue::Absent,
            HeaderValue::Repeated,
            one(""),
            one("127.0.0.1:"),
            one("user@127.0.0.1:8787"),
            one("http://127.0.0.1:8787"),
        ] {
            assert_eq!(
                local(origin, host),
                Err(OriginRejection::Mismatch),
                "{host:?}"
            );
        }
        // Without an Origin there is nothing to compare, so Host is unused.
        assert_eq!(local(HeaderValue::Absent, one("")), Ok(()));
    }

    #[test]
    fn hosted_mode_accepts_only_the_public_origin() {
        for accepted in [
            RENDER,
            "https://LocalChat-Web.onrender.com",
            "https://localchat-web.onrender.com:443",
        ] {
            assert_eq!(hosted(one(accepted)), Ok(()), "{accepted}");
        }
        for (origin, rejection) in [
            (HeaderValue::Absent, OriginRejection::Missing),
            (one("null"), OriginRejection::Null),
            (one("https://evil.example"), OriginRejection::Mismatch),
            (
                one("http://localchat-web.onrender.com"),
                OriginRejection::Mismatch,
            ),
            (
                one("https://localchat-web.onrender.com:8443"),
                OriginRejection::Mismatch,
            ),
            (
                one("https://localchat-web.onrender.com.evil.example"),
                OriginRejection::Mismatch,
            ),
            (
                one("https://localchat-web.onrender.com/"),
                OriginRejection::Malformed,
            ),
            (one("not an origin"), OriginRejection::Malformed),
            (HeaderValue::Repeated, OriginRejection::Malformed),
        ] {
            assert_eq!(hosted(origin), Err(rejection), "{origin:?}");
        }
        // Same-origin with Host is not enough in hosted mode.
        let public = WebOrigin::parse_header(RENDER);
        assert_eq!(
            check_origin(
                HOSTED,
                public.as_ref(),
                one("https://other.example"),
                one("other.example")
            ),
            Err(OriginRejection::Mismatch)
        );
        // Without a Public_Origin, hosted mode refuses every Origin.
        assert_eq!(
            check_origin(HOSTED, None, one(RENDER), one("localchat-web.onrender.com")),
            Err(OriginRejection::Mismatch)
        );
    }

    #[test]
    fn header_values_distinguish_absent_single_and_repeated_headers() {
        let mut headers = HeaderMap::new();
        assert_eq!(HeaderValue::of(&headers, "Origin"), HeaderValue::Absent);
        headers.add(Header::new("Origin", "http://a.example"));
        assert_eq!(
            HeaderValue::of(&headers, "origin"),
            HeaderValue::One("http://a.example")
        );
        headers.add(Header::new("Origin", "http://b.example"));
        assert_eq!(HeaderValue::of(&headers, "Origin"), HeaderValue::Repeated);
    }
}
