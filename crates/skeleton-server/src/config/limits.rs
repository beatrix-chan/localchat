//! Validated security limits.

use super::defaults::{
    self, Setting, ENVELOPE_OVERHEAD_BYTES, HOSTED_MAX_SESSION_CREATES,
    HOSTED_MIN_SESSION_CREATE_REFILL, JSON_ESCAPE_EXPANSION, MAX_FILE_NAME_BYTES,
    MAX_FRAME_BYTES_LIMIT,
};
use super::fields::{invalid, Fields, POSITIVE_INTEGER, SECONDS};
use super::{keys, DeploymentMode};
use skeleton_core::transfer::MAX_CONTENT_TYPE_BYTES;
use skeleton_core::{
    ChatLimits, ChatPolicy, CommandPolicies, ConfigurationError, GameLimits, GamePolicy,
    NamePolicy, RatePolicies, RatePolicy, RatePolicyError, ReconnectLimits, ReconnectPolicy,
    SessionLimits, SessionPolicy, SessionPolicyError, TransferLimits, TransferPolicy,
};
use std::num::NonZeroUsize;
use std::time::Duration;

const NAME_BYTES: &str = "a byte count from the longest generated display name through 64";
const FRAME_BYTES_CEILING: &str = "a positive integer of at most 1048576";
const FRAME_BYTES_FLOOR: &str =
    "at least 4096 plus 6 times the larger of LOCALCHAT_MAX_MESSAGE_BYTES and 510";
const MESSAGE_BYTES_FIT: &str = "small enough for a chat command to fit LOCALCHAT_MAX_FRAME_BYTES";
const IDLE_WITHIN_LIFETIME: &str = "a duration of at most LOCALCHAT_SESSION_LIFETIME_SECS";
const PARTICIPANT_WITHIN_SESSION: &str = "a count of at most LOCALCHAT_MAX_TRANSFERS_PER_SESSION";
const UPLOAD_WITHIN_TRANSFER: &str = "a duration of at most LOCALCHAT_TRANSFER_LIFETIME_SECS";
const HOSTED_SESSION_CREATES: &str = "a positive integer of at most 5 in hosted mode";
const HOSTED_SESSION_CREATE_REFILL: &str =
    "a whole number of seconds from 60 through 2592000 in hosted mode";

/// Every validated security limit.
///
/// Counts, sizes, and durations are positive. Durations are at most
/// [`MAX_DURATION_SECS`](super::MAX_DURATION_SECS) seconds. The limits are
/// also mutually consistent:
///
/// - the session idle timeout is at most the session lifetime;
/// - the WebSocket message limit holds the largest valid protocol command,
///   with every byte of its largest text field JSON-escaped, and is at most
///   [`MAX_FRAME_BYTES_LIMIT`];
/// - the per-participant transfer limit is at most the per-session limit;
/// - the upload timeout is at most the transfer lifetime.
///
/// In hosted mode, the session-creation burst is at most
/// [`HOSTED_MAX_SESSION_CREATES`] and its refill interval is at least
/// [`HOSTED_MIN_SESSION_CREATE_REFILL`].
///
/// Transfer limits are always present, even while file transfer is disabled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SecurityLimits {
    commands: CommandPolicies,
    rates: RatePolicies,
    rate_limit_scopes: NonZeroUsize,
    max_sessions: NonZeroUsize,
    max_frame_bytes: NonZeroUsize,
    transfers: TransferPolicy,
    upload_timeout: Duration,
    shutdown_timeout: Duration,
}

impl SecurityLimits {
    /// Returns the display-name, session, chat, reconnection, and game
    /// policies the command dispatcher enforces.
    #[must_use]
    pub const fn command_policies(&self) -> CommandPolicies {
        self.commands
    }

    /// Returns one rate policy per independently limited operation class,
    /// including session creation.
    #[must_use]
    pub const fn rate_policies(&self) -> RatePolicies {
        self.rates
    }

    /// Returns the most scopes each operation class's rate limiter tracks.
    #[must_use]
    pub const fn rate_limit_scopes(&self) -> NonZeroUsize {
        self.rate_limit_scopes
    }

