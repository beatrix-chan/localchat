//! Built-in values for every security limit, per deployment mode.
//!
//! Hosted mode values are the hosted limits applied to the Public Demo. Each
//! hosted capacity, burst, size, and lifetime is at most its local value, and
//! each hosted refill interval is at least its local value. The exceptions
//! are the rate-limiter scope table, which hosted mode sizes for more distinct
//! clients, and the total session cap, which hosted mode sizes for a shared
//! public service.

use super::keys;
use super::DeploymentMode;
use skeleton_core::identity::DEFAULT_DISPLAY_NAME_MAX_BYTES;
use skeleton_core::protocol::DEFAULT_MAX_FRAME_BYTES;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

/// The listener port used in local mode when `PORT` is absent.
pub const DEFAULT_LOCAL_PORT: u16 = 8787;

/// The listener address used in local mode when `LOCALCHAT_BIND_ADDR` is
/// absent. Loopback keeps a development server off the network unless an
/// address is configured explicitly.
pub const DEFAULT_LOCAL_BIND_ADDR: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// The only listener address hosted mode accepts.
pub const HOSTED_BIND_ADDR: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

/// The longest configurable duration: 30 days.
pub const MAX_DURATION_SECS: u64 = 30 * 24 * 60 * 60;

/// The largest configurable WebSocket message: 1 MiB.
pub const MAX_FRAME_BYTES_LIMIT: usize = 1024 * 1024;

/// The most session creations hosted mode allows in one burst.
pub const HOSTED_MAX_SESSION_CREATES: u64 = 5;

/// The shortest session-creation refill interval hosted mode allows.
pub const HOSTED_MIN_SESSION_CREATE_REFILL: Duration = Duration::from_secs(60);

/// The longest sender-declared file name accepted, in UTF-8 bytes.
pub const MAX_FILE_NAME_BYTES: usize = 255;

/// The most bytes JSON needs to encode one byte of a string field: a
/// control character becomes a six-byte `\u00XX` escape.
pub const JSON_ESCAPE_EXPANSION: usize = 6;

/// WebSocket message headroom for the envelope and every field other than
/// the largest text field of a command.
pub const ENVELOPE_OVERHEAD_BYTES: usize = 4096;

/// One numeric setting with its local and hosted built-in values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Setting {
    pub(crate) key: &'static str,
    local: u64,
    hosted: u64,
}

impl Setting {
    const fn new(key: &'static str, local: u64, hosted: u64) -> Self {
        Self { key, local, hosted }
    }

    /// Returns the built-in value for `mode`.
    pub(crate) const fn default_for(self, mode: DeploymentMode) -> u64 {
        match mode {
            DeploymentMode::Local => self.local,
            DeploymentMode::Hosted => self.hosted,
        }
    }
}

/// `usize` to `u64` without a lossy cast. Every supported target has a
/// `usize` of at most 64 bits.
const fn widen(value: usize) -> u64 {
    value as u64
}

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const MIB: u64 = 1024 * 1024;

pub(crate) const MAX_PARTICIPANTS: Setting = Setting::new(keys::MAX_PARTICIPANTS, 16, 8);
pub(crate) const MAX_SESSIONS: Setting = Setting::new(keys::MAX_SESSIONS, 8, 16);
pub(crate) const MAX_PENDING_JOINS: Setting = Setting::new(keys::MAX_PENDING_JOINS, 8, 4);
pub(crate) const MAX_DISPLAY_NAME_BYTES: Setting = Setting::new(
    keys::MAX_DISPLAY_NAME_BYTES,
    widen(DEFAULT_DISPLAY_NAME_MAX_BYTES),
    widen(DEFAULT_DISPLAY_NAME_MAX_BYTES),
);
pub(crate) const MAX_MESSAGE_BYTES: Setting = Setting::new(keys::MAX_MESSAGE_BYTES, 4096, 2048);
pub(crate) const MAX_CHAT_HISTORY: Setting = Setting::new(keys::MAX_CHAT_HISTORY, 200, 100);
pub(crate) const MAX_FRAME_BYTES: Setting = Setting::new(
    keys::MAX_FRAME_BYTES,
    widen(DEFAULT_MAX_FRAME_BYTES),
    32 * 1024,
);
pub(crate) const SESSION_LIFETIME_SECS: Setting =
    Setting::new(keys::SESSION_LIFETIME_SECS, 12 * HOUR, 2 * HOUR);
pub(crate) const SESSION_IDLE_TIMEOUT_SECS: Setting =
    Setting::new(keys::SESSION_IDLE_TIMEOUT_SECS, HOUR, 30 * MINUTE);
pub(crate) const JOIN_REQUEST_TIMEOUT_SECS: Setting =
    Setting::new(keys::JOIN_REQUEST_TIMEOUT_SECS, 2 * MINUTE, 2 * MINUTE);
pub(crate) const RECONNECT_GRACE_SECS: Setting = Setting::new(keys::RECONNECT_GRACE_SECS, 60, 30);
pub(crate) const LAPSED_IDENTITY_SECS: Setting =
    Setting::new(keys::LAPSED_IDENTITY_SECS, 10 * MINUTE, 5 * MINUTE);
pub(crate) const GAME_INVITE_TIMEOUT_SECS: Setting =
    Setting::new(keys::GAME_INVITE_TIMEOUT_SECS, 60, 60);
