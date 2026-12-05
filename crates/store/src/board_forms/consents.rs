//! What whoever sent a card through a form agreed to (`board_form_consents`): the
//! form's consent text as it was when the card was stored, its digest, and when.
//!
//! A line is written with the card, in the transaction that takes it
//! ([`super::FormCard`]), and read by the board's admins with the card
//! ([`Store::board_form_consent`]). It hangs on no block by a key, as a card's activity
//! does: it stays while the card is in the trash and goes once the card is gone for
//! good ([`forget_gone_cards`]), with its organization, or by itself never.

use fvoci_model::{ConsentGiven, FormConsentRecord};

use crate::Store;
use crate::db::{Id, Row, Scope, SqlFragment, Time};
use crate::error::StoreError;

/// Keeps that the card `card_id`, which the form `form_id` takes, was sent agreeing to
/// `given` at `at`, in milliseconds since the Unix epoch.
pub(super) async fn record(
    scope: &mut Scope<'_>,
    card_id: &str,
    form_id: &str,
    given: &ConsentGiven,
    at: i64,
) -> Result<(), StoreError> {
    let mut sql = scope.sql(
        "INSERT INTO board_form_consents \
         (card_id, form_id, consent_digest, consent_text, accepted_at) VALUES (",
    );
    sql.bind(Id(card_id))
        .push_bind(", ", Id(form_id))
        .push_bind(", ", given.digest.as_str())
        .push_bind(", ", given.text.as_str())
        .push_bind(", ", Time(at))
        .push(")");
    scope.execute(sql).await?;
    Ok(())
}

/// Forgets what the cards that are gone for good, neither on a board nor in the trash,
/// were sent agreeing to.
pub(crate) async fn forget_gone_cards(scope: &mut Scope<'_>) -> Result<(), StoreError> {
    let mut statement = SqlFragment::of(&[
        "DELETE FROM board_form_consents AS c WHERE NOT EXISTS (SELECT 1 FROM blocks b \
         WHERE b.id = c.card_id",
    ]);
    statement
        .push_fragment(&scope.same_organization(&[("b", "c")]))
        .push(
            ") AND NOT EXISTS (SELECT 1 FROM deleted_blocks d \
             WHERE d.id = c.card_id",
        )
        .push_fragment(&scope.same_organization(&[("d", "c")]))
        .push(")");
    let mut sql = scope.sql(&statement);
    sql.changing_no_access();
    scope.execute(sql).await?;
    Ok(())
}

impl Store {
    /// What the card `card_id` of the board `board_id` was sent agreeing to through an
    /// intake form: the words, their digest, the form (none once it is deleted) and
    /// when. `None` for a card the board does not have, and for one that was not sent
    /// through a form that asked for consent.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn board_form_consent(
        &self,
        board_id: &str,
        card_id: &str,
    ) -> Result<Option<FormConsentRecord>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(
                "SELECT c.card_id, c.form_id, c.consent_digest, c.consent_text, c.accepted_at \
                 FROM board_form_consents AS c JOIN blocks AS b ON b.id = c.card_id \
                 WHERE c.card_id = ",
            );
            sql.bind(Id(card_id))
                .push_bind(" AND b.container_id = ", Id(board_id))
                .push_bind(" AND b.type = ", "card")
                .push(&scope.same_organization(&[("c", "b")]));
            scope
                .fetch_optional(sql)
                .await?
                .as_ref()
                .map(consent_of_row)
                .transpose()
        })
        .await
    }
}

fn consent_of_row(row: &Row) -> Result<FormConsentRecord, StoreError> {
    Ok(FormConsentRecord {
        card_id: row.id(0)?,
        form_id: row.opt_id(1)?,
        consent_digest: row.text(2)?,
        consent_text: row.text(3)?,
        accepted_at: row.time(4)?,
    })
}
