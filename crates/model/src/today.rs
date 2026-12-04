//! Account-wide (`GET /users/me/today`) and single-workspace (`GET /w/{ws}/today`)
//! `'Today'` hub wire types.

use serde::{Deserialize, Serialize};

use crate::course_schedule::LearningTodayItem;
use crate::recurrence::Recurrence;
use crate::unit_review::TodayReviewItem;

/// Maximum items returned per section (`cards`, `units`, `reviews`, `meetings`).
pub const TODAY_SECTION_LIMIT: usize = 100;

/// Workspace and organization context attached to each `'Today'` item.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayWorkspaceMeta {
    /// Workspace identifier.
    pub workspace_id: String,
    /// Workspace display name (empty for a personal space's unnamed workspace).
    pub workspace_name: String,
    /// Organization identifier.
    pub org_id: String,
    /// Organization display name (empty for a personal space).
    pub org_name: String,
    /// `true` when this workspace is the caller's personal space (`OrgKind::Personal`).
    pub is_personal: bool,
}

/// An incomplete card assigned to the caller that is overdue, due today, or due soon.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayCardItem {
    /// Card block identifier.
    pub card_id: String,
    /// Board-scoped card number (`#12`), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_number: Option<u32>,
    /// Card title.
    pub title: String,
    /// Card icon, if any.
    pub icon: String,
    /// Board container identifier.
    pub board_id: String,
    /// The title of the board the card is on.
    pub board_title: String,
    /// The icon of the board the card is on; empty if it has none.
    pub board_icon: String,
    /// Effective due calendar day (`YYYY-MM-DD`) in the caller's time zone.
    pub due_date: String,
    /// Exact epoch milliseconds when the due property holds a timestamp; `null` for a
    /// calendar date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_at_millis: Option<i64>,
    /// Days relative to `today`: `> 0` overdue, `0` due today, `< 0` due tomorrow / soon.
    pub overdue_days: i32,
    /// Recurrence rule configured on this card, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<Recurrence>,
    /// When the card last changed (epoch milliseconds): the `readAt` of a change made
    /// from this item, such as its completion.
    pub updated_at: i64,
    /// Workspace metadata for cross-workspace navigation.
    pub workspace: TodayWorkspaceMeta,
}

/// An enrolled course unit scheduled for today or overdue, paired with its workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayUnitEntry {
    /// Scheduled unit details.
    #[serde(flatten)]
    pub unit: LearningTodayItem,
    /// Workspace metadata.
    pub workspace: TodayWorkspaceMeta,
}

/// A pending spaced-repetition unit review due today or overdue, paired with its workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayReviewEntry {
    /// Due review details (including `suggestedNextIntervalDays` and `reviewIntervals`).
    #[serde(flatten)]
    pub review: TodayReviewItem,
    /// Workspace metadata.
    pub workspace: TodayWorkspaceMeta,
}

/// An upcoming study meeting in an enrolled course.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayMeetingItem {
    /// Meeting identifier.
    pub meeting_id: String,
    /// Course container identifier.
    pub container_id: String,
    /// Current course title.
    pub course_title: String,
    /// Meeting title.
    pub title: String,
    /// Scheduled start time in milliseconds since the Unix epoch.
    pub starts_at: i64,
    /// Optional scheduled end time in milliseconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<i64>,
    /// Location text or link.
    pub location: String,
    /// Workspace metadata.
    pub workspace: TodayWorkspaceMeta,
}

/// A stop scheduled for today inside an active trip.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayTripStopSummary {
    /// Stop identifier.
    pub stop_id: String,
    /// Stop title.
    pub title: String,
    /// Optional place name.
    pub place_name: String,
    /// Optional local arrival time (`HH:MM`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrive_time: Option<String>,
    /// Optional local departure time (`HH:MM`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depart_time: Option<String>,
}

/// A booking starting today (flight departure, lodging check-in, rental pickup, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayTripCheckinSummary {
    /// Booking identifier.
    pub booking_id: String,
    /// Kind of booking (`flight`, `rental_car`, `lodging`, `transit_or_pass`).
    pub booking_kind: String,
    /// Provider or airline/hotel name.
    pub provider: String,
    /// Optional confirmation number.
    pub confirmation_no: String,
    /// Start date/time text (`YYYY-MM-DD` or ISO timestamp).
    pub start_at: String,
}

/// An active or soon-starting trip (`D-7` through `endDate`) surfaced on `'Today'`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayTripItem {
    /// Trip container identifier.
    pub container_id: String,
    /// Trip title.
    pub trip_title: String,
    /// Trip icon, if any.
    pub trip_icon: String,
    /// Trip start date (`YYYY-MM-DD`).
    pub start_date: String,
    /// Trip end date (`YYYY-MM-DD`).
    pub end_date: String,
    /// Days until departure (`<= 0` while the trip is in progress; `1..=7` when upcoming).
    pub days_until_start: i32,
    /// Stops scheduled on `today`.
    pub today_stops: Vec<TodayTripStopSummary>,
    /// Bookings starting on `today` (flights, lodging check-ins, rentals).
    pub today_checkins: Vec<TodayTripCheckinSummary>,
    /// Workspace metadata.
    pub workspace: TodayWorkspaceMeta,
}

