//! The users a trip's travelers link (`trip_travelers.user_id`): only members of the
//! trip's workspace, and none who has left it, live or in the trash.

use crate::db::{DeletedContainersHeld, Id, Param, Scope, Time};
use crate::error::StoreError;
use crate::trash;

use super::TripRawData;

/// Unlinks `user_id` from the travelers of the workspace's trips, and from those of its
/// trips in the trash (`deleted_containers.trip_snapshot`), as the user leaves the
/// workspace. The caller holds the workspace's boards in the trash.
pub(crate) async fn forget_traveler_links(
    scope: &mut Scope<'_>,
    _held: DeletedContainersHeld<'_>,
    workspace_id: &str,
    user_id: &str,
) -> Result<(), StoreError> {
    let mut sql = scope.sql("UPDATE trip_travelers SET user_id = NULL, updated_at = ");
    sql.bind(Time(scope.now_millis()))
        .push_bind(" WHERE user_id = ", Id(user_id))
        .push_bind(
            " AND container_id IN (SELECT id FROM containers WHERE workspace_id = ",
            Id(workspace_id),
        )
        .push(")");
    scope.execute(sql).await?;
    forget_in_trashed_trips(scope, Some(workspace_id), user_id).await
}

/// Clears `user_id` from the travelers of the trips in the trash
/// (`deleted_containers.trip_snapshot`): of `workspace_id`, or of every workspace the
/// scope reaches. Only the snapshots whose text names the user are read.
async fn forget_in_trashed_trips(
    scope: &mut Scope<'_>,
    workspace_id: Option<&str>,
    user_id: &str,
) -> Result<(), StoreError> {
    let mut sql = scope.sql(
        "SELECT id, trip_snapshot FROM deleted_containers \
         WHERE trip_snapshot IS NOT NULL AND CAST(trip_snapshot AS TEXT) LIKE ",
    );
    sql.bind(format!("%{user_id}%").as_str());
    if let Some(workspace_id) = workspace_id {
        sql.push_bind(" AND workspace_id = ", Id(workspace_id));
    }
    for row in scope.fetch_all(sql).await? {
        let mut snapshot: serde_json::Value = trash::from_json(&row, 1, "trip_snapshot")?;
        let Some(travelers) = snapshot
            .get_mut("travelers")
            .and_then(serde_json::Value::as_array_mut)
        else {
            continue;
        };
        let mut changed = false;
        for traveler in travelers {
            if traveler.get("userId").and_then(serde_json::Value::as_str) == Some(user_id) {
                traveler["userId"] = serde_json::Value::Null;
                changed = true;
            }
        }
        if !changed {
            continue;
        }
        let mut sql = scope.sql("UPDATE deleted_containers SET trip_snapshot = ");
        sql.bind(Param::jsonb(&snapshot)?)
            .push_bind(" WHERE id = ", Id(&row.id(0)?));
        scope.execute(sql).await?;
    }
    Ok(())
}

/// Unlinks an erased account from every traveler of every organization, live or in the
/// trash: its users row stays, so the foreign key's `ON DELETE SET NULL` does not. Run
/// in the erasure's system transaction.
pub(crate) async fn forget_erased_traveler(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<(), StoreError> {
    let mut sql = scope.sql("UPDATE trip_travelers SET user_id = NULL, updated_at = ");
    sql.bind(Time(scope.now_millis()))
        .push_bind(" WHERE user_id = ", Id(user_id));
    scope.execute(sql).await?;
    forget_in_trashed_trips(scope, None, user_id).await
}

/// Clears, in a trip coming back from the trash, the link of each traveler whose user is
/// no member of `workspace_id` any more: gone, erased, or left since.
pub(crate) async fn keep_member_travelers(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    snapshot: &mut TripRawData,
) -> Result<(), StoreError> {
    for traveler in &mut snapshot.travelers {
        let Some(user_id) = traveler.user_id.as_deref() else {
            continue;
        };
        let mut sql = scope.sql("SELECT 1 FROM workspace_members WHERE workspace_id = ");
        sql.bind(Id(workspace_id))
            .push_bind(" AND user_id = ", Id(user_id));
        if !scope.exists(sql).await? {
            traveler.user_id = None;
        }
    }
    Ok(())
}
