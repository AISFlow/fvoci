//! The Anthropic Messages API, faked for the tests: a message streamed back as the API
//! streams one (`message_start`, a text block in two deltas, `message_delta`,
//! `message_stop`), and a model looked up to try a key. It counts and keeps every
//! request it is sent, with the headers the assistant sets, so that a test can say that
//! nothing was sent, or what was. A test can make it refuse a key, answer a status,
//! decline to answer, stop at its length, break off, or fall silent; it counts the
//! silent answers whose connection was closed.
#![allow(dead_code, reason = "each test uses some of the controls")]

use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State as Shared;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt as _;
use fvoci_server::config::ai::AiSettings;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// The server operator's key.
pub(crate) const OPERATOR_KEY: &str = "sk-ant-operator-key-0123456789abcdef";

/// The two deltas of every answer.
pub(crate) const DELTAS: [&str; 2] = ["- [ ] 배포 ", "준비"];

/// The model the fake says answered.
pub(crate) const ANSWERING_MODEL: &str = "claude-opus-5-5";

/// A model the fake knows nothing of.
pub(crate) const UNKNOWN_MODEL: &str = "claude-nothing-0";

/// How the fake answers a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Mode {
    /// With the answer.
    #[default]
    Answer,
    /// With a stream whose model declines (`stop_reason: refusal`).
    Refuse,
    /// With a stream that ends in an error event after the first delta.
    BreakOff,
    /// With a stream that stops at its length (`stop_reason: max_tokens`).
    Cut,
    /// With a stream that says nothing more after the first delta, and is never over.
    Stall,
    /// With this status and an error body.
    Status(u16),
}

/// One request the fake was sent.
#[derive(Debug, Clone)]
pub(crate) struct Recorded {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) api_key: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) beta: Option<String>,
    /// The JSON body; `Null` for none.
    pub(crate) body: Value,
}

#[derive(Default)]
struct State {
    recorded: Mutex<Vec<Recorded>>,
    mode: Mutex<Mode>,
    rejected_keys: Mutex<Vec<String>>,
    /// How many silent answers ([`Mode::Stall`]) were let go: their connection closed.
    stalls_ended: AtomicUsize,
}

/// The fake, listening on a port of the loopback interface.
pub(crate) struct FakeAnthropic {
    pub(crate) url: String,
    state: Arc<State>,
    serving: JoinHandle<()>,
}

impl FakeAnthropic {
    pub(crate) async fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a local port is free");
        let address = listener.local_addr().expect("the listener's address");
        let state = Arc::new(State::default());
        let router = Router::new()
            .fallback(answer)
            .with_state(Arc::clone(&state));
        let serving = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Self {
            url: format!("http://{address}"),
            state,
            serving,
        }
    }

    /// The assistant's keys pointing at the fake, with the operator's key.
    pub(crate) fn settings(&self) -> AiSettings {
        AiSettings {
            anthropic_api_key: OPERATOR_KEY.to_owned(),
            ..self.settings_without_operator_key()
        }
    }

    /// The assistant's keys pointing at the fake, without a key of the operator.
    pub(crate) fn settings_without_operator_key(&self) -> AiSettings {
        AiSettings {
            anthropic_api_url: self.url.clone(),
            ..AiSettings::default()
        }
    }

    /// Every request the fake was sent, the first first.
    pub(crate) fn requests(&self) -> Vec<Recorded> {
        self.state.recorded.lock().expect("the fake's lock").clone()
    }

    /// How many requests the fake was sent.
    pub(crate) fn count(&self) -> usize {
        self.state.recorded.lock().expect("the fake's lock").len()
    }

    /// The last request the fake was sent.
    pub(crate) fn last(&self) -> Recorded {
        self.requests().pop().expect("a request was sent")
    }

    pub(crate) fn set_mode(&self, mode: Mode) {
        *self.state.mode.lock().expect("the fake's lock") = mode;
    }

    /// Refuses `key` from now on, as the API refuses a key it does not know.
    pub(crate) fn reject_key(&self, key: &str) {
        self.state
            .rejected_keys
            .lock()
            .expect("the fake's lock")
            .push(key.to_owned());
    }

    /// How many silent answers ([`Mode::Stall`]) ended: the assistant closed their
    /// connection.
    pub(crate) fn stalls_ended(&self) -> usize {
        self.state.stalls_ended.load(Ordering::SeqCst)
    }

    pub(crate) fn stop(self) {
        self.serving.abort();
    }
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

