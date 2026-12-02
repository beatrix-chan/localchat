//! The production random source.

use skeleton_core::{RandomError, RandomSource};

/// Random bytes from the operating system's cryptographically secure
/// generator, read through [`getrandom::fill`].
///
/// Use this for session identifiers, PINs, reconnect credentials, upload
/// tokens, and generated display names in production. The type holds no
/// state, so each task can use its own copy without a lock. Tests inject
/// test-only random sources, which no production path can select.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OsRandomSource;

impl RandomSource for OsRandomSource {
    /// Fills all of `output`, or fails with [`RandomError::Unavailable`] and
    /// leaves `output` unchanged. There is no fallback source.
    fn fill_bytes(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        fill_with(output, getrandom::fill)
    }
}

/// Draws into scratch space and copies only a complete result, because
/// `getrandom` makes no promise about the buffer after a failure.
fn fill_with(
    output: &mut [u8],
    draw: impl FnOnce(&mut [u8]) -> Result<(), getrandom::Error>,
) -> Result<(), RandomError> {
    let mut scratch = vec![0_u8; output.len()];
    let result = draw(&mut scratch).map_err(|_| RandomError::Unavailable);
    if result.is_ok() {
        output.copy_from_slice(&scratch);
    }
    scratch.fill(0);
    result
}

#[cfg(test)]
mod tests {
    use super::{fill_with, OsRandomSource};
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

    #[test]
    fn a_failed_draw_is_unavailable_and_leaves_the_output_unchanged() {
        let mut untouched = [7_u8; 16];
        let result = fill_with(&mut untouched, |_| Err(getrandom::Error::UNSUPPORTED));
        assert_eq!(result, Err(RandomError::Unavailable));
        assert_eq!(untouched, [7_u8; 16]);

        // A draw that writes before it fails must not leak partial bytes.
        let mut partial = [7_u8; 16];
        let result = fill_with(&mut partial, |buffer| {
            buffer.fill(0xAB);
            Err(getrandom::Error::UNEXPECTED)
        });
        assert_eq!(result, Err(RandomError::Unavailable));
        assert_eq!(partial, [7_u8; 16]);
    }

    #[test]
    fn a_successful_draw_fills_the_whole_output() {
        let mut output = [0_u8; 8];
        let result = fill_with(&mut output, |buffer| {
            buffer.fill(0xCD);
            Ok(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(output, [0xCD_u8; 8]);
    }
}
