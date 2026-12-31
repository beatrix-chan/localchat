//! The semantic HTML browser shell.
//!
//! [`render_shell`] produces one complete page with the first-run name
//! screen, the create or join screen, a waiting screen, and the session
//! screen with its header, Chat, Participants and server, composer, action
//! bar, Tic-tac-toe, and status regions. `shell.js` mounts on the
//! `#localchat` element and only toggles `hidden`, ARIA state, and text.
//!
//! Accessible names, labels, keyboard order, focus targets, and live
//! regions come from the markup itself. Tailwind CSS utilities and daisyUI
//! component classes only add presentation, so the page keeps its behavior
//! when a CDN stylesheet or script fails to load.
//!
//! Product branding, copy such as the welcome heading and hosting notice,
//! icons, and the theme stylesheet come from the application through
//! [`ShellOptions`].

use crate::assets::DEFAULT_ENTRY_MODULE;
use crate::endpoint::{is_root_relative, EndpointPaths};
use crate::features::WebFeatures;
use crate::labels::{
    realm_label, CHAT, CREATE_SESSION, END_SESSION, JOIN_SESSION, LEAVE_SESSION, PARTICIPANTS,
    SEND, TIC_TAC_TOE,
};
use crate::layout::WIDE_LAYOUT_MIN_WIDTH_PX;
use skeleton_core::protocol::system::UNRECOGNIZED_ERROR_MESSAGE;
use skeleton_core::{ErrorCode, NamePolicy, Realm};
use std::fmt::Write as _;
use std::num::NonZeroUsize;
use thiserror::Error;

/// The daisyUI 5 stylesheet on jsDelivr, pinned to an exact version and file.
///
/// Versioned jsDelivr files do not change, so [`DAISYUI_CDN_INTEGRITY`]
/// stays valid. To upgrade, change the version and recompute the hash with
/// `openssl dgst -sha384 -binary <file> | openssl base64 -A`.
pub const DAISYUI_CDN_STYLESHEET: &str = "https://cdn.jsdelivr.net/npm/daisyui@5.8.3/daisyui.css";

/// The Subresource Integrity hash of [`DAISYUI_CDN_STYLESHEET`].
pub const DAISYUI_CDN_INTEGRITY: &str =
    "sha384-eKV1g4TuJg6HKh6NpeD4nBYsDSSw7LCI34rU2Cw/GuaGpvg9T3yOBNIWqlTjGdKM";

/// The Tailwind CSS 4 browser runtime on jsDelivr, pinned to an exact
/// version and file.
pub const TAILWIND_BROWSER_CDN_SCRIPT: &str =
    "https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4.3.5/dist/index.global.js";

/// The Subresource Integrity hash of [`TAILWIND_BROWSER_CDN_SCRIPT`].
pub const TAILWIND_BROWSER_CDN_INTEGRITY: &str =
    "sha384-t+qLIxS5zM/KF99/doWY+dxTsavdvgayaZt8A9ntLsUjEkiXzYl5M3Ij8zVFPL9j";

/// The default number of chat messages the browser keeps on screen.
pub const DEFAULT_CHAT_DISPLAY_LIMIT: NonZeroUsize = match NonZeroUsize::new(500) {
    Some(limit) => limit,
    None => NonZeroUsize::MIN,
};

/// How the page loads presentation frameworks before the application
/// stylesheet.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum StylingPath {
    /// daisyUI 5 and the Tailwind CSS 4 browser runtime from jsDelivr.
    #[default]
    DaisyUiTailwindCdn,
    /// Only the Tailwind CSS 4 browser runtime from jsDelivr.
    TailwindCdn,
    /// No framework; the application stylesheet alone.
    PlainCss,
}

