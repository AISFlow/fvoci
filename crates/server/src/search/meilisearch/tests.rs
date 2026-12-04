//! The client of Meilisearch against a Meilisearch that is faked here as little as it
//! takes: what it answers to a request that queues a task, to a look at the task, and to
//! the few others. The whole server against a fuller fake is `tests/api/search_meili.rs`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fvoci_model::{ContainerKind, SearchKind};
use fvoci_store::SearchDocument;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use super::*;
use crate::config::search::{SearchCredentials, SearchEngine};
use crate::search::query::{MATCH_END, MATCH_START};
use crate::search::version::Versions;

/// What the fake does with a task once it was queued, after it said `enqueued` and
/// `processing`.
#[derive(Debug, Clone)]
enum Outcome {
    Succeeds,
    /// Fails with this code, for a task whose body holds `when`; `None` for every task.
    Fails {
        code: &'static str,
        when: Option<&'static str>,
    },
    Canceled,
    /// Fails every task that puts documents, with `batch` for one of more than one
    /// document and with `single` for one by itself.
    FailsBySize {
        batch: &'static str,
        single: &'static str,
    },
    /// Says `processing` for ever.
    Never,
}

#[derive(Default)]
struct State {
    /// `(method, path, authorization, body)` of every request, the first first.
    requests: Vec<(String, String, Option<String>, Value)>,
    /// How many times each task was asked about, and how it ends.
    tasks: HashMap<u64, (usize, Outcome)>,
    next_task: u64,
    /// What every request that is not a task is answered with, if not queued: a status
    /// and a body, by `(method, path)`.
    answers: HashMap<(String, String), (u16, Value)>,
}

struct Fake {
    address: SocketAddr,
    outcome: Arc<Mutex<Outcome>>,
    state: Arc<Mutex<State>>,
    serving: JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

impl Fake {
    async fn start(outcome: Outcome) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let address = listener.local_addr().expect("its address");
        let state = Arc::new(Mutex::new(State::default()));
        let outcome = Arc::new(Mutex::new(outcome));
        let (shared_state, shared_outcome) = (Arc::clone(&state), Arc::clone(&outcome));
        let serving = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (state, outcome) = (Arc::clone(&shared_state), Arc::clone(&shared_outcome));
                tokio::spawn(async move { handle(stream, &state, &outcome).await });
            }
        });
        Self {
            address,
            outcome,
            state,
            serving,
        }
    }

    fn backend(&self, key: &str) -> Meilisearch {
        let server = SearchServer {
            engine: SearchEngine::Meilisearch,
            url: format!("http://{}", self.address),
            credentials: if key.is_empty() {
                SearchCredentials::None
            } else {
                SearchCredentials::Bearer(key.to_owned())
            },
            index: "fvoci".to_owned(),
            ca_file: None,
        };
        Meilisearch::new(&server)
            .expect("a client")
            .with_timings(Timings {
                first_poll: Duration::from_millis(1),
                longest_poll: Duration::from_millis(4),
                give_up_after: Duration::from_millis(300),
            })
    }

    fn answer(&self, method: &str, path: &str, status: u16, body: Value) {
        self.state
            .lock()
            .expect("the state")
            .answers
            .insert((method.to_owned(), path.to_owned()), (status, body));
    }

    fn requests(&self) -> Vec<(String, String)> {
        let state = self.state.lock().expect("the state");
        state
            .requests
            .iter()
            .map(|(method, path, ..)| (method.clone(), path.clone()))
            .collect()
    }

    fn bodies_at(&self, path: &str) -> Vec<Value> {
        let state = self.state.lock().expect("the state");
        state
            .requests
            .iter()
            .filter(|(_, at, ..)| at == path)
            .map(|(.., body)| body.clone())
            .collect()
    }
}

