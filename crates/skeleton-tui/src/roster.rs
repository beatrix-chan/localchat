//! Participant list entries derived from canonical presence.
//!
//! The roster distinguishes the host, connected participants, participants
//! in a reconnect grace period, and join requests awaiting host approval.
//! Duplicate display names carry a participant-ID suffix from
//! [`label_participants`], so a name never stands in for an identity.

use skeleton_core::identity::{label_participants, ParticipantLabel};
use skeleton_core::protocol::presence::{
    ConnectionStatus, ParticipantRole, PendingJoinSnapshot, PresenceSnapshot,
};
use skeleton_core::{JoinRequestId, ParticipantId};

/// A stable reference to one roster entry.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum RosterKey {
    /// An admitted participant.
    Participant(ParticipantId),
    /// A pending join request.
    Pending(JoinRequestId),
}

/// The presence state shown for one roster entry.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RosterState {
    /// The participant has a live connection.
    Connected,
    /// The participant disconnected and may still reconnect.
    GracePeriod,
    /// The requester is waiting for host approval.
    Pending,
}

impl RosterState {
    /// Returns the visible text label for the state.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::GracePeriod => "reconnecting",
            Self::Pending => "waiting for approval",
        }
    }
}

/// One admitted participant.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterParticipant {
    /// The display name with duplicate disambiguation.
    pub label: ParticipantLabel,
    /// The server-assigned role.
    pub role: ParticipantRole,
    /// The canonical connection state.
    pub connection: ConnectionStatus,
    /// Whether this entry is the local participant.
    pub is_self: bool,
}

/// One entry in the participant list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RosterEntry {
    /// An admitted participant.
    Participant(RosterParticipant),
    /// A join request awaiting host approval.
    Pending(PendingJoinSnapshot),
}

impl RosterEntry {
    /// Returns the stable key of this entry.
    #[must_use]
    pub fn key(&self) -> RosterKey {
        match self {
            Self::Participant(participant) => {
                RosterKey::Participant(participant.label.participant_id().clone())
            }
            Self::Pending(pending) => RosterKey::Pending(pending.join_request_id.clone()),
        }
    }

    /// Returns the presence state.
    #[must_use]
    pub const fn state(&self) -> RosterState {
        match self {
            Self::Participant(participant) => match participant.connection {
                ConnectionStatus::Connected => RosterState::Connected,
                ConnectionStatus::GracePeriod => RosterState::GracePeriod,
            },
            Self::Pending(_) => RosterState::Pending,
        }
    }

    /// Returns whether this entry is the host.
    #[must_use]
    pub const fn is_host(&self) -> bool {
        matches!(
            self,
            Self::Participant(RosterParticipant {
                role: ParticipantRole::Host,
                ..
            })
        )
    }
}

/// The ordered participant list: the host first, then other participants in
/// server order, then pending join requests.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Roster {
    entries: Vec<RosterEntry>,
}

impl Roster {
    /// Builds the roster from canonical presence. `own` marks the local
    /// participant.
    #[must_use]
    pub fn from_presence(presence: &PresenceSnapshot, own: Option<&ParticipantId>) -> Self {
        let labels = label_participants(
            presence
                .participants
                .iter()
                .map(|participant| (&participant.participant_id, &participant.display_name)),
        );
        let mut participants: Vec<RosterParticipant> = presence
            .participants
            .iter()
            .zip(labels)
            .map(|(participant, label)| RosterParticipant {
                is_self: own == Some(&participant.participant_id),
                label,
                role: participant.role,
                connection: participant.connection,
            })
            .collect();
        participants.sort_by_key(|participant| participant.role);

        let entries = participants
            .into_iter()
            .map(RosterEntry::Participant)
            .chain(
                presence
                    .pending_joins
                    .iter()
                    .cloned()
                    .map(RosterEntry::Pending),
            )
            .collect();
        Self { entries }
    }

    /// Returns the entries in display order.
    #[must_use]
    pub fn entries(&self) -> &[RosterEntry] {
        &self.entries
    }