    /// Returns the most sessions the server holds at once.
    #[must_use]
    pub const fn max_sessions(&self) -> NonZeroUsize {
        self.max_sessions
    }
    /// Returns the largest accepted WebSocket message, in bytes.
    #[must_use]
    pub const fn max_frame_bytes(&self) -> NonZeroUsize {
        self.max_frame_bytes
    }

    /// Returns the upload size, concurrency, and lifetime limits.
    #[must_use]
    pub const fn transfer_policy(&self) -> TransferPolicy {
        self.transfers
    }

    /// Returns the longest one upload can take.
    #[must_use]
    pub const fn upload_timeout(&self) -> Duration {
        self.upload_timeout
    }

    /// Returns the longest graceful shutdown waits for connections.
    #[must_use]
    pub const fn shutdown_timeout(&self) -> Duration {
        self.shutdown_timeout
    }

    pub(crate) fn validate(fields: &Fields<'_>) -> Result<Self, ConfigurationError> {
        let commands = command_policies(fields)?;
        Ok(Self {
            rates: rate_policies(fields)?,
            rate_limit_scopes: fields.count(defaults::RATE_LIMIT_SCOPES)?,
            max_sessions: fields.count(defaults::MAX_SESSIONS)?,
            max_frame_bytes: frame_limit(fields, commands.chat.max_message_bytes())?,
            transfers: transfer_policy(fields)?,
            upload_timeout: upload_timeout(fields)?,
            shutdown_timeout: fields.seconds(defaults::SHUTDOWN_TIMEOUT_SECS)?,
            commands,
        })
    }
}

