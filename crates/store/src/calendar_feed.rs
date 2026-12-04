//! Storage for personal `.ics` calendar subscription tokens (`calendar_feed_tokens`)
//! and organization-scoped calendar feed item queries.
//!
//! Plaintext tokens are never persisted or accepted by this module beyond their
//! lower-case hex SHA-256 digest (`token_hash`). Diary containers (`ContainerKind::Diary`)
//! and diary entries (`BlockType::Entry`) are never queried by any function in this
//! module.

use fvoci_model::{
    BlockFields, BlockType, ContainerKind, ContainerVisibility, OrgKind, Recurrence, WorkspaceRole,
    due_date_property_of, extract_card_due_first_date, is_id,
};
use subtle::ConstantTimeEq as _;

use crate::Store;
use crate::card_numbers;
use crate::containers::{card_properties_from_json, inherited_members_source};
use crate::db::{Id, Param, Row, Scope, Sql, SqlFragment, Time};
use crate::error::StoreError;

/// Metadata of a user's stored calendar feed token (never holds the raw secret).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarFeedTokenRecord {
    /// Owner account identifier.
    pub user_id: String,
    /// Creation timestamp in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Timestamp when a calendar client last fetched the feed, if ever.
    pub last_used_at: Option<i64>,
}

/// Active calendar feed token resolved by SHA-256 digest for an in-use account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveCalendarFeedToken {
    /// Owner account identifier.
    pub user_id: String,
    /// Owner's configured IANA time zone (`"auto"` or IANA zone name).
    pub time_zone: String,
    /// Owner's display name (falling back to username) for calendar metadata.
    pub owner_name: String,
    /// Creation timestamp in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Timestamp when the token was last used, if ever.
    pub last_used_at: Option<i64>,
}

/// Date and timestamp bounds used when querying calendar feed items in one workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarFeedWindow<'a> {
    /// Lower-bound calendar date (`YYYY-MM-DD`, inclusive).
    pub min_date: &'a str,
    /// Upper-bound calendar date (`YYYY-MM-DD`, inclusive).
    pub max_date: &'a str,
    /// Anchor "today" calendar date (`YYYY-MM-DD`) used to prioritize upcoming items.
    pub today_date: &'a str,
    /// Lower-bound epoch milliseconds for timestamped meetings (inclusive).
    pub min_millis: i64,
    /// Upper-bound epoch milliseconds for timestamped meetings (inclusive).
    pub max_millis: i64,
    /// Anchor "now" epoch milliseconds used to prioritize upcoming meetings.
    pub now_millis: i64,
    /// Maximum rows fetched per category within one workspace.
    pub limit: i64,
}

/// An incomplete card with a due point assigned to the feed owner on a readable board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarFeedCard {
    /// Card block identifier.
    pub card_id: String,
    /// Optional per-board sequential card number.
    pub card_number: Option<u32>,
    /// Card title.
    pub title: String,
    /// Board container identifier.
    pub board_id: String,
    /// Board title.
    pub board_title: String,
    /// Indexed `YYYY-MM-DD` due date.
    pub due_date: String,
    /// Exact due timestamp in milliseconds, if the due property stores a timestamp.
    pub due_at_millis: Option<i64>,
    /// The first `YYYY-MM-DD` date of a due range of dates, whose last is `due_date`;
    /// `None` for a card due on one date or at a time.
    pub due_first_date: Option<String>,
    /// Optional recurrence rule configured on the card (for RFC 5545 `RRULE` export).
    pub recurrence: Option<Recurrence>,
    /// Last modification timestamp in milliseconds.
    pub updated_at: i64,
}

/// A study meeting on a readable course.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarFeedMeeting {
    /// Study meeting identifier.
    pub meeting_id: String,
    /// Course container identifier.
    pub course_id: String,
    /// Course title.
    pub course_title: String,
    /// Meeting title.
    pub title: String,
    /// Meeting start timestamp in milliseconds.
    pub starts_at: i64,
    /// Meeting location text (may be empty).
    pub location: String,
    /// Meeting notes text (may be empty).
    pub notes: String,
    /// Last modification timestamp in milliseconds.
    pub updated_at: i64,
}

/// A dated exam on a readable course (never includes individual exam scores).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarFeedExam {
    /// Exam identifier.
    pub exam_id: String,
    /// Course container identifier.
    pub course_id: String,
    /// Course title.
    pub course_title: String,
    /// Exam title.
    pub title: String,
    /// Calendar date (`YYYY-MM-DD`).
    pub exam_date: String,
    /// Exam description text (may be empty).
    pub description: String,
    /// Last modification timestamp in milliseconds.
    pub updated_at: i64,
}

