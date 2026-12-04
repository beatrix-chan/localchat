//! Reusable browser interface components for LocalChat products.
//!
//! The crate has two halves:
//!
//! - Rust helpers that render the semantic HTML shell ([`render_shell`]),
//!   expose the embedded JavaScript modules ([`SHELL_MODULES`]), and model
//!   origin-derived endpoints ([`PageOrigin`], [`EndpointPaths`]) and the
//!   responsive layout rule ([`LayoutMode`]).
//! - Hand-written ES modules under `static/` that run in the browser with no
//!   framework, package manager, bundler, or build step:
//!   - `shell.js` mounts the shell and performs effects,
//!   - `reducer.js` applies canonical server events to the view model,
//!   - `render.js` and `viewport.js` update the DOM and keep the chat
//!     scroll position,
//!   - `protocol.js`, `connection.js`, and `endpoints.js` build envelopes,
//!     own the WebSocket, and derive URLs from `window.location.origin`.
//!
//! The browser never authorizes an action. Commands go to the server, and
//! only canonical server events change session, presence, chat, or game
//! state. A rejected command changes only status and pending state.
//!
//! The application serves the modules and supplies branding, copy, icons,
//! hooks for display-name generation and storage, and its stylesheet. The
//! crate holds no theme values or product branding.

pub mod assets;
pub mod endpoint;
pub mod features;
pub mod labels;
pub mod layout;
pub mod shell;

#[cfg(test)]
mod tests;

pub use assets::{shell_module, WebAsset, DEFAULT_ENTRY_MODULE, SHELL_MODULES};
pub use endpoint::{EndpointError, EndpointPaths, OriginScheme, PageOrigin, SESSION_PLACEHOLDER};
pub use features::{Availability, WebFeatures};
pub use labels::{realm_label, REQUIRED_LABELS};
pub use layout::{LayoutMode, WIDE_LAYOUT_MIN_WIDTH_PX};
pub use shell::{
    escape_html, render_shell, IconLink, IconRel, ServerDetail, ShellError, ShellOptions,
    StylingPath, DAISYUI_CDN_INTEGRITY, DAISYUI_CDN_STYLESHEET, DEFAULT_CHAT_DISPLAY_LIMIT,
    TAILWIND_BROWSER_CDN_INTEGRITY, TAILWIND_BROWSER_CDN_SCRIPT,
};