impl StylingPath {
    /// Returns the stable label written to `data-styling`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DaisyUiTailwindCdn => "daisyui-tailwind-cdn",
            Self::TailwindCdn => "tailwind-cdn",
            Self::PlainCss => "plain-css",
        }
    }

    /// Returns the framework tags placed in `<head>` before the
    /// application stylesheet.
    #[must_use]
    pub fn head_tags(self) -> String {
        let daisy = format!(
            "<link href=\"{DAISYUI_CDN_STYLESHEET}\" rel=\"stylesheet\" type=\"text/css\" \
             integrity=\"{DAISYUI_CDN_INTEGRITY}\" crossorigin=\"anonymous\" />\n"
        );
        let tailwind = format!(
            "<script src=\"{TAILWIND_BROWSER_CDN_SCRIPT}\" \
             integrity=\"{TAILWIND_BROWSER_CDN_INTEGRITY}\" crossorigin=\"anonymous\"></script>\n"
        );
        match self {
            Self::DaisyUiTailwindCdn => daisy + &tailwind,
            Self::TailwindCdn => tailwind,
            Self::PlainCss => String::new(),
        }
    }
}

/// The `rel` of an icon link.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum IconRel {
    /// `rel="icon"`.
    Icon,
    /// `rel="apple-touch-icon"`.
    AppleTouchIcon,
}

impl IconRel {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::AppleTouchIcon => "apple-touch-icon",
        }
    }
}

/// One `<link>` to an application icon.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct IconLink {
    /// The link relation.
    pub rel: IconRel,
    /// The root-relative icon path.
    pub href: String,
    /// The media type, such as `image/svg+xml`.
    pub media_type: Option<String>,
    /// The `sizes` value, such as `32x32` or `any`.
    pub sizes: Option<String>,
}

/// One term and value in the Server details list.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ServerDetail {
    /// The visible term, such as `Server`.
    pub term: String,
    /// The visible value.
    pub value: String,
}

/// Everything the application supplies to the shell.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShellOptions {
    /// The document title.
    pub title: String,
    /// The product name in the page heading.
    pub product_name: String,
    /// The first-run name screen heading.
    pub welcome_heading: String,
    /// Hosting-context labels shown in the header, such as the realm label.
    pub context_labels: Vec<String>,
    /// An optional notice shown under the header.
    pub notice: Option<String>,
    /// Terms and values in the Server details list.
    pub server_details: Vec<ServerDetail>,
    /// The realm this client creates and joins sessions in.
    pub realm: Realm,
    /// How presentation frameworks load.
    pub styling: StylingPath,
    /// The root-relative path of the application stylesheet.
    pub stylesheet_href: String,
    /// The root-relative base path the [`SHELL_MODULES`](crate::SHELL_MODULES) are served under.
    pub module_base: String,
    /// The root-relative entry module. `None` loads
    /// [`DEFAULT_ENTRY_MODULE`] from [`ShellOptions::module_base`].
    pub entry_module: Option<String>,
    /// Icon links placed in `<head>`.
    pub icons: Vec<IconLink>,
    /// The WebSocket routes.
    pub endpoints: EndpointPaths,
    /// Optional feature availability.
    pub features: WebFeatures,
    /// The display-name policy whose length bounds the name input.
    pub name_policy: NamePolicy,
    /// How many chat messages the browser keeps on screen.
    pub chat_display_limit: NonZeroUsize,
}

impl ShellOptions {
    /// Returns options with the realm label as the only context label,
    /// [`StylingPath::DaisyUiTailwindCdn`], `/style.css`, modules under
    /// `/assets/shell`, no icons, and every optional feature planned.
    #[must_use]
    pub fn new(product_name: impl Into<String>, realm: Realm, endpoints: EndpointPaths) -> Self {
        let product_name = product_name.into();
        Self {
            title: product_name.clone(),
            welcome_heading: format!("Welcome to {product_name}"),
            product_name,
            context_labels: vec![realm_label(realm).to_owned()],
            notice: None,
            server_details: Vec::new(),
            realm,
            styling: StylingPath::default(),
            stylesheet_href: "/style.css".to_owned(),
            module_base: "/assets/shell".to_owned(),
            entry_module: None,
            icons: Vec::new(),
            endpoints,
            features: WebFeatures::PLANNED,
            name_policy: NamePolicy::DEFAULT,
            chat_display_limit: DEFAULT_CHAT_DISPLAY_LIMIT,
        }
    }

