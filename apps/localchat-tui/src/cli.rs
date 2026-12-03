//! Command-line interface and startup configuration.
//!
//! The PIN is never a command-line argument, because arguments can appear in
//! process lists and shell history. `join` only fills in the host address;
//! the PIN is typed in the interface.
//!
//! Server limits come from the shared `LOCALCHAT_*` environment variables.
//! `--bind` and `--port` take precedence over `LOCALCHAT_BIND_ADDR` and
//! `PORT`, and every value is validated by `skeleton-server` before the
//! interface starts.

use crate::endpoint::Endpoint;
use clap::{Parser, Subcommand};
use skeleton_core::{ConfigurationError, Realm};
use skeleton_server::config::{keys, DEFAULT_LOCAL_PORT};
use skeleton_server::ValidatedConfig;
use skeleton_tui::HostAddress;
use std::ffi::OsString;
use std::net::IpAddr;
use thiserror::Error;

/// The furthest chat times can be shifted from UTC, in minutes.
const MAX_UTC_OFFSET_MINUTES: i16 = 14 * 60;

/// LocalChat TUI: temporary chat for local network sessions.
#[derive(Debug, Parser)]
#[command(name = "localchat-tui", version)]
pub struct Cli {
    /// What to do after you confirm your display name.
    #[command(subcommand)]
    pub command: Option<Command>,

    /// IP address the local server listens on when you create a session.
    /// Defaults to 127.0.0.1, which only this device can reach; use 0.0.0.0
    /// or this device's LAN address to let others on your network join.
    #[arg(long, value_name = "IP", global = true)]
    pub bind: Option<IpAddr>,

    /// Port the local server listens on when you create a session
    /// [default: 8787].
    #[arg(long, value_name = "PORT", global = true, value_parser = clap::value_parser!(u16).range(1..))]
    pub port: Option<u16>,

    /// Show chat times at this offset from UTC, such as +02:00 or -05:30.
    /// Chat times are shown in UTC by default.
    #[arg(
        long,
        value_name = "OFFSET",
        global = true,
        allow_hyphen_values = true,
        value_parser = parse_utc_offset
    )]
    pub utc_offset: Option<i16>,
}

/// Subcommands that continue automatically once the display name is
/// confirmed.
#[derive(Clone, Debug, Eq, PartialEq, Subcommand)]
pub enum Command {
    /// Create a local network session right after you confirm your name.
    Create,
    /// Open Join session for HOST right after you confirm your name. You
    /// type the PIN in the app.
    Join {
        /// The host's address, such as 192.168.1.20:8787. The port defaults
        /// to 8787.
        #[arg(value_name = "HOST", value_parser = parse_host)]
        host: HostAddress,
    },
}

/// What the application does once the display name is confirmed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartupIntent {
    /// Create a local network session.
    Create,
    /// Open the Join session form for this host.
    Join(HostAddress),
}

impl Cli {
    /// Returns the action to continue with after the display name screen.
    #[must_use]
    pub fn intent(&self) -> Option<StartupIntent> {
        self.command.as_ref().map(|command| match command {
            Command::Create => StartupIntent::Create,
            Command::Join { host } => StartupIntent::Join(host.clone()),
        })
    }

    /// Returns the configuration keys the command line sets, with their
    /// values.
    #[must_use]
    pub fn config_overrides(&self) -> Vec<(&'static str, String)> {
        let mut overrides = Vec::new();
        if let Some(bind) = self.bind {
            overrides.push((keys::BIND_ADDR, bind.to_string()));
        }
        if let Some(port) = self.port {
            overrides.push((keys::PORT, port.to_string()));
        }
        overrides
    }
}

/// A configuration that cannot be used.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ConfigError {
    /// An environment variable is not valid UTF-8.
    #[error("invalid configuration value for {key}: expected valid UTF-8 text")]
    NotUnicode {
        /// The variable name.
        key: &'static str,
    },
    /// A value failed validation.
    #[error(transparent)]
    Invalid(#[from] ConfigurationError),
}

/// Validates the server configuration for local network sessions.
///
/// `overrides` come from the command line and take precedence over the
/// environment, read through `env`.
pub fn load_config(
    overrides: &[(&'static str, String)],
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<ValidatedConfig, ConfigError> {
    let overridden = |key: &str| overrides.iter().any(|(name, _)| *name == key);
    if let Some(key) = keys::ALL
        .iter()
        .copied()
        .find(|key| !overridden(key) && env(key).is_some_and(|value| value.to_str().is_none()))
    {
        return Err(ConfigError::NotUnicode { key });
    }
    let lookup = |key: &str| {
        overrides
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.clone())
            .or_else(|| env(key).and_then(|value| value.into_string().ok()))
    };
    Ok(ValidatedConfig::from_lookup(Realm::LocalNetwork, &lookup)?)
}

/// Parses `+HH:MM`, `-HH:MM`, `+HH`, `-HH`, `Z`, or `0` into minutes.
pub fn parse_utc_offset(value: &str) -> Result<i16, String> {
    const FORM: &str = "use +HH:MM or -HH:MM, such as +02:00 or -05:30";
    if value == "0" || value.eq_ignore_ascii_case("z") || value.eq_ignore_ascii_case("utc") {
        return Ok(0);
    }
    let (sign, rest) = if let Some(rest) = value.strip_prefix('+') {
        (1, rest)
    } else if let Some(rest) = value.strip_prefix('-') {
        (-1, rest)
    } else {
        return Err(FORM.to_owned());
    };
    let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "00"));
    let two_digits = |text: &str| {
        (text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| text.parse::<i16>().ok())
            .flatten()
    };
    let (Some(hours), Some(minutes)) = (two_digits(hours), two_digits(minutes)) else {
        return Err(FORM.to_owned());
    };
    let total = hours * 60 + minutes;
    if minutes >= 60 || total > MAX_UTC_OFFSET_MINUTES {
        return Err(format!("{FORM}, from -14:00 through +14:00"));
    }
    Ok(sign * total)
}

