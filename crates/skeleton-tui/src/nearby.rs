//! The Nearby sessions list.
//!
//! The application browses with its LAN discovery adapter and passes the
//! results to [`TuiModel::set_nearby_sessions`](crate::TuiModel::set_nearby_sessions).
//! The list keeps only local network sessions, so a result tagged as a
//! hosted web session is discarded even if an adapter lets it through.
//! Selecting an entry fills in the Join session form; the PIN and host
//! approval are still required.

use crate::join::HostAddress;
use skeleton_core::identity::DisplayName;
use skeleton_core::Realm;

/// The most entries the list holds.
pub const MAX_NEARBY_SESSIONS: usize = 64;

/// One advertised local network session.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct NearbySession {
    label: DisplayName,
    host: HostAddress,
    realm: Realm,
}

impl NearbySession {
    /// Creates an entry. `label` is the host's public display name and
    /// `realm` is the realm the advertisement claims.
    #[must_use]
    pub const fn new(label: DisplayName, host: HostAddress, realm: Realm) -> Self {
        Self { label, host, realm }
    }

    /// Returns the label shown in the list.
    #[must_use]
    pub const fn label(&self) -> &DisplayName {
        &self.label
    }

    /// Returns the address the Join session form is filled with.
    #[must_use]
    pub const fn host(&self) -> &HostAddress {
        &self.host
    }

    /// Returns the claimed realm.
    #[must_use]
    pub const fn realm(&self) -> Realm {
        self.realm
    }
}

/// The current Nearby sessions results and the selected entry.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NearbyList {
    sessions: Vec<NearbySession>,
    selected: usize,
}

impl NearbyList {
    /// Replaces the results with the local network sessions in `sessions`,
    /// at most [`MAX_NEARBY_SESSIONS`] of them and one per host address.
    ///
    /// The selection stays on the same host address when it is still
    /// listed. Returns the number of results discarded.
    pub fn replace(&mut self, sessions: Vec<NearbySession>) -> usize {
        let offered = sessions.len();
        let previous = self.selected().map(|session| session.host.clone());
        let mut kept: Vec<NearbySession> = Vec::new();
        for session in sessions {
            if session.realm != Realm::LocalNetwork
                || kept.len() >= MAX_NEARBY_SESSIONS
                || kept.iter().any(|existing| existing.host == session.host)
            {
                continue;
            }
            kept.push(session);
        }
        self.selected = previous
            .and_then(|host| kept.iter().position(|session| session.host == host))
            .unwrap_or(0);
        self.sessions = kept;
        offered - self.sessions.len()
    }

    /// Removes every result.
    pub fn clear(&mut self) {
        self.sessions.clear();
        self.selected = 0;
    }

    /// Moves the selection by `step`, stopping at either end.
    pub fn step(&mut self, step: isize) {
        let last = self.sessions.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(step).min(last);
    }

    /// Returns the selected entry.
    #[must_use]
    pub fn selected(&self) -> Option<&NearbySession> {
        self.sessions.get(self.selected)
    }

    /// Returns the index of the selected entry.
    #[must_use]
    pub const fn selected_index(&self) -> usize {
        self.selected
    }

    /// Returns every entry in display order.
    #[must_use]
    pub fn sessions(&self) -> &[NearbySession] {
        &self.sessions
    }

    /// Returns the number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    /// Returns whether the list is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{NearbyList, NearbySession, MAX_NEARBY_SESSIONS};
    use crate::join::HostAddress;
    use crate::test_support::{name, TestResult};
    use skeleton_core::Realm;

    fn entry(host: &str, realm: Realm) -> Result<NearbySession, Box<dyn std::error::Error>> {
        Ok(NearbySession::new(
            name("calm-fox-07")?,
            HostAddress::parse(host)?,
            realm,
        ))
    }

    #[test]
    fn hosted_web_results_and_duplicate_hosts_are_discarded() -> TestResult {
        let mut list = NearbyList::default();
        let discarded = list.replace(vec![
            entry("192.168.1.20:8787", Realm::LocalNetwork)?,
            entry("192.168.1.30:8787", Realm::HostedWeb)?,
            entry("192.168.1.20:8787", Realm::LocalNetwork)?,
            entry("192.168.1.40:8787", Realm::LocalNetwork)?,
        ]);
        assert_eq!(discarded, 2);
        let hosts: Vec<&str> = list
            .sessions()
            .iter()
            .map(|session| session.host().as_str())
            .collect();
        assert_eq!(hosts, ["192.168.1.20:8787", "192.168.1.40:8787"]);
        assert!(list
            .sessions()
            .iter()
            .all(|session| session.realm() == Realm::LocalNetwork));
        Ok(())
    }

    #[test]
    fn the_selection_is_bounded_and_follows_its_host() -> TestResult {
        let mut list = NearbyList::default();
        assert!(list.selected().is_none());
        list.step(1);
        assert_eq!(list.selected_index(), 0);

        list.replace(vec![
            entry("10.0.0.1:8787", Realm::LocalNetwork)?,
            entry("10.0.0.2:8787", Realm::LocalNetwork)?,
        ]);
        list.step(5);
        assert_eq!(
            list.selected().map(|s| s.host().as_str()),
            Some("10.0.0.2:8787")
        );
        list.step(-5);
        assert_eq!(list.selected_index(), 0);
        list.step(1);

        list.replace(vec![
            entry("10.0.0.3:8787", Realm::LocalNetwork)?,
            entry("10.0.0.2:8787", Realm::LocalNetwork)?,
        ]);
        assert_eq!(
            list.selected().map(|s| s.host().as_str()),
            Some("10.0.0.2:8787")
        );

        list.clear();
        assert!(list.is_empty());
        assert!(list.selected().is_none());
        Ok(())
    }

    #[test]
    fn the_list_is_capped() -> TestResult {
        let mut list = NearbyList::default();
        let sessions = (0..=MAX_NEARBY_SESSIONS)
            .map(|index| entry(&format!("10.0.1.{index}:8787"), Realm::LocalNetwork))
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(list.replace(sessions), 1);
        assert_eq!(list.len(), MAX_NEARBY_SESSIONS);
        Ok(())
    }
}
