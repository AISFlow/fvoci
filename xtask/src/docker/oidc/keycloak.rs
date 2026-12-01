//! Keycloak 26 as the trial's provider: a container of the pinned image, started by
//! `docker run` (it is no service of `docker/compose.yaml`) on fvoci's network `edge`,
//! under the name [`HOST`], with TLS alone and its port published on the loopback of the
//! host, for the journey's browsers, and nowhere else.
//!
//! The port is the same inside and out, so that one issuer names the provider to fvoci
//! and to the browsers. Two realms are imported at its start, each with a confidential
//! client that takes only the exact address fvoci sends people back to, requires PKCE
//! with S256, and a person whose email address is verified.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};

use super::browser::Route;
use super::{Authority, EMAIL, Realm, Trial, Work};
use crate::steps::{capture, interrupted, say};

/// Keycloak 26.2's image, by the digest of its index: `linux/amd64` and `linux/arm64`
/// both, as `docker buildx imagetools inspect` lists them. A tag moves; this does not.
pub(super) const IMAGE: &str = "quay.io/keycloak/keycloak:26.2@sha256:4883630ef9db14031cde3e60700c9a9a8eaf1b5c24db1589d6a2d43de38ba2a9";

/// The name of the provider, in its certificate, in the issuers, and on fvoci's network.
pub(super) const HOST: &str = "keycloak.fvoci.test";

/// The label of the provider's container, valued with the trial's project.
const LABEL: &str = "fvoci-smoke-keycloak";

/// How long Keycloak may take to import its realms and answer.
const READY_WITHIN: Duration = Duration::from_secs(240);

/// Keycloak, started for the trial and removed when this is dropped.
#[derive(Debug)]
pub(super) struct Keycloak<'a> {
    trial: &'a Trial,
    name: String,
    route: Route,
    done: bool,
}

impl<'a> Keycloak<'a> {
    /// Starts Keycloak with the realms of `trial`'s credentials imported, whose clients
    /// take `redirect_uri` alone, and waits until each realm answers over TLS.
    ///
    /// # Errors
    ///
    /// Fails if the container does not start or a realm does not answer in time.
    pub(super) fn start(
        trial: &'a Trial,
        work: &Work,
        authority: &Authority,
        route: &Route,
        redirect_uri: &str,
    ) -> Result<Self> {
        for realm in &trial.oidc.realms {
            let path = work.import().join(format!("{}.json", realm.name));
            work.write_for_keycloak(&path, &realm_json(realm, redirect_uri).to_string())?;
        }
        let keycloak = Self {
            trial,
            name: container_name(trial),
            route: route.clone(),
            done: false,
        };
        let port = route.port();
        let published = format!("127.0.0.1:{port}:{port}");
        let certificates = format!(
            "type=bind,source={},target=/opt/keycloak/conf/tls,readonly",
            authority.folder().display()
        );
        let imports = format!(
            "type=bind,source={},target=/opt/keycloak/data/import,readonly",
            work.import().display()
        );
        let label = format!("{LABEL}={}", trial.project);
        let network = format!("{}_edge", trial.project);
        let user = work.keycloak_user();
        let https_port = format!("--https-port={port}");
        let hostname = format!("--hostname={}", route.origin());
        say(&format!("    starting {IMAGE}"));
        let started = capture(
            "docker",
            &[
                "run",
                "--detach",
                "--name",
                &keycloak.name,
                "--label",
                &label,
                "--user",
                &user,
                "--cap-drop",
                "ALL",
                "--security-opt",
                "no-new-privileges:true",
                "--network",
                &network,
                "--network-alias",
                HOST,
                "--publish",
                &published,
                "--mount",
                &certificates,
                "--mount",
                &imports,
                IMAGE,
                "start-dev",
                "--import-realm",
                "--http-enabled=false",
                &https_port,
                "--https-certificate-file=/opt/keycloak/conf/tls/server.pem",
                "--https-certificate-key-file=/opt/keycloak/conf/tls/server.key",
                &hostname,
            ],
        )?;
        ensure!(
            started.succeeded,
            "keycloak did not start: {}",
            started.error
        );
        keycloak.wait_ready(work)?;
        Ok(keycloak)
    }

    /// The issuer of `realm`, as its discovery document names it.
    pub(super) fn issuer(&self, realm: &Realm) -> String {
        format!("{}/realms/{}", self.route.origin(), realm.name)
    }

    /// The provider's address, as issuers begin.
    pub(super) fn origin(&self) -> String {
        self.route.origin()
    }

