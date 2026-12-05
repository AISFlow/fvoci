//! Which intake form an address opens: looked up by its token, before the request names
//! an organization; and what the address reads of it, read with it.

use fvoci_model::PublicBoardForm;
use subtle::ConstantTimeEq as _;

use super::IN_USE;
use crate::Store;
use crate::board_forms::find_form;
use crate::containers;
use crate::db::Scope;
use crate::error::StoreError;

/// An intake form that a token opens ([`Store::open_board_form`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenForm {
    /// The organization it is of, which it is read and written in.
    pub org_id: String,
    /// The form.
    pub form_id: String,
    /// The board it sends cards to.
    pub container_id: String,
}

impl Store {
    /// The intake form whose token is `token`, while it takes cards: on a board that is
    /// no template, of a workspace and an organization in use that people work in
    /// together (never an account's own space) and has its public links on. `None` for
    /// any other token, the empty one too: one answer, whatever is wrong.
    ///
    /// The token found is compared again without showing through timing where it
    /// differs.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "resolves an intake form via its token"
    )]
    pub async fn open_board_form(&self, token: &str) -> Result<Option<OpenForm>, StoreError> {
        if token.is_empty() {
            return Ok(None);
        }
        self.system()
            .with_conn(async |scope| opened_by(scope, token).await)
            .await
    }

    /// What whoever holds the address `token` reads of its form
    /// ([`PublicBoardForm::of`]), while it takes cards as [`Store::open_board_form`]
    /// says: the token, the form, the policy of its organization and the properties of
    /// its board, read in one snapshot (`REPEATABLE READ READ ONLY`). A new token and a
    /// change of the form or its board committed meanwhile are all of what is read, or
    /// none: the address never reads a form as it is under one token and its board as
    /// it is under the next. With it, the organization it is of, from the same read.
    /// `None` for a token that opens no form that takes cards.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails, and
    /// [`StoreError::Corrupt`] for a stored form or board this server cannot read.
    #[expect(
        clippy::disallowed_methods,
        reason = "reads an intake form via its token"
    )]
    pub async fn public_board_form(
        &self,
        token: &str,
    ) -> Result<Option<(String, PublicBoardForm)>, StoreError> {
        if token.is_empty() {
            return Ok(None);
        }
        self.system()
            .read_snapshot(async |snapshot| {
                let scope = snapshot.scope();
                let Some(opened) = opened_by(scope, token).await? else {
                    return Ok(None);
                };
                let form = find_form(scope, &opened.container_id, &opened.form_id).await?;
                let board = containers::find_container(scope, &opened.container_id).await?;
                Ok(form.zip(board).map(|(form, board)| {
                    let public = PublicBoardForm::of(&form.settings, &board.card_properties);
                    (opened.org_id, public)
                }))
            })
            .await
    }
}

/// The form that `token`, which is not empty, opens while it takes cards, read in
/// `scope`, which reaches every organization.
async fn opened_by(scope: &mut Scope<'_>, token: &str) -> Result<Option<OpenForm>, StoreError> {
    let mut sql = scope.sql(
        "SELECT f.org_id, f.id, f.container_id, f.token FROM board_forms AS f \
         JOIN containers AS b ON b.id = f.container_id \
         JOIN workspaces AS t ON t.id = b.workspace_id \
         JOIN organizations AS o ON o.id = t.org_id WHERE f.token = ",
    );
    sql.bind(token)
        .push_bind(" AND f.enabled = ", true)
        .push_bind(" AND b.kind = ", "board")
        .push_bind(" AND b.is_template = ", false)
        .push_bind(" AND o.kind = ", "shared")
        .push_bind(" AND o.public_links = ", true)
        .push(IN_USE)
        .push(&scope.same_organization(&[("f", "b"), ("b", "t")]));
    let Some(row) = scope.fetch_optional(sql).await? else {
        return Ok(None);
    };
    let held: bool = row.text(3)?.as_bytes().ct_eq(token.as_bytes()).into();
    if !held {
        return Ok(None);
    }
    Ok(Some(OpenForm {
        org_id: row.id(0)?,
        form_id: row.id(1)?,
        container_id: row.id(2)?,
    }))
}