    fn entry_href(&self) -> String {
        self.entry_module.clone().unwrap_or_else(|| {
            format!(
                "{}/{DEFAULT_ENTRY_MODULE}",
                self.module_base.trim_end_matches('/')
            )
        })
    }
}

/// Why the shell could not be rendered.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ShellError {
    /// An application-supplied URL is not a root-relative path, so the page
    /// would depend on a fixed host.
    #[error("{field} must be a root-relative path")]
    NotRootRelative {
        /// The offending option.
        field: &'static str,
    },
}

/// Escapes text for HTML element content and quoted attribute values.
#[must_use]
pub fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn check_href(field: &'static str, href: &str) -> Result<(), ShellError> {
    if is_root_relative(href) {
        Ok(())
    } else {
        Err(ShellError::NotRootRelative { field })
    }
}

fn validate(options: &ShellOptions) -> Result<(), ShellError> {
    check_href("stylesheet_href", &options.stylesheet_href)?;
    check_href("module_base", &options.module_base)?;
    check_href("entry_module", &options.entry_href())?;
    for icon in &options.icons {
        check_href("icons", &icon.href)?;
    }
    Ok(())
}

/// Renders the complete browser shell page.
pub fn render_shell(options: &ShellOptions) -> Result<String, ShellError> {
    validate(options)?;
    let mut page = String::with_capacity(12 * 1024);
    page.push_str("<!doctype html>\n<html lang=\"en\">\n");
    push_head(&mut page, options);
    page.push_str("<body>\n");
    push_root_open(&mut page, options);
    page.push_str("<a class=\"lc-skip-link btn btn-sm\" href=\"#main\">Skip to main content</a>\n");
    push_header(&mut page, options);
    page.push_str(STATUS_REGIONS);
    page.push_str("<main id=\"main\" class=\"lc-main\" tabindex=\"-1\">\n");
    push_name_screen(&mut page, options);
    page.push_str(&home_screen());
    page.push_str(WAITING_SCREEN);
    push_session_screen(&mut page, options);
    page.push_str("</main>\n</div>\n</body>\n</html>\n");
    Ok(page)
}

fn push_head(page: &mut String, options: &ShellOptions) {
    let _ = write!(
        page,
        "<head>\n<meta charset=\"utf-8\" />\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n\
         <title>{}</title>\n",
        escape_html(&options.title)
    );
    for icon in &options.icons {
        let _ = write!(
            page,
            "<link rel=\"{}\" href=\"{}\"",
            icon.rel.as_str(),
            escape_html(&icon.href)
        );
        if let Some(media_type) = &icon.media_type {
            let _ = write!(page, " type=\"{}\"", escape_html(media_type));
        }
        if let Some(sizes) = &icon.sizes {
            let _ = write!(page, " sizes=\"{}\"", escape_html(sizes));
        }
        page.push_str(" />\n");
    }
    page.push_str(&options.styling.head_tags());
    let _ = write!(
        page,
        "<link href=\"{}\" rel=\"stylesheet\" type=\"text/css\" />\n\
         <script type=\"module\" src=\"{}\"></script>\n</head>\n",
        escape_html(&options.stylesheet_href),
        escape_html(&options.entry_href())
    );
}

