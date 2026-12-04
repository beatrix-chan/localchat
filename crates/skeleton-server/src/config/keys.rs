//! Environment variable names read by the configuration loader.
//!
//! `PORT` follows the Render convention. Every other name uses the
//! `LOCALCHAT_` prefix. Applications that accept the same settings from
//! another source, such as command-line flags, can map them onto these names
//! in the lookup passed to
//! [`ValidatedConfig::from_lookup`](super::ValidatedConfig::from_lookup).

/// The HTTP listener port.
pub const PORT: &str = "PORT";
/// The deployment mode: `local` or `demo` (hosted mode).
pub const ENV: &str = "LOCALCHAT_ENV";
/// The HTTP listener IP address.
pub const BIND_ADDR: &str = "LOCALCHAT_BIND_ADDR";
/// The public, externally reachable base URL. Metadata only; browsers derive
/// request URLs from the page origin.
pub const PUBLIC_URL: &str = "LOCALCHAT_PUBLIC_URL";
/// Extra host names a local-mode WebSocket upgrade may carry in its `Host`
/// header, separated by commas. IP literals and `localhost` are always
/// allowed. Must be unset or blank in hosted mode.
pub const ALLOWED_HOSTS: &str = "LOCALCHAT_ALLOWED_HOSTS";
/// How many proxies Render places in front of a hosted service (`0` through
/// `4`; unset or `0` is off). When set to `N`, hosted mode reads the client IP
/// from the `N`th `X-Forwarded-For` entry counted from the right. Must be
/// unset or `0` in local mode.
pub const TRUSTED_PROXY_HOPS: &str = "LOCALCHAT_TRUSTED_PROXY_HOPS";
/// Whether LAN discovery may be offered (`true` or `false`).
pub const DISCOVERY_ENABLED: &str = "LOCALCHAT_DISCOVERY_ENABLED";
/// Whether anyone may create hosted web sessions (`true` or `false`).
pub const PUBLIC_SESSIONS_ENABLED: &str = "LOCALCHAT_PUBLIC_SESSIONS_ENABLED";
/// Whether consent-based file transfer is enabled (`true` or `false`).
pub const FILE_TRANSFER_ENABLED: &str = "LOCALCHAT_FILE_TRANSFER_ENABLED";
/// The absolute directory for temporary transfer files.
pub const TRANSFER_DIR: &str = "LOCALCHAT_TRANSFER_DIR";
/// Whether an identity reissued after the grace period keeps the prior role
/// and display name (`true` or `false`).
pub const RESTORE_ROLE_AND_NAME: &str = "LOCALCHAT_RESTORE_ROLE_AND_NAME";

/// The most admitted participants per session, including the host.
pub const MAX_PARTICIPANTS: &str = "LOCALCHAT_MAX_PARTICIPANTS";
/// The most sessions the server holds at once.
pub const MAX_SESSIONS: &str = "LOCALCHAT_MAX_SESSIONS";
/// The most join requests awaiting the host per session.
pub const MAX_PENDING_JOINS: &str = "LOCALCHAT_MAX_PENDING_JOINS";
/// The longest accepted display name, in bytes.
pub const MAX_DISPLAY_NAME_BYTES: &str = "LOCALCHAT_MAX_DISPLAY_NAME_BYTES";
/// The longest accepted chat message, in UTF-8 bytes.
pub const MAX_MESSAGE_BYTES: &str = "LOCALCHAT_MAX_MESSAGE_BYTES";
/// The most chat messages a session retains.
pub const MAX_CHAT_HISTORY: &str = "LOCALCHAT_MAX_CHAT_HISTORY";
/// The largest accepted WebSocket message, in bytes.
pub const MAX_FRAME_BYTES: &str = "LOCALCHAT_MAX_FRAME_BYTES";
/// The longest a session can exist, in seconds.
pub const SESSION_LIFETIME_SECS: &str = "LOCALCHAT_SESSION_LIFETIME_SECS";
/// The longest a session can go without participant activity, in seconds.
pub const SESSION_IDLE_TIMEOUT_SECS: &str = "LOCALCHAT_SESSION_IDLE_TIMEOUT_SECS";
/// The longest a join request waits for the host, in seconds.
pub const JOIN_REQUEST_TIMEOUT_SECS: &str = "LOCALCHAT_JOIN_REQUEST_TIMEOUT_SECS";
/// The connection grace period, in seconds.
pub const RECONNECT_GRACE_SECS: &str = "LOCALCHAT_RECONNECT_GRACE_SECS";
/// How long after the grace period a credential can obtain a new identity,
/// in seconds.
pub const LAPSED_IDENTITY_SECS: &str = "LOCALCHAT_LAPSED_IDENTITY_SECS";
/// The longest a game invitation waits for an answer, in seconds.
pub const GAME_INVITE_TIMEOUT_SECS: &str = "LOCALCHAT_GAME_INVITE_TIMEOUT_SECS";
/// The longest an active game waits for the next move, in seconds.
pub const GAME_TIMEOUT_SECS: &str = "LOCALCHAT_GAME_TIMEOUT_SECS";

