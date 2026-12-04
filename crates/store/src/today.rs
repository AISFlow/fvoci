//! Workspace and account-wide `'Today'` queries (`workspace_today`) plus background
//! `D-1` / due-day card reminder candidates and idempotent delivery (`due_reminder_sent`).

use fvoci_model::BlockFields;
use fvoci_model::{
    BlockType, ContainerKind, ContainerKinds, ContainerVisibility, DiaryDate, DueReminderKind,
    OrgKind, Recurrence, TODAY_SECTION_LIMIT, TodayCardItem, TodayMeetingItem, TodayReviewEntry,
    TodayUnitEntry, TodayWorkspaceMeta, WorkspaceRole, WorkspaceToday, days_between, new_id,
};

use crate::Store;
use crate::card_numbers;
use crate::containers::inherited_members_source;
use crate::db::{Id, OptTime, Row, Scope, Sql, SqlFragment, Time};
use crate::directory::org_kind;
use crate::error::StoreError;
use crate::notification_outbox::keep_newest;

/// Candidate incomplete assigned card inspected by background `D-1` / due-day reminder sweeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueSoonCardCandidate {
    /// Organization owning the board.
    pub org_id: String,
    /// Whether the owning organization is shared or a personal space.
    pub org_kind: OrgKind,
    /// Workspace owning the board.
    pub workspace_id: String,
    /// Board container identifier.
    pub board_id: String,
    /// Board display title (for reminder emails on shared organizations).
    pub board_title: String,
    /// Card block identifier.
    pub card_id: String,
    /// Card title (for reminder emails on shared organizations).
    pub card_title: String,
    /// Assigned user identifier.
    pub user_id: String,
    /// Assigned user's email address (empty if unset; never mailed for personal spaces).
    pub user_email: String,
    /// Indexed `YYYY-MM-DD` date (`blocks.due_date`).
    pub due_date: String,
    /// Exact due timestamp in milliseconds (`blocks.due_at`), if the property holds
    /// a timestamp rather than a calendar date.
    pub due_millis: Option<i64>,
    /// User's configured time-zone setting (`"auto"` or an IANA zone name).
    pub user_time_zone: String,
    /// User's configured language setting (`"auto"` or a BCP 47 tag).
    pub user_language: String,
}

/// Time window parameters for evaluating `'Today'` in a workspace.
pub struct TodayWindow<'a, F> {
    /// Caller's current calendar day (`YYYY-MM-DD`).
    pub today: DiaryDate,
    /// Upper bound calendar day (`YYYY-MM-DD`) for due-soon cards (e.g. `today + 1 day`).
    pub soon_date: &'a str,
    /// Upper bound SQL `due_date` (`YYYY-MM-DD`) accounting for UTC+14/UTC-12 offset on
    /// timestamp due dates (`soon_date + 1 day`).
    pub sql_max_due_date: &'a str,
    /// Current epoch milliseconds (lower bound for upcoming meetings).
    pub now_millis: i64,
    /// Upper bound epoch milliseconds for upcoming meetings (e.g. `now + 48h`).
    pub meetings_until_millis: i64,
    /// Converts a timestamp `due_millis` into the caller's local `YYYY-MM-DD` date.
    pub day_of_millis: F,
}

impl<F> std::fmt::Debug for TodayWindow<'_, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TodayWindow")
            .field("today", &self.today)
            .field("soon_date", &self.soon_date)
            .field("sql_max_due_date", &self.sql_max_due_date)
            .field("now_millis", &self.now_millis)
            .field("meetings_until_millis", &self.meetings_until_millis)
            .finish_non_exhaustive()
    }
}

