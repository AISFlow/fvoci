//! Entering a workspace: what the web reads of it at once ([`App::workspace_entry`]).

use std::collections::HashSet;

use fvoci_model::{
    Container, ContainerKind, ContainerKinds, OrgKind, WorkspaceEntry, WorkspaceRole,
};
use fvoci_store::{Entering, EntryRead};

use super::category_containers::{has_default_category, keep_only_on};
use super::trips::newest_trip_first;
use super::workspaces::public_containers_of;
use super::{App, as_managed};
use crate::error::AppError;
use crate::permissions;

/// The kinds whose list an administrator of a workspace is given whole, what they read
/// and what they only manage ([`App::workspace_containers`]): every kind but the trips,
/// whose list holds what they read alone ([`App::list_trips`]).
const LISTED_WHOLE_TO_ADMINS: ContainerKinds = ContainerKinds::BOARDS
    .union(ContainerKinds::WIKIS)
    .union(ContainerKinds::DIARIES)
    .union(ContainerKinds::COURSES);

/// The kinds a member lists in a workspace of an organization of `kind`: diaries in
/// their own space alone, which alone has them (`getDiaries`).
const fn listed_in(kind: OrgKind) -> ContainerKinds {
    match kind {
        OrgKind::Personal => ContainerKinds::EVERY,
        OrgKind::Shared => ContainerKinds::BOARDS
            .union(ContainerKinds::WIKIS)
            .union(ContainerKinds::COURSES)
            .union(ContainerKinds::TRIPS),
    }
}

impl App {
    /// What a member reads of a workspace on entering it, read in one snapshot of the
    /// database: the people they see there, as `getWorkspaceUsers` lists them without
    /// a search ([`App::search_users_in_workspace`]); their sidebar, as `getCategories`
    /// has it ([`App::user_category_containers`], [`App::category_containers_of_guest`]);
    /// and the containers of the kinds the handle reaches, as `getWorkspaceBoards`,
    /// `getWikis`, `getDiaries` (their own space alone) and `getCourses`
    /// ([`App::workspace_containers`]) and `listTrips` ([`App::list_trips`]) list them,
    /// one kind after the other in that order.
    ///
    /// A member who has no default category yet is given one first, as `getCategories`
    /// gives it ([`App::user_category_containers`]): that writes, and everything is read
    /// again, so that what is answered is still one snapshot. A guest's sidebar holds no
    /// container but those they are on, `readable`
    /// ([`App::category_containers_of_guest`]).
    ///
    /// # Errors
    ///
    /// Returns the store's error if the workspace cannot be read or the default category
    /// cannot be made.
    pub async fn workspace_entry(
        &self,
        user_id: &str,
        workspace_id: &str,
        role: WorkspaceRole,
        kind: OrgKind,
    ) -> Result<WorkspaceEntry, AppError> {
        let listed = listed_in(kind).intersection(self.kinds());
        let whole = Some(listed.intersection(LISTED_WHOLE_TO_ADMINS))
            .filter(|kinds| role == WorkspaceRole::Admin && !kinds.is_empty());
        let entering = Entering {
            user_id,
            workspace_id,
            reach: permissions::people_reach(role),
            public_containers: public_containers_of(role),
            kinds: self.kinds(),
            every_of: whole,
        };
        let mut read = self.store().workspace_entry(entering).await?;
        if !has_default_category(&read.categories) {
            // Once, on a member's first entry: what made the category changed the sidebar
            // and may have filed containers in it.
            self.ensure_default_category(user_id, workspace_id).await?;
            read = self.store().workspace_entry(entering).await?;
        }
        let EntryRead {
            users,
            mut categories,
            readable,
            every,
        } = read;
        if role == WorkspaceRole::Guest {
            keep_only_on(&mut categories, &readable);
        }
        Ok(WorkspaceEntry {
            users,
            categories,
            containers: listed_containers(listed, whole, readable, every),
        })
    }
}

/// The containers of the kinds `listed` one kind after the other, in the order of
/// [`ContainerKind::ALL`]: of the kinds an administrator is given `whole`, `every` one,
/// what they do not read as they only manage it ([`as_managed`]); of the others, those
/// of `readable`. Each kind keeps the order of its own list: the oldest first, and the
/// trips the newest first.
fn listed_containers(
    listed: ContainerKinds,
    whole: Option<ContainerKinds>,
    readable: Vec<Container>,
    every: Vec<Container>,
) -> Vec<Container> {
    let given_whole = |kind: ContainerKind| whole.is_some_and(|kinds| kinds.holds(kind));
    let (read_whole, readable): (Vec<Container>, Vec<Container>) = readable
        .into_iter()
        .partition(|container| given_whole(container.kind));
    let read: HashSet<&str> = read_whole
        .iter()
        .map(|container| container.id.as_str())
        .collect();
    let managed = every.into_iter().map(|container| {
        if read.contains(container.id.as_str()) {
            container
        } else {
            as_managed(container)
        }
    });
    let (mut trips, others): (Vec<Container>, Vec<Container>) = readable
        .into_iter()
        .filter(|container| listed.holds(container.kind))
        .partition(|container| container.kind == ContainerKind::Trip);
    newest_trip_first(&mut trips);
    let mut containers: Vec<Container> = managed.chain(others).collect();
    // Stable: the containers of a kind stay in the order they were read in.
    containers.sort_by_key(|container| kind_rank(container.kind));
    containers.append(&mut trips);
    containers
}

/// Where a kind stands in [`ContainerKind::ALL`], the order the kinds are listed in.
fn kind_rank(kind: ContainerKind) -> usize {
    ContainerKind::ALL
        .iter()
        .position(|each| *each == kind)
        .unwrap_or(ContainerKind::ALL.len())
}
