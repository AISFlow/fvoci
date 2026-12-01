//! The Anthropic Messages API, as the assistant asks it: a message streamed back, and a
//! look at a model to try a key. No redirect is followed and no proxy of the environment
//! is used: a request carries an API key and what a card or a page says, and goes to
//! `anthropic_api_url` alone. Nothing of an answer's body is kept but the text of the
//! answer, its counts, and the type of an error.

use std::collections::VecDeque;
use std::time::Duration;

use fvoci_model::{AI_MAX_OUTPUT_TOKENS, AiTestOutcome};
use serde_json::json;
use tokio::time::Instant;

use super::events::{Splitter, StreamEvent};
use super::prompt::Prompt;
use crate::config::ai::{AiService, ApiKey};

/// The version of the API the requests are written for.
const API_VERSION: &str = "2026-10-21";

/// The beta that lets a declined request be served by another model in the same call.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

/// The models a request asks the fallback of (`fallbacks: "default"`) for: those the API
/// takes it with.
const FALLBACK_MODELS: [&str; 5] = [
    "claude-fable-5-2",
    "claude-fable-5-1",
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-5",
];

/// How long trying a key may take: it asks for one model and reads a small answer.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// The kind of a stream that ended before the message was over.
pub(crate) const CUT_SHORT: &str = "stream_cut_short";

/// The reasons a message stops at a length, its own or the model's context: what came
/// is a beginning.
const STOPPED_AT_A_LENGTH: [&str; 2] = ["max_tokens", "model_context_window_exceeded"];

/// Why the provider gave no answer, or not a whole one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The provider refused the key (401, 403).
    KeyRejected,
    /// The provider knows no such model (404).
    ModelNotFound,
    /// The provider asks to try later (429).
    RateLimited,
    /// The provider could not be reached, did not answer in time, or failed itself
    /// (5xx, 529).
    Unreachable,
    /// The model declined to answer, and no fallback did.
    Refused,
    /// The answer was not what the API answers: another status, a stream cut short or
    /// malformed, or an error of its own while it streamed (by its type).
    Broken(String),
}

impl Failure {
    /// What the log says of it: a name, never the provider's words.
    pub(crate) fn kind(&self) -> &str {
        match self {
            Self::KeyRejected => "key_rejected",
            Self::ModelNotFound => "model_not_found",
            Self::RateLimited => "rate_limited",
            Self::Unreachable => "unreachable",
            Self::Refused => "refused",
            Self::Broken(kind) => kind,
        }
    }
}

/// What a status other than 200 says of a request.
fn failure_of(status: u16) -> Failure {
    match status {
        401 | 403 => Failure::KeyRejected,
        404 => Failure::ModelNotFound,
        429 => Failure::RateLimited,
        500..=599 => Failure::Unreachable,
        other => Failure::Broken(format!("status_{other}")),
    }
}

/// The client of the Anthropic API.
#[derive(Debug, Clone)]
pub(crate) struct Anthropic {
    http: reqwest::Client,
    base: String,
    /// How long the API may say nothing: from the request's start to the first bytes of
    /// its answer, and then between two pieces of it.
    idle_timeout: Duration,
}

