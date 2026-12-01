//! `backup.sh --offsite` and `offsite.sh` of the round trip. First what they refuse
//! before rclone starts. Then a real copy of the backup the trial made, into the
//! profile `s3`'s `SeaweedFS` standing in for the store elsewhere:
//! - a remote `[offsite-env]` that is no crypt is refused before anything is copied;
//! - the folder goes there without its env, and is not copied twice;
//! - `fetch` brings it back as it was.
//!
//! Every output is searched for the trial's secrets and the store's keys.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;

use super::super::{
    Trial, hex, no_secret_in, no_values_in, random, script_output, secrets_file, write_private,
};
use super::{folder, remove_left};
use crate::steps::say;

/// The profile of the store, as compose is given it.
const S3_PROFILE: [&str; 2] = ["--profile", "s3"];

/// Where the copies go in it: under the one bucket the service makes (its default
/// name), as an operator's `[offsite]` names a bucket of another store.
const OFFSITE: &str = "store:fvoci/offsite";

/// `backup.sh --offsite` refuses a config missing or open to others, and makes nothing;
/// `offsite.sh files` refuses the files of the volume, which each backup has.
///
/// # Errors
///
/// Fails naming what was not refused.
pub(super) fn refuses_without_its_config(trial: &Trial, directory: &Path) -> Result<()> {
    let backups = folder(directory).join("offsite");
    let config = directory.join("offsite.conf");
    let missing = directory.join("no-offsite.conf");
    let backups_text = backups.to_string_lossy().into_owned();
    let refused = |config: &Path, refusal: &str| -> Result<()> {
        let (succeeded, said) = script_output(
            trial.script(
                "backup.sh",
                &[
                    "--dir",
                    &backups_text,
                    "--offsite",
                    "--offsite-config",
                    &config.to_string_lossy(),
                ],
            ),
            "backup.sh",
        )?;
        no_secret_in(trial, "backup.sh", &said)?;
        ensure!(
            !succeeded && said.contains(refusal),
            "backup.sh --offsite did not refuse saying \"{refusal}\": {said}"
        );
        ensure!(
            !backups.exists(),
            "backup.sh --offsite refused, but made {}",
            backups.display()
        );
        Ok(())
    };
    refused(&missing, "cannot be read")?;
    // Its remotes, and no key: rclone never starts.
    write_private(&config, "[source]\ntype = s3\n\n[offsite]\ntype = s3\n")?;
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o640))
        .context("opening the config to the group")?;
    let open = refused(&config, "may be read by others than its owner");
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o600))
        .context("closing the config")?;
    open?;
    let files = script_output(
        trial.script(
            "offsite.sh",
            &["--config", &config.to_string_lossy(), "files"],
        ),
        "offsite.sh",
    );
    let _ = std::fs::remove_file(&config);
    let (succeeded, said) = files?;
    no_secret_in(trial, "offsite.sh", &said)?;
    ensure!(
        !succeeded && said.contains("fvoci keeps its files in its volume"),
        "offsite.sh files did not refuse the files of the volume: {said}"
    );
    say(
        "    backup.sh --offsite refuses a config missing or open to others, making nothing; offsite.sh files, the volume's files",
    );
    Ok(())
}

/// Copies `backup` (a folder `backup.sh` made) into `SeaweedFS` and back.
///
/// # Errors
///
/// Fails at the first step that does not go as it should; `SeaweedFS` is removed all the
/// same.
pub(super) fn round_trips(trial: &Trial, directory: &Path, backup: &Path) -> Result<()> {
    logs_nothing(trial)?;
    let keys = Keys {
        id: hex(&random::<16>()?),
        secret: hex(&random::<32>()?),
    };
    let store = Seaweed::start(trial, directory, &keys)?;
    let copied = copies(trial, directory, backup, &keys);
    let removed = store.remove();
    copied.and(removed)?;
    say(
        "    offsite.sh into SeaweedFS: an [offsite-env] that is no crypt refused, copying nothing; the folder without its env, not twice; fetch as it was",
    );
    Ok(())
}

