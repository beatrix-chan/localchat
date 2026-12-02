//! The injected monotonic clock.
//!
//! Core's [`Clock`](skeleton_core::Clock) supplies canonical wall-clock
//! timestamps. Rate limits and other relative deadlines need a monotonic
//! [`Instant`] instead, so the server takes this second clock and tests can
//! replace it.

use std::time::Instant;

/// A source of monotonic instants for rate limits and relative deadlines.
pub trait MonotonicClock: Send + Sync {
    /// Returns the current instant. Successive calls never go backward.
    fn now(&self) -> Instant;
}

/// The production monotonic clock, [`Instant::now`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SystemMonotonicClock;

impl MonotonicClock for SystemMonotonicClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}
