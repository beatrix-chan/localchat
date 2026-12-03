//! Reducers for canonical server events and connection reports.
//!
//! The client renders what the server sends. It does not re-check whether
//! the server should have accepted the action behind an event. The only
//! local check is the realm: a snapshot from a different realm is discarded,
//! because this client creates and joins only one kind of session.

use crate::action::TuiEffect;
use crate::connection::{ConnectionEvent, ConnectionState};
use crate::features::Feature;
use crate::game::GameChange;
use crate::join::JoinForm;
use crate::model::{Focus, Screen, TuiModel, Waiting};
use crate::session::SessionView;
use crate::status::StatusMessage;
use skeleton_core::protocol::chat::ChatEvent;
use skeleton_core::protocol::game::{GameEvent, GameStatus};
use skeleton_core::protocol::identity::IdentityEvent;
use skeleton_core::protocol::presence::PresenceEvent;
use skeleton_core::protocol::session::{SessionEvent, SessionSnapshot};
use skeleton_core::protocol::system::SystemEvent;
use skeleton_core::protocol::{DecodeError, ErrorCode, ErrorPayload, ServerDecodeOutcome};
use skeleton_core::{ParticipantId, Pin, Realm, ServerEvent};

/// Returns the user-facing name of a realm's sessions.
#[must_use]
pub const fn realm_label(realm: Realm) -> &'static str {
    match realm {
        Realm::LocalNetwork => "Local network session",
        Realm::HostedWeb => "Hosted web session",
    }
}

impl TuiModel {
    /// Reduces the outcome of decoding one server frame.
    ///
    /// Unknown event names are ignored without a status, and unrecognized
    /// error codes show a fixed local fallback. Neither closes the session.
    pub fn apply_decode_outcome(&mut self, outcome: ServerDecodeOutcome) -> Vec<TuiEffect> {
        match outcome {
            ServerDecodeOutcome::Known(envelope) => self.apply_server_event(envelope.into_event()),
            ServerDecodeOutcome::Unknown(_) => Vec::new(),
            ServerDecodeOutcome::UnrecognizedError(envelope) => {
                self.status = Some(StatusMessage::unrecognized(&envelope));
                Vec::new()
            }
        }
    }

    /// Shows a frame that could not be decoded as a typed protocol error.
    pub fn apply_decode_error(&mut self, error: &DecodeError) {
        self.status = Some(StatusMessage::error(error.to_payload().code()));
    }

    /// Records a connection change reported by the application.
    pub fn apply_connection(&mut self, event: ConnectionEvent) {
        let previous = self.connection;
        self.connection = event.state();
        let in_session = self.session.is_some();
        match event {
            ConnectionEvent::Lost if in_session => {
                self.status = Some(StatusMessage::warning(
                    "The connection to the host was lost.",
                ));
            }
            ConnectionEvent::Lost => {
                if let Screen::Waiting(waiting) = &self.screen {
                    self.screen = match waiting {
                        Waiting::Creating => Screen::Home,
                        Waiting::Joining(host) | Waiting::Approval(host) => {
                            Screen::Join(JoinForm::with_host(host))
                        }
                    };
                    self.status = Some(StatusMessage::error(ErrorCode::SessionUnavailable));
                }
            }
            ConnectionEvent::Reconnecting => {
                self.status = Some(StatusMessage::warning("Reconnecting to the host."));
            }
            ConnectionEvent::Connected
                if in_session && previous == ConnectionState::Reconnecting =>
            {
                self.status = Some(StatusMessage::success("Connection restored."));
            }
            _ => {}
        }
    }

    /// Reduces one canonical server event and returns the effects to perform.
    pub fn apply_server_event(&mut self, event: ServerEvent) -> Vec<TuiEffect> {
        let mut effects = Vec::new();
        match event {
            ServerEvent::Identity(event) => self.apply_identity(event, &mut effects),
            ServerEvent::Session(event) => self.apply_session(event, &mut effects),
            ServerEvent::Presence(event) => self.apply_presence(event, &mut effects),
            ServerEvent::Chat(event) => self.apply_chat(event),
            ServerEvent::Game(event) => self.apply_game(event),
            // File transfer is reduced by the application that enables it.
            ServerEvent::Transfer(_) => {}
            ServerEvent::System(event) => self.apply_system(event, &mut effects),
        }
        effects
    }

