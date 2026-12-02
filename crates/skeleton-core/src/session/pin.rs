//! Six-digit session PIN generation.

use crate::{Pin, RandomError, RandomSource};

/// The number of distinct six-digit PINs, `000000` through `999999`.
const PIN_VALUES: u32 = 1_000_000;

/// The largest multiple of [`PIN_VALUES`] that does not exceed `2^32`.
///
/// Sampled `u32` values at or above this bound are discarded, so every PIN is
/// equally likely.
const ACCEPTED_BELOW: u64 = ((1_u64 << 32) / PIN_VALUES as u64) * PIN_VALUES as u64;

/// The most four-byte samples drawn before reporting a failed source.
///
/// A healthy source is rejected with probability below `0.00023` per sample,
/// so reaching this bound indicates a broken or adversarial source.
const MAX_SAMPLING_ATTEMPTS: usize = 8;

/// Generates a uniformly distributed six-digit PIN from the injected source.
///
/// Leading zeroes are kept, so `42` becomes `000042`. Production callers must
/// pass a cryptographically secure source.
pub fn generate_pin(random: &mut dyn RandomSource) -> Result<Pin, RandomError> {
    for _ in 0..MAX_SAMPLING_ATTEMPTS {
        let mut bytes = [0_u8; 4];
        random.fill_bytes(&mut bytes)?;
        let value = u32::from_be_bytes(bytes);
        if u64::from(value) < ACCEPTED_BELOW {
            // Six zero-padded digits always satisfy `Pin::new`.
            return Pin::new(format!("{:06}", value % PIN_VALUES))
                .map_err(|_| RandomError::Unavailable);
        }
    }
    Err(RandomError::Unavailable)
}
