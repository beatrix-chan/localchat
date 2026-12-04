//! Semantic input actions and the effects the application performs.
//!
//! Key presses map to [`TuiAction`] values through [`crate::keymap`]. The
//! model reduces actions and server events and returns [`TuiEffect`] values.
//! Effects are the only way the model asks for I/O, so the model itself stays
//! pure and testable.

use crate::chat::ChatScroll;
use crate::editor::EditAction;
use crate::game::GridMove;
use crate::join::HostAddress;
use skeleton_core::identity::DisplayName;
use skeleton_core::{ClientEvent, Pin};

/// A scroll step for scrollable views other than chat.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ScrollStep {
    /// One line up.
    LineUp,
    /// One line down.
    LineDown,
    /// One page up.
    PageUp,
    /// One page down.
    PageDown,
    /// The start.
    Top,
    /// The end.
    Bottom,
}

/// A semantic user action, independent of the key that produced it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TuiAction {
    /// Quit the application.
    Quit,
    /// Open offline help.
    OpenHelp,
    /// Close offline help.
    CloseHelp,
    /// Scroll offline help.
    ScrollHelp(ScrollStep),
    /// Go back: cancel an edit, close a view, or leave a form.
    Back,
    /// Edit the focused text field.
    Edit(EditAction),
    /// Insert pasted text into the focused text field.
    Paste(String),
    /// Submit the focused field or form; in a session this is Send.
    Submit,
    /// Move to the next field or pane.
    FocusNext,
    /// Accept the offered display name.
    AcceptName,
    /// Ask for a newly generated display name.
    RegenerateName,
    /// Edit the display name.
    EditName,
    /// Create session.
    CreateSession,
    /// Join session.
    JoinSession,
    /// Open the Nearby sessions screen. Opening it does not turn discovery
    /// on.
    NearbySessions,
    /// Turn Nearby sessions on or off.
    ToggleNearbySessions,
    /// List Nearby sessions again.
    RefreshNearbySessions,
    /// Scroll the chat view.
    ScrollChat(ChatScroll),
    /// Show the Participants view when the pane is collapsed.
    ShowParticipants,
    /// Select the previous participant list entry.
    SelectPrevious,
    /// Select the next participant list entry.
    SelectNext,
    /// Approve the selected join request.
    ApproveJoin,
    /// Reject the selected join request.
    RejectJoin,
    /// Open Tic-tac-toe or invite the selected participant.
    TicTacToe,
    /// Open file transfer.
    Files,
    /// Leave session, after confirmation.
    LeaveSession,
    /// End session for everyone, after confirmation.
    EndSession,
    /// Confirm the open confirmation dialog.
    Confirm,
    /// Cancel the open confirmation dialog.
    Cancel,
    /// Move the tic-tac-toe cursor.
    MoveGameCursor(GridMove),
    /// Place a mark at the tic-tac-toe cursor.
    PlaceMark,
    /// Move the tic-tac-toe cursor to cell `0` through `8` and place a mark
    /// there.
    PlaceMarkAt(u8),
    /// Accept the incoming tic-tac-toe invitation.
    AcceptInvitation,
    /// Decline the incoming tic-tac-toe invitation.
    DeclineInvitation,
    /// Dismiss the status message.
    DismissStatus,
}

/// Work the application performs for the model.
#[derive(Clone, Debug)]
pub enum TuiEffect {
    /// Exit the application. Leave any active session first.
    Quit,
    /// Store the confirmed display name in product-local storage.
    PreserveDisplayName(DisplayName),
    /// Generate a new display name with a secure random source and pass it to
    /// [`TuiModel::offer_display_name`](crate::TuiModel::offer_display_name).
    GenerateDisplayName,
    /// Host a local network session and send `session.create` with this
    /// display name.
    CreateSession {
        /// The confirmed display name.
        display_name: DisplayName,
    },
    /// Connect to `host` and send `session.join`.
    JoinSession {
        /// The host address the user typed.
        host: HostAddress,
        /// The six-digit PIN. Never log it.
        pin: Pin,
        /// The confirmed display name.
        display_name: DisplayName,
    },
    /// Stop a connection attempt that has not reached a session.
    CancelConnection,
    /// Send a command in the current session. The application adds the
    /// envelope, session identifier, and request identifier.
    Send(ClientEvent),
    /// Close the session connection, because the session ended.
    Disconnect,
    /// Start or stop Nearby sessions, then report the result with
    /// [`TuiModel::set_discovery`](crate::TuiModel::set_discovery).
    SetNearbySessions(bool),
    /// Browse for Nearby sessions while discovery is on, then pass the
    /// results to
    /// [`TuiModel::set_nearby_sessions`](crate::TuiModel::set_nearby_sessions).
    RefreshNearbySessions,
    /// Open the application's file-transfer view.
    OpenFileTransfer,
}
