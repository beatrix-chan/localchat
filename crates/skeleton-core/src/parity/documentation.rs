//! Feature-inventory and LocalSend declaration checks for the documentation.
//!
//! [`FEATURE_INVENTORY`] is the single list of user-visible capabilities and
//! whether each one is available today. [`check_feature_inventory`] compares
//! it with the documentation site so a planned capability is never described
//! as available and an available one is never still labeled planned.
//!
//! [`LOCALSEND_DECLARATION`] is the substantive declaration data both
//! declaration files must carry. [`check_declaration`] checks one file
//! against it, so the root and documentation copies agree in substance while
//! their surrounding formatting may differ.

use super::terminology::{normalize_whitespace, TextSurface};
use std::fmt;

/// Whether a documented capability can be used today.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Availability {
    /// Implemented and enabled in at least one product.
    Available,
    /// Not implemented yet, or not usable in any product yet.
    Planned,
}

/// One user-visible capability the documentation mentions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DocumentedFeature {
    /// The capability, for reports.
    pub name: &'static str,
    /// Whether it can be used today.
    pub availability: Availability,
    /// Lowercase phrases that identify the capability in documentation text.
    pub phrases: &'static [&'static str],
}

/// The capabilities whose availability the documentation must state
/// accurately. Update an entry in the same change that makes its capability
/// available.
pub const FEATURE_INVENTORY: &[DocumentedFeature] = &[
    DocumentedFeature {
        name: "Tic-tac-toe",
        availability: Availability::Available,
        phrases: &["tic-tac-toe"],
    },
    DocumentedFeature {
        name: "Nearby sessions",
        availability: Availability::Available,
        phrases: &["nearby sessions"],
    },
    DocumentedFeature {
        name: "Documentation site at /docs/",
        availability: Availability::Available,
        phrases: &["`/docs/`"],
    },
    DocumentedFeature {
        name: "Render Blueprint",
        availability: Availability::Available,
        phrases: &["`render.yaml`"],
    },
    DocumentedFeature {
        name: "File transfer",
        availability: Availability::Available,
        phrases: &["file transfer", "file sharing"],
    },
    DocumentedFeature {
        name: "Render public demo deployment",
        availability: Availability::Planned,
        // Not the bare `Public demo` header label, which LocalChat Web shows today.
        phrases: &["render public demo", "public demo on render"],
    },
    DocumentedFeature {
        name: "In-session name change",
        availability: Availability::Planned,
        phrases: &["name inside a session"],
    },
];

/// The marker that labels a planned capability in documentation text.
pub const PLANNED_MARKER: &str = "planned";

/// Phrases that, besides [`PLANNED_MARKER`], tell a reader that a planned
/// capability cannot be used yet.
pub const UNAVAILABLE_MARKERS: &[&str] =
    &["not available", "not yet", "not set up", "not deployed"];

/// Returns whether `surface` names a page that gives available-feature
/// instructions: the user manual and the site's front page.
#[must_use]
pub fn gives_feature_instructions(surface: &str) -> bool {
    let surface = surface.replace('\\', "/");
    surface.starts_with("user-manual/") || surface == "_index.md"
}

/// One feature-inventory problem.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FeatureFinding {
    /// A planned capability is described without a planned marker.
    PlannedDescribedAsAvailable {
        /// The page.
        surface: String,
        /// The capability.
        feature: &'static str,
        /// The paragraph.
        text: String,
    },
    /// An available capability is still labeled planned.
    AvailableMarkedPlanned {
        /// The page.
        surface: String,
        /// The capability.
        feature: &'static str,
        /// The sentence.
        text: String,
    },
}

impl fmt::Display for FeatureFinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlannedDescribedAsAvailable {
                surface,
                feature,
                text,
            } => write!(
                formatter,
                "{surface}: planned {feature:?} is described without a planned marker: {text:?}"
            ),
            Self::AvailableMarkedPlanned {
                surface,
                feature,
                text,
            } => write!(
                formatter,
                "{surface}: available {feature:?} is still labeled planned: {text:?}"
            ),
        }
    }
}

