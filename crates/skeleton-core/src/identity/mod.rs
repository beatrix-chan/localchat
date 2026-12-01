//! Display-name identity rules shared by every LocalChat product.
//!
//! Core generates, validates, and sanitizes display names so the TUI, the web
//! client, and server-side revalidation apply one set of rules. A display name
//! is a public, non-authenticating label. Authorization, message ownership,
//! game turns, and file-transfer identity always use
//! [`ParticipantId`](crate::ParticipantId).

mod adjectives;
mod animals;
mod disambiguation;
mod name;

pub use adjectives::ADJECTIVES;
pub use animals::ANIMALS;
pub use disambiguation::{label_participants, ParticipantLabel, MIN_PARTICIPANT_SUFFIX_CHARS};
pub use name::{
    generate_display_name, initial_display_name, sanitize_display_name, validate_display_name,
    DisplayName, InitialDisplayName, InvalidCharacterClass, NameError, NamePolicy, NamePolicyError,
    DEFAULT_DISPLAY_NAME_MAX_BYTES, DISPLAY_NAME_MAX_BYTES_LIMIT, GENERATED_DISPLAY_NAME_MAX_BYTES,
};
