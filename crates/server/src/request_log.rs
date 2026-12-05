//! The request log and the containment of handler panics.

use std::net::SocketAddr;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{CONTENT_ENCODING, CONTENT_LENGTH};
use axum::http::{HeaderMap, HeaderValue, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use futures_util::FutureExt as _;
use percent_encoding::percent_decode_str;
use tracing::Instrument as _;
use uuid::Uuid;

use crate::client_address::{self, ClientAddress};
use crate::config::TrustedProxies;
use crate::connection::Connection;
use crate::error::{AppError, PROBLEMS_PATH};
use crate::error_response::ReportedError;

/// The response header that carries the identifier of the request.
const X_REQUEST_ID: &str = "x-request-id";

/// Where a connection comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peer {
    /// A TCP connection from this address.
    Tcp(SocketAddr),
    /// A connection through the administration socket.
    Unix,
}

impl Peer {
    /// Where the connection of a request comes from, if the server said
    /// ([`Connection`]).
    pub(crate) fn of(request: &Request) -> Option<Self> {
        request
            .extensions()
            .get::<ConnectInfo<Connection>>()
            .map(|ConnectInfo(connection)| connection.peer)
    }
}

/// What the request log knows of how the server is served.
#[derive(Debug, Default)]
pub(crate) struct Served {
    /// The reverse proxies whose word about the client's address is taken.
    pub(crate) proxies: TrustedProxies,
    /// The path everything is served under; empty at the root of the host.
    pub(crate) base_path: String,
}

/// Returns the client of a request: its address, also behind the reverse proxies the
/// configuration trusts, and how the log shows it.
fn client_of(
    proxies: &TrustedProxies,
    headers: &HeaderMap,
    peer: Option<Peer>,
) -> (ClientAddress, String) {
    match peer {
        Some(Peer::Tcp(peer)) => {
            let address = client_address::client_of(proxies, peer.ip(), headers);
            (ClientAddress(Some(address)), address.to_string())
        }
        Some(Peer::Unix) => (ClientAddress(None), "unix socket".to_owned()),
        None => (ClientAddress(None), "unknown".to_owned()),
    }
}

/// The paths of the probes a deployment sends every few seconds, under the base path:
/// their request lines are `DEBUG` while they answer below 400.
const PROBE_PATHS: [&str; 1] = ["/api/v1/ready"];

/// Logs every request: method, path, status, duration, client address and the
/// identifier it gave the request, inside the span `request` that every log line of the
/// request carries: its `request_id`, and its `org_id` once
/// [`App::note_organization`](crate::app::App::note_organization) knows.
///
/// The identifier is a random one of this server's making. It goes into the span,
/// into the `x-request-id` response header and into the body of an error answer (its
/// `requestId`, and its `instance` as a URN), so that what a user reports can be found
/// in the log. The `type` of an error answer gets the path the server is served under
/// before it, so that it is the address of the page about it. An identifier the client
/// sends is not taken over: it would let a client write into the log.
///
/// The query string is left out because it can carry the read token of a shared board,
/// and no header is logged, so neither are the session token and the cookies. A probe
/// that is answered ([`PROBE_PATHS`]) is logged at `DEBUG`; one refused stays `INFO`
/// and one that fails is a `WARN`, so that an outage the probe sees is seen.
pub(crate) async fn log_request(
    State(served): State<Arc<Served>>,
    mut request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let request_id = Uuid::now_v7();
    // At `ERROR`, the level no filter that writes anything leaves out: a span only
    // carries its fields to the lines inside it, and a log of warnings alone still says
    // which request each of its lines is of.
    let span = tracing::error_span!("request", %request_id, org_id = tracing::field::Empty);
    let method = request.method().clone();
    let probe = method == Method::GET
        && request
            .uri()
            .path()
            .strip_prefix(served.base_path.as_str())
            .is_some_and(|path| PROBE_PATHS.contains(&path));
    let path = logged_path(request.uri().path());
    let peer = Peer::of(&request);
    let (address, client) = client_of(&served.proxies, request.headers(), peer);
    // For the handlers that count by where a request comes from: the same address the
    // log shows.
    request.extensions_mut().insert(address);

    let response = next.run(request).instrument(span.clone()).await;
    let response = identify(response, &request_id.to_string(), &served.base_path);

    // Whole microseconds, shown as milliseconds.
    let duration_ms = (started.elapsed().as_secs_f64() * 1_000_000.0).round() / 1000.0;
    let status = response.status().as_u16();
    macro_rules! line {
        ($level:ident) => {
            tracing::$level!(%method, path, status, duration_ms, client, "request")
        };
    }
    span.in_scope(|| match (probe, status) {
        (true, ..400) => line!(debug),
        (true, 500..) => line!(warn),
        _ => line!(info),
    });
    response
}

