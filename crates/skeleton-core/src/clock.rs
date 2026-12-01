//! Injectable time sources and canonical timestamps.

use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A canonical wall-clock timestamp expressed as milliseconds since the Unix epoch.
///
/// Millisecond precision keeps timestamps stable across platforms and protocol
/// encoders. Values before the Unix epoch are intentionally rejected. On the
/// wire a timestamp is a JSON integer of Unix milliseconds.
#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(transparent)]
pub struct Timestamp(u64);

impl Timestamp {
    /// Creates a timestamp from canonical Unix milliseconds.
    #[must_use]
    pub const fn from_unix_millis(milliseconds: u64) -> Self {
        Self(milliseconds)
    }

    /// Returns this timestamp as canonical Unix milliseconds.
    #[must_use]
    pub const fn as_unix_millis(self) -> u64 {
        self.0
    }

    /// Converts a system time to canonical millisecond precision.
    pub fn from_system_time(time: SystemTime) -> Result<Self, TimestampError> {
        let since_epoch = time
            .duration_since(UNIX_EPOCH)
            .map_err(|_| TimestampError::BeforeUnixEpoch)?;
        let milliseconds =
            u64::try_from(since_epoch.as_millis()).map_err(|_| TimestampError::OutOfRange)?;
        Ok(Self(milliseconds))
    }

    /// Converts this timestamp to a system time.
    pub fn to_system_time(self) -> Result<SystemTime, TimestampError> {
        UNIX_EPOCH
            .checked_add(Duration::from_millis(self.0))
            .ok_or(TimestampError::OutOfRange)
    }

    /// Returns a timestamp advanced by the supplied duration.
    pub fn checked_add(self, duration: Duration) -> Option<Self> {
        let milliseconds = u64::try_from(duration.as_millis()).ok()?;
        self.0.checked_add(milliseconds).map(Self)
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Errors produced while converting or advancing canonical timestamps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimestampError {
    /// The source time predates the Unix epoch.
    BeforeUnixEpoch,
    /// The source or resulting time cannot be represented.
    OutOfRange,
}

impl fmt::Display for TimestampError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BeforeUnixEpoch => formatter.write_str("time is before the Unix epoch"),
            Self::OutOfRange => {
                formatter.write_str("time is outside the supported timestamp range")
            }
        }
    }
}

impl Error for TimestampError {}

/// An injected source of canonical wall-clock time.
pub trait Clock {
    /// Returns the current canonical timestamp.
    fn now(&self) -> Result<Timestamp, ClockError>;
}

/// The production wall-clock implementation.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        Timestamp::from_system_time(SystemTime::now()).map_err(ClockError::Timestamp)
    }
}

/// A manually advanced clock for deterministic tests and simulations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeterministicClock {
    current: Timestamp,
}

impl DeterministicClock {
    /// Creates a clock fixed at `current` until explicitly changed.
    #[must_use]
    pub const fn new(current: Timestamp) -> Self {
        Self { current }
    }

    /// Sets the clock to an exact canonical timestamp.
    pub fn set(&mut self, current: Timestamp) {
        self.current = current;
    }

    /// Advances the clock by a duration, rejecting unrepresentable results.
    pub fn advance(&mut self, duration: Duration) -> Result<Timestamp, ClockError> {
        let advanced = self
            .current
            .checked_add(duration)
            .ok_or(ClockError::OutOfRange)?;
        self.current = advanced;
        Ok(advanced)
    }
}

impl Clock for DeterministicClock {
    fn now(&self) -> Result<Timestamp, ClockError> {
        Ok(self.current)
    }
}

/// Errors returned by clock implementations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClockError {
    /// A wall-clock value could not be converted to a canonical timestamp.
    Timestamp(TimestampError),
    /// A deterministic advance would exceed the timestamp range.
    OutOfRange,
}

impl fmt::Display for ClockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timestamp(error) => write!(formatter, "clock timestamp error: {error}"),
            Self::OutOfRange => formatter.write_str("clock advance is outside the supported range"),
        }
    }
}

impl Error for ClockError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Timestamp(error) => Some(error),
            Self::OutOfRange => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, DeterministicClock, Timestamp, TimestampError};
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn deterministic_clock_changes_only_when_explicitly_advanced() {
        let mut clock = DeterministicClock::new(Timestamp::from_unix_millis(1_000));

        assert_eq!(clock.now(), Ok(Timestamp::from_unix_millis(1_000)));
        assert_eq!(clock.now(), Ok(Timestamp::from_unix_millis(1_000)));
        assert_eq!(
            clock.advance(Duration::from_millis(250)),
            Ok(Timestamp::from_unix_millis(1_250))
        );
        assert_eq!(clock.now(), Ok(Timestamp::from_unix_millis(1_250)));
    }

    #[test]
    fn timestamp_conversion_canonicalizes_to_unix_milliseconds() {
        let source = UNIX_EPOCH + Duration::from_millis(42_123) + Duration::from_nanos(999_999);
        let timestamp = Timestamp::from_system_time(source);

        assert_eq!(timestamp, Ok(Timestamp::from_unix_millis(42_123)));
        assert_eq!(
            timestamp.and_then(Timestamp::to_system_time),
            Ok(UNIX_EPOCH + Duration::from_millis(42_123))
        );
        assert_eq!(Timestamp::from_unix_millis(42_123).to_string(), "42123");
    }

    #[test]
    fn timestamp_rejects_values_before_the_unix_epoch() {
        let source = UNIX_EPOCH - Duration::from_millis(1);

        assert_eq!(
            Timestamp::from_system_time(source),
            Err(TimestampError::BeforeUnixEpoch)
        );
    }
}
