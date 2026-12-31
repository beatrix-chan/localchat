//! Offline help content rendered natively in the terminal.
//!
//! Help is structured data built in this crate, so it works without a
//! network connection and never embeds the documentation site. Sections for
//! capability-gated features describe the feature as not available until the
//! application turns it on.

use crate::features::{Feature, FeatureStatus};
use crate::shortcuts::{shortcuts_for, ShortcutCondition, ShortcutContext};
use crate::status::ErrorCategory;
use std::borrow::Cow;

/// Feature availability that changes help text.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct HelpContext {
    /// Tic-tac-toe availability.
    pub tic_tac_toe: FeatureStatus,
    /// Nearby sessions availability.
    pub nearby_sessions: FeatureStatus,
    /// File transfer availability.
    pub file_transfer: FeatureStatus,
}

impl HelpContext {
    /// Returns the availability of `feature`.
    #[must_use]
    pub const fn status(&self, feature: Feature) -> FeatureStatus {
        match feature {
            Feature::TicTacToe => self.tic_tac_toe,
            Feature::NearbySessions => self.nearby_sessions,
            Feature::FileTransfer => self.file_transfer,
        }
    }
}

/// One help entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HelpItem {
    /// A paragraph of explanation.
    Text(Cow<'static, str>),
    /// A key and what it does.
    Key {
        /// The keys.
        keys: &'static str,
        /// The action.
        label: Cow<'static, str>,
    },
    /// A sub-heading inside a section.
    Subheading(&'static str),
}

/// One help section.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HelpSection {
    /// The section title.
    pub title: &'static str,
    /// The entries.
    pub items: Vec<HelpItem>,
}

const SHORTCUT_CONTEXTS: [ShortcutContext; 12] = [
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
];

const NOT_AVAILABLE: &str = " (not available in this version)";

fn text(value: &'static str) -> HelpItem {
    HelpItem::Text(Cow::Borrowed(value))
}

fn availability_note(feature: Feature, status: FeatureStatus) -> Option<HelpItem> {
    status
        .unavailable_notice(feature)
        .map(|notice| HelpItem::Text(Cow::Owned(format!("Status: {notice}"))))
}

/// Returns every help section for the current feature availability.
#[must_use]
pub fn help_sections(context: &HelpContext) -> Vec<HelpSection> {
    vec![
        shortcuts_section(context),
        HelpSection {
            title: "Display names",
            items: vec![
                text("Before your first session you get a random name such as brave-otter-42. Press Enter to use it, R for a new one, or E to edit it."),
                text("Names use lowercase letters, digits, and hyphens. Your confirmed name is saved on this device for next time."),
                text("A display name is a public label, not a login. Two people may share a name; the participant list then adds a short ID after each one."),
            ],
        },
        HelpSection {
            title: "Local network sessions",
            items: vec![
                text("Create session hosts a local network session on this device. You are the host and receive a six-digit PIN."),
                text("Join session connects to a host on your local network. Enter the host address and the PIN; the host then approves or rejects your request."),
                text("The PIN is a convenience code, not a password. Share it only with people you invite."),
                text("Sessions are temporary. Chat, participants, and games are kept in memory and removed when the session ends."),
                text("Local network sessions are separate from hosted web sessions. You cannot join a hosted web session from here."),
            ],
        },
        feature_section(
            "Nearby sessions",
            Feature::NearbySessions,
            context.nearby_sessions,
            vec![
                text("Nearby sessions lists local network sessions advertised on your current network. It stays off until you turn it on, and the Participants pane shows whether it is on or off."),
                text("Press N on the start screen to open Nearby sessions, then O to turn it on or off. In a session, Ctrl+N turns it on or off. While it is on, a session you host is advertised to nearby devices, unless only this device can join it."),
                text("Press R to refresh the list. Select a session and press Enter to open Join session with its address filled in. You still enter the PIN, and the host still approves your request."),
                text("It never lists hosted web sessions or sessions outside your network. Advertisements hold no PIN, messages, or participant list."),
            ],
        ),
        HelpSection {
            title: "Chat",
            items: vec![
                text("Type a message and press Enter to send it. Messages appear in the order the server accepts them."),
                text("When you scroll up, new messages do not move your view. Press Ctrl+End to return to the newest message."),
                text("When you join, you see the recent messages the server still holds. Nothing is saved after the session ends."),
            ],
        },
        feature_section(
            "Tic-tac-toe",
            Feature::TicTacToe,
            context.tic_tac_toe,
            vec![
                text("Select a participant in Participants and press Ctrl+G to invite them. When you are invited, press Ctrl+G to open the board, then Y to accept or N to decline."),
                text("Use the arrow keys to choose a cell and Enter to place your mark, or press the cell number, 0 to 8. The server checks every move and decides the turn, wins, and draws, so a move can be rejected."),
                text("The board shows the players' marks, whose turn it is, and the result. Chat stays visible while the board is open; Esc closes the board."),
            ],
        ),
        feature_section(
            "File transfer",
            Feature::FileTransfer,
            context.file_transfer,
            vec![
                text("A file is sent only after the receiver accepts the request. Each request names the file and its size."),
                text("To send, select a participant in Participants, press Ctrl+F, then N and enter the file's path. To answer, press Ctrl+F, then A to accept or R to reject."),
                text("When an accepted file is ready, press S and choose a folder. Existing files are not overwritten."),
                text("Received files are never opened or run automatically. You choose whether to save each one."),
            ],
        ),
        errors_section(),
    ]
}