/// Puts the identifier of the request on its response: into the header, and into the
/// body if the response is an error of this server's own format, whose `type` is made
/// the address of its page under `base_path`.
fn identify(mut response: Response, request_id: &str, base_path: &str) -> Response {
    if let Some(ReportedError(mut body)) = response.extensions_mut().remove::<ReportedError>() {
        if body.problem_type.starts_with(PROBLEMS_PATH) {
            body.problem_type.insert_str(0, base_path);
        }
        body.instance = Some(format!("urn:uuid:{request_id}"));
        body.request_id = Some(request_id.to_owned());
        // An error body is a handful of strings; serializing it cannot fail.
        if let Ok(bytes) = serde_json::to_vec(&body) {
            let (mut parts, _) = response.into_parts();
            parts.headers.remove(CONTENT_LENGTH);
            // The body is written anew, as it is: an encoding of the one before is gone.
            parts.headers.remove(CONTENT_ENCODING);
            response = Response::from_parts(parts, Body::from(bytes));
        }
        // Kept, as sent, for the measurement of the requests, which counts problems.
        response.extensions_mut().insert(ReportedError(body));
    }
    if let Ok(value) = HeaderValue::from_str(request_id) {
        response.headers_mut().insert(X_REQUEST_ID, value);
    }
    response
}

/// The parts of an address followed by a path-embedded secret token, under whatever base
/// path the server is served at: `invite` for invitations, `calendar` for live `.ics`
/// subscription feeds, `forms` for the public intake forms (`/forms/<token>`,
/// `/api/v1/forms/<token>/submit`). What follows any of them is a credential and is
/// left out of request logs; an organization's own form addresses
/// (`…/boards/<id>/forms/<id>`) lose their form's identifier with it.
const SECRET_PATH_SEGMENTS: [&[u8]; 3] = [b"invite", b"calendar", b"forms"];

/// The path of a request as the log has it: addresses whose next segment carries a
/// credential (`/invite/<token>`, `/api/v1/calendar/<token>.ics`) have what follows left
/// out of the log.
///
/// Each segment is read once its percent-escapes are undone (`/%69nvite/…` is `/invite/…`),
/// in any letter case: an address redacted once too often loses what follows in the log,
/// and no more.
fn logged_path(path: &str) -> String {
    let mut start = 0;
    for part in path.split('/') {
        let end = start + part.len();
        if end < path.len() {
            let decoded: Vec<u8> = percent_decode_str(part).collect();
            if SECRET_PATH_SEGMENTS
                .iter()
                .any(|segment| decoded.eq_ignore_ascii_case(segment))
            {
                let page = path.get(..end).unwrap_or(path);
                return format!("{page}/<token>");
            }
        }
        start = end + 1;
    }
    path.to_owned()
}

/// Answers with the standard 500 when a handler panics, instead of dropping the
/// connection.
pub(crate) async fn contain_panics(request: Request, next: Next) -> Response {
    let path = logged_path(request.uri().path());
    match AssertUnwindSafe(next.run(request)).catch_unwind().await {
        Ok(response) => response,
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("a panic without a message");
            tracing::error!(panic = message, path, "http handler panic");
            AppError::internal("http handler panic").into_response()
        }
    }
}

#[cfg(test)]
mod tests;
