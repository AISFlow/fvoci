//! A person's stars on the boards, wikis, courses, cards, pages and units of a
//! workspace (`favorites`): theirs alone, in their order, a hundred a workspace.
//!
//! A star holds the identifier of what it is on and no key to it: whether its person
//! reads that is the server's to ask whenever the stars are listed, and what they do
//! not read is left out. A star goes when what it is on goes for good
//! ([`forget_gone_targets`]), when its person leaves the workspace or the organization,
//! and when their account is erased; one on an open board they never joined goes when
//! they become a guest of the workspace, who reads only what they are invited to
//! ([`forget_user_in_workspace_unjoined`]). It stays while what it is on is in the
//! trash, and shows again once that comes back.

use fvoci_model::{FavoriteKind, MAX_FAVORITES, WorkspaceRole};

use crate::Store;
use crate::db::{FromRow, Id, LockRank, Row, RowLock, Scope, SqlFragment, Time};
use crate::error::StoreError;
use crate::workspace_membership::role_from;

/// A star as it is stored: what it is on, and nothing of what that is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFavorite {
    /// The identifier of what the star is on.
    pub target_id: String,
    /// What that was when the star was put on it.
    pub kind: FavoriteKind,
}

/// What came of putting a star on something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavoriteAdded {
    /// The star is new, after the others.
    Added,
    /// It was there already, and stays where it was.
    AlreadyThere,
    /// The person has [`MAX_FAVORITES`] stars in the workspace already: nothing changed.
    Full,
    /// The person is no member of the workspace (left it, or was taken out, since the
    /// caller asked): nothing is put, for nothing would take the star away.
    NotAMember,
    /// The person is a guest of the workspace (became one since the caller asked) and
    /// holds no role on the open board the star would be on, or that it is on a card of:
    /// nothing is put, for a guest reads only what they are invited to, and becoming one
    /// took such stars (`forget_user_in_workspace_unjoined`).
    NotInvited,
}

impl FromRow for StoredFavorite {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let kind = row
            .text(1)?
            .parse()
            .map_err(
                |error: fvoci_model::UnknownFavoriteKind| StoreError::Corrupt {
                    column: "target_kind",
                    reason: error.to_string(),
                },
            )?;
        Ok(Self {
            target_id: row.id(0)?,
            kind,
        })
    }
}