impl Store {
    /// Computes the `'Today'` summary for `user_id` inside `workspace_id` on an
    /// organization-scoped handle. Its trips are those of a caller that reaches trips
    /// (`kinds`): a token, which reaches no trip, gets none.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle names no organization, and
    /// [`StoreError::Database`] if any query fails.
    pub async fn workspace_today<F>(
        &self,
        workspace_id: &str,
        workspace: TodayWorkspaceMeta,
        user_id: &str,
        window: &TodayWindow<'_, F>,
        kinds: ContainerKinds,
    ) -> Result<WorkspaceToday, StoreError>
    where
        F: Fn(i64) -> Option<String>,
    {
        let today_str = window.today.to_string();
        let (cards, has_more_cards) = self
            .workspace_today_cards(workspace_id, &workspace, user_id, &today_str, window)
            .await?;

        let learning = self
            .get_workspace_learning_today(workspace_id, user_id, window.today)
            .await?;
        let mut all_units =
            Vec::with_capacity(learning.today_units.len() + learning.overdue_units.len());
        all_units.extend(learning.overdue_units);
        all_units.extend(learning.today_units);
        let has_more_units = all_units.len() > TODAY_SECTION_LIMIT;
        all_units.truncate(TODAY_SECTION_LIMIT);
        let units = all_units
            .into_iter()
            .map(|unit| TodayUnitEntry {
                unit,
                workspace: workspace.clone(),
            })
            .collect();

        let mut all_reviews = self
            .list_workspace_today_reviews(workspace_id, user_id, &today_str)
            .await?;
        let has_more_reviews = all_reviews.len() > TODAY_SECTION_LIMIT;
        all_reviews.truncate(TODAY_SECTION_LIMIT);
        let reviews = all_reviews
            .into_iter()
            .map(|review| TodayReviewEntry {
                review,
                workspace: workspace.clone(),
            })
            .collect();

        let (meetings, has_more_meetings) = self
            .workspace_today_meetings(
                workspace_id,
                &workspace,
                user_id,
                window.now_millis,
                window.meetings_until_millis,
            )
            .await?;

        let trip_today = if kinds.holds(ContainerKind::Trip) {
            self.workspace_today_trips(workspace_id, &workspace, user_id, &today_str)
                .await?
        } else {
            crate::trips::empty_today_trips()
        };

        Ok(WorkspaceToday {
            today: today_str,
            workspace,
            cards,
            has_more_cards,
            units,
            has_more_units,
            reviews,
            has_more_reviews,
            meetings,
            has_more_meetings,
            trips: trip_today.trips,
            has_more_trips: trip_today.has_more_trips,
            trip_cancel_warnings: trip_today.cancel_warnings,
            has_more_trip_cancel_warnings: trip_today.has_more_cancel_warnings,
        })
    }