fn feature_section(
    title: &'static str,
    feature: Feature,
    status: FeatureStatus,
    mut items: Vec<HelpItem>,
) -> HelpSection {
    if let Some(note) = availability_note(feature, status) {
        items.insert(0, note);
    }
    HelpSection { title, items }
}

fn shortcuts_section(context: &HelpContext) -> HelpSection {
    let mut items = vec![text(
        "Press ? to open help when you are not typing, or F1 at any time.",
    )];
    for shortcut_context in SHORTCUT_CONTEXTS {
        items.push(HelpItem::Subheading(shortcut_context.heading()));
        for shortcut in shortcuts_for(shortcut_context) {
            let label = match shortcut.condition {
                ShortcutCondition::Feature(feature) if !context.status(feature).is_available() => {
                    Cow::Owned(format!("{}{NOT_AVAILABLE}", shortcut.label))
                }
                ShortcutCondition::Host => Cow::Owned(format!("{} (host only)", shortcut.label)),
                _ => Cow::Borrowed(shortcut.label),
            };
            items.push(HelpItem::Key {
                keys: shortcut.keys,
                label,
            });
        }
    }
    HelpSection {
        title: "Keyboard shortcuts",
        items,
    }
}

fn errors_section() -> HelpSection {
    let mut items = vec![text(
        "Errors show a code and a short explanation in the status line. Press Esc to dismiss one.",
    )];
    for category in ErrorCategory::ALL {
        let codes: Vec<&'static str> = category.codes().map(|code| code.as_str()).collect();
        items.push(HelpItem::Subheading(category.label()));
        items.push(HelpItem::Text(Cow::Owned(format!(
            "{} Codes: {}.",
            category.description(),
            codes.join(", ")
        ))));
    }
    HelpSection {
        title: "Error messages",
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::{help_sections, HelpContext, HelpItem};
    use crate::features::FeatureStatus;

    fn context(status: FeatureStatus) -> HelpContext {
        HelpContext {
            tic_tac_toe: status,
            nearby_sessions: status,
            file_transfer: status,
        }
    }

    fn all_text(context: &HelpContext) -> String {
        help_sections(context)
            .iter()
            .flat_map(|section| {
                std::iter::once(section.title.to_owned()).chain(section.items.iter().map(|item| {
                    match item {
                        HelpItem::Text(text) => text.to_string(),
                        HelpItem::Key { keys, label } => format!("{keys} {label}"),
                        HelpItem::Subheading(heading) => (*heading).to_owned(),
                    }
                }))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn help_covers_every_required_topic() {
        let sections = help_sections(&context(FeatureStatus::Planned));
        let titles: Vec<&str> = sections.iter().map(|section| section.title).collect();
        assert_eq!(
            titles,
            [
                "Keyboard shortcuts",
                "Display names",
                "Local network sessions",
                "Nearby sessions",
                "Chat",
                "Tic-tac-toe",
                "File transfer",
                "Error messages",
            ]
        );
    }

    #[test]
    fn planned_features_are_marked_not_available() {
        let planned = all_text(&context(FeatureStatus::Planned));
        assert!(planned.contains("Tic-tac-toe is not available in this version."));
        assert!(planned.contains("Nearby sessions is not available in this version."));
        assert!(planned.contains("File transfer is not available in this version."));
        assert!(planned.contains("Tic-tac-toe (not available in this version)"));

        let available = all_text(&context(FeatureStatus::Available));
        assert!(!available.contains("not available in this version"));
    }

    #[test]
    fn help_avoids_ambiguous_realm_labels() {
        let text = all_text(&context(FeatureStatus::Available)).to_lowercase();
        for ambiguous in ["local session", "cloud session", "remote session"] {
            assert!(!text.contains(ambiguous), "{ambiguous}");
        }
        assert!(text.contains("local network session"));
        assert!(text.contains("hosted web session"));
    }
}