    /// Returns the number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns whether the roster is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the number of admitted participants.
    #[must_use]
    pub fn participant_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| matches!(entry, RosterEntry::Participant(_)))
            .count()
    }

    /// Returns the number of pending join requests.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.entries.len() - self.participant_count()
    }

    /// Returns the position of the entry with `key`.
    #[must_use]
    pub fn position(&self, key: &RosterKey) -> Option<usize> {
        self.entries.iter().position(|entry| &entry.key() == key)
    }

    /// Returns the entry with `key`.
    #[must_use]
    pub fn get(&self, key: &RosterKey) -> Option<&RosterEntry> {
        self.position(key).and_then(|index| self.entries.get(index))
    }

    /// Returns the entry `step` places after `from`, clamped to the list.
    /// With no current selection, returns the first entry.
    #[must_use]
    pub fn step(&self, from: Option<&RosterKey>, step: isize) -> Option<RosterKey> {
        let last = self.entries.len().checked_sub(1)?;
        let target = match from.and_then(|key| self.position(key)) {
            Some(index) => index.saturating_add_signed(step).min(last),
            None => 0,
        };
        self.entries.get(target).map(RosterEntry::key)
    }
}

#[cfg(test)]
mod tests {
    use super::{Roster, RosterEntry, RosterKey, RosterState};
    use crate::test_support::{join_request, name, participant, snapshot, TestResult};
    use skeleton_core::protocol::presence::{
        ConnectionStatus, ParticipantRole, PendingJoinSnapshot, PresenceSnapshot,
    };

    #[test]
    fn the_host_comes_first_and_pending_requests_last() -> TestResult {
        let presence = PresenceSnapshot {
            participants: vec![
                snapshot(
                    2,
                    "calm-fox-07",
                    ParticipantRole::Member,
                    ConnectionStatus::GracePeriod,
                )?,
                snapshot(
                    1,
                    "brave-otter-42",
                    ParticipantRole::Host,
                    ConnectionStatus::Connected,
                )?,
            ],
            pending_joins: vec![PendingJoinSnapshot {
                join_request_id: join_request(1)?,
                display_name: name("swift-penguin-83")?,
            }],
        };
        let own = participant(2)?;
        let roster = Roster::from_presence(&presence, Some(&own));

        let states: Vec<(RosterState, bool)> = roster
            .entries()
            .iter()
            .map(|entry| (entry.state(), entry.is_host()))
            .collect();
        assert_eq!(
            states,
            [
                (RosterState::Connected, true),
                (RosterState::GracePeriod, false),
                (RosterState::Pending, false),
            ]
        );
        assert!(matches!(
            roster.entries().get(1),
            Some(RosterEntry::Participant(member)) if member.is_self
        ));
        assert_eq!(roster.participant_count(), 2);
        assert_eq!(roster.pending_count(), 1);
        Ok(())
    }

    #[test]
    fn duplicate_names_receive_participant_id_suffixes() -> TestResult {
        let presence = PresenceSnapshot {
            participants: vec![
                snapshot(
                    1,
                    "brave-otter-42",
                    ParticipantRole::Host,
                    ConnectionStatus::Connected,
                )?,
                snapshot(
                    2,
                    "brave-otter-42",
                    ParticipantRole::Member,
                    ConnectionStatus::Connected,
                )?,
            ],
            pending_joins: Vec::new(),
        };
        let roster = Roster::from_presence(&presence, None);
        let labels: Vec<String> = roster
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                RosterEntry::Participant(participant) => Some(participant.label.to_string()),
                RosterEntry::Pending(_) => None,
            })
            .collect();
        assert_eq!(labels.len(), 2);
        assert!(labels
            .iter()
            .all(|label| label.starts_with("brave-otter-42 #")));
        assert_ne!(labels.first(), labels.get(1));
        Ok(())
    }

    #[test]
    fn selection_steps_are_clamped() -> TestResult {
        let presence = PresenceSnapshot {
            participants: vec![
                snapshot(
                    1,
                    "brave-otter-42",
                    ParticipantRole::Host,
                    ConnectionStatus::Connected,
                )?,
                snapshot(
                    2,
                    "calm-fox-07",
                    ParticipantRole::Member,
                    ConnectionStatus::Connected,
                )?,
            ],
            pending_joins: Vec::new(),
        };
        let roster = Roster::from_presence(&presence, None);
        let first = RosterKey::Participant(participant(1)?);
        let second = RosterKey::Participant(participant(2)?);
        assert_eq!(roster.step(None, 1), Some(first.clone()));
        assert_eq!(roster.step(Some(&first), 1), Some(second.clone()));
        assert_eq!(roster.step(Some(&second), 1), Some(second.clone()));
        assert_eq!(roster.step(Some(&first), -1), Some(first));
        assert_eq!(Roster::default().step(None, 1), None);
        Ok(())
    }
}
