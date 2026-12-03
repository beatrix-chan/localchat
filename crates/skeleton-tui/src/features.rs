//! Capability gates for optional TUI features.
//!
//! Tic-tac-toe, Nearby sessions, and file transfer keep their keyboard
//! shortcuts and action-bar entries in every build. While a feature is not
//! available, its shortcut shows a typed notice instead of acting, and help
//! marks it as not available. File transfer also requires the serving
//! instance to advertise it in the session snapshot.

use skeleton_core::protocol::ErrorCode;
use std::borrow::Cow;

/// An optional, capability-gated feature.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Feature {
    /// Tic-tac-toe invitations, board, and moves.
    TicTacToe,
    /// Opt-in LAN discovery of local network sessions.
    NearbySessions,
    /// Consent-based file transfer.
    FileTransfer,
}

impl Feature {
    /// Every optional feature.
    pub const ALL: [Self; 3] = [Self::TicTacToe, Self::NearbySessions, Self::FileTransfer];

    /// Returns the user-facing label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::TicTacToe => "Tic-tac-toe",
            Self::NearbySessions => "Nearby sessions",
            Self::FileTransfer => "File transfer",
        }
    }
}

/// Whether the application build provides a feature.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Availability {
    /// The application implements the feature.
    Available,
    /// The feature is planned and not available in this build.
    #[default]
    Planned,
}

/// The availability of every optional feature in one application build.
///
/// Every feature defaults to [`Availability::Planned`]; an application turns
/// a feature on only once it implements it.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct TuiFeatures {
    /// Tic-tac-toe.
    pub tic_tac_toe: Availability,
    /// Nearby sessions.
    pub nearby_sessions: Availability,
    /// File transfer.
    pub file_transfer: Availability,
}

impl TuiFeatures {
    /// Every feature planned.
    pub const PLANNED: Self = Self {
        tic_tac_toe: Availability::Planned,
        nearby_sessions: Availability::Planned,
        file_transfer: Availability::Planned,
    };

    /// Returns the build availability of `feature`.
    #[must_use]
    pub const fn availability(&self, feature: Feature) -> Availability {
        match feature {
            Feature::TicTacToe => self.tic_tac_toe,
            Feature::NearbySessions => self.nearby_sessions,
            Feature::FileTransfer => self.file_transfer,
        }
    }
}

/// Whether a feature can be used right now.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FeatureStatus {
    /// The feature can be used.
    Available,
    /// The feature is not available in this build.
    Planned,
    /// The serving instance has the feature disabled.
    DisabledByServer,
}

impl FeatureStatus {
    /// Returns whether the feature can be used.
    #[must_use]
    pub const fn is_available(self) -> bool {
        matches!(self, Self::Available)
    }

    /// Returns the notice shown when the feature's shortcut is pressed while
    /// unavailable, or `None` when it is available.
    #[must_use]
    pub fn unavailable_notice(self, feature: Feature) -> Option<Cow<'static, str>> {
        match self {
            Self::Available => None,
            Self::Planned => Some(Cow::Owned(format!(
                "{} is not available in this version.",
                feature.label()
            ))),
            Self::DisabledByServer => {
                Some(Cow::Borrowed(ErrorCode::FeatureUnavailable.safe_message()))
            }
        }
    }
}

/// Whether Nearby sessions discovery is running.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum DiscoveryState {
    /// Discovery is off. This is always the starting state.
    #[default]
    Off,
    /// The user turned discovery on.
    On,
}

impl DiscoveryState {
    /// Returns the visible label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
        }
    }
}