impl Store {
    /// The stars of `user_id` in the workspace, in their order: by `sort_order`, those of
    /// one order the oldest first, then by what they are on.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails, and [`StoreError::Corrupt`]
    /// for a kind this server does not know.
    pub async fn favorites_of(
        &self,
        user_id: &str,
        workspace_id: &str,
    ) -> Result<Vec<StoredFavorite>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql =
                scope.sql("SELECT target_id, target_kind FROM favorites WHERE user_id = ");
            sql.bind(Id(user_id))
                .push_bind(" AND workspace_id = ", Id(workspace_id))
                .push(" ORDER BY sort_order, created_at, target_id");
            scope.all(sql).await
        })
        .await
    }

    /// Puts a star of `user_id` on `target_id` in the workspace, after their others; one
    /// that is there stays as it is. Past [`MAX_FAVORITES`] in the workspace nothing is
    /// put. What the target is, and whether the user reads it, is for the caller to have
    /// asked; that the user is still a member of the workspace is asked here, under the
    /// hold of their membership: a star put once they are out would outlive their
    /// leaving, which takes their stars (`forget_user_in_workspace`). So is, of a guest,
    /// that they hold a role on what the star is on: a star put once they became one
    /// would outlive the becoming, which takes those of what they are not invited to
    /// (`forget_user_in_workspace_unjoined`). Two put at once are put one after the
    /// other (`hold_stars_of`), so that neither is put twice nor past the limit.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails; nothing is put then.
    pub async fn add_favorite(
        &self,
        workspace_id: &str,
        user_id: &str,
        favorite: &StoredFavorite,
        now: i64,
    ) -> Result<FavoriteAdded, StoreError> {
        self.transaction(async |scope| {
            hold_stars_of(scope, workspace_id, user_id).await?;
            match role_in(scope, workspace_id, user_id).await? {
                None => return Ok(FavoriteAdded::NotAMember),
                Some(WorkspaceRole::Guest)
                    if is_uninvited(scope, workspace_id, user_id, &favorite.target_id).await? =>
                {
                    return Ok(FavoriteAdded::NotInvited);
                }
                Some(_) => {}
            }
            let mut sql = scope.sql("SELECT workspace_id FROM favorites WHERE user_id = ");
            sql.bind(Id(user_id))
                .push_bind(" AND target_id = ", Id(&favorite.target_id));
            if scope.fetch_optional(sql).await?.is_some() {
                return Ok(FavoriteAdded::AlreadyThere);
            }
            let mut sql = scope.sql(
                "SELECT COUNT(*), COALESCE(MAX(sort_order), -1) FROM favorites WHERE user_id = ",
            );
            sql.bind(Id(user_id))
                .push_bind(" AND workspace_id = ", Id(workspace_id));
            let (count, last) = match scope.fetch_optional(sql).await? {
                Some(row) => (row.int(0)?, row.int(1)?),
                None => (0, -1),
            };
            if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_FAVORITES {
                return Ok(FavoriteAdded::Full);
            }
            let mut sql = scope.sql(
                "INSERT INTO favorites (workspace_id, user_id, target_id, target_kind, \
                 sort_order, created_at) VALUES (",
            );
            sql.changing_no_access()
                .bind(Id(workspace_id))
                .push_bind(", ", Id(user_id))
                .push_bind(", ", Id(&favorite.target_id))
                .push_bind(", ", favorite.kind.as_str())
                .push_bind(", ", last.saturating_add(1))
                .push_bind(", ", Time(now))
                .push(")");
            scope.execute(sql).await?;
            Ok(FavoriteAdded::Added)
        })
        .await
    }

    /// Takes the star of `user_id` off `target_id` in the workspace; whether there was
    /// one.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails.
    pub async fn remove_favorite(
        &self,
        workspace_id: &str,
        user_id: &str,
        target_id: &str,
    ) -> Result<bool, StoreError> {
        self.with_write_conn(async |scope| {
            let mut sql = scope.sql("DELETE FROM favorites WHERE user_id = ");
            sql.changing_no_access()
                .bind(Id(user_id))
                .push_bind(" AND workspace_id = ", Id(workspace_id))
                .push_bind(" AND target_id = ", Id(target_id));
            Ok(scope.execute(sql).await? > 0)
        })
        .await
    }

    /// Puts the stars of `user_id` in the workspace in the order of `target_ids`: those
    /// it names first, as it names them, and the others after them in the order they
    /// had. An identifier of no star of theirs is passed over.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails; nothing moves then.
    pub async fn reorder_favorites(
        &self,
        workspace_id: &str,
        user_id: &str,
        target_ids: &[String],
    ) -> Result<(), StoreError> {
        if target_ids.is_empty() {
            return Ok(());
        }
        let after = i64::try_from(target_ids.len()).unwrap_or(i64::MAX);
        self.with_write_conn(async |scope| {
            let mut sql = scope.sql("UPDATE favorites SET sort_order = CASE target_id");
            sql.changing_no_access();
            for (at, target_id) in (0_i64..).zip(target_ids) {
                sql.push_bind(" WHEN ", Id(target_id))
                    .push_bind(" THEN ", at);
            }
            sql.push_bind(" ELSE sort_order + ", after)
                .push_bind(" END WHERE user_id = ", Id(user_id))
                .push_bind(" AND workspace_id = ", Id(workspace_id));
            scope.execute(sql).await?;
            Ok(())
        })
        .await
    }
}

/// Holds what a write of the stars of `user_id` in the workspace writes under: the
/// workspace, against its deletion, and their membership of it, against another such
/// write meanwhile, in the order of their ranks. Only PostgreSQL has rows to hold: on
/// SQLite a transaction that writes holds the whole database.
async fn hold_stars_of(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
) -> Result<(), StoreError> {
    let mut sql = scope.sql("SELECT 1 FROM workspaces WHERE id = ");
    sql.bind(Id(workspace_id));
    scope
        .hold(LockRank::Workspace, workspace_id, sql, RowLock::KeyShare)
        .await?;
    let mut sql = scope.sql("SELECT 1 FROM workspace_members WHERE workspace_id = ");
    sql.bind(Id(workspace_id))
        .push_bind(" AND user_id = ", Id(user_id));
    scope
        .hold(
            LockRank::WorkspaceMembers,
            &format!("{workspace_id}:{user_id}"),
            sql,
            RowLock::NoKeyUpdate,
        )
        .await
}

