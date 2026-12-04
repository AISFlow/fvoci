//! Personal subscribable `.ics` calendar feed management and rendering.
//!
//! Each user may hold at most one active calendar feed secret at a time; creating a new
//! link immediately rotates and invalidates the previous secret. Only the SHA-256 hex
//! digest is persisted in `calendar_feed_tokens`.
//!
//! When rendering the `.ics` feed, only shared organizations (`OrgKind::Shared`) are
//! visited through their organization handle (`App::enter_workspace_quietly`), skipping
//! personal spaces (`OrgKind::Personal`) and SSO/password-walled organizations. Personal
//! spaces and diaries (`ContainerKind::Diary` / `BlockType::Entry`) are never accessed or
//! exposed.

mod ics;

use std::fmt::Write as _;

use fvoci_model::{
    CALENDAR_FEED_MAX_ITEMS, CalendarFeedStatus, ContainerKinds, IssuedCalendarFeed, OrgKind,
    TimeZone, add_days,
};
use fvoci_store::{
    CalendarFeedCard, CalendarFeedExam, CalendarFeedMeeting, CalendarFeedReview,
    CalendarFeedWindow, Making,
};

use self::ics::{
    CalendarEvent, CalendarEventTime, TIMED_EVENT_DURATION_MILLIS, date_midnight_utc_millis,
    prioritize_and_cap, render_calendar,
};
use super::unit_reviews::day_in;
use super::{App, Asker};
use crate::auth::now_millis;
use crate::auth::secret::{new_secret, token_digest};
use crate::error::AppError;

/// Path prefix of the public secret-token `.ics` subscription endpoint.
const CALENDAR_FEED_PATH_PREFIX: &str = "/api/v1/calendar/";

/// Days in the past included in the `.ics` feed window.
const PAST_WINDOW_DAYS: i64 = 90;

/// Days in the future included in the `.ics` feed window.
const FUTURE_WINDOW_DAYS: i64 = 365;

/// Milliseconds in one 24-hour day.
const DAY_MILLIS: i64 = 24 * 60 * 60 * 1_000;

/// Maximum accepted raw token length before rejecting without hashing an oversized path.
const MAX_TOKEN_LEN: usize = 128;

/// Minimum interval between `last_used_at` database writes for repeated `.ics` polls
/// (5 minutes), avoiding write amplification on read-only calendar fetches.
const USE_RECORDING_INTERVAL_MILLIS: i64 = 5 * 60 * 1_000;

/// Container kinds reachable while assembling a calendar feed: boards and courses only,
/// never diaries or wikis.
const CALENDAR_FEED_KINDS: ContainerKinds = ContainerKinds::BOARDS.union(ContainerKinds::COURSES);

impl App {
    /// Returns the status of `user_id`'s personal calendar subscription feed without ever
    /// exposing the plaintext secret token or URL.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the lookup fails.
    pub async fn calendar_feed_status(
        &self,
        user_id: &str,
    ) -> Result<CalendarFeedStatus, AppError> {
        let record = self.store().calendar_feed_status(user_id).await?;
        Ok(match record {
            Some(token) => CalendarFeedStatus {
                active: true,
                created_at: Some(token.created_at),
                last_used_at: token.last_used_at,
            },
            None => CalendarFeedStatus::default(),
        })
    }

    /// Generates a new 256-bit CSPRNG calendar feed token for `user_id` (immediately
    /// rotating and invalidating any previous token) and returns the one-time `https://`
    /// and `webcal://` subscription URLs.
    ///
    /// # Errors
    ///
    /// Returns the store's error if persisting the digest fails.
    pub async fn create_calendar_feed(
        &self,
        user_id: &str,
    ) -> Result<IssuedCalendarFeed, AppError> {
        let now = now_millis();
        let token = new_secret();
        let digest = token_digest(&token);
        let stored = self
            .store()
            .upsert_calendar_feed_token(user_id, &digest, now)
            .await?;
        let https_url = self
            .settings()
            .server_url()
            .at(&format!("{CALENDAR_FEED_PATH_PREFIX}{token}.ics"));
        let webcal_url = to_webcal_url(&https_url);
        tracing::info!(user_id = %user_id, "calendar feed token issued");
        Ok(IssuedCalendarFeed {
            active: true,
            created_at: stored.created_at,
            https_url,
            webcal_url,
        })
    }

    /// Revokes `user_id`'s active calendar subscription token immediately.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the deletion fails.
    pub async fn delete_calendar_feed(&self, user_id: &str) -> Result<(), AppError> {
        let revoked = self.store().delete_calendar_feed_token(user_id).await?;
        tracing::info!(user_id = %user_id, revoked, "calendar feed token revoked");
        Ok(())
    }

