//! The browser of the trial: `curl` with a cookie jar of its own, which follows no
//! redirect (the journey reads each address a server sends it to), trusts the trial's
//! authority for the provider's TLS, and finds the provider's name at the loopback
//! address its port is published on. A request's body goes through a file, as it may
//! hold a password.

use std::path::PathBuf;

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::Value;

use super::Work;
use super::keycloak::HOST;

/// How long one request may take, in seconds: the provider's first answer of a realm
/// makes its keys.
const REQUEST_SECONDS: &str = "30";

/// Where the provider is, and who vouches for its certificate.
#[derive(Debug, Clone)]
pub(super) struct Route {
    ca: PathBuf,
    port: u16,
}

impl Route {
    pub(super) fn new(ca: PathBuf, port: u16) -> Self {
        Self { ca, port }
    }

    /// The port the provider listens on, inside and on the loopback of the host.
    pub(super) fn port(&self) -> u16 {
        self.port
    }

    /// The address of the provider: its name and port, as the issuers name them.
    pub(super) fn origin(&self) -> String {
        format!("https://{HOST}:{}", self.port)
    }
}

/// What a server answered.
#[derive(Debug)]
pub(super) struct Reply {
    pub(super) status: u16,
    /// Where a redirect goes, as the server wrote it.
    pub(super) location: Option<String>,
    pub(super) body: String,
}

impl Reply {
    /// Parses what `curl --include` wrote: the head, an empty line, and the body.
    fn parse(text: &str) -> Result<Self> {
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text, ""));
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse().ok())
            .with_context(|| format!("no status line in {:?}", excerpt(head)))?;
        let location = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("location")
                .then(|| value.trim().to_owned())
        });
        Ok(Self {
            status,
            location,
            body: body.to_owned(),
        })
    }

    /// The first characters of the body, for a message.
    pub(super) fn excerpt(&self) -> String {
        excerpt(&self.body)
    }

    /// The body as JSON.
    pub(super) fn json(&self) -> Result<Value> {
        serde_json::from_str(&self.body).with_context(|| format!("not JSON: {}", self.excerpt()))
    }

    /// Fails unless the status is `status`, saying what was asked.
    pub(super) fn expect(self, status: u16, what: &str) -> Result<Self> {
        ensure!(
            self.status == status,
            "{what} answered {} and not {status}: {}",
            self.status,
            self.excerpt()
        );
        Ok(self)
    }

    /// The `reason` of a problem the server answered with, if it is one.
    pub(super) fn reason(&self) -> Option<String> {
        self.json().ok()?.get("reason")?.as_str().map(str::to_owned)
    }

    /// Fails unless the status is a success (2xx), saying what was asked.
    pub(super) fn expect_success(self, what: &str) -> Result<Self> {
        ensure!(
            (200..300).contains(&self.status),
            "{what} answered {}: {}",
            self.status,
            self.excerpt()
        );
        Ok(self)
    }

    /// Fails unless this is a problem with the reason `reason` and the status `status`.
    pub(super) fn expect_problem(self, status: u16, reason: &str, what: &str) -> Result<Self> {
        let got = self.reason();
        ensure!(
            self.status == status && got.as_deref() == Some(reason),
            "{what} answered {} with the reason {got:?}, not {status} and {reason}: {}",
            self.status,
            self.excerpt()
        );
        Ok(self)
    }
}

fn excerpt(text: &str) -> String {
    text.chars().take(300).collect()
}

/// A browser: a cookie jar, and the server it signs in to.
#[derive(Debug)]
pub(super) struct Browser {
    jar: PathBuf,
    request: PathBuf,
    base: String,
    route: Route,
}

impl Browser {
    /// A browser of the server at `base` with an empty jar only its owner reads.
    pub(super) fn new(work: &Work, name: &str, base: &str, route: &Route) -> Result<Self> {
        let browser = Self {
            jar: work.browsers().join(format!("{name}.jar")),
            request: work.browsers().join(format!("{name}.request")),
            base: base.to_owned(),
            route: route.clone(),
        };
        super::super::write_private(&browser.jar, "")?;
        Ok(browser)
    }

