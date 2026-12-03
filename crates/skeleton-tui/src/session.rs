//! The client's copy of canonical session state.
//!
//! Every field comes from server events. Roles, presence, and the PIN are
//! displayed as received; the client never derives authority from them.
//! Reconnect credentials are not stored here; the application's connection
//! layer keeps them.

use crate::roster::Roster;
use skeleton_core::identity::DisplayName;
use skeleton_core::protocol::presence::{
    ParticipantRole, ParticipantSnapshot, PendingJoinSnapshot, PresenceSnapshot,
};
use skeleton_core::protocol::session::{SessionCapabilities, SessionSnapshot};
use skeleton_core::{ParticipantId, Pin, Realm};

/// The canonical state of the session the local participant is in.
#[derive(Clone, Debug)]
pub struct SessionView {
    realm: Realm,
    participant_id: ParticipantId,
    pin: Option<Pin>,
    capabilities: SessionCapabilities,
    presence: PresenceSnapshot,
    roster: Roster,
}

impl SessionView {
    /// Builds the view from an admission or creation snapshot.
    #[must_use]
    pub fn new(participant_id: ParticipantId, pin: Option<Pin>, snapshot: SessionSnapshot) -> Self {
        let roster = Roster::from_presence(&snapshot.presence, Some(&participant_id));
        Self {
            realm: snapshot.realm,
            participant_id,
            pin,
            capabilities: snapshot.capabilities,
            presence: snapshot.presence,
            roster,
        }
    }

    /// Returns the session realm.
    #[must_use]
    pub const fn realm(&self) -> Realm {
        self.realm
    }

    /// Returns the local participant's identifier.
    #[must_use]
    pub const fn participant_id(&self) -> &ParticipantId {
        &self.participant_id
    }

    /// Returns the PIN. Only the host receives it.
    #[must_use]
    pub const fn pin(&self) -> Option<&Pin> {
        self.pin.as_ref()
    }

    /// Returns the capabilities the serving instance advertises.
    #[must_use]
    pub const fn capabilities(&self) -> SessionCapabilities {
        self.capabilities
    }

    /// Returns the canonical presence state.
    #[must_use]
    pub const fn presence(&self) -> &PresenceSnapshot {
        &self.presence
    }

    /// Returns the participant list derived from presence.
    #[must_use]
    pub const fn roster(&self) -> &Roster {
        &self.roster
    }

    /// Returns the canonical record of `participant_id`.
    #[must_use]
    pub fn participant(&self, participant_id: &ParticipantId) -> Option<&ParticipantSnapshot> {
        self.presence
            .participants
            .iter()
            .find(|participant| &participant.participant_id == participant_id)
    }

    /// Returns the local participant's canonical record.
    #[must_use]
    pub fn own(&self) -> Option<&ParticipantSnapshot> {
        self.participant(&self.participant_id)
    }

    /// Returns the host's canonical record.
    #[must_use]
    pub fn host(&self) -> Option<&ParticipantSnapshot> {
        self.presence
            .participants
            .iter()
            .find(|participant| participant.role == ParticipantRole::Host)
    }

    /// Returns whether canonical presence lists the local participant as
    /// host.
    #[must_use]
    pub fn is_host(&self) -> bool {
        self.own()
            .is_some_and(|participant| participant.role == ParticipantRole::Host)
    }

    /// Returns the display name of `participant_id`, if present.
    #[must_use]
    pub fn display_name(&self, participant_id: &ParticipantId) -> Option<&DisplayName> {
        self.participant(participant_id)
            .map(|participant| &participant.display_name)
    }

    pub(crate) fn replace_snapshot(&mut self, snapshot: SessionSnapshot) {
        self.capabilities = snapshot.capabilities;
        self.set_presence(snapshot.presence);
    }

    pub(crate) fn set_presence(&mut self, presence: PresenceSnapshot) {
        self.presence = presence;
        self.rebuild();
    }

    pub(crate) fn upsert_participant(&mut self, snapshot: ParticipantSnapshot) {
        match self
            .presence
            .participants
            .iter_mut()
            .find(|participant| participant.participant_id == snapshot.participant_id)
        {
            Some(existing) => *existing = snapshot,
            None => self.presence.participants.push(snapshot),
        }
        self.rebuild();
    }

    pub(crate) fn remove_participant(&mut self, participant_id: &ParticipantId) {
        self.presence
            .participants
            .retain(|participant| &participant.participant_id != participant_id);
        self.rebuild();
    }

    pub(crate) fn add_pending(&mut self, pending: PendingJoinSnapshot) {
        if !self
            .presence
            .pending_joins
            .iter()
            .any(|existing| existing.join_request_id == pending.join_request_id)
        {
            self.presence.pending_joins.push(pending);
            self.rebuild();
        }
    }

    pub(crate) fn rename(&mut self, participant_id: &ParticipantId, display_name: DisplayName) {
        if let Some(participant) = self
            .presence
            .participants
            .iter_mut()
            .find(|participant| &participant.participant_id == participant_id)
        {
            participant.display_name = display_name;
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        self.roster = Roster::from_presence(&self.presence, Some(&self.participant_id));
    }
}
