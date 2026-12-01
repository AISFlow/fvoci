//! The AI assistant's keys (`anthropic_*`, `ai_*`): where the Anthropic API is, the
//! operator's own API key the organizations without one of theirs may use, the model
//! asked for when an organization names none, and how many requests a person and an
//! organization may make in an hour. Without a key of the operator, only an
//! organization that stores its own has the assistant. The key never appears in
//! diagnostics.

use std::fmt;
use std::time::Duration;

use anyhow::{anyhow, bail};
use fvoci_model::{DEFAULT_AI_MODEL, is_ai_model_name};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::mail::loopback_address;

pub(super) const ENV_KEYS: [(&str, super::EnvKind); 5] = [
    ("anthropic_api_key", super::EnvKind::Text),
    ("anthropic_api_url", super::EnvKind::Text),
    ("anthropic_default_model", super::EnvKind::Text),
    ("ai_requests_per_user_hour", super::EnvKind::Number),
    ("ai_requests_per_org_hour", super::EnvKind::Number),
];

/// The keys whose values are secrets: a value of the wrong type is refused without
/// the error repeating it.
const SECRET_KEYS: [&str; 1] = ["anthropic_api_key"];

/// The Anthropic API's own address.
pub const DEFAULT_ANTHROPIC_API_URL: &str = "https://api.anthropic.com";

/// How long a request to the Anthropic API may take, its answer streamed whole. An
/// answer of the most tokens the assistant asks for (`fvoci_model::AI_MAX_OUTPUT_TOKENS`,
/// its thinking included) comes in a few minutes, as it is written; this bounds a model
/// that is slow but still writing. One that stopped is caught sooner, by
/// [`IDLE_TIMEOUT`].
const REQUEST_TIMEOUT: Duration = Duration::from_mins(10);

/// How long the Anthropic API may say nothing: before its answer starts, and between two
/// pieces of it. The streamed answer sends a piece, or a ping, every few seconds.
const IDLE_TIMEOUT: Duration = Duration::from_mins(1);

/// How long the connection to the Anthropic API may take to be made.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a streamed answer may send its reader nothing before a comment (`: ping`) is
/// sent: while the model thinks, the provider sends what is no text of the answer, and
/// a proxy in front ends a connection quiet for longer than its own limit (often 30 s
/// or a minute).
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// The keys of the AI assistant, flattened into the main configuration file.
#[derive(Clone, Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(default)]
pub struct AiSettings {
    /// The operator's Anthropic API key, for the organizations that store none of
    /// their own; empty for none. Omitted from debug output.
    pub anthropic_api_key: String,
    /// The scheme, host and port of the Anthropic API.
    pub anthropic_api_url: String,
    /// The model asked for when an organization names none; empty for
    /// [`DEFAULT_AI_MODEL`].
    pub anthropic_default_model: String,
    /// How many requests to the assistant one person may make in an hour, in every
    /// organization together; 0 for no limit.
    pub ai_requests_per_user_hour: u32,
    /// How many requests to the assistant the members of one organization may make in
    /// an hour together; 0 for no limit.
    pub ai_requests_per_org_hour: u32,
    /// How long a request to the Anthropic API may take. Not a configuration file key:
    /// the tests shorten it.
    #[serde(skip)]
    pub timeout: Duration,
    /// How long the Anthropic API may say nothing, before its answer and between its
    /// pieces; no longer than [`AiSettings::timeout`]. Not a configuration file key:
    /// the tests shorten it.
    #[serde(skip)]
    pub idle_timeout: Duration,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            anthropic_api_key: String::new(),
            anthropic_api_url: DEFAULT_ANTHROPIC_API_URL.to_owned(),
            anthropic_default_model: String::new(),
            ai_requests_per_user_hour: 30,
            ai_requests_per_org_hour: 200,
            timeout: REQUEST_TIMEOUT,
            idle_timeout: IDLE_TIMEOUT,
        }
    }
}

impl fmt::Debug for AiSettings {
    /// Says whether there is an operator's key, never the key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiSettings")
            .field("has_anthropic_api_key", &!self.anthropic_api_key.is_empty())
            .field("anthropic_api_url", &shown_url(&self.anthropic_api_url))
            .field("anthropic_default_model", &self.anthropic_default_model)
            .field("ai_requests_per_user_hour", &self.ai_requests_per_user_hour)
            .field("ai_requests_per_org_hour", &self.ai_requests_per_org_hour)
            .finish_non_exhaustive()
    }
}

/// An Anthropic API key: the operator's, or an organization's as the server opened
/// it. Its text is reached through [`ApiKey::expose`] alone, where a request is made.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// The key, if it is one a header carries: printable ASCII without spaces, 1 to
    /// [`fvoci_model::AI_MAX_API_KEY_CHARS`] characters.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        fvoci_model::is_ai_api_key(text).then(|| Self(text.to_owned()))
    }

    /// The key's text, for the header of a request to the Anthropic API.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    /// Never the key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(..)")
    }
}

