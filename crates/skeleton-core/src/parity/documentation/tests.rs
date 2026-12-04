use super::{
    check_declaration, check_feature_inventory, Availability, DeclarationFinding, DeclarationState,
    DocumentedFeature, FeatureFinding, DECLARATION_FILES, FEATURE_INVENTORY, LOCALSEND_DECLARATION,
};
use crate::parity::TextSurface;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

const REPOSITORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Generated from the protocol types and checked by its own test.
const GENERATED_PAGES: &[&str] = &["developer-guide/event-catalog.md"];

const FILES: DocumentedFeature = DocumentedFeature {
    name: "Files",
    availability: Availability::Planned,
    phrases: &["file transfer"],
};
const GAME: DocumentedFeature = DocumentedFeature {
    name: "Game",
    availability: Availability::Available,
    phrases: &["tic-tac-toe"],
};

fn page(name: &str, text: &str) -> TextSurface {
    TextSurface::new(name, text)
}

#[test]
fn a_planned_feature_needs_a_marker_on_instruction_pages() {
    let unmarked = [page(
        "user-manual/a.md",
        "Use file transfer to send a file.\n",
    )];
    assert!(matches!(
        check_feature_inventory(&[FILES], &unmarked).as_slice(),
        [FeatureFinding::PlannedDescribedAsAvailable { .. }]
    ));
    let marked = [
        page("user-manual/a.md", "File transfer is planned.\n"),
        page("_index.md", "File transfer is not available yet.\n"),
        // The developer guide may describe the disabled contract.
        page("developer-guide/a.md", "File transfer answers an error.\n"),
        page(
            "user-manual/b.md",
            "+++\ntitle = \"File transfer\"\n+++\n```\nfile transfer\n```\n",
        ),
    ];
    assert_eq!(check_feature_inventory(&[FILES], &marked), []);
}

#[test]
fn an_available_feature_must_not_be_labeled_planned() {
    let stale = [page(
        "developer-guide/a.md",
        "Tic-tac-toe is *(planned)*.\n",
    )];
    assert!(matches!(
        check_feature_inventory(&[GAME], &stale).as_slice(),
        [FeatureFinding::AvailableMarkedPlanned { .. }]
    ));
    // The marker belongs to its own sentence.
    let current = [page(
        "user-manual/a.md",
        "Tic-tac-toe works. File transfer is not available yet *(planned)*.\n",
    )];
    assert_eq!(check_feature_inventory(&[GAME, FILES], &current), []);
}

fn markdown_files(directory: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            markdown_files(&path, files)?;
        } else if path.extension().is_some_and(|extension| extension == "md") {
            files.push(path);
        }
    }
    Ok(())
}

/// Fails when a page describes a planned capability as available or still
/// labels an available one planned. Update the page or [`FEATURE_INVENTORY`].
#[test]
fn the_documentation_site_matches_the_feature_inventory() -> Result<(), Box<dyn Error>> {
    let content = Path::new(REPOSITORY).join("docs/content");
    let mut files = Vec::new();
    markdown_files(&content, &mut files)?;
    files.sort();
    let mut surfaces = Vec::new();
    for path in &files {
        let name = path
            .strip_prefix(&content)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if !GENERATED_PAGES.contains(&name.as_str()) {
            surfaces.push(TextSurface::new(name, fs::read_to_string(path)?));
        }
    }
    assert!(surfaces.len() > 10, "too few pages under {content:?}");
    let findings = check_feature_inventory(FEATURE_INVENTORY, &surfaces);
    let report: Vec<String> = findings.iter().map(ToString::to_string).collect();
    assert!(findings.is_empty(), "{}", report.join("\n"));
    Ok(())
}

#[test]
fn the_declaration_is_conceptual_inspiration_only() {
    assert_eq!(
        LOCALSEND_DECLARATION.state,
        DeclarationState::ConceptualInspirationOnly
    );
    for reference in LOCALSEND_DECLARATION.references {
        assert!(reference
            .source
            .starts_with("https://github.com/localsend/"));
        assert!(reference.changes.starts_with("No "), "{reference:?}");
    }
}

#[test]
fn both_declaration_files_match_the_declaration_data() -> Result<(), Box<dyn Error>> {
    for file in DECLARATION_FILES {
        let text = fs::read_to_string(Path::new(REPOSITORY).join(file))?;
        let findings = check_declaration(&LOCALSEND_DECLARATION, &TextSurface::new(file, text));
        let report: Vec<String> = findings.iter().map(ToString::to_string).collect();
        assert!(findings.is_empty(), "{}", report.join("\n"));
    }
    Ok(())
}

#[test]
fn a_reworded_statement_or_changed_reference_is_reported() -> Result<(), Box<dyn Error>> {
    let root = fs::read_to_string(Path::new(REPOSITORY).join(DECLARATION_FILES[0]))?;
    let reworded = root.replace("general concept only", "concept");
    assert!(matches!(
        check_declaration(&LOCALSEND_DECLARATION, &page("root", &reworded)).as_slice(),
        [DeclarationFinding::MissingStatement { .. }]
    ));
    let changed = root.replace("High-level design context only", "Copied the schema");
    assert!(matches!(
        check_declaration(&LOCALSEND_DECLARATION, &page("root", &changed)).as_slice(),
        [DeclarationFinding::ReferencesDiffer { .. }]
    ));
    // Wrapping and curly apostrophes do not change the substance.
    let wrapped = root
        .replace(" It is not affiliated", "\nIt is not affiliated")
        .replace("LocalSend's", "LocalSend\u{2019}s");
    assert_eq!(
        check_declaration(&LOCALSEND_DECLARATION, &page("root", &wrapped)),
        []
    );
    Ok(())
}
