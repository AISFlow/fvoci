//! The yearly notice of how an account's personal data was collected, used and given
//! (PIPA Article 20-2): which accounts are owed the notice of a year, claiming them in
//! the record of the notices (`user_privacy_notice_log`), and whom a claimed notice
//! goes to as it is written.
//!
//! An account is claimed for a year by the row that records its notice, written in the
//! transaction that claims it (`claimed_at`): a second sweep (another run, the
//! operator's command) finds the account claimed. The delivery's outcome is written
//! when the mail server answers: `delivered_at` when it took the message, `refused_at`
//! when it refused it for good, after which that year's notice is not sent again. A
//! claim left without either a day after it was made ([`CLAIM_ANSWERED_WITHIN`]) is
//! owed again: its message was given up, withdrawn, or lost with a stopped server.

use fvoci_model::{CollectionSource, new_id};

use crate::Store;
use crate::account_origin;
use crate::db::{Id, RowLock, Scope, Sql, Time};
use crate::error::StoreError;

/// The most accounts one claim reads, whatever it finds of them: what bounds each
/// transaction of a sweep, so that none reads every account.
pub const NOTICE_WINDOW_MOST: i64 = 500;

/// How long a claim waits for its delivery's outcome before its account is owed the
/// notice again, in milliseconds. A notice waits in the mail queue for as long as the
/// way to the mail server stays closed, so one may still be on its way when its account
/// is claimed again: its recipient is read for the claim it was written for
/// ([`Store::privacy_notice_recipient`]), and it is withdrawn once that claim is
/// replaced, so that only the newer claim's message goes.
pub const CLAIM_ANSWERED_WITHIN: i64 = 24 * 60 * 60 * 1000;

/// What the mail server did with a claimed notice, as its record keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeOutcome {
    /// It took the message (`delivered_at`).
    Delivered,
    /// It refused the message for good (`refused_at`): the year's notice is not sent
    /// again.
    Refused,
}

impl NoticeOutcome {
    /// The column of the record this outcome is written to.
    const fn column(self) -> &'static str {
        match self {
            Self::Delivered => "delivered_at",
            Self::Refused => "refused_at",
        }
    }
}

/// The record of a notice of `year` (`l`) that leaves its account owed nothing more that
/// year: delivered, refused, or claimed within [`CLAIM_ANSWERED_WITHIN`] of `now`.
fn push_answered_or_waiting(sql: &mut Sql, year: i32, now: i64) {
    sql.push_bind(" AND l.notice_year = ", i64::from(year))
        .push(" AND (l.delivered_at IS NOT NULL OR l.refused_at IS NOT NULL")
        .push_bind(
            " OR l.claimed_at > ",
            Time(now.saturating_sub(CLAIM_ANSWERED_WITHIN)),
        )
        .push(")");
}

/// The accounts a notice goes to (`u` is the account): in use, neither leaving nor
/// being erased, whose processing is not stopped (PIPA Article 37), and with an address
/// of their own. The address a provider gave for an identity is nobody's word but the
/// provider's: an account a provider made has none of its own and is sent nothing.
const OWED: &str = "u.deleted_at IS NULL AND u.erase_started_at IS NULL \
                    AND u.erased_at IS NULL AND u.processing_suspended_at IS NULL \
                    AND u.email <> ''";

/// What one claim asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeClaim<'a> {
    /// The year of the notice: the calendar year, in UTC, the sweep runs in.
    pub year: i32,
    /// The account after which the claim reads, by identifier; `None` from the first.
    pub after: Option<&'a str>,
    /// How many accounts the claim reads, from 1 to [`NOTICE_WINDOW_MOST`].
    pub window: i64,
    /// How many of them it claims at most: the places the mail queue has for them.
    pub most: usize,
    /// An account made after this time, in milliseconds since the Unix epoch, is not
    /// owed the notice yet.
    pub made_before: i64,
    /// When the notice is claimed, in milliseconds since the Unix epoch.
    pub now: i64,
}

/// What one claim did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoticeBatch {
    /// The accounts it claimed, by identifier, in order: each is owed this notice
    /// alone, now recorded as sent.
    pub claimed: Vec<String>,
    /// Where the next claim reads from: after this account. `None` once the claim read
    /// the last account.
    pub next_after: Option<String>,
}

/// Whom a claimed notice goes to, as the account is when the notice is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeRecipient {
    /// The account's own address.
    pub email: String,
    /// The language the person chose (`user_settings.language`); `auto` if none.
    pub language: String,
    /// Where the account's data came from, oldest first.
    pub sources: Vec<CollectionSource>,
}