    async fn workspace_today_cards<F>(
        &self,
        workspace_id: &str,
        workspace: &TodayWorkspaceMeta,
        user_id: &str,
        today_str: &str,
        window: &TodayWindow<'_, F>,
    ) -> Result<(Vec<TodayCardItem>, bool), StoreError>
    where
        F: Fn(i64) -> Option<String>,
    {
        let fetch_limit = i64::try_from(TODAY_SECTION_LIMIT + 32).unwrap_or(132);
        self.with_conn(async |scope| {
            let org = scope.org()?;
            let inherited = inherited_members_source(scope);
            let mut sql = scope.sql(
                "SELECT b.id, b.number, b.title, b.fields, c.id, c.title, c.icon, \
                 b.due_date, b.due_at, b.updated_at \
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
                .push_bind(" AND b.due_date <= ", window.sql_max_due_date)
                .push_bind(" AND w.org_id = ", org.clone())
                .push(" AND w.deleted_at IS NULL")
                .push(" AND o.deleted_at IS NULL")
                .push(&scope.same_organization(&[
                    ("ca", "b"),
                    ("b", "c"),
                    ("c", "w"),
                    ("wm", "w"),
                ]));
            push_board_read_filter(&mut sql, scope, Some(org), &inherited);
            sql.push_bind(
                " ORDER BY b.due_date ASC, b.created_at ASC, b.id ASC LIMIT ",
                fetch_limit,
            );

            let mut matched = Vec::new();
            for row in scope.fetch_all(sql).await? {
                if let Some(item) = today_card_from_row(
                    &row,
                    workspace,
                    today_str,
                    window.soon_date,
                    &window.day_of_millis,
                )? {
                    matched.push(item);
                }
            }
            matched.sort_by(|a, b| {
                a.due_date
                    .cmp(&b.due_date)
                    .then_with(|| a.card_id.cmp(&b.card_id))
            });
            let has_more = matched.len() > TODAY_SECTION_LIMIT;
            matched.truncate(TODAY_SECTION_LIMIT);
            Ok((matched, has_more))
        })
        .await
    }

    async fn workspace_today_meetings(
        &self,
        workspace_id: &str,
        workspace: &TodayWorkspaceMeta,
        user_id: &str,
        now_millis: i64,
        until_millis: i64,
    ) -> Result<(Vec<TodayMeetingItem>, bool), StoreError> {
        let fetch_limit = i64::try_from(TODAY_SECTION_LIMIT + 1).unwrap_or(101);
        self.with_conn(async |scope| {
            let org = scope.org()?;
            let inherited = inherited_members_source(scope);
            let mut sql = scope.sql(
                "SELECT m.id, m.container_id, c.title, m.title, m.starts_at, m.location \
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
                .push_bind(" AND m.starts_at >= ", Time(now_millis))
                .push_bind(" AND m.starts_at <= ", Time(until_millis))
                .push_bind(" AND w.org_id = ", org.clone())
                .push(" AND w.deleted_at IS NULL")
                .push(" AND o.deleted_at IS NULL")
                .push(&scope.same_organization(&[("m", "c"), ("c", "w"), ("wm", "w")]))
                .push(
                    " AND (EXISTS (SELECT 1 FROM container_members AS cm \
                     WHERE cm.container_id = c.id AND cm.user_id = wm.user_id",
                )
                .push(&scope.same_organization(&[("cm", "c")]))
                .push(") OR (wm.role <> ")
                .bind(WorkspaceRole::Guest.as_str())
                .push(" AND EXISTS (SELECT 1 FROM ")
                .push(&inherited)
                .push(" AS im WHERE im.container_id = c.id AND im.user_id = wm.user_id")
                .push_bind(" AND im.org_id = ", org)
                .push(&scope.same_organization(&[("im", "c")]))
                .push("))) ORDER BY m.starts_at ASC, m.id ASC LIMIT ")
                .bind(fetch_limit);

            let mut meetings = Vec::new();
            for row in scope.fetch_all(sql).await? {
                meetings.push(TodayMeetingItem {
                    meeting_id: row.id(0)?,
                    container_id: row.id(1)?,
                    course_title: row.text(2)?,
                    title: row.text(3)?,
                    starts_at: row.time(4)?,
                    ends_at: None,
                    location: row.text(5)?,
                    workspace: workspace.clone(),
                });
            }
            let has_more = meetings.len() > TODAY_SECTION_LIMIT;
            meetings.truncate(TODAY_SECTION_LIMIT);
            Ok((meetings, has_more))
        })
        .await
    }

    /// Lists up to `limit` incomplete board card assignments whose `due_date` lies within
    /// `[min_due_date, max_due_date]` across all live shared and personal organizations
    /// reachable by this handle, filtering out diaries, templates, deleted workspaces/orgs,
    /// revoked/suspended accounts, and users who disabled `notify_due`, in the order of
    /// `(due_date, card_id, user_id)` after `after`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn due_soon_card_candidates(
        &self,
        min_due_date: Option<&str>,
        max_due_date: &str,
        after: Option<(&str, &str, &str)>,
        limit: i64,
    ) -> Result<Vec<DueSoonCardCandidate>, StoreError> {
        self.with_conn(async |scope| {
            let inherited = inherited_members_source(scope);
            let mut sql = scope.sql(
                "SELECT w.org_id, o.kind, c.workspace_id, c.id, c.title, b.id, b.title, \
                 ca.user_id, u.email, b.due_date, b.due_at, COALESCE(us.time_zone, 'auto'), \
                 COALESCE(us.language, 'auto') \
                 FROM card_assignees AS ca \
                 JOIN blocks AS b ON b.id = ca.card_id AND b.container_id = ca.container_id \
                 JOIN containers AS c ON c.id = ca.container_id \
                 JOIN workspaces AS w ON w.id = c.workspace_id \
                 JOIN organizations AS o ON o.id = w.org_id \
                 JOIN users AS u ON u.id = ca.user_id \
                 JOIN workspace_members AS wm \
                   ON wm.workspace_id = w.id AND wm.user_id = ca.user_id \
                 LEFT JOIN user_settings AS us ON us.user_id = u.id \
                 WHERE ca.org_id = w.org_id \
                   AND b.type = ",
            );
            sql.bind(BlockType::Card.as_str())
                .push_bind(" AND b.is_done = ", false)
                .push(" AND b.due_date IS NOT NULL");
            if let Some(min_date) = min_due_date {
                sql.push_bind(" AND b.due_date >= ", min_date);
            }
            sql.push_bind(" AND b.due_date <= ", max_due_date)
                .push_bind(" AND c.kind = ", ContainerKind::Board.as_str())
                .push_bind(" AND c.is_template = ", false)
                .push(" AND w.deleted_at IS NULL")
                .push(" AND o.deleted_at IS NULL")
                .push(" AND u.deleted_at IS NULL")
                .push(" AND u.erased_at IS NULL")
                .push(" AND u.processing_suspended_at IS NULL")
                .push_bind(" AND COALESCE(us.notify_due, ", true)
                .push_bind(") = ", true)
                .push(&scope.same_organization(&[
                    ("ca", "b"),
                    ("b", "c"),
                    ("c", "w"),
                    ("wm", "w"),
                ]));
            push_board_read_filter(&mut sql, scope, None, &inherited);
            push_not_reminded_on_due_day(&mut sql, scope);
            if let Some((due_date, card_id, user_id)) = after {
                sql.push_bind(" AND (b.due_date > ", due_date)
                    .push_bind(" OR (b.due_date = ", due_date)
                    .push_bind(" AND (b.id > ", Id(card_id))
                    .push_bind(" OR (b.id = ", Id(card_id))
                    .push_bind(" AND ca.user_id > ", Id(user_id))
                    .push("))))");
            }
            sql.push_bind(
                " ORDER BY b.due_date ASC, b.id ASC, ca.user_id ASC LIMIT ",
                limit,
            );

            scope
                .fetch_all(sql)
                .await?
                .iter()
                .map(candidate_from_row)
                .collect()
        })
        .await
    }

    /// Atomically verifies `candidate` is still an active, incomplete, readable board card
    /// with the same due date, records `(org_id, user_id, block_id, local_due_date,
    /// reminder_kind)` in `due_reminder_sent`, and inserts one in-app notification
    /// (`due_soon` for `D-1`, `due_today` for due day). Returns `false` if already sent,
    /// if the user disabled `notify_due`, or if eligibility changed concurrently.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails.
    pub async fn notify_due_soon_card(
        &self,
        candidate: &DueSoonCardCandidate,
        local_due_date: &str,
        reminder_kind: DueReminderKind,
        now: i64,
        most_of_a_person: i64,
    ) -> Result<bool, StoreError> {
        self.transaction(async |scope| {
            let mut pref_sql = scope.sql("SELECT notify_due FROM user_settings WHERE user_id = ");
            pref_sql.bind(Id(&candidate.user_id));
            if let Some(row) = scope.fetch_optional(pref_sql).await?
                && !row.bool(0)?
            {
                return Ok(false);
            }

            if !card_still_eligible(scope, candidate, ReminderWay::InApp).await? {
                return Ok(false);
            }

            let claimed = claim_due_reminder_in_tx(
                scope,
                &ReminderClaim {
                    org_id: &candidate.org_id,
                    user_id: &candidate.user_id,
                    block_id: &candidate.card_id,
                    due_date: local_due_date,
                    due_at: candidate.due_millis,
                    kind: reminder_kind,
                },
                now,
            )
            .await?;
            if !claimed {
                return Ok(false);
            }

            let notif_id = new_id();
            let mut insert = scope.sql(
                "INSERT INTO notifications (recipient_id, id, org_id, kind, source_id, \
                 block_id, container_id, actor_id, made_by, created_at, updated_at, times, \
                 doers, counted, read_at) VALUES (",
            );
            insert
                .bind(Id(&candidate.user_id))
                .push_bind(", ", Id(&notif_id))
                .push_bind(", ", Id(&candidate.org_id))
                .push_bind(", ", reminder_kind.notification_kind().as_str())
                .push_bind(", ", Id(&candidate.card_id))
                .push_bind(", ", Id(&candidate.card_id))
                .push_bind(", ", Id(&candidate.board_id))
                .push(", NULL, NULL")
                .push_bind(", ", Time(now))
                .push_bind(", ", Time(now))
                .push(", 1, '[]', '[]', NULL)");
            scope.execute(insert).await?;
            keep_newest(scope, &candidate.user_id, most_of_a_person).await?;
            Ok(true)
        })
        .await
    }

    /// Re-verifies, before each attempt to mail the reminder of `candidate` (its first
    /// too, which may have waited for its turn), that it may still be mailed: the card is
    /// still an incomplete, assigned, readable board card with the same due point, of a
    /// shared organization and workspace that are no system's, and its assignee still
    /// has the address the reminder is written to and has not turned due-date
    /// reminders off (`notifyDue`).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn is_due_reminder_mail_still_eligible(
        &self,
        candidate: &DueSoonCardCandidate,
    ) -> Result<bool, StoreError> {
        self.with_conn(async |scope| card_still_eligible(scope, candidate, ReminderWay::Mail).await)
            .await
    }

