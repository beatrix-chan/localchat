//! Source and manifest checks that keep the products independent.
//!
//! The parity harness runs inside each product's own test suite. These
//! checks let each suite prove that neither the harness nor anything else
//! made it import, embed, or depend on the other product.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// One place where a product tree names something it must not use.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundaryViolation {
    /// The file, relative to the product root.
    pub file: PathBuf,
    /// What was found.
    pub finding: String,
}

/// File extensions read as text. Other files are checked by name only.
const TEXT_EXTENSIONS: [&str; 8] = ["rs", "toml", "js", "css", "html", "txt", "md", "json"];

/// Scans every file under `root`, which must be one product's directory.
///
/// A violation is reported when:
///
/// - a file name or text file contains one of `forbidden`, so manifests,
///   sources, scripts, fixtures, and assets cannot name the other product,
///   its interface crate, or its assets;
/// - `include_str!` or `include_bytes!` embeds a path outside `root`;
/// - a `#[path = ...]` attribute points outside `root`.
///
/// Callers should build `forbidden` at run time, for example with
/// `concat`, so the calling test file does not match itself.
pub fn scan_product_tree(root: &Path, forbidden: &[String]) -> io::Result<Vec<BoundaryViolation>> {
    // Not canonicalized: Windows verbatim paths would stop `/` in embedded
    // paths from acting as a separator.
    let root = resolve(root).ok_or_else(|| io::Error::other("the root escapes itself"))?;
    let mut violations = Vec::new();
    let mut directories = vec![root.clone()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory)? {
            let path = entry?.path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            scan_file(&root, &path, forbidden, &mut violations)?;
        }
    }
    violations.sort_by(|left, right| left.file.cmp(&right.file));
    Ok(violations)
}

fn scan_file(
    root: &Path,
    path: &Path,
    forbidden: &[String],
    violations: &mut Vec<BoundaryViolation>,
) -> io::Result<()> {
    let relative = path.strip_prefix(root).unwrap_or(path).to_path_buf();
    let mut report = |finding: String| {
        violations.push(BoundaryViolation {
            file: relative.clone(),
            finding,
        });
    };
    let file_name = relative.to_string_lossy().replace('\\', "/");
    for name in forbidden {
        if file_name.contains(name.as_str()) {
            report(format!("file name contains {name}"));
        }
    }
    let is_text = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| TEXT_EXTENSIONS.contains(&extension));
    if !is_text {
        return Ok(());
    }
    let text = fs::read_to_string(path)?;
    for name in forbidden {
        if text.contains(name.as_str()) {
            report(format!("text names {name}"));
        }
    }
    let directory = path.parent().unwrap_or(root);
    for target in embedded_paths(&text) {
        if !stays_within(root, &directory.join(&target)) {
            report(format!("embeds {target} from outside the product"));
        }
    }
    Ok(())
}

/// Returns the first string literal after each `include_str!(`,
/// `include_bytes!(`, and `#[path =` in `text`.
fn embedded_paths(text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for marker in ["include_str!(", "include_bytes!(", "#[path"] {
        for (index, _) in text.match_indices(marker) {
            let rest = &text[index + marker.len()..];
            let literal = rest
                .split_once('"')
                .and_then(|(_, after)| after.split_once('"'))
                .map(|(literal, _)| literal.to_owned());
            if let Some(literal) = literal {
                paths.push(literal);
            }
        }
    }
    paths
}

/// Returns whether `path`, after resolving `.` and `..` lexically, is inside
/// `root`.
fn stays_within(root: &Path, path: &Path) -> bool {
    resolve(path).is_some_and(|resolved| resolved.starts_with(root))
}

/// Resolves `.` and `..` without touching the file system.
fn resolve(path: &Path) -> Option<PathBuf> {
    let mut resolved = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                if !resolved.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            other => resolved.push(other),
        }
    }
    Some(resolved)
}

/// Returns the `[dependencies]`, `[dev-dependencies]`, and
/// `[build-dependencies]` names declared in a Cargo manifest.
///
/// The parser reads only `name = ...` lines and `[dependencies.name]`
/// headers, which is the form this workspace uses.
#[must_use]
pub fn manifest_dependencies(manifest: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_dependencies = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(header) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            let table = header.rsplit('.').next().unwrap_or(header);
            let section = header.split('.').next().unwrap_or(header);
            in_dependencies = is_dependency_table(header);
            if !in_dependencies && is_dependency_table(section) && table != section {
                names.push(table.to_owned());
            }
            continue;
        }
        if !in_dependencies || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, _)) = line.split_once('=') {
            let name = name.trim();
            let name = name.split('.').next().unwrap_or(name);
            names.push(name.to_owned());
        }
    }
    names.sort();
    names.dedup();
    names
}

fn is_dependency_table(header: &str) -> bool {
    matches!(
        header,
        "dependencies" | "dev-dependencies" | "build-dependencies"
    ) || header.ends_with(".dependencies")
        || header.ends_with(".dev-dependencies")
        || header.ends_with(".build-dependencies")
}
