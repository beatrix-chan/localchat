//! Validated environment configuration.
//!
//! Configuration is read from a key/value lookup into a raw map, then
//! validated into a [`ValidatedConfig`] before any listener starts. A
//! failure returns one [`ConfigurationError`] that names the offending key
//! and its accepted form but never the supplied value. Keys are checked in a
//! fixed order, so the same input always reports the same error.
//!
//! [`ValidatedConfig::from_lookup`] is a pure function of its lookup.
//! [`ValidatedConfig::from_env`] applies it to the process environment.
//!
//! # Modes and products
//!
//! `LOCALCHAT_ENV` selects the deployment mode: `local` (the default) or
//! `demo`, which is hosted mode for the Render Public Demo. Each server
//! passes its [`Realm`]: local network sessions for LocalChat TUI, hosted
//! web sessions for LocalChat Web. Hosted mode accepts only the hosted web
//! realm.
//!
//! | Key | Local mode | Hosted mode |
//! | --- | --- | --- |
//! | `PORT` | `8787` when absent | Required |
//! | `LOCALCHAT_BIND_ADDR` | `127.0.0.1` when absent; any IP address | `0.0.0.0` only |
//! | `LOCALCHAT_PUBLIC_URL` | Optional `http` or `https` URL | Required `https` URL |
//! | `LOCALCHAT_ALLOWED_HOSTS` | Optional comma-separated host names | Unset or blank only |
//! | `LOCALCHAT_TRUSTED_PROXY_HOPS` | Unset or `0` only | `0` (off) when absent; `1` through `4` |
//! | `LOCALCHAT_DISCOVERY_ENABLED` | `false` when absent; `true` only for local network sessions | `false` only |
//! | `LOCALCHAT_PUBLIC_SESSIONS_ENABLED` | `false` when absent; `true` only for hosted web sessions | `false` when absent |
//! | `LOCALCHAT_FILE_TRANSFER_ENABLED` | `false` when absent | `false` when absent |
//! | `LOCALCHAT_TRANSFER_DIR` | Absolute path; required when file transfer is enabled | Same |
//! | `LOCALCHAT_RESTORE_ROLE_AND_NAME` | `false` when absent | `false` when absent |
//!
//! Boolean keys accept exactly `true` or `false`. Enabling LAN discovery
//! only makes it available: the TUI still advertises or lists nearby
//! sessions only after explicit user activation.
//!
//! `LOCALCHAT_PUBLIC_URL` is never a request base: browsers derive request
//! URLs from the page origin. When it is set, the loader derives the
//! Public_Origin from it ([`ValidatedConfig::public_origin`]): its scheme,
//! lowercase host, and port with the scheme default applied, with any path
//! discarded. In hosted mode the Public_Origin is the only `Origin` a
//! WebSocket upgrade may carry, so hosted mode does not start without the
//! URL. Local mode does not use it for upgrades.
//!
//! `LOCALCHAT_ALLOWED_HOSTS` lists extra names a local-mode WebSocket
//! upgrade may carry in its `Host` header ([`ValidatedConfig::allowed_hosts`]);
//! IPv4 literals, bracketed IPv6 literals, and `localhost` are always
//! allowed. Entries are split at commas, trimmed, and lowercased. Each must
//! be a DNS host name of letter, digit, and hyphen labels (no leading or
//! trailing hyphen, at most 63 bytes per label, 253 in all) with no port,
//! scheme, path, wildcard, IP address, or trailing dot, and there may be at
//! most [`MAX_ALLOWED_HOSTS`]. An absent or blank value lists no names.
//! Hosted mode authorizes upgrades by the Public_Origin alone, so any
//! non-blank value there fails.
//!
//! # Security limits
//!
//! Every limit has a built-in value for each mode; hosted mode applies the
//! stricter hosted values. A key that is absent takes the built-in value. A
//! key that is present but empty is a missing security limit and fails, so a
//! blanked setting never silently falls back. Values are positive decimal
//! integers of ASCII digits; durations are whole seconds from 1 through
//! 2,592,000 (30 days).
//!
//! | Key | Local | Hosted |
//! | --- | --- | --- |
//! | `LOCALCHAT_MAX_PARTICIPANTS` | 16 | 8 |
//! | `LOCALCHAT_MAX_SESSIONS` | 8 | 16 |
//! | `LOCALCHAT_MAX_PENDING_JOINS` | 8 | 4 |
//! | `LOCALCHAT_MAX_DISPLAY_NAME_BYTES` | 32 | 32 |
//! | `LOCALCHAT_MAX_MESSAGE_BYTES` | 4096 | 2048 |
//! | `LOCALCHAT_MAX_CHAT_HISTORY` | 200 | 100 |
//! | `LOCALCHAT_MAX_FRAME_BYTES` | 65536 | 32768 |
//! | `LOCALCHAT_SESSION_LIFETIME_SECS` | 43200 | 7200 |
//! | `LOCALCHAT_SESSION_IDLE_TIMEOUT_SECS` | 3600 | 1800 |
//! | `LOCALCHAT_JOIN_REQUEST_TIMEOUT_SECS` | 120 | 120 |
//! | `LOCALCHAT_RECONNECT_GRACE_SECS` | 60 | 30 |
//! | `LOCALCHAT_LAPSED_IDENTITY_SECS` | 600 | 300 |
//! | `LOCALCHAT_GAME_INVITE_TIMEOUT_SECS` | 60 | 60 |
//! | `LOCALCHAT_GAME_TIMEOUT_SECS` | 300 | 120 |
//! | `LOCALCHAT_MAX_SESSION_CREATES` / `LOCALCHAT_SESSION_CREATE_REFILL_SECS` | 10 / 60 | 2 / 300 |
//! | `LOCALCHAT_MAX_PIN_ATTEMPTS` / `LOCALCHAT_PIN_ATTEMPT_REFILL_SECS` | 5 / 60 | 5 / 120 |
//! | `LOCALCHAT_MAX_JOINS` / `LOCALCHAT_JOIN_REFILL_SECS` | 10 / 30 | 5 / 60 |
//! | `LOCALCHAT_MAX_MESSAGES` / `LOCALCHAT_MESSAGE_REFILL_SECS` | 20 / 1 | 10 / 2 |
//! | `LOCALCHAT_MAX_WEBSOCKET_CONNECTIONS` / `LOCALCHAT_WEBSOCKET_CONNECTION_REFILL_SECS` | 20 / 3 | 10 / 6 |
//! | `LOCALCHAT_MAX_NAME_CHANGES` / `LOCALCHAT_NAME_CHANGE_REFILL_SECS` | 5 / 60 | 3 / 120 |
//! | `LOCALCHAT_MAX_UPLOADS` / `LOCALCHAT_UPLOAD_REFILL_SECS` | 5 / 60 | 2 / 120 |
//! | `LOCALCHAT_RATE_LIMIT_SCOPES` | 1024 | 4096 |
//! | `LOCALCHAT_MAX_UPLOAD_BYTES` | 26214400 | 5242880 |
//! | `LOCALCHAT_MAX_TRANSFERS_PER_PARTICIPANT` | 2 | 1 |
//! | `LOCALCHAT_MAX_TRANSFERS_PER_SESSION` | 4 | 2 |
//! | `LOCALCHAT_UPLOAD_TIMEOUT_SECS` | 300 | 120 |
//! | `LOCALCHAT_TRANSFER_LIFETIME_SECS` | 600 | 300 |
//! | `LOCALCHAT_SHUTDOWN_TIMEOUT_SECS` | 10 | 10 |
//!
//! Each `LOCALCHAT_MAX_<OPERATION>` rate key is a token-bucket burst, and
//! its `_REFILL_SECS` key is the time to regain one operation. See
//! [`SecurityLimits`] for the cross-field constraints, including the strict
//! hosted session-creation limit.