    /// Claims one deduplication slot in `due_reminder_sent` for an arbitrary entity
    /// (`block_id`, such as a card or future Trip lodging item). Returns `true` if this
    /// call recorded the first delivery for `(org_id, user_id, block_id, due_date, kind)`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails.
    pub async fn claim_due_reminder(
        &self,
        org_id: &str,
        user_id: &str,
        block_id: &str,
        due_date: &str,
        kind: DueReminderKind,
        now: i64,
    ) -> Result<bool, StoreError> {
        self.with_write_conn(async |scope| {
            let claim = ReminderClaim {
                org_id,
                user_id,
                block_id,
                due_date,
                due_at: None,
                kind,
            };
            claim_due_reminder_in_tx(scope, &claim, now).await
        })
        .await
    }

    /// Forgets the reminders recorded in `due_reminder_sent` before `sent_before`,
    /// among the rows this handle reaches: a row is asked about only while its due date
    /// is a day or two away, so one older than that holds nothing back. So the rows of
    /// a card that repeats in place (`advance_due`), one pair a cycle, and of what is
    /// gone for good do not pile up. Returns how many went.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails.
    pub async fn forget_due_reminders_sent_before(
        &self,
        sent_before: i64,
    ) -> Result<u64, StoreError> {
        self.with_write_conn(async |scope| {
            let mut sql = scope.sql("DELETE FROM due_reminder_sent WHERE sent_at < ");
            sql.changing_no_access().bind(Time(sent_before));
            scope.execute(sql).await
        })
        .await
    }
}

