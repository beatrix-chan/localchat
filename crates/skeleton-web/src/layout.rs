//! Responsive layout policy for the browser shell.
//!
//! The browser reads [`WIDE_LAYOUT_MIN_WIDTH_PX`] from the shell's
//! `data-wide-min-width-px` attribute and evaluates the same rule with
//! `matchMedia`. Applications that write a matching CSS media query use the
//! same value.

/// The narrowest viewport, in CSS pixels, that shows Chat and Participants
/// side by side.
pub const WIDE_LAYOUT_MIN_WIDTH_PX: u32 = 768;

/// How the session screen arranges its regions.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum LayoutMode {
    /// Chat and Participants side by side.
    Wide,
    /// Chat first; Participants behind the `Participants` disclosure button.
    Narrow,
}

impl LayoutMode {
    /// Returns the layout for a viewport `width_px` CSS pixels wide.
    #[must_use]
    pub const fn for_width(width_px: u32) -> Self {
        if width_px >= WIDE_LAYOUT_MIN_WIDTH_PX {
            Self::Wide
        } else {
            Self::Narrow
        }
    }

    /// Returns whether Participants are reached through a disclosure
    /// control instead of being shown beside Chat.
    #[must_use]
    pub const fn participants_collapsible(self) -> bool {
        matches!(self, Self::Narrow)
    }
}
