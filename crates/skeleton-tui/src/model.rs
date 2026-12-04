//! The TUI application model.
//!
//! [`TuiModel`] holds every piece of interface state. Widgets render it;
//! reducers in this crate change it in response to [`TuiAction`] values,
//! server events, and connection reports. The model performs no I/O and
//! returns [`TuiEffect`] values for the application to carry out.
//!
//! [`TuiAction`]: crate::TuiAction
//! [`TuiEffect`]: crate::TuiEffect

use crate::chat::{ChatLog, ChatViewport, DEFAULT_CHAT_CAPACITY};
use crate::connection::ConnectionState;
use crate::editor::{CharacterFilter, TextEditor};
use crate::features::{Availability, DiscoveryState, Feature, FeatureStatus, TuiFeatures};
use crate::game::GameView;
use crate::help::HelpContext;
use crate::join::{HostAddress, JoinForm};
use crate::layout::LayoutPolicy;
use crate::nearby::NearbyList;
use crate::onboarding::NameScreen;
use crate::roster::RosterKey;
use crate::session::SessionView;
use crate::status::StatusMessage;
use crate::theme::{Symbols, Theme};
use ratatui::layout::Rect;
use skeleton_core::identity::{DisplayName, InitialDisplayName, NamePolicy};
use skeleton_core::{Realm, Timestamp};
use std::num::NonZeroUsize;

/// The default message byte limit, matching the local server default.
pub const DEFAULT_MESSAGE_MAX_BYTES: NonZeroUsize = match NonZeroUsize::new(4096) {
    Some(limit) => limit,
    None => NonZeroUsize::MIN,
};

/// Product branding supplied by the application.
///
/// Shared widgets show these values but never define product names, logos,
/// or welcome copy themselves.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Branding {
    /// The application title shown in headers.
    pub title: String,
    /// The heading of the first-run display-name screen.
    pub welcome_title: String,
    /// Logo lines shown on the first-run screen, if any.
    pub logo: Vec<String>,
}

/// How chat timestamps are shown.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum TimeDisplay {
    /// Timestamps are hidden.
    Hidden,
    /// `HH:MM` in UTC.
    #[default]
    Utc,
    /// `HH:MM` at a fixed offset from UTC, in minutes.
    FixedOffset(i16),
}

impl TimeDisplay {
    /// Formats `timestamp` as `HH:MM`, or returns `None` when hidden.
    #[must_use]
    pub fn format(self, timestamp: Timestamp) -> Option<String> {
        let offset_minutes = match self {
            Self::Hidden => return None,
            Self::Utc => 0,
            Self::FixedOffset(minutes) => i64::from(minutes),
        };
        let minutes = i64::try_from(timestamp.as_unix_millis() / 60_000).unwrap_or(0);
        let minute_of_day = (minutes + offset_minutes).rem_euclid(24 * 60);
        Some(format!(
            "{:02}:{:02}",
            minute_of_day / 60,
            minute_of_day % 60
        ))
    }
}

/// Settings fixed when the model is created.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TuiConfig {
    /// The only realm this client creates or joins.
    pub realm: Realm,
    /// The display-name policy used for local validation.
    pub name_policy: NamePolicy,
    /// The number of chat messages the client keeps.
    pub chat_capacity: NonZeroUsize,
    /// The largest message the editor accepts, in bytes.
    pub message_max_bytes: NonZeroUsize,
    /// Which optional features the application provides.
    pub features: TuiFeatures,
    /// The responsive layout policy.
    pub layout: LayoutPolicy,
    /// Widget styles.
    pub theme: Theme,
    /// Presence symbols.
    pub symbols: Symbols,
    /// How chat timestamps are shown.
    pub time_display: TimeDisplay,
    /// Product branding.
    pub branding: Branding,
}

impl TuiConfig {
    /// Returns a configuration for `realm` with default limits, every
    /// optional feature planned, and the given branding.
    #[must_use]
    pub fn new(realm: Realm, branding: Branding) -> Self {
        Self {
            realm,
            name_policy: NamePolicy::DEFAULT,
            chat_capacity: DEFAULT_CHAT_CAPACITY,
            message_max_bytes: DEFAULT_MESSAGE_MAX_BYTES,
            features: TuiFeatures::PLANNED,
            layout: LayoutPolicy::DEFAULT,
            theme: Theme::DEFAULT,
            symbols: Symbols::UNICODE,
            time_display: TimeDisplay::Utc,
            branding,
        }
    }
}