    /// Waits until the discovery document of each realm is served over TLS and names
    /// the issuer that was configured; fails fast, with the log, when Keycloak stops.
    fn wait_ready(&self, work: &Work) -> Result<()> {
        let since = Instant::now();
        let probe = super::browser::Browser::new(work, "probe", &self.trial.base, &self.route)?;
        for realm in &self.trial.oidc.realms {
            let issuer = self.issuer(realm);
            let url = format!("{issuer}/.well-known/openid-configuration");
            loop {
                // What the try came to, for the message of a wait that ends badly.
                let last = match probe.get(&url) {
                    Ok(reply) if reply.status == 200 => {
                        ensure!(
                            reply.json()?["issuer"] == issuer.as_str(),
                            "keycloak names an issuer other than {issuer}"
                        );
                        break;
                    }
                    Ok(reply) => format!("status {}", reply.status),
                    Err(error) => format!("{error:#}"),
                };
                let running = capture(
                    "docker",
                    &["inspect", "--format", "{{.State.Running}}", &self.name],
                )?;
                if running.output != "true" {
                    bail!("keycloak stopped (last try: {last}):\n{}", self.log_tail());
                }
                if interrupted() {
                    bail!("interrupted while keycloak was starting (last try: {last})");
                }
                if since.elapsed() > READY_WITHIN {
                    bail!(
                        "keycloak did not answer within {READY_WITHIN:?} (last try: {last}):\n{}",
                        self.log_tail()
                    );
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        say(&format!(
            "    keycloak answers over TLS in both realms after {:.1}s",
            since.elapsed().as_secs_f64()
        ));
        Ok(())
    }

    /// The last lines of Keycloak's log.
    fn log_tail(&self) -> String {
        capture("docker", &["logs", "--tail", "30", &self.name])
            .map_or_default(|logs| format!("{}\n{}", logs.output, logs.error))
    }

    /// Checks what the installation's own checks look at, of this container: its ports
    /// are published on the loopback alone, no process of it is root's, and Docker has
    /// it with every capability dropped and without the means to gain privileges.
    ///
    /// # Errors
    ///
    /// Fails for a port on another address, a process of user ID 0, or a container that
    /// keeps a capability or may gain privileges.
    pub(super) fn contained(&self) -> Result<()> {
        let ports = capture(
            "docker",
            &[
                "inspect",
                "--format",
                "{{json .HostConfig.PortBindings}}",
                &self.name,
            ],
        )?;
        ensure!(
            ports.succeeded,
            "keycloak cannot be inspected: {}",
            ports.error
        );
        let bindings: Value = serde_json::from_str(&ports.output)?;
        let published: Vec<&Value> = bindings
            .as_object()
            .into_iter()
            .flat_map(|ports| ports.values())
            .flat_map(|hosts| hosts.as_array().into_iter().flatten())
            .collect();
        ensure!(!published.is_empty(), "keycloak's port is not published");
        ensure!(
            published.iter().all(|host| host["HostIp"] == "127.0.0.1"),
            "keycloak publishes a port beyond the loopback: {published:?}"
        );
        let top = capture("docker", &["top", &self.name, "-o", "pid,uid,comm"])?;
        ensure!(top.succeeded, "docker top keycloak failed: {}", top.error);
        let root: Vec<&str> = top
            .output
            .lines()
            .skip(1)
            .filter(|row| row.split_whitespace().nth(1) == Some("0"))
            .collect();
        ensure!(root.is_empty(), "keycloak runs as root: {root:?}");
        let hardened = capture(
            "docker",
            &[
                "inspect",
                "--format",
                "{{json .HostConfig.CapDrop}} {{json .HostConfig.SecurityOpt}}",
                &self.name,
            ],
        )?;
        ensure!(
            hardened.succeeded,
            "keycloak cannot be inspected: {}",
            hardened.error
        );
        hardened_as_asked(&hardened.output)?;
        say(&format!(
            "    keycloak: published on 127.0.0.1 only ({} port), no process as root, \
             every capability dropped, no new privileges",
            published.len()
        ));
        Ok(())
    }

    /// Fails if Keycloak's description or its log shows a secret of the trial, or one of
    /// `also`: looked at before the container is removed, as nothing is of it after.
    ///
    /// # Errors
    ///
    /// Fails if the container cannot be read, or shows a secret (never saying which).
    pub(super) fn shows_no_secret(&self, also: &[&str]) -> Result<()> {
        let inspect = capture("docker", &["inspect", &self.name])?;
        let logs = capture("docker", &["logs", &self.name])?;
        ensure!(
            inspect.succeeded && logs.succeeded,
            "keycloak cannot be read: {} {}",
            inspect.error,
            logs.error
        );
        let log = format!("{}\n{}", logs.output, logs.error);
        super::holds_no_secret(
            self.trial,
            "keycloak",
            also,
            &[("description", &inspect.output), ("log", &log)],
        )
    }

    /// Removes the container and says whether any is left.
    pub(super) fn finish(mut self) -> Result<()> {
        self.done = true;
        remove(self.trial)
    }
}

impl Drop for Keycloak<'_> {
    fn drop(&mut self) {
        if !self.done {
            // What stays is found by the take-down's look for leftovers.
            let _ = remove(self.trial);
        }
    }
}

/// Reads what `docker inspect` printed for `CapDrop` and `SecurityOpt` (two JSON values):
/// `ALL` is dropped and `no-new-privileges` is on.
fn hardened_as_asked(output: &str) -> Result<()> {
    let mut values = serde_json::Deserializer::from_str(output).into_iter::<Value>();
    let dropped = values
        .next()
        .with_context(|| format!("no capabilities in {output:?}"))??;
    let options = values
        .next()
        .with_context(|| format!("no security options in {output:?}"))??;
    let names = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|name| name.as_str().map(str::to_owned))
            .collect()
    };
    ensure!(
        names(&dropped).iter().any(|name| name == "ALL"),
        "keycloak keeps capabilities: {dropped}"
    );
    ensure!(
        names(&options)
            .iter()
            .any(|option| option == "no-new-privileges" || option == "no-new-privileges:true"),
        "keycloak may gain privileges: {options}"
    );
    Ok(())
}