    /// Another browser with this one's cookies as they are now, for a request that must
    /// be made as this one could have made it at this moment: a cookie that a server
    /// clears in its answer is still in the copy.
    pub(super) fn copy(&self, work: &Work, name: &str) -> Result<Self> {
        let copy = Self::new(work, name, &self.base, &self.route)?;
        std::fs::copy(&self.jar, &copy.jar)
            .with_context(|| format!("copying the cookies of a browser to {name}'s"))?;
        Ok(copy)
    }

    /// Whether the jar holds a cookie called `name`.
    pub(super) fn holds_cookie(&self, name: &str) -> Result<bool> {
        let jar = std::fs::read_to_string(&self.jar)
            .with_context(|| format!("reading the cookies of a browser, {}", self.jar.display()))?;
        Ok(cookie_names(&jar).any(|held| held == name))
    }

    /// The address of the server this browser signs in to.
    pub(super) fn base(&self) -> &str {
        &self.base
    }

    /// Goes to `url` as a person does by following a link: no more headers than that.
    pub(super) fn get(&self, url: &str) -> Result<Reply> {
        self.curl("GET", url, &[])
    }

    /// Posts a form of `fields` to `url`, as a page of the provider's does.
    pub(super) fn post_form(&self, url: &str, fields: &[(&str, &str)]) -> Result<Reply> {
        let body: Vec<String> = fields
            .iter()
            .map(|(name, value)| format!("{}={}", form_encoded(name), form_encoded(value)))
            .collect();
        super::super::write_private(&self.request, &body.join("&"))?;
        let from_file = format!("@{}", self.request.display());
        let sent = self.curl(
            "POST",
            url,
            &[
                "--header",
                "Content-Type: application/x-www-form-urlencoded",
                "--data-binary",
                &from_file,
            ],
        );
        let _ = std::fs::remove_file(&self.request);
        sent
    }

    /// A request of the web app to the server's API: with the `Origin` of the server's
    /// address and `X-Requested-With`, which a request that changes something needs.
    pub(super) fn api(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Reply> {
        let origin = format!("Origin: {}", self.base);
        let from_file = format!("@{}", self.request.display());
        let mut extra = vec![
            "--header",
            &origin,
            "--header",
            "X-Requested-With: XMLHttpRequest",
        ];
        if let Some(body) = body {
            super::super::write_private(&self.request, &body.to_string())?;
            extra.extend([
                "--header",
                "Content-Type: application/json",
                "--data-binary",
                &from_file,
            ]);
        }
        let sent = self.curl(method, &format!("{}{path}", self.base), &extra);
        let _ = std::fs::remove_file(&self.request);
        sent
    }

    fn curl(&self, method: &str, url: &str, extra: &[&str]) -> Result<Reply> {
        let jar = self.jar.to_string_lossy();
        let ca = self.route.ca.to_string_lossy();
        let resolve = format!("{HOST}:{}:127.0.0.1", self.route.port);
        let mut arguments = vec![
            "--silent",
            "--show-error",
            "--include",
            "--http1.1",
            // A proxy of the environment would take the provider's name for its own.
            "--noproxy",
            "*",
            "--max-time",
            REQUEST_SECONDS,
            "--cacert",
            &ca,
            "--resolve",
            &resolve,
            "--cookie",
            &jar,
            "--cookie-jar",
            &jar,
            "--request",
            method,
        ];
        arguments.extend_from_slice(extra);
        arguments.push(url);
        let answer = super::super::curl(&arguments)?;
        if !answer.succeeded {
            bail!(
                "{method} {}: curl failed: {}",
                without_query(url),
                answer.error
            );
        }
        Reply::parse(&answer.output).with_context(|| format!("{method} {}", without_query(url)))
    }
}

/// The names of the cookies in a jar of `curl` (Netscape's format: a tab between the
/// domain, a flag, the path, secure, the expiry, the name and the value; `HttpOnly`
/// ones begin with a mark that makes the line look like a comment).
fn cookie_names(jar: &str) -> impl Iterator<Item = &str> {
    jar.lines().filter_map(|line| {
        let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if line.starts_with('#') {
            return None;
        }
        line.split('\t').nth(5)
    })
}

/// `url` up to its query, which may hold a code.
fn without_query(url: &str) -> &str {
    url.split_once('?').map_or(url, |(path, _)| path)
}

/// Percent-encodes everything but the characters a form leaves as they are.
pub(super) fn form_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// The text `%XX` and `+` stand for in a query.
pub(super) fn form_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                at += 3;
            }
            (b'+', _) => {
                decoded.push(b' ');
                at += 1;
            }
            (byte, _) => {
                decoded.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// The members of the query of `url`, decoded, in the order they are written.
pub(super) fn query_of(url: &str) -> Vec<(String, String)> {
    let Some((_, query)) = url.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (form_decoded(name), form_decoded(value))
        })
        .collect()
}

