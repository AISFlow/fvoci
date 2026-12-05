//! `cargo xtask check`, in the step "names": pointers to documents that are gone.
//!
//! The documents and the code point at each other by path: a path in backticks, or the
//! target of a Markdown link. When a document is moved, cut or folded into another,
//! a pointer left behind sends the next reader nowhere, and a reviewer has to catch it.
//! In every file git tracks but the copies of another repository (the files an
//! `upstream.json` lists, by their hash, under the `upstream/` beside it, as
//! `vendor/rhwp-studio/import.mjs` writes them), the guard reads the paths to a Markdown
//! document written in backticks or as the target of a Markdown link, and refuses one
//! that names no file. A copy's pointers are the other repository's. A path in backticks is read as one of the
//! repository's when its first directory is one of the repository's own, or of the
//! package the file is in (the nearest directory above it with a `package.json` or a
//! `Cargo.toml`); it is found from the root, from that package or from the file's
//! directory. A link's target is found from the file's directory, as Markdown reads it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::guard::{Guard, Place, Switch};
use crate::guards::{Found, Workspace};
use crate::names;

pub(crate) const GUARD: Guard = Guard {
    name: "pointers to documents that are gone",
    switch: Switch::On,
    fix: "point at the document where it is now, or drop the pointer with the passage it \
          stood for",
};

/// The manifest of a copy of another repository, and the directory beside it that holds
/// the copy.
const UPSTREAM_MANIFEST: &str = "upstream.json";
const UPSTREAM: &str = "upstream/";

/// The files that make a directory a package.
const PACKAGE_MANIFESTS: [&str; 2] = ["package.json", "Cargo.toml"];

/// The guard's places in the repository.
///
/// # Errors
///
/// Fails if git cannot list the files or one cannot be read.
pub(crate) fn places(workspace: &Workspace) -> Result<Found> {
    let root = workspace.root();
    let files = names::tracked_files(root)?;
    let top: BTreeSet<String> = files
        .iter()
        .filter_map(|file| file.split('/').next())
        .map(str::to_owned)
        .collect();
    let mut copies = BTreeSet::new();
    for manifest in files
        .iter()
        .filter(|file| Path::new(file).file_name() == Some(UPSTREAM_MANIFEST.as_ref()))
    {
        let text = std::fs::read_to_string(root.join(manifest))
            .with_context(|| format!("reading {manifest}"))?;
        copies.extend(copied(manifest, &text).with_context(|| format!("reading {manifest}"))?);
    }
    let mut places = Vec::new();
    for file in files.iter().filter(|file| !copies.contains(*file)) {
        let text =
            names::tracked_text(&root.join(file)).with_context(|| format!("reading {file}"))?;
        places.extend(find(root, &top, file, &text)?);
    }
    Ok((format!("{} files", files.len()), places))
}

/// The files, from the root, that the `upstream.json` at `manifest` with the text
/// `text` lists: its keys, under the `upstream/` beside it.
///
/// # Errors
///
/// Fails if the text is not a JSON object of hashes.
pub(crate) fn copied(manifest: &str, text: &str) -> Result<Vec<String>> {
    let directory = &manifest[..manifest.len() - UPSTREAM_MANIFEST.len()];
    let hashes: std::collections::BTreeMap<String, String> = serde_json::from_str(text)?;
    Ok(hashes
        .into_keys()
        .map(|file| format!("{directory}{UPSTREAM}{file}"))
        .collect())
}

