//! Capability gates for optional browser features.
//!
//! The Tic-tac-toe and Files actions are always present in the action bar.
//! While a feature is not available they are marked `aria-disabled`, stay
//! focusable, and announce why instead of acting. File transfer also
//! requires the serving instance to advertise it in the session snapshot.

/// Whether the application build provides a feature.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Availability {
    /// The application implements the feature.
    Available,
    /// The feature is planned and not available in this build.
    #[default]
    Planned,
}

impl Availability {
    /// Returns the value written to the shell's `data-feature-*` attribute.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Planned => "planned",
        }
    }

    /// Returns whether the feature is available.
    #[must_use]
    pub const fn is_available(self) -> bool {
        matches!(self, Self::Available)
    }
}

/// The availability of every optional browser feature.
///
/// Every feature defaults to [`Availability::Planned`].
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct WebFeatures {
    /// Tic-tac-toe invitations, board, and moves.
    pub tic_tac_toe: Availability,
    /// Consent-based file transfer.
    pub file_transfer: Availability,
}

impl WebFeatures {
    /// Every feature planned.
    pub const PLANNED: Self = Self {
        tic_tac_toe: Availability::Planned,
        file_transfer: Availability::Planned,
    };
}
