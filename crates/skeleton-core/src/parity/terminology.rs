//! Terminology checks for rendered product text.
//!
//! Each product suite collects the text it actually shows, as one
//! [`TextSurface`] per screen, page, or module, and checks it with
//! [`check_terminology`] against the [`TerminologyProfile`] for its realm.
//! The profile lists the approved labels the product must show, its hosting
//! context, and the wording it must not use. No product text passes between
//! the products: each checks its own surfaces against the same approved
//! list.

use crate::Realm;
use std::fmt;

/// The isolation notice, which LocalChat Web and the documentation site
/// show verbatim.
pub const ISOLATION_NOTICE: &str = "Hosted web sessions are separate from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.";

/// The part of the [`ISOLATION_NOTICE`] that identifies a reworded copy.
/// Every occurrence must sit inside the verbatim notice.
const NOTICE_FRAGMENT: &str = "relay messages to sessions running on your local network";

/// Labels both products show with this exact capitalization.
pub const SHARED_LABELS: [&str; 8] = [
    "Create session",
    "Join session",
    "Participants",
    "Chat",
    "Tic-tac-toe",
    "Send",
    "Leave session",
    "End session",
];

/// The label of LAN discovery, shown only by LocalChat TUI.
pub const NEARBY_SESSIONS: &str = "Nearby sessions";

/// The hosting context of a session in LocalChat TUI.
pub const LOCAL_NETWORK_SESSION: &str = "Local network session";

/// The hosting context of a session in LocalChat Web.
pub const HOSTED_WEB_SESSION: &str = "Hosted web session";

/// The label that identifies the Render-hosted LocalChat Web service.
pub const PUBLIC_DEMO: &str = "Public demo";

/// Realm labels that do not say where a session is hosted. They are
/// rejected in any capitalization, singular or plural.
pub const AMBIGUOUS_REALM_LABELS: [&str; 3] = ["local session", "cloud session", "remote session"];

/// What one product must and must not say.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerminologyProfile {
    /// Labels that must appear with this exact capitalization.
    pub required_labels: Vec<&'static str>,
    /// Sentences that must appear verbatim.
    pub required_phrases: Vec<&'static str>,
    /// Labels the product must not show, matched in any capitalization.
    pub forbidden_labels: Vec<&'static str>,
}

impl TerminologyProfile {
    /// Returns the approved terminology for the documentation site, which
    /// describes both products: the verbatim isolation notice and no
    /// ambiguous realm labels. The hosting-context terms are checked with
    /// [`required_labels`](Self::required_labels) in lowercase prose form.
    #[must_use]
    pub fn documentation() -> Self {
        Self {
            required_labels: vec!["local network session", "hosted web session"],
            required_phrases: vec![ISOLATION_NOTICE],
            forbidden_labels: Vec::new(),
        }
    }

    /// Returns the approved terminology for the product serving `realm`.
    ///
    /// - Local network sessions (LocalChat TUI) show the shared labels,
    ///   `Nearby sessions`, and `Local network session`, and never call
    ///   themselves the `Public demo`.
    /// - Hosted web sessions (LocalChat Web) show the shared labels,
    ///   `Hosted web session`, `Public demo`, and the isolation notice, and
    ///   never offer `Nearby sessions`.
    #[must_use]
    pub fn for_realm(realm: Realm) -> Self {
        let mut required_labels = SHARED_LABELS.to_vec();
        match realm {
            Realm::LocalNetwork => {
                required_labels.extend([NEARBY_SESSIONS, LOCAL_NETWORK_SESSION]);
                Self {
                    required_labels,
                    required_phrases: Vec::new(),
                    forbidden_labels: vec![PUBLIC_DEMO],
                }
            }
            Realm::HostedWeb => {
                required_labels.extend([HOSTED_WEB_SESSION, PUBLIC_DEMO]);
                Self {
                    required_labels,
                    required_phrases: vec![ISOLATION_NOTICE],
                    forbidden_labels: vec![NEARBY_SESSIONS],
                }
            }
        }
    }
}

/// Text one product shows, with a name for reports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextSurface {
    /// Where the text came from, such as a screen or a served path.
    pub name: String,
    /// The text as shown or served.
    pub text: String,
}

impl TextSurface {
    /// Creates a surface.
    #[must_use]
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
        }
    }
}

/// One terminology problem.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TerminologyFinding {
    /// No surface shows a required label.
    MissingLabel(&'static str),
    /// No surface shows a required sentence verbatim.
    MissingPhrase(&'static str),
    /// A surface uses an ambiguous realm label.
    AmbiguousLabel {
        /// The surface.
        surface: String,
        /// The text found, with its surrounding words.
        excerpt: String,
    },
    /// A surface shows a label that belongs to the other product.
    ForbiddenLabel {
        /// The surface.
        surface: String,
        /// The label.
        label: &'static str,
    },
    /// A surface has a reworded or partial isolation notice.
    AlteredIsolationNotice {
        /// The surface.
        surface: String,
        /// The text found, with its surrounding words.
        excerpt: String,
    },
}

impl fmt::Display for TerminologyFinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingLabel(label) => write!(formatter, "no surface shows {label:?}"),
            Self::MissingPhrase(phrase) => write!(formatter, "no surface shows {phrase:?}"),
            Self::AmbiguousLabel { surface, excerpt } => {
                write!(formatter, "{surface}: ambiguous realm label in {excerpt:?}")
            }
            Self::ForbiddenLabel { surface, label } => {
                write!(formatter, "{surface}: shows the other product's {label:?}")
            }
            Self::AlteredIsolationNotice { surface, excerpt } => {
                write!(
                    formatter,
                    "{surface}: isolation notice is not verbatim: {excerpt:?}"
                )
            }
        }
    }
}

