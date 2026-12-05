//! What whoever holds a form's address sends: the card a form takes, checked and stored
//! in one transaction with the organization's policy and the board held, with what it
//! was sent agreeing to.

use fvoci_model::{Block, BoardForm, Card, FormSubmission};
use serde_json::Value;
use subtle::ConstantTimeEq as _;

use super::consents;
use super::rows::{FORM_COLUMNS, form_of_row, hold_board};
use crate::Store;
use crate::blocks::insert_blocks;
use crate::card_room;
use crate::db::{Id, LockRank, Param, RowLock, Scope};
use crate::directory::IN_USE;
use crate::error::StoreError;
use crate::file_refs::NewBodyFiles;
use crate::notification_noting::Telling;

/// What is sent to a form, as [`Store::submit_board_form`] checks it and stores its card.
pub struct FormCard<'a, R> {
    /// The form, by its identifier.
    pub form_id: &'a str,
    /// The board the form was found on.
    pub container_id: &'a str,
    /// The token the card came with: the form takes it only while it is the form's.
    pub token: &'a str,
    /// What was sent.
    pub submission: &'a FormSubmission,
    /// The identifier of the card it makes.
    pub card_id: &'a str,
    /// When it was sent, in milliseconds since the Unix epoch.
    pub at: i64,
    /// The source of randomness the form's assignment draws from.
    pub rolls: R,
}

impl<R> std::fmt::Debug for FormCard<'_, R> {
    /// Leaves out the token, what was sent and the source of randomness.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormCard")
            .field("form_id", &self.form_id)
            .field("container_id", &self.container_id)
            .field("card_id", &self.card_id)
            .finish_non_exhaustive()
    }
}

/// The card a form took ([`Store::submit_board_form`]).
#[derive(Debug)]
pub struct FormTaken {
    /// The card, as stored.
    pub card: Block,
    /// The other cards of the board that the write numbered anew.
    pub renumbered: Vec<Block>,
    /// The workspace of the board.
    pub workspace_id: String,
    /// What the form shows once it was sent, as it was when the card was taken.
    pub thank_you_message: String,
}

impl Store {
    /// Checks what is sent to a form and stores the card it makes, made by nobody, with
    /// the option its assignment draws for it, and counts it as the form's, in one
    /// transaction; and returns it as stored with the other cards of the board the
    /// write numbered anew.
    ///
    /// The organization's row is held first, against any change (`FOR SHARE`), as the
    /// order of the locks has it taken before the board's (`hold_policy`): a change
    /// of its policy waits for the card, and the card for a change under way, so that
    /// no card is taken once its public links are off. Everything is read again in the
    /// transaction with both held: the form takes the card only while it is on the
    /// board, takes cards, still has the token the card came with, and its organization
    /// is one that people work in together, in use, with its public links on. Consent
    /// is taken only to the words the form has then
    /// ([`FormSubmission::consent_to`]), and kept with the card. The answers are
    /// checked against the form's settings and the board's properties as they are
    /// then, and the card is made of those: what changed after the address was read is
    /// what counts.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the form takes no card under the token,
    /// [`StoreError::ConsentChanged`] if the submission consents to other words than
    /// the form asks to agree to, [`StoreError::Refused`] with every member of the
    /// submission that is refused, and what [`Store::insert_blocks`] returns for the
    /// card. Nothing is written for any of them.
    pub async fn submit_board_form<R>(
        &self,
        submitted: FormCard<'_, R>,
    ) -> Result<FormTaken, StoreError>
    where
        R: Iterator<Item = u64> + Send,
    {
        let FormCard {
            form_id,
            container_id,
            token,
            submission,
            card_id,
            at,
            rolls,
        } = submitted;
        self.transaction(async |scope| {
            hold_policy(scope, form_id).await?;
            let board = hold_board(scope, container_id).await?;
            let definitions = &board.card_properties;
            let form = taking_form(scope, container_id, form_id, token).await?;
            let consent = submission.consent_to(&form.settings)?;
            let made = Card {
                id: card_id.to_owned(),
                board_id: container_id.to_owned(),
                created_at: at,
                updated_at: at,
                ..Card::default()
            };
            let mut card = submission.card(&form.settings, definitions, made)?;
            let mut counts = form.assignment_counts;
            if let Some(assignment) = &form.settings.random_assignment
                && let Some(option) = assignment.choose(&counts, definitions, rolls)
            {
                card.properties.insert(
                    assignment.property_id.clone(),
                    Value::String(option.to_owned()),
                );
                *counts.entry(option.to_owned()).or_default() += 1;
            }
            let mut sql = scope.sql(
                "UPDATE board_forms SET submission_count = submission_count + 1, \
                 assignment_counts = ",
            );
            sql.bind(Param::jsonb(&counts)?)
                .push_bind(" WHERE id = ", Id(form_id));
            scope.execute(sql).await?;
            let mut blocks = [Block::from(card)];
            let telling = Telling::of(scope);
            insert_blocks(scope, &mut blocks, "", NewBodyFiles::Recorded, telling).await?;
            if let Some(given) = &consent {
                consents::record(scope, card_id, form_id, given, at).await?;
            }
            let renumbered = card_room::take_renumbered(scope, [blocks[0].id.as_str()]).await?;
            let [card] = blocks;
            Ok(FormTaken {
                card,
                renumbered,
                workspace_id: board.workspace_id,
                thank_you_message: form.settings.thank_you_message,
            })
        })
        .await
    }
}