/// What the client is waiting for before a session view exists.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Waiting {
    /// The local server is starting and `session.create` is pending.
    Creating,
    /// The client is connecting to `host` and `session.join` is pending.
    Joining(HostAddress),
    /// The host has not yet approved the join request.
    Approval(HostAddress),
}

/// The current screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Screen {
    /// The first-run display-name screen.
    Onboarding(NameScreen),
    /// The start screen with Create session and Join session.
    Home,
    /// The Join session form.
    Join(JoinForm),
    /// The Nearby sessions list.
    Nearby,
    /// Waiting for a session.
    Waiting(Waiting),
    /// The session view.
    Session,
}

/// A destructive action awaiting confirmation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Confirmation {
    /// Leave session.
    Leave,
    /// End session for everyone.
    End,
}

impl Confirmation {
    /// Returns the dialog question.
    #[must_use]
    pub const fn question(self) -> &'static str {
        match self {
            Self::Leave => "Leave session?",
            Self::End => "End session for everyone? All chat and games are removed.",
        }
    }

    /// Returns the dialog title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Leave => "Leave session",
            Self::End => "End session",
        }
    }
}

/// An overlay above the session view.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Modal {
    /// The Participants view used when the pane is collapsed.
    Participants,
    /// A confirmation dialog.
    Confirm(Confirmation),
}

/// The focused region of the session view.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Focus {
    /// The message field.
    #[default]
    Input,
    /// The Participants list.
    Participants,
    /// The Tic-tac-toe board.
    Game,
}

/// The help overlay state.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct HelpState {
    /// The first visible help line.
    pub scroll: u16,
}

/// The complete TUI state.
#[derive(Clone, Debug)]
pub struct TuiModel {
    pub(crate) config: TuiConfig,
    pub(crate) display_name: DisplayName,
    pub(crate) screen: Screen,
    pub(crate) modal: Option<Modal>,
    pub(crate) help: Option<HelpState>,
    pub(crate) connection: ConnectionState,
    pub(crate) discovery: DiscoveryState,
    pub(crate) nearby: NearbyList,
    pub(crate) session: Option<SessionView>,
    pub(crate) chat: ChatLog,
    pub(crate) viewport: ChatViewport,
    pub(crate) input: TextEditor,
    pub(crate) focus: Focus,
    pub(crate) selected: Option<RosterKey>,
    pub(crate) game: GameView,
    pub(crate) game_open: bool,
    pub(crate) status: Option<StatusMessage>,
    pub(crate) terminal: Rect,
}

impl TuiModel {
    /// Creates the model on the first-run display-name screen, offering the
    /// name chosen by
    /// [`initial_display_name`](skeleton_core::identity::initial_display_name).
    #[must_use]
    pub fn new(config: TuiConfig, initial: InitialDisplayName) -> Self {
        let display_name = initial.name().clone();
        let chat = ChatLog::new(config.chat_capacity);
        let input = TextEditor::new(config.message_max_bytes.get(), CharacterFilter::Text);
        Self {
            config,
            display_name,
            screen: Screen::Onboarding(NameScreen::new(initial)),
            modal: None,
            help: None,
            connection: ConnectionState::Offline,
            discovery: DiscoveryState::Off,
            nearby: NearbyList::default(),
            session: None,
            chat,
            viewport: ChatViewport::Following,
            input,
            focus: Focus::Input,
            selected: None,
            game: GameView::default(),
            game_open: false,
            status: None,
            terminal: Rect::new(0, 0, 80, 24),
        }
    }

    /// Returns the configuration.
    #[must_use]
    pub const fn config(&self) -> &TuiConfig {
        &self.config
    }

    /// Returns the confirmed or offered display name.
    #[must_use]
    pub const fn display_name(&self) -> &DisplayName {
        &self.display_name
    }

    /// Returns the current screen.
    #[must_use]
    pub const fn screen(&self) -> &Screen {
        &self.screen
    }

    /// Returns the open overlay, if any.
    #[must_use]
    pub const fn modal(&self) -> Option<Modal> {
        self.modal
    }

    /// Returns the help overlay state while help is open.
    #[must_use]
    pub const fn help(&self) -> Option<HelpState> {
        self.help
    }

    /// Returns the connection state.
    #[must_use]
    pub const fn connection(&self) -> ConnectionState {
        self.connection
    }

    /// Returns whether Nearby sessions is on.
    #[must_use]
    pub const fn discovery(&self) -> DiscoveryState {
        self.discovery
    }

    /// Returns the Nearby sessions results.
    #[must_use]
    pub const fn nearby(&self) -> &NearbyList {
        &self.nearby
    }

    /// Returns the session view while in a session.
    #[must_use]
    pub const fn session(&self) -> Option<&SessionView> {
        self.session.as_ref()
    }

