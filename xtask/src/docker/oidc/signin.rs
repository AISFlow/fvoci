//! One sign-in, in the three places it goes through: fvoci says where to go
//! (`startOidcLogin`, or `startOidcTrial` for pending settings), the provider's page asks
//! for the person's name and password, and the browser comes back to fvoci with the
//! code. Each address is read as it is sent, none is followed for the browser.

use std::collections::HashSet;

use anyhow::{Context as _, Result, bail, ensure};

use super::Realm;
use super::browser::{Browser, Reply, form_action, parameter, query_of};

/// The name fvoci gives a return it does not take for the one of a sign-in it started:
/// a `state` that is used, unknown or another browser's, an issuer that is not the
/// provider's, or none where the provider's discovery promises one.
pub(super) const STATE_INVALID: &str = "oidc-state-invalid";

/// The name of the cookie that fvoci sets when it starts a sign-in and clears when the
/// browser comes back (`crates/server/src/api/oidc.rs`): `__Host-` over HTTPS.
pub(super) fn flow_cookie(base: &str) -> &'static str {
    if base.starts_with("https://") {
        "__Host-fvoci_oidc"
    } else {
        "fvoci_oidc"
    }
}

/// How many pages of the provider a browser is sent through before the code: the sign-in
/// form, and a redirect or two.
const MOST_HOPS: usize = 6;

/// A sign-in that fvoci started: the address it sent the browser to.
#[derive(Debug)]
pub(super) struct Started {
    pub(super) authorization_url: String,
}

impl Started {
    /// Reads the answer of a start.
    pub(super) fn of(reply: &Reply) -> Result<Self> {
        let authorization_url = reply.json()?["authorizationUrl"]
            .as_str()
            .map(str::to_owned)
            .with_context(|| format!("no authorizationUrl in {}", reply.excerpt()))?;
        Ok(Self { authorization_url })
    }

    /// What of the authorization request is the provider's to enforce or fvoci's to
    /// send: the code flow with PKCE (S256) at the authorization endpoint of `issuer`, a
    /// `state` and a `nonce` long enough to be a secret, the client, and the address to
    /// come back to.
    ///
    /// # Errors
    ///
    /// Fails naming what is wrong with the address.
    pub(super) fn check(&self, issuer: &str, client_id: &str, redirect_uri: &str) -> Result<()> {
        let url = &self.authorization_url;
        let endpoint = format!("{issuer}/protocol/openid-connect/auth?");
        ensure!(
            url.starts_with(&endpoint),
            "the browser is sent to {} and not to {endpoint}",
            url.split('?').next().unwrap_or_default()
        );
        let wanted = |name: &str, value: &str| {
            ensure!(
                parameter(url, name).as_deref() == Some(value),
                "the authorization request has no {name}={value}"
            );
            Ok::<(), anyhow::Error>(())
        };
        wanted("response_type", "code")?;
        wanted("client_id", client_id)?;
        wanted("redirect_uri", redirect_uri)?;
        wanted("code_challenge_method", "S256")?;
        let longer = |name: &str, least: usize| {
            let value = parameter(url, name).unwrap_or_default();
            ensure!(
                value.len() >= least,
                "the authorization request's {name} is {} characters, fewer than {least}",
                value.len()
            );
            Ok::<(), anyhow::Error>(())
        };
        // 43 characters: the unpadded base64 of a SHA-256.
        longer("code_challenge", 43)?;
        longer("state", 16)?;
        longer("nonce", 16)?;
        ensure!(
            parameter(url, "scope")
                .is_some_and(|scope| scope.split(' ').any(|word| word == "openid")),
            "the authorization request does not ask for openid"
        );
        Ok(())
    }

    /// The `state` of the request.
    pub(super) fn state(&self) -> String {
        parameter(&self.authorization_url, "state").unwrap_or_default()
    }

    /// The `nonce` of the request.
    fn nonce(&self) -> String {
        parameter(&self.authorization_url, "nonce").unwrap_or_default()
    }
}

/// The `state` and `nonce` of the sign-ins so far: each is its own, and none is another's.
#[derive(Debug, Default)]
pub(super) struct Distinct {
    seen: HashSet<String>,
}

impl Distinct {
    /// Takes note of the `state` and the `nonce` of `started`.
    ///
    /// # Errors
    ///
    /// Fails if they are one value, or either was in the request of an earlier sign-in.
    pub(super) fn note(&mut self, started: &Started) -> Result<()> {
        let (state, nonce) = (started.state(), started.nonce());
        ensure!(
            !state.is_empty() && state != nonce,
            "a sign-in's state and nonce are the same, or the state is empty"
        );
        for value in [state, nonce] {
            ensure!(
                self.seen.insert(value),
                "the state or the nonce of an earlier sign-in is sent again"
            );
        }
        Ok(())
    }
}

