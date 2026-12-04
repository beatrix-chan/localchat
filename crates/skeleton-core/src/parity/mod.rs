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
//! - [`check_terminology`] checks the text one product shows against the
//!   approved labels, hosting context, and isolation notice for its realm.
//! - [`check_feature_inventory`] and [`check_declaration`] check the
//!   documentation site against [`FEATURE_INVENTORY`] and both LocalSend
//!   declaration files against [`LOCALSEND_DECLARATION`].

mod boundary;
mod catalog;
mod documentation;
mod outcome;
mod terminology;

#[cfg(test)]
mod tests;

pub use boundary::{manifest_dependencies, scan_product_tree, BoundaryViolation};
pub use catalog::{
    canonical_catalog, CanonicalCase, CatalogError, GUEST, GUEST_NAME, HOST, HOST_NAME,
    OTHER_SESSION, RENAMED_GUEST, SESSION,
};
pub use documentation::{
    check_declaration, check_feature_inventory, gives_feature_instructions, Availability,
    DeclarationFinding, DeclarationState, DeclaredReference, DocumentedFeature, FeatureFinding,
    LocalSendDeclaration, DECLARATION_FILES, FEATURE_INVENTORY, LOCALSEND_DECLARATION,
    PLANNED_MARKER, UNAVAILABLE_MARKERS,
};
pub use outcome::{
    compare, Alias, Mismatch, NormalizedConnection, NormalizedGame, NormalizedGameStatus,
    NormalizedInvitation, NormalizedMessage, NormalizedOutcome, NormalizedParticipant,
    NormalizedSession, OutcomeArea, ParityReport,
};
pub use terminology::{
    ambiguous_labels, check_terminology, normalize_whitespace, TerminologyFinding,
    TerminologyProfile, TerminologyReport, TextSurface, AMBIGUOUS_REALM_LABELS, HOSTED_WEB_SESSION,
    ISOLATION_NOTICE, LOCAL_NETWORK_SESSION, NEARBY_SESSIONS, PUBLIC_DEMO, SHARED_LABELS,
};
