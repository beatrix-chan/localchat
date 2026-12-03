//! The complete WebSocket upgrade header policy.
//!
//! Local mode checks the `Host` header count and syntax, then the `Host`
//! allowlist ([`host`](super::host)), then the `Origin` rule
//! ([`origin`](super::origin)). Hosted mode checks only the `Origin` rule.
//! [`check_upgrade`] is a pure function of the mode, the Public_Origin, the
//! configured host names, and the two headers.

use super::host::{check_host, HostRejection};
use super::origin::{check_origin, HeaderValue, OriginRejection};
use crate::config::{AllowedHostNames, DeploymentMode, WebOrigin};

/// Why an upgrade was refused. It never carries a header value, so it is
/// safe to record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum UpgradeRejection {
    /// Local mode refused the `Host` header.
    Host(HostRejection),
    /// The `Origin` header was refused.
    Origin(OriginRejection),
}

/// The configuration the upgrade policy reads.
#[derive(Clone, Copy, Debug)]
pub(crate) struct UpgradePolicy<'a> {
    /// The deployment mode.
    pub(crate) mode: DeploymentMode,
    /// The Public_Origin, if one is configured.
    pub(crate) public_origin: Option<&'a WebOrigin>,
    /// The names from `LOCALCHAT_ALLOWED_HOSTS`.
    pub(crate) allowed_hosts: &'a AllowedHostNames,
}

/// Decides whether an upgrade with these `Origin` and `Host` headers may
/// proceed under `policy`.
pub(crate) fn check_upgrade(
    policy: UpgradePolicy<'_>,
    origin: HeaderValue<'_>,
    host: HeaderValue<'_>,
) -> Result<(), UpgradeRejection> {
    if policy.mode == DeploymentMode::Local {
        check_host(policy.allowed_hosts, host).map_err(UpgradeRejection::Host)?;
    }
    check_origin(policy.mode, policy.public_origin, origin, host).map_err(UpgradeRejection::Origin)
}

#[cfg(test)]
mod tests {
    use super::{check_upgrade, UpgradePolicy, UpgradeRejection};
    use crate::config::{AllowedHostNames, DeploymentMode, WebOrigin};
    use crate::ws::host::HostRejection;
    use crate::ws::origin::{HeaderValue, OriginRejection};

    const RENDER: &str = "https://localchat-web.onrender.com";

    fn one(value: &str) -> HeaderValue<'_> {
        HeaderValue::One(value)
    }

    fn local(origin: HeaderValue<'_>, host: HeaderValue<'_>) -> Result<(), UpgradeRejection> {
        let none = AllowedHostNames::default();
        let policy = UpgradePolicy {
            mode: DeploymentMode::Local,
            public_origin: None,
            allowed_hosts: &none,
        };
        check_upgrade(policy, origin, host)
    }

    #[test]
    fn local_mode_refuses_a_rebound_name_even_when_same_origin() {
        let rebound = one("evil.example:8787");
        let not_allowed = Err(UpgradeRejection::Host(HostRejection::NotAllowed));
        assert_eq!(local(one("http://evil.example:8787"), rebound), not_allowed);
        assert_eq!(local(HeaderValue::Absent, rebound), not_allowed);
    }

    #[test]
    fn local_mode_checks_host_before_origin() {
        // A refused Host is reported even when the Origin is also refused.
        assert_eq!(
            local(one("null"), HeaderValue::Absent),
            Err(UpgradeRejection::Host(HostRejection::Missing))
        );
        assert_eq!(
            local(one("https://evil.example"), HeaderValue::Repeated),
            Err(UpgradeRejection::Host(HostRejection::Repeated))
        );
        assert_eq!(
            local(one("not an origin"), one("::1")),
            Err(UpgradeRejection::Host(HostRejection::Malformed))
        );
        // With an allowed Host, the Origin rule still applies.
        assert_eq!(
            local(one("https://evil.example"), one("127.0.0.1:8787")),
            Err(UpgradeRejection::Origin(OriginRejection::Mismatch))
        );
        assert_eq!(
            local(one("null"), one("localhost")),
            Err(UpgradeRejection::Origin(OriginRejection::Null))
        );
        assert_eq!(local(HeaderValue::Absent, one("[::1]:8787")), Ok(()));
        assert_eq!(
            local(one("http://localhost:8787"), one("LOCALHOST:8787")),
            Ok(())
        );
    }

    #[test]
    fn hosted_mode_ignores_the_host_allowlist() {
        let public = WebOrigin::parse_header(RENDER);
        let none = AllowedHostNames::default();
        let policy = UpgradePolicy {
            mode: DeploymentMode::Hosted,
            public_origin: public.as_ref(),
            allowed_hosts: &none,
        };
        for host in [
            one("localchat-web.onrender.com"),
            one("evil.example:8787"),
            one("not a host"),
            HeaderValue::Absent,
            HeaderValue::Repeated,
        ] {
            assert_eq!(check_upgrade(policy, one(RENDER), host), Ok(()), "{host:?}");
            assert_eq!(
                check_upgrade(policy, HeaderValue::Absent, host),
                Err(UpgradeRejection::Origin(OriginRejection::Missing)),
                "{host:?}"
            );
        }
    }
}