fn container_name(trial: &Trial) -> String {
    format!("{}-keycloak", trial.project)
}

/// Removes the trial's Keycloak, if there is one: before fvoci's network goes.
///
/// # Errors
///
/// Fails if a container of the trial's Keycloak is left.
pub(crate) fn remove(trial: &Trial) -> Result<()> {
    let _ = capture(
        "docker",
        &["rm", "--force", "--volumes", &container_name(trial)],
    );
    let label = format!("label={LABEL}={}", trial.project);
    let left = capture(
        "docker",
        &["container", "ls", "--all", "--quiet", "--filter", &label],
    )?;
    ensure!(
        left.succeeded && left.output.is_empty(),
        "keycloak's container is left: {} {}",
        left.output,
        left.error
    );
    Ok(())
}

/// The realm as Keycloak imports it: one confidential client, PKCE with S256 required,
/// the one address people are sent back to, and one person, whose email address is the
/// account's and verified, with everything its profile asks for given, so that no page
/// but the sign-in's stands between the browser and its code.
fn realm_json(realm: &Realm, redirect_uri: &str) -> Value {
    json!({
        "realm": realm.name,
        "enabled": true,
        "sslRequired": "all",
        "registrationAllowed": false,
        "loginWithEmailAllowed": true,
        "duplicateEmailsAllowed": false,
        "clients": [{
            "clientId": realm.client_id,
            "enabled": true,
            "protocol": "openid-connect",
            "publicClient": false,
            "clientAuthenticatorType": "client-secret",
            "secret": realm.client_secret,
            "standardFlowEnabled": true,
            "implicitFlowEnabled": false,
            "directAccessGrantsEnabled": false,
            "serviceAccountsEnabled": false,
            "redirectUris": [redirect_uri],
            "webOrigins": [],
            "attributes": {"pkce.code.challenge.method": "S256"},
        }],
        "users": [{
            "username": realm.username,
            "email": EMAIL,
            "emailVerified": true,
            "enabled": true,
            "firstName": "Trial",
            "lastName": "Person",
            "credentials": [{
                "type": "password",
                "value": realm.password,
                "temporary": false,
            }],
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::super::Credentials;
    use super::*;

    #[test]
    fn the_image_is_pinned_by_the_digest_of_an_index_and_is_keycloak_26() {
        let (name, digest) = IMAGE.split_once('@').expect("a digest");
        assert!(name.starts_with("quay.io/keycloak/keycloak:26."), "{name}");
        let hex = digest.strip_prefix("sha256:").expect("a SHA-256");
        assert_eq!(hex.len(), 64);
        assert!(hex.bytes().all(|byte| byte.is_ascii_hexdigit()), "{hex}");
    }

    #[test]
    fn dropped_capabilities_and_no_new_privileges_are_read_back_from_docker() {
        assert!(hardened_as_asked(r#"["ALL"] ["no-new-privileges:true"]"#).is_ok());
        assert!(hardened_as_asked(r#"["ALL"] ["label=x","no-new-privileges"]"#).is_ok());
        for (output, why) in [
            (
                r#"null ["no-new-privileges:true"]"#,
                "no capability dropped",
            ),
            (
                r#"["NET_RAW"] ["no-new-privileges:true"]"#,
                "not all dropped",
            ),
            (r#"["ALL"] null"#, "no security option"),
            (r#"["ALL"] ["seccomp=unconfined"]"#, "no no-new-privileges"),
            (r#"["ALL"]"#, "one value only"),
            ("", "nothing"),
        ] {
            assert!(hardened_as_asked(output).is_err(), "{why}");
        }
    }

    #[test]
    fn a_realm_takes_one_address_requires_pkce_and_vouches_for_the_email() {
        let credentials = Credentials::for_tests();
        let realm = realm_json(credentials.first(), "http://localhost:1/cb/org");
        let client = &realm["clients"][0];
        assert_eq!(client["redirectUris"], json!(["http://localhost:1/cb/org"]));
        assert_eq!(client["attributes"]["pkce.code.challenge.method"], "S256");
        assert_eq!(client["publicClient"], false, "a confidential client");
        assert_eq!(client["directAccessGrantsEnabled"], false);
        assert_eq!(realm["sslRequired"], "all");
        let person = &realm["users"][0];
        assert_eq!(person["emailVerified"], true);
        assert_eq!(person["email"], EMAIL);
        assert_eq!(person["credentials"][0]["temporary"], false);
    }
}
