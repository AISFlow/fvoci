//! Moving a board into the trash with its blocks, memberships, file records and places
//! in the sidebar, and bringing it back with them.

use fvoci_model::{
    Container, ContainerKind, ContainerMember, ContainerVisibility, FileRecord, new_id,
};

use super::block_moves::put_blocks_in_trash;
use super::stored::{KnownUsers, StoredFiles, StoredPlace};
use super::{container_not_in_trash, from_json, take_blocks_out_of_trash};
use crate::block_derived;
use crate::blocks;
use crate::category_containers::{self, ContainerPlace};
use crate::containers;
use crate::db::{Id, LockRank, OptId, Param, RowLock, Scope, Time};
use crate::error::StoreError;
use crate::files;
use crate::members;

pub(crate) async fn delete_container(
    scope: &mut Scope<'_>,
    container_id: &str,
    user_id: &str,
) -> Result<(), StoreError> {
    // Held from before anything of the board is read: nothing is added to the board, or
    // stored for it, between what goes to the trash and what is deleted.
    containers::lock_container_for_deletion(scope, container_id).await?;
    let container = containers::get_container(scope, container_id).await?;
    let members = containers::get_members_for_container(scope, container_id).await?;
    let files = files::files_of_container(scope, container_id).await?;
    let container_blocks =
        blocks::get_blocks(scope, &blocks::BlockFilter::container(container_id)).await?;
    // Where users filed the board, to file it there again when it comes back.
    let places: Vec<StoredPlace> = category_containers::places_of_container(scope, container_id)
        .await?
        .into_iter()
        .map(StoredPlace::from)
        .collect();

    let trip_snapshot = if container.kind == ContainerKind::Trip {
        Some(crate::trips::snapshot_for_trash(scope, container_id).await?)
    } else {
        None
    };

    let now = scope.now_millis();
    let deletion_id = new_id();
    put_blocks_in_trash(scope, &container_blocks, &deletion_id, now, user_id).await?;
    let in_trash = Container {
        deleted_at: Some(now),
        ..container
    };
    let mut sql = scope.sql(
        "INSERT INTO deleted_containers \
         (id, workspace_id, deleted_at, deleted_by, deletion_id, container, members, files, \
          places, trip_snapshot) \
         VALUES (",
    );
    sql.bind(Id(container_id))
        .push_bind(", ", Id(&in_trash.workspace_id))
        .push_bind(", ", Time(now))
        .push_bind(", ", OptId(user_id))
        .push_bind(", ", Id(&deletion_id))
        .push_bind(", ", Param::jsonb(&in_trash)?)
        .push_bind(", ", Param::jsonb(&members)?)
        .push_bind(", ", Param::jsonb(&StoredFiles::from(files))?)
        .push_bind(", ", Param::jsonb(&places)?)
        .push_bind(", ", Param::opt_jsonb(trip_snapshot.as_ref())?)
        .push(")");
    scope.execute(sql).await?;
    crate::card_numbers::keep_with_trashed(scope, container_id).await?;

    crate::container_team_trash::keep(scope, container_id).await?;
    block_derived::container_trashed(scope, container_id).await?;

    // The blocks first: a board does not go while it has any. With the board go its
    // memberships, its sharing, its file records and where users filed it (kept above).
    let mut sql = scope.sql("DELETE FROM blocks WHERE container_id = ");
    sql.bind(Id(container_id));
    scope.execute(sql).await?;
    let mut sql = scope.sql("DELETE FROM containers WHERE id = ");
    sql.bind(Id(container_id));
    scope.execute(sql).await?;
    Ok(())
}

