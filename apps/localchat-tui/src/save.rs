//! Saving a received file.
//!
//! The offered file name is untrusted. Only a sanitized last path component
//! is used, inside the folder the user chose. An existing file is never
//! overwritten, and a file that is not completely saved is removed.

use skeleton_tui::text::{terminal_safe, REPLACEMENT_CHARACTER};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// The longest saved file name, in bytes, before a number is added.
const MAX_NAME_BYTES: usize = 200;

/// How many numbered names are tried before giving up.
const MAX_NAME_ATTEMPTS: usize = 1000;

/// The user's Downloads folder when it exists, or the current folder.
#[must_use]
pub fn default_folder() -> PathBuf {
    ["USERPROFILE", "HOME"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|home| PathBuf::from(home).join("Downloads"))
        .find(|folder| folder.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Returns a plain file name for `offered` that is safe to create in any
/// folder: no path, control characters, reserved characters or device names,
/// and no leading dot.
#[must_use]
pub fn safe_file_name(offered: &str) -> String {
    let last = offered.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut name: String = terminal_safe(last, false)
        .chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | REPLACEMENT_CHARACTER => '_',
            _ => character,
        })
        .collect();
    let mut end = name.len().min(MAX_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name.truncate(end);
    let name = name
        .trim_start_matches([' ', '.'])
        .trim_end_matches([' ', '.']);
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.ends_with(|last: char| last.is_ascii_digit()));
    match name {
        "" => "file".to_owned(),
        _ if device => format!("_{name}"),
        _ => name.to_owned(),
    }
}

/// A file being saved. It is removed on drop unless [`keep`](Self::keep) is
/// called.
#[derive(Debug)]
pub struct Partial {
    path: PathBuf,
    keep: bool,
}

impl Partial {
    /// Keeps the completely written file and returns its path.
    #[must_use]
    pub fn keep(mut self) -> PathBuf {
        self.keep = true;
        self.path.clone()
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Creates a new file for `offered` in `folder`, adding ` (1)`, ` (2)`, and so
/// on when the name is taken.
///
/// Declare the returned [`Partial`] before the [`File`] is moved elsewhere, so
/// the file is closed before an unfinished one is removed.
pub fn create_new(folder: &Path, offered: &str) -> io::Result<(Partial, File)> {
    let name = safe_file_name(offered);
    let (stem, extension) = match name.rfind('.') {
        Some(dot) => name.split_at(dot),
        None => (name.as_str(), ""),
    };
    for attempt in 0..MAX_NAME_ATTEMPTS {
        let path = match attempt {
            0 => folder.join(&name),
            _ => folder.join(format!("{stem} ({attempt}){extension}")),
        };
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((Partial { path, keep: false }, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::{create_new, safe_file_name, MAX_NAME_BYTES};
    use std::error::Error;

    #[test]
    fn offered_names_cannot_leave_the_folder_or_name_a_device() {
        for (offered, saved) in [
            ("notes.txt", "notes.txt"),
            ("../../etc/passwd", "passwd"),
            ("C:\\Windows\\win.ini", "win.ini"),
            ("..", "file"),
            ("", "file"),
            (".bashrc", "bashrc"),
            ("a:b?.txt. ", "a_b_.txt"),
            ("bad\u{1b}\u{202e}name", "bad__name"),
            ("nul.txt", "_nul.txt"),
            ("COM1", "_COM1"),
            ("common.txt", "common.txt"),
        ] {
            assert_eq!(safe_file_name(offered), saved, "{offered:?}");
        }
        assert!(safe_file_name(&"é".repeat(300)).len() <= MAX_NAME_BYTES);
    }

    #[test]
    fn saving_never_overwrites_and_removes_unfinished_files() -> Result<(), Box<dyn Error>> {
        let folder =
            std::env::temp_dir().join(format!("localchat-tui-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join("a.txt"), "mine")?;

        let (partial, file) = create_new(&folder, "a.txt")?;
        drop(file);
        let unfinished = folder.join("a (1).txt");
        assert!(unfinished.exists());
        drop(partial);
        assert!(!unfinished.exists());

        let (partial, file) = create_new(&folder, "a.txt")?;
        drop(file);
        assert_eq!(partial.keep(), unfinished);
        assert!(unfinished.exists());
        assert_eq!(std::fs::read_to_string(folder.join("a.txt"))?, "mine");
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
