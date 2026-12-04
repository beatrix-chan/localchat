//! Reducers for user actions.
//!
//! Server events are reduced in [`crate::events`]. Neither reducer authorizes
//! anything: commands go to the server, and only canonical server events
//! change session, chat, presence, or game state.

use crate::action::{ScrollStep, TuiAction, TuiEffect};
use crate::chat::{ChatScroll, ChatViewport};
use crate::editor::{EditAction, EditOutcome, EditRejection, TextEditor};
use crate::features::{DiscoveryState, Feature};
use crate::game::BOARD_CELLS;
use crate::help::help_sections;
use crate::join::JoinForm;
use crate::model::{Confirmation, Focus, HelpState, Modal, Screen, TuiModel, Waiting};
use crate::nearby::NearbySession;
use crate::onboarding::{NameOrigin, NameScreen};
use crate::roster::{RosterEntry, RosterKey};
use crate::status::StatusMessage;
use crate::widgets::help::help_line_count;
use ratatui::crossterm::event::KeyEvent;
use skeleton_core::identity::DisplayName;
use skeleton_core::protocol::chat::{ChatCommand, ChatSend, MessageContent};
use skeleton_core::protocol::game::{
    GameCommand, GameInvite, GameKind, GameMove, InvitationReference, TicTacToeMove,
};
use skeleton_core::protocol::session::{JoinDecision, SessionClose, SessionCommand, SessionLeave};
use skeleton_core::protocol::ErrorCode;
use skeleton_core::{ClientEvent, Realm};

/// The fewest help lines one page step scrolls.
const MIN_PAGE_LINES: u16 = 1;

impl TuiModel {
    /// Maps a key press with [`crate::keymap::map_key`] and reduces it.
    pub fn handle_key(&mut self, key: KeyEvent) -> Vec<TuiEffect> {
        crate::keymap::map_key(self, key).map_or_else(Vec::new, |action| self.update(action))
    }

    /// Reduces pasted text into the focused text field.
    pub fn handle_paste(&mut self, text: &str) -> Vec<TuiEffect> {
        self.update(TuiAction::Paste(text.to_owned()))
    }

    /// Records the terminal size so scrolling and layout-dependent actions
    /// use the same regions as rendering. Call this on start and on resize.
    pub fn set_terminal_size(&mut self, width: u16, height: u16) {
        self.terminal = ratatui::layout::Rect::new(0, 0, width, height);
        let collapsed = self.participants_collapsed();
        if !collapsed && self.modal == Some(Modal::Participants) {
            self.modal = None;
            self.focus = Focus::Participants;
        } else if collapsed
            && self.modal.is_none()
            && self.focus == Focus::Participants
            && self.screen == Screen::Session
        {
            self.modal = Some(Modal::Participants);
        }
        self.clamp_help_scroll();
    }

    /// Offers a newly generated display name on the first-run screen, in
    /// answer to [`TuiEffect::GenerateDisplayName`].
    pub fn offer_display_name(&mut self, name: DisplayName) {
        if let Screen::Onboarding(screen) = &mut self.screen {
            screen.offer_generated(name);
        }
    }

    /// Records whether Nearby sessions is running, in answer to
    /// [`TuiEffect::SetNearbySessions`].
    ///
    /// Turning discovery off removes every listed Nearby session.
    pub fn set_discovery(&mut self, state: DiscoveryState) {
        self.discovery = state;
        if state == DiscoveryState::Off {
            self.nearby.clear();
        }
        self.status = Some(StatusMessage::info(format!(
            "Nearby sessions: {}.",
            state.label()
        )));
    }

    /// Replaces the Nearby sessions list with browse results, in answer to
    /// [`TuiEffect::RefreshNearbySessions`].
    ///
    /// Results are ignored while discovery is off, and results that are not
    /// local network sessions are discarded.
    pub fn set_nearby_sessions(&mut self, sessions: Vec<NearbySession>) {
        if self.discovery == DiscoveryState::Off || self.config.realm != Realm::LocalNetwork {
            self.nearby.clear();
            return;
        }
        self.nearby.replace(sessions);
    }

