//! The handles of accounts (`username`): the one an account is given that chose none,
//! and one an account changes to. A handle is its account's in any letter case, and
//! held by two tables (the accounts, deleted or not, and the registrations), which no
//! unique index holds together: whatever gives one out or changes one does it with the
//! names claimed ([`signups::claim_account_names`]), so that two at once never pick or
//! take the same, and the unique indexes stay the guard they are.

use std::collections::BTreeSet;

use fvoci_model::{PersonNameChange, derive_handle_base, numbered_handles, random_handle};

use crate::db::{Id, Scope, Time};
use crate::error::{StoreError, Taken};
use crate::person_names::{self, ChangedName};
use crate::{Store, signups, users};

/// How many random handles are asked of the tables at once, once every numbered one of
/// a base is somebody's: of the 9000 numbers, these all being taken is as good as never.
const RANDOM_HANDLES_ASKED: usize = 8;

/// Gives an account or a registration that chose no handle (`username` empty) the
/// first one made of `email` ([`derive_handle_base`]) that nobody has: the base, then
/// the numbered ones (`young-2` … `young-20`), then random ones (`young-4821`), made
/// only once every numbered one is somebody's. A chosen handle stays as it is. To be
/// called with the names claimed ([`signups::claim_account_names`]), before the row
/// that holds the handle is stored.
///
/// `skip_handle` is a made handle the account must not be given though nobody has it:
/// its password, in lower case (`fvoci_model::CheckedAccount::skipped_handle`), which
/// a handle would show to everybody. It is passed over here, in memory, and never
/// asked of the tables, so that what is given tells nothing of it, and nothing of
/// which handles are taken.
///
/// # Errors
///
/// Returns [`StoreError::Conflict`] with [`Taken::Username`] in the case, as good as
/// never, that every handle asked for is somebody's; and [`StoreError::Database`] if a
/// query fails.
pub(crate) async fn settle(
    scope: &mut Scope<'_>,
    username: &mut String,
    email: &str,
    skip_handle: Option<&str>,
) -> Result<(), StoreError> {
    if !username.is_empty() {
        return Ok(());
    }
    let base = derive_handle_base(email);
    if let Some(free) = first_free(scope, numbered_handles(&base).collect(), skip_handle).await? {
        *username = free;
        return Ok(());
    }
    let random = (0..RANDOM_HANDLES_ASKED)
        .map(|_| random_handle(&base))
        .collect();
    let free = first_free(scope, random, skip_handle).await?;
    *username = free.ok_or(StoreError::Conflict(Taken::Username))?;
    Ok(())
}

/// The first of `candidates` (handles in lower case) that no account, deleted or not,
/// and no registration has, in any letter case, and that is not `skip_handle`: asked of
/// both tables at once, with `skip_handle` passed over after. A registration that ended
/// holds its handle until it is removed, as its unique index does.
async fn first_free(
    scope: &mut Scope<'_>,
    candidates: Vec<String>,
    skip_handle: Option<&str>,
) -> Result<Option<String>, StoreError> {
    let mut sql = scope
        .sql("SELECT lower(username) FROM users WHERE username <> '' AND lower(username) IN (");
    sql.bind_list(candidates.iter())
        .push(") UNION SELECT lower(username) FROM signups WHERE lower(username) IN (")
        .bind_list(candidates.iter())
        .push(")");
    let taken: BTreeSet<String> = scope.all(sql).await?;
    Ok(candidates
        .into_iter()
        .find(|candidate| !taken.contains(candidate) && skip_handle != Some(candidate.as_str())))
}

impl Store {
    /// Changes the account of `user_id`: its handle to `handle` if one is given (read
    /// by [`fvoci_model::handle`]), and its name by `change`, all of it or none, and
    /// returns the user as stored now. A handle is the account's in any letter case:
    /// one that only changes the case of its own is a change.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Conflict`] with [`Taken::Username`] if another account,
    /// deleted or not, or a registration that has not ended has the handle in any letter
    /// case; [`StoreError::NotFound`] if there is no such user in use; and
    /// [`StoreError::Database`] if a statement fails. Nothing is changed then.
    pub async fn change_account(
        &self,
        user_id: &str,
        handle: Option<&str>,
        change: &PersonNameChange,
    ) -> Result<ChangedName, StoreError> {
        self.transaction(async |scope| {
            let renamed = match handle {
                Some(handle) => change_handle(scope, user_id, handle).await?,
                None => false,
            };
            let named = person_names::change_in(scope, user_id, change).await?;
            Ok(ChangedName {
                user: named.user,
                changed: renamed || named.changed,
            })
        })
        .await
    }
}

/// Makes `handle` the handle of the user `user_id`, with the names claimed first (as
/// a change of address claims them) and then the user's row held; says whether it
/// changed it.
async fn change_handle(
    scope: &mut Scope<'_>,
    user_id: &str,
    handle: &str,
) -> Result<bool, StoreError> {
    signups::claim_account_names(scope).await?;
    users::lock_user(scope, user_id)
        .await
        .map_err(|error| match error {
            StoreError::UserNotFound(_) => StoreError::not_found("user"),
            error => error,
        })?;
    let current = users::get_user_by_id(scope, user_id).await?;
    if current.username == handle {
        return Ok(false);
    }
    let now = scope.now_millis();
    if is_held_by_another(scope, user_id, handle, now).await? {
        return Err(StoreError::Conflict(Taken::Username));
    }
    let mut sql = scope.sql("UPDATE users SET username = ");
    sql.bind(handle)
        .push_bind(", updated_at = ", Time(now))
        .push_bind(" WHERE deleted_at IS NULL AND id = ", Id(user_id));
    match scope.execute(sql).await {
        Ok(_) => Ok(true),
        Err(StoreError::Database(error)) => Err(users::unique_violation(error)),
        Err(error) => Err(error),
    }
}

/// Whether another account than `user_id`, deleted or not, or a registration that
/// has not ended at `now` has `handle`, in any letter case.
async fn is_held_by_another(
    scope: &mut Scope<'_>,
    user_id: &str,
    handle: &str,
    now: i64,
) -> Result<bool, StoreError> {
    let mut sql =
        scope.sql("SELECT 1 FROM users WHERE username <> '' AND lower(username) = lower(");
    sql.bind(handle)
        .push_bind(") AND id <> ", Id(user_id))
        .push(" UNION ALL SELECT 1 FROM signups WHERE lower(username) = lower(")
        .bind(handle)
        .push_bind(") AND expires_at > ", Time(now));
    scope.exists(sql).await
}
