//! A Meilisearch, faked for the tests: the requests the server makes of it, answered as
//! it answers them (the statuses and the codes of its errors as recorded from a real
//! v1.14), over documents kept in memory.
//!
//! What changes something is a task, as it is there: the request is answered with its
//! number, and a look at the task says `enqueued`, then `processing`, then how it ended.
//! A test can make the next tasks fail, make no task end, refuse the documents of one
//! title, take the key away, or make the fake lie with a document a search always
//! finds. A search finds the documents that pass its filter and hold every word asked
//! for, as letters, in their title or body; the filter is read as Meilisearch reads
//! one, and one it does not read is refused as it is.
#![allow(dead_code, reason = "individual tests use different controls")]

use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State as Shared;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use fvoci_server::config::search::SearchSettings;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub(crate) use crate::fake_search::{Recorded, digest};

/// The key the fake takes.
pub(crate) const KEY: &str = "fake-meili-key-0123456789abcdef";

/// The name of the index a server makes unless it is told another.
pub(crate) const INDEX: &str = "fvoci";

/// The document that marks an index as the server's.
pub(crate) const MARKER: &str = "fvoci-index";

#[derive(Debug, Clone, Default)]
struct Index {
    primary_key: String,
    settings: Value,
    documents: BTreeMap<String, Value>,
}

#[derive(Debug, Clone)]
enum Ended {
    Succeeded,
    Failed(String),
}

#[derive(Debug, Clone)]
struct Task {
    /// How many times it was looked at.
    looks: usize,
    ended: Ended,
}

#[derive(Default)]
struct State {
    down: AtomicBool,
    /// Whether no task ever ends: each says `processing` for ever.
    stuck: AtomicBool,
    delay: Mutex<Duration>,
    /// The `Authorization` header a request must carry.
    key: Mutex<Option<String>>,
    /// The codes the next tasks fail with, each task taking one.
    failing: Mutex<VecDeque<String>>,
    /// A document with this title makes a task that adds it fail.
    refused_title: Mutex<Option<String>>,
    indices: Mutex<BTreeMap<String, Index>>,
    tasks: Mutex<Vec<Task>>,
    planted: Mutex<Vec<(String, Value)>>,
    recorded: Mutex<Vec<Recorded>>,
}

pub(crate) struct FakeMeilisearch {
    pub(crate) address: SocketAddr,
    state: Arc<State>,
    serving: JoinHandle<()>,
}

impl Drop for FakeMeilisearch {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

impl FakeMeilisearch {
    pub(crate) async fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a local port is free");
        let address = listener.local_addr().expect("the listener's address");
        let state = Arc::new(State {
            key: Mutex::new(Some(format!("Bearer {KEY}"))),
            ..State::default()
        });
        let router = Router::new()
            .fallback(answer)
            .with_state(Arc::clone(&state));
        let serving = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Self {
            address,
            state,
            serving,
        }
    }

    /// The keys that point a server at the fake, with the key it takes.
    pub(crate) fn settings(&self) -> SearchSettings {
        SearchSettings {
            search_url: format!("http://{}", self.address),
            search_engine: "meilisearch".to_owned(),
            search_api_key: KEY.to_owned(),
            search_requests_per_second: 0,
            upkeep_by_hand: true,
            ..SearchSettings::default()
        }
    }

    pub(crate) fn go_down(&self) {
        self.state.down.store(true, Ordering::SeqCst);
    }

    pub(crate) fn come_up(&self) {
        self.state.down.store(false, Ordering::SeqCst);
    }

    /// Makes every task from now on stay `processing`.
    pub(crate) fn never_finish(&self) {
        self.state.stuck.store(true, Ordering::SeqCst);
    }

    pub(crate) fn set_delay(&self, delay: Duration) {
        *self.state.delay.lock().expect("the delay") = delay;
    }

    /// Takes only requests that carry this `Authorization` header.
    pub(crate) fn require_authorization(&self, header: &str) {
        *self.state.key.lock().expect("the key") = Some(header.to_owned());
    }

    /// Fails the next `count` tasks with the error `code`: they change nothing.
    pub(crate) fn fail_tasks(&self, count: usize, code: &str) {
        let mut failing = self.state.failing.lock().expect("the failing tasks");
        failing.extend(std::iter::repeat_n(code.to_owned(), count));
    }