    /// Shows an application-level status, such as a failure to start the
    /// local server.
    pub fn report(&mut self, status: StatusMessage) {
        if status.level() == crate::status::StatusLevel::Error {
            if let Screen::Waiting(waiting) = &self.screen {
                self.screen = match waiting {
                    Waiting::Creating => Screen::Home,
                    Waiting::Joining(host) | Waiting::Approval(host) => {
                        Screen::Join(JoinForm::with_host(host))
                    }
                };
            }
        }
        self.status = Some(status);
    }

    /// Reduces one action and returns the effects to perform.
    pub fn update(&mut self, action: TuiAction) -> Vec<TuiEffect> {
        let mut effects = Vec::new();
        match action {
            TuiAction::Quit => effects.push(TuiEffect::Quit),
            TuiAction::OpenHelp => self.help = Some(HelpState::default()),
            TuiAction::CloseHelp => self.help = None,
            TuiAction::ScrollHelp(step) => self.scroll_help(step),
            TuiAction::DismissStatus => self.status = None,
            TuiAction::Edit(edit) => self.edit(edit),
            TuiAction::Paste(text) => self.paste(&text),
            TuiAction::Back => self.back(&mut effects),
            TuiAction::Submit => self.submit(&mut effects),
            TuiAction::FocusNext => self.focus_next(),
            TuiAction::AcceptName => self.accept_name(&mut effects),
            TuiAction::RegenerateName => {
                if matches!(self.screen, Screen::Onboarding(_)) {
                    effects.push(TuiEffect::GenerateDisplayName);
                }
            }
            TuiAction::EditName => self.edit_name(),
            TuiAction::CreateSession => self.create_session(&mut effects),
            TuiAction::JoinSession => {
                if self.screen == Screen::Home {
                    self.screen = Screen::Join(JoinForm::new());
                }
            }
            TuiAction::NearbySessions => self.open_nearby(&mut effects),
            TuiAction::ToggleNearbySessions => self.toggle_nearby(&mut effects),
            TuiAction::RefreshNearbySessions => self.refresh_nearby(&mut effects),
            TuiAction::ScrollChat(scroll) => self.viewport.scroll(&self.chat, scroll),
            TuiAction::ShowParticipants => self.show_participants(),
            TuiAction::SelectPrevious => self.select(-1),
            TuiAction::SelectNext => self.select(1),
            TuiAction::ApproveJoin => self.decide_join(true, &mut effects),
            TuiAction::RejectJoin => self.decide_join(false, &mut effects),
            TuiAction::TicTacToe => self.tic_tac_toe(&mut effects),
            TuiAction::Files => self.files(&mut effects),
            TuiAction::LeaveSession => self.confirm(Confirmation::Leave),
            TuiAction::EndSession => self.end_session_request(),
            TuiAction::Confirm => self.confirmed(&mut effects),
            TuiAction::Cancel => {
                if matches!(self.modal, Some(Modal::Confirm(_))) {
                    self.modal = None;
                }
            }
            TuiAction::MoveGameCursor(direction) => self.game.move_cursor(direction),
            TuiAction::PlaceMark => self.place_mark(&mut effects),
            TuiAction::PlaceMarkAt(cell) => self.place_mark_at(cell, &mut effects),
            TuiAction::AcceptInvitation => self.answer_invitation(true, &mut effects),
            TuiAction::DeclineInvitation => self.answer_invitation(false, &mut effects),
        }
        effects
    }

    fn focused_editor_mut(&mut self) -> Option<&mut TextEditor> {
        if !self.is_typing() {
            return None;
        }
        match &mut self.screen {
            Screen::Onboarding(screen) => screen.editor_mut(),
            Screen::Join(form) => Some(form.focused_editor_mut()),
            Screen::Session => Some(&mut self.input),
            Screen::Home | Screen::Nearby | Screen::Waiting(_) => None,
        }
    }

    fn edit(&mut self, edit: EditAction) {
        let outcome = self.focused_editor_mut().map(|editor| editor.apply(edit));
        self.report_edit(outcome);
    }

    fn paste(&mut self, text: &str) {
        let outcome = self
            .focused_editor_mut()
            .map(|editor| editor.insert_str(text));
        self.report_edit(outcome);
    }