/// Maps a Core policy field to its configuration key and accepted form.
type PolicyField = (&'static str, &'static str, &'static str);

/// Names the configuration key behind a Core policy error.
///
/// The loader checks every value before building a Core policy, so these
/// errors are not expected; the mapping keeps them field-specific anyway. An
/// unmapped Core field is reported against `first`.
fn policy_error(
    error: SessionPolicyError,
    first: PolicyField,
    rest: &[PolicyField],
) -> ConfigurationError {
    let (SessionPolicyError::NotPositive { field } | SessionPolicyError::OutOfRange { field }) =
        error;
    let (_, key, expected) = rest
        .iter()
        .copied()
        .find(|(name, _, _)| *name == field)
        .unwrap_or(first);
    invalid(key, expected)
}

fn command_policies(fields: &Fields<'_>) -> Result<CommandPolicies, ConfigurationError> {
    Ok(CommandPolicies {
        names: name_policy(fields)?,
        sessions: session_policy(fields)?,
        chat: chat_policy(fields)?,
        reconnect: reconnect_policy(fields)?,
        games: game_policy(fields)?,
    })
}

fn name_policy(fields: &Fields<'_>) -> Result<NamePolicy, ConfigurationError> {
    let max_bytes = fields.count(defaults::MAX_DISPLAY_NAME_BYTES)?;
    NamePolicy::new(max_bytes.get()).map_err(|_| invalid(keys::MAX_DISPLAY_NAME_BYTES, NAME_BYTES))
}

fn session_policy(fields: &Fields<'_>) -> Result<SessionPolicy, ConfigurationError> {
    let session_lifetime = fields.seconds(defaults::SESSION_LIFETIME_SECS)?;
    let inactivity_timeout = fields.seconds(defaults::SESSION_IDLE_TIMEOUT_SECS)?;
    if inactivity_timeout > session_lifetime {
        return Err(invalid(
            keys::SESSION_IDLE_TIMEOUT_SECS,
            IDLE_WITHIN_LIFETIME,
        ));
    }
    SessionPolicy::new(SessionLimits {
        participant_capacity: fields.count(defaults::MAX_PARTICIPANTS)?.get(),
        pending_join_capacity: fields.count(defaults::MAX_PENDING_JOINS)?.get(),
        session_lifetime,
        inactivity_timeout,
        join_request_timeout: fields.seconds(defaults::JOIN_REQUEST_TIMEOUT_SECS)?,
    })
    .map_err(|error| {
        policy_error(
            error,
            (
                "participant_capacity",
                keys::MAX_PARTICIPANTS,
                POSITIVE_INTEGER,
            ),
            &[
                (
                    "pending_join_capacity",
                    keys::MAX_PENDING_JOINS,
                    POSITIVE_INTEGER,
                ),
                ("session_lifetime", keys::SESSION_LIFETIME_SECS, SECONDS),
                (
                    "inactivity_timeout",
                    keys::SESSION_IDLE_TIMEOUT_SECS,
                    SECONDS,
                ),
                (
                    "join_request_timeout",
                    keys::JOIN_REQUEST_TIMEOUT_SECS,
                    SECONDS,
                ),
            ],
        )
    })
}

fn chat_policy(fields: &Fields<'_>) -> Result<ChatPolicy, ConfigurationError> {
    ChatPolicy::new(ChatLimits {
        max_message_bytes: fields.count(defaults::MAX_MESSAGE_BYTES)?.get(),
        history_capacity: fields.count(defaults::MAX_CHAT_HISTORY)?.get(),
    })
    .map_err(|error| {
        policy_error(
            error,
            (
                "max_message_bytes",
                keys::MAX_MESSAGE_BYTES,
                POSITIVE_INTEGER,
            ),
            &[("history_capacity", keys::MAX_CHAT_HISTORY, POSITIVE_INTEGER)],
        )
    })
}

fn reconnect_policy(fields: &Fields<'_>) -> Result<ReconnectPolicy, ConfigurationError> {
    ReconnectPolicy::new(ReconnectLimits {
        grace_period: fields.seconds(defaults::RECONNECT_GRACE_SECS)?,
        lapsed_identity_lifetime: fields.seconds(defaults::LAPSED_IDENTITY_SECS)?,
        restore_role_and_name: fields.flag(keys::RESTORE_ROLE_AND_NAME)?,
    })
    .map_err(|error| {
        policy_error(
            error,
            ("grace_period", keys::RECONNECT_GRACE_SECS, SECONDS),
            &[(
                "lapsed_identity_lifetime",
                keys::LAPSED_IDENTITY_SECS,
                SECONDS,
            )],
        )
    })
}

fn game_policy(fields: &Fields<'_>) -> Result<GamePolicy, ConfigurationError> {
    GamePolicy::new(GameLimits {
        invitation_timeout: fields.seconds(defaults::GAME_INVITE_TIMEOUT_SECS)?,
        game_timeout: fields.seconds(defaults::GAME_TIMEOUT_SECS)?,
    })
    .map_err(|error| {
        policy_error(
            error,
            (
                "invitation_timeout",
                keys::GAME_INVITE_TIMEOUT_SECS,
                SECONDS,
            ),
            &[("game_timeout", keys::GAME_TIMEOUT_SECS, SECONDS)],
        )
    })
}

fn rate_policies(fields: &Fields<'_>) -> Result<RatePolicies, ConfigurationError> {
    let session_creates = rate(
        fields,
        defaults::MAX_SESSION_CREATES,
        defaults::SESSION_CREATE_REFILL_SECS,
    )?;
    if fields.mode() == DeploymentMode::Hosted {
        check_hosted_session_creates(session_creates)?;
    }
    Ok(RatePolicies {
        pin_attempts: rate(
            fields,
            defaults::MAX_PIN_ATTEMPTS,
            defaults::PIN_ATTEMPT_REFILL_SECS,
        )?,
        joins: rate(fields, defaults::MAX_JOINS, defaults::JOIN_REFILL_SECS)?,
        messages: rate(
            fields,
            defaults::MAX_MESSAGES,
            defaults::MESSAGE_REFILL_SECS,
        )?,
        websocket_connections: rate(
            fields,
            defaults::MAX_WEBSOCKET_CONNECTIONS,
            defaults::WEBSOCKET_CONNECTION_REFILL_SECS,
        )?,
        uploads: rate(fields, defaults::MAX_UPLOADS, defaults::UPLOAD_REFILL_SECS)?,
        name_changes: rate(
            fields,
            defaults::MAX_NAME_CHANGES,
            defaults::NAME_CHANGE_REFILL_SECS,
        )?,
        session_creates,
    })
}

fn rate(
    fields: &Fields<'_>,
    burst: Setting,
    refill: Setting,
) -> Result<RatePolicy, ConfigurationError> {
    let capacity = fields.burst(burst)?;
    let refill_interval = fields.seconds(refill)?;
    RatePolicy::new(capacity.get(), refill_interval).map_err(|error| match error {
        RatePolicyError::ZeroCapacity => invalid(burst.key, POSITIVE_INTEGER),
        RatePolicyError::ZeroRefillInterval => invalid(refill.key, SECONDS),
    })
}

/// Keeps hosted session creation strict even when its values are overridden.
fn check_hosted_session_creates(policy: RatePolicy) -> Result<(), ConfigurationError> {
    if u64::from(policy.capacity().get()) > HOSTED_MAX_SESSION_CREATES {
        return Err(invalid(keys::MAX_SESSION_CREATES, HOSTED_SESSION_CREATES));
    }
    if policy.refill_interval() < HOSTED_MIN_SESSION_CREATE_REFILL {
        return Err(invalid(
            keys::SESSION_CREATE_REFILL_SECS,
            HOSTED_SESSION_CREATE_REFILL,
        ));
    }
    Ok(())
}

/// The bytes needed for the largest valid protocol command: a chat message
/// or a file request whose largest text field is entirely JSON-escaped.
pub(crate) fn min_frame_bytes(max_message_bytes: usize) -> Option<usize> {
    let largest_text = max_message_bytes.max(MAX_FILE_NAME_BYTES + MAX_CONTENT_TYPE_BYTES);
    largest_text
        .checked_mul(JSON_ESCAPE_EXPANSION)?
        .checked_add(ENVELOPE_OVERHEAD_BYTES)
}

fn frame_limit(
    fields: &Fields<'_>,
    max_message_bytes: NonZeroUsize,
) -> Result<NonZeroUsize, ConfigurationError> {
    let max_frame_bytes = fields.count(defaults::MAX_FRAME_BYTES)?;
    if max_frame_bytes.get() > MAX_FRAME_BYTES_LIMIT {
        return Err(invalid(keys::MAX_FRAME_BYTES, FRAME_BYTES_CEILING));
    }
    let Some(required) = min_frame_bytes(max_message_bytes.get()) else {
        return Err(invalid(keys::MAX_MESSAGE_BYTES, MESSAGE_BYTES_FIT));
    };
    if max_frame_bytes.get() < required {
        return Err(invalid(keys::MAX_FRAME_BYTES, FRAME_BYTES_FLOOR));
    }
    Ok(max_frame_bytes)
}

fn transfer_policy(fields: &Fields<'_>) -> Result<TransferPolicy, ConfigurationError> {
    let max_active_per_participant = fields.count(defaults::MAX_TRANSFERS_PER_PARTICIPANT)?;
    let max_active_per_session = fields.count(defaults::MAX_TRANSFERS_PER_SESSION)?;
    if max_active_per_participant > max_active_per_session {
        return Err(invalid(
            keys::MAX_TRANSFERS_PER_PARTICIPANT,
            PARTICIPANT_WITHIN_SESSION,
        ));
    }
    TransferPolicy::new(TransferLimits {
        max_file_bytes: fields.positive(defaults::MAX_UPLOAD_BYTES)?.get(),
        max_file_name_bytes: MAX_FILE_NAME_BYTES,
        max_active_per_participant: max_active_per_participant.get(),
        max_active_per_session: max_active_per_session.get(),
        transfer_lifetime: fields.seconds(defaults::TRANSFER_LIFETIME_SECS)?,
    })
    .map_err(|error| {
        policy_error(
            error,
            ("max_file_bytes", keys::MAX_UPLOAD_BYTES, POSITIVE_INTEGER),
            &[
                (
                    "max_active_per_participant",
                    keys::MAX_TRANSFERS_PER_PARTICIPANT,
                    POSITIVE_INTEGER,
                ),
                (
                    "max_active_per_session",
                    keys::MAX_TRANSFERS_PER_SESSION,
                    POSITIVE_INTEGER,
                ),
                ("transfer_lifetime", keys::TRANSFER_LIFETIME_SECS, SECONDS),
            ],
        )
    })
}

fn upload_timeout(fields: &Fields<'_>) -> Result<Duration, ConfigurationError> {
    let upload_timeout = fields.seconds(defaults::UPLOAD_TIMEOUT_SECS)?;
    if upload_timeout > fields.seconds(defaults::TRANSFER_LIFETIME_SECS)? {
        return Err(invalid(keys::UPLOAD_TIMEOUT_SECS, UPLOAD_WITHIN_TRANSFER));
    }
    Ok(upload_timeout)
}