impl Anthropic {
    /// The client of the API the service names.
    ///
    /// # Errors
    ///
    /// Returns an error if the TLS of the client cannot be set up.
    pub(crate) fn new(service: &AiService) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(service.connect_timeout)
            // The whole of a streamed answer: a long answer that keeps coming is not cut.
            // Each silence in it is bounded apart, from the request's start, by
            // [`Anthropic::idle_timeout`].
            .timeout(service.timeout)
            .build()?;
        Ok(Self {
            http,
            base: service.url.clone(),
            idle_timeout: service.idle_timeout,
        })
    }

    /// The headers every request carries: the key and the version. The key is the one
    /// place its text is reached (`ApiKey::expose`); no request is ever written to the
    /// log, nor its headers (`tests/ai_secret_log.rs` reads the log at every level).
    /// The value is not marked sensitive: that takes a type of HTTP, which this layer
    /// does not name (`cargo xtask check`, layers), as no other client of the server's
    /// logic does for its keys.
    fn authorized(request: reqwest::RequestBuilder, key: &ApiKey) -> reqwest::RequestBuilder {
        request
            .header("x-api-key", key.expose())
            .header("anthropic-version", API_VERSION)
    }

    /// Asks `model` the prompt, with the answer streamed back.
    ///
    /// # Errors
    ///
    /// Returns the [`Failure`] of a request the provider did not take.
    pub(crate) async fn ask(
        &self,
        key: &ApiKey,
        model: &str,
        prompt: &Prompt,
    ) -> Result<Answering, Failure> {
        let mut body = json!({
            "model": model,
            "max_tokens": AI_MAX_OUTPUT_TOKENS,
            "system": prompt.system,
            "messages": [{"role": "user", "content": prompt.user}],
            "stream": true,
        });
        let mut request =
            Self::authorized(self.http.post(format!("{}/v1/messages", self.base)), key);
        if FALLBACK_MODELS.contains(&model) {
            body["fallbacks"] = json!("default");
            request = request.header("anthropic-beta", FALLBACK_BETA);
        }
        // One deadline for the request's silence: from its start to the first bytes of
        // the answer, whatever the API spends on its headers, and not one per phase of
        // waiting.
        let deadline = Instant::now() + self.idle_timeout;
        let sent = tokio::time::timeout_at(deadline, request.json(&body).send()).await;
        let Ok(Ok(response)) = sent else {
            return Err(Failure::Unreachable);
        };
        match response.status().as_u16() {
            200 => Ok(Answering::new(response, deadline, self.idle_timeout)),
            status => Err(failure_of(status)),
        }
    }

    /// Tries `key` by asking for `model`, which costs no tokens.
    pub(crate) async fn check(&self, key: &ApiKey, model: &str) -> AiTestOutcome {
        let request = Self::authorized(
            self.http.get(format!("{}/v1/models/{model}", self.base)),
            key,
        )
        .timeout(CHECK_TIMEOUT);
        let Ok(response) = request.send().await else {
            return AiTestOutcome::Unreachable;
        };
        if response.status().is_success() {
            return AiTestOutcome::Ok;
        }
        match failure_of(response.status().as_u16()) {
            Failure::KeyRejected => AiTestOutcome::KeyRejected,
            Failure::ModelNotFound => AiTestOutcome::ModelNotFound,
            Failure::RateLimited => AiTestOutcome::RateLimited,
            _ => AiTestOutcome::Unreachable,
        }
    }
}

/// A piece of an answer as it comes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    /// Text that follows what came before.
    Text(String),
    /// The provider says it is still there, while the model thinks or between pieces.
    Ping,
    /// The answer is whole.
    Done(Finished),
}

/// What is known of an answer once it is whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Finished {
    /// The model that answered, as the API named it.
    pub(crate) model: Option<String>,
    /// The tokens of what was sent.
    pub(crate) input_tokens: Option<u64>,
    /// The tokens of the answer.
    pub(crate) output_tokens: Option<u64>,
    /// The answer stopped at a length (`max_tokens`, or the model's context).
    pub(crate) truncated: bool,
}

/// An answer that is streamed: read piece by piece with [`Answering::next`].
#[derive(Debug)]
pub(crate) struct Answering {
    response: reqwest::Response,
    splitter: Splitter,
    queued: VecDeque<StreamEvent>,
    finished: Finished,
    stop_reason: Option<String>,
    /// When the next bytes are to have come: the request's one deadline for the first
    /// piece, and the idle time from the last piece after it.
    deadline: Instant,
    /// How long a silence of the stream may be, once a piece has come.
    idle_timeout: Duration,
    over: bool,
}

impl Answering {
    fn new(response: reqwest::Response, deadline: Instant, idle_timeout: Duration) -> Self {
        Self {
            response,
            splitter: Splitter::default(),
            queued: VecDeque::new(),
            finished: Finished::default(),
            stop_reason: None,
            deadline,
            idle_timeout,
            over: false,
        }
    }

