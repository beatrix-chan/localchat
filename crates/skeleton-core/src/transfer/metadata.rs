//! Sender-declared file metadata.
//!
//! The file name, content type, size, and digest in `file.request` are
//! claims by the sender. Core bounds and sanitizes them so they are safe to
//! show and to use as a download display name, but never treats them as
//! facts about the bytes. Storage names, byte limits, authorization, and the
//! decision never to open received files do not depend on them.

use super::request::FileRequestError;
use crate::protocol::transfer::Sha256Digest;
use std::fmt;
use std::num::NonZeroUsize;

/// The longest sender-declared content type accepted, in bytes.
pub const MAX_CONTENT_TYPE_BYTES: usize = 255;

/// The content type recorded when the sender declares none.
pub const FALLBACK_CONTENT_TYPE: &str = "application/octet-stream";

/// The longest media type or subtype name, in bytes (RFC 6838, section 4.2).
const MAX_MEDIA_NAME_BYTES: usize = 127;

/// Replaces every character that is unsafe in a file name.
const REPLACEMENT: char = '_';

/// Windows device names that cannot be used as a file stem.
const DEVICE_NAMES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Windows device-name prefixes reserved when followed by one digit.
const NUMBERED_DEVICE_NAMES: [&str; 2] = ["COM", "LPT"];

/// A sender-declared file name made safe to display and to offer as a
/// download name.
///
/// Sanitization keeps only the final path component, replaces control
/// characters, path and shell metacharacters, and invisible formatting
/// characters such as bidirectional overrides with `_`, trims leading and
/// trailing dots and whitespace, and prefixes Windows device names with `_`.
/// The result is never empty, contains no path separator, and is never used
/// as a storage path.
///
/// `Debug` prints only the byte length, so file names stay out of
/// diagnostic output. The type has no `Display` implementation.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct SanitizedFileName(String);

impl SanitizedFileName {
    /// Sanitizes a sender-declared file name of at most `max_bytes` bytes.
    ///
    /// The raw length is checked before anything is allocated.
    pub fn sanitize(raw: &str, max_bytes: NonZeroUsize) -> Result<Self, FileRequestError> {
        let max_bytes = max_bytes.get();
        if raw.len() > max_bytes {
            return Err(FileRequestError::FileNameTooLong);
        }
        // Clients may send a full path. Keep only its final component.
        let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
        let replaced: String = base
            .chars()
            .map(|character| {
                if is_unsafe_file_name_char(character) {
                    REPLACEMENT
                } else {
                    character
                }
            })
            .collect();
        let trimmed =
            replaced.trim_matches(|character: char| character == '.' || character.is_whitespace());
        if trimmed.is_empty() {
            return Err(FileRequestError::EmptyFileName);
        }
        let name = if is_device_name(trimmed) {
            format!("{REPLACEMENT}{trimmed}")
        } else {
            trimmed.to_owned()
        };
        if name.len() > max_bytes {
            return Err(FileRequestError::FileNameTooLong);
        }
        Ok(Self(name))
    }

    /// Returns the sanitized name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the UTF-8 byte length.
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.0.len()
    }
}

impl fmt::Debug for SanitizedFileName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "SanitizedFileName({} bytes)", self.0.len())
    }
}

/// A sender-declared content type in lowercase `type/subtype` form.
///
/// The value is syntactically valid but untrusted: it repeats what the
/// sender claims. It never selects how a file is stored, served, opened, or
/// previewed. Parameters such as `charset` are dropped, and an empty
/// declaration becomes [`FALLBACK_CONTENT_TYPE`].
///
/// `Debug` prints only the byte length. The type has no `Display`
/// implementation.
#[derive(Clone, Eq, Hash, PartialEq)]
pub struct UntrustedContentType(String);

impl UntrustedContentType {
    /// Validates a sender-declared content type of at most
    /// [`MAX_CONTENT_TYPE_BYTES`] bytes.
    ///
    /// Both names must follow the RFC 6838 restricted-name grammar: 1 to 127
    /// ASCII letters, digits, or `!#$&-^_.+`, starting with a letter or
    /// digit.
    pub fn parse(raw: &str) -> Result<Self, FileRequestError> {
        if raw.len() > MAX_CONTENT_TYPE_BYTES {
            return Err(FileRequestError::InvalidContentType);
        }
        let declared = raw.trim_matches(|character: char| character.is_ascii_whitespace());
        if declared.is_empty() {
            return Ok(Self(FALLBACK_CONTENT_TYPE.to_owned()));
        }
        let essence = declared
            .split(';')
            .next()
            .unwrap_or_default()
            .trim_end_matches(|character: char| character.is_ascii_whitespace());
        let (kind, subtype) = essence
            .split_once('/')
            .ok_or(FileRequestError::InvalidContentType)?;
        if is_restricted_name(kind) && is_restricted_name(subtype) {
            Ok(Self(essence.to_ascii_lowercase()))
        } else {
            Err(FileRequestError::InvalidContentType)
        }
    }

    /// Returns the declared `type/subtype`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for UntrustedContentType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "UntrustedContentType({} bytes)", self.0.len())
    }
}

/// What the sender declares about one file, after validation.
///
/// Every field remains a claim. The declared size bounds the upload but is
/// checked against the bytes actually received, and the digest is compared
/// with the digest the server computes.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct DeclaredFile {
    pub(crate) file_name: SanitizedFileName,
    pub(crate) content_type: UntrustedContentType,
    pub(crate) size_bytes: u64,
    pub(crate) sha256: Option<Sha256Digest>,
}

impl DeclaredFile {
    /// Returns the sanitized file name.
    #[must_use]
    pub const fn file_name(&self) -> &SanitizedFileName {
        &self.file_name
    }

    /// Returns the untrusted content type.
    #[must_use]
    pub const fn content_type(&self) -> &UntrustedContentType {
        &self.content_type
    }

    /// Returns the declared size in bytes.
    #[must_use]
    pub const fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    /// Returns the declared SHA-256 digest, if any.
    #[must_use]
    pub const fn sha256(&self) -> Option<&Sha256Digest> {
        self.sha256.as_ref()
    }
}

/// Returns whether `character` must not appear in a sanitized file name.
fn is_unsafe_file_name_char(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
        )
        || is_invisible_format_char(character)
}

/// Returns whether `character` is an invisible formatting or separator
/// character that can disguise a name, such as a bidirectional override
/// that reverses how an extension is displayed.
const fn is_invisible_format_char(character: char) -> bool {
    matches!(
        character,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

/// Returns whether the stem of `name`, the part before its first `.`, is a
/// Windows device name such as `CON` or `LPT1`, in any letter case.
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    if DEVICE_NAMES
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
    {
        return true;
    }
    match (stem.get(..3), stem.get(3..)) {
        (Some(prefix), Some(number)) => {
            number.len() == 1
                && number.bytes().all(|byte| byte.is_ascii_digit())
                && NUMBERED_DEVICE_NAMES
                    .iter()
                    .any(|device| prefix.eq_ignore_ascii_case(device))
        }
        _ => false,
    }
}

/// Returns whether `name` follows the RFC 6838 restricted-name grammar.
fn is_restricted_name(name: &str) -> bool {
    let Some((first, rest)) = name.as_bytes().split_first() else {
        return false;
    };
    name.len() <= MAX_MEDIA_NAME_BYTES
        && first.is_ascii_alphanumeric()
        && rest.iter().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#' | b'$' | b'&' | b'-' | b'^' | b'_' | b'.' | b'+'
                )
        })
}
