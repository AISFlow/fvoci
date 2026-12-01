//! `update.sh` of the round trip: it refuses an `.env` that lacks a secret's line and a
//! service whose profile is off before it stops anything, and fails saying fvoci serves
//! when it expects another commit; then it updates, says how long fvoci was down, and
//! keeps the image that ran before under a tag of its own.

use std::path::Path;

use anyhow::{Context as _, Result, ensure};

use super::super::{
    Trial, fvoci_started, no_secret_in, script_output, secrets_file, write_private,
};
use super::{folder, run_script};
use crate::steps::{capture, say};

/// A secret the trial's `.env` sets, whose line `update.sh` must miss.
const LACKING: &str = "FVOCI_SES_SECRET_ACCESS_KEY";

/// `update.sh` that expects another commit fails after fvoci is ready, saying it
/// serves; then one that expects the image's says how long fvoci was down.
pub(super) fn updates(trial: &Trial, backups: &Path) -> Result<()> {
    let backups = backups.to_string_lossy();
    let (succeeded, said) = script_output(
        trial.script(
            "update.sh",
            &["--no-pull", "--commit", "0000000", "--dir", &backups],
        ),
        "update.sh",
    )?;
    no_secret_in(trial, "update.sh", &said)?;
    ensure!(
        !succeeded && said.contains("is ready and serving, but ping says the commit"),
        "update.sh expecting another commit did not fail saying so: {said}"
    );
    let updated = run_script(trial, "update.sh", &["--no-pull", "--dir", &backups])?;
    let commit = format!("fvoci runs the commit {}", trial.images.revision());
    ensure!(
        updated.contains("fvoci was down") && updated.contains(&commit),
        "update.sh did not say how long fvoci was down and which commit it runs: {updated}"
    );
    say("    update.sh expecting another commit fails, saying fvoci serves");
    for line in updated.lines().filter(|line| line.starts_with("update: ")) {
        say(&format!("    {line}"));
    }
    let tags = kept_tags(trial)?;
    ensure!(
        tags.len() >= 2,
        "two update.sh runs must keep distinct before-update tags (not overwrite the first): {tags:?}"
    );
    say(&format!(
        "    two update.sh runs kept {} distinct before-update tags",
        tags.len()
    ));
    Ok(())
}

/// All `before-update-<project>-*` (and legacy `before-update-<project>`) image tags
/// created by `update.sh` for this trial.
pub(in crate::docker) fn kept_tags(trial: &Trial) -> Result<Vec<String>> {
    let pattern = format!("fvoci-server:before-update-{}*", trial.project);
    let listed = capture(
        "docker",
        &[
            "image",
            "ls",
            "--format",
            "{{.Repository}}:{{.Tag}}",
            "--filter",
            &format!("reference={pattern}"),
        ],
    )?;
    ensure!(listed.succeeded, "docker image ls failed: {}", listed.error);
    Ok(listed
        .output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

/// `update.sh` with an `.env` that lacks a secret's line names it and stops before
/// anything changes: fvoci is the same container, started when it was.
pub(super) fn refuses_a_lacking_env(trial: &Trial, directory: &Path) -> Result<()> {
    let before = fvoci_started(trial)?;
    let env = secrets_file(directory, "lacking.env")?;
    let text = std::fs::read_to_string(&trial.env_file).context("reading the trial's .env")?;
    let line = format!("{LACKING}=");
    let lines: Vec<&str> = text
        .lines()
        .filter(|kept| !kept.starts_with(&line))
        .collect();
    write_private(&env, &lines.join("\n"))?;
    let refused = script_output(
        trial.script(
            "update.sh",
            &[
                "--no-pull",
                "--env-file",
                &env.to_string_lossy(),
                "--dir",
                &folder(directory).join("main").to_string_lossy(),
            ],
        ),
        "update.sh",
    );
    let _ = std::fs::remove_file(&env);
    let (succeeded, said) = refused?;
    no_secret_in(trial, "update.sh", &said)?;
    ensure!(
        !succeeded
            && said.contains(&format!("lacks {LACKING}"))
            && said.contains("Nothing was changed"),
        "update.sh with an .env lacking {LACKING} did not refuse, naming it: {said}"
    );
    ensure!(
        fvoci_started(trial)? == before,
        "update.sh refused but fvoci was made or started anew"
    );
    say(&format!(
        "    update.sh names the lacking {LACKING} and leaves fvoci running"
    ));
    Ok(())
}

/// `update.sh` while a service of a profile runs (mailpit, of `mail`) and the profile is
/// not given: it refuses, naming the service, before anything changes.
pub(super) fn refuses_a_profile_off(trial: &Trial, directory: &Path) -> Result<()> {
    let mailpit = Mailpit::start(trial)?;
    let before = fvoci_started(trial)?;
    let refused = script_output(
        trial.script(
            "update.sh",
            &[
                "--no-pull",
                "--dir",
                &folder(directory).join("main").to_string_lossy(),
            ],
        ),
        "update.sh",
    );
    mailpit.remove()?;
    let (succeeded, said) = refused?;
    no_secret_in(trial, "update.sh", &said)?;
    ensure!(
        !succeeded
            && said.contains("mailpit runs, but compose does not see it")
            && said.contains("Nothing was changed"),
        "update.sh with mailpit running and its profile off did not refuse, naming it: {said}"
    );
    ensure!(
        fvoci_started(trial)? == before,
        "update.sh refused but fvoci was made or started anew"
    );
    say("    update.sh refuses while mailpit runs with its profile off, and leaves fvoci running");
    Ok(())
}

/// mailpit of the profile `mail`, started for one check and removed whatever happens
/// after its start began: left running, it would make every later `update.sh` refuse.
struct Mailpit<'a> {
    trial: &'a Trial,
    removed: bool,
}

impl<'a> Mailpit<'a> {
    const PROFILE: [&'static str; 2] = ["--profile", "mail"];

    fn start(trial: &'a Trial) -> Result<Self> {
        // Made first: a start that fails may have made the container.
        let mailpit = Mailpit {
            trial,
            removed: false,
        };
        let up = ["up", "--detach", "--no-deps", "--wait", "mailpit"];
        let started = trial.compose(&[&Self::PROFILE[..], &up].concat())?;
        ensure!(
            started.succeeded,
            "mailpit did not start: {}",
            started.error
        );
        Ok(mailpit)
    }

    /// Removes the container with its volumes, and fails if one of mailpit is left.
    fn remove(mut self) -> Result<()> {
        self.removed = true;
        remove_mailpit(self.trial)
    }
}

impl Drop for Mailpit<'_> {
    fn drop(&mut self) {
        if !self.removed {
            // One that stays is found by the take-down's look for leftovers.
            let _ = remove_mailpit(self.trial);
        }
    }
}

fn remove_mailpit(trial: &Trial) -> Result<()> {
    let rm = ["rm", "--stop", "--force", "--volumes", "mailpit"];
    let removed = trial.compose(&[&Mailpit::PROFILE[..], &rm].concat())?;
    ensure!(
        removed.succeeded,
        "mailpit was not removed: {}",
        removed.error
    );
    let ps = ["ps", "--all", "--quiet", "mailpit"];
    let left = trial.compose(&[&Mailpit::PROFILE[..], &ps].concat())?;
    ensure!(
        left.succeeded && left.output.is_empty(),
        "mailpit's container is left: {} {}",
        left.output,
        left.error
    );
    Ok(())
}
