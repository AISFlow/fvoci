//! The memberships that the boards of a workspace in the trash would come back with,
//! and the hold on those boards that keeps a restore from changing them meanwhile.

use fvoci_model::ContainerMember;

use super::from_json;
use crate::db::{DeletedContainersHeld, Id, LockRank, Param, RowLock, Scope};
use crate::error::StoreError;

/// What becomes of a user's memberships of the boards of a workspace that are in the
/// trash, when the user stops being what they were in the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrashedRoles {
    /// They go: for who leaves the workspace, and who comes into it anew, and is not to
    /// find the roles of an earlier time on a board that is restored.
    Forget,
    /// An admin is an editor: for who becomes a guest of the workspace.
    NoMoreThanEditor,
}

/// Holds the boards of a workspace that are in the trash, in the order of their
/// identifiers, against whoever restores one or changes who it comes back with. Who
/// also holds a membership of the workspace takes these first, as a restore does.
pub(crate) async fn hold_deleted_containers<'c>(
    scope: &mut Scope<'c>,
    workspace_id: &str,
) -> Result<DeletedContainersHeld<'c>, StoreError> {
    let mut sql = scope.sql("SELECT id FROM deleted_containers WHERE workspace_id = ");
    sql.bind(Id(workspace_id)).push(" ORDER BY id");
    scope
        .hold(
            LockRank::DeletedContainers,
            workspace_id,
            sql,
            RowLock::Update,
        )
        .await?;
    Ok(DeletedContainersHeld::new())
}

/// Changes the memberships of a user that the boards of a workspace in the trash would
/// come back with, as `roles` says. The boards are held ([`hold_deleted_containers`]) from
/// before they are read: what is written back is the whole list of a board's members.
pub(crate) async fn change_member_of_deleted_containers(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
    roles: TrashedRoles,
) -> Result<(), StoreError> {
    let held = hold_deleted_containers(scope, workspace_id).await?;
    if roles == TrashedRoles::Forget {
        // Who leaves the workspace is the traveler of none of its trips any more.
        crate::trips::forget_traveler_links(scope, held, workspace_id, user_id).await?;
    }
    let mut sql = scope.sql("SELECT id, members FROM deleted_containers WHERE workspace_id = ");
    sql.bind(Id(workspace_id));
    for row in scope.fetch_all(sql).await? {
        let members: Vec<ContainerMember> = from_json(&row, 1, "members")?;
        let changes = |member: &ContainerMember| {
            member.user_id == user_id
                && (roles == TrashedRoles::Forget
                    || member.role == fvoci_model::ContainerRole::Admin)
        };
        if !members.iter().any(changes) {
            continue;
        }
        let kept: Vec<ContainerMember> = members
            .into_iter()
            .filter_map(|member| match roles {
                _ if !changes(&member) => Some(member),
                TrashedRoles::Forget => None,
                TrashedRoles::NoMoreThanEditor => {
                    Some(member.with_role(fvoci_model::ContainerRole::Editor))
                }
            })
            .collect();
        let mut sql = scope.sql("UPDATE deleted_containers SET members = ");
        sql.bind(Param::jsonb(&kept)?)
            .push_bind(" WHERE id = ", Id(&row.id(0)?));
        scope.execute(sql).await?;
    }
    Ok(())
}
