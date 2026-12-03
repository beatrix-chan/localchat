//! Origin-derived HTTP and WebSocket endpoints.
//!
//! The browser client never stores a host name, port, or scheme. It reads
//! `window.location.origin`, uses it unchanged as the HTTP base, and maps
//! `http` to `ws` or `https` to `wss` for the WebSocket base. Routes are
//! root-relative paths that the application supplies through
//! [`EndpointPaths`].
//!
//! [`PageOrigin`] is the Rust model of the same derivation that
//! `endpoints.js` performs in the browser, so the rules can be tested
//! without a browser.

use skeleton_core::SessionId;
use std::fmt;
use thiserror::Error;

/// The placeholder replaced by a session identifier in
/// [`EndpointPaths::session_events_template`].
pub const SESSION_PLACEHOLDER: &str = "{session}";

/// Why an origin or endpoint path was rejected.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum EndpointError {
    /// The origin scheme is not `http` or `https`.
    #[error("the page origin must use http or https")]
    UnsupportedScheme,
    /// The origin has no authority, or the authority contains a character
    /// that cannot appear in a serialized origin.
    #[error("the page origin must contain only a host and an optional port")]
    InvalidAuthority,
    /// A path is not root-relative, or is protocol-relative.
    #[error("endpoint paths must start with a single '/'")]
    NotRootRelative,
    /// The session route template does not contain exactly one
    /// [`SESSION_PLACEHOLDER`].
    #[error("the session events path must contain {{session}} exactly once")]
    MissingSessionPlaceholder,
}

/// The URL scheme of a page origin.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum OriginScheme {
    /// `http`, mapped to `ws`.
    Http,
    /// `https`, mapped to `wss`.
    Https,
}

impl OriginScheme {
    /// Returns the HTTP scheme name.
    #[must_use]
    pub const fn http(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }

    /// Returns the matching WebSocket scheme name.
    #[must_use]
    pub const fn websocket(self) -> &'static str {
        match self {
            Self::Http => "ws",
            Self::Https => "wss",
        }
    }
}

/// A serialized browser page origin such as `https://example.test:8443`.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct PageOrigin {
    scheme: OriginScheme,
    authority: String,
}

impl PageOrigin {
    /// Parses the value of `window.location.origin`.
    ///
    /// The value must be `http://` or `https://` followed by a host and an
    /// optional port, with no path, query, fragment, or credentials. The
    /// opaque origin `null`, used by `file:` pages, is rejected.
    pub fn parse(origin: &str) -> Result<Self, EndpointError> {
        let (scheme, authority) = if let Some(rest) = origin.strip_prefix("https://") {
            (OriginScheme::Https, rest)
        } else if let Some(rest) = origin.strip_prefix("http://") {
            (OriginScheme::Http, rest)
        } else {
            return Err(EndpointError::UnsupportedScheme);
        };
        let valid = !authority.is_empty()
            && authority
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-:[]".contains(&byte));
        if !valid {
            return Err(EndpointError::InvalidAuthority);
        }
        Ok(Self {
            scheme,
            authority: authority.to_owned(),
        })
    }

    /// Returns the origin scheme.
    #[must_use]
    pub const fn scheme(&self) -> OriginScheme {
        self.scheme
    }

    /// Returns the host and optional port.
    #[must_use]
    pub fn authority(&self) -> &str {
        &self.authority
    }

    /// Returns the HTTP base, which is the origin itself.
    #[must_use]
    pub fn http_base(&self) -> String {
        format!("{}://{}", self.scheme.http(), self.authority)
    }

    /// Returns the WebSocket base: the origin with `ws` or `wss`.
    #[must_use]
    pub fn websocket_base(&self) -> String {
        format!("{}://{}", self.scheme.websocket(), self.authority)
    }

    /// Returns the HTTP URL for a root-relative `path`.
    pub fn http_url(&self, path: &str) -> Result<String, EndpointError> {
        check_root_relative(path)?;
        Ok(format!("{}{path}", self.http_base()))
    }

    /// Returns the WebSocket URL for a root-relative `path`.
    pub fn websocket_url(&self, path: &str) -> Result<String, EndpointError> {
        check_root_relative(path)?;
        Ok(format!("{}{path}", self.websocket_base()))
    }
}

impl fmt::Display for PageOrigin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}://{}", self.scheme.http(), self.authority)
    }
}

/// Returns whether `path` is root-relative and not protocol-relative.
#[must_use]
pub fn is_root_relative(path: &str) -> bool {
    path.starts_with('/') && !path.starts_with("//") && !path.contains('\\')
}

fn check_root_relative(path: &str) -> Result<(), EndpointError> {
    if is_root_relative(path) {
        Ok(())
    } else {
        Err(EndpointError::NotRootRelative)
    }
}

/// The root-relative WebSocket routes the browser client connects to.
///
/// The application supplies the paths its server mounts, so this crate
/// does not repeat server route definitions.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct EndpointPaths {
    events: String,
    session_events_template: String,
}

impl EndpointPaths {
    /// Builds the routes from the sessionless events path and a session
    /// events template containing [`SESSION_PLACEHOLDER`] exactly once.
    pub fn new(
        events: impl Into<String>,
        session_events_template: impl Into<String>,
    ) -> Result<Self, EndpointError> {
        let events = events.into();
        let session_events_template = session_events_template.into();
        check_root_relative(&events)?;
        check_root_relative(&session_events_template)?;
        if session_events_template.matches(SESSION_PLACEHOLDER).count() != 1 {
            return Err(EndpointError::MissingSessionPlaceholder);
        }
        Ok(Self {
            events,
            session_events_template,
        })
    }

    /// Returns the route for a connection that is not yet in a session.
    #[must_use]
    pub fn events(&self) -> &str {
        &self.events
    }

    /// Returns the session route template.
    #[must_use]
    pub fn session_events_template(&self) -> &str {
        &self.session_events_template
    }

    /// Returns the route for a connection to `session_id`.
    ///
    /// Session identifiers contain only lowercase letters, digits, and `_`,
    /// so no escaping is needed.
    #[must_use]
    pub fn session_events(&self, session_id: &SessionId) -> String {
        self.session_events_template
            .replacen(SESSION_PLACEHOLDER, session_id.as_str(), 1)
    }
}
