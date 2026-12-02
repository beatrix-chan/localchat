//! Injectable random byte sources.

use std::error::Error;
use std::fmt;

/// An injected source of random bytes.
///
/// Production adapters must use a cryptographically secure operating-system or
/// browser source. Core consumers depend only on this interface so tests can use
/// deterministic input without weakening production randomness.
pub trait RandomSource {
    /// Fills all of `output` or returns an error without partially filling it.
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError>;
}

/// A finite deterministic byte stream for tests.
///
/// Compiled only for Core's own tests, so no production build can select it.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeterministicRandomSource {
    bytes: Vec<u8>,
    cursor: usize,
}

#[cfg(test)]
impl DeterministicRandomSource {
    /// Creates a deterministic source that consumes `bytes` in order.
    #[must_use]
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bytes: bytes.into(),
            cursor: 0,
        }
    }

    /// Returns the number of bytes already consumed.
    #[must_use]
    pub const fn position(&self) -> usize {
        self.cursor
    }

    /// Returns the number of bytes still available.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.cursor)
    }
}

#[cfg(test)]
impl RandomSource for DeterministicRandomSource {
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        let end = self
            .cursor
            .checked_add(output.len())
            .ok_or(RandomError::RequestTooLarge)?;
        let source = self
            .bytes
            .get(self.cursor..end)
            .ok_or(RandomError::Exhausted {
                requested: output.len(),
                remaining: self.remaining(),
            })?;

        output.copy_from_slice(source);
        self.cursor = end;
        Ok(())
    }
}

/// Failures reported by a random byte source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RandomError {
    /// The deterministic source does not contain enough bytes.
    Exhausted { requested: usize, remaining: usize },
    /// The requested output length cannot be represented safely.
    RequestTooLarge,
    /// A production entropy provider failed.
    Unavailable,
}

impl fmt::Display for RandomError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exhausted {
                requested,
                remaining,
            } => write!(
                formatter,
                "random source exhausted: requested {requested} bytes with {remaining} remaining"
            ),
            Self::RequestTooLarge => formatter.write_str("random byte request is too large"),
            Self::Unavailable => formatter.write_str("secure random source is unavailable"),
        }
    }
}

impl Error for RandomError {}

#[cfg(test)]
mod tests {
    use super::{DeterministicRandomSource, RandomError, RandomSource};

    #[test]
    fn deterministic_source_consumes_bytes_in_stable_order() {
        let mut source = DeterministicRandomSource::new([3, 1, 4, 1, 5]);
        let mut first = [0; 2];
        let mut second = [0; 3];

        assert_eq!(source.fill_bytes(&mut first), Ok(()));
        assert_eq!(source.fill_bytes(&mut second), Ok(()));
        assert_eq!(first, [3, 1]);
        assert_eq!(second, [4, 1, 5]);
        assert_eq!(source.position(), 5);
        assert_eq!(source.remaining(), 0);
    }

    #[test]
    fn exhausted_source_does_not_partially_modify_output() {
        let mut source = DeterministicRandomSource::new([8, 9]);
        let mut output = [7; 3];

        assert_eq!(
            source.fill_bytes(&mut output),
            Err(RandomError::Exhausted {
                requested: 3,
                remaining: 2,
            })
        );
        assert_eq!(output, [7; 3]);
        assert_eq!(source.position(), 0);
    }
}