/// A booking whose `freeCancelUntil` deadline falls within the next 3 days (`today..=today+3`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodayTripCancelWarning {
    /// Booking identifier.
    pub booking_id: String,
    /// Trip container identifier.
    pub container_id: String,
    /// Trip title.
    pub trip_title: String,
    /// Kind of booking (`flight`, `rental_car`, `lodging`, `transit_or_pass`).
    pub booking_kind: String,
    /// Booking provider name.
    pub provider: String,
    /// Free-cancellation deadline date (`YYYY-MM-DD`).
    pub free_cancel_until: String,
    /// Remaining calendar days until the deadline (`0..=3`).
    pub days_left: i32,
    /// Workspace metadata.
    pub workspace: TodayWorkspaceMeta,
}

/// Single-workspace `'Today'` summary (`GET /api/v1/w/{workspaceId}/today`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each section independently reports whether additional items were truncated at 100"
)]
pub struct WorkspaceToday {
    /// Caller's current calendar day (`YYYY-MM-DD`).
    pub today: String,
    /// Metadata of the queried workspace.
    pub workspace: TodayWorkspaceMeta,
    /// Incomplete assigned cards overdue, due today, or due soon (up to 100).
    pub cards: Vec<TodayCardItem>,
    /// Whether more than 100 due/overdue cards matched.
    pub has_more_cards: bool,
    /// Enrolled course units scheduled for today or overdue (up to 100).
    pub units: Vec<TodayUnitEntry>,
    /// Whether more than 100 units matched.
    pub has_more_units: bool,
    /// Pending personal reviews due today or overdue (up to 100).
    pub reviews: Vec<TodayReviewEntry>,
    /// Whether more than 100 reviews matched.
    pub has_more_reviews: bool,
    /// Upcoming course meetings starting soon or today (up to 100).
    pub meetings: Vec<TodayMeetingItem>,
    /// Whether more than 100 meetings matched.
    pub has_more_meetings: bool,
    /// Active or upcoming (`D-7`..end) trips in this workspace (up to 100).
    #[serde(default)]
    pub trips: Vec<TodayTripItem>,
    /// Whether more than 100 trips matched.
    #[serde(default)]
    pub has_more_trips: bool,
    /// Trip booking free-cancellation deadlines within the next 3 days (up to 100).
    #[serde(default)]
    pub trip_cancel_warnings: Vec<TodayTripCancelWarning>,
    /// Whether more than 100 trip cancellation warnings matched.
    #[serde(default)]
    pub has_more_trip_cancel_warnings: bool,
}

/// Account-wide `'Today'` hub summary (`GET /api/v1/users/me/today`).
///
/// Diary entries are intentionally absent so the server never chooses a diary day on the
/// caller's behalf; the web client renders personal diary streaks via `getDiaryRuns`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each section independently reports whether additional items were truncated at 100"
)]
pub struct AccountToday {
    /// Caller's current calendar day (`YYYY-MM-DD`).
    pub today: String,
    /// Number of workspaces excluded because the current session has not satisfied their
    /// SSO requirement or personal-space password confirmation.
    pub locked_workspace_count: u32,
    /// Incomplete assigned cards overdue, due today, or due soon across open workspaces.
    pub cards: Vec<TodayCardItem>,
    /// Whether more than 100 due/overdue cards matched across open workspaces.
    pub has_more_cards: bool,
    /// Enrolled course units scheduled for today or overdue across open workspaces.
    pub units: Vec<TodayUnitEntry>,
    /// Whether more than 100 units matched across open workspaces.
    pub has_more_units: bool,
    /// Pending personal reviews due today or overdue across open workspaces.
    pub reviews: Vec<TodayReviewEntry>,
    /// Whether more than 100 reviews matched across open workspaces.
    pub has_more_reviews: bool,
    /// Upcoming course meetings across open workspaces.
    pub meetings: Vec<TodayMeetingItem>,
    /// Whether more than 100 meetings matched across open workspaces.
    pub has_more_meetings: bool,
    /// Active or upcoming (`D-7`..end) trips across open workspaces (up to 100).
    #[serde(default)]
    pub trips: Vec<TodayTripItem>,
    /// Whether more than 100 trips matched across open workspaces.
    #[serde(default)]
    pub has_more_trips: bool,
    /// Trip booking free-cancellation deadlines within 3 days across open workspaces.
    #[serde(default)]
    pub trip_cancel_warnings: Vec<TodayTripCancelWarning>,
    /// Whether more than 100 trip cancellation warnings matched across open workspaces.
    #[serde(default)]
    pub has_more_trip_cancel_warnings: bool,
}
