//! Minimal in-process path-style S3 HTTP server for deterministic tests of S3 call counts,
//! multipart completion extraction, and `.fvoci-ready` cache invalidation.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use fvoci_server::config::S3Config;
use tokio::net::TcpListener;

const BUCKET: &str = "fvoci-fake-bucket";

/// Snapshot of HTTP request counters observed by [`FakeS3`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct S3Counts {
    pub(crate) heads: usize,
    pub(crate) gets: usize,
    /// Bytes of objects sent in answer to the counted `GET`s.
    pub(crate) get_bytes: usize,
    pub(crate) puts: usize,
    pub(crate) deletes: usize,
    pub(crate) ready_puts: usize,
    pub(crate) ready_gets: usize,
    pub(crate) ready_deletes: usize,
}

type PendingUpload = (String, BTreeMap<usize, Vec<u8>>);

#[derive(Default)]
struct Inner {
    objects: Mutex<HashMap<String, Vec<u8>>>,
    uploads: Mutex<HashMap<String, PendingUpload>>,
    next_upload: AtomicUsize,
    failing: AtomicBool,
    stalled: AtomicBool,
    holding: AtomicBool,
    heads: AtomicUsize,
    gets: AtomicUsize,
    get_bytes: AtomicUsize,
    puts: AtomicUsize,
    deletes: AtomicUsize,
    ready_puts: AtomicUsize,
    ready_gets: AtomicUsize,
    ready_deletes: AtomicUsize,
}

/// Running in-process path-style S3 server on `127.0.0.1:<ephemeral>`.
pub(crate) struct FakeS3 {
    endpoint: String,
    inner: Arc<Inner>,
    task: tokio::task::JoinHandle<()>,
}

impl FakeS3 {
    pub(crate) async fn start() -> Self {
        let inner = Arc::new(Inner::default());
        let app = Router::new()
            .route("/{bucket}", any(handle_bucket))
            .route("/{bucket}/{*key}", any(handle_object))
            // A part may be as large as the server's `upload_part_bytes`.
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(Arc::clone(&inner));
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind fake S3 listener");
        let addr = listener.local_addr().expect("fake S3 local addr");
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            endpoint: addr.to_string(),
            inner,
            task,
        }
    }

    /// Returns an [`S3Config`] pointing at this fake S3 server.
    pub(crate) fn config(&self) -> S3Config {
        S3Config {
            access_key_id: "test-key".to_owned(),
            secret_access_key: "test-secret".to_owned(),
            bucket: BUCKET.to_owned(),
            region: "us-east-1".to_owned(),
            endpoint: self.endpoint.clone(),
            https: false,
            ..S3Config::default()
        }
    }

    /// Returns a snapshot of every counted S3 request so far.
    pub(crate) fn counts(&self) -> S3Counts {
        S3Counts {
            heads: self.inner.heads.load(Ordering::SeqCst),
            gets: self.inner.gets.load(Ordering::SeqCst),
            get_bytes: self.inner.get_bytes.load(Ordering::SeqCst),
            puts: self.inner.puts.load(Ordering::SeqCst),
            deletes: self.inner.deletes.load(Ordering::SeqCst),
            ready_puts: self.inner.ready_puts.load(Ordering::SeqCst),
            ready_gets: self.inner.ready_gets.load(Ordering::SeqCst),
            ready_deletes: self.inner.ready_deletes.load(Ordering::SeqCst),
        }
    }

    /// Forces every S3 request to return `403 AccessDenied` immediately (non-retryable by
    /// `object_store`), simulating an operational credential/bucket failure.
    pub(crate) fn fail_requests(&self) {
        self.inner.failing.store(true, Ordering::SeqCst);
    }

    /// Restores normal S3 request handling after [`Self::fail_requests`],
    /// [`Self::stall_requests`] and [`Self::hold_bodies`]: the requests and the bytes
    /// held are answered.
    pub(crate) fn recover_requests(&self) {
        self.inner.failing.store(false, Ordering::SeqCst);
        self.inner.stalled.store(false, Ordering::SeqCst);
        self.inner.holding.store(false, Ordering::SeqCst);
    }

    /// Answers every `GET` of a whole object with its head and the first half of its
    /// bytes, and holds the rest until [`Self::recover_requests`], as a bucket whose
    /// metadata answers while the nodes that hold the data do not.
    pub(crate) fn hold_bodies(&self) {
        self.inner.holding.store(true, Ordering::SeqCst);
    }

    /// Holds every S3 request without an answer, as a bucket that stops answering
    /// does, until [`Self::recover_requests`].
    pub(crate) fn stall_requests(&self) {
        self.inner.stalled.store(true, Ordering::SeqCst);
    }

    /// Replaces the bytes of the object at `key` (after the bucket), as a write past
    /// the server would.
    pub(crate) fn put_object(&self, key: &str, bytes: Vec<u8>) {
        self.inner
            .objects
            .lock()
            .expect("objects lock")
            .insert(key.to_owned(), bytes);
    }
}