pub(crate) async fn undelete_container(
    scope: &mut Scope<'_>,
    container_id: &str,
    user_id: &str,
) -> Result<Container, StoreError> {
    let mut sql = scope.sql(
        "SELECT container, members, files, deletion_id, places, trip_snapshot \
         FROM deleted_containers WHERE id = ",
    );
    sql.bind(Id(container_id));
    // Of two requests that restore the board at once, the second waits here and then
    // finds the trash without it.
    sql.push_lock(scope.row_lock(LockRank::DeletedContainers, container_id, RowLock::Update));
    let row = scope
        .fetch_optional(sql)
        .await?
        .ok_or_else(container_not_in_trash)?;
    let mut container: Container = from_json(&row, 0, "container")?;
    let members: Vec<ContainerMember> = from_json(&row, 1, "members")?;
    let files: StoredFiles = from_json(&row, 2, "files")?;
    let deletion_id = row.id(3)?;
    let places: Vec<StoredPlace> = from_json(&row, 4, "places")?;
    let mut trip_snapshot = decode_trip_snapshot(&row, 5)?;

    let now = scope.now_millis();
    container.deleted_at = None;
    container.updated_at = now;
    user_id.clone_into(&mut container.modified_by);
    let mut known_users = KnownUsers::default();
    known_users
        .forget_if_gone(scope, &mut container.created_by)
        .await?;
    containers::insert_container_row(scope, &container).await?;
    if let Some(snapshot) = &mut trip_snapshot {
        // A traveler links only a member of the workspace: who is gone or has left since
        // comes back unlinked.
        crate::trips::keep_member_travelers(scope, &container.workspace_id, snapshot).await?;
        crate::trips::restore_from_trash(scope, container_id, snapshot).await?;
    }
    crate::card_numbers::bring_back(scope, container_id).await?;

    for member in &members {
        // A membership of a user whose row is gone since does not come back.
        if known_users.has(scope, &member.user_id).await? {
            containers::save_member(scope, member).await?;
        }
    }
    // A board does not come back without an admin who can act as one: where those it
    // had are gone from its workspace since, or are its guests now, who brings it back
    // is its admin.
    if !user_id.is_empty()
        && members::has_no_admin(scope, container_id).await?
        && members::works_in(scope, &container.workspace_id, user_id).await?
    {
        let admin = ContainerMember::new(container_id, user_id, fvoci_model::ContainerRole::Admin);
        containers::save_member(scope, &admin).await?;
    }
    crate::container_team_trash::restore(scope, &container, user_id).await?;
    // Each user who still exists finds the board where they had filed it; a private
    // board, only those who are its members again (a member removed earlier keeps the
    // place but cannot see the board).
    for place in places.into_iter().map(ContainerPlace::from) {
        let sees = container.visibility == ContainerVisibility::Open
            || members.iter().any(|member| member.user_id == place.user_id)
            || crate::container_team_access::role_for(scope, container_id, &place.user_id)
                .await?
                .is_some();
        if sees && known_users.has(scope, &place.user_id).await? {
            category_containers::put_back(scope, container_id, &container.workspace_id, &place)
                .await?;
        }
    }
    for file in Vec::<FileRecord>::from(files) {
        files::save_file_record(scope, &file).await?;
    }
    take_blocks_out_of_trash(scope, &deletion_id, user_id, now, |_| {}).await?;
    // The trash kept no marks: a file that no block of the board shows is counted from
    // now, as at a file's upload, and one that a block shows has none.
    let mut sql = scope.sql("UPDATE files SET unreferenced_at = NULL WHERE container_id = ");
    sql.bind(Id(container_id));
    scope.execute(sql).await?;
    let mut sql = scope.sql("UPDATE files SET unreferenced_at = ");
    sql.bind(Time(now))
        .push(" WHERE NOT EXISTS (SELECT 1 FROM file_refs r WHERE r.container_id = files.container_id AND r.name = files.name) AND container_id = ")
        .bind(Id(container_id));
    scope.execute(sql).await?;

    let mut sql = scope.sql("DELETE FROM deleted_containers WHERE id = ");
    sql.bind(Id(container_id));
    scope.execute(sql).await?;
    Ok(container)
}

fn decode_trip_snapshot(
    row: &crate::db::Row,
    index: usize,
) -> Result<Option<crate::trips::TripRawData>, StoreError> {
    let val = row.json(index, "trip_snapshot")?;
    if val.is_null() {
        return Ok(None);
    }
    serde_json::from_value(val)
        .map(Some)
        .map_err(|error| StoreError::Corrupt {
            column: "trip_snapshot",
            reason: error.to_string(),
        })
}