mod defaults;
mod fields;
mod hosts;
pub mod keys;
mod limits;
pub(crate) mod origin;
mod url;

#[cfg(test)]
mod tests;

pub use defaults::{
    DEFAULT_LOCAL_BIND_ADDR, DEFAULT_LOCAL_PORT, ENVELOPE_OVERHEAD_BYTES, HOSTED_BIND_ADDR,
    HOSTED_MAX_SESSION_CREATES, HOSTED_MIN_SESSION_CREATE_REFILL, JSON_ESCAPE_EXPANSION,
    MAX_DURATION_SECS, MAX_FILE_NAME_BYTES, MAX_FRAME_BYTES_LIMIT,
};
pub use hosts::{AllowedHostNames, MAX_ALLOWED_HOSTS};
pub use limits::SecurityLimits;
pub use origin::{Scheme, WebOrigin};
pub use url::{PublicUrl, MAX_PUBLIC_URL_BYTES};

use fields::{invalid, parse_port, Fields, RawConfig};
use skeleton_core::{CapabilitySet, ConfigurationError, Realm};
use std::net::{IpAddr, SocketAddr};
use std::path::{Component, Path, PathBuf};

const MODE_VALUES: &str = "local or demo";
const HOSTED_REALM: &str = "local for local network sessions; demo serves hosted web sessions only";
const IP_ADDRESS: &str = "an IPv4 or IPv6 address";
const HOSTED_BIND: &str = "0.0.0.0 in hosted mode";
const PORT_NUMBER: &str = "a TCP port from 1 through 65535";
const HOSTED_PORT: &str = "a TCP port from 1 through 65535; required in hosted mode";
const HOSTED_URL: &str = "an https URL; required in hosted mode";
const DISCOVERY_SCOPE: &str = "false or unset outside local network sessions in local mode";
const PUBLIC_SESSIONS_SCOPE: &str = "false or unset for local network sessions";
const TRANSFER_DIR_FORM: &str = "an absolute directory path without .. components";
const TRANSFER_DIR_REQUIRED: &str =
    "an absolute directory path when LOCALCHAT_FILE_TRANSFER_ENABLED is true";
