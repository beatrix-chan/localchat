//! Validated file-transfer limits.

use crate::session::{checked_duration, SessionPolicyError};
use std::num::{NonZeroU64, NonZeroUsize};
use std::time::Duration;

/// Raw limits for a [`TransferPolicy`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransferLimits {
    /// The largest declared file size accepted, in bytes.
    pub max_file_bytes: u64,
    /// The longest sender-declared file name accepted, in UTF-8 bytes.
    pub max_file_name_bytes: usize,
    /// The most unfinished transfers one participant can take part in at
    /// once, as sender or receiver.
    pub max_active_per_participant: usize,
    /// The most unfinished transfers one session can hold at once.
    pub max_active_per_session: usize,
    /// The longest a transfer can last, from request to completion.
    pub transfer_lifetime: Duration,
}

/// Validated limits applied to every file transfer.
///
/// Every limit is positive. The lifetime is at least one millisecond, the
/// resolution of [`Timestamp`](crate::Timestamp), and fits in a `u64` count
/// of milliseconds.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TransferPolicy {
    max_file_bytes: NonZeroU64,
    max_file_name_bytes: NonZeroUsize,
    max_active_per_participant: NonZeroUsize,
    max_active_per_session: NonZeroUsize,
    transfer_lifetime: Duration,
}

impl TransferPolicy {
    /// Validates `limits`, naming the first field that is out of range.
    pub fn new(limits: TransferLimits) -> Result<Self, SessionPolicyError> {
        let positive = |value: usize, field: &'static str| {
            NonZeroUsize::new(value).ok_or(SessionPolicyError::NotPositive { field })
        };
        Ok(Self {
            max_file_bytes: NonZeroU64::new(limits.max_file_bytes).ok_or(
                SessionPolicyError::NotPositive {
                    field: "max_file_bytes",
                },
            )?,
            max_file_name_bytes: positive(limits.max_file_name_bytes, "max_file_name_bytes")?,
            max_active_per_participant: positive(
                limits.max_active_per_participant,
                "max_active_per_participant",
            )?,
            max_active_per_session: positive(
                limits.max_active_per_session,
                "max_active_per_session",
            )?,
            transfer_lifetime: checked_duration(limits.transfer_lifetime, "transfer_lifetime")?,
        })
    }

    /// Returns the largest declared file size accepted, in bytes.
    #[must_use]
    pub const fn max_file_bytes(&self) -> NonZeroU64 {
        self.max_file_bytes
    }

    /// Returns the longest sender-declared file name accepted, in UTF-8
    /// bytes.
    #[must_use]
    pub const fn max_file_name_bytes(&self) -> NonZeroUsize {
        self.max_file_name_bytes
    }

    /// Returns the most unfinished transfers one participant can take part
    /// in at once.
    #[must_use]
    pub const fn max_active_per_participant(&self) -> NonZeroUsize {
        self.max_active_per_participant
    }

    /// Returns the most unfinished transfers one session can hold at once.
    #[must_use]
    pub const fn max_active_per_session(&self) -> NonZeroUsize {
        self.max_active_per_session
    }

    /// Returns the longest a transfer can last, from request to completion.
    #[must_use]
    pub const fn transfer_lifetime(&self) -> Duration {
        self.transfer_lifetime
    }
}