/// A pending personal spaced-repetition review on an enrolled course unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarFeedReview {
    /// Review identifier.
    pub review_id: String,
    /// Unit block identifier.
    pub unit_id: String,
    /// Course container identifier.
    pub course_id: String,
    /// Course title.
    pub course_title: String,
    /// Unit title.
    pub unit_title: String,
    /// Scheduled review date (`YYYY-MM-DD`).
    pub scheduled_date: String,
    /// Configured spaced-repetition interval in days.
    pub interval_days: u32,
    /// Last modification timestamp in milliseconds.
    pub updated_at: i64,
}

/// Calendar feed items collected from a single workspace inside an organization.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceCalendarFeedItems {
    /// Assigned incomplete cards with due dates on readable boards.
    pub cards: Vec<CalendarFeedCard>,
    /// Study meetings on readable courses.
    pub meetings: Vec<CalendarFeedMeeting>,
    /// Dated exams on readable courses.
    pub exams: Vec<CalendarFeedExam>,
    /// Pending personal unit reviews on enrolled courses.
    pub reviews: Vec<CalendarFeedReview>,
}

impl Store {
    /// Returns the stored calendar feed token metadata for `user_id`, if active.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn calendar_feed_status(
        &self,
        user_id: &str,
    ) -> Result<Option<CalendarFeedTokenRecord>, StoreError> {
        if !is_id(user_id) {
            return Ok(None);
        }
        self.with_conn(async |scope| {
            let mut sql = scope.sql(
                "SELECT user_id, created_at, last_used_at \
                 FROM calendar_feed_tokens WHERE user_id = ",
            );
            sql.bind(Id(user_id));
            let Some(row) = scope.fetch_optional(sql).await? else {
                return Ok(None);
            };
            Ok(Some(CalendarFeedTokenRecord {
                user_id: row.id(0)?,
                created_at: row.time(1)?,
                last_used_at: row.opt_time(2)?,
            }))
        })
        .await
    }

    /// Creates or atomically rotates the calendar feed token for `user_id`, storing only
    /// its SHA-256 hex digest `token_hash` and resetting `last_used_at` to `NULL`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidId`] if `user_id` is not an identifier, and
    /// [`StoreError::Database`] if the write fails.
    pub async fn upsert_calendar_feed_token(
        &self,
        user_id: &str,
        token_hash: &str,
        now: i64,
    ) -> Result<CalendarFeedTokenRecord, StoreError> {
        if !is_id(user_id) {
            return Err(StoreError::InvalidId(user_id.to_owned()));
        }
        self.with_write_conn(async |scope| {
            let mut sql = scope.sql(
                "INSERT INTO calendar_feed_tokens (user_id, token_hash, created_at, last_used_at) \
                 VALUES (",
            );
            sql.bind(Id(user_id))
                .push_bind(", ", token_hash)
                .push_bind(", ", Time(now))
                .push(
                    ", NULL) ON CONFLICT (user_id) DO UPDATE \
                     SET token_hash = EXCLUDED.token_hash, \
                         created_at = EXCLUDED.created_at, \
                         last_used_at = NULL",
                );
            scope.execute(sql).await?;
            Ok(CalendarFeedTokenRecord {
                user_id: user_id.to_owned(),
                created_at: now,
                last_used_at: None,
            })
        })
        .await
    }

    /// Revokes the calendar feed token for `user_id`. Returns whether a token existed.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails.
    pub async fn delete_calendar_feed_token(&self, user_id: &str) -> Result<bool, StoreError> {
        if !is_id(user_id) {
            return Ok(false);
        }
        self.with_write_conn(async |scope| {
            let mut sql = scope.sql("DELETE FROM calendar_feed_tokens WHERE user_id = ");
            sql.bind(Id(user_id));
            Ok(scope.execute(sql).await? > 0)
        })
        .await
    }

    /// Looks up a live calendar feed token by its lowercase hex SHA-256 digest and
    /// confirms the stored digest in constant time, returning `None` if no token matches
    /// or if the owning account is deactivated, erased, or processing-suspended.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn live_calendar_feed_token(
        &self,
        token_hash: &str,
    ) -> Result<Option<LiveCalendarFeedToken>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(
                "SELECT cft.user_id, cft.token_hash, COALESCE(us.time_zone, 'auto'), \
                 COALESCE(NULLIF(u.display_name, ''), u.username), \
                 cft.created_at, cft.last_used_at \
                 FROM calendar_feed_tokens AS cft \
                 JOIN users AS u ON u.id = cft.user_id \
                 LEFT JOIN user_settings AS us ON us.user_id = u.id \
                 WHERE cft.token_hash = ",
            );
            sql.bind(token_hash)
                .push(" AND u.deleted_at IS NULL")
                .push(" AND u.erased_at IS NULL")
                .push(" AND u.processing_suspended_at IS NULL");
            let Some(row) = scope.fetch_optional(sql).await? else {
                return Ok(None);
            };
            let stored_hash = row.text(1)?;
            if !bool::from(stored_hash.as_bytes().ct_eq(token_hash.as_bytes())) {
                return Ok(None);
            }
            Ok(Some(LiveCalendarFeedToken {
                user_id: row.id(0)?,
                time_zone: row.text(2)?,
                owner_name: row.text(3)?,
                created_at: row.time(4)?,
                last_used_at: row.opt_time(5)?,
            }))
        })
        .await
    }

    /// Records that the calendar feed token matching `(user_id, token_hash)` was fetched
    /// at `now`. Matching `token_hash` ensures a concurrent rotation is never overwritten
    /// by a stale fetch, and an older timestamp never moves `last_used_at` backwards.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails.
    pub async fn record_calendar_feed_use(
        &self,
        user_id: &str,
        token_hash: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        if !is_id(user_id) {
            return Ok(());
        }
        self.with_write_conn(async |scope| {
            let mut sql = scope.sql("UPDATE calendar_feed_tokens SET last_used_at = ");
            sql.bind(Time(now))
                .push_bind(" WHERE user_id = ", Id(user_id))
                .push_bind(" AND token_hash = ", token_hash)
                .push_bind(" AND (last_used_at IS NULL OR last_used_at < ", Time(now))
                .push(")");
            scope.execute(sql).await?;
            Ok(())
        })
        .await
    }

    /// Reads calendar feed items (`due_point` cards, course meetings, course exams, and
    /// personal `unit_reviews`) that `user_id` has read permission for inside
    /// `workspace_id`, evaluated on an organization-scoped handle.
    ///
    /// Never queries `ContainerKind::Diary` or `BlockType::Entry`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle names no organization, and
    /// [`StoreError::Database`] if any query fails.
    pub async fn workspace_calendar_feed_items(
        &self,
        workspace_id: &str,
        user_id: &str,
        window: &CalendarFeedWindow<'_>,
    ) -> Result<WorkspaceCalendarFeedItems, StoreError> {
        self.with_conn(async |scope| {
            let cards = query_cards(scope, workspace_id, user_id, window).await?;
            let meetings = query_meetings(scope, workspace_id, user_id, window).await?;
            let exams = query_exams(scope, workspace_id, user_id, window).await?;
            let reviews = query_reviews(scope, workspace_id, user_id, window).await?;
            Ok(WorkspaceCalendarFeedItems {
                cards,
                meetings,
                exams,
                reviews,
            })
        })
        .await
    }
}