/// Goes through the provider's pages as the person of `realm` and returns the address
/// the provider sends the browser back to, with the code in it.
///
/// A browser that already has a session of the provider is sent back without a form.
///
/// # Errors
///
/// Fails if the provider refuses the person, or sends the browser nowhere useful.
pub(super) fn at_provider(
    browser: &Browser,
    authorization_url: &str,
    realm: &Realm,
) -> Result<String> {
    let mut reply = browser.get(authorization_url)?;
    let mut sent_the_form = false;
    for _ in 0..MOST_HOPS {
        match reply.status {
            200 if !sent_the_form => {
                let action = form_action(&reply.body).with_context(|| {
                    format!(
                        "no sign-in form on the provider's page: {}",
                        reply.excerpt()
                    )
                })?;
                reply = browser.post_form(
                    &action,
                    &[
                        ("username", realm.username),
                        ("password", &realm.password),
                        ("credentialId", ""),
                    ],
                )?;
                sent_the_form = true;
            }
            200 => bail!("the provider showed its form again: {}", reply.excerpt()),
            302 | 303 => {
                let location = reply
                    .location
                    .take()
                    .context("a redirect of the provider with no Location")?;
                if location.starts_with(browser.base()) {
                    return Ok(location);
                }
                reply = browser.get(&location)?;
            }
            status => bail!("the provider answered {status}: {}", reply.excerpt()),
        }
    }
    bail!("the provider did not send the browser back in {MOST_HOPS} pages")
}

/// What the provider put in the address it sent the browser back to: the issuer of RFC 9207
/// and the `state` of the request, which must be fvoci's own, and a code.
///
/// # Errors
///
/// Fails if the issuer, the state or the code is not as it must be.
pub(super) fn check_coming_back(
    callback: &str,
    started: &Started,
    issuer: &str,
    redirect_uri: &str,
) -> Result<()> {
    ensure!(
        callback.starts_with(redirect_uri),
        "the provider sends the browser to {} and not to {redirect_uri}",
        callback.split('?').next().unwrap_or_default()
    );
    ensure!(
        parameter(callback, "iss").as_deref() == Some(issuer),
        "the provider's answer does not carry its issuer {issuer} (RFC 9207): {:?}",
        query_of(callback)
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
    );
    ensure!(
        parameter(callback, "state").as_deref() == Some(started.state().as_str()),
        "the provider's answer does not carry the state of the request"
    );
    ensure!(
        parameter(callback, "code").is_some_and(|code| !code.is_empty()),
        "the provider's answer carries no code"
    );
    Ok(())
}

/// Where fvoci sent a browser that came back, and whether it began a session.
#[derive(Debug)]
pub(super) struct Landing {
    pub(super) location: String,
}

impl Landing {
    /// Reads fvoci's answer to the browser's return: a redirect (303).
    pub(super) fn of(reply: &Reply) -> Result<Self> {
        ensure!(
            reply.status == 303,
            "the return answered {} and not 303: {}",
            reply.status,
            reply.excerpt()
        );
        let location = reply
            .location
            .clone()
            .context("the return was sent nowhere")?;
        Ok(Self { location })
    }

    /// The name of what went wrong, if the browser was sent to the login page with one.
    pub(super) fn error(&self) -> Option<String> {
        parameter(&self.location, "oidc_error")
            .or_else(|| parameter(&self.location, "oidc_pending_error"))
    }