    /// Makes every task that adds a document of this title fail, with
    /// `invalid_document_id`, and add none.
    pub(crate) fn refuse_title(&self, title: &str) {
        *self.state.refused_title.lock().expect("the title") = Some(title.to_owned());
    }

    /// Removes an index behind the server's back, as an operator might.
    pub(crate) fn remove_index(&self, name: &str) {
        self.state.indices.lock().expect("the indices").remove(name);
    }

    /// Answers every search with this document first, whatever the search asked for.
    pub(crate) fn plant(&self, id: &str, document: Value) {
        let mut planted = self.state.planted.lock().expect("the planted documents");
        planted.push((id.to_owned(), document));
    }

    /// The documents of an index, by identifier, but for the marker; none if there is no
    /// such index.
    pub(crate) fn documents(&self, name: &str) -> BTreeMap<String, Value> {
        let indices = self.state.indices.lock().expect("the indices");
        indices.get(name).map_or_default(|index| {
            index
                .documents
                .iter()
                .filter(|(id, _)| id.as_str() != MARKER)
                .map(|(id, document)| (id.clone(), document.clone()))
                .collect()
        })
    }

    /// The document that marks the index, if it is there.
    pub(crate) fn marker(&self, name: &str) -> Option<Value> {
        let indices = self.state.indices.lock().expect("the indices");
        indices.get(name)?.documents.get(MARKER).cloned()
    }

    /// What the index was set up with, and the primary key it was made with.
    pub(crate) fn settings_of(&self, name: &str) -> Option<(Value, String)> {
        let indices = self.state.indices.lock().expect("the indices");
        let index = indices.get(name)?;
        Some((index.settings.clone(), index.primary_key.clone()))
    }

    /// Every request so far, the first first.
    pub(crate) fn recorded(&self) -> Vec<Recorded> {
        self.state.recorded.lock().expect("the requests").clone()
    }

    /// The requests so far that are not looks at a task.
    pub(crate) fn changes(&self) -> Vec<Recorded> {
        self.recorded()
            .into_iter()
            .filter(|request| !request.path.starts_with("/tasks/"))
            .collect()
    }

    /// The searches the fake was sent.
    pub(crate) fn searches(&self) -> Vec<Recorded> {
        self.recorded()
            .into_iter()
            .filter(|request| request.path.ends_with("/search"))
            .collect()
    }
}

/// An answer that refuses, in the shape Meilisearch refuses in.
fn refusal(status: StatusCode, code: &str, message: &str) -> Response {
    let body = json!({"message": message, "code": code, "type": "invalid_request", "link": "x"});
    (status, axum::Json(body)).into_response()
}

fn no_such_index(name: &str) -> Response {
    refusal(
        StatusCode::NOT_FOUND,
        "index_not_found",
        &format!("Index `{name}` not found."),
    )
}

/// The answer to a request that queued a task that ended as `ended`.
fn queued(state: &State, ended: Ended) -> Response {
    let mut tasks = state.tasks.lock().expect("the tasks");
    tasks.push(Task { looks: 0, ended });
    let uid = tasks.len() - 1;
    (
        StatusCode::ACCEPTED,
        axum::Json(json!({"taskUid": uid, "status": "enqueued", "type": "x", "indexUid": "x"})),
    )
        .into_response()
}

fn look_at(state: &State, uid: &str) -> Response {
    let mut tasks = state.tasks.lock().expect("the tasks");
    let Some(task) = uid.parse::<usize>().ok().and_then(|uid| tasks.get_mut(uid)) else {
        return refusal(StatusCode::NOT_FOUND, "task_not_found", "Task not found.");
    };
    task.looks += 1;
    let mut seen = json!({"uid": uid});
    seen["status"] = match (task.looks, &task.ended) {
        (1, _) => json!("enqueued"),
        (2, _) => json!("processing"),
        _ if state.stuck.load(Ordering::SeqCst) => json!("processing"),
        (_, Ended::Succeeded) => json!("succeeded"),
        (_, Ended::Failed(code)) => {
            // An internal error is of its own type; what a task is refused for is not.
            let kind = if code == "internal" {
                "internal"
            } else {
                "invalid_request"
            };
            seen["error"] = json!({"message": "secret-text of a card", "code": code, "type": kind});
            json!("failed")
        }
    };
    axum::Json(seen).into_response()
}