/// The service's output is what `fetch` downloads: Docker logs none of it.
fn logs_nothing(trial: &Trial) -> Result<()> {
    let output = trial
        .command(&["--profile", "offsite", "config", "--format", "json"])
        .output()
        .context("starting docker compose config")?;
    ensure!(
        output.status.success(),
        "docker compose config with the profile offsite failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let config: Value =
        serde_json::from_slice(&output.stdout).context("docker compose config gave no JSON")?;
    let driver = &config["services"]["offsite"]["logging"]["driver"];
    ensure!(
        driver == "none",
        "the service offsite is logged ({driver}): what fetch downloads would be kept in a file of the host"
    );
    Ok(())
}

/// The identity `SeaweedFS` is given for the trial, found nowhere it must not be.
struct Keys {
    id: String,
    secret: String,
}

impl Keys {
    fn none_in(&self, trial: &Trial, what: &str, text: &str) -> Result<()> {
        no_secret_in(trial, what, text)?;
        no_values_in(&[&self.id, &self.secret], what, text)
    }
}

/// The backup there without its env, refused once copied, and fetched back.
fn copies(trial: &Trial, directory: &Path, backup: &Path, keys: &Keys) -> Result<()> {
    let name = backup
        .file_name()
        .context("the backup's folder has no name")?
        .to_string_lossy()
        .into_owned();
    let config = secrets_file(directory, "offsite-store.conf")?;
    let plain = secrets_file(directory, "offsite-plain-env.conf")?;
    let fetched = folder(directory).join("fetched");
    let checked = (|| {
        let remotes = format!(
            "[store]\ntype = s3\nprovider = Other\nendpoint = http://s3:8333\n\
             region = us-east-1\naccess_key_id = {}\nsecret_access_key = {}\n\n\
             [offsite]\ntype = alias\nremote = {OFFSITE}\n",
            keys.id, keys.secret
        );
        write_private(&config, &remotes)?;
        write_private(
            &plain,
            &format!("{remotes}\n[offsite-env]\ntype = alias\nremote = offsite:env\n"),
        )?;
        let folder_text = backup.to_string_lossy();
        let (succeeded, said) =
            offsite(trial, keys, &plain, &["backup", &folder_text, "--with-env"])?;
        ensure!(
            !succeeded && said.contains("is not of type crypt"),
            "offsite.sh backup --with-env did not refuse an [offsite-env] that is no crypt: {said}"
        );
        // Nothing went there: the copy below would refuse a folder there, whole or half.
        let (succeeded, said) = offsite(trial, keys, &config, &["backup", &folder_text])?;
        ensure!(
            succeeded && said.contains("not its env"),
            "offsite.sh backup did not copy the folder without its env: {said}"
        );
        let (succeeded, said) = offsite(trial, keys, &config, &["backup", &folder_text])?;
        ensure!(
            !succeeded && said.contains("is there already"),
            "offsite.sh backup copied a backup twice: {said}"
        );
        let fetched_text = fetched.to_string_lossy();
        let (succeeded, said) = offsite(
            trial,
            keys,
            &config,
            &["fetch", &name, "--dir", &fetched_text],
        )?;
        ensure!(succeeded, "offsite.sh fetch failed: {said}");
        as_it_was(backup, &fetched.join(&name))
    })();
    let _ = std::fs::remove_file(&config);
    let _ = std::fs::remove_file(&plain);
    let _ = std::fs::remove_dir_all(&fetched);
    checked
}

/// `offsite.sh` with `config` and `arguments`: whether it succeeded, and what it said,
/// in which neither the trial's secrets nor the store's keys may be.
fn offsite(
    trial: &Trial,
    keys: &Keys,
    config: &Path,
    arguments: &[&str],
) -> Result<(bool, String)> {
    let config = config.to_string_lossy();
    let arguments = [&["--config", &*config][..], arguments].concat();
    let (succeeded, said) = script_output(trial.script("offsite.sh", &arguments), "offsite.sh")?;
    keys.none_in(trial, "offsite.sh", &said)?;
    Ok((succeeded, said))
}

/// The fetched folder holds the backup's files but its env, byte for byte, and only its
/// owner reads them.
fn as_it_was(backup: &Path, fetched: &Path) -> Result<()> {
    let mode = |path: &Path| -> Result<u32> {
        Ok(std::fs::metadata(path)
            .with_context(|| format!("reading {}", path.display()))?
            .permissions()
            .mode()
            & 0o777)
    };
    ensure!(
        mode(fetched)? == 0o700,
        "the fetched folder is not the owner's alone"
    );
    let mut compared = 0;
    for entry in std::fs::read_dir(backup).context("listing the backup")? {
        let name = entry.context("listing the backup")?.file_name();
        let there = fetched.join(&name);
        if name == "env" {
            ensure!(
                !there.exists(),
                "fetch brought an env that was never copied"
            );
            continue;
        }
        let original = std::fs::read(backup.join(&name)).context("reading the backup's file")?;
        let returned = std::fs::read(&there)
            .with_context(|| format!("fetch did not bring {}", name.to_string_lossy()))?;
        ensure!(
            original == returned,
            "{} came back other than it was",
            name.to_string_lossy()
        );
        ensure!(
            mode(&there)? == 0o600,
            "the fetched {} is not the owner's alone",
            name.to_string_lossy()
        );
        compared += 1;
    }
    let brought = std::fs::read_dir(fetched)
        .context("listing the fetched folder")?
        .count();
    ensure!(
        compared > 0 && brought == compared,
        "fetch brought {brought} files for the {compared} copied"
    );
    Ok(())
}

/// The profile `s3`'s `SeaweedFS`, started with the trial's keys for it and removed with
/// its volume, and the network of the runs of `offsite.sh`, whatever happens after its
/// start began: left running, it would make `update.sh` refuse, its profile off.
struct Seaweed<'a> {
    trial: &'a Trial,
    removed: bool,
}

