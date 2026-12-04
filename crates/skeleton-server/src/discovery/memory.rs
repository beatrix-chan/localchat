//! An in-memory discovery network for deterministic tests.
//!
//! [`InMemoryNetwork`] stands in for the LAN: adapters attached to it see
//! each other's advertisements, and [`InMemoryNetwork::deliver`] injects
//! untrusted records the way a datagram from any device would arrive. No
//! sockets, multicast, or timers are involved; expiry follows the injected
//! clock.

use super::{
    Advertisement, DiscoveryError, DiscoveryFilter, DiscoveryRecord, DiscoveryStatus,
    DiscoveryStream, LanDiscovery,
};
use skeleton_core::{Clock, DiscoveryId};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The most records one in-memory network holds.
pub const MAX_NETWORK_RECORDS: usize = 256;

/// A simulated local-area network shared by in-memory adapters.
#[derive(Clone, Debug, Default)]
pub struct InMemoryNetwork {
    records: Arc<Mutex<Vec<DiscoveryRecord>>>,
}

impl InMemoryNetwork {
    /// Creates an empty network.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Delivers an untrusted record, replacing one with the same identifier.
    ///
    /// Returns `false` when the network is full and the record was dropped.
    pub fn deliver(&self, record: DiscoveryRecord) -> bool {
        let mut records = self.lock();
        if let Some(existing) = records
            .iter_mut()
            .find(|existing| existing.discovery_id == record.discovery_id)
        {
            *existing = record;
            return true;
        }
        if records.len() >= MAX_NETWORK_RECORDS {
            return false;
        }
        records.push(record);
        true
    }

    /// Returns the number of records on the network, expired or not.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Returns whether the network holds no records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    fn withdraw(&self, ids: &[DiscoveryId]) {
        self.lock()
            .retain(|record| !ids.contains(&record.discovery_id));
    }

    fn snapshot(&self, now: skeleton_core::Timestamp) -> Vec<DiscoveryRecord> {
        let mut records = self.lock();
        records.retain(|record| !record.is_expired(now));
        records.clone()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<DiscoveryRecord>> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, Default)]
struct AdapterState {
    status: DiscoveryStatus,
    advertised: Vec<DiscoveryId>,
}

/// A LAN discovery adapter attached to an [`InMemoryNetwork`].
pub struct InMemoryLanDiscovery {
    network: InMemoryNetwork,
    filter: DiscoveryFilter,
    clock: Arc<dyn Clock + Send + Sync>,
    state: Mutex<AdapterState>,
}

impl InMemoryLanDiscovery {
    /// Attaches an adapter, initially off, for the current LAN described by
    /// `filter`.
    #[must_use]
    pub fn new(
        network: InMemoryNetwork,
        filter: DiscoveryFilter,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            network,
            filter,
            clock,
            state: Mutex::new(AdapterState::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, AdapterState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn require_on(state: &AdapterState) -> Result<(), DiscoveryError> {
        if state.status.is_on() {
            Ok(())
        } else {
            Err(DiscoveryError::Off)
        }
    }
}

impl LanDiscovery for InMemoryLanDiscovery {
    fn start(&self) -> Result<(), DiscoveryError> {
        self.lock().status = DiscoveryStatus::On;
        Ok(())
    }

    fn stop(&self) -> Result<(), DiscoveryError> {
        let mut state = self.lock();
        state.status = DiscoveryStatus::Off;
        let advertised = std::mem::take(&mut state.advertised);
        self.network.withdraw(&advertised);
        Ok(())
    }

    fn status(&self) -> DiscoveryStatus {
        self.lock().status
    }

    fn advertise(&self, record: DiscoveryRecord) -> Result<Advertisement, DiscoveryError> {
        let mut state = self.lock();
        Self::require_on(&state)?;
        let now = self.clock.now()?;
        self.filter.check(&record, now)?;
        let advertisement = Advertisement {
            discovery_id: record.discovery_id.clone(),
            expires_at: record.expires_at,
        };
        if !self.network.deliver(record) {
            return Err(DiscoveryError::Full);
        }
        if !state.advertised.contains(&advertisement.discovery_id) {
            state.advertised.push(advertisement.discovery_id.clone());
        }
        Ok(advertisement)
    }

    fn browse(&self) -> Result<DiscoveryStream, DiscoveryError> {
        Self::require_on(&self.lock())?;
        let now = self.clock.now()?;
        let records = self.filter.retain(self.network.snapshot(now), now);
        Ok(DiscoveryStream::new(records))
    }
}