async fn answer(
    Shared(state): Shared<Arc<State>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let recorded = Recorded {
        method: method.to_string(),
        path: uri.path().to_owned(),
        api_key: header(&headers, "x-api-key"),
        version: header(&headers, "anthropic-version"),
        beta: header(&headers, "anthropic-beta"),
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    };
    let rejected = recorded.api_key.as_ref().is_none_or(|key| {
        state
            .rejected_keys
            .lock()
            .expect("the fake's lock")
            .contains(key)
    });
    let path = recorded.path.clone();
    state
        .recorded
        .lock()
        .expect("the fake's lock")
        .push(recorded);
    if rejected {
        return error(401, "authentication_error");
    }
    if method == Method::GET {
        return match path.strip_prefix("/v1/models/") {
            Some(model) if model != UNKNOWN_MODEL => {
                axum::Json(json!({"type": "model", "id": model})).into_response()
            }
            _ => error(404, "not_found_error"),
        };
    }
    if method != Method::POST || path != "/v1/messages" {
        return error(404, "not_found_error");
    }
    let mode = *state.mode.lock().expect("the fake's lock");
    match mode {
        Mode::Status(status) => error(status, "api_error"),
        Mode::Stall => stalled(&state),
        Mode::Answer | Mode::Refuse | Mode::BreakOff | Mode::Cut => stream(mode),
    }
}

/// Counts a silent answer as ended when it is dropped: the server drops the body of an
/// answer whose connection closed.
struct Ending(Arc<State>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.stalls_ended.fetch_add(1, Ordering::SeqCst);
    }
}

/// The beginning of an answer, its first delta, and then nothing, until the connection
/// is closed.
fn stalled(state: &Arc<State>) -> Response {
    let ending = Ending(Arc::clone(state));
    let events = [beginning(), vec![delta(DELTAS[0])]].concat();
    let chunks = futures_util::stream::iter(events)
        .chain(futures_util::stream::pending())
        .map(move |chunk| {
            let _held = &ending;
            Ok::<_, Infallible>(chunk)
        });
    (
        [("content-type", "text/event-stream")],
        Body::from_stream(chunks),
    )
        .into_response()
}

fn error(status: u16, kind: &str) -> Response {
    let body = json!({"type": "error", "error": {"type": kind, "message": "what the fake says"}});
    (
        StatusCode::from_u16(status).expect("a status"),
        axum::Json(body),
    )
        .into_response()
}

fn event(name: &str, data: &Value) -> Bytes {
    Bytes::from(format!("event: {name}\ndata: {data}\n\n"))
}

fn delta(text: &str) -> Bytes {
    event(
        "content_block_delta",
        &json!({"type": "content_block_delta", "index": 0,
                "delta": {"type": "text_delta", "text": text}}),
    )
}

/// The events that begin every answer: the message, its block of text, and a ping.
fn beginning() -> Vec<Bytes> {
    vec![
        event(
            "message_start",
            &json!({"type": "message_start", "message": {
                "id": "msg_fake", "type": "message", "role": "assistant", "content": [],
                "model": ANSWERING_MODEL, "usage": {"input_tokens": 42, "output_tokens": 1},
            }}),
        ),
        event(
            "content_block_start",
            &json!({"type": "content_block_start", "index": 0,
                    "content_block": {"type": "text", "text": ""}}),
        ),
        event("ping", &json!({"type": "ping"})),
    ]
}

/// The events of an answer, each a chunk of its own.
fn stream(mode: Mode) -> Response {
    let mut events = beginning();
    events.push(delta(DELTAS[0]));
    if mode == Mode::BreakOff {
        events.push(event(
            "error",
            &json!({"type": "error", "error": {"type": "overloaded_error", "message": "busy"}}),
        ));
    } else {
        events.push(delta(DELTAS[1]));
        let stop_reason = match mode {
            Mode::Refuse => "refusal",
            Mode::Cut => "max_tokens",
            _ => "end_turn",
        };
        events.extend([
            event(
                "content_block_stop",
                &json!({"type": "content_block_stop", "index": 0}),
            ),
            event(
                "message_delta",
                &json!({"type": "message_delta", "delta": {"stop_reason": stop_reason},
                        "usage": {"output_tokens": 7}}),
            ),
            event("message_stop", &json!({"type": "message_stop"})),
        ]);
    }
    let chunks = futures_util::stream::iter(events.into_iter().map(Ok::<_, Infallible>));
    (
        [("content-type", "text/event-stream")],
        Body::from_stream(chunks),
    )
        .into_response()
}