/// The first bytes of `haystack` that are `needle`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// One request of a connection, as HTTP/1.1 writes it: its method, its target, the
/// `Authorization` header and its body.
async fn read_request(stream: &mut TcpStream) -> Option<(String, String, Option<String>, Vec<u8>)> {
    let mut buffer = Vec::new();
    let head_end = loop {
        if let Some(at) = find(&buffer, b"\r\n\r\n") {
            break at;
        }
        let mut chunk = [0_u8; 4096];
        let read = stream
            .read(&mut chunk)
            .await
            .ok()
            .filter(|read| *read > 0)?;
        buffer.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?.to_owned(), first.next()?.to_owned());
    let mut length = 0;
    let mut authorization = None;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().ok()?,
            "authorization" => authorization = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let mut body = buffer[head_end + 4..].to_vec();
    while body.len() < length {
        let mut chunk = [0_u8; 4096];
        let read = stream
            .read(&mut chunk)
            .await
            .ok()
            .filter(|read| *read > 0)?;
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);
    Some((method, target, authorization, body))
}

/// Answers the one request of a connection.
async fn handle(mut stream: TcpStream, state: &Mutex<State>, outcome: &Mutex<Outcome>) {
    let Some((method, path, authorization, body)) = read_request(&mut stream).await else {
        return;
    };
    let (status, json) = answer(state, outcome, &method, &path, authorization, &body);
    let text = json.to_string();
    let response = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

fn error(status: u16, code: &str, message: &str) -> (u16, Value) {
    (
        status,
        json!({"message": message, "code": code, "type": "invalid_request", "link": "x"}),
    )
}

/// What the fake answers to a request: a status and JSON.
fn answer(
    state: &Mutex<State>,
    outcome: &Mutex<Outcome>,
    method: &str,
    path: &str,
    authorization: Option<String>,
    body: &[u8],
) -> (u16, Value) {
    let json: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let documents = json.as_array().map_or(0, Vec::len);
    let mut state = state.lock().expect("the state");
    state
        .requests
        .push((method.to_owned(), path.to_owned(), authorization, json));
    if let Some((status, body)) = state.answers.get(&(method.to_owned(), path.to_owned())) {
        return (*status, body.clone());
    }
    if let Some(uid) = path.strip_prefix("/tasks/") {
        let uid: u64 = uid.parse().expect("a task number");
        let (polls, how) = state.tasks.get_mut(&uid).expect("a task that was queued");
        *polls += 1;
        let status = match (*polls, &*how) {
            (1, _) => "enqueued",
            (2, _) | (_, Outcome::Never) => "processing",
            (_, Outcome::Succeeds) => "succeeded",
            (_, Outcome::Fails { .. } | Outcome::FailsBySize { .. }) => "failed",
            (_, Outcome::Canceled) => "canceled",
        };
        let mut task = json!({"uid": uid, "status": status});
        if let (Outcome::Fails { code, .. }, "failed") = (&*how, status) {
            let kind = if *code == "internal" {
                "internal"
            } else {
                "invalid_request"
            };
            task["error"] = json!({"message": "secret-text of a card", "code": code, "type": kind});
        }
        return (200, task);
    }
    if path.ends_with("/search") || path.contains("/documents/fvoci-index") {
        return error(404, "index_not_found", "no such index");
    }
    // Everything else queues a task.
    let how = match outcome.lock().expect("the outcome").clone() {
        Outcome::Fails {
            code,
            when: Some(when),
        } => {
            if String::from_utf8_lossy(body).contains(when) {
                Outcome::Fails { code, when: None }
            } else {
                Outcome::Succeeds
            }
        }
        Outcome::FailsBySize { batch, single } => Outcome::Fails {
            code: if documents > 1 { batch } else { single },
            when: None,
        },
        other => other,
    };
    let uid = state.next_task;
    state.next_task += 1;
    state.tasks.insert(uid, (0, how));
    (
        202,
        json!({"taskUid": uid, "status": "enqueued", "type": "x"}),
    )
}

fn document(id: &str, title: &str) -> SearchDocument {
    SearchDocument {
        id: id.to_owned(),
        org_id: "o".to_owned(),
        workspace_id: "w".to_owned(),
        container_id: "b".to_owned(),
        container_kind: ContainerKind::Board,
        container_title: "Board".to_owned(),
        kind: SearchKind::Card,
        title: title.to_owned(),
        text: "본문".to_owned(),
        body_end: "본문".len(),
        attachments: Vec::new(),
        number: Some(1),
    }
}

fn puts(titles: &[&str]) -> Vec<Operation> {
    let version = Versions::default().next();
    titles
        .iter()
        .enumerate()
        .map(|(position, title)| Operation::Put {
            document: document(&format!("c{position}"), title),
            version,
        })
        .collect()
}

#[tokio::test]
async fn an_index_is_made_by_its_marker_and_then_its_settings_each_task_waited_for() {
    let fake = Fake::start(Outcome::Succeeds).await;
    fake.backend("secret-key")
        .create_index()
        .await
        .expect("made");
    let requests = fake.requests();
    let shown: Vec<(&str, &str)> = requests
        .iter()
        .map(|(method, path)| (method.as_str(), path.as_str()))
        .collect();
    // Each task is asked about until it has succeeded: enqueued, processing, succeeded.
    assert_eq!(
        shown,
        [
            ("POST", "/indexes/fvoci/documents?primaryKey=id"),
            ("GET", "/tasks/0"),
            ("GET", "/tasks/0"),
            ("GET", "/tasks/0"),
            ("PATCH", "/indexes/fvoci/settings"),
            ("GET", "/tasks/1"),
            ("GET", "/tasks/1"),
            ("GET", "/tasks/1"),
        ]
    );
    let marker = &fake.bodies_at("/indexes/fvoci/documents?primaryKey=id")[0][0];
    assert_eq!(marker["id"], index::MARKER_ID);
    assert_eq!(marker["fvoci_version"], index::VERSION);
    assert!(
        marker["fvoci_uuid"]
            .as_str()
            .is_some_and(|uuid| uuid.len() > 8)
    );
    assert_eq!(
        fake.bodies_at("/indexes/fvoci/settings")[0],
        index::settings()
    );
    let state = fake.state.lock().expect("the state");
    assert!(
        state
            .requests
            .iter()
            .all(|(.., authorization, _)| authorization.as_deref() == Some("Bearer secret-key")),
        "every request, the looks at tasks too, is signed in as a bearer"
    );
}

#[tokio::test]
async fn a_task_that_failed_is_an_error_named_by_its_code_and_never_by_its_text() {
    let fake = Fake::start(Outcome::Fails {
        code: "invalid_settings_typo_tolerance",
        when: None,
    })
    .await;
    let error = fake.backend("").create_index().await.expect_err("failed");
    assert_eq!(
        error,
        ClientError::TaskFailed {
            kind: "invalid_settings_typo_tolerance".to_owned(),
            by_request: true,
        }
    );
    assert!(!error.to_string().contains("secret-text"), "{error}");
    // Nothing was asked after it: the settings are not sent for a marker not made.
    assert_eq!(
        fake.requests().iter().filter(|(m, _)| m == "PATCH").count(),
        0
    );
    *fake.outcome.lock().expect("the outcome") = Outcome::Canceled;
    let error = fake.backend("").create_index().await.expect_err("canceled");
    assert_eq!(
        error,
        ClientError::TaskFailed {
            kind: "task_canceled".to_owned(),
            by_request: false,
        }
    );
}

#[tokio::test]
async fn a_task_that_does_not_finish_is_given_up_and_the_write_is_not_done() {
    let fake = Fake::start(Outcome::Never).await;
    let started = Instant::now();
    let error = fake
        .backend("")
        .write(&puts(&["제목"]))
        .await
        .expect_err("not done in time");
    assert_eq!(error, ClientError::TaskLate);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "given up at the time the timings say"
    );
    assert!(
        fake.requests().iter().filter(|(m, _)| m == "GET").count() > 3,
        "asked about again and again until then"
    );
}