/// The session-creation burst per requester.
pub const MAX_SESSION_CREATES: &str = "LOCALCHAT_MAX_SESSION_CREATES";
/// Seconds to regain one session creation.
pub const SESSION_CREATE_REFILL_SECS: &str = "LOCALCHAT_SESSION_CREATE_REFILL_SECS";
/// The PIN-attempt burst per requester.
pub const MAX_PIN_ATTEMPTS: &str = "LOCALCHAT_MAX_PIN_ATTEMPTS";
/// Seconds to regain one PIN attempt.
pub const PIN_ATTEMPT_REFILL_SECS: &str = "LOCALCHAT_PIN_ATTEMPT_REFILL_SECS";
/// The join-request burst per requester.
pub const MAX_JOINS: &str = "LOCALCHAT_MAX_JOINS";
/// Seconds to regain one join request.
pub const JOIN_REFILL_SECS: &str = "LOCALCHAT_JOIN_REFILL_SECS";
/// The chat-message burst per participant.
pub const MAX_MESSAGES: &str = "LOCALCHAT_MAX_MESSAGES";
/// Seconds to regain one chat message.
pub const MESSAGE_REFILL_SECS: &str = "LOCALCHAT_MESSAGE_REFILL_SECS";
/// The WebSocket-connection burst per address.
pub const MAX_WEBSOCKET_CONNECTIONS: &str = "LOCALCHAT_MAX_WEBSOCKET_CONNECTIONS";
/// Seconds to regain one WebSocket connection.
pub const WEBSOCKET_CONNECTION_REFILL_SECS: &str = "LOCALCHAT_WEBSOCKET_CONNECTION_REFILL_SECS";
/// The display-name-change burst per participant.
pub const MAX_NAME_CHANGES: &str = "LOCALCHAT_MAX_NAME_CHANGES";
/// Seconds to regain one display-name change.
pub const NAME_CHANGE_REFILL_SECS: &str = "LOCALCHAT_NAME_CHANGE_REFILL_SECS";
/// The upload burst per participant.
pub const MAX_UPLOADS: &str = "LOCALCHAT_MAX_UPLOADS";
/// Seconds to regain one upload.
pub const UPLOAD_REFILL_SECS: &str = "LOCALCHAT_UPLOAD_REFILL_SECS";
/// The most scopes each rate limiter tracks at once.
pub const RATE_LIMIT_SCOPES: &str = "LOCALCHAT_RATE_LIMIT_SCOPES";

/// The largest accepted upload, in bytes.
pub const MAX_UPLOAD_BYTES: &str = "LOCALCHAT_MAX_UPLOAD_BYTES";
/// The most unfinished transfers one participant can take part in.
pub const MAX_TRANSFERS_PER_PARTICIPANT: &str = "LOCALCHAT_MAX_TRANSFERS_PER_PARTICIPANT";
/// The most unfinished transfers one session can hold.
pub const MAX_TRANSFERS_PER_SESSION: &str = "LOCALCHAT_MAX_TRANSFERS_PER_SESSION";
/// The longest one upload can take, in seconds.
pub const UPLOAD_TIMEOUT_SECS: &str = "LOCALCHAT_UPLOAD_TIMEOUT_SECS";
/// The longest a transfer can last from request to completion, in seconds.
pub const TRANSFER_LIFETIME_SECS: &str = "LOCALCHAT_TRANSFER_LIFETIME_SECS";
/// The longest graceful shutdown waits for connections, in seconds.
pub const SHUTDOWN_TIMEOUT_SECS: &str = "LOCALCHAT_SHUTDOWN_TIMEOUT_SECS";

/// Every name the loader reads.
pub const ALL: &[&str] = &[
    PORT,
    ENV,
    BIND_ADDR,
    PUBLIC_URL,
    ALLOWED_HOSTS,
    TRUSTED_PROXY_HOPS,
    DISCOVERY_ENABLED,
    PUBLIC_SESSIONS_ENABLED,
    FILE_TRANSFER_ENABLED,
    TRANSFER_DIR,
    RESTORE_ROLE_AND_NAME,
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