    /// Fails if the sign-in went wrong, naming how, or was held: sent to the login page
    /// to ask whether the person means to bring an account along, with no session made.
    pub(super) fn succeeded(self) -> Result<Self> {
        if let Some(error) = self.error() {
            bail!("the sign-in ended in {error}");
        }
        ensure!(
            parameter(&self.location, "oidc_held").is_none(),
            "the sign-in was held for the person to decide (oidc_held), and made no session: {}",
            self.location.split('?').next().unwrap_or_default()
        );
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::super::browser::{form_encoded, with_parameter, without_parameter};
    use super::*;

    #[test]
    fn a_landing_names_the_error_of_the_login_page() {
        let failed = Landing {
            location: "http://localhost:1/login?org=o&oidc_error=oidc-state-invalid".to_owned(),
        };
        assert_eq!(failed.error().as_deref(), Some("oidc-state-invalid"));
        assert!(failed.succeeded().is_err());
        let ok = Landing {
            location: "http://localhost:1/".to_owned(),
        };
        assert!(ok.succeeded().is_ok());
        let pending = Landing {
            location: "http://localhost:1/org/o?oidc_pending_error=oidc-trial-stale".to_owned(),
        };
        assert_eq!(pending.error().as_deref(), Some("oidc-trial-stale"));
    }

    const ISSUER: &str = "https://idp.test/realms/r";
    const REDIRECT: &str = "http://h/cb/o";

    /// The authorization request of a sign-in as fvoci sends it.
    fn request() -> Started {
        Started {
            authorization_url: format!(
                "{ISSUER}/protocol/openid-connect/auth?response_type=code&client_id=client-a\
                 &redirect_uri=http%3A%2F%2Fh%2Fcb%2Fo&scope=openid%20profile\
                 &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM\
                 &code_challenge_method=S256&state=abcdefghijklmnop&nonce=ponmlkjihgfedcba"
            ),
        }
    }

    #[test]
    fn a_request_without_pkce_state_nonce_or_the_right_address_is_refused() {
        let good = request();
        good.check(ISSUER, "client-a", REDIRECT).expect("as sent");
        let url = &good.authorization_url;
        let changed = |name: &str, value: Option<&str>| Started {
            authorization_url: match value {
                Some(value) => with_parameter(url, name, value),
                None => without_parameter(url, name),
            },
        };
        let refused = |started: Started, why: &str| {
            assert!(
                started.check(ISSUER, "client-a", REDIRECT).is_err(),
                "{why}"
            );
        };
        refused(
            changed("code_challenge_method", Some("plain")),
            "plain PKCE",
        );
        refused(changed("code_challenge_method", None), "no PKCE method");
        refused(
            changed("code_challenge", Some("short")),
            "a short challenge",
        );
        refused(changed("state", Some("short")), "a short state");
        refused(changed("state", None), "no state");
        refused(changed("nonce", Some("short")), "a short nonce");
        refused(changed("nonce", None), "no nonce");
        refused(changed("scope", Some("profile")), "no openid scope");
        refused(changed("response_type", Some("token")), "not the code flow");
        refused(changed("client_id", Some("client-b")), "another client");
        refused(
            changed("redirect_uri", Some("http://evil.test/cb")),
            "another address to come back to",
        );
        assert!(
            good.check("https://idp.test/realms/other", "client-a", REDIRECT)
                .is_err(),
            "another realm's endpoint"
        );
    }

    #[test]
    fn an_answer_without_its_issuer_state_or_code_is_refused() {
        let started = request();
        let answer = |state: &str, issuer: Option<&str>, code: &str| {
            let mut url = format!("{REDIRECT}?state={state}&code={code}");
            if let Some(issuer) = issuer {
                url = format!("{url}&iss={}", form_encoded(issuer));
            }
            check_coming_back(&url, &started, ISSUER, REDIRECT)
        };
        assert!(answer("abcdefghijklmnop", Some(ISSUER), "code").is_ok());
        assert!(
            answer("abcdefghijklmnop", None, "code").is_err(),
            "no issuer"
        );
        assert!(
            answer("abcdefghijklmnop", Some("https://evil.test"), "code").is_err(),
            "another issuer"
        );
        assert!(
            answer("zzzzzzzzzzzzzzzz", Some(ISSUER), "code").is_err(),
            "another state"
        );
        assert!(
            answer("abcdefghijklmnop", Some(ISSUER), "").is_err(),
            "no code"
        );
        let elsewhere = format!(
            "http://evil.test/cb?state=abcdefghijklmnop&code=c&iss={}",
            form_encoded(ISSUER)
        );
        assert!(
            check_coming_back(&elsewhere, &started, ISSUER, REDIRECT).is_err(),
            "sent to another address"
        );
    }

    #[test]
    fn a_state_or_nonce_that_comes_again_or_is_one_value_is_refused() {
        let with = |state: &str, nonce: &str| Started {
            authorization_url: format!("{ISSUER}/auth?state={state}&nonce={nonce}"),
        };
        let mut distinct = Distinct::default();
        distinct
            .note(&with("state-one", "nonce-one"))
            .expect("the first");
        distinct
            .note(&with("state-two", "nonce-two"))
            .expect("the second");
        assert!(
            distinct.note(&with("state-one", "nonce-3")).is_err(),
            "a state again"
        );
        assert!(
            distinct.note(&with("state-3", "nonce-two")).is_err(),
            "a nonce again"
        );
        assert!(
            distinct.note(&with("same", "same")).is_err(),
            "one value for both"
        );
        assert!(distinct.note(&with("", "nonce-4")).is_err(), "no state");
    }

    #[test]
    fn the_cookie_of_a_sign_in_has_the_host_prefix_over_https_alone() {
        assert_eq!(flow_cookie("http://localhost:8080"), "fvoci_oidc");
        assert_eq!(flow_cookie("https://fvoci.test"), "__Host-fvoci_oidc");
    }

    #[test]
    fn a_held_sign_in_is_no_success() {
        let held = Landing {
            location: "http://localhost:1/login?org=o&oidc_held=1".to_owned(),
        };
        assert!(held.error().is_none());
        let refused = held.succeeded().expect_err("held, so no session");
        assert!(format!("{refused:#}").contains("oidc_held"), "{refused:#}");
    }

    #[test]
    fn the_start_reads_the_address_and_the_state_of_the_request() {
        let reply = Reply {
            status: 200,
            location: None,
            body: r#"{"authorizationUrl":"https://idp.test/auth?state=abc&nonce=n"}"#.to_owned(),
        };
        let started = Started::of(&reply).expect("an address");
        assert_eq!(started.state(), "abc");
        let none = Reply {
            status: 200,
            location: None,
            body: "{}".to_owned(),
        };
        assert!(Started::of(&none).is_err());
    }
}
