//! What the operator console reads and changes of the suppression list: an address
//! looked up by its digest, the list a page at a time, an address put on it by hand,
//! and a suppression lifted. Each change records its `operator_audit_log` entry in its
//! own transaction.

use fvoci_model::{
    MailEventSource, MailSuppression, MailSuppressionCursor, MailSuppressionPage,
    MailSuppressionReason,
};

use super::{
    SUPPRESSION_COLUMNS, Suppression, hold_address, insert_new_suppression, suppression_from_row,
};
use crate::db::{Id, Time};
use crate::operator_compliance::{NewOperatorAudit, record_operator_audit_in_tx};
use crate::{Store, StoreError};

/// The most suppressions one page holds.
pub const MAX_PAGE: usize = 200;

impl Store {
    /// The suppression of the address of `digest`, if it is on the list, and the
    /// bounces for a while counted of it in a window that began after `window_from`,
    /// both as of one moment: the count that reaches the threshold goes in the
    /// transaction that puts the address on the list, and this sees both or neither.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a query fails.
    pub async fn mail_suppression_lookup(
        &self,
        digest: &str,
        window_from: i64,
    ) -> Result<(Option<MailSuppression>, i64), StoreError> {
        self.read_snapshot(async |snapshot| {
            let scope = snapshot.scope();
            let mut sql = scope.sql("SELECT ");
            sql.push(SUPPRESSION_COLUMNS)
                .push(" FROM mail_suppressions WHERE address_digest = ")
                .bind(digest);
            let suppression = match scope.fetch_optional(sql).await? {
                Some(row) => Some(suppression_from_row(&row)?),
                None => None,
            };
            let mut soft =
                scope.sql("SELECT bounce_count FROM mail_soft_bounces WHERE address_digest = ");
            soft.bind(digest)
                .push_bind(" AND window_started_at > ", Time(window_from));
            let soft_bounces = scope.first::<i64>(soft).await?.unwrap_or(0);
            Ok((suppression, soft_bounces))
        })
        .await
    }

    /// One page of the suppression list, the most recently suppressed first:
    /// descending `(suppressed_at, id)`, after `before` if it is given; the page's
    /// `next_before` is the [`MailSuppressionCursor`] of its last entry. `limit` is
    /// clamped to 1-200.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a query fails, or
    /// [`StoreError::TimeOutOfRange`] if `before` names a time no database holds.
    pub async fn list_mail_suppressions(
        &self,
        limit: usize,
        before: Option<&MailSuppressionCursor>,
    ) -> Result<MailSuppressionPage, StoreError> {
        let limit = limit.clamp(1, MAX_PAGE);
        let fetch = i64::try_from(limit + 1).unwrap_or(1);
        self.with_conn(async |scope| {
            let mut sql = scope.sql("SELECT ");
            sql.push(SUPPRESSION_COLUMNS)
                .push(" FROM mail_suppressions WHERE 1 = 1");
            if let Some(before) = before {
                sql.push_bind(" AND (suppressed_at, id) < (", Time(before.suppressed_at()))
                    .push_bind(", ", Id(before.id()))
                    .push(")");
            }
            sql.push_bind(" ORDER BY suppressed_at DESC, id DESC LIMIT ", fetch);
            let mut entries = scope
                .fetch_all(sql)
                .await?
                .iter()
                .map(suppression_from_row)
                .collect::<Result<Vec<_>, _>>()?;
            let next_before = (entries.len() > limit).then(|| {
                entries.truncate(limit);
                entries
                    .last()
                    .map(|last| MailSuppressionCursor::after(last).to_string())
            });
            Ok(MailSuppressionPage {
                entries,
                next_before: next_before.flatten(),
            })
        })
        .await
    }

    /// Puts the address of `digest` on the list by hand at `now`, unless it is there
    /// already, and records the operator's `audit` entry, made of the suppression and of
    /// whether this put it there, in the same transaction. The bounces for a while
    /// counted of the address go.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails; nothing is kept then.
    pub async fn suppress_mail_by_hand<'a>(
        &self,
        digest: &str,
        now: i64,
        audit: impl FnOnce(&MailSuppression, bool) -> NewOperatorAudit<'a>,
    ) -> Result<(MailSuppression, bool), StoreError> {
        self.transaction(async |scope| {
            let manual = Suppression {
                digest,
                reason: MailSuppressionReason::Manual,
                source: MailEventSource::Operator,
                first_seen: now,
                last_seen: now,
                events: 1,
            };
            hold_address(scope, digest).await?;
            // The count's row first, then the list's, in the order an event that reaches
            // the threshold takes them: the two never wait for each other.
            let mut counted = scope.sql("DELETE FROM mail_soft_bounces WHERE address_digest = ");
            counted.bind(digest);
            scope.execute(counted).await?;
            let (suppression, added) =
                if let Some(added) = insert_new_suppression(scope, &manual).await? {
                    (added, true)
                } else {
                    let mut there = scope.sql("SELECT ");
                    there
                        .push(SUPPRESSION_COLUMNS)
                        .push(" FROM mail_suppressions WHERE address_digest = ")
                        .bind(digest);
                    let row = scope
                        .fetch_optional(there)
                        .await?
                        .ok_or_else(|| StoreError::not_found("mail suppression"))?;
                    (suppression_from_row(&row)?, false)
                };
            record_operator_audit_in_tx(scope, &audit(&suppression, added)).await?;
            Ok((suppression, added))
        })
        .await
    }

    /// Lifts the suppression `id`: its address may be mailed again. Records the
    /// operator's `audit` entry, made of the suppression lifted, in the same
    /// transaction; `None`, with nothing recorded, if there is no such suppression.
    /// The address's turn is taken first, as every other change of it takes it: a lift
    /// and the operator putting the address on the list again, or an event of it, come
    /// one after the other, and the suppression is looked for again once the turn is
    /// held.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails; nothing is changed then.
    pub async fn lift_mail_suppression<'a>(
        &self,
        id: &str,
        audit: impl FnOnce(&MailSuppression) -> NewOperatorAudit<'a>,
    ) -> Result<Option<MailSuppression>, StoreError> {
        self.transaction(async |scope| {
            let mut address = scope.sql("SELECT address_digest FROM mail_suppressions WHERE id = ");
            address.bind(Id(id));
            let Some(digest) = scope.first::<String>(address).await? else {
                return Ok(None);
            };
            hold_address(scope, &digest).await?;
            let mut lift = scope.sql("DELETE FROM mail_suppressions WHERE id = ");
            lift.bind(Id(id))
                .push_bind(" AND address_digest = ", digest.as_str())
                .push(" RETURNING ")
                .push(SUPPRESSION_COLUMNS);
            let Some(row) = scope.fetch_optional(lift).await? else {
                return Ok(None);
            };
            let lifted = suppression_from_row(&row)?;
            record_operator_audit_in_tx(scope, &audit(&lifted)).await?;
            Ok(Some(lifted))
        })
        .await
    }
}