/// The accounts and the record of the notices are no organization's: the server asks
/// through its housekeeping's handle, whose reach names the organizations the sources
/// are read of.
impl Store {
    /// Claims for the notice of `claim.year` the accounts that are owed it, among the
    /// `claim.window` accounts after `claim.after` in the order of their identifiers,
    /// up to `claim.most` of them: those that are in use with an address of their own,
    /// made at `claim.made_before` or earlier, and owed that year's notice still (none
    /// delivered or refused, and no claim of it waiting for its outcome). Each is
    /// recorded as claimed at `claim.now`, under the privacy policy's version of then,
    /// in the transaction that claims it; one a concurrent claim took first is left to
    /// it.
    /// The accounts are held against any change as they are claimed and read again: one
    /// whose erasure began after the window was read is not claimed, and one whose
    /// erasure begins later waits for the claim, whose record it then de-identifies. One
    /// that another transaction holds (its erasure, or any change of it, under way) is
    /// passed over, and claimed by a later sweep if it is still owed the notice then.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails; nothing is claimed then.
    pub async fn claim_privacy_notices(
        &self,
        claim: NoticeClaim<'_>,
    ) -> Result<NoticeBatch, StoreError> {
        let window = claim.window.clamp(1, NOTICE_WINDOW_MOST);
        if claim.most == 0 {
            return Ok(NoticeBatch {
                claimed: Vec::new(),
                next_after: claim.after.map(str::to_owned),
            });
        }
        self.transaction(async |scope| {
            let (owed, next_after) = read_owed(scope, &claim, window).await?;
            let owed = hold_still_owed(scope, &owed).await?;
            let claimed = record_claims(scope, &owed, claim.year, claim.now).await?;
            Ok(NoticeBatch {
                claimed,
                next_after,
            })
        })
        .await
    }

    /// Whom the notice of `year` claimed for the account `user_id` at `claimed_at` goes
    /// to now: `None` if the account is owed no notice any more (it is leaving, its
    /// processing was stopped, it has no address of its own), or that claim has an
    /// outcome already, was made again since, or is not there.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a query fails.
    pub async fn privacy_notice_recipient(
        &self,
        user_id: &str,
        year: i32,
        claimed_at: i64,
    ) -> Result<Option<NoticeRecipient>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(
                "SELECT u.email, COALESCE(s.language, 'auto') FROM users AS u \
                     LEFT JOIN user_settings AS s ON s.user_id = u.id WHERE ",
            );
            sql.push(OWED)
                .push_bind(" AND u.id = ", Id(user_id))
                .push(
                    " AND EXISTS (SELECT 1 FROM user_privacy_notice_log AS l \
                         WHERE l.user_id = u.id",
                )
                .push_bind(" AND l.notice_year = ", i64::from(year))
                .push_bind(" AND l.claimed_at = ", Time(claimed_at))
                .push(" AND l.delivered_at IS NULL AND l.refused_at IS NULL)");
            let Some(row) = scope.fetch_optional(sql).await? else {
                return Ok(None);
            };
            Ok(Some(NoticeRecipient {
                email: row.text(0)?,
                language: row.text(1)?,
                sources: account_origin::read_sources(scope, user_id).await?,
            }))
        })
        .await
    }

    /// Writes `outcome` at `at` to the claim of the notice of `year` that the account
    /// `user_id` was claimed for at `claimed_at`, if it has none yet. Returns whether
    /// it did: not for a claim made again since, an account erased since, or one
    /// answered already.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails.
    pub async fn record_privacy_notice_outcome(
        &self,
        user_id: &str,
        year: i32,
        claimed_at: i64,
        outcome: NoticeOutcome,
        at: i64,
    ) -> Result<bool, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql("UPDATE user_privacy_notice_log SET ");
            sql.push(outcome.column())
                .push_bind(" = ", Time(at))
                .push_bind(" WHERE user_id = ", Id(user_id))
                .push_bind(" AND notice_year = ", i64::from(year))
                .push_bind(" AND claimed_at = ", Time(claimed_at))
                .push(" AND delivered_at IS NULL AND refused_at IS NULL");
            Ok(scope.execute(sql).await? > 0)
        })
        .await
    }
}