    fn report_edit(&mut self, outcome: Option<EditOutcome>) {
        match outcome {
            Some(EditOutcome::Rejected(EditRejection::TooLong { max_bytes })) => {
                let code = match self.screen {
                    Screen::Onboarding(_) => Some(ErrorCode::InvalidDisplayName),
                    Screen::Session => Some(ErrorCode::MessageTooLong),
                    _ => None,
                };
                self.status = Some(match code {
                    Some(code) => {
                        StatusMessage::error_with_detail(code, format!("limit {max_bytes} bytes"))
                    }
                    None => StatusMessage::warning(format!(
                        "This field holds at most {max_bytes} characters."
                    )),
                });
            }
            Some(EditOutcome::Rejected(EditRejection::InvalidCharacter)) => {
                self.status = Some(StatusMessage::warning(
                    "That character cannot be typed in this field.",
                ));
            }
            _ => {}
        }
    }

    fn back(&mut self, effects: &mut Vec<TuiEffect>) {
        if self.help.is_some() {
            self.help = None;
            return;
        }
        match self.modal {
            Some(Modal::Confirm(_)) => {
                self.modal = None;
                return;
            }
            Some(Modal::Participants) => {
                self.modal = None;
                self.focus = Focus::Input;
                return;
            }
            None => {}
        }
        match &mut self.screen {
            Screen::Onboarding(screen) => screen.cancel_editing(),
            Screen::Join(_) | Screen::Nearby => self.screen = Screen::Home,
            Screen::Waiting(waiting) => {
                self.screen = match waiting {
                    Waiting::Creating => Screen::Home,
                    Waiting::Joining(host) | Waiting::Approval(host) => {
                        Screen::Join(JoinForm::with_host(host))
                    }
                };
                effects.push(TuiEffect::CancelConnection);
                self.status = Some(StatusMessage::info("Cancelled."));
            }
            Screen::Session => match self.focus {
                Focus::Game => {
                    self.game_open = false;
                    self.focus = Focus::Input;
                }
                Focus::Participants => self.focus = Focus::Input,
                Focus::Input => self.status = None,
            },
            Screen::Home => {}
        }
    }

    fn submit(&mut self, effects: &mut Vec<TuiEffect>) {
        match &mut self.screen {
            Screen::Onboarding(screen) => {
                if screen.editor().is_none() {
                    self.accept_name(effects);
                    return;
                }
                match screen.submit_edit(&self.config.name_policy) {
                    Ok(_) => self.accept_name(effects),
                    Err(failure) => {
                        let status = match &failure.suggestion {
                            Some(suggestion) => StatusMessage::error_with_detail(
                                ErrorCode::InvalidDisplayName,
                                format!("{}; try {suggestion}", failure.error),
                            ),
                            None => StatusMessage::error_with_detail(
                                ErrorCode::InvalidDisplayName,
                                failure.error,
                            ),
                        };
                        self.status = Some(status);
                    }
                }
            }
            Screen::Join(form) => match form.submit() {
                Ok((host, pin)) => {
                    self.screen = Screen::Waiting(Waiting::Joining(host.clone()));
                    self.status = None;
                    effects.push(TuiEffect::JoinSession {
                        host,
                        pin,
                        display_name: self.display_name.clone(),
                    });
                }
                Err(error) => self.status = Some(StatusMessage::warning(error.to_string())),
            },
            Screen::Session => match self.focus {
                Focus::Input => self.send_message(effects),
                Focus::Game => self.place_mark(effects),
                Focus::Participants => {}
            },
            Screen::Nearby => self.join_nearby(),
            Screen::Home | Screen::Waiting(_) => {}
        }
    }

    fn send_message(&mut self, effects: &mut Vec<TuiEffect>) {
        if self.session.is_none() {
            return;
        }
        if self.input.is_empty() {
            self.status = Some(StatusMessage::error(ErrorCode::EmptyMessage));
            return;
        }
        let content = MessageContent::new(self.input.take());
        effects.push(TuiEffect::Send(ClientEvent::Chat(ChatCommand::Send(
            ChatSend { content },
        ))));
        self.viewport = ChatViewport::Following;
    }

    fn accept_name(&mut self, effects: &mut Vec<TuiEffect>) {
        let Screen::Onboarding(screen) = &self.screen else {
            return;
        };
        if screen.editor().is_some() {
            return;
        }
        self.display_name = screen.candidate().clone();
        effects.push(TuiEffect::PreserveDisplayName(self.display_name.clone()));
        self.screen = Screen::Home;
        self.status = Some(StatusMessage::success(format!(
            "Your display name is {}.",
            self.display_name
        )));
    }