/// The assistant's keys as the check found them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiService {
    /// `scheme://host[:port]` of the Anthropic API, without a trailing slash.
    pub url: String,
    /// The operator's key; `None` without one.
    pub operator_key: Option<ApiKey>,
    /// The model asked for when an organization names none.
    pub default_model: String,
    /// How many requests one person may make in an hour; `None` for no limit.
    pub per_user_hour: Option<u32>,
    /// How many requests one organization's members may make in an hour; `None` for
    /// no limit.
    pub per_org_hour: Option<u32>,
    /// How long a request may take, its answer streamed whole.
    pub timeout: Duration,
    /// How long the API may say nothing, before its answer and between its pieces.
    pub idle_timeout: Duration,
    /// How long a streamed answer may send its reader nothing before a comment is sent.
    pub keep_alive: Duration,
    /// How long making the connection may take.
    pub connect_timeout: Duration,
}

impl AiSettings {
    /// The assistant's keys, checked.
    ///
    /// # Errors
    ///
    /// Returns an error naming the key, never the API key's value, if the address is
    /// not `https://host[:port]` (or plain `http` to a loopback address), if the
    /// operator's key is no text a header carries, or if the default model is no
    /// model's name.
    pub fn service(&self) -> anyhow::Result<AiService> {
        let key = self.anthropic_api_key.trim();
        let operator_key = if key.is_empty() {
            None
        } else {
            // Said without the key, as of every secret.
            Some(ApiKey::new(key).ok_or_else(|| {
                anyhow!("anthropic_api_key has a character it cannot have, or is too long")
            })?)
        };
        let default_model = match self.anthropic_default_model.trim() {
            "" => DEFAULT_AI_MODEL.to_owned(),
            model if is_ai_model_name(model) => model.to_owned(),
            _ => bail!(
                "anthropic_default_model must be a model's name: lower-case letters, digits, \
                 '-', '.' and '_', beginning with a letter, and not an API key"
            ),
        };
        let idle_timeout = self.idle_timeout.min(self.timeout);
        Ok(AiService {
            url: self.url()?,
            operator_key,
            default_model,
            per_user_hour: (self.ai_requests_per_user_hour > 0)
                .then_some(self.ai_requests_per_user_hour),
            per_org_hour: (self.ai_requests_per_org_hour > 0)
                .then_some(self.ai_requests_per_org_hour),
            timeout: self.timeout,
            idle_timeout,
            // Within a silence the provider may keep: a comment comes before the reader
            // is told it ended, also of the silence the tests shorten.
            keep_alive: KEEP_ALIVE
                .min(idle_timeout / 3)
                .max(Duration::from_millis(1)),
            connect_timeout: CONNECT_TIMEOUT,
        })
    }

    /// `anthropic_api_url`, checked as `search_url` is: the requests carry an API key
    /// and what cards and pages say, so plain `http` goes to a loopback address only,
    /// written as one.
    fn url(&self) -> anyhow::Result<String> {
        let refused = || {
            anyhow!(
                "anthropic_api_url must be https://host[:port] (http only to a loopback \
                 address such as 127.0.0.1), without a path, a query or credentials"
            )
        };
        let url = reqwest::Url::parse(self.anthropic_api_url.trim()).map_err(|_| refused())?;
        let plain_to_here = url.scheme() == "http" && loopback_address(&url).is_some();
        if !(url.scheme() == "https" || plain_to_here)
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.host_str().is_none()
        {
            return Err(refused());
        }
        Ok(url.as_str().trim_end_matches('/').to_owned())
    }
}

/// `anthropic_api_url` as `Debug` shows it: not at all if it carries credentials,
/// which [`AiSettings::service`] refuses only later.
fn shown_url(url: &str) -> &str {
    match reqwest::Url::parse(url) {
        Ok(parsed) if !parsed.username().is_empty() || parsed.password().is_some() => "<hidden>",
        _ if url.contains('@') => "<hidden>",
        _ => url,
    }
}

