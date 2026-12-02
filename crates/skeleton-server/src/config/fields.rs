//! The raw configuration map and single-field parsers.
//!
//! Every parser names the field in its error and never echoes the supplied
//! value.

use super::defaults::{Setting, MAX_DURATION_SECS};
use super::{keys, DeploymentMode};
use skeleton_core::ConfigurationError;
use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::time::Duration;

pub(crate) const POSITIVE_INTEGER: &str = "a positive integer";
pub(crate) const SECONDS: &str = "a whole number of seconds from 1 through 2592000";
pub(crate) const BOOLEAN: &str = "true or false";

/// The values supplied for known configuration keys, before validation.
///
/// It deliberately has no `Debug` implementation, so raw values cannot reach
/// diagnostic output.
#[derive(Clone, Default, Eq, PartialEq)]
pub(crate) struct RawConfig {
    values: BTreeMap<&'static str, String>,
}

impl RawConfig {
    /// Reads every known key from `lookup`. Unknown keys are never requested.
    pub(crate) fn read(lookup: &dyn Fn(&str) -> Option<String>) -> Self {
        let values = keys::ALL
            .iter()
            .filter_map(|key| lookup(key).map(|value| (*key, value)))
            .collect();
        Self { values }
    }

    /// Returns the supplied value, or `None` when the key is absent.
    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }
}

/// Returns an `Invalid` error for `field`.
pub(crate) const fn invalid(field: &'static str, expected: &'static str) -> ConfigurationError {
    ConfigurationError::Invalid { field, expected }
}

/// Typed access to raw values with the built-in values of one mode.
#[derive(Clone, Copy)]
pub(crate) struct Fields<'a> {
    raw: &'a RawConfig,
    mode: DeploymentMode,
}

impl<'a> Fields<'a> {
    pub(crate) const fn new(raw: &'a RawConfig, mode: DeploymentMode) -> Self {
        Self { raw, mode }
    }

    pub(crate) const fn mode(&self) -> DeploymentMode {
        self.mode
    }

    pub(crate) fn get(&self, key: &str) -> Option<&'a str> {
        self.raw.get(key)
    }

    /// Reads a Boolean flag that defaults to `false`.
    pub(crate) fn flag(&self, key: &'static str) -> Result<bool, ConfigurationError> {
        match self.get(key) {
            None | Some("false") => Ok(false),
            Some("true") => Ok(true),
            Some(_) => Err(invalid(key, BOOLEAN)),
        }
    }

    /// Reads a positive security limit.
    ///
    /// An absent key takes the mode's built-in value. An empty value is a
    /// missing security limit rather than a request for the default, so a
    /// blanked setting fails closed.
    pub(crate) fn positive(&self, setting: Setting) -> Result<NonZeroU64, ConfigurationError> {
        let field = setting.key;
        match self.get(field) {
            None => NonZeroU64::new(setting.default_for(self.mode))
                .ok_or(invalid(field, POSITIVE_INTEGER)),
            Some("") => Err(ConfigurationError::MissingSecurityLimit { field }),
            Some(value) => parse_positive(value).ok_or(invalid(field, POSITIVE_INTEGER)),
        }
    }

    /// Reads a positive count.
    pub(crate) fn count(&self, setting: Setting) -> Result<NonZeroUsize, ConfigurationError> {
        let value = self.positive(setting)?;
        usize::try_from(value.get())
            .ok()
            .and_then(NonZeroUsize::new)
            .ok_or(invalid(setting.key, POSITIVE_INTEGER))
    }

    /// Reads a positive rate-limit burst.
    pub(crate) fn burst(&self, setting: Setting) -> Result<NonZeroU32, ConfigurationError> {
        let value = self.positive(setting)?;
        u32::try_from(value.get())
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or(invalid(setting.key, POSITIVE_INTEGER))
    }

    /// Reads a positive duration in whole seconds, at most 30 days.
    pub(crate) fn seconds(&self, setting: Setting) -> Result<Duration, ConfigurationError> {
        match self.positive(setting) {
            Ok(value) if value.get() <= MAX_DURATION_SECS => Ok(Duration::from_secs(value.get())),
            Ok(_) | Err(ConfigurationError::Invalid { .. }) => Err(invalid(setting.key, SECONDS)),
            Err(missing) => Err(missing),
        }
    }
}

/// Parses a TCP port from 1 through 65535 made only of ASCII digits.
pub(crate) fn parse_port(value: &str) -> Option<u16> {
    parse_positive(value).and_then(|port| u16::try_from(port.get()).ok())
}

/// Parses a positive decimal integer made only of ASCII digits.
fn parse_positive(value: &str) -> Option<NonZeroU64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse::<u64>().ok().and_then(NonZeroU64::new)
}

#[cfg(test)]
mod tests {
    use super::{parse_port, parse_positive};

    #[test]
    fn ports_range_from_1_through_65535() {
        assert_eq!(parse_port("1"), Some(1));
        assert_eq!(parse_port("8787"), Some(8787));
        assert_eq!(parse_port("65535"), Some(65535));
        for rejected in ["", "0", "65536", "-1", "+80", "80 ", "http"] {
            assert_eq!(parse_port(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn positive_integers_are_plain_ascii_digits() {
        assert_eq!(parse_positive("1").map(|value| value.get()), Some(1));
        assert_eq!(parse_positive("0042").map(|value| value.get()), Some(42));
        for rejected in ["", "0", "000", "+1", "-1", " 1", "1 ", "1.0", "1e3", "١"] {
            assert_eq!(parse_positive(rejected), None, "{rejected:?}");
        }
        assert_eq!(parse_positive("18446744073709551616"), None);
    }
}