#[tokio::test]
async fn a_batch_that_failed_is_put_one_by_one_and_only_the_refused_document_is_refused() {
    let fake = Fake::start(Outcome::Fails {
        code: "invalid_document_id",
        when: Some("poison"),
    })
    .await;
    let refusals = fake
        .backend("")
        .write(&puts(&["하나", "poison", "셋"]))
        .await
        .expect("written but one");
    assert_eq!(
        refusals,
        [
            None,
            Some(Refused {
                kind: "invalid_document_id".to_owned(),
                holds: None
            }),
            None
        ]
    );
    let posts = fake.bodies_at("/indexes/fvoci/documents");
    assert_eq!(posts.len(), 4, "the batch, and then each by itself");
    assert_eq!(posts[0].as_array().expect("a batch").len(), 3);
    for alone in &posts[1..] {
        assert_eq!(alone.as_array().expect("one").len(), 1);
    }
}

#[tokio::test]
async fn a_task_that_failed_for_the_search_server_and_not_for_a_document_refuses_none() {
    // An internal error of the search server, on a document by itself and on a batch:
    // the whole call fails, and a batch is not tried again one by one.
    let fake = Fake::start(Outcome::Fails {
        code: "internal",
        when: None,
    })
    .await;
    let backend = fake.backend("");
    let internal = ClientError::TaskFailed {
        kind: "internal".to_owned(),
        by_request: false,
    };
    assert_eq!(backend.write(&puts(&["하나"])).await, Err(internal.clone()));
    assert_eq!(
        backend.write(&puts(&["하나", "둘", "셋"])).await,
        Err(internal)
    );
    assert_eq!(
        fake.bodies_at("/indexes/fvoci/documents").len(),
        2,
        "one task for each call, and none for each document"
    );
    // A task that was canceled is no document's fault either.
    *fake.outcome.lock().expect("the outcome") = Outcome::Canceled;
    assert_eq!(
        backend.write(&puts(&["하나"])).await,
        Err(ClientError::TaskFailed {
            kind: "task_canceled".to_owned(),
            by_request: false
        })
    );
}

