//! The production random source.

use skeleton_core::{RandomError, RandomSource};

/// Random bytes from the operating system's cryptographically secure
/// generator, read through [`getrandom::fill`].
///
/// Use this for session identifiers, PINs, reconnect credentials, upload
/// tokens, and generated display names in production. The type holds no
/// state, so each task can use its own copy without a lock. Tests inject a
/// [`DeterministicRandomSource`](skeleton_core::DeterministicRandomSource)
/// instead.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OsRandomSource;

impl RandomSource for OsRandomSource {
    /// Fills all of `output`, or fails with [`RandomError::Unavailable`] and
    /// leaves `output` unchanged.
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        // `getrandom` makes no promise about the buffer after a failure, so
        // draw into scratch space and copy only a complete result.
        let mut scratch = vec![0_u8; output.len()];
        let result = getrandom::fill(&mut scratch).map_err(|_| RandomError::Unavailable);
        if result.is_ok() {
            output.copy_from_slice(&scratch);
        }
        scratch.fill(0);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::OsRandomSource;
    use skeleton_core::{RandomError, RandomSource};

    #[test]
    fn os_source_fills_whole_buffers_with_fresh_bytes() -> Result<(), RandomError> {
        let mut random = OsRandomSource;
        let mut first = [0_u8; 32];
        let mut second = [0_u8; 32];
        random.fill_bytes(&mut first)?;
        random.fill_bytes(&mut second)?;

        // Two 256-bit draws are equal, or all zero, with negligible
        // probability.
        assert_ne!(first, second);
        assert_ne!(first, [0_u8; 32]);
        random.fill_bytes(&mut [])?;
        Ok(())
    }
}
