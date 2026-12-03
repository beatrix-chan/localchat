//! Product-local storage of the confirmed display name.
//!
//! The display name is the only thing LocalChat TUI keeps between runs. It
//! is a public label, so it is stored as plain text. Nothing else is written:
//! no chat, participants, PINs, or session state.
//!
//! The file lives in the user's settings folder:
//!
//! | Platform | Location |
//! | --- | --- |
//! | Windows | `%APPDATA%\localchat\tui\display-name` |
//! | Other | `$XDG_CONFIG_HOME/localchat/tui/display-name`, or `~/.config/localchat/tui/display-name` |
//!
//! A stored value is only a suggestion: Core validates it again at startup
//! and generates a new name when it is missing or invalid.

use skeleton_core::identity::DisplayName;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::PathBuf;

/// The stored file name.
const FILE_NAME: &str = "display-name";

/// The file written first and then renamed over [`FILE_NAME`], so a reader
/// never sees a partly written name.
const TEMPORARY_FILE_NAME: &str = "display-name.tmp";

/// The largest file read back. Valid names are far shorter, so a larger
/// file is ignored rather than read into memory.
pub const MAX_STORED_BYTES: u64 = 256;

/// The settings-folder convention to follow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Platform {
    /// `%APPDATA%`.
    Windows,
    /// `$XDG_CONFIG_HOME`, then `$HOME/.config`.
    Unix,
}

impl Platform {
    /// The convention of the platform this binary was built for.
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Unix
    };
}

/// Where the confirmed display name is saved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameStore {
    path: PathBuf,
}

impl NameStore {
    /// A store that uses the file at `path`.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Finds the settings folder for `platform` from environment variables
    /// read through `env`. Returns `None` when no absolute folder is set.
    #[must_use]
    pub fn locate(platform: Platform, env: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        let base = match platform {
            Platform::Windows => absolute(env("APPDATA"))?,
            Platform::Unix => absolute(env("XDG_CONFIG_HOME"))
                .or_else(|| absolute(env("HOME")).map(|home| home.join(".config")))?,
        };
        Some(Self::new(
            base.join("localchat").join("tui").join(FILE_NAME),
        ))
    }

    /// Finds the settings folder from the process environment.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        Self::locate(Platform::CURRENT, |key| std::env::var_os(key))
    }

    /// Returns the file path.
    #[cfg(test)]
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Returns the stored text, without surrounding whitespace.
    ///
    /// Returns `None` when the file is missing, unreadable, not UTF-8, empty,
    /// or larger than [`MAX_STORED_BYTES`]. The caller still validates the
    /// text as a display name.
    #[must_use]
    pub fn load(&self) -> Option<String> {
        let file = File::open(&self.path).ok()?;
        let mut text = String::new();
        file.take(MAX_STORED_BYTES + 1)
            .read_to_string(&mut text)
            .ok()?;
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_STORED_BYTES {
            return None;
        }
        let name = text.trim();
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// Saves `name`, creating the settings folder if needed.
    ///
    /// The name is written to a temporary file that then replaces the stored
    /// file, so an interrupted save leaves the previous name intact.
    pub fn save(&self, name: &DisplayName) -> io::Result<()> {
        let folder = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("the display-name path has no folder"))?;
        fs::create_dir_all(folder)?;
        let temporary = self.path.with_file_name(TEMPORARY_FILE_NAME);
        let mut file = File::create(&temporary)?;
        file.write_all(name.as_str().as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &self.path)
    }
}

