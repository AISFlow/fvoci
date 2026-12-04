//! The AI assistant of a workspace: whether its members may use it, and what it
//! suggests about a card, a wiki page, or a course unit (including self-check `quiz`).
//!
//! Both routes take a session alone, and enter the workspace through the wall of the
//! shared containers ([`InShared`]): a diary is not there to them, nor an entry of one,
//! whatever the identifiers of a request say. No personal API token gets through that
//! wall (it is no `Wall`, and `Delegated` of it does not compile).

use std::convert::Infallible;

use axum::body::{Body, Bytes};
use axum::http::header::{ACCEPT, CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse as _, Response};
use fvoci_model::{AiAssistRequest, AiAssistResult, AiStatus};
use serde_json::json;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::contract::params::MemberWorkspaceId;
use super::contract::tag;
use super::workspace::InShared;
use super::{ApiResult, decode_object, json_response};
use crate::app::{App, Assisting, Suggesting};
use crate::error::AppError;

/// The media type of a stream of server-sent events.
const EVENT_STREAM: &str = "text/event-stream";

/// A comment of a stream, sent for each ping of the provider and after a quiet of
/// [`Assisting::keep_alive`]: no event to a client, but bytes that tell a proxy in front
/// the stream is still there while the model thinks.
const PING: &[u8] = b": ping\n\n";

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(handle_get_ai_status))
        .routes(routes!(handle_ai_assist))
}

/// Whether the AI assistant is available
///
/// Whether the members of the workspace's organization may ask the AI assistant: its
/// administrators turned it on, and there is a key to use (the organization's own, or
/// the server operator's). Never in a user's own space. A client shows the assistant
/// where this is true, and never on a diary. A guest of the workspace, who is let onto
/// some of its boards alone, is not answered: the workspace is not there for them.
#[utoipa::path(
    get,
    path = "/w/{workspaceId}/ai",
    operation_id = "getAiStatus",
    tag = tag::AI,
    params(MemberWorkspaceId),
    responses((status = 200, description = "Whether the assistant is available.", body = AiStatus)),
)]
async fn handle_get_ai_status(InShared(ws): InShared) -> ApiResult {
    let ws = ws.require_no_guest()?;
    let status = ws.app.ai_status(ws.kind).await?;
    Ok(json_response(&status))
}

/// Ask the AI assistant about a card, a page, or a course unit
///
/// Sends the title and the plain text of the body (mentions and references left out, up
/// to 60,000 characters together) of a card of a board, a page of a wiki, or a unit of a
/// course that the user reads, together with the extracted text of files currently
/// attached to the block (up to 24 KiB UTF-8, unless `includeAttachments` is `false`),
/// and what is asked (`action`, and `prompt`, the user's own words), to the provider of
/// the organization's assistant, and answers with its suggestion. The `quiz` action is
/// available for course units alone (400 at `action` for a card or a page). Nothing of
/// the block is changed: the user takes the suggestion, or leaves it. A guest of the
/// workspace is not answered, as the workspace is not there for them (404). A block of
/// another container, a block that is no card, page, or course unit, and anything of a
/// diary (including its attachments) are not found (404), and nothing is sent; who may
/// see a container but not read it is refused (403). Then the organization's settings are
/// asked: the assistant turned off is 403 (`ai_disabled`), no key to use 503
/// (`ai_not_configured`), a key that does not open 503 (`ai_key_unreadable`). Then a
/// block to be rewritten whole (`improve`) whose title and body together run past the
/// 60,000 characters the assistant is given is refused (400, at `blockId`, `too_long`):
/// the title takes its share first, so a long title leaves the body less, and a body that
/// does not fit in what is left is cut, and the rewrite of a cut document could not
/// replace the body. A summary, checklist, or quiz of it is answered. Then the hourly
/// limits, 429 (`ai_rate_limited`) with `Retry-After`. A provider that does not take the
/// request is 503 (`ai_unavailable`), a model that declines is 409 (`ai_refused`).
///
/// With `Accept: text/event-stream` the answer streams as server-sent events: `delta`
/// events whose data is `{"text": …}`, the text that follows, then one `done` event
/// whose data is the `AiAssistResult` (`truncated` true for an answer that stopped at its
/// length limit: a beginning, and no rewrite to put in place of the body). A comment
/// (`: ping`) comes whenever nothing else did for 15 seconds, as while the model thinks.
/// A stream that breaks off ends with an `error`
/// event whose data is `{"status": …, "reason": …}` (`ai_unavailable`, `ai_refused`),
/// and what came before it is not to be used. Otherwise the answer is the
/// `AiAssistResult` as JSON, once it is whole.
#[utoipa::path(
    post,
    path = "/w/{workspaceId}/ai/assist",
    operation_id = "aiAssist",
    tag = tag::AI,
    params(MemberWorkspaceId),
    request_body = AiAssistRequest,
    responses((
        status = 200,
        description = "The suggestion: whole as JSON, or streamed as server-sent events.",
        content(
            (AiAssistResult = "application/json"),
            (String = "text/event-stream"),
        ),
    )),
)]
async fn handle_ai_assist(InShared(ws): InShared, headers: HeaderMap, body: Bytes) -> ApiResult {
    let ws = ws.require_no_guest()?;
    let request: AiAssistRequest = decode_object(&body)?;
    let assisting = ws
        .app
        .ai_assist(&ws.caller.user_id, ws.kind, &request)
        .await?;
    if wants_events(&headers) {
        return Ok(event_stream(assisting));
    }
    Ok(json_response(&assisting.whole().await?))
}