pub(crate) const GAME_TIMEOUT_SECS: Setting =
    Setting::new(keys::GAME_TIMEOUT_SECS, 5 * MINUTE, 2 * MINUTE);

pub(crate) const MAX_SESSION_CREATES: Setting = Setting::new(keys::MAX_SESSION_CREATES, 10, 2);
pub(crate) const SESSION_CREATE_REFILL_SECS: Setting =
    Setting::new(keys::SESSION_CREATE_REFILL_SECS, MINUTE, 5 * MINUTE);
pub(crate) const MAX_PIN_ATTEMPTS: Setting = Setting::new(keys::MAX_PIN_ATTEMPTS, 5, 5);
pub(crate) const PIN_ATTEMPT_REFILL_SECS: Setting =
    Setting::new(keys::PIN_ATTEMPT_REFILL_SECS, MINUTE, 2 * MINUTE);
pub(crate) const MAX_JOINS: Setting = Setting::new(keys::MAX_JOINS, 10, 5);
pub(crate) const JOIN_REFILL_SECS: Setting = Setting::new(keys::JOIN_REFILL_SECS, 30, MINUTE);
pub(crate) const MAX_MESSAGES: Setting = Setting::new(keys::MAX_MESSAGES, 20, 10);
pub(crate) const MESSAGE_REFILL_SECS: Setting = Setting::new(keys::MESSAGE_REFILL_SECS, 1, 2);
pub(crate) const MAX_WEBSOCKET_CONNECTIONS: Setting =
    Setting::new(keys::MAX_WEBSOCKET_CONNECTIONS, 20, 10);
pub(crate) const WEBSOCKET_CONNECTION_REFILL_SECS: Setting =
    Setting::new(keys::WEBSOCKET_CONNECTION_REFILL_SECS, 3, 6);
pub(crate) const MAX_NAME_CHANGES: Setting = Setting::new(keys::MAX_NAME_CHANGES, 5, 3);
pub(crate) const NAME_CHANGE_REFILL_SECS: Setting =
    Setting::new(keys::NAME_CHANGE_REFILL_SECS, MINUTE, 2 * MINUTE);
pub(crate) const MAX_UPLOADS: Setting = Setting::new(keys::MAX_UPLOADS, 5, 2);
pub(crate) const UPLOAD_REFILL_SECS: Setting =
    Setting::new(keys::UPLOAD_REFILL_SECS, MINUTE, 2 * MINUTE);
pub(crate) const RATE_LIMIT_SCOPES: Setting = Setting::new(keys::RATE_LIMIT_SCOPES, 1024, 4096);

pub(crate) const MAX_UPLOAD_BYTES: Setting =
    Setting::new(keys::MAX_UPLOAD_BYTES, 25 * MIB, 5 * MIB);
pub(crate) const MAX_TRANSFERS_PER_PARTICIPANT: Setting =
    Setting::new(keys::MAX_TRANSFERS_PER_PARTICIPANT, 2, 1);
pub(crate) const MAX_TRANSFERS_PER_SESSION: Setting =
    Setting::new(keys::MAX_TRANSFERS_PER_SESSION, 4, 2);
pub(crate) const UPLOAD_TIMEOUT_SECS: Setting =
    Setting::new(keys::UPLOAD_TIMEOUT_SECS, 5 * MINUTE, 2 * MINUTE);
pub(crate) const TRANSFER_LIFETIME_SECS: Setting =
    Setting::new(keys::TRANSFER_LIFETIME_SECS, 10 * MINUTE, 5 * MINUTE);
pub(crate) const SHUTDOWN_TIMEOUT_SECS: Setting = Setting::new(keys::SHUTDOWN_TIMEOUT_SECS, 10, 10);

/// Every numeric setting, for tests that check the built-in values.
#[cfg(test)]
pub(crate) const ALL: &[Setting] = &[
    MAX_PARTICIPANTS,
    MAX_SESSIONS,
    MAX_PENDING_JOINS,
    MAX_DISPLAY_NAME_BYTES,
    MAX_MESSAGE_BYTES,
    MAX_CHAT_HISTORY,
    MAX_FRAME_BYTES,
    SESSION_LIFETIME_SECS,
    SESSION_IDLE_TIMEOUT_SECS,
    JOIN_REQUEST_TIMEOUT_SECS,
    RECONNECT_GRACE_SECS,
    LAPSED_IDENTITY_SECS,
    GAME_INVITE_TIMEOUT_SECS,
    GAME_TIMEOUT_SECS,
    MAX_SESSION_CREATES,
    SESSION_CREATE_REFILL_SECS,
    MAX_PIN_ATTEMPTS,
    PIN_ATTEMPT_REFILL_SECS,
    MAX_JOINS,
    JOIN_REFILL_SECS,
    MAX_MESSAGES,
    MESSAGE_REFILL_SECS,
    MAX_WEBSOCKET_CONNECTIONS,
    WEBSOCKET_CONNECTION_REFILL_SECS,
    MAX_NAME_CHANGES,
    NAME_CHANGE_REFILL_SECS,
    MAX_UPLOADS,
    UPLOAD_REFILL_SECS,
    RATE_LIMIT_SCOPES,
    MAX_UPLOAD_BYTES,
    MAX_TRANSFERS_PER_PARTICIPANT,
    MAX_TRANSFERS_PER_SESSION,
    UPLOAD_TIMEOUT_SECS,
    TRANSFER_LIFETIME_SECS,
    SHUTDOWN_TIMEOUT_SECS,
];
