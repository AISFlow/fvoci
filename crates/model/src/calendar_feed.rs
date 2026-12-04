//! Personal subscribable `.ics` (RFC 5545) calendar feed wire types.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Maximum number of `VEVENT` items included in a single `.ics` calendar feed response.
///
/// Caps memory, query work, and response payload size for Apple Calendar and Google
/// Calendar polling while comfortably covering a full year of upcoming schedules.
pub const CALENDAR_FEED_MAX_ITEMS: usize = 500;

/// Status of the signed-in user's personal `.ics` calendar subscription feed.
///
/// Never contains the plaintext subscription token or subscription URL: those are shown
/// once when the link is created or rotated.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct CalendarFeedStatus {
    /// Whether an active calendar subscription token exists for the account.
    pub active: bool,
    /// When the current token was created, in milliseconds since the Unix epoch; absent
    /// when `active` is `false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    /// When a calendar client last fetched the feed with this token, in milliseconds
    /// since the Unix epoch; absent if never fetched or inactive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
}

/// Newly issued (or rotated) personal `.ics` calendar subscription feed.
///
/// `httpsUrl` and `webcalUrl` embed the plaintext secret token and are returned once;
/// the server stores only its SHA-256 hex digest.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IssuedCalendarFeed {
    /// Always `true` for a newly issued calendar subscription feed.
    pub active: bool,
    /// When this token was created, in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Full HTTP(S) subscription URL (`https://.../api/v1/calendar/{token}.ics` or
    /// `http://...` on plain-HTTP servers).
    pub https_url: String,
    /// Full `webcal://` subscription URL for Apple Calendar on macOS and iOS.
    pub webcal_url: String,
}

impl fmt::Debug for IssuedCalendarFeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssuedCalendarFeed")
            .field("active", &self.active)
            .field("created_at", &self.created_at)
            .field("https_url", &"<redacted>")
            .field("webcal_url", &"<redacted>")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issued_calendar_feed_debug_redacts_secret_urls() {
        let issued = IssuedCalendarFeed {
            active: true,
            created_at: 1_700_000_000_000,
            https_url: "https://example.com/api/v1/calendar/top-secret-token.ics".to_owned(),
            webcal_url: "webcal://example.com/api/v1/calendar/top-secret-token.ics".to_owned(),
        };
        let rendered = format!("{issued:?}");
        assert!(
            !rendered.contains("top-secret-token"),
            "Debug must redact secret URLs: {rendered}"
        );
        assert!(rendered.contains("<redacted>"));
    }

    #[test]
    fn inactive_status_omits_optional_timestamps() {
        let status = CalendarFeedStatus::default();
        let json = serde_json::to_value(&status).expect("serialize status");
        assert_eq!(json, serde_json::json!({ "active": false }));
    }
}