    /// The next piece of the answer; `None` after [`Piece::Done`].
    ///
    /// # Errors
    ///
    /// Returns [`Failure::Refused`] if the model declined (what came before is not to
    /// be used), and the failure of a stream that broke off.
    pub(crate) async fn next(&mut self) -> Result<Option<Piece>, Failure> {
        loop {
            if self.over {
                return Ok(None);
            }
            let Some(event) = self.queued.pop_front() else {
                self.read_more().await?;
                continue;
            };
            match event {
                StreamEvent::Started {
                    model,
                    input_tokens,
                } => {
                    self.finished.model = model;
                    self.finished.input_tokens = input_tokens;
                }
                StreamEvent::Text(text) => return Ok(Some(Piece::Text(text))),
                StreamEvent::Ping => return Ok(Some(Piece::Ping)),
                StreamEvent::Fallback { model } => {
                    // The model that declined was replaced mid-stream: the answer is the
                    // one the API names now, not the one that was asked.
                    if let Some(model) = model {
                        self.finished.model = Some(model);
                    }
                }
                StreamEvent::Delta {
                    stop_reason,
                    output_tokens,
                } => {
                    self.stop_reason = stop_reason.or(self.stop_reason.take());
                    self.finished.output_tokens = output_tokens.or(self.finished.output_tokens);
                }
                StreamEvent::Stopped => {
                    self.over = true;
                    // A message that stops before any `message_delta` says nothing of why
                    // it ended: what came is not a whole answer, and is not to be taken
                    // for one.
                    let Some(stop_reason) = self.stop_reason.as_deref() else {
                        return Err(Failure::Broken(CUT_SHORT.to_owned()));
                    };
                    if stop_reason == "refusal" {
                        return Err(Failure::Refused);
                    }
                    self.finished.truncated = STOPPED_AT_A_LENGTH.contains(&stop_reason);
                    return Ok(Some(Piece::Done(self.finished.clone())));
                }
                StreamEvent::Failed(kind) => {
                    self.over = true;
                    return Err(Failure::Broken(kind));
                }
            }
        }
    }