    fn apply_identity(&mut self, event: IdentityEvent, effects: &mut Vec<TuiEffect>) {
        let (participant_id, display_name) = match event {
            IdentityEvent::Current(current) => (current.participant_id, current.display_name),
            IdentityEvent::Updated(updated) => (updated.participant_id, updated.display_name),
        };
        let Some(session) = &mut self.session else {
            return;
        };
        let is_self = session.participant_id() == &participant_id;
        session.rename(&participant_id, display_name.clone());
        if is_self && display_name != self.display_name {
            self.display_name = display_name.clone();
            effects.push(TuiEffect::PreserveDisplayName(display_name));
        }
    }

    fn accept_snapshot(
        &mut self,
        snapshot: &SessionSnapshot,
        effects: &mut Vec<TuiEffect>,
    ) -> bool {
        if snapshot.realm == self.config.realm {
            return true;
        }
        self.status = Some(StatusMessage::error(ErrorCode::RealmMismatch));
        if self.session.is_none() {
            if let Screen::Waiting(_) = self.screen {
                self.screen = Screen::Home;
            }
            effects.push(TuiEffect::CancelConnection);
        }
        false
    }

    fn enter_session(
        &mut self,
        participant_id: ParticipantId,
        pin: Option<Pin>,
        snapshot: SessionSnapshot,
        status: StatusMessage,
    ) {
        let restoring = self
            .session
            .as_ref()
            .is_some_and(|session| session.participant_id() == &participant_id);
        if !restoring {
            self.chat.clear();
            self.game.clear();
            self.game_open = false;
            self.selected = None;
            self.focus = Focus::Input;
            self.viewport = crate::chat::ChatViewport::Following;
        }
        let pin = pin.or_else(|| {
            self.session
                .as_ref()
                .filter(|_| restoring)
                .and_then(|session| session.pin().cloned())
        });
        self.session = Some(SessionView::new(participant_id, pin, snapshot));
        self.screen = Screen::Session;
        self.connection = ConnectionState::Connected;
        self.status = Some(status);
        self.fix_selection();
    }

    fn apply_session(&mut self, event: SessionEvent, effects: &mut Vec<TuiEffect>) {
        match event {
            SessionEvent::Created(created) => {
                if !self.accept_snapshot(&created.session, effects) {
                    return;
                }
                let status = StatusMessage::success(format!(
                    "{} created. Share the PIN only with people you invite.",
                    realm_label(created.session.realm)
                ));
                self.enter_session(
                    created.participant_id,
                    Some(created.pin),
                    created.session,
                    status,
                );
            }
            SessionEvent::JoinPending(_) => {
                if let Screen::Waiting(Waiting::Joining(host)) = &self.screen {
                    self.screen = Screen::Waiting(Waiting::Approval(host.clone()));
                }
            }
            SessionEvent::JoinRequest(pending) => {
                if let Some(session) = &mut self.session {
                    let name = pending.display_name.clone();
                    session.add_pending(pending);
                    self.status = Some(StatusMessage::info(format!(
                        "{name} asked to join. Select the request in Participants to approve or reject it."
                    )));
                }
            }
            SessionEvent::Joined(joined) => {
                if !self.accept_snapshot(&joined.session, effects) {
                    return;
                }
                let status = if joined.restored {
                    StatusMessage::success("Reconnected to the session.")
                } else {
                    StatusMessage::success(format!(
                        "You joined the {}.",
                        realm_label(joined.session.realm).to_lowercase()
                    ))
                };
                self.enter_session(joined.participant_id, None, joined.session, status);
            }
            SessionEvent::Snapshot(snapshot) => {
                if !self.accept_snapshot(&snapshot, effects) {
                    return;
                }
                if let Some(session) = &mut self.session {
                    session.replace_snapshot(snapshot);
                }
                self.fix_selection();
            }
            SessionEvent::Closed(_) => {
                if self.session.is_some() {
                    let text = if self.is_host() {
                        "You ended the session."
                    } else {
                        "The host ended the session."
                    };
                    self.end_session(StatusMessage::info(text), effects);
                }
            }
        }
    }

    fn apply_presence(&mut self, event: PresenceEvent, effects: &mut Vec<TuiEffect>) {
        let Some(session) = &mut self.session else {
            return;
        };
        match event {
            PresenceEvent::Update(presence) => session.set_presence(presence),
            PresenceEvent::ParticipantJoined(participant) => {
                session.upsert_participant(participant);
            }
            PresenceEvent::ParticipantLeft(left) => {
                if session.participant_id() == &left.participant_id {
                    self.end_session(StatusMessage::info("You left the session."), effects);
                    return;
                }
                session.remove_participant(&left.participant_id);
            }
        }
        self.fix_selection();
    }

