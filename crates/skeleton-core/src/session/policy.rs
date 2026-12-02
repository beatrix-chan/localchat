//! Validated per-session capacities and deadlines.

use std::num::NonZeroUsize;
use std::time::Duration;
use thiserror::Error;

/// Raw capacities and deadlines for a [`SessionPolicy`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionLimits {
    /// The most admitted participants a session holds, including the host.
    pub participant_capacity: usize,
    /// The most join requests a session holds while they await the host.
    pub pending_join_capacity: usize,
    /// The longest a session can exist, measured from creation.
    pub session_lifetime: Duration,
    /// The longest a session can go without participant activity.
    pub inactivity_timeout: Duration,
    /// The longest a join request waits for the host's decision.
    pub join_request_timeout: Duration,
}

/// Validated capacities and deadlines applied to one session.
///
/// Every capacity is positive and every duration is at least one
/// millisecond, the resolution of [`Timestamp`](crate::Timestamp), and fits
/// in a `u64` count of milliseconds.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SessionPolicy {
    participant_capacity: NonZeroUsize,
    pending_join_capacity: NonZeroUsize,
    session_lifetime: Duration,
    inactivity_timeout: Duration,
    join_request_timeout: Duration,
}

impl SessionPolicy {
    /// Validates `limits`, naming the first field that is out of range.
    pub fn new(limits: SessionLimits) -> Result<Self, SessionPolicyError> {
        let participant_capacity = NonZeroUsize::new(limits.participant_capacity).ok_or(
            SessionPolicyError::NotPositive {
                field: "participant_capacity",
            },
        )?;
        let pending_join_capacity = NonZeroUsize::new(limits.pending_join_capacity).ok_or(
            SessionPolicyError::NotPositive {
                field: "pending_join_capacity",
            },
        )?;
        Ok(Self {
            participant_capacity,
            pending_join_capacity,
            session_lifetime: checked_duration(limits.session_lifetime, "session_lifetime")?,
            inactivity_timeout: checked_duration(limits.inactivity_timeout, "inactivity_timeout")?,
            join_request_timeout: checked_duration(
                limits.join_request_timeout,
                "join_request_timeout",
            )?,
        })
    }

    /// Returns the most admitted participants, including the host.
    #[must_use]
    pub const fn participant_capacity(&self) -> NonZeroUsize {
        self.participant_capacity
    }

    /// Returns the most join requests awaiting the host at once.
    #[must_use]
    pub const fn pending_join_capacity(&self) -> NonZeroUsize {
        self.pending_join_capacity
    }

    /// Returns the longest a session can exist, measured from creation.
    #[must_use]
    pub const fn session_lifetime(&self) -> Duration {
        self.session_lifetime
    }

    /// Returns the longest a session can go without participant activity.
    #[must_use]
    pub const fn inactivity_timeout(&self) -> Duration {
        self.inactivity_timeout
    }

    /// Returns the longest a join request waits for the host's decision.
    #[must_use]
    pub const fn join_request_timeout(&self) -> Duration {
        self.join_request_timeout
    }
}

/// Accepts a duration of at least one millisecond that fits in a `u64`
/// count of milliseconds.
pub(super) fn checked_duration(
    value: Duration,
    field: &'static str,
) -> Result<Duration, SessionPolicyError> {
    let milliseconds = value.as_millis();
    if milliseconds == 0 {
        return Err(SessionPolicyError::NotPositive { field });
    }
    if u64::try_from(milliseconds).is_err() {
        return Err(SessionPolicyError::OutOfRange { field });
    }
    Ok(value)
}

/// Reasons a [`SessionPolicy`] is invalid. Errors name the field only.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum SessionPolicyError {
    /// A capacity is zero or a duration is shorter than one millisecond.
    #[error("session policy field {field} must be positive")]
    NotPositive {
        /// The offending field name.
        field: &'static str,
    },
    /// A duration does not fit in a `u64` count of milliseconds.
    #[error("session policy field {field} is out of range")]
    OutOfRange {
        /// The offending field name.
        field: &'static str,
    },
}