fn push_root_open(page: &mut String, options: &ShellOptions) {
    let attributes = [
        ("data-styling", options.styling.as_str().to_owned()),
        ("data-realm", options.realm.as_str().to_owned()),
        ("data-realm-label", realm_label(options.realm).to_owned()),
        ("data-events-path", options.endpoints.events().to_owned()),
        (
            "data-session-events-path",
            options.endpoints.session_events_template().to_owned(),
        ),
        (
            "data-wide-min-width-px",
            WIDE_LAYOUT_MIN_WIDTH_PX.to_string(),
        ),
        (
            "data-name-max-bytes",
            options.name_policy.max_bytes().to_string(),
        ),
        ("data-chat-limit", options.chat_display_limit.to_string()),
        (
            "data-feature-tic-tac-toe",
            options.features.tic_tac_toe.as_str().to_owned(),
        ),
        (
            "data-feature-file-transfer",
            options.features.file_transfer.as_str().to_owned(),
        ),
        (
            "data-message-malformed",
            ErrorCode::MalformedMessage.safe_message().to_owned(),
        ),
        (
            "data-message-realm-mismatch",
            ErrorCode::RealmMismatch.safe_message().to_owned(),
        ),
        (
            "data-message-session-unavailable",
            ErrorCode::SessionUnavailable.safe_message().to_owned(),
        ),
        (
            "data-message-feature-unavailable",
            ErrorCode::FeatureUnavailable.safe_message().to_owned(),
        ),
        (
            "data-message-unrecognized",
            UNRECOGNIZED_ERROR_MESSAGE.to_owned(),
        ),
    ];
    page.push_str("<div id=\"localchat\" class=\"lc-shell\"");
    for (name, value) in attributes {
        let _ = write!(page, "\n  {name}=\"{}\"", escape_html(&value));
    }
    page.push_str(">\n");
}

fn push_header(page: &mut String, options: &ShellOptions) {
    let _ = write!(
        page,
        "<header class=\"lc-header bg-base-200\">\n\
         <h1 id=\"product-name\" class=\"text-xl font-bold\">{}</h1>\n\
         <p id=\"session-context\" class=\"lc-context\">",
        escape_html(&options.product_name)
    );
    for label in &options.context_labels {
        let _ = write!(
            page,
            "<span class=\"lc-context-item\">{}</span>",
            escape_html(label)
        );
    }
    page.push_str(
        "<span id=\"session-pin\" class=\"lc-context-item\" hidden>PIN: \
         <strong id=\"session-pin-value\"></strong></span>\
         <span id=\"connection-status\" class=\"lc-context-item badge\" data-state=\"disconnected\">\
         <span id=\"connection-text\">Disconnected</span> \
         <span id=\"connection-dot\" aria-hidden=\"true\">\u{25cb}</span></span></p>\n",
    );
    if let Some(notice) = &options.notice {
        let _ = writeln!(
            page,
            "<p id=\"hosting-notice\" class=\"lc-notice text-sm\">{}</p>",
            escape_html(notice)
        );
    }
    page.push_str("</header>\n");
}

const STATUS_REGIONS: &str = "<div class=\"lc-status-area\">\n\
<div id=\"status-message\" role=\"status\" aria-live=\"polite\" aria-atomic=\"true\"></div>\n\
<div id=\"error-message\" role=\"alert\" aria-atomic=\"true\"></div>\n\
</div>\n";

fn push_name_screen(page: &mut String, options: &ShellOptions) {
    let _ = write!(
        page,
        "<section id=\"name-screen\" class=\"lc-screen\" aria-labelledby=\"name-heading\">\n\
<h2 id=\"name-heading\" class=\"text-lg font-semibold\" tabindex=\"-1\">{welcome}</h2>\n\
<p id=\"suggested-label\">Your suggested name:</p>\n\
<p class=\"lc-suggested\"><output id=\"suggested-name\" aria-labelledby=\"suggested-label\" class=\"text-2xl font-mono\"></output></p>\n\
<div class=\"lc-button-row\" role=\"group\" aria-label=\"Display name choices\">\n\
<button id=\"use-name\" type=\"button\" class=\"btn btn-primary\">Use this name</button>\n\
<button id=\"generate-name\" type=\"button\" class=\"btn\">Generate a new name</button>\n\
<button id=\"edit-name\" type=\"button\" class=\"btn\">Edit name</button>\n\
</div>\n\
<form id=\"name-form\" class=\"lc-form\" hidden novalidate>\n\
<label for=\"name-input\">Display name</label>\n\
<input id=\"name-input\" name=\"display_name\" type=\"text\" class=\"input\" maxlength=\"{max}\" \
autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\" aria-describedby=\"name-hint\" />\n\
<p id=\"name-hint\" class=\"text-sm\">Use lowercase letters, digits, and hyphens, up to {max} characters. \
Your display name is public and does not identify you.</p>\n\
<div class=\"lc-button-row\">\n\
<button type=\"submit\" class=\"btn btn-primary\">Save name</button>\n\
<button id=\"cancel-name\" type=\"button\" class=\"btn btn-ghost\">Cancel</button>\n\
</div>\n</form>\n</section>\n",
        welcome = escape_html(&options.welcome_heading),
        max = options.name_policy.max_bytes(),
    );
}

