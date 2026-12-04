//! Organization- and workspace-scoped personal time entry operations and shared summary
//! aggregation.
//!
//! Unlike the cross-organization session routes in [`super`], every method here runs on an
//! organization-scoped [`Store`] handle under `org_wall` RLS and binds strictly to one
//! `(org_id, workspace_id, user_id)` triple, so delegated callers (such as MCP personal API
//! tokens) can never read, edit, or delete entries outside a workspace they were granted.

use fvoci_model::{
    TimeEntry, TimeEntryKindTotals, TimeEntryList, TimeEntryPatch, TimeEntrySummary, is_id,
};

use super::{
    TIME_ENTRY_COLUMNS, TimeEntryFilter, TimeEntryPatchOutcome, apply_patch, empty_list,
    lock_user_if_in_use, parse_entry_kind, push_filter_clauses, user_present_in_active_org,
};
use crate::Store;
use crate::blocks::Paging;
use crate::db::{Id, OptTime, Scope, Sql, Time};
use crate::error::StoreError;

impl Store {
    /// Lists one page of `user_id`'s time entries belonging to `workspace_id` in this
    /// handle's organization, newest first (`started_at DESC, id DESC`), together with the
    /// aggregate summary from the same consistent read snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle names no organization, and
    /// [`StoreError::Database`] or [`StoreError::Corrupt`] if a query fails.
    pub async fn list_workspace_time_entries(
        &self,
        user_id: &str,
        workspace_id: &str,
        filter: &TimeEntryFilter<'_>,
        paging: Paging,
    ) -> Result<TimeEntryList, StoreError> {
        if !is_id(user_id)
            || !is_id(workspace_id)
            || filter.block_id.is_some_and(|id| !is_id(id))
            || filter.container_id.is_some_and(|id| !is_id(id))
        {
            return Ok(empty_list());
        }
        self.read_snapshot(async |snapshot| {
            let scope = snapshot.scope();
            let org_id = scope.org_id().ok_or(StoreError::NoOrganization)?;
            let mut list_sql = scope.sql([
                "SELECT ",
                TIME_ENTRY_COLUMNS,
                " FROM time_entries WHERE user_id = ",
            ]);
            push_workspace_filter(user_id, &org_id, workspace_id, filter, &mut list_sql);
            list_sql
                .push(" ORDER BY started_at DESC, id DESC")
                .push_page(paging);
            let entries: Vec<TimeEntry> = scope.all(list_sql).await?;
            let summary = read_summary_with(scope, filter, |sql| {
                push_workspace_filter(user_id, &org_id, workspace_id, filter, sql);
            })
            .await?;
            Ok(TimeEntryList { entries, summary })
        })
        .await
    }

    /// Updates mutable fields (`kind`, `started_at`, `ended_at`, `note`) of one of
    /// `user_id`'s time entries belonging to `workspace_id` in this handle's organization.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle names no organization, and
    /// [`StoreError::Database`] or [`StoreError::Corrupt`] if a statement fails.
    pub async fn patch_workspace_time_entry(
        &self,
        user_id: &str,
        workspace_id: &str,
        entry_id: &str,
        patch: &TimeEntryPatch,
        now: i64,
    ) -> Result<TimeEntryPatchOutcome, StoreError> {
        if !is_id(user_id) || !is_id(workspace_id) || !is_id(entry_id) {
            return Ok(TimeEntryPatchOutcome::NotFound);
        }
        self.transaction(async |scope| {
            let org_id = scope.org_id().ok_or(StoreError::NoOrganization)?;
            if !lock_user_if_in_use(scope, user_id).await? {
                return Ok(TimeEntryPatchOutcome::NotFound);
            }
            if !user_present_in_active_org(scope, user_id, &org_id).await? {
                return Ok(TimeEntryPatchOutcome::NotFound);
            }
            let mut select = scope.sql([
                "SELECT ",
                TIME_ENTRY_COLUMNS,
                " FROM time_entries WHERE id = ",
            ]);
            select
                .bind(Id(entry_id))
                .push_bind(" AND user_id = ", Id(user_id))
                .push_bind(" AND org_id = ", Id(&org_id))
                .push_bind(" AND workspace_id = ", Id(workspace_id));
            let Some(mut entry) = scope.first::<TimeEntry>(select).await? else {
                return Ok(TimeEntryPatchOutcome::NotFound);
            };
            apply_patch(&mut entry, patch);
            if entry
                .ended_at
                .is_some_and(|ended_at| ended_at < entry.started_at)
            {
                return Ok(TimeEntryPatchOutcome::EndedBeforeStarted);
            }
            entry.updated_at = now.max(entry.updated_at);
            let mut update = scope.sql("UPDATE time_entries SET kind = ");
            update
                .bind(entry.kind.as_str())
                .push_bind(", started_at = ", Time(entry.started_at))
                .push_bind(", ended_at = ", OptTime(entry.ended_at))
                .push_bind(", note = ", entry.note.as_str())
                .push_bind(", updated_at = ", Time(entry.updated_at))
                .push_bind(" WHERE id = ", Id(&entry.id))
                .push_bind(" AND user_id = ", Id(user_id))
                .push_bind(" AND org_id = ", Id(&org_id))
                .push_bind(" AND workspace_id = ", Id(workspace_id));
            scope.execute(update).await?;
            Ok(TimeEntryPatchOutcome::Updated(entry))
        })
        .await
    }

