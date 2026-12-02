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
    /// Whether LAN discovery of nearby sessions may be offered.
    ///
    /// Enabling the capability only makes discovery available. A client still
    /// advertises or lists nearby sessions only after explicit user
    /// activation. Only local network sessions can enable it.
    pub lan_discovery: bool,
    /// Whether anyone who reaches a hosted service may create hosted web
    /// sessions.
    pub public_session_creation: bool,
}

impl CapabilitySet {
    /// Every optional capability disabled.
    pub const DISABLED: Self = Self {
        file_transfer: false,
        lan_discovery: false,
        public_session_creation: false,
    };

    /// Fails with `FEATURE_UNAVAILABLE` unless file transfer is enabled.
    pub const fn require_file_transfer(&self) -> Result<(), FeatureUnavailable> {
        require(self.file_transfer, Capability::FileTransfer)
    }

    /// Fails with `FEATURE_UNAVAILABLE` unless LAN discovery is enabled.
    pub const fn require_lan_discovery(&self) -> Result<(), FeatureUnavailable> {
        require(self.lan_discovery, Capability::LanDiscovery)
    }

    /// Fails with `FEATURE_UNAVAILABLE` unless public hosted session creation
    /// is enabled.
    pub const fn require_public_session_creation(&self) -> Result<(), FeatureUnavailable> {
        require(
            self.public_session_creation,
            Capability::PublicSessionCreation,
        )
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

const fn require(enabled: bool, capability: Capability) -> Result<(), FeatureUnavailable> {
    if enabled {
        Ok(())
    } else {
        Err(FeatureUnavailable { capability })
    }
}

#[cfg(test)]
mod tests {
    use super::CapabilitySet;
    use crate::protocol::session::SessionCapabilities;
    use crate::protocol::ErrorCode;
    use crate::{Capability, DomainError, FeatureUnavailable};

    #[test]
    fn every_capability_is_disabled_by_default() {
        assert_eq!(CapabilitySet::default(), CapabilitySet::DISABLED);
        let disabled = CapabilitySet::default();
        for (outcome, capability) in [
            (disabled.require_file_transfer(), Capability::FileTransfer),
            (disabled.require_lan_discovery(), Capability::LanDiscovery),
            (
                disabled.require_public_session_creation(),
                Capability::PublicSessionCreation,
            ),
        ] {
            assert_eq!(outcome, Err(FeatureUnavailable { capability }));
            assert_eq!(
                outcome
                    .map_err(DomainError::from)
                    .map_err(|error| error.code()),
                Err(ErrorCode::FeatureUnavailable)
            );
        }
        assert_eq!(
            CapabilitySet::DISABLED.session_capabilities(),
            SessionCapabilities::default()
        );
    }

    #[test]
    fn enabled_file_transfer_is_required_and_advertised() {
        let enabled = CapabilitySet {
            file_transfer: true,
            ..CapabilitySet::DISABLED
        };
        assert_eq!(enabled.require_file_transfer(), Ok(()));
        assert_eq!(
            enabled.session_capabilities(),
            SessionCapabilities {
                file_transfer: true,
            }
        );
    }

    #[test]
    fn each_capability_is_required_independently() {
        let discovery = CapabilitySet {
            lan_discovery: true,
            ..CapabilitySet::DISABLED
        };
        assert_eq!(discovery.require_lan_discovery(), Ok(()));
        assert!(discovery.require_file_transfer().is_err());
        assert!(discovery.require_public_session_creation().is_err());
        assert_eq!(
            discovery.session_capabilities(),
            SessionCapabilities::default()
        );

        let public = CapabilitySet {
            public_session_creation: true,
            ..CapabilitySet::DISABLED
        };
        assert_eq!(public.require_public_session_creation(), Ok(()));
        assert!(public.require_file_transfer().is_err());
        assert!(public.require_lan_discovery().is_err());
        assert_eq!(
            public.session_capabilities(),
            SessionCapabilities::default()
        );
    }
}