fn home_screen() -> String {
    format!(
        "<section id=\"home-screen\" class=\"lc-screen\" aria-labelledby=\"home-heading\" hidden>\n\
<h2 id=\"home-heading\" class=\"text-lg font-semibold\" tabindex=\"-1\">Start or join a session</h2>\n\
<p>Display name: <strong id=\"current-name\"></strong> \
<button id=\"change-name\" type=\"button\" class=\"btn btn-sm btn-ghost\">Edit name</button></p>\n\
<p><button id=\"create-session\" type=\"button\" class=\"btn btn-primary\">{CREATE_SESSION}</button></p>\n\
<form id=\"join-form\" class=\"lc-form\" novalidate>\n\
<label for=\"pin-input\">PIN</label>\n\
<input id=\"pin-input\" name=\"pin\" type=\"text\" class=\"input\" inputmode=\"numeric\" \
autocomplete=\"off\" maxlength=\"6\" aria-describedby=\"pin-hint\" />\n\
<p id=\"pin-hint\" class=\"text-sm\">Enter the six-digit PIN from the host. The host approves each join request.</p>\n\
<p><button type=\"submit\" class=\"btn\">{JOIN_SESSION}</button></p>\n\
</form>\n</section>\n"
    )
}

const WAITING_SCREEN: &str = "<section id=\"waiting-screen\" class=\"lc-screen\" aria-labelledby=\"waiting-heading\" hidden>\n\
<h2 id=\"waiting-heading\" class=\"text-lg font-semibold\" tabindex=\"-1\">Please wait</h2>\n\
<p id=\"waiting-message\"></p>\n\
<p><button id=\"cancel-waiting\" type=\"button\" class=\"btn\">Cancel</button></p>\n\
</section>\n";