async fn answer(
    Shared(state): Shared<Arc<State>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri
        .path_and_query()
        .map_or(String::new(), |at| at.as_str().to_owned());
    let authorization = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let json: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    state.recorded.lock().expect("the requests").push(Recorded {
        method: method.to_string(),
        path: path.clone(),
        authorization: authorization.clone(),
        body: json.clone(),
    });
    let delay = *state.delay.lock().expect("the delay");
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    if state.down.load(Ordering::SeqCst) {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "internal", "unavailable");
    }
    let wanted = state.key.lock().expect("the key").clone();
    if wanted.is_some() && wanted != authorization {
        return refusal(
            StatusCode::UNAUTHORIZED,
            "invalid_api_key",
            "The provided API key is invalid.",
        );
    }
    let (route, query) = path.split_once('?').unwrap_or((path.as_str(), ""));
    let segments: Vec<&str> = route.split('/').filter(|part| !part.is_empty()).collect();
    match (method.as_str(), segments.as_slice()) {
        ("GET", ["tasks", uid]) => look_at(&state, uid),
        ("GET", ["indexes", name, "documents", id]) => document_of(&state, name, id),
        ("POST", ["indexes", name, "documents"]) => add(&state, name, query, &json),
        ("POST", ["indexes", name, "documents", "delete-batch"]) => {
            change(&state, name, |index| remove_ids(index, &json))
        }
        ("POST", ["indexes", name, "documents", "delete"]) => {
            let filter = json["filter"].as_str().unwrap_or_default().to_owned();
            change(&state, name, |index| remove_filtered(index, &filter))
        }
        ("PATCH", ["indexes", name, "settings"]) => change(&state, name, |index| {
            index.settings = json.clone();
            Ended::Succeeded
        }),
        ("DELETE", ["indexes", name]) => {
            let removed = state.indices.lock().expect("the indices").remove(*name);
            let ended = match removed {
                Some(_) => Ended::Succeeded,
                None => Ended::Failed("index_not_found".to_owned()),
            };
            queued(&state, ended)
        }
        ("POST", ["indexes", name, "search"]) => search(&state, name, &json),
        _ => refusal(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the fake Meilisearch knows no such request",
        ),
    }
}

/// The task a request queues: it fails if a test said the next one does, and if not
/// does `how` to the index; an index that is not there fails it.
fn change(state: &State, name: &str, how: impl FnOnce(&mut Index) -> Ended) -> Response {
    if let Some(code) = state.failing.lock().expect("the failing tasks").pop_front() {
        return queued(state, Ended::Failed(code));
    }
    let mut indices = state.indices.lock().expect("the indices");
    let ended = match indices.get_mut(name) {
        Some(index) => how(index),
        None => Ended::Failed("index_not_found".to_owned()),
    };
    drop(indices);
    queued(state, ended)
}

fn add(state: &State, name: &str, query: &str, documents: &Value) -> Response {
    if let Some(code) = state.failing.lock().expect("the failing tasks").pop_front() {
        return queued(state, Ended::Failed(code));
    }
    let Some(documents) = documents.as_array() else {
        return refusal(
            StatusCode::BAD_REQUEST,
            "invalid_content_type",
            "an array of documents is wanted",
        );
    };
    let refused = state.refused_title.lock().expect("the title").clone();
    if documents
        .iter()
        .any(|document| refused.is_some() && document["title"].as_str() == refused.as_deref())
    {
        return queued(state, Ended::Failed("invalid_document_id".to_owned()));
    }
    let mut indices = state.indices.lock().expect("the indices");
    if !indices.contains_key(name) {
        let primary_key = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("primaryKey="))
            .unwrap_or("id")
            .to_owned();
        indices.insert(
            name.to_owned(),
            Index {
                primary_key,
                ..Index::default()
            },
        );
    }
    let index = indices.get_mut(name).expect("the index was just made");
    for document in documents {
        if let Some(id) = document[index.primary_key.as_str()].as_str() {
            index.documents.insert(id.to_owned(), document.clone());
        }
    }
    drop(indices);
    queued(state, Ended::Succeeded)
}

fn remove_ids(index: &mut Index, ids: &Value) -> Ended {
    for id in ids
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        index.documents.remove(id);
    }
    Ended::Succeeded
}