impl<'a> Seaweed<'a> {
    fn start(trial: &'a Trial, directory: &Path, keys: &Keys) -> Result<Self> {
        // Made first: a start that fails may have made the container.
        let seaweed = Seaweed {
            trial,
            removed: false,
        };
        // The trial's .env, with the keys of the store's one identity, for its start
        // alone: offsite.sh needs none of them.
        let env = secrets_file(directory, "offsite-s3.env")?;
        let text = std::fs::read_to_string(&trial.env_file).context("reading the trial's .env")?;
        let mut lines: Vec<String> = text
            .lines()
            .filter(|line| {
                !line.starts_with("FVOCI_S3_ACCESS_KEY_ID=")
                    && !line.starts_with("FVOCI_S3_SECRET_ACCESS_KEY=")
            })
            .map(str::to_owned)
            .collect();
        lines.push(format!("FVOCI_S3_ACCESS_KEY_ID={}", keys.id));
        lines.push(format!("FVOCI_S3_SECRET_ACCESS_KEY={}", keys.secret));
        write_private(&env, &lines.join("\n"))?;
        let up = [
            "up",
            "--detach",
            "--no-deps",
            "--wait",
            "--wait-timeout",
            "120",
            "s3",
        ];
        let mut command = trial.command(
            &[
                &["--env-file", &*env.to_string_lossy()][..],
                &S3_PROFILE,
                &up,
            ]
            .concat(),
        );
        let output = command.output().context("starting docker compose up");
        let _ = std::fs::remove_file(&env);
        let output = output?;
        let said = String::from_utf8_lossy(&output.stderr);
        keys.none_in(trial, "docker compose up s3", &said)?;
        ensure!(
            output.status.success(),
            "SeaweedFS did not start: {}",
            said.trim()
        );
        Ok(seaweed)
    }

    /// Removes the container with its volume, and fails if one of `SeaweedFS` is left.
    fn remove(mut self) -> Result<()> {
        self.removed = true;
        remove_seaweed(self.trial)
    }
}

impl Drop for Seaweed<'_> {
    fn drop(&mut self) {
        if !self.removed {
            // One that stays is found by the take-down's look for leftovers.
            let _ = remove_seaweed(self.trial);
        }
    }
}

fn remove_seaweed(trial: &Trial) -> Result<()> {
    let rm = ["rm", "--stop", "--force", "--volumes", "s3"];
    let removed = trial.compose(&[&S3_PROFILE[..], &rm].concat())?;
    ensure!(
        removed.succeeded,
        "SeaweedFS was not removed: {}",
        removed.error
    );
    // Its named volume is not the container's: `rm` leaves it. Nor is the network
    // offsite, which the runs of offsite.sh made.
    remove_left("volume", &format!("{}_s3-data", trial.project))?;
    remove_left("network", &format!("{}_offsite", trial.project))?;
    let ps = ["ps", "--all", "--quiet", "s3"];
    let left = trial.compose(&[&S3_PROFILE[..], &ps].concat())?;
    ensure!(
        left.succeeded && left.output.is_empty(),
        "SeaweedFS's container is left: {} {}",
        left.output,
        left.error
    );
    Ok(())
}