/// Checks documentation pages against `inventory`.
///
/// Matching is case-insensitive and ignores TOML front matter and fenced
/// code blocks. The rules are:
///
/// - On pages that give feature instructions (see
///   [`gives_feature_instructions`]), every paragraph that names a planned
///   capability also contains [`PLANNED_MARKER`] or one of
///   [`UNAVAILABLE_MARKERS`]. A paragraph is one source line. This is the
///   documentation convention: mark a planned capability on the same line
///   that names it, preferably with `*(planned)*`; a marker on another line
///   does not count. Developer-guide pages are exempt.
/// - On every page, no sentence that names an available capability contains
///   [`PLANNED_MARKER`]. A sentence ends at `. ` or at the end of its line,
///   so a `*(planned)*` marker belongs to the sentence it sits in.
#[must_use]
pub fn check_feature_inventory(
    inventory: &[DocumentedFeature],
    surfaces: &[TextSurface],
) -> Vec<FeatureFinding> {
    let mut findings = Vec::new();
    for surface in surfaces {
        let instructions = gives_feature_instructions(&surface.name);
        for paragraph in prose_lines(&surface.text) {
            let lower = paragraph.to_ascii_lowercase();
            for feature in inventory {
                match feature.availability {
                    Availability::Planned => {
                        if instructions && names(feature, &lower) && !marks_unavailable(&lower) {
                            findings.push(FeatureFinding::PlannedDescribedAsAvailable {
                                surface: surface.name.clone(),
                                feature: feature.name,
                                text: paragraph.trim().to_owned(),
                            });
                        }
                    }
                    Availability::Available => {
                        for sentence in lower.split(". ") {
                            if names(feature, sentence) && sentence.contains(PLANNED_MARKER) {
                                findings.push(FeatureFinding::AvailableMarkedPlanned {
                                    surface: surface.name.clone(),
                                    feature: feature.name,
                                    text: sentence.trim().to_owned(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    findings
}

fn names(feature: &DocumentedFeature, lower: &str) -> bool {
    feature.phrases.iter().any(|phrase| lower.contains(phrase))
}

fn marks_unavailable(lower: &str) -> bool {
    lower.contains(PLANNED_MARKER)
        || UNAVAILABLE_MARKERS
            .iter()
            .any(|marker| lower.contains(marker))
}

/// Returns the lines of a Markdown page outside `+++` front matter and
/// fenced code blocks.
fn prose_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut front_matter = false;
    let mut code = false;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed == "+++" && (index == 0 || front_matter) {
            front_matter = !front_matter;
        } else if trimmed.starts_with("```") {
            code = !code;
        } else if !front_matter && !code {
            lines.push(line);
        }
    }
    lines
}

/// What the project has taken from LocalSend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeclarationState {
    /// General conceptual inspiration only. No LocalSend code, protocol text,
    /// documentation, diagrams, examples, assets, or branding is copied or
    /// adapted, and no affiliation or endorsement is claimed.
    ConceptualInspirationOnly,
}

impl DeclarationState {
    /// The statements each declaration file must contain verbatim, apart
    /// from whitespace and apostrophe style.
    #[must_use]
    pub const fn required_statements(self) -> &'static [&'static str] {
        match self {
            Self::ConceptualInspirationOnly => &[
                "LocalChat is inspired by LocalSend, an open-source cross-platform file-sharing application.",
                "LocalChat is an independent project. It is not affiliated with, endorsed by, or an official product of the LocalSend project or its maintainers.",
                "LocalChat uses its own protocol, server, clients, user interface, and implementation.",
                "No LocalSend source code, documentation text, protocol text, diagrams, examples, or assets have been copied, adapted, or directly incorporated in LocalChat. LocalChat is inspired by LocalSend's general concept only.",
                "No LocalSend code was copied or adapted.",
                "LocalChat does not use LocalSend branding, logos, or trademarks in a way that implies affiliation or endorsement.",
            ],
        }
    }
}

/// One row of the "Referenced LocalSend materials" table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeclaredReference {
    /// The material.
    pub material: &'static str,
    /// The source URL, shown as a link to itself.
    pub source: &'static str,
    /// The version or commit used.
    pub version: &'static str,
    /// The license claim.
    pub license: &'static str,
    /// How the material is used.
    pub usage: &'static str,
    /// What was changed or adapted.
    pub changes: &'static str,
}

impl DeclaredReference {
    /// The table cells, in column order.
    #[must_use]
    pub fn cells(&self) -> [String; 6] {
        [
            self.material.to_owned(),
            format!("[{0}]({0})", self.source),
            self.version.to_owned(),
            self.license.to_owned(),
            self.usage.to_owned(),
            self.changes.to_owned(),
        ]
    }
}

/// The substantive LocalSend declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalSendDeclaration {
    /// What the project has taken from LocalSend.
    pub state: DeclarationState,
    /// The referenced materials, in table order.
    pub references: &'static [DeclaredReference],
}

/// The current declaration. Change it, and both declaration files, only when
/// separately approved LocalSend material is introduced.
pub const LOCALSEND_DECLARATION: LocalSendDeclaration = LocalSendDeclaration {
    state: DeclarationState::ConceptualInspirationOnly,
    references: &[
        DeclaredReference {
            material: "LocalSend project",
            source: "https://github.com/localsend/localsend",
            version: "No specific version or commit used",
            license: "No LocalSend license claim made",
            usage: "General product and user-experience inspiration only",
            changes: "No LocalSend expression was copied or adapted",
        },
        DeclaredReference {
            material: "LocalSend protocol repository",
            source: "https://github.com/localsend/protocol",
            version: "No specific version or commit used",
            license: "No LocalSend protocol license claim made",
            usage: "High-level design context only",
            changes: "No protocol text, schema, example, or diagram was copied or adapted",
        },
    ],
};

/// The declaration files, relative to the repository root: the
/// authoritative root file and the copy the documentation site publishes.
pub const DECLARATION_FILES: [&str; 2] = ["DECLARATION.md", "docs/content/legal/DECLARATION.md"];

/// One declaration problem.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeclarationFinding {
    /// A required statement is missing or reworded.
    MissingStatement {
        /// The file.
        surface: String,
        /// The statement.
        statement: &'static str,
    },
    /// The referenced-materials table differs from the declaration data.
    ReferencesDiffer {
        /// The file.
        surface: String,
        /// The rows the declaration data expects.
        expected: Vec<[String; 6]>,
        /// The rows the file has.
        found: Vec<Vec<String>>,
    },
}

impl fmt::Display for DeclarationFinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingStatement { surface, statement } => {
                write!(formatter, "{surface}: missing statement {statement:?}")
            }
            Self::ReferencesDiffer {
                surface,
                expected,
                found,
            } => write!(
                formatter,
                "{surface}: referenced materials {found:?} differ from {expected:?}"
            ),
        }
    }
}

