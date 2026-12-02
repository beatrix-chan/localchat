//! The optional capabilities one server instance enables.

use crate::protocol::session::SessionCapabilities;
use crate::{Capability, FeatureUnavailable};

/// The optional capabilities one server instance has enabled.
///
/// The set is fixed when the server authority is built and does not change
/// while the server runs. Every capability is disabled by default. Handlers
/// for a disabled capability stay in place and answer with
/// `FEATURE_UNAVAILABLE`, so every product decodes the same commands and
/// gets the same typed answer.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct CapabilitySet {
    /// Whether consent-based file transfer is enabled.
    pub file_transfer: bool,
}

impl CapabilitySet {
    /// Every optional capability disabled.
    pub const DISABLED: Self = Self {
        file_transfer: false,
    };

    /// Fails with `FEATURE_UNAVAILABLE` unless file transfer is enabled.
    pub const fn require_file_transfer(&self) -> Result<(), FeatureUnavailable> {
        if self.file_transfer {
            Ok(())
        } else {
            Err(FeatureUnavailable {
                capability: Capability::FileTransfer,
            })
        }
    }

    /// Returns the capabilities that session snapshots advertise to
    /// participants.
    #[must_use]
    pub const fn session_capabilities(&self) -> SessionCapabilities {
        SessionCapabilities {
            file_transfer: self.file_transfer,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CapabilitySet;
    use crate::protocol::session::SessionCapabilities;
    use crate::protocol::ErrorCode;
    use crate::{Capability, DomainError, FeatureUnavailable};

    #[test]
    fn file_transfer_is_disabled_by_default() {
        assert_eq!(CapabilitySet::default(), CapabilitySet::DISABLED);
        let disabled = CapabilitySet::default().require_file_transfer();
        assert_eq!(
            disabled,
            Err(FeatureUnavailable {
                capability: Capability::FileTransfer,
            })
        );
        assert_eq!(
            disabled
                .map_err(DomainError::from)
                .map_err(|error| error.code()),
            Err(ErrorCode::FeatureUnavailable)
        );
        assert_eq!(
            CapabilitySet::DISABLED.session_capabilities(),
            SessionCapabilities::default()
        );
    }

    #[test]
    fn enabled_file_transfer_is_required_and_advertised() {
        let enabled = CapabilitySet {
            file_transfer: true,
        };
        assert_eq!(enabled.require_file_transfer(), Ok(()));
        assert_eq!(
            enabled.session_capabilities(),
            SessionCapabilities {
                file_transfer: true,
            }
        );
    }
}
