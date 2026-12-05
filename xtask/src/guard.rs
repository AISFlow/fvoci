//! What the guards of `cargo xtask check` share: the place a guard refuses, and whether
//! its places fail the step or are only counted.
//!
//! A guard is a rule that the code has broken before and a reviewer caught: it is held
//! by a module of its own, and every place it refuses is printed with its file, its line
//! and the one line that says how to fix it. A guard that the tree still breaks is
//! [`Switch::Off`]: its places are counted on every check and listed by
//! `cargo xtask guards`, and it is turned on in the change that removes the last of them.

use std::fmt;

use anyhow::{Result, bail};

use crate::steps;

/// Whether a guard's places fail its step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Switch {
    /// Every place fails the step.
    On,
    /// The places are counted and the step passes: the tree breaks the rule still, in
    /// places that wait for their own change.
    Off,
}

/// How much of what a guard found is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Listing {
    /// A guard that is off prints its count and its first places: `cargo xtask check`.
    Short,
    /// Every place of every guard: `cargo xtask guards`.
    Every,
}

/// The places of a guard that is off that `cargo xtask check` prints.
const SHOWN_WHEN_OFF: usize = 3;

/// A place a guard refuses.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    /// The file, from the workspace root, with `/`.
    pub(crate) file: String,
    /// The line, from 1; 0 where the place is no file's line (a commit).
    pub(crate) line: usize,
    /// What is there, in a few words.
    pub(crate) what: String,
}

impl Place {
    pub(crate) fn new(file: &str, line: usize, what: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            line,
            what: what.into(),
        }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            write!(formatter, "{}: {}", self.file, self.what)
        } else {
            write!(formatter, "{}:{}: {}", self.file, self.line, self.what)
        }
    }
}

/// A guard: its name, its switch and how a place of it is fixed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Guard {
    /// The name, as `cargo xtask guards` lists it.
    pub(crate) name: &'static str,
    pub(crate) switch: Switch,
    /// The one line that says how to fix a place: printed after the places.
    pub(crate) fix: &'static str,
}

impl Guard {
    /// The lines that say what the guard found in `read` (`"812 files"`).
    pub(crate) fn lines(&self, read: &str, places: &[Place], listing: Listing) -> Vec<String> {
        let mut places = places.to_vec();
        places.sort();
        places.dedup();
        if places.is_empty() {
            return vec![format!("    {}: nothing in {read}", self.name)];
        }
        let state = match self.switch {
            Switch::On => "",
            Switch::Off => " (off: counted, not failing)",
        };
        let mut lines = vec![format!(
            "    {}{state}: {} places in {read}",
            self.name,
            places.len()
        )];
        let shown = match (self.switch, listing) {
            (Switch::Off, Listing::Short) => SHOWN_WHEN_OFF.min(places.len()),
            _ => places.len(),
        };
        lines.extend(places[..shown].iter().map(|place| format!("    {place}")));
        if shown < places.len() {
            lines.push(format!(
                "    … and {} more: `cargo xtask guards` lists them",
                places.len() - shown
            ));
        }
        lines.push(format!("    fix: {}", self.fix));
        lines
    }

    /// Prints what the guard found, and fails if it is on and found a place.
    ///
    /// # Errors
    ///
    /// Fails if the guard is on and `places` is not empty.
    pub(crate) fn report(&self, read: &str, places: &[Place], listing: Listing) -> Result<()> {
        for line in self.lines(read, places, listing) {
            steps::say(&line);
        }
        if self.switch == Switch::On && !places.is_empty() {
            bail!("{} places break the guard {}", places.len(), self.name);
        }
        Ok(())
    }
}

/// Asserts that `found`, each `file:line: what`, holds the places `wanted` in order,
/// each as its `file:line` and a key phrase of what it says: a test pins where a guard
/// points and the words that tell its finding apart, not the whole sentence.
#[cfg(test)]
pub(crate) fn assert_places(found: &[impl AsRef<str>], wanted: &[(&str, &str)]) {
    let found: Vec<&str> = found.iter().map(AsRef::as_ref).collect();
    assert_eq!(found.len(), wanted.len(), "{found:#?}");
    for (place, (at, phrase)) in found.iter().zip(wanted) {
        assert!(
            place.starts_with(&format!("{at}: ")) && place.contains(phrase),
            "{place:?} is at {at} and says {phrase:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Guard = Guard {
        name: "probe",
        switch: Switch::On,
        fix: "do the right thing",
    };

    #[test]
    fn a_place_is_printed_with_its_file_line_and_fix() {
        let places = [Place::new("crates/a/src/b.rs", 7, "a bad thing")];
        let lines = ON.lines("1 file", &places, Listing::Short);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].contains("1 places"), "{lines:?}");
        assert!(lines[1].contains("crates/a/src/b.rs:7: "), "{lines:?}");
        assert!(lines[2].trim_start().starts_with("fix: "), "{lines:?}");
        let failed = ON.report("1 file", &places, Listing::Short);
        assert!(
            failed
                .expect_err("an on guard fails")
                .to_string()
                .contains("probe"),
            "the failure names the guard"
        );
    }

    #[test]
    fn a_guard_that_is_off_counts_and_passes() {
        let off = Guard {
            switch: Switch::Off,
            ..ON
        };
        let places: Vec<Place> = (1..=5).map(|line| Place::new("a.rs", line, "x")).collect();
        let lines = off.lines("2 files", &places, Listing::Short);
        assert!(
            lines[0].contains("off") && lines[0].contains("5 places"),
            "{lines:?}"
        );
        assert_eq!(lines.len(), 1 + SHOWN_WHEN_OFF + 2, "{lines:?}");
        assert!(lines[SHOWN_WHEN_OFF + 1].contains("2 more"), "{lines:?}");
        assert_eq!(
            off.lines("2 files", &places, Listing::Every).len(),
            1 + 5 + 1
        );
        off.report("2 files", &places, Listing::Short)
            .expect("an off guard passes");
    }

    #[test]
    fn nothing_found_is_one_line() {
        let lines = ON.lines("3 files", &[], Listing::Short);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("nothing"), "{lines:?}");
    }
}