/// Waits while requests are held ([`FakeS3::stall_requests`]).
async fn wait_while_stalled(inner: &Inner) {
    while inner.stalled.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The bytes of a whole object while the bucket holds bodies ([`FakeS3::hold_bodies`]):
/// the first half at once, the rest once it holds them no more.
fn held_body(inner: &Arc<Inner>, data: &[u8]) -> axum::body::Body {
    let (first, rest) = data.split_at(data.len() / 2);
    let first = Bytes::copy_from_slice(first);
    let rest = Bytes::copy_from_slice(rest);
    let inner = Arc::clone(inner);
    let rest = async move {
        while inner.holding.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, std::io::Error>(rest)
    };
    axum::body::Body::from_stream(futures_util::StreamExt::chain(
        futures_util::stream::iter([Ok(first)]),
        futures_util::stream::once(rest),
    ))
}

impl Drop for FakeS3 {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn access_denied() -> Response {
    (
        StatusCode::FORBIDDEN,
        [(CONTENT_TYPE, HeaderValue::from_static("application/xml"))],
        "<Error><Code>AccessDenied</Code><Message>injected failure</Message></Error>",
    )
        .into_response()
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(CONTENT_TYPE, HeaderValue::from_static("application/xml"))],
        "<Error><Code>NoSuchKey</Code><Message>missing</Message></Error>",
    )
        .into_response()
}

/// What a `Range` header asks of an object of `total` bytes.
enum AskedRange {
    /// The bytes from the first to the last, both in.
    Bytes(usize, usize),
    /// A range that begins past the object: S3 answers `416`.
    NotSatisfiable,
    /// No range S3 reads: the whole object is sent.
    Whole,
}

fn parse_range_header(header: &str, total: usize) -> AskedRange {
    let Some((start_s, end_s)) = header
        .strip_prefix("bytes=")
        .and_then(|spec| spec.split_once('-'))
    else {
        return AskedRange::Whole;
    };
    let Ok(start) = start_s.parse::<usize>() else {
        return AskedRange::Whole;
    };
    if start >= total {
        return AskedRange::NotSatisfiable;
    }
    let end = if end_s.is_empty() {
        total - 1
    } else {
        match end_s.parse::<usize>() {
            Ok(end) => end.min(total - 1),
            Err(_) => return AskedRange::Whole,
        }
    };
    if end >= start {
        AskedRange::Bytes(start, end)
    } else {
        AskedRange::Whole
    }
}

fn is_ready_key(key: &str) -> bool {
    key.ends_with(".fvoci-ready")
}

async fn handle_bucket(
    State(inner): State<Arc<Inner>>,
    Path(bucket): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    method: axum::http::Method,
    body: Bytes,
) -> Response {
    if bucket != BUCKET {
        return not_found();
    }
    wait_while_stalled(&inner).await;
    if inner.failing.load(Ordering::SeqCst) {
        return access_denied();
    }
    if method == axum::http::Method::POST && query.contains_key("delete") {
        let xml = String::from_utf8_lossy(&body);
        let mut objects = inner.objects.lock().expect("objects lock");
        let mut deleted_xml = String::new();
        let mut rest = xml.as_ref();
        while let Some(start) = rest.find("<Key>") {
            let after_open = &rest[start + 5..];
            let Some(end) = after_open.find("</Key>") else {
                break;
            };
            let key = &after_open[..end];
            if is_ready_key(key) {
                inner.ready_deletes.fetch_add(1, Ordering::SeqCst);
            } else {
                inner.deletes.fetch_add(1, Ordering::SeqCst);
            }
            objects.remove(key);
            deleted_xml.push_str("<Deleted><Key>");
            deleted_xml.push_str(key);
            deleted_xml.push_str("</Key></Deleted>");
            rest = &after_open[end + 6..];
        }
        let response_xml = format!(
            "<DeleteResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">{deleted_xml}</DeleteResult>"
        );
        return (
            StatusCode::OK,
            [(CONTENT_TYPE, HeaderValue::from_static("application/xml"))],
            response_xml,
        )
            .into_response();
    }
    StatusCode::BAD_REQUEST.into_response()
}