/// One reminder of a due date to record in `due_reminder_sent`: of `block_id` (a card,
/// or another thing that has a due date), to `user_id`, for the due day `due_date` in
/// the recipient's own days, and the due time `due_at` where the due point is one.
struct ReminderClaim<'a> {
    org_id: &'a str,
    user_id: &'a str,
    block_id: &'a str,
    due_date: &'a str,
    due_at: Option<i64>,
    kind: DueReminderKind,
}

/// Inserts a deduplication ledger row into `due_reminder_sent`, returning `true` only on
/// the first insertion for `(org_id, user_id, block_id, due_date, kind)`.
async fn claim_due_reminder_in_tx(
    scope: &mut Scope<'_>,
    claim: &ReminderClaim<'_>,
    now: i64,
) -> Result<bool, StoreError> {
    let mut sql = scope.sql(
        "INSERT INTO due_reminder_sent \
         (org_id, user_id, block_id, due_date, kind, sent_at, due_at) VALUES (",
    );
    sql.changing_no_access()
        .bind(Id(claim.org_id))
        .push_bind(", ", Id(claim.user_id))
        .push_bind(", ", Id(claim.block_id))
        .push_bind(", ", claim.due_date)
        .push_bind(", ", claim.kind.as_str())
        .push_bind(", ", Time(now))
        .push_bind(", ", OptTime(claim.due_at))
        .push(") ON CONFLICT (org_id, user_id, block_id, due_date, kind) DO NOTHING");
    Ok(scope.execute(sql).await? > 0)
}

