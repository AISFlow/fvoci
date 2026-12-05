//! The endpoints the mail providers' bounces and complaints come to, without a session
//! or a cookie: each request is verified by its signature (`App::take_sns_mail_event`,
//! `App::take_signed_mail_event`). They are outside the check of forged requests, as
//! no browser's cookie means anything to them, and take bodies up to [`BODY_LIMIT`].

use axum::body::Bytes;
use axum::extract::{Extension, State};
use axum::http::HeaderMap;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::auth::address_of;
use super::contract::tag;
use super::limits::BodyLimit;
use super::{ApiResult, no_content};
use crate::app::{App, RelayEvent};
use crate::client_address::ClientAddress;

/// What the paths of these endpoints begin with, under the API's prefix.
const PATH_PREFIX: &str = "/mail-events/";

/// The most bytes of a request: SNS's largest message, 256 KiB.
pub(super) const BODY_LIMIT: BodyLimit = BodyLimit(256 * 1024);

/// The header of the Unix time, in seconds, a relay signed its event at.
const TIMESTAMP_HEADER: &str = "fvoci-mail-event-timestamp";

/// The header of a relay's signature.
const SIGNATURE_HEADER: &str = "fvoci-mail-event-signature";

/// The header SNS names the kind of its message in.
const SNS_TYPE_HEADER: &str = "x-amz-sns-message-type";

pub(super) fn routes() -> OpenApiRouter<App> {
    OpenApiRouter::new()
        .routes(routes!(sns))
        .routes(routes!(signed))
}

/// Whether the route `path` matched is one of these endpoints.
pub(super) fn is_mail_event_path(path: &str) -> bool {
    path.rsplit_once(PATH_PREFIX)
        .is_some_and(|(_, name)| matches!(name, "sns" | "signed"))
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

/// Take a message of Amazon SNS
///
/// The HTTPS subscription of an SNS topic that Amazon SES publishes its bounces and
/// complaints to (`mail_events_sns_topic_arns`). The message is taken only if SNS
/// signed it (`SignatureVersion` 1 or 2, with the certificate of SNS in the topic's
/// region), within a day of its `Timestamp`, for a configured topic. A permanent bounce
/// or a complaint puts its recipients on the suppression list; any other bounce is
/// counted, and `mail_soft_bounce_threshold` of them within
/// `mail_soft_bounce_window_days` put the address on the list. The same bounce or
/// complaint is taken once. A `SubscriptionConfirmation` of a configured topic is
/// confirmed. Whatever is not taken is answered with the same 403, which says nothing
/// of why; an address with too many requests, or too many refused, within a minute is
/// answered 429 (a message of no configured topic is not counted: SNS sends every AWS
/// account's topics from the same addresses); a message whose certificate SNS could
/// not give now (no answer, its error, 408 or 429), a confirmation SNS did not take,
/// or a verified message that could not be taken, 503, and SNS tries it again.
#[utoipa::path(
    post, path = "/mail-events/sns", operation_id = "takeSnsMailEvent",
    tag = tag::SYSTEM, security(()),
    request_body(
        content = String, content_type = "text/plain",
        description = "The JSON of SNS's message, as SNS sends it.",
    ),
    params(
        ("x-amz-sns-message-type" = String, Header, description = "The message's `Type`, as SNS names it; a message without it, or naming another, is refused."),
    ),
    responses((status = 204, description = "Taken, taken before, or nothing to take.")),
)]
async fn sns(
    State(app): State<App>,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.take_sns_mail_event(&body, header(&headers, SNS_TYPE_HEADER), address_of(client))
        .await?;
    Ok(no_content())
}

/// Take an event a relay signed
///
/// A bounce or a complaint of a provider whose own events cannot be verified here (OCI
/// Email Delivery, Cloudflare Email Service), sent by a relay the operator runs. The
/// relay signs it with `mail_events_secret`: `Fvoci-Mail-Event-Timestamp` is the Unix
/// time in seconds, and `Fvoci-Mail-Event-Signature` is `sha256=` and the HMAC-SHA256,
/// in lower-case hexadecimal, of the timestamp, a `.` and the body. A timestamp more
/// than five minutes from the server's clock is refused. The event is taken as SES's
/// are (`takeSnsMailEvent`), once per `provider` and `id`, and refused alike; only
/// events signed with the secret count toward their address's limit, since a relay may
/// send from addresses others share. A relay sends again on 429 (after `Retry-After`)
/// and 503, and drops what is answered 403.
#[utoipa::path(
    post, path = "/mail-events/signed", operation_id = "takeSignedMailEvent",
    tag = tag::SYSTEM, security(()), request_body = RelayEvent,
    params(
        ("Fvoci-Mail-Event-Timestamp" = String, Header, description = "The Unix time, in seconds, of the signature."),
        ("Fvoci-Mail-Event-Signature" = String, Header, description = "`sha256=` and the hexadecimal HMAC-SHA256 of the timestamp, `.` and the body."),
    ),
    responses((status = 204, description = "Taken, or taken before.")),
)]
async fn signed(
    State(app): State<App>,
    client: Option<Extension<ClientAddress>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult {
    app.take_signed_mail_event(
        header(&headers, TIMESTAMP_HEADER),
        header(&headers, SIGNATURE_HEADER),
        &body,
        address_of(client),
    )
    .await?;
    Ok(no_content())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_these_endpoints_are_mail_event_paths() {
        assert!(is_mail_event_path("/api/v1/mail-events/sns"));
        assert!(is_mail_event_path("/boards/api/v1/mail-events/signed"));
        assert!(!is_mail_event_path("/api/v1/mail-events/other"));
        assert!(!is_mail_event_path("/api/v1/login"));
        assert!(!is_mail_event_path("/api/v1/mail-events/sns/x"));
    }
}