    fn apply_chat(&mut self, event: ChatEvent) {
        if self.session.is_none() {
            return;
        }
        // The viewport needs no update: a following view shows the newest
        // retained message, and an anchored view keeps its anchor.
        match event {
            ChatEvent::Sent(message) => {
                self.chat.insert(message);
            }
            ChatEvent::History(history) => self.chat.replace(history.messages),
            ChatEvent::Deleted(deleted) => {
                self.chat.remove(&deleted.message_ids);
            }
        }
    }

    fn apply_game(&mut self, event: GameEvent) {
        let Some(session) = &self.session else {
            return;
        };
        let own = session.participant_id().clone();
        let name_of = |participant: &ParticipantId| {
            session
                .display_name(participant)
                .map_or_else(|| "A participant".to_owned(), ToString::to_string)
        };
        let available = self.feature_status(Feature::TicTacToe).is_available();
        let status = match self.game.apply(&own, event) {
            GameChange::Invited(invitation) if invitation.invitee_id == own => {
                let inviter = name_of(&invitation.inviter_id);
                Some(if available {
                    StatusMessage::info(format!(
                        "{inviter} invited you to Tic-tac-toe. Press Ctrl+G to answer."
                    ))
                } else {
                    StatusMessage::info(format!(
                        "{inviter} invited you to Tic-tac-toe, which is not available in this version."
                    ))
                })
            }
            GameChange::Invited(invitation) => Some(StatusMessage::info(format!(
                "Invitation sent to {}.",
                name_of(&invitation.invitee_id)
            ))),
            GameChange::Declined(invitation) if invitation.inviter_id == own => {
                Some(StatusMessage::info(format!(
                    "{} declined your Tic-tac-toe invitation.",
                    name_of(&invitation.invitee_id)
                )))
            }
            GameChange::InviteExpired(_) => {
                Some(StatusMessage::info("A Tic-tac-toe invitation expired."))
            }
            GameChange::Updated => None,
            GameChange::Finished => self.game.active().map(|game| {
                StatusMessage::info(match &game.status {
                    GameStatus::Won { winner_id, .. } if winner_id == &own => {
                        "Tic-tac-toe: you won.".to_owned()
                    }
                    GameStatus::Won { winner_id, .. } => {
                        format!("Tic-tac-toe: {} won.", name_of(winner_id))
                    }
                    GameStatus::Drawn => "Tic-tac-toe: draw.".to_owned(),
                    GameStatus::Abandoned { .. } => {
                        "Tic-tac-toe: the game was abandoned.".to_owned()
                    }
                    GameStatus::TimedOut => "Tic-tac-toe: the game timed out.".to_owned(),
                    GameStatus::Active => "Tic-tac-toe updated.".to_owned(),
                })
            }),
            GameChange::Declined(_) | GameChange::Ignored => None,
        };
        let started = self
            .game
            .active()
            .is_some_and(|game| !game.status.is_concluded());
        if started && available && !self.game_open {
            self.open_game();
        }
        if let Some(status) = status {
            self.status = Some(status);
        }
    }

    fn apply_system(&mut self, event: SystemEvent, effects: &mut Vec<TuiEffect>) {
        match event {
            SystemEvent::Error(payload) => self.apply_error(&payload, effects),
            SystemEvent::ServerShutdown(_) => {
                let status = StatusMessage::warning("The server is shutting down.");
                if self.session.is_some() {
                    self.end_session(status, effects);
                } else {
                    self.leave_waiting(status, effects);
                }
                self.connection = ConnectionState::Disconnected;
            }
            SystemEvent::SessionExpired(_) => {
                if self.session.is_some() {
                    self.end_session(StatusMessage::info("The session expired."), effects);
                }
            }
        }
    }

    fn apply_error(&mut self, payload: &ErrorPayload, effects: &mut Vec<TuiEffect>) {
        let status = StatusMessage::from_payload(payload);
        if self.session.is_none() {
            self.leave_waiting(status, effects);
            return;
        }
        match payload.code() {
            ErrorCode::SessionClosed | ErrorCode::InvalidReconnectState => {
                self.end_session(status, effects);
            }
            _ => self.status = Some(status),
        }
    }

    fn leave_waiting(&mut self, status: StatusMessage, effects: &mut Vec<TuiEffect>) {
        if let Screen::Waiting(waiting) = &self.screen {
            self.screen = match waiting {
                Waiting::Creating => Screen::Home,
                Waiting::Joining(host) | Waiting::Approval(host) => {
                    Screen::Join(JoinForm::with_host(host))
                }
            };
            effects.push(TuiEffect::CancelConnection);
        }
        self.status = Some(status);
    }
}