/// The pointers of the file `file` (from the root) with the text `text` that name no file.
///
/// # Errors
///
/// Fails if the directory of the file's package cannot be read.
pub(crate) fn find(
    root: &Path,
    top: &BTreeSet<String>,
    file: &str,
    text: &str,
) -> Result<Vec<Place>> {
    let directory = Path::new(file).parent().unwrap_or(Path::new(""));
    let package = package_of(root, directory);
    let listing = root.join(&package);
    let package_top = std::fs::read_dir(&listing)
        .and_then(|entries| {
            entries
                .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
                .collect::<std::io::Result<BTreeSet<String>>>()
        })
        .with_context(|| format!("reading {}", listing.display()))?;
    let mut places = Vec::new();
    for (index, line) in text.lines().enumerate() {
        for path in in_backticks(line) {
            let first = path
                .trim_start_matches("./")
                .split('/')
                .next()
                .unwrap_or("");
            let ours = top.contains(first) || package_top.contains(first);
            let found = [Path::new(""), package.as_path(), directory]
                .iter()
                .any(|base| root.join(base).join(path).is_file());
            if ours && !found {
                places.push(Place::new(file, index + 1, format!("`{path}` is no file")));
            }
        }
        for target in link_targets(line) {
            if !root.join(directory).join(target).is_file() {
                places.push(Place::new(
                    file,
                    index + 1,
                    format!("the link to {target} leads to no file"),
                ));
            }
        }
    }
    Ok(places)
}

/// The nearest directory at or above `directory` that holds a package's manifest, or
/// the root.
fn package_of(root: &Path, directory: &Path) -> PathBuf {
    let mut at = Some(directory);
    while let Some(candidate) = at.filter(|candidate| !candidate.as_os_str().is_empty()) {
        if PACKAGE_MANIFESTS
            .iter()
            .any(|manifest| root.join(candidate).join(manifest).is_file())
        {
            return candidate.to_owned();
        }
        at = candidate.parent();
    }
    PathBuf::new()
}

/// Whether a text is a path to a Markdown document: a directory, a `/`, and a name
/// that ends `.md`, of the characters of paths alone.
fn is_document_path(text: &str) -> bool {
    text.contains('/')
        && Path::new(text)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        && !text.contains("://")
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '@'))
}

/// The paths to documents in the backticks of a line.
fn in_backticks(line: &str) -> Vec<&str> {
    line.split('`')
        .skip(1)
        .step_by(2)
        .filter(|inside| is_document_path(inside))
        .collect()
}

/// The targets of the Markdown links of a line that are paths to documents.
fn link_targets(line: &str) -> Vec<&str> {
    line.match_indices("](")
        .filter_map(|(at, _)| {
            let rest = &line[at + 2..];
            let target = &rest[..rest.find(')')?];
            let target = target.split('#').next().unwrap_or(target);
            is_document_path(target).then_some(target)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::{scratch, write};

    #[test]
    fn a_pointer_to_a_missing_document_is_refused() {
        let root = scratch("doc-links");
        write(&root, "docs/handoff.md", "# Handoff\n");
        write(&root, "apps/web/package.json", "{}\n");
        write(&root, "apps/web/src/lib/README.md", "# Layers\n");
        write(&root, "apps/web/docs/a.md", "");
        let top: BTreeSet<String> = ["docs", "apps", "crates"].map(str::to_owned).into();
        // Written with stand-ins, so that this file holds no pointer of its own: `^` is
        // a backtick and `~` opens a link's target.
        let text = "See ^docs/handoff.md^ and ^src/lib/README.md^.\n\
                    The notes were in ^docs/notes.md^.\n\
                    [layers]~../src/lib/README.md) [gone]~../docs/gone.md#top)\n\
                    Data: ^Export/Home.md^, ^https://x.org/a/b.md^, ^README.md^.\n"
            .replace('^', "`")
            .replace('~', "](");
        let found: Vec<String> = find(&root, &top, "apps/web/docs/a.md", &text)
            .expect("the scratch package is read")
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            found,
            [
                "apps/web/docs/a.md:2: ^docs/notes.md^ is no file".replace('^', "`"),
                "apps/web/docs/a.md:3: the link to ../docs/gone.md leads to no file".to_owned(),
            ]
        );
    }

    #[test]
    fn the_copies_of_another_repository_are_those_its_manifest_lists() {
        assert_eq!(
            copied(
                "vendor/x/upstream.json",
                r#"{"LICENSE": "1c3a", "src/a.ts": "d35f"}"#
            )
            .expect("the manifest reads"),
            ["vendor/x/upstream/LICENSE", "vendor/x/upstream/src/a.ts"]
        );
    }
}