/// The result of checking one product's surfaces.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TerminologyReport {
    /// The problems found, in surface order.
    pub findings: Vec<TerminologyFinding>,
}

impl TerminologyReport {
    /// Returns whether nothing was found.
    #[must_use]
    pub fn is_conforming(&self) -> bool {
        self.findings.is_empty()
    }
}

impl fmt::Display for TerminologyReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for finding in &self.findings {
            writeln!(formatter, "{finding}")?;
        }
        Ok(())
    }
}

/// Checks `surfaces` against `profile`.
///
/// Required labels and phrases must appear on at least one surface. Every
/// surface is checked for ambiguous realm labels, the other product's
/// labels, and altered isolation notices. Runs of whitespace count as one
/// space, so wrapped text still matches.
#[must_use]
pub fn check_terminology(
    profile: &TerminologyProfile,
    surfaces: &[TextSurface],
) -> TerminologyReport {
    let normalized: Vec<(&str, String)> = surfaces
        .iter()
        .map(|surface| (surface.name.as_str(), normalize_whitespace(&surface.text)))
        .collect();
    let mut findings = Vec::new();
    for label in &profile.required_labels {
        if !normalized
            .iter()
            .any(|(_, text)| contains_word(text, label))
        {
            findings.push(TerminologyFinding::MissingLabel(label));
        }
    }
    for phrase in &profile.required_phrases {
        if !normalized.iter().any(|(_, text)| text.contains(phrase)) {
            findings.push(TerminologyFinding::MissingPhrase(phrase));
        }
    }
    for (surface, text) in &normalized {
        let lower = text.to_ascii_lowercase();
        for excerpt in ambiguous_labels(text) {
            findings.push(TerminologyFinding::AmbiguousLabel {
                surface: (*surface).to_owned(),
                excerpt,
            });
        }
        for label in &profile.forbidden_labels {
            if contains_word(&lower, &label.to_ascii_lowercase()) {
                findings.push(TerminologyFinding::ForbiddenLabel {
                    surface: (*surface).to_owned(),
                    label,
                });
            }
        }
        for excerpt in altered_notices(text) {
            findings.push(TerminologyFinding::AlteredIsolationNotice {
                surface: (*surface).to_owned(),
                excerpt,
            });
        }
    }
    TerminologyReport { findings }
}

/// Returns the ambiguous realm labels in `text`, each with its surrounding
/// words.
///
/// A label matches in any ASCII capitalization when it starts a word, so
/// `Local sessions` matches and `local network session` does not.
#[must_use]
pub fn ambiguous_labels(text: &str) -> Vec<String> {
    let text = normalize_whitespace(text);
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    for label in AMBIGUOUS_REALM_LABELS {
        for (index, _) in lower.match_indices(label) {
            if starts_word(&lower, index) {
                found.push(excerpt(&text, index, label.len()));
            }
        }
    }
    found
}

/// Returns each isolation-notice fragment in `text` that is not part of the
/// verbatim [`ISOLATION_NOTICE`].
fn altered_notices(text: &str) -> Vec<String> {
    let offset = ISOLATION_NOTICE.len() - NOTICE_FRAGMENT.len() - 1;
    text.match_indices(NOTICE_FRAGMENT)
        .filter(|(index, _)| {
            !index
                .checked_sub(offset)
                .and_then(|start| text.get(start..start + ISOLATION_NOTICE.len()))
                .is_some_and(|candidate| candidate == ISOLATION_NOTICE)
        })
        .map(|(index, _)| excerpt(text, index, NOTICE_FRAGMENT.len()))
        .collect()
}

/// Returns whether `label` appears in `text` as whole words, optionally in
/// a plural ending with `s`, so `Chat` does not match `LocalChat`.
fn contains_word(text: &str, label: &str) -> bool {
    text.match_indices(label).any(|(index, _)| {
        let end = index + label.len();
        starts_word(text, index)
            && (ends_word(text, end)
                || (text.as_bytes().get(end) == Some(&b's') && ends_word(text, end + 1)))
    })
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn starts_word(text: &str, index: usize) -> bool {
    index == 0 || !is_word_byte(text.as_bytes()[index - 1])
}

fn ends_word(text: &str, end: usize) -> bool {
    text.as_bytes()
        .get(end)
        .is_none_or(|byte| !is_word_byte(*byte))
}

/// Returns `length` bytes at `index` with up to 30 bytes on each side.
fn excerpt(text: &str, index: usize, length: usize) -> String {
    let mut start = index.saturating_sub(30);
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (index + length + 30).min(text.len());
    while !text.is_char_boundary(end) {
        end += 1;
    }
    text[start..end].to_owned()
}

/// Replaces every run of whitespace with one space.
#[must_use]
pub fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
