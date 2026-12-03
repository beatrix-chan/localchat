//! Approved user-facing labels shared by every browser product.

use skeleton_core::Realm;

/// Starts a new session.
pub const CREATE_SESSION: &str = "Create session";
/// Joins a session with a PIN.
pub const JOIN_SESSION: &str = "Join session";
/// The participant list.
pub const PARTICIPANTS: &str = "Participants";
/// The chat region.
pub const CHAT: &str = "Chat";
/// The game action and view.
pub const TIC_TAC_TOE: &str = "Tic-tac-toe";
/// Submits a chat message.
pub const SEND: &str = "Send";
/// Leaves the current session.
pub const LEAVE_SESSION: &str = "Leave session";
/// Ends the session for everyone. Host only.
pub const END_SESSION: &str = "End session";

/// Every label the browser shell must show.
pub const REQUIRED_LABELS: [&str; 8] = [
    CREATE_SESSION,
    JOIN_SESSION,
    PARTICIPANTS,
    CHAT,
    TIC_TAC_TOE,
    SEND,
    LEAVE_SESSION,
    END_SESSION,
];

/// Returns the user-facing name of a realm's sessions.
#[must_use]
pub const fn realm_label(realm: Realm) -> &'static str {
    match realm {
        Realm::LocalNetwork => "Local network session",
        Realm::HostedWeb => "Hosted web session",
    }
}