async fn query_cards(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
    window: &CalendarFeedWindow<'_>,
) -> Result<Vec<CalendarFeedCard>, StoreError> {
    let org = scope.org()?;
    let inherited = inherited_members_source(scope);
    let mut sql = scope.sql(
        "SELECT b.id, b.number, b.title, b.fields, c.id, c.title, \
         b.due_date, b.due_at, b.updated_at, c.card_properties, c.due_date_property_id \
         FROM card_assignees AS ca \
         JOIN blocks AS b ON b.id = ca.card_id AND b.container_id = ca.container_id \
         JOIN containers AS c ON c.id = ca.container_id \
         JOIN workspaces AS w ON w.id = c.workspace_id \
         JOIN organizations AS o ON o.id = w.org_id \
         JOIN workspace_members AS wm \
           ON wm.workspace_id = w.id AND wm.user_id = ca.user_id \
         WHERE ca.org_id = ",
    );
    sql.bind(org.clone())
        .push_bind(" AND ca.user_id = ", Id(user_id))
        .push_bind(" AND c.workspace_id = ", Id(workspace_id))
        .push_bind(" AND c.kind = ", ContainerKind::Board.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push_bind(" AND b.type = ", BlockType::Card.as_str())
        .push_bind(" AND b.is_done = ", false)
        .push(" AND b.due_date IS NOT NULL")
        .push_bind(" AND b.due_date >= ", window.min_date)
        .push_bind(" AND b.due_date <= ", window.max_date)
        .push_bind(" AND w.org_id = ", org.clone())
        .push_bind(" AND o.kind = ", OrgKind::Shared.as_str())
        .push_bind(" AND o.is_system = ", false)
        .push_bind(" AND w.is_system = ", false)
        .push(" AND w.deleted_at IS NULL")
        .push(" AND o.deleted_at IS NULL")
        .push(&scope.same_organization(&[("ca", "b"), ("b", "c"), ("c", "w"), ("wm", "w")]));
    push_container_read_filter(&mut sql, scope, org, &inherited);
    sql.push_bind(
        " ORDER BY CASE WHEN (b.due_at IS NOT NULL AND b.due_at >= ",
        Time(window.now_millis),
    )
    .push_bind(
        ") OR (b.due_at IS NULL AND b.due_date >= ",
        window.today_date,
    )
    .push(") THEN 0 ELSE 1 END ASC, CASE WHEN (b.due_at IS NOT NULL AND b.due_at >= ")
    .bind(Time(window.now_millis))
    .push_bind(
        ") OR (b.due_at IS NULL AND b.due_date >= ",
        window.today_date,
    )
    .push(") THEN b.due_date END ASC, CASE WHEN (b.due_at IS NOT NULL AND b.due_at >= ")
    .bind(Time(window.now_millis))
    .push_bind(
        ") OR (b.due_at IS NULL AND b.due_date >= ",
        window.today_date,
    )
    .push(") THEN CASE WHEN b.due_at IS NULL THEN 0 ELSE 1 END END ASC, CASE WHEN b.due_at IS NOT NULL AND b.due_at >= ")
    .bind(Time(window.now_millis))
    .push(" THEN b.due_at END ASC, b.due_date DESC, CASE WHEN b.due_at IS NULL THEN 0 ELSE 1 END ASC, b.due_at DESC, b.id ASC LIMIT ")
    .bind(window.limit);

    let rows = scope.fetch_all(sql).await?;
    let mut cards = Vec::with_capacity(rows.len());
    for row in &rows {
        let fields = row.json_map(3, "fields")?;
        if fields.says_template() {
            continue;
        }
        let card_properties = card_properties_from_json(row.json(9, "card_properties")?)?;
        let named_due = row.opt_text(10)?;
        let due_first_date = fields.card_values().and_then(|values| {
            let due = due_date_property_of(&card_properties, named_due.as_deref());
            extract_card_due_first_date(values, due)
        });
        cards.push(CalendarFeedCard {
            card_id: row.id(0)?,
            card_number: card_numbers::number_from_row(row, 1)?,
            title: row.text(2)?,
            board_id: row.id(4)?,
            board_title: row.text(5)?,
            due_date: row.text(6)?,
            due_at_millis: row.opt_time(7)?,
            due_first_date,
            recurrence: Recurrence::of_fields(&fields),
            updated_at: row.time(8)?,
        });
    }
    Ok(cards)
}

async fn query_meetings(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
    window: &CalendarFeedWindow<'_>,
) -> Result<Vec<CalendarFeedMeeting>, StoreError> {
    let org = scope.org()?;
    let inherited = inherited_members_source(scope);
    let mut sql = scope.sql(
        "SELECT m.id, m.container_id, c.title, m.title, m.starts_at, \
         m.location, m.notes, m.updated_at \
         FROM course_meetings AS m \
         JOIN containers AS c ON c.id = m.container_id \
         JOIN workspaces AS w ON w.id = c.workspace_id \
         JOIN organizations AS o ON o.id = w.org_id \
         JOIN workspace_members AS wm \
           ON wm.workspace_id = w.id AND wm.user_id = ",
    );
    sql.bind(Id(user_id))
        .push_bind(" WHERE m.org_id = ", org.clone())
        .push_bind(" AND c.workspace_id = ", Id(workspace_id))
        .push_bind(" AND c.kind = ", ContainerKind::Course.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push_bind(" AND m.starts_at >= ", Time(window.min_millis))
        .push_bind(" AND m.starts_at <= ", Time(window.max_millis))
        .push_bind(" AND w.org_id = ", org.clone())
        .push_bind(" AND o.kind = ", OrgKind::Shared.as_str())
        .push_bind(" AND o.is_system = ", false)
        .push_bind(" AND w.is_system = ", false)
        .push(" AND w.deleted_at IS NULL")
        .push(" AND o.deleted_at IS NULL")
        .push(&scope.same_organization(&[("m", "c"), ("c", "w"), ("wm", "w")]));
    push_container_read_filter(&mut sql, scope, org, &inherited);
    sql.push_bind(
        " ORDER BY CASE WHEN m.starts_at >= ",
        Time(window.now_millis),
    )
    .push(" THEN 0 ELSE 1 END ASC, CASE WHEN m.starts_at >= ")
    .bind(Time(window.now_millis))
    .push(" THEN m.starts_at END ASC, m.starts_at DESC, m.id ASC LIMIT ")
    .bind(window.limit);

    let rows = scope.fetch_all(sql).await?;
    rows.iter().map(meeting_from_row).collect()
}

async fn query_exams(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
    window: &CalendarFeedWindow<'_>,
) -> Result<Vec<CalendarFeedExam>, StoreError> {
    let org = scope.org()?;
    let inherited = inherited_members_source(scope);
    let mut sql = scope.sql(
        "SELECT e.id, e.container_id, c.title, e.title, e.exam_date, \
         e.description, e.updated_at \
         FROM course_exams AS e \
         JOIN containers AS c ON c.id = e.container_id \
         JOIN workspaces AS w ON w.id = c.workspace_id \
         JOIN organizations AS o ON o.id = w.org_id \
         JOIN workspace_members AS wm \
           ON wm.workspace_id = w.id AND wm.user_id = ",
    );
    sql.bind(Id(user_id))
        .push_bind(" WHERE e.org_id = ", org.clone())
        .push_bind(" AND c.workspace_id = ", Id(workspace_id))
        .push_bind(" AND c.kind = ", ContainerKind::Course.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push(" AND e.exam_date IS NOT NULL")
        .push_bind(" AND e.exam_date >= ", window.min_date)
        .push_bind(" AND e.exam_date <= ", window.max_date)
        .push_bind(" AND w.org_id = ", org.clone())
        .push_bind(" AND o.kind = ", OrgKind::Shared.as_str())
        .push_bind(" AND o.is_system = ", false)
        .push_bind(" AND w.is_system = ", false)
        .push(" AND w.deleted_at IS NULL")
        .push(" AND o.deleted_at IS NULL")
        .push(&scope.same_organization(&[("e", "c"), ("c", "w"), ("wm", "w")]));
    push_container_read_filter(&mut sql, scope, org, &inherited);
    sql.push_bind(" ORDER BY CASE WHEN e.exam_date >= ", window.today_date)
        .push(" THEN 0 ELSE 1 END ASC, CASE WHEN e.exam_date >= ")
        .bind(window.today_date)
        .push(" THEN e.exam_date END ASC, e.exam_date DESC, e.id ASC LIMIT ")
        .bind(window.limit);

    let rows = scope.fetch_all(sql).await?;
    rows.iter().map(exam_from_row).collect()
}

async fn query_reviews(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
    window: &CalendarFeedWindow<'_>,
) -> Result<Vec<CalendarFeedReview>, StoreError> {
    let org = scope.org()?;
    let inherited = inherited_members_source(scope);
    let mut sql = scope.sql(
        "SELECT ur.id, ur.unit_id, ur.container_id, c.title, b.title, \
         ur.scheduled_date, CAST(ur.interval_days AS BIGINT), ur.updated_at \
         FROM unit_reviews AS ur \
         JOIN blocks AS b ON b.id = ur.unit_id \
         JOIN containers AS c ON c.id = b.container_id \
         JOIN workspaces AS w ON w.id = c.workspace_id \
         JOIN organizations AS o ON o.id = w.org_id \
         JOIN workspace_members AS wm \
           ON wm.workspace_id = w.id AND wm.user_id = ur.user_id \
         WHERE ur.user_id = ",
    );
    sql.bind(Id(user_id))
        .push_bind(" AND ur.org_id = ", org.clone())
        .push(" AND ur.completed_at IS NULL")
        .push_bind(" AND ur.scheduled_date >= ", window.min_date)
        .push_bind(" AND ur.scheduled_date <= ", window.max_date)
        .push(" AND b.container_id = ur.container_id")
        .push_bind(" AND b.type = ", BlockType::Unit.as_str())
        .push_bind(" AND c.workspace_id = ", Id(workspace_id))
        .push_bind(" AND c.kind = ", ContainerKind::Course.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push_bind(" AND w.org_id = ", org.clone())
        .push_bind(" AND o.kind = ", OrgKind::Shared.as_str())
        .push_bind(" AND o.is_system = ", false)
        .push_bind(" AND w.is_system = ", false)
        .push(" AND w.deleted_at IS NULL")
        .push(" AND o.deleted_at IS NULL")
        .push(&scope.same_organization(&[("ur", "b"), ("b", "c"), ("c", "w"), ("wm", "w")]));
    push_enrolled_course_filter(&mut sql, scope, org, &inherited);
    sql.push_bind(
        " ORDER BY CASE WHEN ur.scheduled_date >= ",
        window.today_date,
    )
    .push(" THEN 0 ELSE 1 END ASC, CASE WHEN ur.scheduled_date >= ")
    .bind(window.today_date)
    .push(" THEN ur.scheduled_date END ASC, ur.scheduled_date DESC, ur.id ASC LIMIT ")
    .bind(window.limit);

    let rows = scope.fetch_all(sql).await?;
    rows.iter().map(review_from_row).collect()
}

/// Restricts container rows `c` to those the workspace member `wm` holds read permission
/// (`ContainerPermission::View`) on: open non-template containers for non-guests, explicit
/// `container_members`, or team-inherited membership for non-guests.
fn push_container_read_filter(
    sql: &mut Sql,
    scope: &Scope<'_>,
    org: Param,
    inherited: &SqlFragment,
) {
    sql.push(" AND ((wm.role <> ")
        .bind(WorkspaceRole::Guest.as_str())
        .push_bind(" AND c.visibility = ", ContainerVisibility::Open.as_str())
        .push(
            ") OR EXISTS (SELECT 1 FROM container_members AS cm \
             WHERE cm.container_id = c.id AND cm.user_id = wm.user_id",
        )
        .push(&scope.same_organization(&[("cm", "c")]))
        .push(") OR (wm.role <> ")
        .bind(WorkspaceRole::Guest.as_str())
        .push(" AND EXISTS (SELECT 1 FROM ")
        .push(inherited)
        .push(" AS im WHERE im.container_id = c.id AND im.user_id = wm.user_id")
        .push_bind(" AND im.org_id = ", org)
        .push(&scope.same_organization(&[("im", "c")]))
        .push(")))");
}

/// Restricts course rows `c` to those where the workspace member `wm` holds active course
/// enrollment (direct `container_members` or non-guest team membership).
fn push_enrolled_course_filter(
    sql: &mut Sql,
    scope: &Scope<'_>,
    org: Param,
    inherited: &SqlFragment,
) {
    sql.push(
        " AND (EXISTS (SELECT 1 FROM container_members AS cm \
         WHERE cm.container_id = c.id AND cm.user_id = wm.user_id",
    )
    .push(&scope.same_organization(&[("cm", "c")]))
    .push(") OR (wm.role <> ")
    .bind(WorkspaceRole::Guest.as_str())
    .push(" AND EXISTS (SELECT 1 FROM ")
    .push(inherited)
    .push(" AS im WHERE im.container_id = c.id AND im.user_id = wm.user_id")
    .push_bind(" AND im.org_id = ", org)
    .push(&scope.same_organization(&[("im", "c")]))
    .push(")))");
}

fn meeting_from_row(row: &Row) -> Result<CalendarFeedMeeting, StoreError> {
    Ok(CalendarFeedMeeting {
        meeting_id: row.id(0)?,
        course_id: row.id(1)?,
        course_title: row.text(2)?,
        title: row.text(3)?,
        starts_at: row.time(4)?,
        location: row.text(5)?,
        notes: row.text(6)?,
        updated_at: row.time(7)?,
    })
}

fn exam_from_row(row: &Row) -> Result<CalendarFeedExam, StoreError> {
    Ok(CalendarFeedExam {
        exam_id: row.id(0)?,
        course_id: row.id(1)?,
        course_title: row.text(2)?,
        title: row.text(3)?,
        exam_date: row.text(4)?,
        description: row.text(5)?,
        updated_at: row.time(6)?,
    })
}

fn review_from_row(row: &Row) -> Result<CalendarFeedReview, StoreError> {
    let raw_interval = row.int(6)?;
    let interval_days = u32::try_from(raw_interval).unwrap_or(1).max(1);
    Ok(CalendarFeedReview {
        review_id: row.id(0)?,
        unit_id: row.id(1)?,
        course_id: row.id(2)?,
        course_title: row.text(3)?,
        unit_title: row.text(4)?,
        scheduled_date: row.text(5)?,
        interval_days,
        updated_at: row.time(7)?,
    })
}
