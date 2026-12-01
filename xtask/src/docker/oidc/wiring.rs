//! fvoci made to reach the provider at a private address and then to trust the trial's
//! authority for it, which `docker/compose.yaml` does not pass on by itself: a file of
//! the step, given to compose after the installation's own, adds the settings and the
//! authority's certificate. In two stages, so that the journey can show that the
//! authority is what lets fvoci in: first the leave to reach a private address alone,
//! then the authority too. The other settings, and the volumes, stay; once the journey
//! is over fvoci is made again without any of it.

use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};

use super::{Authority, Trial, Work};
use crate::steps::{capture, say};

/// Where fvoci finds the authority's certificate.
const CA_IN_THE_CONTAINER: &str = "/opt/fvoci/oidc-ca/ca.pem";

/// fvoci made with the step's settings; made as it was again when this ends or drops.
#[derive(Debug)]
pub(super) struct Wired<'a> {
    trial: &'a Trial,
    done: bool,
}

impl<'a> Wired<'a> {
    /// Makes fvoci anew with the leave to reach a private address, and no authority of
    /// the trial's trusted, and waits for it to be healthy, after looking in the fvoci
    /// that is about to go (which the account's password reached) for a secret.
    ///
    /// # Errors
    ///
    /// Fails if that fvoci shows a secret, or the new one does not become healthy with
    /// the settings, saying what it logged.
    pub(super) fn start(trial: &'a Trial, work: &Work, also: &[&str]) -> Result<Self> {
        shows_no_secret(trial, "fvoci as the trial made it", also)?;
        let wired = Self { trial, done: false };
        wired.apply(work, None)?;
        say("    fvoci may reach a private address, and trusts no authority of the trial's yet");
        Ok(wired)
    }

    /// Makes fvoci anew with the authority trusted for the provider as well, after
    /// looking in the fvoci that is about to go for a secret.
    ///
    /// # Errors
    ///
    /// Fails if that fvoci shows a secret, or the new one does not become healthy with
    /// the settings, saying what it logged.
    pub(super) fn trust(&self, work: &Work, authority: &Authority, also: &[&str]) -> Result<()> {
        self.shows_no_secret("fvoci of part 0, with no authority trusted", also)?;
        self.apply(work, Some(&authority.ca_file()))?;
        say("    fvoci trusts the trial's authority for its provider");
        Ok(())
    }

    /// Fails if fvoci, as it runs now, shows a secret of the trial or one of `also` in
    /// its description or its log: looked at before the container is replaced, as the
    /// log of the next one holds nothing of this one.
    ///
    /// # Errors
    ///
    /// Fails if fvoci cannot be read, or shows a secret (never saying which).
    fn shows_no_secret(&self, whose: &str, also: &[&str]) -> Result<()> {
        shows_no_secret(self.trial, whose, also)
    }

    /// Writes the step's file for compose, with `ca` mounted if there is one, and makes
    /// fvoci anew with it.
    fn apply(&self, work: &Work, ca: Option<&Path>) -> Result<()> {
        let file = work.root.join("compose.oidc.yaml");
        super::super::write_private(&file, &override_file(ca)?)?;
        let file = file.to_string_lossy().into_owned();
        recreate(self.trial, &["--file", &file]).context("fvoci with the step's settings")
    }

    /// Looks in fvoci for a secret, and makes it as the trial made it all the same, and
    /// says whether both went well.
    pub(super) fn finish(mut self, also: &[&str]) -> Result<()> {
        self.done = true;
        let seen = self.shows_no_secret("fvoci of parts 1 to 4, with the authority trusted", also);
        let restored = recreate(self.trial, &[]).context("putting fvoci back as it was");
        super::both(seen, restored)
    }
}

impl Drop for Wired<'_> {
    fn drop(&mut self) {
        if !self.done
            && let Err(error) = recreate(self.trial, &[])
        {
            say(&format!(
                "fvoci may be left with the step's settings: {error:#}"
            ));
        }
    }
}

