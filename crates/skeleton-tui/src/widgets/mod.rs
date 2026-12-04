//! Reusable Ratatui widgets.
//!
//! Widgets only read the model and draw it. Text widgets that need a visible
//! cursor also expose the cursor position for [`crate::render`] to place.

pub mod action_bar;
pub mod chat;
pub mod dialog;
pub mod header;
pub mod help;
pub mod input;
pub mod participants;
pub mod screens;
pub mod status_line;
pub mod tic_tac_toe;

pub use action_bar::ActionBar;
pub use chat::ChatPane;
pub use dialog::ConfirmDialog;
pub use header::SessionHeader;
pub use help::HelpOverlay;
pub use input::MessageInput;
pub use participants::ParticipantList;
pub use screens::{HomeView, JoinFormView, NameScreenView, NearbyView, TooSmallView, WaitingView};
pub use status_line::StatusLine;
pub use tic_tac_toe::{GamePanel, TicTacToeBoard};

use ratatui::style::Style;
use ratatui::widgets::{Block, BorderType};

/// Returns a bordered block with `title`, highlighted when `focused`.
pub(crate) fn pane<'a>(
    title: impl Into<ratatui::text::Line<'a>>,
    focused: bool,
    theme: &crate::theme::Theme,
) -> Block<'a> {
    let border: Style = if focused {
        theme.focused_border
    } else {
        theme.border
    };
    Block::bordered()
        .border_type(if focused {
            BorderType::Thick
        } else {
            BorderType::Plain
        })
        .border_style(border)
        .title(title)
        .title_style(theme.title)
}