/// Holds the row of the handle's organization against any change (`FOR SHARE`) to the
/// end of the transaction, at its rank ([`LockRank::Organization`], before the board's,
/// as `record_container_copied_out` holds it): [`StoreError::NotFound`] (of the form
/// `form_id`) unless it is in use, one people work in together, with its public links
/// on. A change of the organization (`update_organization`, which holds the row for
/// an update) waits for the transaction, and the transaction for a change under way,
/// whose policy it then reads.
async fn hold_policy(scope: &mut Scope<'_>, form_id: &str) -> Result<(), StoreError> {
    let org_key = scope.org_id().ok_or(StoreError::NoOrganization)?;
    let mut sql = scope.sql(
        "SELECT kind, public_links FROM organizations \
         WHERE deleted_at IS NULL AND is_system = false AND id = ",
    );
    sql.bind(scope.org()?);
    sql.push_lock(scope.row_lock(LockRank::Organization, &org_key, RowLock::Share));
    let takes_cards = match scope.fetch_optional(sql).await? {
        Some(row) => row.text(0)? == "shared" && row.bool(1)?,
        None => false,
    };
    if takes_cards {
        Ok(())
    } else {
        Err(StoreError::not_found(format_args!("form ID={form_id}")))
    }
}

/// The form of the board that takes cards under `token`, as it is with the board held,
/// in an organization that people work in together, in use, with its public links on;
/// [`StoreError::NotFound`] for any other. Every write of a form holds the board first,
/// so what is read is not changed before the transaction ends; nor is the
/// organization's policy, held by [`hold_policy`].
async fn taking_form(
    scope: &mut Scope<'_>,
    container_id: &str,
    form_id: &str,
    token: &str,
) -> Result<BoardForm, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        FORM_COLUMNS,
        " FROM board_forms AS f WHERE f.id = ",
    ]);
    sql.bind(Id(form_id))
        .push_bind(" AND f.container_id = ", Id(container_id))
        .push(
            " AND EXISTS (SELECT 1 FROM containers AS b \
             JOIN workspaces AS t ON t.id = b.workspace_id \
             JOIN organizations AS o ON o.id = t.org_id WHERE b.id = f.container_id",
        )
        .push_bind(" AND o.kind = ", "shared")
        .push_bind(" AND o.public_links = ", true)
        .push(IN_USE)
        .push(&scope.same_organization(&[("f", "b"), ("b", "t")]))
        .push(")");
    let form = scope
        .fetch_optional(sql)
        .await?
        .as_ref()
        .map(form_of_row)
        .transpose()?;
    form.filter(|form| {
        let held: bool = form.token.as_bytes().ct_eq(token.as_bytes()).into();
        held && form.settings.enabled
    })
    .ok_or_else(|| StoreError::not_found(format_args!("form ID={form_id}")))
}
