//! What a member of a workspace reads of it on entering it, in one snapshot: the people
//! they see there, their sidebar, and the containers they list.
//!
//! Each part is read by the statement of the read it stands for, so that the parts are
//! what those answer: [`Store::search_users_in_sight`] without a query,
//! [`Store::get_user_category_containers`], [`Store::get_containers_for_user_and_workspace`]
//! and [`Store::get_containers_of_workspace`]. They are read in one transaction of the
//! handle's organization, behind its wall, where those take one each; the people too,
//! whom that read looks for across the organizations: who is seen in a workspace is a
//! member of it, or on a container of it, and so of its organization.

use fvoci_model::{CategoryContainers, Container, ContainerKinds, PublicContainers, User};

use crate::Store;
use crate::db::Id;
use crate::directory::{Looking, Reach, Sight, push_seen};
use crate::error::StoreError;
use crate::{category_containers, containers, users, workspaces};

/// Who enters a workspace, and how far what they read of it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entering<'a> {
    /// The member who enters.
    pub user_id: &'a str,
    /// The workspace, of the handle's organization.
    pub workspace_id: &'a str,
    /// Whom of the others they see there.
    pub reach: Reach,
    /// Whether the open containers of the workspace are read besides theirs.
    pub public_containers: PublicContainers,
    /// The kinds of the containers read.
    pub kinds: ContainerKinds,
    /// The kinds of which every container of the workspace is read, whoever is on it:
    /// what its administrators list. `None` for anybody else.
    pub every_of: Option<ContainerKinds>,
}

/// What [`Store::workspace_entry`] read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EntryRead {
    /// The ten oldest people the member sees, oldest first.
    pub users: Vec<User>,
    /// The member's categories with the containers filed in each, in their order.
    pub categories: Vec<CategoryContainers>,
    /// The containers of the kinds read that the member reads, oldest first; no
    /// template.
    pub readable: Vec<Container>,
    /// Every container of the workspace of [`Entering::every_of`], oldest first; no
    /// template. Empty without it.
    pub every: Vec<Container>,
}

impl Store {
    /// Reads what a member reads of a workspace on entering it, in one snapshot of the
    /// handle's organization (`REPEATABLE READ READ ONLY`): parts that agree with each
    /// other, on one connection, in one transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Corrupt`] for a stored category or container of a type
    /// this server does not know, and [`StoreError::Database`] if a statement fails.
    pub async fn workspace_entry(&self, entering: Entering<'_>) -> Result<EntryRead, StoreError> {
        let Entering {
            user_id,
            workspace_id,
            ..
        } = entering;
        let sight = Sight::InWorkspace {
            seer_id: user_id,
            workspace_id,
            reach: entering.reach,
            looking: Looking::AmongPeople,
        };
        self.read_snapshot(async |snapshot| {
            let scope = snapshot.scope();
            let users =
                users::search_users(scope, "", |sql, scope| push_seen(sql, scope, sight)).await?;
            let categories =
                category_containers::get_user_category_containers(scope, user_id, workspace_id)
                    .await?;
            let mut sql = containers::select_containers_of_user(
                scope,
                user_id,
                entering.public_containers,
                entering.kinds,
            );
            sql.push_bind(" AND b.workspace_id = ", Id(workspace_id))
                .push(containers::OLDEST_CONTAINER_FIRST);
            let readable = containers::fetch_containers(scope, sql).await?;
            let every = match entering.every_of {
                Some(kinds) => {
                    workspaces::containers_of_workspace(scope, workspace_id, kinds).await?
                }
                None => Vec::new(),
            };
            Ok(EntryRead {
                users,
                categories,
                readable,
                every,
            })
        })
        .await
    }
}