#[tokio::test]
async fn an_index_that_is_not_there_is_no_document_refused_and_none_is_put_by_itself() {
    let fake = Fake::start(Outcome::Fails {
        code: "index_not_found",
        when: None,
    })
    .await;
    let backend = fake.backend("");
    let lost = ClientError::TaskFailed {
        kind: "index_not_found".to_owned(),
        by_request: true,
    };
    assert!(lost.is_missing_index());
    // A document by itself, and a batch: the whole call fails, and it is the upkeep's
    // to make the index again; a batch is not put again one by one.
    assert_eq!(backend.write(&puts(&["하나"])).await, Err(lost.clone()));
    assert_eq!(
        backend.write(&puts(&["하나", "둘", "셋"])).await,
        Err(lost.clone())
    );
    assert_eq!(
        fake.bodies_at("/indexes/fvoci/documents").len(),
        2,
        "one task for each call, and none for each document"
    );
    // Where only a document put by itself finds it out: the batch failed for a
    // document, and the index was gone by the time the first was put alone. That
    // one is not a refusal of the document, and the others are not put after it.
    fake.state.lock().expect("the state").requests.clear();
    *fake.outcome.lock().expect("the outcome") = Outcome::FailsBySize {
        batch: "invalid_document_id",
        single: "index_not_found",
    };
    assert_eq!(
        backend.write(&puts(&["하나", "둘", "셋"])).await,
        Err(lost),
        "no refusal of a document for what is the index's"
    );
    assert_eq!(
        fake.bodies_at("/indexes/fvoci/documents").len(),
        2,
        "the batch, and the first by itself and no other"
    );
}

/// A card whose body is about `bytes` bytes of short words.
fn big(id: &str, bytes: usize) -> Operation {
    Operation::Put {
        document: SearchDocument {
            text: "word ".repeat(bytes / 5),
            ..document(id, "큰 카드")
        },
        version: Versions::default().next(),
    }
}