    fn edit_name(&mut self) {
        match &mut self.screen {
            Screen::Onboarding(screen) => screen.start_editing(&self.config.name_policy),
            Screen::Home => {
                self.screen = Screen::Onboarding(NameScreen::review(
                    self.display_name.clone(),
                    NameOrigin::Current,
                ));
            }
            _ => {}
        }
    }

    fn create_session(&mut self, effects: &mut Vec<TuiEffect>) {
        if self.screen != Screen::Home {
            return;
        }
        self.screen = Screen::Waiting(Waiting::Creating);
        self.status = None;
        effects.push(TuiEffect::CreateSession {
            display_name: self.display_name.clone(),
        });
    }

    fn unavailable(&mut self, feature: Feature) -> bool {
        match self.feature_status(feature).unavailable_notice(feature) {
            Some(notice) => {
                self.status = Some(StatusMessage::info(notice));
                true
            }
            None => false,
        }
    }

    /// Opens the Nearby sessions screen from the start screen. Discovery
    /// stays as it is; only the on/off shortcut turns it on.
    fn open_nearby(&mut self, effects: &mut Vec<TuiEffect>) {
        if self.screen != Screen::Home || self.unavailable(Feature::NearbySessions) {
            return;
        }
        self.screen = Screen::Nearby;
        match self.discovery {
            DiscoveryState::On => {
                self.status = None;
                effects.push(TuiEffect::RefreshNearbySessions);
            }
            DiscoveryState::Off => {
                self.status = Some(StatusMessage::info(
                    "Nearby sessions is off. Press O to turn it on.",
                ));
            }
        }
    }

    fn toggle_nearby(&mut self, effects: &mut Vec<TuiEffect>) {
        if self.unavailable(Feature::NearbySessions) {
            return;
        }
        effects.push(TuiEffect::SetNearbySessions(
            self.discovery == DiscoveryState::Off,
        ));
    }

    fn refresh_nearby(&mut self, effects: &mut Vec<TuiEffect>) {
        if self.screen != Screen::Nearby || self.unavailable(Feature::NearbySessions) {
            return;
        }
        match self.discovery {
            DiscoveryState::On => effects.push(TuiEffect::RefreshNearbySessions),
            DiscoveryState::Off => {
                self.status = Some(StatusMessage::info(
                    "Nearby sessions is off. Press O to turn it on.",
                ));
            }
        }
    }

    /// Opens the Join session form for the selected Nearby session. The user
    /// still enters the PIN, and the host still approves the request.
    fn join_nearby(&mut self) {
        let Some(host) = self.nearby.selected().map(|session| session.host().clone()) else {
            self.status = Some(StatusMessage::info("Select a nearby session first."));
            return;
        };
        self.screen = Screen::Join(JoinForm::with_host(&host));
        self.status = Some(StatusMessage::info(
            "Enter the PIN from the host. The host approves your request.",
        ));
    }

    fn files(&mut self, effects: &mut Vec<TuiEffect>) {
        if self.session.is_none() || self.unavailable(Feature::FileTransfer) {
            return;
        }
        effects.push(TuiEffect::OpenFileTransfer);
    }

    fn focus_next(&mut self) {
        match &mut self.screen {
            Screen::Join(form) => form.toggle_focus(),
            Screen::Session => {
                if self.modal == Some(Modal::Participants) {
                    self.modal = None;
                    self.focus = Focus::Input;
                    return;
                }
                let collapsed = self.participants_collapsed();
                self.focus = match self.focus {
                    Focus::Input if collapsed => {
                        self.modal = Some(Modal::Participants);
                        Focus::Participants
                    }
                    Focus::Input => Focus::Participants,
                    Focus::Participants if self.game_open => Focus::Game,
                    Focus::Participants | Focus::Game => Focus::Input,
                };
                if self.focus == Focus::Participants && self.selected.is_none() {
                    self.select(0);
                }
            }
            _ => {}
        }
    }

    fn show_participants(&mut self) {
        if self.screen != Screen::Session {
            return;
        }
        if self.participants_collapsed() {
            if self.modal == Some(Modal::Participants) {
                self.modal = None;
                self.focus = Focus::Input;
                return;
            }
            self.modal = Some(Modal::Participants);
        }
        self.focus = Focus::Participants;
        if self.selected.is_none() {
            self.select(0);
        }
    }

