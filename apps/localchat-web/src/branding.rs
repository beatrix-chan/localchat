//! LocalChat Web product copy and the browser shell configuration.
//!
//! The shared shell in `skeleton-web` renders these values but never
//! defines them, so all product copy lives here.

use crate::assets::{APP_ENTRY_PATH, ICONS, SHELL_MODULE_BASE, STYLESHEET_PATH};
use skeleton_core::Realm;
use skeleton_server::{ValidatedConfig, EVENTS_PATH};
use skeleton_web::{
    realm_label, Availability, EndpointError, EndpointPaths, ServerDetail, ShellOptions,
    StylingPath, WebFeatures,
};

/// The realm every LocalChat Web server serves.
pub const REALM: Realm = Realm::HostedWeb;

/// The product name in the page title and header.
pub const PRODUCT_NAME: &str = "LocalChat Web";

/// The heading of the first-run display-name screen.
pub const WELCOME_HEADING: &str = "Welcome to LocalChat Web";

/// The label that identifies the hosted service.
pub const PUBLIC_DEMO: &str = "Public demo";

/// The isolation notice, shown verbatim under the header.
pub const ISOLATION_NOTICE: &str = "Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.";

/// The session WebSocket route template. It must match the route
/// `skeleton-server` mounts; a test compares it with
/// [`skeleton_server::session_events_path`].
pub const SESSION_EVENTS_TEMPLATE: &str = "/api/sessions/{session}/events";

/// How the page loads presentation frameworks.
pub const STYLING: StylingPath = StylingPath::DaisyUiTailwindCdn;

/// Returns the shell options for a server with `config`.
///
/// Name and chat limits come from the server's validated Core policies, so
/// the browser bounds its input the same way the server validates it.
pub fn shell_options(config: &ValidatedConfig) -> Result<ShellOptions, EndpointError> {
    let endpoints = EndpointPaths::new(EVENTS_PATH, SESSION_EVENTS_TEMPLATE)?;
    let policies = config.limits().command_policies();
    let mut options = ShellOptions::new(PRODUCT_NAME, REALM, endpoints);
    options.welcome_heading = WELCOME_HEADING.to_owned();
    options.context_labels = vec![realm_label(REALM).to_owned(), PUBLIC_DEMO.to_owned()];
    options.notice = Some(ISOLATION_NOTICE.to_owned());
    options.server_details = server_details(config);
    options.styling = STYLING;
    options.stylesheet_href = STYLESHEET_PATH.to_owned();
    options.module_base = SHELL_MODULE_BASE.to_owned();
    options.entry_module = Some(APP_ENTRY_PATH.to_owned());
    options.icons = ICONS.iter().map(|icon| icon.link()).collect();
    // The shared server runs every game and transfer; the browser only
    // renders canonical state and sends commands. File controls still work
    // only when the session snapshot advertises file transfer, which the
    // server configuration leaves off by default.
    options.features = WebFeatures {
        tic_tac_toe: Availability::Available,
        file_transfer: Availability::Available,
    };
    options.name_policy = policies.names;
    options.chat_display_limit = policies.chat.history_capacity();
    Ok(options)
}

fn server_details(config: &ValidatedConfig) -> Vec<ServerDetail> {
    let creation = if config.capabilities().public_session_creation {
        "Allowed"
    } else {
        "Turned off on this server"
    };
    [
        ("Server", PRODUCT_NAME),
        ("Hosting", PUBLIC_DEMO),
        ("Sessions", "Temporary, kept in memory only"),
        ("New sessions", creation),
        ("LAN discovery", "Off"),
    ]
    .into_iter()
    .map(|(term, value)| ServerDetail {
        term: term.to_owned(),
        value: value.to_owned(),
    })
    .collect()
}
