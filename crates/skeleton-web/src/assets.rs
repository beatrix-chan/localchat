//! JavaScript modules embedded in the crate.
//!
//! The modules are plain ES modules written by hand. There is no package
//! manager, bundler, or generated output. They import each other with
//! relative specifiers, so an application serves every entry of
//! [`SHELL_MODULES`] under one root-relative base path, the same base it
//! passes as [`ShellOptions::module_base`](crate::ShellOptions::module_base).

/// One embedded JavaScript module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebAsset {
    name: &'static str,
    body: &'static str,
}

impl WebAsset {
    /// The `Content-Type` every module is served with.
    pub const CONTENT_TYPE: &'static str = "text/javascript; charset=utf-8";

    /// Returns the file name, such as `shell.js`.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Returns the module source.
    #[must_use]
    pub const fn body(&self) -> &'static str {
        self.body
    }

    /// Returns the `Content-Type` to serve the module with.
    #[must_use]
    pub const fn content_type(&self) -> &'static str {
        Self::CONTENT_TYPE
    }
}

macro_rules! modules {
    ($($name:literal),+ $(,)?) => {
        /// Every browser shell module.
        pub const SHELL_MODULES: &[WebAsset] = &[
            $(WebAsset { name: $name, body: include_str!(concat!("../static/", $name)) },)+
        ];
    };
}

modules![
    "start.js",
    "shell.js",
    "reducer.js",
    "render.js",
    "viewport.js",
    "protocol.js",
    "connection.js",
    "endpoints.js",
    "transfers.js",
];

/// The module that mounts the shell with no application hooks.
pub const DEFAULT_ENTRY_MODULE: &str = "start.js";

/// Returns the embedded module named `name`, if any.
#[must_use]
pub fn shell_module(name: &str) -> Option<&'static WebAsset> {
    SHELL_MODULES.iter().find(|module| module.name == name)
}
