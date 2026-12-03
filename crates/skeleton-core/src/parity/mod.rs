//! The post-development terminology and capability-parity harness.
//!
//! Enabled by the `parity` feature, which each product turns on only for
//! its own tests. The harness never links one product into the other:
//!
//! - [`canonical_catalog`] returns approved server event sequences for one
//!   realm, each with the [`NormalizedOutcome`] every product must show.
//! - Each product suite feeds the frames through its own client adapter,
//!   normalizes what that adapter shows, and records it in a
//!   [`ParityReport`]. Two products agree when both match the same approved
//!   outcomes, so no result passes between them.
//! - [`scan_product_tree`] and [`manifest_dependencies`] let each suite
//!   prove that it imports, embeds, and depends on nothing from the other
//!   product.

mod boundary;
mod catalog;
mod outcome;

#[cfg(test)]
mod tests;

pub use boundary::{manifest_dependencies, scan_product_tree, BoundaryViolation};
pub use catalog::{
    canonical_catalog, CanonicalCase, CatalogError, GUEST, GUEST_NAME, HOST, HOST_NAME,
    OTHER_SESSION, RENAMED_GUEST, SESSION,
};
pub use outcome::{
    compare, Alias, Mismatch, NormalizedConnection, NormalizedGame, NormalizedGameStatus,
    NormalizedInvitation, NormalizedMessage, NormalizedOutcome, NormalizedParticipant,
    NormalizedSession, OutcomeArea, ParityReport,
};
