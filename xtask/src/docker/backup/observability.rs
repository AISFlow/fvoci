//! The profile `observability` of `docker/compose.yaml`, started beside the running
//! trial: its Prometheus reads fvoci's metrics over `backend` with the token from its
//! secret's file, loads the alerts of `docker/prometheus/alerts.yml`, publishes its page
//! on the loopback alone, says no secret, and is removed again. Without the profiles,
//! compose has nothing of it, nor of the service `offsite`.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;

use super::super::{Trial, no_secret_in};
use super::remove_left;
use crate::steps::{capture, say};

/// The profile, as compose is given it.
const PROFILE: [&str; 2] = ["--profile", "observability"];

/// Its one service.
const SERVICE: &str = "prometheus";

/// The networks it must be on, and no other: `backend` for the scrape, its own for the
/// port, which an internal network does not publish.
const NETWORKS: [&str; 2] = ["backend", "observability"];

/// The alerts of `docker/prometheus/alerts.yml`, each of which must be loaded.
const ALERTS: [&str; 8] = [
    "FvociMetricsUnread",
    "FvociNotReady",
    "FvociMailPathDown",
    "FvociDatabaseCallsFailing",
    "FvociCollabWorkerStartFailing",
    "FvociCollabWorkersDying",
    "FvociMailGivenUp",
    "FvociJobFailing",
];

/// How long the first scrape may take: Prometheus's start, then one interval (15 s).
const SCRAPED_WITHIN: Duration = Duration::from_secs(90);

/// Starts the profile's Prometheus, checks it, and removes it.
///
/// # Errors
///
/// Fails naming what the profile does that it should not, or does not do.
pub(super) fn scrapes(trial: &Trial) -> Result<()> {
    without_the_profiles(trial)?;
    let port = super::super::free_port()?;
    let prometheus = Prometheus::start(trial, port)?;
    let checked = check(trial, port);
    let removed = prometheus.remove();
    let ready = checked.and_then(|ready| removed.map(|()| ready))?;
    say(&format!(
        "    the profile observability: Prometheus on 127.0.0.1 alone scrapes fvoci (fvoci_ready {ready}) with the token's file, and loads the {} alerts",
        ALERTS.len()
    ));
    Ok(())
}

/// Without a profile, compose has neither service, nor their networks, nor
/// Prometheus's volume.
fn without_the_profiles(trial: &Trial) -> Result<()> {
    let config = config(trial, &[])?;
    let kept = [
        ("services", SERVICE),
        ("services", "offsite"),
        ("networks", "observability"),
        ("networks", "offsite"),
        ("volumes", "prometheus-data"),
    ];
    for (kind, name) in kept {
        ensure!(
            config[kind].get(name).is_none(),
            "without its profile, compose still has the {kind} {name}"
        );
    }
    let services = config["services"]
        .as_object()
        .map_or(0, serde_json::Map::len);
    ensure!(services > 0, "compose's reading lists no service: {config}");
    Ok(())
}