const TRUSTED_PROXY_HOPS_RANGE: &str = "an integer from 0 through 4";
const TRUSTED_PROXY_HOPS_SCOPE: &str = "0 or unset in local mode";
const MAX_TRUSTED_PROXY_HOPS: u8 = 4;
const UTF8: &str = "valid UTF-8 text";

/// The deployment mode selected by `LOCALCHAT_ENV`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DeploymentMode {
    /// Local development or a LocalChat TUI server (`local`).
    Local,
    /// The hosted Public Demo (`demo`).
    Hosted,
}

impl DeploymentMode {
    /// Returns the `LOCALCHAT_ENV` value that selects this mode.
    #[must_use]
    pub const fn env_value(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Hosted => "demo",
        }
    }

    fn parse(value: Option<&str>) -> Result<Self, ConfigurationError> {
        match value {
            None | Some("local") => Ok(Self::Local),
            Some("demo") => Ok(Self::Hosted),
            Some(_) => Err(invalid(keys::ENV, MODE_VALUES)),
        }
    }
}

/// Filesystem locations the server may use.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PathConfig {
    transfer_dir: Option<PathBuf>,
}

impl PathConfig {
    /// Returns the absolute directory for temporary transfer files. Present
    /// exactly when file transfer is enabled.
    #[must_use]
    pub fn transfer_dir(&self) -> Option<&Path> {
        self.transfer_dir.as_deref()
    }
}

/// A complete configuration that passed every field and cross-field check.
///
/// Values can only come from [`from_lookup`](Self::from_lookup) or
/// [`from_env`](Self::from_env), so holding one means the configuration is
/// safe to start a listener with.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedConfig {
    mode: DeploymentMode,
    realm: Realm,
    bind: SocketAddr,
    public_url: Option<PublicUrl>,
    allowed_hosts: AllowedHostNames,
    trusted_proxy_hops: u8,
    capabilities: CapabilitySet,
    limits: SecurityLimits,
    paths: PathConfig,
}