    fn select(&mut self, step: isize) {
        if self.screen == Screen::Nearby {
            self.nearby.step(step);
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        self.selected = session.roster().step(self.selected.as_ref(), step);
    }

    fn decide_join(&mut self, approve: bool, effects: &mut Vec<TuiEffect>) {
        let Some(RosterKey::Pending(join_request_id)) = self.selected.clone() else {
            self.status = Some(StatusMessage::info("Select a join request first."));
            return;
        };
        let decision = JoinDecision { join_request_id };
        let command = if approve {
            SessionCommand::ApproveJoin(decision)
        } else {
            SessionCommand::RejectJoin(decision)
        };
        effects.push(TuiEffect::Send(ClientEvent::Session(command)));
    }

    fn tic_tac_toe(&mut self, effects: &mut Vec<TuiEffect>) {
        let Some(own) = self
            .session
            .as_ref()
            .map(|session| session.participant_id().clone())
        else {
            return;
        };
        if self.unavailable(Feature::TicTacToe) {
            return;
        }
        // From Participants, Ctrl+G invites the selected participant unless
        // a game is being played. A concluded game does not block a new
        // invitation. The server decides whether the participant can be
        // invited.
        let choosing = self.focus == Focus::Participants || self.modal == Some(Modal::Participants);
        if choosing && !self.game.is_playing() {
            if let Some(RosterKey::Participant(invitee)) = &self.selected {
                effects.push(TuiEffect::Send(ClientEvent::Game(GameCommand::Invite(
                    GameInvite {
                        game: GameKind::TicTacToe,
                        invitee_id: invitee.clone(),
                    },
                ))));
                return;
            }
        }
        if self.game_open {
            self.game_open = false;
            self.focus = Focus::Input;
            return;
        }
        if self.game.active().is_some()
            || self.game.incoming(&own).is_some()
            || self.game.outgoing(&own).is_some()
        {
            self.open_game();
            return;
        }
        self.status = Some(StatusMessage::info(
            "Select another participant in Participants, then press Ctrl+G to invite them to Tic-tac-toe.",
        ));
    }

    pub(crate) fn open_game(&mut self) {
        self.game_open = true;
        self.focus = Focus::Game;
        if self.modal == Some(Modal::Participants) {
            self.modal = None;
        }
    }

    fn place_mark(&mut self, effects: &mut Vec<TuiEffect>) {
        if self.unavailable(Feature::TicTacToe) {
            return;
        }
        if self.incoming_invitation_shown() {
            self.answer_invitation(true, effects);
            return;
        }
        let Some(game) = self.game.active() else {
            return;
        };
        let cell = self.game.cursor().min(BOARD_CELLS - 1);
        effects.push(TuiEffect::Send(ClientEvent::Game(GameCommand::Move(
            GameMove::TicTacToe(TicTacToeMove {
                game_id: game.game_id.clone(),
                cell: i64::from(cell),
            }),
        ))));
    }

    /// Selects `cell` and sends a move there. Does nothing unless a game is
    /// being played; the server still decides whether the move is legal.
    fn place_mark_at(&mut self, cell: u8, effects: &mut Vec<TuiEffect>) {
        if self.unavailable(Feature::TicTacToe) || !self.game.is_playing() {
            return;
        }
        self.game.select_cell(cell);
        self.place_mark(effects);
    }

    fn incoming_invitation_shown(&self) -> bool {
        let Some(session) = &self.session else {
            return false;
        };
        let concluded = self
            .game
            .active()
            .is_none_or(|game| game.status.is_concluded());
        concluded && self.game.incoming(session.participant_id()).is_some()
    }

    fn answer_invitation(&mut self, accept: bool, effects: &mut Vec<TuiEffect>) {
        if self.unavailable(Feature::TicTacToe) {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        let Some(invitation) = self.game.incoming(session.participant_id()) else {
            return;
        };
        let reference = InvitationReference {
            invitation_id: invitation.invitation_id.clone(),
        };
        let command = if accept {
            GameCommand::Accept(reference)
        } else {
            self.game.remove_invitation(&reference.invitation_id);
            GameCommand::Decline(reference)
        };
        effects.push(TuiEffect::Send(ClientEvent::Game(command)));
    }

    fn confirm(&mut self, confirmation: Confirmation) {
        if self.screen == Screen::Session {
            self.modal = Some(Modal::Confirm(confirmation));
        }
    }

    /// Asks for confirmation before sending `session.close`. The action bar
    /// offers End session only to the canonical host, but the server decides
    /// whether the command is allowed and answers anyone else with
    /// `HOST_REQUIRED`.
    fn end_session_request(&mut self) {
        self.confirm(Confirmation::End);
    }

    fn confirmed(&mut self, effects: &mut Vec<TuiEffect>) {
        let Some(Modal::Confirm(confirmation)) = self.modal else {
            return;
        };
        self.modal = None;
        if !self.connection.is_connected() {
            self.end_session(StatusMessage::info("You left the session."), effects);
            return;
        }
        let command = match confirmation {
            Confirmation::Leave => SessionCommand::Leave(SessionLeave {}),
            Confirmation::End => SessionCommand::Close(SessionClose {}),
        };
        effects.push(TuiEffect::Send(ClientEvent::Session(command)));
        self.status = Some(StatusMessage::info(match confirmation {
            Confirmation::Leave => "Leaving the session.",
            Confirmation::End => "Ending the session.",
        }));
    }

    /// Removes all session state, returns to the start screen, and asks the
    /// application to close the connection.
    pub(crate) fn end_session(&mut self, status: StatusMessage, effects: &mut Vec<TuiEffect>) {
        self.session = None;
        self.chat.clear();
        self.viewport = ChatViewport::Following;
        self.input.clear();
        self.focus = Focus::Input;
        self.selected = None;
        self.game.clear();
        self.game_open = false;
        self.modal = None;
        self.screen = Screen::Home;
        self.status = Some(status);
        effects.push(TuiEffect::Disconnect);
    }

    fn scroll_help(&mut self, step: ScrollStep) {
        let Some(help) = &mut self.help else {
            return;
        };
        let page = self
            .config
            .layout
            .overlay(self.terminal)
            .height
            .saturating_sub(3)
            .max(MIN_PAGE_LINES);
        help.scroll = match step {
            ScrollStep::LineUp => help.scroll.saturating_sub(1),
            ScrollStep::LineDown => help.scroll.saturating_add(1),
            ScrollStep::PageUp => help.scroll.saturating_sub(page),
            ScrollStep::PageDown => help.scroll.saturating_add(page),
            ScrollStep::Top => 0,
            ScrollStep::Bottom => u16::MAX,
        };
        self.clamp_help_scroll();
    }

    fn clamp_help_scroll(&mut self) {
        let max_scroll = self.max_help_scroll();
        if let Some(help) = &mut self.help {
            help.scroll = help.scroll.min(max_scroll);
        }
    }

    fn max_help_scroll(&self) -> u16 {
        let overlay = self.config.layout.overlay(self.terminal);
        let inner_width = overlay.width.saturating_sub(2);
        let inner_height = overlay.height.saturating_sub(2);
        let lines = help_line_count(&help_sections(&self.help_context()), inner_width);
        u16::try_from(lines)
            .unwrap_or(u16::MAX)
            .saturating_sub(inner_height)
    }

    pub(crate) fn chat_page_messages(&self) -> usize {
        let layout = self.config.layout.session(self.terminal, self.game_open);
        usize::from(layout.chat.height.saturating_sub(3).max(1))
    }

    pub(crate) fn fix_selection(&mut self) {
        let Some(session) = &self.session else {
            self.selected = None;
            return;
        };
        if let Some(selected) = &self.selected {
            if session.roster().position(selected).is_none() {
                self.selected = session.roster().step(None, 0);
            }
        }
    }

    pub(crate) fn chat_scroll_for(&self, step: ScrollStep) -> ChatScroll {
        let page = self.chat_page_messages();
        match step {
            ScrollStep::LineUp => ChatScroll::Older(1),
            ScrollStep::LineDown => ChatScroll::Newer(1),
            ScrollStep::PageUp => ChatScroll::Older(page),
            ScrollStep::PageDown => ChatScroll::Newer(page),
            ScrollStep::Top => ChatScroll::Oldest,
            ScrollStep::Bottom => ChatScroll::Newest,
        }
    }

    /// Returns the selected participant list entry, if it still exists.
    #[must_use]
    pub fn selected_entry(&self) -> Option<&RosterEntry> {
        let session = self.session.as_ref()?;
        session.roster().get(self.selected.as_ref()?)
    }
}