/// Returns the value as a path when it is set and absolute.
fn absolute(value: Option<OsString>) -> Option<PathBuf> {
    let path = PathBuf::from(value?);
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::{NameStore, Platform, MAX_STORED_BYTES};
    use skeleton_core::identity::{
        initial_display_name, validate_display_name, InitialDisplayName, NamePolicy,
    };
    use skeleton_server::OsRandomSource;
    use std::collections::HashMap;
    use std::error::Error;
    use std::ffi::OsString;
    use std::fs;
    use std::path::PathBuf;

    type TestResult = Result<(), Box<dyn Error>>;

    /// A fresh folder for one test, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("localchat-tui-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn env(pairs: &[(&str, &PathBuf)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.as_os_str().to_owned()))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn names_round_trip_and_replace_the_previous_name() -> TestResult {
        let scratch = Scratch::new("round-trip");
        let store = NameStore::new(scratch.0.join("nested").join("display-name"));
        assert_eq!(store.load(), None);

        let policy = NamePolicy::DEFAULT;
        store.save(&validate_display_name("brave-otter-42", &policy)?)?;
        assert_eq!(store.load().as_deref(), Some("brave-otter-42"));
        store.save(&validate_display_name("calm-fox-07", &policy)?)?;
        assert_eq!(store.load().as_deref(), Some("calm-fox-07"));
        assert!(!store.path().with_file_name("display-name.tmp").exists());
        Ok(())
    }

    #[test]
    fn unusable_files_are_ignored() -> TestResult {
        let scratch = Scratch::new("unusable");
        fs::create_dir_all(&scratch.0)?;
        let store = NameStore::new(scratch.0.join("display-name"));

        fs::write(store.path(), "  calm-fox-07 \r\n")?;
        assert_eq!(store.load().as_deref(), Some("calm-fox-07"));
        fs::write(store.path(), " \n")?;
        assert_eq!(store.load(), None);
        let oversized = usize::try_from(MAX_STORED_BYTES)? + 1;
        fs::write(store.path(), "a".repeat(oversized))?;
        assert_eq!(store.load(), None);
        fs::write(store.path(), [0xff, 0xfe])?;
        assert_eq!(store.load(), None);
        Ok(())
    }

    #[test]
    fn stored_names_are_revalidated_by_core() -> TestResult {
        let scratch = Scratch::new("revalidated");
        fs::create_dir_all(&scratch.0)?;
        let store = NameStore::new(scratch.0.join("display-name"));
        let policy = NamePolicy::DEFAULT;

        fs::write(store.path(), "calm-fox-07\n")?;
        let initial = initial_display_name(store.load().as_deref(), &policy, &mut OsRandomSource)?;
        assert!(
            matches!(initial, InitialDisplayName::Preserved(name) if name.as_str() == "calm-fox-07")
        );

        fs::write(store.path(), "Not A Valid Name!\n")?;
        let initial = initial_display_name(store.load().as_deref(), &policy, &mut OsRandomSource)?;
        assert!(matches!(initial, InitialDisplayName::Generated(_)));
        Ok(())
    }

    #[test]
    fn the_settings_folder_follows_each_platform_convention() {
        let base = std::env::temp_dir();
        let app_data = base.join("AppData");
        let xdg = base.join("xdg");
        let home = base.join("home");
        let relative = PathBuf::from("relative");
        let tail = |root: PathBuf| root.join("localchat").join("tui").join("display-name");

        let windows = NameStore::locate(Platform::Windows, env(&[("APPDATA", &app_data)]));
        assert_eq!(
            windows.map(|store| store.path().to_owned()),
            Some(tail(app_data))
        );
        assert_eq!(
            NameStore::locate(Platform::Windows, env(&[("HOME", &home)])),
            None
        );

        let unix = NameStore::locate(
            Platform::Unix,
            env(&[("XDG_CONFIG_HOME", &xdg), ("HOME", &home)]),
        );
        assert_eq!(unix.map(|store| store.path().to_owned()), Some(tail(xdg)));
        let fallback = NameStore::locate(
            Platform::Unix,
            env(&[("XDG_CONFIG_HOME", &relative), ("HOME", &home)]),
        );
        assert_eq!(
            fallback.map(|store| store.path().to_owned()),
            Some(tail(home.join(".config")))
        );
        assert_eq!(NameStore::locate(Platform::Unix, env(&[])), None);
    }
}