/// Whether the request asks for server-sent events.
fn wants_events(headers: &HeaderMap) -> bool {
    headers
        .get_all(ACCEPT)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|item| {
            item.split(';')
                .next()
                .is_some_and(|media| media.trim().eq_ignore_ascii_case(EVENT_STREAM))
        })
}

/// One server-sent event: its name, and its data on one line (JSON has no raw line
/// break).
fn event(name: &str, data: &serde_json::Value) -> Bytes {
    Bytes::from(format!("event: {name}\ndata: {data}\n\n"))
}

/// The `error` event of a stream that broke off.
fn error_event(error: &AppError) -> Bytes {
    event(
        "error",
        &json!({
            "status": error.kind().status(),
            "reason": error.reason().map(crate::error::Reason::as_str),
        }),
    )
}

/// The answer as a stream of server-sent events, ending after `done` or `error`. A
/// comment is sent for each ping of the provider, and whenever nothing was sent for
/// [`Assisting::keep_alive`]: a model that thinks sends no text for a while.
fn event_stream(assisting: Assisting) -> Response {
    let stream = futures_util::stream::unfold(Some(assisting), |state| async move {
        let mut assisting = state?;
        let quiet = assisting.keep_alive();
        // `next` is cancel-safe: a piece that was not ready is read the next time.
        let (bytes, next) = match tokio::time::timeout(quiet, assisting.next()).await {
            Err(_) | Ok(Ok(Some(Suggesting::Ping))) => (Bytes::from_static(PING), Some(assisting)),
            Ok(Ok(Some(Suggesting::Text(text)))) => {
                (event("delta", &json!({ "text": text })), Some(assisting))
            }
            Ok(Ok(Some(Suggesting::Done(result)))) => (done_event(&result), None),
            Ok(Ok(None)) => return None,
            Ok(Err(error)) => (error_event(&error), None),
        };
        Some((Ok::<_, Infallible>(bytes), next))
    });
    let mut response = Body::from_stream(stream).into_response();
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(EVENT_STREAM));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // A proxy in front holds no event back until it has more.
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

/// The `done` event, with the whole suggestion.
fn done_event(result: &AiAssistResult) -> Bytes {
    event(
        "done",
        &serde_json::to_value(result).unwrap_or_else(|_| json!({})),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_asked_for_by_accept_alone() {
        let with = |accept: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(ACCEPT, HeaderValue::from_str(accept).expect("a header"));
            wants_events(&headers)
        };
        assert!(with("text/event-stream"));
        assert!(with("application/json, Text/Event-Stream;q=0.9"));
        assert!(!with("application/json"));
        assert!(!wants_events(&HeaderMap::new()));
    }

    #[test]
    fn an_event_is_its_name_and_one_line_of_data() {
        let bytes = event("delta", &json!({"text": "줄\n바꿈"}));
        assert_eq!(
            &bytes[..],
            "event: delta\ndata: {\"text\":\"줄\\n바꿈\"}\n\n".as_bytes()
        );
    }
}