/// The file given to compose after the installation's: the leave to reach a private
/// address, and, with `ca`, the authority's certificate mounted and named.
fn override_file(ca: Option<&Path>) -> Result<String> {
    use std::fmt::Write as _;

    let mut text = String::from(
        "services:\n  fvoci:\n    environment:\n      FVOCI_OIDC_ALLOW_PRIVATE_ADDRESSES: \"true\"\n",
    );
    if let Some(ca) = ca {
        let source = ca
            .to_str()
            .with_context(|| format!("{} is not text", ca.display()))?;
        // A `$` would be read by compose as the start of a variable of its environment:
        // a path is given it as a literal, which writes `$` as `$$`.
        let source = serde_json::to_string(&source.replace('$', "$$"))?;
        // Writing to a String does not fail.
        let _ = write!(
            text,
            "      FVOCI_OIDC_EXTRA_CA_FILE: {CA_IN_THE_CONTAINER}\n    volumes:\n      - type: bind\n        \
             source: {source}\n        target: {CA_IN_THE_CONTAINER}\n        read_only: true\n"
        );
    }
    Ok(text)
}

/// Fails if the fvoci that runs shows a secret of the trial or one of `also` in its
/// description or its log.
fn shows_no_secret(trial: &Trial, whose: &str, also: &[&str]) -> Result<()> {
    let id = trial.compose(&["ps", "--quiet", "fvoci"])?;
    ensure!(id.succeeded && !id.output.is_empty(), "no running fvoci");
    let inspect = capture("docker", &["inspect", &id.output])?;
    let logs = trial.compose(&["logs", "--no-color", "fvoci"])?;
    ensure!(
        inspect.succeeded && logs.succeeded,
        "fvoci cannot be read: {} {}",
        inspect.error,
        logs.error
    );
    let log = format!("{}\n{}", logs.output, logs.error);
    super::holds_no_secret(
        trial,
        whose,
        also,
        &[("description", &inspect.output), ("log", &log)],
    )
}

/// Makes fvoci anew, with `files` given to compose after the installation's, and waits
/// until it is healthy.
fn recreate(trial: &Trial, files: &[&str]) -> Result<()> {
    let mut arguments = files.to_vec();
    arguments.extend([
        "up",
        "--detach",
        "--no-build",
        "--no-deps",
        "--force-recreate",
        "--wait",
        "--wait-timeout",
        super::super::WAIT_SECONDS,
        "fvoci",
    ]);
    let up = trial.compose(&arguments)?;
    if !up.succeeded {
        let logs = trial.compose(&["logs", "--no-color", "--tail", "30", "fvoci"])?;
        bail!(
            "fvoci did not become healthy: {}\n{}",
            up.error,
            logs.output
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_file_always_allows_a_private_address_and_mounts_the_authority_read_only_if_given() {
        let alone = override_file(None).expect("no authority");
        assert!(
            alone.contains("FVOCI_OIDC_ALLOW_PRIVATE_ADDRESSES: \"true\""),
            "{alone}"
        );
        assert!(
            !alone.contains("FVOCI_OIDC_EXTRA_CA_FILE"),
            "no authority is named: {alone}"
        );
        assert!(!alone.contains("volumes"), "nothing is mounted: {alone}");
        let text = override_file(Some(Path::new("/work dir/pki/ca.pem"))).expect("a path");
        assert!(
            text.contains("FVOCI_OIDC_ALLOW_PRIVATE_ADDRESSES: \"true\""),
            "{text}"
        );
        assert!(
            text.contains("FVOCI_OIDC_EXTRA_CA_FILE: /opt/fvoci/oidc-ca/ca.pem"),
            "{text}"
        );
        assert!(text.contains("source: \"/work dir/pki/ca.pem\""), "{text}");
        assert!(text.contains("read_only: true"), "{text}");
        assert!(!text.contains('\t'), "YAML takes no tab");
        // Compose reads a `$` of the file as a variable: the path names it as a literal.
        let dollars = override_file(Some(Path::new("/work/$USER/pki/ca.pem"))).expect("a path");
        assert!(
            dollars.contains("source: \"/work/$$USER/pki/ca.pem\""),
            "{dollars}"
        );
    }
}
