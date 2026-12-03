//! The validated `LOCALCHAT_ALLOWED_HOSTS` list.
//!
//! In local mode a WebSocket upgrade must carry a `Host` header whose host
//! is an IP literal, `localhost`, or one of these names. The list exists so
//! that a server reached by a LAN host name, such as `laptop.local`, can
//! accept it without accepting every name: DNS rebinding works by pointing
//! an attacker's own name at a LAN address, and that name is never listed.

use super::fields::invalid;
use super::{keys, DeploymentMode};
use skeleton_core::ConfigurationError;
use std::collections::BTreeSet;
use std::net::Ipv4Addr;

/// The most entries `LOCALCHAT_ALLOWED_HOSTS` may list.
pub const MAX_ALLOWED_HOSTS: usize = 32;

/// The longest accepted host name, in bytes.
const MAX_NAME_BYTES: usize = 253;

/// The longest accepted host-name label, in bytes.
const MAX_LABEL_BYTES: usize = 63;

const EXPECTED: &str = "a comma-separated list of at most 32 DNS host names, each made of letter, \
     digit, and hyphen labels, with no port, scheme, path, wildcard, IP address, or trailing dot";
const HOSTED: &str = "unset or blank in hosted mode";

/// Host names an operator allows in local-mode `Host` headers, lowercased.
///
/// IP literals and `localhost` are always allowed and are not stored here.
/// Hosted mode always has an empty list.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AllowedHostNames {
    names: BTreeSet<String>,
}

impl AllowedHostNames {
    /// Validates the raw `LOCALCHAT_ALLOWED_HOSTS` value for `mode`.
    ///
    /// An absent, empty, or whitespace-only value is an empty list. Errors
    /// name `LOCALCHAT_ALLOWED_HOSTS` and never include the value or the
    /// offending entry.
    pub(crate) fn parse(
        value: Option<&str>,
        mode: DeploymentMode,
    ) -> Result<Self, ConfigurationError> {
        let Some(value) = value.filter(|value| !value.trim().is_empty()) else {
            return Ok(Self::default());
        };
        if mode == DeploymentMode::Hosted {
            return Err(invalid(keys::ALLOWED_HOSTS, HOSTED));
        }
        let entries: Vec<&str> = value.split(',').map(str::trim).collect();
        if entries.len() > MAX_ALLOWED_HOSTS {
            return Err(invalid(keys::ALLOWED_HOSTS, EXPECTED));
        }
        entries
            .into_iter()
            .map(|entry| {
                is_host_name(entry)
                    .then(|| entry.to_ascii_lowercase())
                    .ok_or(invalid(keys::ALLOWED_HOSTS, EXPECTED))
            })
            .collect::<Result<BTreeSet<_>, _>>()
            .map(|names| Self { names })
    }

    /// Returns whether `host`, a lowercase host without a port, is listed.
    #[must_use]
    pub fn contains(&self, host: &str) -> bool {
        self.names.contains(host)
    }