    /// Authenticates `raw_token` by its SHA-256 digest (constant-time confirmed in the
    /// store) and renders the owner's RFC 5545 `.ics` calendar feed.
    ///
    /// Returns `Ok(None)` uniformly for malformed, unknown, rotated, revoked, or
    /// deactivated/erased/processing-suspended accounts so callers answer `404 Not Found`.
    ///
    /// # Errors
    ///
    /// Returns the store's error if a database read fails.
    pub async fn render_calendar_feed(&self, raw_token: &str) -> Result<Option<String>, AppError> {
        if raw_token.is_empty() || raw_token.len() > MAX_TOKEN_LEN {
            return Ok(None);
        }
        let digest = token_digest(raw_token);
        let Some(live) = self.store().live_calendar_feed_token(&digest).await? else {
            return Ok(None);
        };
        let now = now_millis();
        let should_record_use = live
            .last_used_at
            .is_none_or(|at| now.saturating_sub(at) >= USE_RECORDING_INTERVAL_MILLIS);
        if should_record_use
            && let Err(error) = self
                .store()
                .record_calendar_feed_use(&live.user_id, &digest, now)
                .await
        {
            tracing::warn!(
                user_id = %live.user_id,
                error = %error,
                "failed to record calendar feed last_used_at"
            );
        }

        let tz: TimeZone = live.time_zone.parse().unwrap_or_default();
        let today_str = day_in(now, &tz)?;
        let min_date = add_days(&today_str, -PAST_WINDOW_DAYS).unwrap_or_else(|| today_str.clone());
        let max_date =
            add_days(&today_str, FUTURE_WINDOW_DAYS).unwrap_or_else(|| today_str.clone());
        let window = CalendarFeedWindow {
            min_date: &min_date,
            max_date: &max_date,
            today_date: &today_str,
            min_millis: now.saturating_sub(PAST_WINDOW_DAYS * DAY_MILLIS),
            max_millis: now.saturating_add(FUTURE_WINDOW_DAYS * DAY_MILLIS),
            now_millis: now,
            limit: i64::try_from(CALENDAR_FEED_MAX_ITEMS).unwrap_or(500),
        };

        let mut events = self.collect_calendar_events(&live.user_id, &window).await?;
        prioritize_and_cap(&mut events, now, &today_str, CALENDAR_FEED_MAX_ITEMS);
        let cal_name = if live.owner_name.is_empty() {
            "fvoci".to_owned()
        } else {
            format!("fvoci ({})", live.owner_name)
        };
        Ok(Some(render_calendar(&cal_name, now, &events)))
    }

    async fn collect_calendar_events(
        &self,
        user_id: &str,
        window: &CalendarFeedWindow<'_>,
    ) -> Result<Vec<CalendarEvent>, AppError> {
        let workspaces = self
            .store()
            .workspaces_of_user(user_id, Making::with_password())
            .await?;
        let asker = Asker {
            user_id,
            making: Making::with_password(),
            delegation: None,
        };
        let mut events = Vec::new();
        for ws in workspaces {
            if ws.kind == OrgKind::Personal || ws.sso_required || ws.password_required {
                continue;
            }
            let Some(entered) = self.enter_workspace_quietly(asker, &ws.id).await? else {
                continue;
            };
            if entered.kind == OrgKind::Personal {
                continue;
            }
            // Cap container kinds on the entered handle too; personal-space and diary
            // exclusion on `Store::workspace_calendar_feed_items` is enforced directly by
            // this loop and by the SQL predicates in `crates/store/src/calendar_feed.rs`.
            let capped = entered.app.capped_to(CALENDAR_FEED_KINDS);
            let items = capped
                .store()
                .workspace_calendar_feed_items(&ws.id, user_id, window)
                .await?;
            append_workspace_events(&mut events, items);
        }
        Ok(events)
    }
}

fn to_webcal_url(http_url: &str) -> String {
    if let Some(rest) = http_url.strip_prefix("https://") {
        format!("webcal://{rest}")
    } else if let Some(rest) = http_url.strip_prefix("http://") {
        format!("webcal://{rest}")
    } else {
        http_url.to_owned()
    }
}

fn append_workspace_events(
    events: &mut Vec<CalendarEvent>,
    items: fvoci_store::WorkspaceCalendarFeedItems,
) {
    for card in items.cards {
        if let Some(ev) = event_from_card(card) {
            events.push(ev);
        }
    }
    for meeting in items.meetings {
        events.push(event_from_meeting(meeting));
    }
    for exam in items.exams {
        if let Some(ev) = event_from_exam(exam) {
            events.push(ev);
        }
    }
    for review in items.reviews {
        if let Some(ev) = event_from_review(review) {
            events.push(ev);
        }
    }
}

