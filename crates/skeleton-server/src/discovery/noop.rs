//! The default adapter, which never advertises or listens.

use super::{
    Advertisement, DiscoveryError, DiscoveryRecord, DiscoveryStatus, DiscoveryStream, LanDiscovery,
    UNAVAILABLE,
};

/// The default LAN discovery adapter.
///
/// It is always off. Starting, advertising, and browsing fail with
/// `FEATURE_UNAVAILABLE`; stopping succeeds.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NoopLanDiscovery;

impl LanDiscovery for NoopLanDiscovery {
    fn start(&self) -> Result<(), DiscoveryError> {
        Err(UNAVAILABLE.into())
    }

    fn stop(&self) -> Result<(), DiscoveryError> {
        Ok(())
    }

    fn status(&self) -> DiscoveryStatus {
        DiscoveryStatus::Off
    }

    fn advertise(&self, _record: DiscoveryRecord) -> Result<Advertisement, DiscoveryError> {
        Err(UNAVAILABLE.into())
    }

    fn browse(&self) -> Result<DiscoveryStream, DiscoveryError> {
        Err(UNAVAILABLE.into())
    }
}