    /// Returns the chat history.
    #[must_use]
    pub const fn chat(&self) -> &ChatLog {
        &self.chat
    }

    /// Returns the chat viewport.
    #[must_use]
    pub const fn viewport(&self) -> ChatViewport {
        self.viewport
    }

    /// Returns the message field editor.
    #[must_use]
    pub const fn input(&self) -> &TextEditor {
        &self.input
    }

    /// Returns the focused region of the session view.
    #[must_use]
    pub const fn focus(&self) -> Focus {
        self.focus
    }

    /// Returns the selected participant list entry.
    #[must_use]
    pub const fn selected(&self) -> Option<&RosterKey> {
        self.selected.as_ref()
    }

    /// Returns the tic-tac-toe view state.
    #[must_use]
    pub const fn game(&self) -> &GameView {
        &self.game
    }

    /// Returns whether the Tic-tac-toe panel is open.
    #[must_use]
    pub const fn game_open(&self) -> bool {
        self.game_open
    }

    /// Returns the status message, if any.
    #[must_use]
    pub const fn status(&self) -> Option<&StatusMessage> {
        self.status.as_ref()
    }

    /// Returns the last terminal area reported with
    /// [`set_terminal_size`](Self::set_terminal_size).
    #[must_use]
    pub const fn terminal(&self) -> Rect {
        self.terminal
    }

    /// Returns whether `feature` can be used now.
    ///
    /// File transfer also requires the serving instance to advertise it.
    #[must_use]
    pub fn feature_status(&self, feature: Feature) -> FeatureStatus {
        match self.config.features.availability(feature) {
            Availability::Planned => FeatureStatus::Planned,
            Availability::Available => match feature {
                Feature::FileTransfer
                    if self
                        .session
                        .as_ref()
                        .is_some_and(|session| !session.capabilities().file_transfer) =>
                {
                    FeatureStatus::DisabledByServer
                }
                _ => FeatureStatus::Available,
            },
        }
    }

    /// Returns the feature availability used by help.
    #[must_use]
    pub fn help_context(&self) -> HelpContext {
        HelpContext {
            tic_tac_toe: self.feature_status(Feature::TicTacToe),
            nearby_sessions: self.feature_status(Feature::NearbySessions),
            file_transfer: self.feature_status(Feature::FileTransfer),
        }
    }

    /// Returns whether canonical presence lists the local participant as
    /// host.
    #[must_use]
    pub fn is_host(&self) -> bool {
        self.session.as_ref().is_some_and(SessionView::is_host)
    }

    /// Returns whether the Participants pane is collapsed at the current
    /// terminal size.
    #[must_use]
    pub fn participants_collapsed(&self) -> bool {
        let layout = self.config.layout.session(self.terminal, self.game_open);
        matches!(
            layout.participants,
            crate::layout::ParticipantsPlacement::Collapsed
        )
    }

    /// Returns whether a text field currently receives typed characters.
    #[must_use]
    pub fn is_typing(&self) -> bool {
        if self.help.is_some() || matches!(self.modal, Some(Modal::Confirm(_))) {
            return false;
        }
        match &self.screen {
            Screen::Onboarding(name) => name.editor().is_some(),
            Screen::Join(_) => true,
            Screen::Session => self.modal.is_none() && self.focus == Focus::Input,
            Screen::Home | Screen::Nearby | Screen::Waiting(_) => false,
        }
    }

    /// Returns whether the focused text field holds text.
    #[must_use]
    pub fn typed_text_is_empty(&self) -> bool {
        match &self.screen {
            Screen::Onboarding(name) => name.editor().is_none_or(TextEditor::is_empty),
            Screen::Join(form) => form.host().is_empty() && form.pin().is_empty(),
            Screen::Session => self.input.is_empty(),
            Screen::Home | Screen::Nearby | Screen::Waiting(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TimeDisplay;
    use skeleton_core::Timestamp;

    #[test]
    fn timestamps_format_as_hours_and_minutes() {
        // 2026-01-01T10:02:30Z
        let timestamp = Timestamp::from_unix_millis(1_767_261_750_000);
        assert_eq!(TimeDisplay::Utc.format(timestamp).as_deref(), Some("10:02"));
        assert_eq!(
            TimeDisplay::FixedOffset(-90).format(timestamp).as_deref(),
            Some("08:32")
        );
        assert_eq!(
            TimeDisplay::FixedOffset(14 * 60)
                .format(timestamp)
                .as_deref(),
            Some("00:02")
        );
        assert_eq!(TimeDisplay::Hidden.format(timestamp), None);
    }
}