/// What `user_id` is in the workspace, `None` for no member: asked after
/// [`hold_stars_of`], so that on PostgreSQL a leaving, or a becoming a guest, that came
/// first is seen, and one that comes after waits for the star and takes it.
async fn role_in(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
) -> Result<Option<WorkspaceRole>, StoreError> {
    let mut sql = scope.sql("SELECT role FROM workspace_members WHERE workspace_id = ");
    sql.bind(Id(workspace_id))
        .push_bind(" AND user_id = ", Id(user_id));
    let role: Option<String> = scope.first(sql).await?;
    role.as_deref().map(role_from).transpose()
}

/// Whether a star of the guest `user_id` on `target_id` in the workspace would be on
/// what they are not invited to, as [`forget_user_in_workspace_unjoined`] asks it of
/// the stars there.
async fn is_uninvited(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
    target_id: &str,
) -> Result<bool, StoreError> {
    let uninvited = on_what_a_guest_is_not_invited_to(scope);
    // The star as it would be, by the name the condition gives a star.
    let mut sql = scope.sql("SELECT 1 FROM (SELECT ");
    sql.bind(Id(target_id))
        .push_bind(" AS target_id, ", Id(user_id))
        .push_bind(" AS user_id, ", Id(workspace_id))
        .push(" AS workspace_id) AS favorites WHERE ")
        .push(&uninvited);
    scope.exists(sql).await
}

/// The condition that the star `favorites` (its `target_id`, `user_id` and
/// `workspace_id`) is on what its person is not invited to: an open board, wiki or
/// course of the workspace they hold no role on, live or in the trash (by what the
/// trash keeps of it and of its members), or a card, a page or a unit of one, live or
/// in the trash. For a guest of the workspace, who reads a board only as its member
/// (`permissions::grant` of the server: neither a team nor an open board lets a guest
/// in). A star on a board for its members alone that they are none of stays, as it
/// does for whoever is not on that board now: left out of the list until they are. A
/// star on nothing of the workspace is not on such a board.
fn on_what_a_guest_is_not_invited_to(scope: &Scope<'_>) -> SqlFragment {
    // `'open'` is `ContainerVisibility::Open` as the tables store it.
    let mut unjoined = SqlFragment::of(&[
        " AND c.workspace_id = favorites.workspace_id AND c.visibility = 'open' \
         AND NOT EXISTS (SELECT 1 FROM container_members AS cm \
         WHERE cm.container_id = c.id AND cm.user_id = favorites.user_id",
    ]);
    unjoined
        .push_fragment(&scope.same_organization(&[("cm", "c")]))
        .push(")");
    let mut unjoined_in_trash = SqlFragment::of(&[" AND c.workspace_id = favorites.workspace_id"]);
    unjoined_in_trash
        .push(" AND ")
        .push_fragment(&scope.json_text("c.container", "visibility"))
        .push(" = 'open' AND NOT EXISTS (SELECT 1 FROM ")
        .push_fragment(&scope.json_elements("c.members", "member"))
        .push(" WHERE ")
        .push_fragment(&scope.json_element_text("member", "userId"))
        .push(" = ")
        .push_fragment(&scope.id_as_text("favorites.user_id"))
        .push(")");
    // Each table of boards, with those its cards, pages and units are in: a board in the
    // trash has its blocks there too.
    let tables: [(&'static str, &SqlFragment, &[&'static str]); 2] = [
        ("containers", &unjoined, &["blocks", "deleted_blocks"]),
        (
            "deleted_containers",
            &unjoined_in_trash,
            &["deleted_blocks"],
        ),
    ];
    let mut frag = SqlFragment::of(&["(FALSE"]);
    for (boards, unjoined, blocks) in tables {
        // The board itself.
        frag.push(" OR EXISTS (SELECT 1 FROM ")
            .push(boards)
            .push(" AS c WHERE c.id = favorites.target_id")
            .push_fragment(unjoined)
            .push(")");
        for &table in blocks {
            frag.push(" OR EXISTS (SELECT 1 FROM ")
                .push(table)
                .push(" AS b JOIN ")
                .push(boards)
                .push(" AS c ON c.id = b.container_id")
                .push_fragment(&scope.same_organization(&[("b", "c")]))
                .push(" WHERE b.id = favorites.target_id")
                .push_fragment(unjoined)
                .push(")");
        }
    }
    frag.push(")");
    frag
}