/// The value of the member `name` of the query of `url`.
pub(super) fn parameter(url: &str, name: &str) -> Option<String> {
    query_of(url)
        .into_iter()
        .find_map(|(key, value)| (key == name).then_some(value))
}

/// `url` with the member `name` of its query given `value`, the others as written.
pub(super) fn with_parameter(url: &str, name: &str, value: &str) -> String {
    let Some((path, query)) = url.split_once('?') else {
        return format!("{url}?{name}={}", form_encoded(value));
    };
    let replaced: Vec<String> = query
        .split('&')
        .map(|pair| {
            if form_decoded(pair.split_once('=').map_or(pair, |(key, _)| key)) == name {
                format!("{name}={}", form_encoded(value))
            } else {
                pair.to_owned()
            }
        })
        .collect();
    format!("{path}?{}", replaced.join("&"))
}

/// `url` without the member `name` of its query, the others as written.
pub(super) fn without_parameter(url: &str, name: &str) -> String {
    let Some((path, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            !pair.is_empty()
                && form_decoded(pair.split_once('=').map_or(*pair, |(key, _)| key)) != name
        })
        .collect();
    if kept.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}

/// Where the sign-in form of a page of the provider is sent to: the `action` of the
/// form, its `&amp;` read as `&`.
pub(super) fn form_action(page: &str) -> Option<String> {
    let form = page.find("kc-form-login").or_else(|| page.find("<form"))?;
    let rest = &page[form..];
    let start = rest.find("action=\"")? + "action=\"".len();
    let end = rest[start..].find('"')?;
    Some(rest[start..start + end].replace("&amp;", "&"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_its_status_its_location_and_its_body() {
        let reply = Reply::parse(
            "HTTP/1.1 303 See Other\r\nLocation: http://localhost:1/x?a=b\r\nSet-Cookie: s=1\r\n\r\nbody",
        )
        .expect("a redirect");
        assert_eq!(reply.status, 303);
        assert_eq!(reply.location.as_deref(), Some("http://localhost:1/x?a=b"));
        assert_eq!(reply.body, "body");
        let bare = Reply::parse("HTTP/1.1 204 No Content").expect("no body, and trimmed");
        assert_eq!((bare.status, bare.body.as_str()), (204, ""));
        assert!(Reply::parse("garbage").is_err(), "no status line");
    }

    #[test]
    fn a_problem_is_known_by_its_status_and_reason() {
        let problem = || {
            Reply::parse(
                "HTTP/1.1 401 Unauthorized\r\n\r\n{\"type\":\"/problems/sso-required\",\"reason\":\"sso_required\"}",
            )
            .expect("a problem")
        };
        assert!(
            problem()
                .expect_problem(401, "sso_required", "a request")
                .is_ok()
        );
        assert!(problem().expect_problem(401, "other", "a request").is_err());
        assert!(
            problem()
                .expect_problem(409, "sso_required", "a request")
                .is_err()
        );
        assert!(problem().expect(200, "a request").is_err());
    }

    #[test]
    fn a_query_is_read_and_one_member_is_replaced_in_place() {
        let url = "http://h/cb?state=a%20b&iss=https%3A%2F%2Fidp.test%2Frealms%2Fr&code=x%2By";
        assert_eq!(parameter(url, "state").as_deref(), Some("a b"));
        assert_eq!(
            parameter(url, "iss").as_deref(),
            Some("https://idp.test/realms/r")
        );
        assert_eq!(parameter(url, "code").as_deref(), Some("x+y"));
        assert_eq!(parameter(url, "missing"), None);
        let tampered = with_parameter(url, "iss", "https://evil.test");
        assert_eq!(
            tampered,
            "http://h/cb?state=a%20b&iss=https%3A%2F%2Fevil.test&code=x%2By"
        );
        assert_eq!(
            with_parameter("http://h/cb", "iss", "a b"),
            "http://h/cb?iss=a%20b"
        );
    }

    #[test]
    fn the_cookies_of_a_jar_are_found_by_name_even_when_they_are_http_only() {
        let jar = "# Netscape HTTP Cookie File\n\n#HttpOnly_localhost\tFALSE\t/\tFALSE\t0\tfvoci_oidc\tsecret\nlocalhost\tFALSE\t/\tFALSE\t0\tother\tvalue\n";
        let names: Vec<&str> = cookie_names(jar).collect();
        assert_eq!(names, ["fvoci_oidc", "other"]);
        assert_eq!(cookie_names("").count(), 0);
        assert_eq!(cookie_names("# only a comment\n").count(), 0);
    }

    #[test]
    fn a_member_is_taken_out_of_a_query_and_the_others_stay_as_written() {
        let url = "http://h/cb?state=a%20b&iss=https%3A%2F%2Fidp.test&code=x";
        assert_eq!(
            without_parameter(url, "iss"),
            "http://h/cb?state=a%20b&code=x"
        );
        assert_eq!(without_parameter("http://h/cb?iss=a", "iss"), "http://h/cb");
        assert_eq!(without_parameter("http://h/cb", "iss"), "http://h/cb");
        assert_eq!(without_parameter(url, "missing"), url);
    }

    #[test]
    fn a_copy_has_the_cookies_of_the_moment_and_goes_its_own_way() {
        use std::os::unix::fs::DirBuilderExt as _;

        let directory =
            std::env::temp_dir().join(format!("fvoci-xtask-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .expect("a private temp root");
        let work = Work::new(&directory).expect("a folder for the step");
        let route = Route::new(PathBuf::from("/none/ca.pem"), 1);
        let browser = Browser::new(&work, "first", "http://localhost:1", &route).expect("a jar");
        std::fs::write(&browser.jar, "localhost\tFALSE\t/\tFALSE\t0\tcookie\tone\n")
            .expect("a cookie");
        let copy = browser.copy(&work, "second").expect("a copy");
        assert_eq!(
            std::fs::read_to_string(&copy.jar).expect("the copy's jar"),
            std::fs::read_to_string(&browser.jar).expect("the first jar")
        );
        std::fs::write(&browser.jar, "").expect("the first browser loses its cookies");
        assert!(
            std::fs::read_to_string(&copy.jar)
                .expect("the copy's jar")
                .contains("cookie"),
            "the copy keeps what the first browser lost"
        );
        drop(work);
        assert!(
            !directory.join("oidc").exists(),
            "the step's folder is gone with it"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_form_value_round_trips_and_a_plus_is_a_space() {
        for text in ["plain", "a b&c=d", "한국어", "x+y/z~"] {
            assert_eq!(form_decoded(&form_encoded(text)), text);
        }
        assert_eq!(form_decoded("a+b%2Bc"), "a b+c");
        assert_eq!(form_decoded("100%"), "100%", "a stray percent stays");
    }

    #[test]
    fn the_login_form_of_a_page_is_found_with_its_ampersands_read() {
        let page = r#"<form id="kc-form-login" onsubmit="x" action="https://h:1/realms/r/login-actions/authenticate?session_code=a&amp;execution=b" method="post">"#;
        assert_eq!(
            form_action(page).as_deref(),
            Some("https://h:1/realms/r/login-actions/authenticate?session_code=a&execution=b")
        );
        assert_eq!(form_action("<html>no form</html>"), None);
    }
}