#[tokio::test]
async fn documents_are_made_into_requests_of_about_the_most_written_in_their_order() {
    let fake = Fake::start(Outcome::Succeeds).await;
    let operations = [
        big("c0", 7_000_000),
        big("c1", 7_000_000),
        big("c2", 7_000_000),
        Operation::Remove {
            id: "gone".to_owned(),
            version: Versions::default().next(),
        },
    ];
    let refusals = fake.backend("").write(&operations).await.expect("written");
    assert_eq!(refusals, vec![None; 4]);
    let ids = |path: &str| -> Vec<Vec<String>> {
        fake.bodies_at(path)
            .iter()
            .map(|request| {
                request
                    .as_array()
                    .expect("a list")
                    .iter()
                    .map(|document| match document {
                        Value::String(id) => id.clone(),
                        document => document["id"].as_str().expect("an id").to_owned(),
                    })
                    .collect()
            })
            .collect()
    };
    assert_eq!(
        ids("/indexes/fvoci/documents"),
        [vec!["c0", "c1"], vec!["c2"]],
        "two documents fill a request, and the third goes in the next"
    );
    assert_eq!(ids("/indexes/fvoci/documents/delete-batch"), [vec!["gone"]]);
    let order: Vec<String> = fake
        .requests()
        .into_iter()
        .filter(|(method, path)| method == "POST" && path.starts_with("/indexes/fvoci/documents"))
        .map(|(_, path)| path)
        .collect();
    assert_eq!(
        order,
        [
            "/indexes/fvoci/documents",
            "/indexes/fvoci/documents",
            "/indexes/fvoci/documents/delete-batch"
        ],
        "a removal after the puts it was asked after"
    );
}

#[tokio::test]
async fn puts_and_removals_keep_their_order_and_a_removal_is_a_batch_of_identifiers() {
    let fake = Fake::start(Outcome::Succeeds).await;
    let version = Versions::default().next();
    let mut operations = puts(&["a", "b"]);
    operations.push(Operation::Remove {
        id: "gone".to_owned(),
        version,
    });
    operations.extend(puts(&["c"]));
    let refusals = fake.backend("").write(&operations).await.expect("written");
    assert_eq!(refusals, vec![None; 4]);
    let posts: Vec<String> = fake
        .requests()
        .into_iter()
        .filter(|(method, path)| method == "POST" && path.starts_with("/indexes/"))
        .map(|(_, path)| path)
        .collect();
    assert_eq!(
        posts,
        [
            "/indexes/fvoci/documents",
            "/indexes/fvoci/documents/delete-batch",
            "/indexes/fvoci/documents"
        ]
    );
    assert_eq!(
        fake.bodies_at("/indexes/fvoci/documents/delete-batch"),
        [json!(["gone"])]
    );
    let first = &fake.bodies_at("/indexes/fvoci/documents")[0][0];
    assert_eq!(first["body"], "본문");
    assert_eq!(first["org_id"], "o");
}

#[tokio::test]
async fn an_index_that_is_not_there_is_removed_and_one_that_is_there_is_removed_by_a_task() {
    let fake = Fake::start(Outcome::Fails {
        code: "index_not_found",
        when: None,
    })
    .await;
    fake.backend("")
        .delete_index()
        .await
        .expect("nothing to remove");
    *fake.outcome.lock().expect("the outcome") = Outcome::Fails {
        code: "internal",
        when: None,
    };
    let error = fake
        .backend("")
        .delete_index()
        .await
        .expect_err("a real failure");
    assert_eq!(
        error,
        ClientError::TaskFailed {
            kind: "internal".to_owned(),
            by_request: false,
        }
    );
    assert!(!error.is_missing_index());
    assert!(
        ClientError::TaskFailed {
            kind: "index_not_found".to_owned(),
            by_request: true,
        }
        .is_missing_index()
    );
}