impl ValidatedConfig {
    /// Validates the configuration of a server for `realm`, reading each
    /// known key through `lookup`.
    ///
    /// `lookup` returns `None` for an absent key. Only the names in
    /// [`keys::ALL`] are requested.
    pub fn from_lookup(
        realm: Realm,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigurationError> {
        Self::validate(realm, &RawConfig::read(lookup))
    }

    /// Validates the configuration of a server for `realm` from the process
    /// environment.
    ///
    /// A known variable whose value is not valid UTF-8 is rejected rather
    /// than treated as absent.
    pub fn from_env(realm: Realm) -> Result<Self, ConfigurationError> {
        let non_unicode = keys::ALL
            .iter()
            .copied()
            .find(|key| std::env::var_os(key).is_some_and(|value| value.to_str().is_none()));
        if let Some(field) = non_unicode {
            return Err(invalid(field, UTF8));
        }
        Self::from_lookup(realm, &|key| std::env::var(key).ok())
    }

    fn validate(realm: Realm, raw: &RawConfig) -> Result<Self, ConfigurationError> {
        let mode = DeploymentMode::parse(raw.get(keys::ENV))?;
        if mode == DeploymentMode::Hosted && realm != Realm::HostedWeb {
            return Err(invalid(keys::ENV, HOSTED_REALM));
        }
        let fields = Fields::new(raw, mode);
        let bind = listener(&fields)?;
        let public_url = public_url(&fields)?;
        let allowed_hosts = AllowedHostNames::parse(fields.get(keys::ALLOWED_HOSTS), mode)?;
        let trusted_proxy_hops = trusted_proxy_hops(&fields)?;
        let capabilities = capabilities(&fields, realm)?;
        let paths = paths(&fields, capabilities)?;
        let limits = SecurityLimits::validate(&fields)?;
        Ok(Self {
            mode,
            realm,
            bind,
            public_url,
            allowed_hosts,
            trusted_proxy_hops,
            capabilities,
            limits,
            paths,
        })
    }

    /// Returns the deployment mode.
    #[must_use]
    pub const fn mode(&self) -> DeploymentMode {
        self.mode
    }

    /// Returns the session realm this server serves.
    #[must_use]
    pub const fn realm(&self) -> Realm {
        self.realm
    }

    /// Returns the HTTP listener address and port.
    #[must_use]
    pub const fn bind(&self) -> SocketAddr {
        self.bind
    }

    /// Returns the configured public base URL. Always present in hosted
    /// mode; optional in local mode.
    #[must_use]
    pub const fn public_url(&self) -> Option<&PublicUrl> {
        self.public_url.as_ref()
    }

    /// Returns the Public_Origin derived from the public base URL, if one
    /// is configured. Always present in hosted mode.
    #[must_use]
    pub fn public_origin(&self) -> Option<&WebOrigin> {
        self.public_url.as_ref().map(PublicUrl::origin)
    }

    /// Returns the host names from `LOCALCHAT_ALLOWED_HOSTS` that a
    /// local-mode WebSocket upgrade may name in its `Host` header, besides
    /// IP literals and `localhost`. Always empty in hosted mode.
    #[must_use]
    pub const fn allowed_hosts(&self) -> &AllowedHostNames {
        &self.allowed_hosts
    }

    /// Returns the trusted proxy hop count `N`. When nonzero, the client IP
    /// is the `N`th `X-Forwarded-For` entry counted from the right rather
    /// than the socket peer. Always `0` (off) in local mode.
    #[must_use]
    pub const fn trusted_proxy_hops(&self) -> u8 {
        self.trusted_proxy_hops
    }

    /// Returns the optional capabilities this server enables.
    #[must_use]
    pub const fn capabilities(&self) -> CapabilitySet {
        self.capabilities
    }

    /// Returns the validated security limits.
    #[must_use]
    pub const fn limits(&self) -> &SecurityLimits {
        &self.limits
    }

    /// Returns the configured filesystem locations.
    #[must_use]
    pub const fn paths(&self) -> &PathConfig {
        &self.paths
    }
}

fn listener(fields: &Fields<'_>) -> Result<SocketAddr, ConfigurationError> {
    let hosted = fields.mode() == DeploymentMode::Hosted;
    let ip = match fields.get(keys::BIND_ADDR) {
        None if hosted => HOSTED_BIND_ADDR,
        None => DEFAULT_LOCAL_BIND_ADDR,
        Some(value) => value
            .parse::<IpAddr>()
            .map_err(|_| invalid(keys::BIND_ADDR, IP_ADDRESS))?,
    };
    if hosted && ip != HOSTED_BIND_ADDR {
        return Err(invalid(keys::BIND_ADDR, HOSTED_BIND));
    }
    let port = match fields.get(keys::PORT) {
        None if hosted => return Err(invalid(keys::PORT, HOSTED_PORT)),
        None => DEFAULT_LOCAL_PORT,
        Some(value) => parse_port(value).ok_or(invalid(keys::PORT, PORT_NUMBER))?,
    };
    Ok(SocketAddr::new(ip, port))
}

/// Reads the optional public base URL. Hosted mode requires an `https` URL,
/// because its Public_Origin authorizes WebSocket upgrades.
fn public_url(fields: &Fields<'_>) -> Result<Option<PublicUrl>, ConfigurationError> {
    let hosted = fields.mode() == DeploymentMode::Hosted;
    let Some(value) = fields.get(keys::PUBLIC_URL) else {
        return if hosted {
            Err(invalid(keys::PUBLIC_URL, HOSTED_URL))
        } else {
            Ok(None)
        };
    };
    let url = PublicUrl::parse(value)?;
    if hosted && !url.is_https() {
        return Err(invalid(keys::PUBLIC_URL, HOSTED_URL));
    }
    Ok(Some(url))
}

fn trusted_proxy_hops(fields: &Fields<'_>) -> Result<u8, ConfigurationError> {
    let field = keys::TRUSTED_PROXY_HOPS;
    let hops = match fields.get(field) {
        None => 0,
        Some(value) => value
            .parse::<u8>()
            .ok()
            .filter(|hops| *hops <= MAX_TRUSTED_PROXY_HOPS)
            .ok_or(invalid(field, TRUSTED_PROXY_HOPS_RANGE))?,
    };
    if hops > 0 && fields.mode() == DeploymentMode::Local {
        return Err(invalid(field, TRUSTED_PROXY_HOPS_SCOPE));
    }
    Ok(hops)
}

fn capabilities(fields: &Fields<'_>, realm: Realm) -> Result<CapabilitySet, ConfigurationError> {
    let lan_discovery = fields.flag(keys::DISCOVERY_ENABLED)?;
    if lan_discovery && (fields.mode() == DeploymentMode::Hosted || realm != Realm::LocalNetwork) {
        return Err(invalid(keys::DISCOVERY_ENABLED, DISCOVERY_SCOPE));
    }
    let public_session_creation = fields.flag(keys::PUBLIC_SESSIONS_ENABLED)?;
    if public_session_creation && realm != Realm::HostedWeb {
        return Err(invalid(
            keys::PUBLIC_SESSIONS_ENABLED,
            PUBLIC_SESSIONS_SCOPE,
        ));
    }
    Ok(CapabilitySet {
        file_transfer: fields.flag(keys::FILE_TRANSFER_ENABLED)?,
        lan_discovery,
        public_session_creation,
    })
}

fn paths(
    fields: &Fields<'_>,
    capabilities: CapabilitySet,
) -> Result<PathConfig, ConfigurationError> {
    let transfer_dir = fields
        .get(keys::TRANSFER_DIR)
        .map(transfer_dir)
        .transpose()?;
    match (capabilities.file_transfer, transfer_dir) {
        (true, None) => Err(invalid(keys::TRANSFER_DIR, TRANSFER_DIR_REQUIRED)),
        (true, transfer_dir) => Ok(PathConfig { transfer_dir }),
        (false, _) => Ok(PathConfig::default()),
    }
}

/// Accepts an absolute path with no parent-directory components. The check
/// is syntactic and does not touch the filesystem.
fn transfer_dir(value: &str) -> Result<PathBuf, ConfigurationError> {
    let path = Path::new(value);
    if path.is_absolute() && !path.components().any(|part| part == Component::ParentDir) {
        Ok(path.to_path_buf())
    } else {
        Err(invalid(keys::TRANSFER_DIR, TRANSFER_DIR_FORM))
    }
}
