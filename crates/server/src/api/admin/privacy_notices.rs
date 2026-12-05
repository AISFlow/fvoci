//! The operator's command that sends the yearly privacy notice (PIPA Article 20-2) now.

use axum::body::Bytes;
use axum::extract::State;
use serde::Deserialize;

use super::{AuditRecorded, Command, record_operator};
use crate::api::{ApiResult, decode_json, json_response};
use crate::app::App;
use crate::auth::now_millis;
use crate::error::AppError;

/// The body of a request to send the yearly privacy notice: where to go on from.
#[derive(Deserialize)]
struct SendPrivacyNoticesData {
    /// The account after which to read, as the last answer's `nextAfter` named it;
    /// absent or `null` from the first.
    #[serde(default)]
    after: Option<String>,
}

/// Claims and queues the yearly privacy notice (PIPA Article 20-2) of the accounts owed
/// it, as the server does by itself with `annual_privacy_notice` on, whether or not
/// it is: one sweep, from the account after `after`, as far as the mail queue has room.
/// 200 with the year, how many it queued, whether it read every account (`complete`:
/// not when the queue had no room left), and where the next goes on from
/// (`nextAfter`); 400 for an `after` that is no identifier; 404 while outgoing mail is
/// off; 409 while `privacy_notice_provision` is not set.
pub(super) async fn handle_send(State(app): State<App>, body: Bytes) -> ApiResult {
    let result = async {
        // No body is a sweep from the first account, as `{}` and `null` are.
        let data: Option<SendPrivacyNoticesData> = if body.is_empty() {
            None
        } else {
            decode_json(&body)?
        };
        let after = data.and_then(|data| data.after);
        if after
            .as_deref()
            .is_some_and(|after| !fvoci_model::is_id(after))
        {
            return Err(
                AppError::bad_request("after must be an account's identifier").with_field("after"),
            );
        }
        let swept = app.send_privacy_notices(now_millis(), after).await?;
        Ok(json_response(&swept))
    }
    .await;
    record_operator(
        &app,
        Command::SendPrivacyNotices,
        result,
        AuditRecorded::Pending,
    )
    .await
}
