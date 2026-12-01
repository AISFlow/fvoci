//! The descriptions of the reasons of the AI assistant.

use crate::error::Reason;

/// The descriptions of the reasons of the AI assistant.
pub(super) fn describe_ai(reason: Reason) -> Option<&'static str> {
    Some(match reason {
        Reason::AiDisabled => {
            "Status 403 from `aiAssist`: the organization's administrators have not turned \
             the AI assistant on (`putOrgAiSettings`), or a user's own space, which has none. \
             Nothing was sent to the provider."
        }
        Reason::AiNotConfigured => {
            "Status 503 from `aiAssist`: the organization turned the assistant on, but stores \
             no API key of its own and the server's operator gives none \
             (`anthropic_api_key`). An administrator stores one; nothing was sent."
        }
        Reason::AiKeyUnreadable => {
            "Status 503 from `aiAssist` and `testOrgAi`: the organization's API key was \
             sealed with another `FVOCI_SECRET_KEY` than the server has now, and does not \
             open. The operator's key is not used in its place. An administrator stores \
             the key again."
        }
        Reason::AiUnavailable => {
            "Status 503 from `aiAssist` before the answer begins: the provider could not be \
             reached, did not answer in time, refused the key, knows no such model, or asks \
             to try later. In a stream that began, an `error` event with this reason. \
             Nothing of the block was changed; try again later. The server's log says which, \
             by name."
        }
        Reason::AiRefused => {
            "Status 409 from `aiAssist`, or an `error` event of a stream: the model declined \
             to answer the request, and no fallback model did. What was streamed before is \
             not to be used. Nothing of the block was changed."
        }
        Reason::AiRateLimited => {
            "Status 429 from `aiAssist` and `testOrgAi`: the person (in every organization \
             together, `ai_requests_per_user_hour`) or the organization's members together \
             (`ai_requests_per_org_hour`) asked the assistant as often in the last hour as \
             they may. `Retry-After` says when there is room again."
        }
        _ => return None,
    })
}