async fn handle_object(
    State(inner): State<Arc<Inner>>,
    Path((bucket, key)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    method: axum::http::Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if bucket != BUCKET {
        return not_found();
    }
    if is_ready_key(&key) && method == axum::http::Method::PUT {
        // Counted when asked, also when held or refused.
        inner.ready_puts.fetch_add(1, Ordering::SeqCst);
    }
    wait_while_stalled(&inner).await;
    if inner.failing.load(Ordering::SeqCst) {
        return access_denied();
    }
    match method {
        axum::http::Method::POST => handle_post(&inner, &bucket, &key, &query),
        axum::http::Method::PUT => handle_put(&inner, key, &query, &body),
        axum::http::Method::HEAD => handle_head(&inner, &key),
        axum::http::Method::GET => handle_get(&inner, &key, &headers),
        axum::http::Method::DELETE => handle_delete(&inner, &key, &query),
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

fn handle_post(
    inner: &Inner,
    bucket: &str,
    key: &str,
    query: &HashMap<String, String>,
) -> Response {
    if query.contains_key("uploads") {
        let id = format!(
            "up-{}",
            inner.next_upload.fetch_add(1, Ordering::SeqCst) + 1
        );
        inner
            .uploads
            .lock()
            .expect("uploads lock")
            .insert(id.clone(), (key.to_owned(), BTreeMap::new()));
        let xml = format!(
            "<InitiateMultipartUploadResult><Bucket>{bucket}</Bucket><Key>{key}</Key><UploadId>{id}</UploadId></InitiateMultipartUploadResult>"
        );
        return (
            StatusCode::OK,
            [(CONTENT_TYPE, HeaderValue::from_static("application/xml"))],
            xml,
        )
            .into_response();
    }
    if let Some(upload_id) = query.get("uploadId") {
        let Some((stored_key, parts)) = inner
            .uploads
            .lock()
            .expect("uploads lock")
            .remove(upload_id)
        else {
            return not_found();
        };
        let mut joined = Vec::new();
        for chunk in parts.into_values() {
            joined.extend_from_slice(&chunk);
        }
        inner
            .objects
            .lock()
            .expect("objects lock")
            .insert(stored_key.clone(), joined);
        let xml = format!(
            "<CompleteMultipartUploadResult><Location>/{bucket}/{stored_key}</Location><Bucket>{bucket}</Bucket><Key>{stored_key}</Key><ETag>\"done\"</ETag></CompleteMultipartUploadResult>"
        );
        return (
            StatusCode::OK,
            [(CONTENT_TYPE, HeaderValue::from_static("application/xml"))],
            xml,
        )
            .into_response();
    }
    StatusCode::BAD_REQUEST.into_response()
}

fn handle_put(
    inner: &Inner,
    key: String,
    query: &HashMap<String, String>,
    body: &Bytes,
) -> Response {
    if let (Some(upload_id), Some(part_str)) = (query.get("uploadId"), query.get("partNumber")) {
        let part_num: usize = part_str.parse().unwrap_or(0);
        let mut uploads = inner.uploads.lock().expect("uploads lock");
        let Some((_, parts)) = uploads.get_mut(upload_id) else {
            return not_found();
        };
        parts.insert(part_num, body.to_vec());
        let etag = format!("\"part-{part_num}\"");
        return (
            StatusCode::OK,
            [(ETAG, HeaderValue::from_str(&etag).expect("etag"))],
        )
            .into_response();
    }
    if !is_ready_key(&key) {
        inner.puts.fetch_add(1, Ordering::SeqCst);
    }
    inner
        .objects
        .lock()
        .expect("objects lock")
        .insert(key, body.to_vec());
    (
        StatusCode::OK,
        [(ETAG, HeaderValue::from_static("\"put\""))],
    )
        .into_response()
}

fn handle_head(inner: &Inner, key: &str) -> Response {
    inner.heads.fetch_add(1, Ordering::SeqCst);
    let objects = inner.objects.lock().expect("objects lock");
    let Some(data) = objects.get(key) else {
        return not_found();
    };
    (
        StatusCode::OK,
        [
            (
                CONTENT_LENGTH,
                HeaderValue::from_str(&data.len().to_string()).expect("len"),
            ),
            (ETAG, HeaderValue::from_static("\"obj\"")),
            (
                LAST_MODIFIED,
                HeaderValue::from_static("Wed, 01 Jan 2025 00:00:00 GMT"),
            ),
        ],
    )
        .into_response()
}

fn handle_get(inner: &Arc<Inner>, key: &str, headers: &HeaderMap) -> Response {
    if is_ready_key(key) {
        inner.ready_gets.fetch_add(1, Ordering::SeqCst);
    } else {
        inner.gets.fetch_add(1, Ordering::SeqCst);
    }
    let objects = inner.objects.lock().expect("objects lock");
    let Some(data) = objects.get(key) else {
        return not_found();
    };
    let asked = headers
        .get(RANGE)
        .and_then(|v| v.to_str().ok())
        .map_or(AskedRange::Whole, |range| {
            parse_range_header(range, data.len())
        });
    if let AskedRange::NotSatisfiable = asked {
        return (
            StatusCode::RANGE_NOT_SATISFIABLE,
            [
                (CONTENT_TYPE, HeaderValue::from_static("application/xml")),
                (
                    CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes */{}", data.len())).expect("range"),
                ),
            ],
            "<Error><Code>InvalidRange</Code><Message>The requested range is not satisfiable</Message></Error>",
        )
            .into_response();
    }
    let counted = !is_ready_key(key);
    if let AskedRange::Bytes(start, end) = asked {
        let slice = data[start..=end].to_vec();
        if counted {
            inner.get_bytes.fetch_add(slice.len(), Ordering::SeqCst);
        }
        let content_range = format!("bytes {start}-{end}/{}", data.len());
        return (
            StatusCode::PARTIAL_CONTENT,
            [
                (
                    CONTENT_LENGTH,
                    HeaderValue::from_str(&slice.len().to_string()).expect("len"),
                ),
                (
                    CONTENT_RANGE,
                    HeaderValue::from_str(&content_range).expect("range"),
                ),
                (ETAG, HeaderValue::from_static("\"obj\"")),
                (
                    LAST_MODIFIED,
                    HeaderValue::from_static("Wed, 01 Jan 2025 00:00:00 GMT"),
                ),
            ],
            slice,
        )
            .into_response();
    }
    if counted {
        inner.get_bytes.fetch_add(data.len(), Ordering::SeqCst);
    }
    let body = if inner.holding.load(Ordering::SeqCst) {
        held_body(inner, data)
    } else {
        axum::body::Body::from(data.clone())
    };
    (
        StatusCode::OK,
        [
            (
                CONTENT_LENGTH,
                HeaderValue::from_str(&data.len().to_string()).expect("len"),
            ),
            (ETAG, HeaderValue::from_static("\"obj\"")),
            (
                LAST_MODIFIED,
                HeaderValue::from_static("Wed, 01 Jan 2025 00:00:00 GMT"),
            ),
        ],
        body,
    )
        .into_response()
}

fn handle_delete(inner: &Inner, key: &str, query: &HashMap<String, String>) -> Response {
    if let Some(upload_id) = query.get("uploadId") {
        inner
            .uploads
            .lock()
            .expect("uploads lock")
            .remove(upload_id);
        return StatusCode::NO_CONTENT.into_response();
    }
    if is_ready_key(key) {
        inner.ready_deletes.fetch_add(1, Ordering::SeqCst);
    } else {
        inner.deletes.fetch_add(1, Ordering::SeqCst);
    }
    inner.objects.lock().expect("objects lock").remove(key);
    StatusCode::NO_CONTENT.into_response()
}
