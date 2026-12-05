//! The guards of `cargo xtask check`, read from one reading of the workspace, and
//! `cargo xtask guards`, which lists every place of every guard, on or off.
//!
//! The guards that read words and pointers run in the step "names"
//! ([`TEXT_GUARDS`]); those that read the code's shape, in the step "layers"
//! ([`CODE_GUARDS`]).

use std::cell::OnceCell;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::guard::{Guard, Listing, Place};
use crate::production::{self, Source};
use crate::web_sources::{self, WebSource};

/// What the guards read, each part read once, when a guard first asks for it.
#[derive(Debug)]
pub(crate) struct Workspace {
    root: PathBuf,
    rust: OnceCell<Vec<Source>>,
    web: OnceCell<Vec<WebSource>>,
}

impl Workspace {
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            rust: OnceCell::new(),
            web: OnceCell::new(),
        }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The production Rust of the crates.
    ///
    /// # Errors
    ///
    /// Fails if a source cannot be read or parsed.
    pub(crate) fn rust(&self) -> Result<&[Source]> {
        if let Some(sources) = self.rust.get() {
            return Ok(sources);
        }
        let sources = production::read(&self.root)?;
        Ok(self.rust.get_or_init(|| sources))
    }

    /// The production code of the web app.
    ///
    /// # Errors
    ///
    /// Fails if git cannot list the files or a file cannot be read.
    pub(crate) fn web(&self) -> Result<&[WebSource]> {
        if let Some(sources) = self.web.get() {
            return Ok(sources);
        }
        let sources = web_sources::read(&self.root)?;
        Ok(self.web.get_or_init(|| sources))
    }
}

/// What a guard found: what it read (`"812 sources"`) and the places.
pub(crate) type Found = (String, Vec<Place>);

/// A guard and how it finds its places.
pub(crate) type Entry = (Guard, fn(&Workspace) -> Result<Found>);

/// The guards of the step "names".
pub(crate) const TEXT_GUARDS: [Entry; 3] = [
    (crate::yap::GUARD, crate::yap::places),
    (crate::doc_links::GUARD, crate::doc_links::places),
    (crate::trailers::GUARD, crate::trailers::places),
];

/// The guards of the step "layers".
pub(crate) const CODE_GUARDS: [Entry; 5] = [
    (crate::env_reads::GUARD, crate::env_reads::places),
    (crate::migrations::GUARD, crate::migrations::places),
    (crate::json_values::GUARD, crate::json_values::places),
    (crate::escaping::GUARD, crate::escaping::places),
    (crate::swallowed::GUARD, crate::swallowed::places),
];

/// Runs `guards` on one reading of the workspace. Every guard runs, also after one
/// failed.
///
/// # Errors
///
/// Fails if a guard that is on found a place, or could not read what it reads.
pub(crate) fn run(workspace: &Workspace, guards: &[Entry], listing: Listing) -> Result<()> {
    let mut failed = Vec::new();
    for (guard, places) in guards {
        let result =
            places(workspace).and_then(|(read, found)| guard.report(&read, &found, listing));
        if let Err(error) = result {
            crate::steps::say(&format!("    {}: {error:#}", guard.name));
            failed.push(guard.name);
        }
    }
    if !failed.is_empty() {
        bail!("the guards that failed: {}", failed.join(", "));
    }
    Ok(())
}

/// `cargo xtask guards`: every place of every guard, those that are off included.
///
/// # Errors
///
/// Fails as [`run`] does.
pub(crate) fn list(root: &Path) -> Result<()> {
    run_lists(
        &Workspace::new(root),
        &[&TEXT_GUARDS, &CODE_GUARDS],
        Listing::Every,
    )
}

/// Runs the guards of every list as one list, so that a failure names the failed guards
/// of them all.
fn run_lists(workspace: &Workspace, lists: &[&[Entry]], listing: Listing) -> Result<()> {
    run(workspace, &lists.concat(), listing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::Switch;

    const TEXT: Guard = Guard {
        name: "a text guard",
        switch: Switch::On,
        fix: "fix the text",
    };
    const CODE: Guard = Guard {
        name: "a code guard",
        switch: Switch::On,
        fix: "fix the code",
    };

    #[test]
    fn every_failed_guard_of_every_list_is_named() {
        let one_place: fn(&Workspace) -> Result<Found> =
            |_| Ok(("1 file".to_owned(), vec![Place::new("a.rs", 1, "a place")]));
        let error = run_lists(
            &Workspace::new(Path::new(".")),
            &[&[(TEXT, one_place)], &[(CODE, one_place)]],
            Listing::Short,
        )
        .expect_err("both guards fail");
        assert_eq!(
            error.to_string(),
            "the guards that failed: a text guard, a code guard"
        );
    }
}