    /// Returns the listed names in ascending order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    /// Returns how many distinct names are listed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Returns whether no name is listed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// Returns whether `entry` is a DNS host name: dot-separated labels of
/// ASCII letters, digits, and inner hyphens, each at most 63 bytes, at most
/// 253 bytes in all, that is not an IP address.
///
/// A port, scheme, path, wildcard, bracketed or bare IPv6 address, or
/// trailing dot all fail the label rule. A dotted IPv4 address passes it, so
/// it is refused separately, together with any name whose last label is a
/// number (`127.1`, `10.0x1`): URL parsers read such a name as an IPv4
/// address.
fn is_host_name(entry: &str) -> bool {
    let labels_valid = !entry.is_empty()
        && entry.len() <= MAX_NAME_BYTES
        && entry.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= MAX_LABEL_BYTES
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    labels_valid && entry.parse::<Ipv4Addr>().is_err() && !ends_in_number(entry)
}

/// Returns whether the last label of `name` is decimal digits, or `0x`
/// followed by hexadecimal digits.
fn ends_in_number(name: &str) -> bool {
    let last = name.rsplit('.').next().unwrap_or(name);
    let hex = last
        .strip_prefix("0x")
        .or_else(|| last.strip_prefix("0X"))
        .is_some_and(|digits| digits.bytes().all(|byte| byte.is_ascii_hexdigit()));
    hex || last.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::{AllowedHostNames, MAX_ALLOWED_HOSTS};
    use crate::config::{keys, DeploymentMode};
    use skeleton_core::ConfigurationError;

    fn local(value: &str) -> Result<AllowedHostNames, ConfigurationError> {
        AllowedHostNames::parse(Some(value), DeploymentMode::Local)
    }

    fn names(value: &str) -> Result<Vec<String>, ConfigurationError> {
        local(value).map(|list| list.iter().map(str::to_owned).collect())
    }

    #[test]
    fn blank_values_allow_no_extra_names() {
        for mode in [DeploymentMode::Local, DeploymentMode::Hosted] {
            for value in [None, Some(""), Some("   "), Some(" \t ")] {
                let parsed = AllowedHostNames::parse(value, mode);
                assert!(
                    parsed.as_ref().is_ok_and(AllowedHostNames::is_empty),
                    "{mode:?} {value:?}"
                );
            }
        }
    }

    #[test]
    fn entries_are_trimmed_lowercased_and_deduplicated() {
        assert_eq!(
            names(" Laptop.Local , my-host,MY-HOST ,a1.example "),
            Ok(vec![
                "a1.example".to_owned(),
                "laptop.local".to_owned(),
                "my-host".to_owned(),
            ])
        );
        let label = "a".repeat(63);
        let longest = format!("{label}.{label}.{label}.{}", "b".repeat(61));
        assert_eq!(longest.len(), 253);
        assert_eq!(names(&longest), Ok(vec![longest.clone()]));
        assert_eq!(names("1password.example").map(|n| n.len()), Ok(1));
        let full = vec!["h"; MAX_ALLOWED_HOSTS].join(",");
        assert_eq!(local(&full).map(|list| list.len()), Ok(1));
        assert!(local("laptop.local").is_ok_and(|list| list.contains("laptop.local")));
    }

    #[test]
    fn malformed_entries_and_lists_are_rejected_by_field() {
        let long_label = format!("{}.example", "a".repeat(64));
        let label = "a".repeat(63);
        let long_name = format!("{label}.{label}.{label}.{}", "b".repeat(62));
        let too_many = vec!["h"; MAX_ALLOWED_HOSTS + 1].join(",");
        for value in [
            ",",
            "laptop.local,",
            "a,,b",
            "laptop.local:8787",
            "http://laptop.local",
            "laptop.local/path",
            "*.example",
            "*",
            "192.168.1.42",
            "127.0.0.1",
            "127.1",
            "host.0x7f",
            "[::1]",
            "::1",
            "laptop.local.",
            "-laptop.local",
            "laptop-.local",
            "lap top.local",
            "laptop..local",
            "h_st.example",
            "caf\u{e9}.example",
            long_label.as_str(),
            long_name.as_str(),
            too_many.as_str(),
        ] {
            assert_eq!(
                local(value),
                Err(ConfigurationError::Invalid {
                    field: keys::ALLOWED_HOSTS,
                    expected: super::EXPECTED,
                }),
                "{value:?}"
            );
        }
    }

    #[test]
    fn hosted_mode_refuses_any_listed_name() {
        for value in ["laptop.local", " x ", ","] {
            let parsed = AllowedHostNames::parse(Some(value), DeploymentMode::Hosted);
            assert_eq!(
                parsed,
                Err(ConfigurationError::Invalid {
                    field: keys::ALLOWED_HOSTS,
                    expected: super::HOSTED,
                }),
                "{value:?}"
            );
        }
    }
}