fn remove_filtered(index: &mut Index, filter: &str) -> Ended {
    match parse(filter, &filterable(index)) {
        Ok(conditions) => {
            index
                .documents
                .retain(|_, document| !passes(document, &conditions));
            Ended::Succeeded
        }
        Err(_) => Ended::Failed("invalid_document_filter".to_owned()),
    }
}

fn document_of(state: &State, name: &str, id: &str) -> Response {
    let indices = state.indices.lock().expect("the indices");
    let Some(index) = indices.get(name) else {
        return no_such_index(name);
    };
    match index.documents.get(id) {
        Some(document) => axum::Json(document.clone()).into_response(),
        None => refusal(
            StatusCode::NOT_FOUND,
            "document_not_found",
            &format!("Document `{id}` not found."),
        ),
    }
}

/// The attributes the index can be filtered by.
fn filterable(index: &Index) -> Vec<String> {
    index.settings["filterableAttributes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect()
}

/// One condition of a filter: the attribute is one of these values.
struct Condition {
    attribute: String,
    any_of: Vec<Value>,
}

/// Reads a filter as Meilisearch does: conditions of `=` and `IN [..]` over attributes
/// that can be filtered by, each value a number or a string in double quotes, joined by
/// `AND`. Anything else is an error, as it is there.
fn parse(filter: &str, filterable: &[String]) -> Result<Vec<Condition>, String> {
    let chars: Vec<char> = filter.chars().collect();
    let mut at = 0;
    let mut conditions = Vec::new();
    loop {
        skip(&chars, &mut at);
        let start = at;
        while at < chars.len() && (chars[at].is_ascii_alphanumeric() || chars[at] == '_') {
            at += 1;
        }
        let attribute: String = chars[start..at].iter().collect();
        if attribute.is_empty() || !filterable.contains(&attribute) {
            return Err(format!("`{attribute}` is no attribute to filter by"));
        }
        skip(&chars, &mut at);
        let any_of = if chars.get(at) == Some(&'=') {
            at += 1;
            skip(&chars, &mut at);
            vec![value(&chars, &mut at)?]
        } else if chars[at..].starts_with(&['I', 'N']) {
            at += 2;
            skip(&chars, &mut at);
            if chars.get(at) != Some(&'[') {
                return Err("a list is wanted".to_owned());
            }
            at += 1;
            let mut values = Vec::new();
            loop {
                skip(&chars, &mut at);
                if chars.get(at) == Some(&']') {
                    at += 1;
                    break;
                }
                values.push(value(&chars, &mut at)?);
                skip(&chars, &mut at);
                match chars.get(at) {
                    Some(',') => at += 1,
                    Some(']') => {}
                    _ => return Err("a comma or a bracket is wanted".to_owned()),
                }
            }
            values
        } else {
            return Err("`=` or `IN` is wanted".to_owned());
        };
        conditions.push(Condition { attribute, any_of });
        skip(&chars, &mut at);
        if at == chars.len() {
            return Ok(conditions);
        }
        if !chars[at..].starts_with(&['A', 'N', 'D']) {
            return Err("`AND` or the end is wanted".to_owned());
        }
        at += 3;
    }
}

fn skip(chars: &[char], at: &mut usize) {
    while *at < chars.len() && chars[*at].is_whitespace() {
        *at += 1;
    }
}

/// A value: a string in double quotes, in which a backslash takes the next character as
/// it is, or a whole number.
fn value(chars: &[char], at: &mut usize) -> Result<Value, String> {
    if chars.get(*at) == Some(&'"') {
        *at += 1;
        let mut text = String::new();
        loop {
            match chars.get(*at) {
                None => return Err("a string is not closed".to_owned()),
                Some('"') => {
                    *at += 1;
                    return Ok(Value::String(text));
                }
                Some('\\') => {
                    *at += 1;
                    match chars.get(*at) {
                        Some(&c @ ('"' | '\\')) => text.push(c),
                        _ => return Err("an escape of nothing that needs one".to_owned()),
                    }
                    *at += 1;
                }
                Some(&c) => {
                    text.push(c);
                    *at += 1;
                }
            }
        }
    }
    let start = *at;
    while *at < chars.len() && chars[*at].is_ascii_digit() {
        *at += 1;
    }
    let digits: String = chars[start..*at].iter().collect();
    digits
        .parse::<i64>()
        .map(Value::from)
        .map_err(|_| "a value is wanted".to_owned())
}

fn passes(document: &Value, conditions: &[Condition]) -> bool {
    conditions.iter().all(|condition| {
        condition
            .any_of
            .contains(&document[condition.attribute.as_str()])
    })
}

/// The body of a document with every place a word is found marked.
fn marked(body: &str, words: &[String], start: &str, end: &str) -> String {
    let chars: Vec<char> = body.chars().collect();
    let lowered: Vec<char> = body
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let mut matched = vec![false; chars.len()];
    for word in words {
        let word: Vec<char> = word
            .chars()
            .map(|c| c.to_lowercase().next().unwrap_or(c))
            .collect();
        if word.is_empty() {
            continue;
        }
        for at in 0..lowered.len().saturating_sub(word.len() - 1) {
            if lowered[at..].starts_with(&word) {
                matched[at..at + word.len()].fill(true);
            }
        }
    }
    let mut text = String::new();
    let mut inside = false;
    for (c, &is) in chars.iter().zip(&matched) {
        if is != inside {
            text.push_str(if is { start } else { end });
            inside = is;
        }
        text.push(*c);
    }
    if inside {
        text.push_str(end);
    }
    text
}

fn search(state: &State, name: &str, request: &Value) -> Response {
    let indices = state.indices.lock().expect("the indices");
    let Some(index) = indices.get(name) else {
        return no_such_index(name);
    };
    let filter = request["filter"].as_str().unwrap_or_default();
    let conditions = match parse(filter, &filterable(index)) {
        Ok(conditions) => conditions,
        Err(reason) => {
            return refusal(StatusCode::BAD_REQUEST, "invalid_search_filter", &reason);
        }
    };
    let words: Vec<String> = request["q"]
        .as_str()
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let (start, end) = (
        request["highlightPreTag"].as_str().unwrap_or("<em>"),
        request["highlightPostTag"].as_str().unwrap_or("</em>"),
    );
    let highlighted: Vec<&str> = request["attributesToHighlight"]
        .as_array()
        .map_or_default(|attributes| attributes.iter().filter_map(Value::as_str).collect());
    let mut found: Vec<&Value> = index
        .documents
        .values()
        .filter(|document| document["id"] != MARKER && passes(document, &conditions))
        .filter(|document| {
            let text = format!(
                "{} {}",
                document["title"].as_str().unwrap_or_default(),
                document["body"].as_str().unwrap_or_default()
            )
            .to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        })
        .collect();
    if request["sort"].is_array() {
        found.sort_by_key(|document| {
            (
                std::cmp::Reverse(document["sent"].as_i64()),
                document["container_id"].as_str().map(str::to_owned),
            )
        });
    }
    let planted = state.planted.lock().expect("the planted documents").clone();
    let planted = planted.iter().map(|(_, document)| document);
    let hits: Vec<Value> = planted
        .chain(found)
        .skip(
            request["offset"]
                .as_u64()
                .unwrap_or(0)
                .try_into()
                .unwrap_or(0),
        )
        .take(
            request["limit"]
                .as_u64()
                .unwrap_or(20)
                .try_into()
                .unwrap_or(20),
        )
        .map(|document| {
            let mut hit = json!({"id": document["id"], "digest": document["digest"]});
            if !highlighted.is_empty() {
                let mut formatted = serde_json::Map::new();
                for attribute in &highlighted {
                    let text = document[*attribute].as_str().unwrap_or_default();
                    formatted.insert(
                        (*attribute).to_owned(),
                        json!(marked(text, &words, start, end)),
                    );
                }
                hit["_formatted"] = Value::Object(formatted);
            }
            hit
        })
        .collect();
    axum::Json(json!({"hits": hits, "query": request["q"], "estimatedTotalHits": hits.len()}))
        .into_response()
}

/// A document as the server sends one, of a card with this title and text.
pub(crate) fn document(
    id: &str,
    org_id: &str,
    workspace_id: &str,
    container_id: &str,
    title: &str,
    text: &str,
) -> Value {
    json!({
        "id": id, "sent": 1, "org_id": org_id, "workspace_id": workspace_id,
        "container_id": container_id, "kind": "card", "digest": digest(title, text),
        "title": title, "body": text,
    })
}
