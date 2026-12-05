//! `cargo xtask check`, in the step "names": the trailers of the commits not pushed yet.
//!
//! The repository's commits are made public under one author, so a commit carries no
//! `Co-Authored-By:` trailer. A pushed commit is never rewritten, so the guard reads
//! only what can still be fixed: the commits of `HEAD` that no remote-tracking branch
//! holds (`git log HEAD --not --remotes`). Run before a push, it stops the trailer from
//! leaving the machine; in CI, where every commit came from the remote, it reads none.

use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result, bail};

use crate::guard::{Guard, Place, Switch};
use crate::guards::{Found, Workspace};

pub(crate) const GUARD: Guard = Guard {
    name: "co-author trailers in unpushed commits",
    switch: Switch::On,
    fix: "rewrite the unpushed commit without the trailer (`git commit --amend` for the \
          last one) before pushing; pushed commits are never rewritten",
};

/// The trailer refused, in lowercase.
const TRAILER: &str = "co-authored-by:";

/// What separates the fields and the commits in the log that is read.
const FIELD: char = '\u{1f}';
const COMMIT: char = '\u{1e}';

/// The guard's places in the repository.
///
/// # Errors
///
/// Fails if git cannot say which commits are not pushed.
pub(crate) fn places(workspace: &Workspace) -> Result<Found> {
    let root = workspace.root();
    let remotes = git(root, &["for-each-ref", "--count=1", "refs/remotes"])?;
    if remotes.trim().is_empty() {
        // No commit is known to be pushed, so none is known to be free to rewrite.
        return Ok((
            "no remote-tracking branch: no commit".to_owned(),
            Vec::new(),
        ));
    }
    let log = git(
        root,
        &[
            "log",
            "HEAD",
            "--not",
            "--remotes",
            &format!("--format=%h{FIELD}%s{FIELD}%B{COMMIT}"),
        ],
    )?;
    let commits = log.matches(COMMIT).count();
    Ok((format!("{commits} unpushed commits"), find(&log)))
}

/// The commits of a log (as [`places`] asks git for it) that carry the trailer.
pub(crate) fn find(log: &str) -> Vec<Place> {
    log.split(COMMIT)
        .filter_map(|commit| {
            let mut fields = commit.trim_start_matches('\n').splitn(3, FIELD);
            let hash = fields.next()?;
            let subject = fields.next()?;
            let body = fields.next()?;
            body.lines()
                .any(|line| line.trim_start().to_lowercase().starts_with(TRAILER))
                .then(|| {
                    Place::new(
                        &format!("commit {hash}"),
                        0,
                        format!("\"{subject}\" carries a Co-Authored-By trailer"),
                    )
                })
        })
        .collect()
}

fn git(root: &Path, arguments: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .output()
        .context("running git")?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    String::from_utf8(output.stdout).context("git's output is not UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a probe that passes finds.
    const NONE: [Place; 0] = [];

    fn log(commits: &[(&str, &str, &str)]) -> String {
        commits
            .iter()
            .map(|(hash, subject, body)| format!("{hash}{FIELD}{subject}{FIELD}{body}{COMMIT}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_commit_with_the_trailer_is_refused() {
        let found = find(&log(&[
            (
                "abc1234",
                "feat: a",
                "feat: a\n\nBody.\n\nCo-Authored-By: Someone <a@b.c>\n",
            ),
            ("def5678", "fix: b", "fix: b\n\nco-authored-by: x\n"),
            (
                "0123456",
                "docs: c",
                "docs: c\n\nSays co-authored-by: in the text.\n",
            ),
        ]));
        let shown: Vec<String> = found.iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            [
                "commit abc1234: \"feat: a\" carries a Co-Authored-By trailer",
                "commit def5678: \"fix: b\" carries a Co-Authored-By trailer",
            ]
        );
    }

    #[test]
    fn commits_without_it_pass() {
        assert_eq!(
            find(&log(&[(
                "abc1234",
                "feat: a",
                "feat: a\n\nSigned-off-by: x\n"
            )])),
            NONE
        );
        assert_eq!(find(""), NONE);
    }
}
