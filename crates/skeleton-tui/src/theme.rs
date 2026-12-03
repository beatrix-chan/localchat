//! Styles and status symbols used by the shared widgets.
//!
//! Every state that the widgets show with color or a symbol also has a text
//! label, so the interface stays readable in monochrome terminals.

use ratatui::style::{Color, Modifier, Style};

/// Widget styles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Theme {
    /// Body text.
    pub text: Style,
    /// Secondary text such as timestamps and hints.
    pub muted: Style,
    /// Pane and screen titles.
    pub title: Style,
    /// Participant names and other emphasis.
    pub accent: Style,
    /// The selected list entry or board cell.
    pub selected: Style,
    /// Borders of unfocused panes.
    pub border: Style,
    /// Borders of the focused pane.
    pub focused_border: Style,
    /// Key names in the action bar and help.
    pub key: Style,
    /// Shortcuts whose feature is unavailable.
    pub disabled: Style,
    /// Informational status messages.
    pub info: Style,
    /// Success status messages.
    pub success: Style,
    /// Warnings.
    pub warning: Style,
    /// Errors.
    pub error: Style,
}

impl Theme {
    /// The default theme, using the terminal's 16 named colors.
    pub const DEFAULT: Self = Self {
        text: Style::new(),
        muted: Style::new().fg(Color::DarkGray),
        title: Style::new().add_modifier(Modifier::BOLD),
        accent: Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
        selected: Style::new().add_modifier(Modifier::REVERSED),
        border: Style::new().fg(Color::DarkGray),
        focused_border: Style::new().fg(Color::Cyan),
        key: Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        disabled: Style::new().fg(Color::DarkGray).add_modifier(Modifier::DIM),
        info: Style::new().fg(Color::Cyan),
        success: Style::new().fg(Color::Green),
        warning: Style::new().fg(Color::Yellow),
        error: Style::new().fg(Color::Red).add_modifier(Modifier::BOLD),
    };

    /// A theme with no colors, only bold, dim, and reversed text.
    pub const MONOCHROME: Self = Self {
        text: Style::new(),
        muted: Style::new().add_modifier(Modifier::DIM),
        title: Style::new().add_modifier(Modifier::BOLD),
        accent: Style::new().add_modifier(Modifier::BOLD),
        selected: Style::new().add_modifier(Modifier::REVERSED),
        border: Style::new(),
        focused_border: Style::new().add_modifier(Modifier::BOLD),
        key: Style::new().add_modifier(Modifier::BOLD),
        disabled: Style::new().add_modifier(Modifier::DIM),
        info: Style::new(),
        success: Style::new(),
        warning: Style::new().add_modifier(Modifier::BOLD),
        error: Style::new().add_modifier(Modifier::BOLD),
    };
}

impl Default for Theme {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Symbols for presence and separators.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Symbols {
    /// A connected participant or connection.
    pub connected: &'static str,
    /// A participant in a reconnect grace period.
    pub grace_period: &'static str,
    /// No connection.
    pub offline: &'static str,
    /// A pending join request.
    pub pending: &'static str,
    /// Separates header fields.
    pub separator: &'static str,
    /// Marks cut-off text.
    pub ellipsis: &'static str,
    /// Whether the tic-tac-toe board uses box-drawing characters instead of
    /// `+`, `-`, and `|`.
    pub box_drawing: bool,
}

impl Symbols {
    /// Unicode symbols.
    pub const UNICODE: Self = Self {
        connected: "●",
        grace_period: "◌",
        offline: "○",
        pending: "?",
        separator: " · ",
        ellipsis: "…",
        box_drawing: true,
    };

    /// ASCII-only symbols for terminals with limited character support.
    pub const ASCII: Self = Self {
        connected: "*",
        grace_period: "~",
        offline: "o",
        pending: "?",
        separator: " | ",
        ellipsis: "...",
        box_drawing: false,
    };
}

impl Default for Symbols {
    fn default() -> Self {
        Self::UNICODE
    }
}