/// Its settings, its container, what it scraped and the rules it loaded. Returns the
/// value of `fvoci_ready` it scraped.
fn check(trial: &Trial, port: u16) -> Result<String> {
    let config = config(trial, &PROFILE)?;
    let service = &config["services"][SERVICE];
    let image = service["image"].as_str().unwrap_or_default();
    ensure!(
        image.starts_with("prom/prometheus:v") && image.contains("@sha256:"),
        "Prometheus's image is not one version pinned by its digest: {image:?}"
    );
    let networks: Vec<&String> = service["networks"]
        .as_object()
        .map_or_default(|networks| networks.keys().collect());
    ensure!(
        networks == NETWORKS,
        "Prometheus is on {networks:?}, not on {NETWORKS:?}"
    );

    let published = trial
        .command(&[&PROFILE[..], &["ps", "--format", "json", SERVICE]].concat())
        .output()
        .context("starting docker compose ps")?;
    let published = String::from_utf8_lossy(&published.stdout);
    let container: Value = serde_json::from_str(published.trim())
        .with_context(|| format!("docker compose ps gave no JSON: {published}"))?;
    let addresses: Vec<(&str, u64)> = container["Publishers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|publisher| publisher["PublishedPort"].as_u64().unwrap_or(0) != 0)
        .map(|publisher| {
            (
                publisher["URL"].as_str().unwrap_or("?"),
                publisher["PublishedPort"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    ensure!(
        addresses == [("127.0.0.1", u64::from(port))],
        "Prometheus is published on {addresses:?}, not on 127.0.0.1:{port} alone"
    );

    let up = scraped(port)?;
    ensure!(up == "1", "Prometheus scraped fvoci, but up is {up}");
    let ready = value_of(&query(port, "fvoci_ready")?)
        .context("Prometheus has no fvoci_ready of fvoci's")?;

    evaluated(port)?;

    let id = trial.compose(&[&PROFILE[..], &["ps", "--quiet", SERVICE]].concat())?;
    let inspect = capture("docker", &["inspect", &id.output])?;
    ensure!(
        inspect.succeeded,
        "Prometheus's container cannot be inspected"
    );
    no_secret_in(trial, "Prometheus's container", &inspect.output)?;
    let logs = trial.compose(&[&PROFILE[..], &["logs", "--no-color", SERVICE]].concat())?;
    no_secret_in(
        trial,
        "Prometheus's logs",
        &format!("{}\n{}", logs.output, logs.error),
    )?;
    Ok(ready)
}

/// The value of `up` of the job fvoci, once Prometheus has scraped it; within
/// [`SCRAPED_WITHIN`].
fn scraped(port: u16) -> Result<String> {
    let started = Instant::now();
    loop {
        if let Some(up) = value_of(&query(port, "up%7Bjob%3D%22fvoci%22%7D")?) {
            return Ok(up);
        }
        if started.elapsed() > SCRAPED_WITHIN {
            let targets = get(port, "/api/v1/targets")?;
            anyhow::bail!(
                "Prometheus did not scrape fvoci within {SCRAPED_WITHIN:?}: {}",
                targets["data"]["activeTargets"]
            );
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Waits, within [`SCRAPED_WITHIN`], until each alert is loaded and has been evaluated
/// without an error: a rule's health is `unknown` until its group first runs, one
/// interval (15 s) after Prometheus starts.
fn evaluated(port: u16) -> Result<()> {
    let started = Instant::now();
    loop {
        let rules = get(port, "/api/v1/rules")?;
        let loaded: Vec<(String, String)> = rules["data"]["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|group| group["rules"].as_array().into_iter().flatten())
            .map(|rule| {
                (
                    rule["name"].as_str().unwrap_or("?").to_owned(),
                    rule["health"].as_str().unwrap_or("?").to_owned(),
                )
            })
            .collect();
        let health = |alert: &str| {
            loaded
                .iter()
                .find(|(name, _)| name == alert)
                .map(|(_, health)| health.as_str())
        };
        ensure!(
            ALERTS.iter().all(|alert| health(alert) != Some("err")),
            "an alert fails to evaluate: {rules}"
        );
        if ALERTS.iter().all(|alert| health(alert) == Some("ok")) {
            return Ok(());
        }
        ensure!(
            started.elapsed() <= SCRAPED_WITHIN,
            "the alerts were not all loaded and evaluated within {SCRAPED_WITHIN:?}: {loaded:?}"
        );
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// What Prometheus answers to the query `encoded` (already in a URL's form).
fn query(port: u16, encoded: &str) -> Result<Value> {
    get(port, &format!("/api/v1/query?query={encoded}"))
}

/// The value of the first series of a query's answer, if it has one.
fn value_of(answer: &Value) -> Option<String> {
    answer["data"]["result"][0]["value"][1]
        .as_str()
        .map(str::to_owned)
}

/// A page of Prometheus's API, from the host, as JSON: one whose `status` is `success`
/// (see [`successful`]).
fn get(port: u16, path: &str) -> Result<Value> {
    let url = format!("http://127.0.0.1:{port}{path}");
    let answer = super::super::curl(&["-s", "--max-time", "5", &url])?;
    ensure!(answer.succeeded, "curl {url} failed: {}", answer.error);
    successful(&url, &answer.output)
}

/// What `url` of Prometheus's API answered, as JSON, if it is a success. An answer of an
/// error (`"status": "error"`, a query Prometheus could not run) fails with the answer
/// whole, which says why, and so does one that is no JSON.
fn successful(url: &str, output: &str) -> Result<Value> {
    let value: Value = serde_json::from_str(output)
        .with_context(|| format!("{url} answered no JSON: {output}"))?;
    ensure!(
        value["status"] == "success",
        "{url} answered no success: {output}"
    );
    Ok(value)
}

/// What `docker compose config` makes of the trial's file with `profiles`.
fn config(trial: &Trial, profiles: &[&str]) -> Result<Value> {
    let arguments = [profiles, &["config", "--format", "json"]].concat();
    let output = trial
        .command(&arguments)
        .output()
        .context("starting docker compose config")?;
    ensure!(
        output.status.success(),
        "docker compose {} failed: {}",
        arguments.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    serde_json::from_slice(&output.stdout).context("docker compose config gave no JSON")
}

/// The profile's Prometheus, started for the check on a port of its own and removed
/// whatever happens after its start began: the take-down looks for leftovers.
struct Prometheus<'a> {
    trial: &'a Trial,
    removed: bool,
}

impl<'a> Prometheus<'a> {
    fn start(trial: &'a Trial, port: u16) -> Result<Self> {
        // Made first: a start that fails may have made the container.
        let prometheus = Prometheus {
            trial,
            removed: false,
        };
        let up = [
            "up",
            "--detach",
            "--no-deps",
            "--wait",
            "--wait-timeout",
            "120",
            SERVICE,
        ];
        let output = trial
            .command(&[&PROFILE[..], &up].concat())
            .env("FVOCI_PROMETHEUS_PORT", port.to_string())
            .output()
            .context("starting docker compose up")?;
        ensure!(
            output.status.success(),
            "Prometheus did not start: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(prometheus)
    }

    /// Removes the container with its volume, and fails if one of Prometheus is left.
    fn remove(mut self) -> Result<()> {
        self.removed = true;
        remove_prometheus(self.trial)
    }
}

impl Drop for Prometheus<'_> {
    fn drop(&mut self) {
        if !self.removed {
            // One that stays is found by the take-down's look for leftovers.
            let _ = remove_prometheus(self.trial);
        }
    }
}

fn remove_prometheus(trial: &Trial) -> Result<()> {
    let rm = ["rm", "--stop", "--force", "--volumes", SERVICE];
    let removed = trial.compose(&[&PROFILE[..], &rm].concat())?;
    ensure!(
        removed.succeeded,
        "Prometheus was not removed: {}",
        removed.error
    );
    // Its named volume and its own network are not the container's: `rm` leaves them.
    remove_left("volume", &format!("{}_prometheus-data", trial.project))?;
    remove_left("network", &format!("{}_observability", trial.project))?;
    let ps = ["ps", "--all", "--quiet", SERVICE];
    let left = trial.compose(&[&PROFILE[..], &ps].concat())?;
    ensure!(
        left.succeeded && left.output.is_empty(),
        "Prometheus's container is left: {} {}",
        left.output,
        left.error
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::successful;

    const URL: &str = "http://127.0.0.1:9090/api/v1/query";

    /// Only an answer of success is one: an error that Prometheus answers in JSON fails,
    /// saying why, and so does an answer that is no JSON.
    #[test]
    fn only_an_answer_of_success_is_one() {
        let error = successful(
            URL,
            r#"{"status":"error","errorType":"bad_data","error":"parse error"}"#,
        )
        .expect_err("an error is no success");
        assert!(format!("{error:#}").contains("parse error"), "{error:#}");

        let value = successful(URL, r#"{"status":"success","data":{}}"#).expect("a success");
        assert_eq!(value["status"], "success");

        let error = successful(URL, "Service Unavailable").expect_err("no JSON");
        assert!(format!("{error:#}").contains("no JSON"), "{error:#}");
    }
}