fn event_from_card(card: CalendarFeedCard) -> Option<CalendarEvent> {
    // Only a card due on a date repeats in the feed: one due at a time keeps its
    // wall-clock time where it is completed, which no rule from a UTC `DTSTART` keeps
    // (`Recurrence::to_rrule`). Its event is its next due point, and moves with it.
    let (time, sort_key_millis, rrule) = if let Some(start_millis) = card.due_at_millis {
        (
            CalendarEventTime::Timed {
                start_millis,
                end_millis: start_millis.saturating_add(TIMED_EVENT_DURATION_MILLIS),
            },
            start_millis,
            None,
        )
    } else {
        let sort_key = date_midnight_utc_millis(&card.due_date)?;
        // The chain of a range counts from its first day: the rule is the range's.
        let last = card.due_date.parse::<jiff::civil::Date>().ok();
        let first = match card.due_first_date.as_deref() {
            Some(day) => day.parse::<jiff::civil::Date>().ok(),
            None => last,
        };
        let rrule = card
            .recurrence
            .as_ref()
            .zip(first.zip(last))
            .and_then(|(rule, (first, last))| rule.to_rrule_of_range(first, last));
        (
            CalendarEventTime::AllDay {
                date: card.due_date,
            },
            sort_key,
            rrule,
        )
    };
    let summary = if card.title.is_empty() {
        "Untitled card".to_owned()
    } else {
        card.title
    };
    let mut description = String::new();
    if !card.board_title.is_empty() {
        description.push_str("Board: ");
        description.push_str(&card.board_title);
    }
    if let Some(number) = card.card_number {
        if !description.is_empty() {
            description.push('\n');
        }
        let _ = write!(description, "Card #{number}");
    }
    Some(CalendarEvent {
        uid: format!("card-{}@fvoci", card.card_id),
        summary,
        description: (!description.is_empty()).then_some(description),
        location: None,
        categories: "CARD",
        time,
        rrule,
        updated_at: card.updated_at,
        sort_key_millis,
    })
}

fn event_from_meeting(meeting: CalendarFeedMeeting) -> CalendarEvent {
    let summary = if meeting.title.is_empty() {
        "Course meeting".to_owned()
    } else {
        meeting.title
    };
    let mut description = String::new();
    if !meeting.course_title.is_empty() {
        description.push_str("Course: ");
        description.push_str(&meeting.course_title);
    }
    if !meeting.notes.is_empty() {
        if !description.is_empty() {
            description.push('\n');
        }
        description.push_str(&meeting.notes);
    }
    CalendarEvent {
        uid: format!("course-meeting-{}@fvoci", meeting.meeting_id),
        summary,
        description: (!description.is_empty()).then_some(description),
        location: (!meeting.location.is_empty()).then_some(meeting.location),
        categories: "COURSE,MEETING",
        time: CalendarEventTime::Timed {
            start_millis: meeting.starts_at,
            end_millis: meeting
                .starts_at
                .saturating_add(TIMED_EVENT_DURATION_MILLIS),
        },
        rrule: None,
        updated_at: meeting.updated_at,
        sort_key_millis: meeting.starts_at,
    }
}

fn event_from_exam(exam: CalendarFeedExam) -> Option<CalendarEvent> {
    let sort_key_millis = date_midnight_utc_millis(&exam.exam_date)?;
    let summary = if exam.title.is_empty() {
        "Course exam".to_owned()
    } else {
        exam.title
    };
    let mut description = String::new();
    if !exam.course_title.is_empty() {
        description.push_str("Course: ");
        description.push_str(&exam.course_title);
    }
    if !exam.description.is_empty() {
        if !description.is_empty() {
            description.push('\n');
        }
        description.push_str(&exam.description);
    }
    Some(CalendarEvent {
        uid: format!("course-exam-{}@fvoci", exam.exam_id),
        summary,
        description: (!description.is_empty()).then_some(description),
        location: None,
        categories: "COURSE,EXAM",
        time: CalendarEventTime::AllDay {
            date: exam.exam_date,
        },
        rrule: None,
        updated_at: exam.updated_at,
        sort_key_millis,
    })
}

fn event_from_review(review: CalendarFeedReview) -> Option<CalendarEvent> {
    let sort_key_millis = date_midnight_utc_millis(&review.scheduled_date)?;
    let summary = if review.unit_title.is_empty() {
        "Review".to_owned()
    } else {
        format!("Review: {}", review.unit_title)
    };
    let mut description = String::new();
    if !review.course_title.is_empty() {
        description.push_str("Course: ");
        description.push_str(&review.course_title);
        description.push('\n');
    }
    let _ = write!(description, "Interval: {}d", review.interval_days);
    Some(CalendarEvent {
        uid: format!("unit-review-{}@fvoci", review.review_id),
        summary,
        description: Some(description),
        location: None,
        categories: "REVIEW",
        time: CalendarEventTime::AllDay {
            date: review.scheduled_date,
        },
        rrule: None,
        updated_at: review.updated_at,
        sort_key_millis,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webcal_url_replaces_http_and_https_schemes() {
        assert_eq!(
            to_webcal_url("https://fvoci.example/api/v1/calendar/abc.ics"),
            "webcal://fvoci.example/api/v1/calendar/abc.ics"
        );
        assert_eq!(
            to_webcal_url("http://localhost:8000/api/v1/calendar/abc.ics"),
            "webcal://localhost:8000/api/v1/calendar/abc.ics"
        );
    }
}