#[tokio::test]
async fn an_index_is_ours_by_its_marker_and_no_other_is() {
    let fake = Fake::start(Outcome::Succeeds).await;
    let path = "/indexes/fvoci/documents/fvoci-index";
    let backend = fake.backend("");
    assert_eq!(
        backend.describe_index().await,
        Ok(IndexFound::Absent),
        "an answer of an index that is not there"
    );
    fake.answer(
        "GET",
        path,
        404,
        json!({"code": "document_not_found", "message": "Document `fvoci-index` not found."}),
    );
    assert_eq!(backend.describe_index().await, Ok(IndexFound::Foreign));
    fake.answer(
        "GET",
        path,
        200,
        json!({"id": "fvoci-index", "fvoci_version": 1, "fvoci_uuid": "u-7"}),
    );
    assert_eq!(
        backend.describe_index().await,
        Ok(IndexFound::Ours {
            version: 1,
            uuid: "u-7".to_owned()
        })
    );
    fake.answer("GET", path, 200, json!({"id": "fvoci-index"}));
    assert_eq!(backend.describe_index().await, Ok(IndexFound::Foreign));
    fake.answer(
        "GET",
        path,
        401,
        json!({"code": "invalid_api_key", "message": "The provided API key is invalid."}),
    );
    assert_eq!(
        backend.describe_index().await,
        Err(ClientError::Refused {
            status: 401,
            kind: "invalid_api_key".to_owned()
        })
    );
}

#[tokio::test]
async fn a_search_answers_hits_and_a_missing_index_is_a_refusal_that_says_so() {
    let fake = Fake::start(Outcome::Succeeds).await;
    let backend = fake.backend("");
    let scope = Scope::Workspace {
        org_id: "o",
        workspace_id: "w",
        containers: crate::search::query::Containers::All,
        kind: None,
    };
    let asked = || backend.search(&scope, MatchBy::Text("환불"), 0, 10, Duration::from_secs(2));
    let error = asked().await.expect_err("no index");
    assert!(error.is_missing_index(), "{error}");
    fake.answer(
        "POST",
        "/indexes/fvoci/search",
        200,
        json!({"hits": [
            {"id": "c1", "digest": "d1", "_formatted": {"body": format!("a {MATCH_START}환불{MATCH_END}")}},
            {"id": "c2", "digest": "d2"},
            {"id": "c3", "digest": "d3", "_formatted": {"title": format!("{MATCH_START}환불{MATCH_END}"), "body": "본문"}},
            {"id": "c4", "digest": "d4", "_formatted": {"title": "제목", "body": "본문"}},
        ], "estimatedTotalHits": 4}),
    );
    let hits = asked().await.expect("found");
    assert_eq!(
        hits.iter().map(|hit| hit.id.as_str()).collect::<Vec<_>>(),
        ["c1", "c3"],
        "a document with no mark in its title or body is not one the words found"
    );
    assert_eq!(hits[0].snippet.len(), 2);
    assert_eq!(
        hits[1].snippet.len(),
        1,
        "the body, with nothing of it marked"
    );
    fake.answer(
        "POST",
        "/indexes/fvoci/search",
        200,
        json!({"hits": [{"digest": "x"}]}),
    );
    assert_eq!(asked().await, Err(ClientError::Unreadable));
    fake.answer("POST", "/indexes/fvoci/search", 200, json!({"nothing": 1}));
    assert_eq!(asked().await, Err(ClientError::Unreadable));
    // Words that are no word are not asked of the search server at all.
    let before = fake.requests().len();
    let none = backend
        .search(
            &scope,
            MatchBy::Text(" \"-\" ? ... "),
            0,
            10,
            Duration::from_secs(2),
        )
        .await
        .expect("nothing found");
    assert_eq!(none, Vec::<Hit>::new());
    assert_eq!(fake.requests().len(), before);
}

#[tokio::test]
async fn a_server_that_is_not_there_is_no_answer_and_the_tasks_are_not_asked_about() {
    let fake = Fake::start(Outcome::Succeeds).await;
    let backend = fake.backend("");
    drop(fake);
    // Nothing listens there any more.
    let error = backend
        .write(&puts(&["제목"]))
        .await
        .expect_err("no server");
    assert!(matches!(error, ClientError::Unreachable(_)), "{error}");
    assert!(backend.highest_version().expect("none").is_none());
    backend.refresh().expect("nothing to do");
}
