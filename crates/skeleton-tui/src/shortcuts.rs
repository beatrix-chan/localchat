//! The keyboard shortcut catalog shared by the action bar and help.
//!
//! [`crate::keymap`] implements these bindings. Keeping one catalog means the
//! action bar, help, and key handling describe the same shortcuts.

use crate::features::Feature;
use crate::model::{Focus, Modal, Screen, TuiModel};
use ShortcutCondition::{Always, Host};
use ShortcutContext as C;

/// Where a shortcut applies.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ShortcutContext {
    /// Every screen.
    Everywhere,
    /// The display-name screen showing the offered name.
    NameReview,
    /// The display-name editor.
    NameEditing,
    /// The start screen with session choices.
    Home,
    /// The Join session form.
    JoinForm,
    /// The Nearby sessions list.
    Nearby,
    /// Waiting for a session to be created or a join to be approved.
    Waiting,
    /// The session view with the message field focused.
    Session,
    /// The Participants list.
    Participants,
    /// The Tic-tac-toe board.
    TicTacToe,
    /// The help overlay.
    Help,
    /// A confirmation dialog.
    Confirm,
}

impl ShortcutContext {
    /// Returns the heading used in help.
    #[must_use]
    pub const fn heading(self) -> &'static str {
        match self {
            Self::Everywhere => "Everywhere",
            Self::NameReview => "Display name",
            Self::NameEditing => "Editing the display name",
            Self::Home => "Start screen",
            Self::JoinForm => "Join session form",
            Self::Nearby => "Nearby sessions",
            Self::Waiting => "Waiting",
            Self::Session => "Session",
            Self::Participants => "Participants",
            Self::TicTacToe => "Tic-tac-toe",
            Self::Help => "Help",
            Self::Confirm => "Confirmation",
        }
    }
}

/// When a shortcut is offered.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ShortcutCondition {
    /// Always.
    Always,
    /// Only to the host, according to canonical presence.
    Host,
    /// Only while the feature is available; otherwise the shortcut shows a
    /// notice.
    Feature(Feature),
}

/// One keyboard shortcut.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Shortcut {
    /// The keys, as shown to the user.
    pub keys: &'static str,
    /// What the shortcut does.
    pub label: &'static str,
    /// Where it applies.
    pub context: ShortcutContext,
    /// When it is offered.
    pub condition: ShortcutCondition,
    /// Whether the action bar shows it.
    pub action_bar: bool,
}

const fn shortcut(
    keys: &'static str,
    label: &'static str,
    context: ShortcutContext,
    condition: ShortcutCondition,
    action_bar: bool,
) -> Shortcut {
    Shortcut {
        keys,
        label,
        context,
        condition,
        action_bar,
    }
}

/// Every shortcut, grouped by context in help order.
pub const SHORTCUTS: &[Shortcut] = &[
    shortcut("F1", "Help", C::Everywhere, Always, true),
    shortcut("?", "Help, when not typing", C::Everywhere, Always, false),
    shortcut("Ctrl+C", "Quit", C::Everywhere, Always, true),
    shortcut("Enter", "Use this name", C::NameReview, Always, true),
    shortcut("R", "Generate a new name", C::NameReview, Always, true),
    shortcut("E", "Edit name", C::NameReview, Always, true),
    shortcut("Enter", "Save name", C::NameEditing, Always, true),
    shortcut("Esc", "Cancel", C::NameEditing, Always, true),
    shortcut("C", "Create session", C::Home, Always, true),
    shortcut("J", "Join session", C::Home, Always, true),
    shortcut(
        "N",
        "Nearby sessions",
        C::Home,
        ShortcutCondition::Feature(Feature::NearbySessions),
        true,
    ),
    shortcut("E", "Edit name", C::Home, Always, true),
    shortcut("Tab", "Next field", C::JoinForm, Always, true),
    shortcut("Enter", "Join session", C::JoinForm, Always, true),
    shortcut("Esc", "Back", C::JoinForm, Always, true),
    shortcut("O", "Turn on or off", C::Nearby, Always, true),
    shortcut("Up/Down", "Select", C::Nearby, Always, true),
    shortcut("Enter", "Join session", C::Nearby, Always, true),
    shortcut("R", "Refresh", C::Nearby, Always, true),
    shortcut("Esc", "Back", C::Nearby, Always, true),
    shortcut("Esc", "Cancel", C::Waiting, Always, true),
    shortcut("Enter", "Send", C::Session, Always, true),
    shortcut("Ctrl+L", "Leave session", C::Session, Always, true),
    shortcut("Ctrl+E", "End session", C::Session, Host, true),
    shortcut(
        "Ctrl+G",
        "Tic-tac-toe",
        C::Session,
        ShortcutCondition::Feature(Feature::TicTacToe),
        true,
    ),
    shortcut(
        "Ctrl+F",
        "Files",
        C::Session,
        ShortcutCondition::Feature(Feature::FileTransfer),
        true,
    ),
    shortcut("Tab", "Participants", C::Session, Always, true),
    shortcut(
        "Ctrl+N",
        "Nearby sessions on or off",
        C::Session,
        ShortcutCondition::Feature(Feature::NearbySessions),
        false,
    ),
    shortcut(
        "F2 or Ctrl+P",
        "Participants view",
        C::Session,
        Always,
        false,
    ),
    shortcut("PgUp/PgDn", "Scroll chat", C::Session, Always, false),
    shortcut(
        "Up/Down",
        "Scroll chat by one message",
        C::Session,
        Always,
        false,
    ),
    shortcut(
        "Ctrl+Home/Ctrl+End",
        "Oldest or newest messages",
        C::Session,
        Always,
        false,
    ),
    shortcut("Esc", "Dismiss status", C::Session, Always, false),
    shortcut("Up/Down", "Select", C::Participants, Always, true),
    shortcut("A", "Approve join", C::Participants, Host, true),
    shortcut("R", "Reject join", C::Participants, Host, true),
    shortcut(
        "Ctrl+G",
        "Invite to Tic-tac-toe",
        C::Participants,
        ShortcutCondition::Feature(Feature::TicTacToe),
        true,
    ),
    shortcut("Esc", "Back to message", C::Participants, Always, true),
    shortcut("Arrow keys", "Move", C::TicTacToe, Always, true),
    shortcut("Enter", "Place mark", C::TicTacToe, Always, true),
    shortcut(
        "0-8",
        "Place mark in that cell",
        C::TicTacToe,
        Always,
        false,
    ),
    shortcut("Y", "Accept invitation", C::TicTacToe, Always, false),
    shortcut("N", "Decline invitation", C::TicTacToe, Always, false),
    shortcut("Tab", "Back to message", C::TicTacToe, Always, false),
    shortcut("Esc", "Close board", C::TicTacToe, Always, true),
    shortcut("Up/Down", "Scroll", C::Help, Always, true),
    shortcut("PgUp/PgDn", "Page", C::Help, Always, false),
    shortcut("Esc", "Close help", C::Help, Always, true),
    shortcut("Y or Enter", "Confirm", C::Confirm, Always, true),
    shortcut("N or Esc", "Cancel", C::Confirm, Always, true),
];

