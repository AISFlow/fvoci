//! The connection to the search server, as every backend of it holds one: how a
//! request is signed and sent, and how much of an answer is read.
//!
//! Nothing of an answer is kept but its status, the name of its error, and what a
//! backend reads of its JSON: never its text, which may repeat what a card or a page
//! says.

use std::time::Duration;

use serde_json::Value;

use super::backend::{ClientError, NoAnswer};
use crate::config::search::{SearchCredentials, SearchServer};

/// The longest the connection to the search server may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a request that makes, removes or describes the index, or writes or
/// removes documents, may take.
pub(super) const INDEX_TIMEOUT: Duration = Duration::from_secs(30);
/// About the most one request that writes documents carries: the search servers take
/// 100 MB by default.
pub(super) const MOST_WRITTEN: usize = 16 * 1024 * 1024;
/// The most of an answer that is read. An answer to a search holds as many pieces of
/// text as it was asked for, each about a line long.
const MOST_BODY: usize = 8 * 1024 * 1024;
/// The most of the name of an error that is kept.
const MOST_KIND: usize = 64;

/// An answer of the search server, as much as is read of it.
pub(super) struct Answer {
    pub(super) status: u16,
    pub(super) body: Value,
    /// The name of the error of the answer: see [`kind_of`].
    kind: String,
}

impl Answer {
    /// The name of the error of the answer: `unknown` for one that names none.
    pub(super) fn kind(&self) -> &str {
        &self.kind
    }

    /// The refusal this answer is, if its status says it is one.
    pub(super) fn refusal(&self) -> Option<ClientError> {
        if (200..300).contains(&self.status) {
            return None;
        }
        Some(ClientError::Refused {
            status: self.status,
            kind: self.kind.clone(),
        })
    }
}

/// The name of the error that `body` holds at `pointer`: letters, digits and
/// underscores, as the search servers name theirs, and `unknown` for anything else.
pub(super) fn kind_of(body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .filter(|kind| {
            !kind.is_empty()
                && kind.len() <= MOST_KIND
                && kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .unwrap_or("unknown")
        .to_owned()
}

/// The client of the search server: no redirect is followed and no proxy of the
/// environment is used. A request carries the server's credentials and what cards and
/// pages say, and goes where `search_url` says, nowhere else.
#[derive(Debug, Clone)]
pub(super) struct Transport {
    http: reqwest::Client,
    /// `scheme://host[:port]`.
    base: String,
    credentials: SearchCredentials,
    /// Where in the JSON of an answer that refuses the search server names its error.
    kind_at: &'static str,
}

impl Transport {
    /// The transport to the search server the configuration names; its answers name
    /// their errors at the JSON pointer `kind_at`.
    ///
    /// # Errors
    ///
    /// Returns an error if the TLS of the client cannot be set up.
    pub(super) fn new(server: &SearchServer, kind_at: &'static str) -> anyhow::Result<Self> {
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT);
        if let Some(ca_path) = &server.ca_file {
            let pem = std::fs::read(ca_path).map_err(|error| {
                anyhow::anyhow!("unable to read search_ca_file {ca_path:?}: {error}")
            })?;
            for cert in reqwest::Certificate::from_pem_bundle(&pem).map_err(|error| {
                anyhow::anyhow!("invalid PEM certificate in search_ca_file {ca_path:?}: {error}")
            })? {
                builder = builder.add_root_certificate(cert);
            }
        }
        let http = builder.build()?;
        Ok(Self {
            http,
            base: server.url.clone(),
            credentials: server.credentials.clone(),
            kind_at,
        })
    }

    /// The address of `path`, which begins with a slash, on the search server.
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// A `GET` of `path` of the search server.
    pub(super) fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.get(self.url(path))
    }

    /// A `POST` of `path` of the search server.
    pub(super) fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.post(self.url(path))
    }

    /// A `PUT` of `path` of the search server.
    pub(super) fn put(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.put(self.url(path))
    }

    /// A `PATCH` of `path` of the search server.
    pub(super) fn patch(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.patch(self.url(path))
    }

    /// A `DELETE` of `path` of the search server.
    pub(super) fn delete(&self, path: &str) -> reqwest::RequestBuilder {
        self.http.delete(self.url(path))
    }

    /// Sends `request` as the server signs in, and reads the answer.
    pub(super) async fn send(
        &self,
        request: reqwest::RequestBuilder,
        timeout: Duration,
    ) -> Result<Answer, ClientError> {
        let request = match &self.credentials {
            SearchCredentials::None => request,
            SearchCredentials::Basic { username, password } => {
                request.basic_auth(username, Some(password))
            }
            SearchCredentials::ApiKey(key) => {
                request.header("authorization", format!("ApiKey {key}"))
            }
            SearchCredentials::Bearer(key) => {
                request.header("authorization", format!("Bearer {key}"))
            }
        };
        let exchange = async {
            let mut response = request
                .send()
                .await
                .map_err(|error| ClientError::Unreachable(NoAnswer::from(&error)))?;
            let status = response.status().as_u16();
            let mut body = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| ClientError::Unreachable(NoAnswer::from(&error)))?
            {
                if body.len() + chunk.len() > MOST_BODY {
                    return Err(ClientError::Unreadable);
                }
                body.extend_from_slice(&chunk);
            }
            // An answer without a body, or with one that is no JSON (a proxy's page),
            // still has its status.
            let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let kind = kind_of(&body, self.kind_at);
            Ok(Answer { status, body, kind })
        };
        tokio::time::timeout(timeout, exchange)
            .await
            .unwrap_or(Err(ClientError::Unreachable(NoAnswer::Timeout)))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_error_is_named_by_its_type_and_never_by_its_text() {
        let named = json!({"error": {"type": "index_not_found_exception", "reason": "no such index [secret-text]"}});
        assert_eq!(kind_of(&named, "/error/type"), "index_not_found_exception");
        for unnamed in [
            json!(null),
            json!({"error": "a string"}),
            json!({"error": {"type": "has spaces and <text>"}}),
            json!({"error": {"type": "x".repeat(MOST_KIND + 1)}}),
        ] {
            assert_eq!(kind_of(&unnamed, "/error/type"), "unknown", "{unnamed}");
        }
        let refused = ClientError::Refused {
            status: 404,
            kind: kind_of(&named, "/error/type"),
        };
        assert!(!refused.to_string().contains("secret-text"), "{refused}");
    }

    #[test]
    fn a_backend_says_where_its_servers_name_an_error() {
        let meilisearch =
            json!({"message": "Index `secret-text` not found.", "code": "index_not_found"});
        assert_eq!(kind_of(&meilisearch, "/code"), "index_not_found");
        assert_eq!(
            kind_of(&meilisearch, "/error/type"),
            "unknown",
            "not where the other server names it"
        );
    }
}