/// Validates a host address typed on the command line.
fn parse_host(value: &str) -> Result<HostAddress, String> {
    let host = HostAddress::parse(value).map_err(|error| error.to_string())?;
    Endpoint::parse(&host, DEFAULT_LOCAL_PORT).map_err(|error| error.to_string())?;
    Ok(host)
}

#[cfg(test)]
mod tests {
    use super::{load_config, parse_utc_offset, Cli, Command, ConfigError, StartupIntent};
    use clap::Parser;
    use skeleton_server::config::keys;
    use std::collections::HashMap;
    use std::error::Error;
    use std::ffi::OsString;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    type TestResult = Result<(), Box<dyn Error>>;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("localchat-tui").chain(args.iter().copied()))
    }

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), OsString::from(*value)))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn subcommands_become_startup_intents() -> TestResult {
        assert_eq!(parse(&[])?.intent(), None);
        assert_eq!(parse(&["create"])?.intent(), Some(StartupIntent::Create));
        let join = parse(&["join", "192.168.1.20:8787"])?;
        match join.intent() {
            Some(StartupIntent::Join(host)) => assert_eq!(host.as_str(), "192.168.1.20:8787"),
            other => return Err(format!("unexpected {other:?}").into()),
        }
        assert!(matches!(join.command, Some(Command::Join { .. })));
        Ok(())
    }

    #[test]
    fn invalid_hosts_ports_and_pins_are_refused() {
        assert!(parse(&["join"]).is_err());
        assert!(parse(&["join", "http://192.168.1.20"]).is_err());
        assert!(parse(&["join", "host:0"]).is_err());
        assert!(parse(&["--port", "0"]).is_err());
        assert!(parse(&["--port", "70000"]).is_err());
        assert!(parse(&["--bind", "not-an-ip"]).is_err());
        // There is no way to pass a PIN on the command line.
        assert!(parse(&["join", "host", "123456"]).is_err());
        assert!(parse(&["--pin", "123456"]).is_err());
        assert!(parse(&["discover"]).is_err());
    }

    #[test]
    fn utc_offsets_accept_signed_hours_and_minutes() {
        for (text, minutes) in [
            ("+02:00", 120),
            ("-05:30", -330),
            ("+14", 840),
            ("-00:45", -45),
            ("0", 0),
            ("Z", 0),
        ] {
            assert_eq!(parse_utc_offset(text), Ok(minutes), "{text}");
        }
        for text in ["2", "+2:00", "+02:60", "+15:00", "+02:5", "", "+", "abc"] {
            assert!(parse_utc_offset(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_negative_offset_is_read_as_a_value() -> TestResult {
        assert_eq!(parse(&["--utc-offset", "-05:30"])?.utc_offset, Some(-330));
        assert_eq!(
            parse(&["create", "--utc-offset=+01:00"])?.utc_offset,
            Some(60)
        );
        Ok(())
    }

    #[test]
    fn flags_take_precedence_over_the_environment() -> TestResult {
        let cli = parse(&["--bind", "0.0.0.0", "--port", "9000"])?;
        let overrides = cli.config_overrides();
        let environment = env(&[(keys::BIND_ADDR, "10.0.0.1"), (keys::PORT, "1234")]);
        let config = load_config(&overrides, &environment)?;
        assert_eq!(
            config.bind(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 9000)
        );

        let config = load_config(&[], &environment)?;
        assert_eq!(config.bind(), "10.0.0.1:1234".parse::<SocketAddr>()?);

        let defaults = load_config(&[], &env(&[]))?;
        assert_eq!(defaults.bind(), "127.0.0.1:8787".parse::<SocketAddr>()?);
        Ok(())
    }

    #[test]
    fn invalid_environment_values_stop_startup() {
        let hosted = load_config(&[], &env(&[(keys::ENV, "demo")]));
        assert!(matches!(hosted, Err(ConfigError::Invalid(_))));
        let blank = load_config(&[], &env(&[(keys::MAX_MESSAGES, "")]));
        assert!(matches!(blank, Err(ConfigError::Invalid(_))));
    }

    #[cfg(unix)]
    #[test]
    fn non_unicode_environment_values_are_named() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![0xff]);
        let lookup = move |key: &str| (key == keys::PORT).then(|| bad.clone());
        assert_eq!(
            load_config(&[], &lookup),
            Err(ConfigError::NotUnicode { key: keys::PORT })
        );
    }
}