fn push_session_screen(page: &mut String, options: &ShellOptions) {
    let tic_tac_toe = options.features.tic_tac_toe;
    let files = options.features.file_transfer;
    let disabled = |available: bool| {
        if available {
            ""
        } else {
            " aria-disabled=\"true\""
        }
    };
    let _ = write!(
        page,
        "<section id=\"session-screen\" class=\"lc-session\" aria-labelledby=\"session-heading\" hidden>\n\
<h2 id=\"session-heading\" class=\"lc-sr-only\">{realm}</h2>\n\
<section id=\"chat-region\" class=\"lc-chat\" aria-labelledby=\"chat-heading\">\n\
<h3 id=\"chat-heading\" class=\"font-semibold\">{CHAT}</h3>\n\
<ol id=\"chat-log\" class=\"lc-chat-log bg-base-200\" role=\"log\" aria-labelledby=\"chat-heading\" tabindex=\"0\"></ol>\n\
<p id=\"chat-empty\" class=\"text-sm\">No messages yet.</p>\n\
</section>\n\
<p class=\"lc-participants-toggle\"><button id=\"participants-toggle\" type=\"button\" class=\"btn btn-sm\" \
aria-expanded=\"false\" aria-controls=\"participants-region\" hidden>{PARTICIPANTS} \
<span id=\"participant-count\"></span></button></p>\n\
<aside id=\"participants-region\" class=\"lc-sidebar bg-base-200\" aria-labelledby=\"participants-heading\">\n\
<h3 id=\"participants-heading\" class=\"font-semibold\" tabindex=\"-1\">{PARTICIPANTS}</h3>\n\
<ul id=\"participant-list\" class=\"lc-list\"></ul>\n\
<section id=\"pending-section\" aria-labelledby=\"pending-heading\" hidden>\n\
<h4 id=\"pending-heading\" class=\"font-semibold\">Join requests</h4>\n\
<ul id=\"pending-list\" class=\"lc-list\"></ul>\n\
</section>\n\
<section aria-labelledby=\"server-heading\">\n\
<h4 id=\"server-heading\" class=\"font-semibold\">Server</h4>\n\
<dl class=\"lc-details\">",
        realm = realm_label(options.realm),
    );
    for detail in &options.server_details {
        let _ = write!(
            page,
            "<dt>{}</dt><dd>{}</dd>",
            escape_html(&detail.term),
            escape_html(&detail.value)
        );
    }
    let _ = write!(
        page,
        "</dl>\n</section>\n</aside>\n\
<section id=\"game-panel\" class=\"lc-game bg-base-200\" aria-labelledby=\"game-heading\" hidden>\n\
<h3 id=\"game-heading\" class=\"font-semibold\" tabindex=\"-1\">{TIC_TAC_TOE}</h3>\n\
<p id=\"game-status\" aria-live=\"polite\"></p>\n\
<section id=\"game-invitations\" aria-labelledby=\"invitations-heading\" hidden>\n\
<h4 id=\"invitations-heading\" class=\"font-semibold\">Invitations</h4>\n\
<ul id=\"invitation-list\" class=\"lc-list\"></ul>\n\
</section>\n\
<p id=\"game-hint\" class=\"text-sm\"></p>\n\
<div id=\"game-board\" class=\"lc-board\" role=\"group\" aria-label=\"{TIC_TAC_TOE} board\" hidden></div>\n\
<p><button id=\"close-game\" type=\"button\" class=\"btn btn-sm\">Close board</button></p>\n\
</section>\n\
<section id=\"files-panel\" class=\"lc-files bg-base-200\" aria-labelledby=\"files-heading\" hidden>\n\
<h3 id=\"files-heading\" class=\"font-semibold\" tabindex=\"-1\">Files</h3>\n\
<p class=\"text-sm\">To send a file, choose Send file next to a participant in {PARTICIPANTS}. \
The receiver must accept it first. Files are not checked for safety, so save only files you trust.</p>\n\
<p id=\"files-empty\" class=\"text-sm\">No file transfers yet.</p>\n\
<ul id=\"transfer-list\" class=\"lc-list\" aria-label=\"File transfers\"></ul>\n\
<input id=\"file-input\" type=\"file\" aria-label=\"File to send\" hidden />\n\
<p><button id=\"close-files\" type=\"button\" class=\"btn btn-sm\">Close files</button></p>\n\
</section>\n\
<form id=\"composer\" class=\"lc-composer\" aria-label=\"Message composer\" novalidate>\n\
<label for=\"composer-input\" class=\"lc-sr-only\">Message</label>\n\
<input id=\"composer-input\" name=\"message\" type=\"text\" class=\"input\" autocomplete=\"off\" \
placeholder=\"Type a message\u{2026}\" />\n\
<button type=\"submit\" class=\"btn btn-primary\">{SEND}</button>\n\
</form>\n\
<nav id=\"session-actions\" class=\"lc-actions\" aria-label=\"Session actions\">\n<ul>\n\
<li><button id=\"action-game\" type=\"button\" class=\"btn btn-sm\" data-feature=\"tic-tac-toe\"{game_disabled}>{TIC_TAC_TOE}</button></li>\n\
<li><button id=\"action-files\" type=\"button\" class=\"btn btn-sm\" data-feature=\"file-transfer\"{files_disabled}>Files</button></li>\n\
<li><button id=\"action-leave\" type=\"button\" class=\"btn btn-sm\">{LEAVE_SESSION}</button></li>\n\
<li><button id=\"action-end\" type=\"button\" class=\"btn btn-sm btn-error\" hidden>{END_SESSION}</button></li>\n\
</ul>\n</nav>\n</section>\n",
        game_disabled = disabled(tic_tac_toe.is_available()),
        files_disabled = disabled(files.is_available()),
    );
}