/// Returns the shortcuts for `context`, in catalog order.
pub fn shortcuts_for(context: ShortcutContext) -> impl Iterator<Item = &'static Shortcut> {
    SHORTCUTS
        .iter()
        .filter(move |shortcut| shortcut.context == context)
}

/// One action-bar entry.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ActionHint {
    /// The keys.
    pub keys: &'static str,
    /// The action label.
    pub label: &'static str,
    /// Whether the action is available. Unavailable actions stay visible and
    /// show a notice when pressed.
    pub enabled: bool,
    /// Whether the action bar keeps room for this entry on every screen,
    /// such as Help and Quit.
    pub pinned: bool,
}

impl TuiModel {
    /// Returns the shortcut context for the current screen, overlay, and
    /// focus.
    #[must_use]
    pub fn shortcut_context(&self) -> ShortcutContext {
        if self.help().is_some() {
            return ShortcutContext::Help;
        }
        match self.modal() {
            Some(Modal::Confirm(_)) => return ShortcutContext::Confirm,
            Some(Modal::Participants) => return ShortcutContext::Participants,
            None => {}
        }
        match self.screen() {
            Screen::Onboarding(screen) if screen.editor().is_some() => ShortcutContext::NameEditing,
            Screen::Onboarding(_) => ShortcutContext::NameReview,
            Screen::Home => ShortcutContext::Home,
            Screen::Join(_) => ShortcutContext::JoinForm,
            Screen::Nearby => ShortcutContext::Nearby,
            Screen::Waiting(_) => ShortcutContext::Waiting,
            Screen::Session => match self.focus() {
                Focus::Input => ShortcutContext::Session,
                Focus::Participants => ShortcutContext::Participants,
                Focus::Game => ShortcutContext::TicTacToe,
            },
        }
    }

    /// Returns the action-bar entries for the current context, followed by
    /// Help and Quit.
    #[must_use]
    pub fn action_hints(&self) -> Vec<ActionHint> {
        let context = self.shortcut_context();
        shortcuts_for(context)
            .chain(shortcuts_for(ShortcutContext::Everywhere))
            .filter(|shortcut| shortcut.action_bar)
            .filter_map(|shortcut| {
                let enabled = match shortcut.condition {
                    ShortcutCondition::Always => true,
                    ShortcutCondition::Host if self.is_host() => true,
                    ShortcutCondition::Host => return None,
                    ShortcutCondition::Feature(feature) => {
                        self.feature_status(feature).is_available()
                    }
                };
                Some(ActionHint {
                    keys: shortcut.keys,
                    label: shortcut.label,
                    enabled,
                    pinned: shortcut.context == ShortcutContext::Everywhere,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{shortcuts_for, ShortcutContext, SHORTCUTS};

    #[test]
    fn required_labels_are_in_the_catalog() {
        for label in [
            "Create session",
            "Join session",
            "Nearby sessions",
            "Send",
            "Tic-tac-toe",
            "Leave session",
            "End session",
            "Participants",
            "Help",
        ] {
            assert!(
                SHORTCUTS.iter().any(|shortcut| shortcut.label == label),
                "{label}"
            );
        }
    }

    #[test]
    fn every_context_offers_at_least_one_shortcut() {
        for context in [
            ShortcutContext::Everywhere,
            ShortcutContext::NameReview,
            ShortcutContext::NameEditing,
            ShortcutContext::Home,
            ShortcutContext::JoinForm,
            ShortcutContext::Nearby,
            ShortcutContext::Waiting,
            ShortcutContext::Session,
            ShortcutContext::Participants,
            ShortcutContext::TicTacToe,
            ShortcutContext::Help,
            ShortcutContext::Confirm,
        ] {
            assert!(shortcuts_for(context).next().is_some(), "{context:?}");
        }
    }
}