    /// Reads the next bytes of the stream into the queue.
    async fn read_more(&mut self) -> Result<(), Failure> {
        let read = tokio::time::timeout_at(self.deadline, self.response.chunk());
        let chunk = match read.await {
            Ok(Ok(Some(chunk))) => chunk,
            Ok(Ok(None)) => {
                self.over = true;
                return Err(Failure::Broken(CUT_SHORT.to_owned()));
            }
            Ok(Err(_)) | Err(_) => {
                self.over = true;
                return Err(Failure::Unreachable);
            }
        };
        // The silence after a piece is the idle time again, from its arrival.
        self.deadline = Instant::now() + self.idle_timeout;
        let events = self.splitter.push(&chunk).map_err(|_| {
            self.over = true;
            Failure::Broken("stream_malformed".to_owned())
        })?;
        self.queued.extend(events);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    use crate::config::ai::AiSettings;

    use super::*;

    /// The API on the loopback interface: `after` is waited before the headers of the
    /// answer, then its pieces come one by one, and the answer stays open.
    async fn answering(after: Duration, body: Vec<String>) -> (String, JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a free port");
        let address = listener.local_addr().expect("the address");
        let serving = tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            // The request is read whole before the answer is made, as the API reads it.
            let body_at = loop {
                let Ok(read) = socket.read(&mut buffer).await else {
                    return;
                };
                if read == 0 {
                    return;
                }
                request.extend_from_slice(&buffer[..read]);
                if let Some(at) = request.windows(4).position(|window| window == b"\r\n\r\n") {
                    break at + 4;
                }
            };
            let length = content_length(&request[..body_at]);
            while request.len() < body_at + length {
                let Ok(read) = socket.read(&mut buffer).await else {
                    return;
                };
                if read == 0 {
                    return;
                }
                request.extend_from_slice(&buffer[..read]);
            }
            tokio::time::sleep(after).await;
            let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                        connection: close\r\n\r\n";
            if socket.write_all(head.as_bytes()).await.is_err() {
                return;
            }
            for piece in &body {
                if socket.write_all(piece.as_bytes()).await.is_err() {
                    return;
                }
            }
            let _ = socket.flush().await;
            // Held open past every piece, so that the answer ends as the reader waits.
            tokio::time::sleep(Duration::from_secs(600)).await;
        });
        (format!("http://{address}"), serving)
    }

    /// How long the body of the request in `head` is.
    fn content_length(head: &[u8]) -> usize {
        String::from_utf8_lossy(head)
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if !name.eq_ignore_ascii_case("content-length") {
                    return None;
                }
                value.trim().parse().ok()
            })
            .unwrap_or(0)
    }

    fn service(url: String, idle: Duration, whole: Duration) -> AiService {
        AiSettings {
            anthropic_api_url: url,
            anthropic_api_key: "sk-ant-test-0123456789abcdef".to_owned(),
            timeout: whole,
            idle_timeout: idle,
            ..AiSettings::default()
        }
        .service()
        .expect("a service")
    }

    fn key() -> ApiKey {
        ApiKey::new("sk-ant-test-0123456789abcdef").expect("a key")
    }

    fn question() -> Prompt {
        Prompt {
            system: String::new(),
            user: "Say something.".to_owned(),
        }
    }

    fn event(name: &str, data: &serde_json::Value) -> String {
        format!("event: {name}\ndata: {data}\n\n")
    }

    /// The answer `url` gives, read to its end.
    async fn whole(url: String) -> Result<Finished, Failure> {
        let anthropic = Anthropic::new(&service(
            url,
            Duration::from_mins(1),
            Duration::from_mins(10),
        ))
        .expect("a client");
        let mut answering = anthropic
            .ask(&key(), "claude-opus-5-5", &question())
            .await?;
        loop {
            match answering.next().await? {
                Some(Piece::Done(finished)) => return Ok(finished),
                Some(_) => {}
                None => panic!("the answer ended without being whole"),
            }
        }
    }

    /// The events that begin every answer, and the text of one piece of it.
    fn beginning() -> Vec<String> {
        vec![
            event(
                "message_start",
                &json!({"type": "message_start", "message": {"model": "claude-opus-5-5",
                        "usage": {"input_tokens": 42}}}),
            ),
            event(
                "content_block_start",
                &json!({"type": "content_block_start", "index": 0,
                        "content_block": {"type": "text", "text": ""}}),
            ),
            event(
                "content_block_delta",
                &json!({"type": "content_block_delta", "index": 0,
                        "delta": {"type": "text_delta", "text": "배포 "}}),
            ),
        ]
    }

    #[test]
    fn a_status_says_what_failed() {
        assert_eq!(failure_of(401), Failure::KeyRejected);
        assert_eq!(failure_of(403), Failure::KeyRejected);
        assert_eq!(failure_of(404), Failure::ModelNotFound);
        assert_eq!(failure_of(429), Failure::RateLimited);
        assert_eq!(failure_of(529), Failure::Unreachable);
        assert_eq!(failure_of(400), Failure::Broken("status_400".to_owned()));
        assert_eq!(
            Failure::Broken("overloaded_error".to_owned()).kind(),
            "overloaded_error"
        );
    }

    /// The headers of the answer come after three quarters of the idle time, and nothing
    /// follows them: the wait for the first piece is the rest of the one idle time, not a
    /// new one after the headers.
    #[tokio::test]
    async fn one_idle_time_bounds_the_headers_and_the_first_piece_together() {
        let idle = Duration::from_secs(2);
        let after = Duration::from_millis(1500);
        let (url, serving) = answering(after, Vec::new()).await;
        let anthropic =
            Anthropic::new(&service(url, idle, Duration::from_mins(10))).expect("a client");
        let asked = Instant::now();
        let mut answer = anthropic
            .ask(&key(), "claude-opus-5-5", &question())
            .await
            .expect("the answer begins");
        let failure = answer.next().await.expect_err("the answer never came");
        let took = asked.elapsed();
        assert_eq!(failure, Failure::Unreachable);
        assert!(took >= idle, "the silence is waited for: {took:?}");
        assert!(
            took < idle + after,
            "one idle time from the request's start, not a fresh idle after headers: {took:?}"
        );
        serving.abort();
    }

    /// Pins both halves of the idle deadline deterministically: the first deadline stays
    /// anchored to the request's start even after slow headers, and reading a body chunk
    /// renews the deadline for the next silence.
    #[tokio::test]
    async fn the_idle_deadline_spans_headers_and_renews_after_each_chunk() {
        let idle = Duration::from_secs(60);
        let after = Duration::from_secs(1);
        let (url, serving) = answering(after, beginning()).await;
        let anthropic =
            Anthropic::new(&service(url, idle, Duration::from_mins(10))).expect("a client");
        let asked = Instant::now();
        let mut answer = anthropic
            .ask(&key(), "claude-opus-5-5", &question())
            .await
            .expect("the answer begins");
        let first = answer.deadline;
        assert!(
            first < asked + idle + after / 2,
            "first deadline must be anchored to request start, not reset after headers: \
             delta {:?}",
            first.saturating_duration_since(asked + idle)
        );
        let piece = answer.next().await.expect("the first piece");
        assert_eq!(piece, Some(Piece::Text("배포 ".to_owned())));
        assert!(
            answer.deadline > first,
            "reading a body chunk must renew the idle deadline: {first:?} -> {:?}",
            answer.deadline
        );
        serving.abort();
    }

    #[tokio::test]
    async fn a_stop_without_a_stop_reason_is_a_stream_cut_short() {
        // A response whose `message_stop` comes before any `message_delta` says nothing
        // of why it ended: what came of it is not whole.
        let mut cut = beginning();
        cut.push(event("message_stop", &json!({"type": "message_stop"})));
        let (url, serving) = answering(Duration::ZERO, cut).await;
        let anthropic = Anthropic::new(&service(
            url,
            Duration::from_mins(1),
            Duration::from_mins(10),
        ))
        .expect("a client");
        let mut answer = anthropic
            .ask(&key(), "claude-opus-5-5", &question())
            .await
            .expect("the answer begins");
        let failure = loop {
            match answer.next().await {
                Ok(Some(Piece::Text(text))) => assert_eq!(text, "배포 "),
                Ok(other) => panic!("the answer ended without being whole: {other:?}"),
                Err(failure) => break failure,
            }
        };
        assert_eq!(failure, Failure::Broken(CUT_SHORT.to_owned()));
        serving.abort();

        // A whole end_turn response is done, and not a truncation.
        let mut complete = beginning();
        complete.extend([
            event(
                "message_delta",
                &json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"},
                        "usage": {"output_tokens": 7}}),
            ),
            event("message_stop", &json!({"type": "message_stop"})),
        ]);
        let (url, serving) = answering(Duration::ZERO, complete).await;
        let finished = whole(url).await.expect("a whole answer");
        assert_eq!(finished.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(finished.output_tokens, Some(7));
        assert!(!finished.truncated, "end_turn is no truncation");
        serving.abort();
    }

    #[tokio::test]
    async fn a_fallback_mid_stream_names_the_model_that_answered() {
        let mut body = beginning();
        body.push(event(
            "content_block_start",
            &json!({"type": "content_block_start", "index": 0,
                    "content_block": {"type": "fallback",
                        "from": {"model": "claude-opus-5-5"},
                        "to": {"model": "claude-fable-5-1"}}}),
        ));
        body.extend([
            event(
                "message_delta",
                &json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"},
                        "usage": {"output_tokens": 7}}),
            ),
            event("message_stop", &json!({"type": "message_stop"})),
        ]);
        let (url, serving) = answering(Duration::ZERO, body).await;
        let finished = whole(url).await.expect("a whole answer");
        assert_eq!(
            finished.model.as_deref(),
            Some("claude-fable-5-1"),
            "the model that took over, not the one that declined"
        );
        serving.abort();
    }
}