/// How a reminder of a due date reaches its recipient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReminderWay {
    /// An in-app notification, in personal spaces too.
    InApp,
    /// An email: only from a shared organization that is no system's, to the address
    /// the sweep read, while the recipient keeps due-date reminders on.
    Mail,
}

/// Verifies that the card is still incomplete, assigned to `candidate.user_id`, on a
/// live non-template board (never a diary), readable by the user, in an active
/// workspace/organization, for an active non-suspended account whose due-date
/// reminders are on, and still carries the exact due date/timestamp evaluated by the
/// sweep; for `way` [`ReminderWay::Mail`], also of a shared organization and workspace
/// that are no system's, to the address the reminder is written to.
async fn card_still_eligible(
    scope: &mut Scope<'_>,
    candidate: &DueSoonCardCandidate,
    way: ReminderWay,
) -> Result<bool, StoreError> {
    let inherited = inherited_members_source(scope);
    let mut sql = scope.sql(
        "SELECT 1 FROM blocks AS b \
         JOIN card_assignees AS ca \
           ON ca.card_id = b.id AND ca.container_id = b.container_id \
         JOIN containers AS c ON c.id = b.container_id \
         JOIN workspaces AS w ON w.id = c.workspace_id \
         JOIN organizations AS o ON o.id = w.org_id \
         JOIN users AS u ON u.id = ca.user_id \
         JOIN workspace_members AS wm \
           ON wm.workspace_id = w.id AND wm.user_id = ca.user_id \
         LEFT JOIN user_settings AS us ON us.user_id = u.id \
         WHERE b.id = ",
    );
    sql.bind(Id(&candidate.card_id))
        .push_bind(" AND b.container_id = ", Id(&candidate.board_id))
        .push_bind(" AND b.type = ", BlockType::Card.as_str())
        .push_bind(" AND b.is_done = ", false)
        .push_bind(" AND b.due_date = ", &candidate.due_date);
    match candidate.due_millis {
        Some(millis) => {
            sql.push_bind(" AND b.due_at = ", Time(millis));
        }
        None => {
            sql.push(" AND b.due_at IS NULL");
        }
    }
    sql.push_bind(" AND ca.user_id = ", Id(&candidate.user_id))
        .push_bind(" AND ca.org_id = ", Id(&candidate.org_id))
        .push_bind(" AND c.kind = ", ContainerKind::Board.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push_bind(" AND w.org_id = ", Id(&candidate.org_id))
        .push(" AND w.deleted_at IS NULL")
        .push(" AND o.deleted_at IS NULL")
        .push(" AND u.deleted_at IS NULL")
        .push(" AND u.erased_at IS NULL")
        .push(" AND u.processing_suspended_at IS NULL")
        .push_bind(" AND COALESCE(us.notify_due, ", true)
        .push_bind(") = ", true)
        .push(&scope.same_organization(&[("ca", "b"), ("b", "c"), ("c", "w"), ("wm", "w")]));
    if way == ReminderWay::Mail {
        sql.push_bind(" AND o.kind = ", OrgKind::Shared.as_str())
            .push_bind(" AND o.is_system = ", false)
            .push_bind(" AND w.is_system = ", false)
            .push_bind(" AND u.email = ", &candidate.user_email);
    }
    push_board_read_filter(&mut sql, scope, None, &inherited);
    scope.exists(sql).await
}

/// Appends the container-readability predicate for board `c`, assignee `ca`, and
/// workspace member `wm`.
fn push_board_read_filter(
    sql: &mut Sql,
    scope: &Scope<'_>,
    org_param: Option<crate::db::Param>,
    inherited: &SqlFragment,
) {
    sql.push(" AND ((wm.role <> ")
        .bind(WorkspaceRole::Guest.as_str())
        .push_bind(" AND c.visibility = ", ContainerVisibility::Open.as_str())
        .push(
            ") OR EXISTS (SELECT 1 FROM container_members AS cm \
             WHERE cm.container_id = c.id AND cm.user_id = ca.user_id",
        )
        .push(&scope.same_organization(&[("cm", "c")]))
        .push(") OR (wm.role <> ")
        .bind(WorkspaceRole::Guest.as_str())
        .push(" AND EXISTS (SELECT 1 FROM ")
        .push(inherited)
        .push(" AS im WHERE im.container_id = c.id AND im.user_id = ca.user_id");
    match org_param {
        Some(org) => {
            sql.push_bind(" AND im.org_id = ", org);
        }
        None => {
            sql.push(" AND im.org_id = w.org_id");
        }
    }
    sql.push(&scope.same_organization(&[("im", "c")]))
        .push(")))");
}

/// Skips the cards whose assignee was reminded on the due day of their due point as
/// it is now: then the day before is gone in the assignee's days too, and nothing is
/// left to send. A due date is matched by its day, and a due time by the time itself
/// (`due_reminder_sent.due_at`), so that the reminders of an occurrence before (a card
/// that repeats in place keeps its identifier) skip none of the next.
fn push_not_reminded_on_due_day(sql: &mut Sql, scope: &Scope<'_>) {
    sql.push(
        " AND NOT EXISTS (SELECT 1 FROM due_reminder_sent AS dr \
         WHERE dr.org_id = w.org_id AND dr.user_id = ca.user_id AND dr.block_id = b.id \
           AND dr.kind = ",
    )
    .bind(DueReminderKind::DueDay.as_str())
    .push(
        " AND ((b.due_at IS NULL AND dr.due_at IS NULL AND dr.due_date = b.due_date) \
           OR dr.due_at = b.due_at)",
    )
    .push(&scope.same_organization(&[("dr", "b")]))
    .push(")");
}

fn candidate_from_row(row: &Row) -> Result<DueSoonCardCandidate, StoreError> {
    Ok(DueSoonCardCandidate {
        org_id: row.id(0)?,
        org_kind: org_kind(row, 1)?,
        workspace_id: row.id(2)?,
        board_id: row.id(3)?,
        board_title: row.text(4)?,
        card_id: row.id(5)?,
        card_title: row.text(6)?,
        user_id: row.id(7)?,
        user_email: row.text(8)?,
        due_date: row.text(9)?,
        due_millis: row.opt_time(10)?,
        user_time_zone: row.text(11)?,
        user_language: row.text(12)?,
    })
}

fn today_card_from_row<F>(
    row: &Row,
    workspace: &TodayWorkspaceMeta,
    today_str: &str,
    soon_date: &str,
    day_of_millis: &F,
) -> Result<Option<TodayCardItem>, StoreError>
where
    F: Fn(i64) -> Option<String>,
{
    let fields = row.json_map(3, "fields")?;
    if fields.says_template() {
        return Ok(None);
    }
    let stored_due_date = row.text(7)?;
    let due_at_millis = row.opt_time(8)?;
    let due_date = match due_at_millis {
        Some(ms) => day_of_millis(ms).unwrap_or(stored_due_date),
        None => stored_due_date,
    };
    if due_date.as_str() > soon_date {
        return Ok(None);
    }
    let delta = days_between(&due_date, today_str).unwrap_or(0);
    let overdue_days = i32::try_from(delta).unwrap_or(if delta > 0 { i32::MAX } else { i32::MIN });
    let icon = fields
        .get("icon")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let recurrence = Recurrence::of_fields(&fields);
    Ok(Some(TodayCardItem {
        card_id: row.id(0)?,
        card_number: card_numbers::number_from_row(row, 1)?,
        title: row.text(2)?,
        icon,
        board_id: row.id(4)?,
        board_title: row.text(5)?,
        board_icon: row.text(6)?,
        due_date,
        due_at_millis,
        overdue_days,
        recurrence,
        updated_at: row.time(9)?,
        workspace: workspace.clone(),
    }))
}
