//! What a write of a trip asks inside its transaction, under the trip's lock
//! ([`super::lock_trip_container`]): that a list has room for one more row, that a linked
//! user works in the trip's workspace, and which files the trip's stops, bookings and
//! expenses attach.
//!
//! A stop, a booking or an expense puts down the files it attaches (`fileIds`) in
//! `file_refs` as a block puts down the files it shows, under its own id: a file one of
//! them attaches is not collected as unreferenced, and one that none attaches any more is
//! marked, to be collected after the grace period. A purge forgets the references of the
//! records that are gone ([`crate::file_refs::forget_gone_blocks`]).

use std::collections::BTreeSet;

use fvoci_model::{RefusalReason, Refusals, TripList};

use crate::db::{Id, LockRank, RowLock, Scope};
use crate::error::StoreError;
use crate::file_refs;

/// The table that holds `list`.
const fn table_of(list: TripList) -> &'static str {
    match list {
        TripList::Travelers => "trip_travelers",
        TripList::Stops => "trip_stops",
        TripList::Wishlist => "trip_wishlist",
        TripList::Bookings => "trip_bookings",
        TripList::Expenses => "trip_expenses",
        TripList::Tasks => "trip_tasks",
        TripList::Packing => "trip_packing_items",
        TripList::Contacts => "trip_contacts",
    }
}

/// Refuses a new row of `list` when the trip holds [`TripList::max_rows`] of it already.
/// Asked under the trip's lock, which every write of its rows takes first: two creates
/// cannot both see the last free place.
pub(super) async fn ensure_room(
    scope: &mut Scope<'_>,
    container_id: &str,
    list: TripList,
) -> Result<(), StoreError> {
    let mut sql = scope.sql([
        "SELECT COUNT(*) FROM ",
        table_of(list),
        " WHERE container_id = ",
    ]);
    sql.bind(Id(container_id))
        .push_bind(" AND org_id = ", scope.org()?);
    let count = scope.one::<i64>(sql, "trip list count").await?;
    if usize::try_from(count).unwrap_or(usize::MAX) >= list.max_rows() {
        return Err(StoreError::Refused(list.full()));
    }
    Ok(())
}

/// Refuses a traveler's `userId` that names no member of the trip's workspace (a guest
/// of it included): a traveler links only someone who can open the workspace.
pub(super) async fn ensure_workspace_member(
    scope: &mut Scope<'_>,
    container_id: &str,
    user_id: Option<&str>,
) -> Result<(), StoreError> {
    let Some(user_id) = user_id else {
        return Ok(());
    };
    let mut sql = scope.sql(
        "SELECT 1 FROM workspace_members m JOIN containers c ON c.workspace_id = m.workspace_id",
    );
    sql.push(&scope.same_organization(&[("c", "m")]))
        .push_bind(" WHERE c.id = ", Id(container_id))
        .push_bind(" AND m.user_id = ", Id(user_id));
    if scope.exists(sql).await? {
        return Ok(());
    }
    let mut refused = Refusals::new();
    refused.refuse(
        "userId",
        RefusalReason::Invalid,
        "userId does not name a member of this workspace",
    );
    Err(StoreError::Refused(refused))
}

/// Whether the files a record attaches are asked of its trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Attach {
    /// From a request: each file newly attached must be a file of the trip, and is held
    /// until the transaction ends, as a block holds the files its body newly names.
    Checked,
    /// From the trash: the trip's file records come back after its rows, and the marks
    /// of all of them are counted again once they are back.
    Restored,
}

/// Puts down the files `record_id` (a stop, a booking or an expense of `container_id`)
/// attaches now, in place of those it attached, and marks the files whose state that
/// changes. An empty `file_ids` forgets what a deleted record attached.
pub(super) async fn put_record_files(
    scope: &mut Scope<'_>,
    container_id: &str,
    record_id: &str,
    file_ids: &[String],
    attach: Attach,
) -> Result<(), StoreError> {
    let mut sql = scope.sql("DELETE FROM file_refs WHERE block_id = ");
    sql.bind(Id(record_id))
        .push_bind(" AND container_id = ", Id(container_id))
        .push(" RETURNING name");
    let mut names: Vec<String> = scope.all(sql).await?;
    let attached: BTreeSet<&str> = file_ids.iter().map(String::as_str).collect();
    if attach == Attach::Checked {
        let new: Vec<&str> = attached
            .iter()
            .copied()
            .filter(|name| !names.iter().any(|before| before == name))
            .collect();
        hold_trip_files(scope, container_id, &new).await?;
    }
    if !attached.is_empty() {
        let mut sql =
            scope.sql("INSERT INTO file_refs (block_id, container_id, name, in_block) VALUES ");
        for (index, name) in attached.iter().enumerate() {
            sql.push(if index == 0 { "(" } else { ", (" })
                .bind(Id(record_id))
                .push_bind(", ", Id(container_id))
                .push_bind(", ", *name)
                .push_bind(", ", true)
                .push(")");
        }
        scope.execute(sql).await?;
        names.extend(attached.iter().map(|name| (*name).to_owned()));
    }
    if names.is_empty() || attach == Attach::Restored {
        return Ok(());
    }
    names.sort_unstable();
    names.dedup();
    file_refs::mark(scope, Some((container_id, &names))).await
}

/// Holds the records of `names` among the trip's files until the transaction ends, and
/// refuses the write if one is no file of the trip. On PostgreSQL the collector skips a
/// record this lock holds ([`crate::Store::collect_unreferenced_files`]).
async fn hold_trip_files(
    scope: &mut Scope<'_>,
    container_id: &str,
    names: &[&str],
) -> Result<(), StoreError> {
    if names.is_empty() {
        return Ok(());
    }
    let mut sql = scope.sql("SELECT name FROM files WHERE container_id = ");
    sql.bind(Id(container_id))
        .push(" AND name IN (")
        .bind_list(names.iter().copied())
        .push(")")
        .push_lock(scope.row_lock(LockRank::Container, container_id, RowLock::KeyShare));
    let recorded = scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| row.text(0))
        .collect::<Result<BTreeSet<_>, _>>()?;
    if names.iter().all(|name| recorded.contains(*name)) {
        return Ok(());
    }
    let mut refused = Refusals::new();
    refused.refuse(
        "fileIds",
        RefusalReason::Invalid,
        "fileIds must name files of this trip",
    );
    Err(StoreError::Refused(refused))
}
