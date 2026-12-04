//! Reusable terminal interface components for LocalChat products.
//!
//! The crate is built around one pure application model, [`TuiModel`]:
//!
//! - [`keymap::map_key`] turns crossterm key events into semantic
//!   [`TuiAction`] values.
//! - [`TuiModel::update`], [`TuiModel::apply_server_event`], and
//!   [`TuiModel::apply_connection`] reduce actions, canonical server events,
//!   and connection reports, and return [`TuiEffect`] values.
//! - The application performs each effect: it owns networking, the local
//!   server, secure randomness, and product-local storage.
//! - [`render`] draws the model with Ratatui using the responsive
//!   [`layout::LayoutPolicy`].
//!
//! The model never authorizes an action. Commands go to the server, and only
//! canonical server events change session, presence, chat, or game state.
//! Display names are generated and validated by `skeleton-core`. Product
//! branding, logos, and welcome copy come from the application through
//! [`Branding`].

pub mod action;
pub mod chat;
pub mod connection;
pub mod editor;
mod events;
pub mod features;
pub mod game;
pub mod help;
pub mod join;
pub mod keymap;
pub mod layout;
pub mod model;
pub mod nearby;
pub mod onboarding;
mod reducer;
mod render;
pub mod roster;
pub mod session;
pub mod shortcuts;
pub mod status;
pub mod text;
pub mod theme;
pub mod widgets;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

pub use action::{ScrollStep, TuiAction, TuiEffect};
pub use chat::{ChatLog, ChatScroll, ChatViewport};
pub use connection::{ConnectionEvent, ConnectionState};
pub use editor::{CharacterFilter, EditAction, TextEditor};
pub use events::realm_label;
pub use features::{Availability, DiscoveryState, Feature, FeatureStatus, TuiFeatures};
pub use join::{HostAddress, JoinForm};
pub use layout::LayoutPolicy;
pub use model::{
    Branding, Confirmation, Focus, Modal, Screen, TimeDisplay, TuiConfig, TuiModel, Waiting,
};
pub use nearby::{NearbyList, NearbySession};
pub use render::{render, MESSAGE_PLACEHOLDER};
pub use status::{ErrorCategory, StatusLevel, StatusMessage};
pub use theme::{Symbols, Theme};

/// The crossterm version that matches the Ratatui backend, re-exported so
/// applications read terminal events with the same types this crate maps.
pub use ratatui::crossterm;