/// Reads the accounts of the claim's window, and returns those owed its notice, up to
/// `claim.most`, with where the next claim reads from: after the last account claimed
/// when that many were found, after the last account read otherwise, and nowhere once
/// the window ran past the last account.
async fn read_owed(
    scope: &mut Scope<'_>,
    claim: &NoticeClaim<'_>,
    window: i64,
) -> Result<(Vec<String>, Option<String>), StoreError> {
    let mut sql = scope.sql("SELECT u.id, (");
    sql.push(OWED)
        .push_bind(" AND u.created_at <= ", Time(claim.made_before))
        .push(
            " AND NOT EXISTS (SELECT 1 FROM user_privacy_notice_log AS l \
             WHERE l.user_id = u.id",
        );
    push_answered_or_waiting(&mut sql, claim.year, claim.now);
    sql.push(")) FROM users AS u");
    if let Some(after) = claim.after {
        sql.push_bind(" WHERE u.id > ", Id(after));
    }
    sql.push_bind(" ORDER BY u.id LIMIT ", window);
    let rows = scope.fetch_all(sql).await?;
    let mut owed = Vec::new();
    let mut last = claim.after.map(str::to_owned);
    for row in &rows {
        if owed.len() == claim.most {
            return Ok((owed, last));
        }
        let user_id = row.id(0)?;
        if row.bool(1)? {
            owed.push(user_id.clone());
        }
        last = Some(user_id);
    }
    let read_to_the_end = i64::try_from(rows.len()).unwrap_or(i64::MAX) < window;
    Ok((owed, if read_to_the_end { None } else { last }))
}

/// Holds the accounts of `owed` against any change until the claim ends, and returns
/// those still owed a notice as they are held. The window was read without holding
/// anything: an account whose erasure began since then is left out, as is one another
/// transaction holds (`SKIP LOCKED`: its erasure, or another change of it, may be under
/// way, and the claim waits for nobody), and the erasure of one held here waits for
/// the claim, so that it finds the claim's record to de-identify.
async fn hold_still_owed(
    scope: &mut Scope<'_>,
    owed: &[String],
) -> Result<Vec<String>, StoreError> {
    if owed.is_empty() {
        return Ok(Vec::new());
    }
    let mut sql = scope.sql("SELECT u.id FROM users AS u WHERE u.id IN (");
    sql.bind_list(owed.iter().map(|id| Id(id)))
        .push(") AND ")
        .push(OWED)
        .push(" ORDER BY u.id");
    sql.push_lock(scope.skipping_held(RowLock::Share));
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| row.id(0))
        .collect()
}

/// Records the notice of `year` as claimed at `now` for each account of `owed`, under
/// the privacy policy's version of now, or claims again one whose claim has waited for
/// its outcome longer than [`CLAIM_ANSWERED_WITHIN`]; returns the accounts claimed, in
/// order, without those another transaction claimed or answered first.
async fn record_claims(
    scope: &mut Scope<'_>,
    owed: &[String],
    year: i32,
    now: i64,
) -> Result<Vec<String>, StoreError> {
    if owed.is_empty() {
        return Ok(Vec::new());
    }
    let mut sql = scope.sql(
        "INSERT INTO user_privacy_notice_log AS l (id, user_id, notice_year, \
         policy_version, claimed_at) SELECT v.id, v.user_id, v.notice_year, \
         COALESCE((SELECT privacy_version FROM instance WHERE id = 1), ''), v.claimed_at \
         FROM (VALUES ",
    );
    for (index, user_id) in owed.iter().enumerate() {
        let id = new_id();
        let open = if index == 0 { "(" } else { ", (" };
        sql.push_bind(open, Id(&id))
            .push_bind(", ", Id(user_id))
            .push_bind(", ", i64::from(year))
            .push_bind(", ", Time(now))
            .push(")");
    }
    sql.push(
        ") AS v (id, user_id, notice_year, claimed_at) \
         ON CONFLICT (user_id, notice_year) DO UPDATE SET claimed_at = EXCLUDED.claimed_at, \
         policy_version = EXCLUDED.policy_version \
         WHERE l.delivered_at IS NULL AND l.refused_at IS NULL",
    )
    .push_bind(
        " AND l.claimed_at <= ",
        Time(now.saturating_sub(CLAIM_ANSWERED_WITHIN)),
    )
    .push(" RETURNING l.user_id");
    let mut claimed = scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| row.id(0))
        .collect::<Result<Vec<String>, StoreError>>()?;
    claimed.sort_unstable();
    Ok(claimed)
}