/// Checks that the secrets, if the file has them, are text: the error of a value of
/// another type would repeat it.
pub(super) fn check_secrets_are_text(keys: &Map<String, Value>) -> anyhow::Result<()> {
    for key in SECRET_KEYS {
        match keys.get(key) {
            None | Some(Value::String(_)) => {}
            Some(_) => bail!("{key} must be a string"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(url: &str) -> AiSettings {
        AiSettings {
            anthropic_api_url: url.to_owned(),
            ..AiSettings::default()
        }
    }

    /// What a server waits for: the whole answer ten minutes, a silence of the provider
    /// a minute, the connection ten seconds; a comment goes to a quiet reader every 15
    /// seconds, well within the minute and within what a proxy in front waits.
    #[test]
    fn a_server_waits_as_long_as_an_answer_takes_and_a_minute_of_silence() {
        let service = AiSettings::default().service().expect("checked");
        assert_eq!(
            (
                service.timeout,
                service.idle_timeout,
                service.keep_alive,
                service.connect_timeout
            ),
            (
                Duration::from_mins(10),
                Duration::from_mins(1),
                Duration::from_secs(15),
                Duration::from_secs(10)
            )
        );
        // A silence the tests shorten: a comment before its end, never none at all.
        let short = AiSettings {
            timeout: Duration::from_secs(5),
            idle_timeout: Duration::from_millis(300),
            ..AiSettings::default()
        }
        .service()
        .expect("checked");
        assert_eq!(
            (short.idle_timeout, short.keep_alive),
            (Duration::from_millis(300), Duration::from_millis(100))
        );
        let tiny = AiSettings {
            idle_timeout: Duration::ZERO,
            ..AiSettings::default()
        }
        .service()
        .expect("checked");
        assert_eq!(tiny.keep_alive, Duration::from_millis(1));
        let shorter = AiSettings {
            timeout: Duration::from_millis(300),
            ..AiSettings::default()
        }
        .service()
        .expect("checked");
        assert_eq!(
            shorter.idle_timeout,
            Duration::from_millis(300),
            "never past the whole"
        );
    }

    #[test]
    fn by_default_the_assistant_has_no_key_of_the_operator_and_the_default_model() {
        let service = AiSettings::default().service().expect("checked");
        assert_eq!(service.url, "https://api.anthropic.com");
        assert_eq!(service.operator_key, None);
        assert_eq!(service.default_model, DEFAULT_AI_MODEL);
        assert_eq!(service.per_user_hour, Some(30));
        assert_eq!(service.per_org_hour, Some(200));
        let unlimited = AiSettings {
            ai_requests_per_user_hour: 0,
            ai_requests_per_org_hour: 0,
            ..AiSettings::default()
        };
        let service = unlimited.service().expect("checked");
        assert_eq!((service.per_user_hour, service.per_org_hour), (None, None));
    }

    #[test]
    fn the_address_is_https_or_plain_to_this_machine_and_names_a_host_only() {
        let url = |value: &str| {
            settings(value)
                .service()
                .map(|service| service.url)
                .map_err(|error| error.to_string())
        };
        assert_eq!(
            url("https://api.anthropic.com/"),
            Ok("https://api.anthropic.com".to_owned())
        );
        assert_eq!(
            url("http://127.0.0.1:18599"),
            Ok("http://127.0.0.1:18599".to_owned())
        );
        assert_eq!(url("http://[::1]:9"), Ok("http://[::1]:9".to_owned()));
        for refused in [
            "http://api.anthropic.com",
            "http://localhost:8080",
            "https://user:secret-pass@api.anthropic.com",
            "https://api.anthropic.com/v1",
            "https://api.anthropic.com/?beta",
            "ftp://127.0.0.1",
            "api.anthropic.com",
        ] {
            let error = url(refused).expect_err(refused);
            assert!(error.contains("anthropic_api_url"), "{error}");
            assert!(!error.contains("secret-pass"), "{error}");
        }
    }

    #[test]
    fn the_operators_key_is_text_a_header_carries_and_is_never_said() {
        let with = |key: &str| AiSettings {
            anthropic_api_key: key.to_owned(),
            ..AiSettings::default()
        };
        let service = with("  sk-ant-secret-value  ").service().expect("taken");
        assert_eq!(
            service.operator_key.as_ref().map(ApiKey::expose),
            Some("sk-ant-secret-value"),
            "without the blanks around it"
        );
        for refused in ["sk-ant secret", "sk-ant-secret\nX-Other: 1", "sk-ant-비밀"] {
            let error = with(refused).service().expect_err(refused).to_string();
            assert!(error.contains("anthropic_api_key"), "{error}");
            assert!(!error.contains("sk-ant"), "{error}");
        }
        let shown = format!("{:?} {service:?}", with("sk-ant-secret-value"));
        assert!(!shown.contains("sk-ant-secret-value"), "{shown}");
        assert!(shown.contains("has_anthropic_api_key: true"), "{shown}");
    }

    #[test]
    fn the_default_model_is_a_models_name() {
        let with = |model: &str| AiSettings {
            anthropic_default_model: model.to_owned(),
            ..AiSettings::default()
        };
        assert_eq!(
            with("claude-sonnet-5-5")
                .service()
                .expect("taken")
                .default_model,
            "claude-sonnet-5-5"
        );
        for refused in ["Claude", "claude opus", "claude/../x", "-claude"] {
            let error = with(refused).service().expect_err(refused);
            assert!(
                error.to_string().contains("anthropic_default_model"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_secret_of_another_type_is_refused_without_its_value() {
        let mut keys = Map::new();
        keys.insert("anthropic_api_key".to_owned(), Value::from(12_345_678));
        let error = check_secrets_are_text(&keys).expect_err("a number");
        assert_eq!(error.to_string(), "anthropic_api_key must be a string");
    }
}