/// Takes the stars that are on what is gone for good: no block nor container is there
/// of that identifier, in use or in the trash. For the sweep of what blocks leave
/// behind ([`crate::block_derived::forget_gone_blocks`]), within its scope.
pub(crate) async fn forget_gone_targets(scope: &mut Scope<'_>) -> Result<(), StoreError> {
    let mut frag = SqlFragment::of(&["DELETE FROM favorites WHERE"]);
    for (at, (table, alias)) in [
        ("blocks", "b"),
        ("deleted_blocks", "d"),
        ("containers", "c"),
        ("deleted_containers", "dc"),
    ]
    .into_iter()
    .enumerate()
    {
        if at > 0 {
            frag.push(" AND");
        }
        frag.push(" NOT EXISTS (SELECT 1 FROM ")
            .push(table)
            .push(" AS ")
            .push(alias)
            .push(" WHERE ")
            .push(alias)
            .push(".id = favorites.target_id")
            .push_fragment(&scope.same_organization(&[(alias, "favorites")]))
            .push(")");
    }
    let mut sql = scope.sql(&frag);
    sql.changing_no_access();
    scope.execute(sql).await?;
    Ok(())
}

/// Takes the stars of `user_id` in the workspace: they left it.
pub(crate) async fn forget_user_in_workspace(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
) -> Result<(), StoreError> {
    let mut sql = scope.sql("DELETE FROM favorites WHERE user_id = ");
    sql.changing_no_access()
        .bind(Id(user_id))
        .push_bind(" AND workspace_id = ", Id(workspace_id));
    scope.execute(sql).await?;
    Ok(())
}

/// Takes the stars of `user_id` in the workspace on the open boards they are not
/// invited to ([`on_what_a_guest_is_not_invited_to`]): they became a guest of it, made
/// one or back to one as a joining of it as the organization's administrator ends, as
/// the rows of their courses there go (`course_cleanup::forget_user_in_workspace_unjoined`).
/// Those on what they hold a role on stay. The caller holds their membership of the
/// workspace, as [`Store::add_favorite`] does.
pub(crate) async fn forget_user_in_workspace_unjoined(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
) -> Result<(), StoreError> {
    let uninvited = on_what_a_guest_is_not_invited_to(scope);
    let mut sql = scope.sql("DELETE FROM favorites WHERE user_id = ");
    sql.changing_no_access()
        .bind(Id(user_id))
        .push_bind(" AND workspace_id = ", Id(workspace_id))
        .push(" AND ")
        .push(&uninvited);
    scope.execute(sql).await?;
    Ok(())
}

/// Takes the stars of `user_id` on what they are no longer invited to in the workspace,
/// if they are a guest of it: one let off an open board reads it, and its cards, no more
/// ([`forget_user_in_workspace_unjoined`]). Holds their membership of the workspace
/// first, as [`Store::add_favorite`] does, so that a star put on the board at the same
/// time is either taken here or refused there. Called under the board's lock, whose rank
/// comes before the membership's.
pub(crate) async fn forget_guest_uninvited(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
) -> Result<(), StoreError> {
    let mut sql = scope.sql("SELECT 1 FROM workspace_members WHERE workspace_id = ");
    sql.bind(Id(workspace_id))
        .push_bind(" AND user_id = ", Id(user_id));
    scope
        .hold(
            LockRank::WorkspaceMembers,
            &format!("{workspace_id}:{user_id}"),
            sql,
            RowLock::NoKeyUpdate,
        )
        .await?;
    if role_in(scope, workspace_id, user_id).await? == Some(WorkspaceRole::Guest) {
        forget_user_in_workspace_unjoined(scope, workspace_id, user_id).await?;
    }
    Ok(())
}

/// Takes the stars of `user_id` in every workspace of the scope's organization: they
/// left it.
pub(crate) async fn forget_user_in_organization(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<(), StoreError> {
    let mut sql = scope.sql("DELETE FROM favorites WHERE user_id = ");
    sql.changing_no_access()
        .bind(Id(user_id))
        .push(" AND workspace_id IN (SELECT id FROM workspaces WHERE org_id = ")
        .bind(scope.org()?)
        .push(")");
    scope.execute(sql).await?;
    Ok(())
}
