//! The tasks of Meilisearch: a request that writes, removes or sets up answers at once
//! with the number of a task it has queued (`taskUid`), and does it later, in the order
//! the tasks were queued. What a request did is known when its task is, and not before:
//! the upkeep settles what it sent only once the task has succeeded.

use std::time::Duration;

use serde_json::Value;
use tokio::time::sleep;

use crate::search::backend::ClientError;
use crate::search::transport::{Answer, Transport, kind_of};

/// How long one request for the state of a task may take.
const POLL_TIMEOUT: Duration = Duration::from_secs(10);

/// The `error.type` of a task that failed for what it was asked to do.
const INVALID_REQUEST: &str = "invalid_request";

/// The `error.code` of a task that was cancelled: it has none.
const CANCELED: &str = "task_canceled";

/// How often a task is asked about, and for how long.
#[derive(Debug, Clone, Copy)]
pub(super) struct Timings {
    /// The wait before the first look at a task that is not done: doubled every time.
    pub(super) first_poll: Duration,
    /// The longest wait between two looks.
    pub(super) longest_poll: Duration,
    /// How long a task may take, from when it was queued: a task still not done is
    /// left, and the request is not known to have been done.
    pub(super) give_up_after: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            first_poll: Duration::from_millis(25),
            longest_poll: Duration::from_millis(500),
            give_up_after: Duration::from_secs(60),
        }
    }
}

/// The number of the task `answer` queued.
///
/// # Errors
///
/// Returns the refusal that the answer is, or that it is no task's.
pub(super) fn queued(answer: &Answer) -> Result<u64, ClientError> {
    if let Some(refusal) = answer.refusal() {
        return Err(refusal);
    }
    answer
        .body
        .get("taskUid")
        .and_then(Value::as_u64)
        .ok_or(ClientError::Unreadable)
}

/// Waits until the task `uid` has succeeded.
///
/// # Errors
///
/// Returns [`ClientError::TaskFailed`] with the code of the error of a task that failed
/// (and whether it was for what it was asked to do) or was cancelled, [`ClientError::TaskLate`] for one still not done after
/// `timings.give_up_after`, and why the search server did not say what became of it.
pub(super) async fn wait(
    transport: &Transport,
    uid: u64,
    timings: Timings,
) -> Result<(), ClientError> {
    let looking = async {
        let mut pause = timings.first_poll;
        loop {
            let request = transport.get(&format!("/tasks/{uid}"));
            let answer = transport.send(request, POLL_TIMEOUT).await?;
            if let Some(refusal) = answer.refusal() {
                return Err(refusal);
            }
            match answer.body.get("status").and_then(Value::as_str) {
                Some("succeeded") => return Ok(()),
                Some("failed") => {
                    return Err(ClientError::TaskFailed {
                        kind: kind_of(&answer.body, "/error/code"),
                        by_request: kind_of(&answer.body, "/error/type") == INVALID_REQUEST,
                    });
                }
                Some("canceled") => {
                    return Err(ClientError::TaskFailed {
                        kind: CANCELED.to_owned(),
                        by_request: false,
                    });
                }
                Some("enqueued" | "processing") => {}
                _ => return Err(ClientError::Unreadable),
            }
            sleep(pause).await;
            pause = pause.saturating_mul(2).min(timings.longest_poll);
        }
    };
    tokio::time::timeout(timings.give_up_after, looking)
        .await
        .unwrap_or(Err(ClientError::TaskLate))
}