    /// Deletes one of `user_id`'s time entries belonging to `workspace_id` in this handle's
    /// organization. Returns `true` if a row was deleted, or `false` if no matching entry
    /// exists (including for another workspace, another user, or an invalid identifier).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle names no organization, and
    /// [`StoreError::Database`] if a statement fails.
    pub async fn delete_workspace_time_entry(
        &self,
        user_id: &str,
        workspace_id: &str,
        entry_id: &str,
    ) -> Result<bool, StoreError> {
        if !is_id(user_id) || !is_id(workspace_id) || !is_id(entry_id) {
            return Ok(false);
        }
        self.transaction(async |scope| {
            let org_id = scope.org_id().ok_or(StoreError::NoOrganization)?;
            if !lock_user_if_in_use(scope, user_id).await? {
                return Ok(false);
            }
            if !user_present_in_active_org(scope, user_id, &org_id).await? {
                return Ok(false);
            }
            let mut sql = scope.sql("DELETE FROM time_entries WHERE id = ");
            sql.bind(Id(entry_id))
                .push_bind(" AND user_id = ", Id(user_id))
                .push_bind(" AND org_id = ", Id(&org_id))
                .push_bind(" AND workspace_id = ", Id(workspace_id));
            Ok(scope.execute(sql).await? > 0)
        })
        .await
    }
}

fn push_workspace_filter(
    user_id: &str,
    org_id: &str,
    workspace_id: &str,
    filter: &TimeEntryFilter<'_>,
    sql: &mut Sql,
) {
    sql.bind(Id(user_id))
        .push_bind(" AND org_id = ", Id(org_id))
        .push_bind(" AND workspace_id = ", Id(workspace_id));
    push_filter_clauses(filter, sql);
}

pub(super) async fn read_summary_with(
    scope: &mut Scope<'_>,
    filter: &TimeEntryFilter<'_>,
    push_where: impl FnOnce(&mut Sql),
) -> Result<TimeEntrySummary, StoreError> {
    let mut sql = scope.sql(
        "SELECT kind, CAST(COUNT(*) AS BIGINT), \
         CAST(LEAST(COALESCE(SUM(CASE WHEN ended_at IS NOT NULL THEN ",
    );
    push_ms_in_window(&mut sql, filter);
    sql.push(" ELSE 0 END), 0), 9223372036854775807) AS BIGINT)");
    sql.push(" FROM time_entries WHERE user_id = ");
    push_where(&mut sql);
    sql.push(" GROUP BY kind");

    let mut by_kind = TimeEntryKindTotals::default();
    let mut count = 0_i64;
    for row in scope.fetch_all(sql).await? {
        let kind = parse_entry_kind(&row.text(0)?)?;
        count = count.saturating_add(row.int(1)?);
        by_kind.add(kind, row.int(2)?);
    }
    Ok(TimeEntrySummary {
        total_ms: by_kind.total(),
        by_kind,
        count,
    })
}

/// Pushes the milliseconds of an ended entry that fall in the filter's window: its
/// `[started_at, ended_at)` cut to `[from, to + 1)`, and none if they do not meet. A
/// day's total is so the time spent in that day, of an entry that ran over midnight too.
/// Two `timestamptz` subtract into an interval, whose seconds (`EXTRACT(EPOCH ...)`,
/// exact) are counted in milliseconds.
fn push_ms_in_window(sql: &mut Sql, filter: &TimeEntryFilter<'_>) {
    sql.push("GREATEST(0, EXTRACT(EPOCH FROM (");
    match filter.to {
        Some(to) => sql
            .push("LEAST(")
            .push_bind("ended_at, ", Time(to.saturating_add(1)))
            .push(")"),
        None => sql.push("ended_at"),
    };
    sql.push(" - ");
    match filter.from {
        Some(from) => sql
            .push("GREATEST(")
            .push_bind("started_at, ", Time(from))
            .push(")"),
        None => sql.push("started_at"),
    };
    sql.push(")) * 1000)");
}