/// Checks one declaration file against `declaration`.
///
/// The file must contain every statement its state requires, ignoring
/// whitespace and apostrophe style, and its only Markdown table rows (other
/// than the header and separator) must equal the declared references.
#[must_use]
pub fn check_declaration(
    declaration: &LocalSendDeclaration,
    surface: &TextSurface,
) -> Vec<DeclarationFinding> {
    let mut findings = Vec::new();
    let text = normalize_whitespace(&surface.text).replace('\u{2019}', "'");
    for statement in declaration.state.required_statements() {
        if !text.contains(statement) {
            findings.push(DeclarationFinding::MissingStatement {
                surface: surface.name.clone(),
                statement,
            });
        }
    }
    let expected: Vec<[String; 6]> = declaration
        .references
        .iter()
        .map(DeclaredReference::cells)
        .collect();
    let found = table_rows(&surface.text);
    let matches = found.len() == expected.len()
        && found
            .iter()
            .zip(&expected)
            .all(|(row, cells)| row.as_slice() == cells.as_slice());
    if !matches {
        findings.push(DeclarationFinding::ReferencesDiffer {
            surface: surface.name.clone(),
            expected,
            found,
        });
    }
    findings
}

/// Returns the trimmed cells of every Markdown table row, skipping header
/// rows (first cell `Material`) and separator rows.
fn table_rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .map(str::trim)
        .filter(|line| line.starts_with('|'))
        .map(|line| {
            line.trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect::<Vec<_>>()
        })
        .filter(|cells| {
            cells.first().is_some_and(|first| first != "Material")
                && !cells
                    .iter()
                    .all(|cell| !cell.is_empty() && cell.chars().all(|c| c == '-' || c == ':'))
        })
        .collect()
}

#[cfg(test)]
mod tests;
