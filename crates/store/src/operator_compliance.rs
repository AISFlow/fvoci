//! Korean PIPA legal registers, instance policy versions, data subject consent/portability,
//! and SaaS operator compliance metadata queries.
//!
//! Strict boundary invariant: every query touching organization tables filters to
//! `o.kind = 'shared' AND o.is_system = false AND o.deleted_at IS NULL`. Personal spaces,
//! diaries, boards, wikis, courses, blocks, comments, and file contents are never read here.

mod package;
mod registers;

use std::collections::HashMap;
use std::fmt::Write as _;

use fvoci_model::{
    AdminPrivilegeChannel, AdminPrivilegePage, ConsentSource, OPERATOR_REGISTER_DEFAULT_LIMIT,
    OPERATOR_REGISTER_MAX_LIMIT, OPERATOR_SEARCH_MAX_RESULTS, OperatorAuditChannel,
    OperatorAuditInspectResult, OperatorAuditOutcome, OperatorAuditPage, OperatorOverview,
    OperatorPolicies, OperatorSuspensionResult, OperatorUserOrganization, OperatorUserSummary,
    OrgRole, PersonalDataPackage, PrivacyDestructionChannel, PrivacyDestructionKind,
    PrivacyDestructionPage, User, new_id,
};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::Store;
use crate::db::{Id, OptId, Param, Scope, Time};
use crate::error::StoreError;
use crate::sessions::{self, SessionsEnded};
use crate::users;

/// Whether a privilege log entry grants or revokes instance administrator rights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivilegeChange {
    /// Administrator rights were granted.
    Grant,
    /// Administrator rights were revoked.
    Revoke,
}

impl PrivilegeChange {
    const fn is_granted(self) -> bool {
        matches!(self, Self::Grant)
    }
}

/// Whether 14+ age confirmation was recorded in a consent event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgeConfirmation {
    /// The subject confirmed being at least 14 years old.
    Confirmed,
    /// Age confirmation was not asserted.
    NotConfirmed,
}

impl AgeConfirmation {
    const fn as_bool(self) -> bool {
        matches!(self, Self::Confirmed)
    }
}

/// Requested processing suspension change for an account (PIPA Article 37).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuspensionAction<'a> {
    /// Suspend processing with a non-empty reason and terminate active sessions.
    Suspend {
        /// Recorded suspension reason.
        reason: &'a str,
    },
    /// Lift processing suspension so the account may resume normal activity.
    Resume,
}

/// Filter for listing `operator_audit_log`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditListScope {
    /// Include both inspected and uninspected entries.
    All,
    /// Return only entries awaiting monthly inspection (`inspected_at IS NULL`).
    UninspectedOnly,
}

/// Cursor pagination input for legal register listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RegisterQuery<'a> {
    /// Maximum entries requested (`1..=OPERATOR_REGISTER_MAX_LIMIT`).
    pub limit: u32,
    /// Exclusive cursor entry ID from `next_before` of the previous page.
    pub before: Option<&'a str>,
}

impl RegisterQuery<'_> {
    pub(super) fn clamped_limit(self) -> usize {
        let raw = if self.limit == 0 {
            OPERATOR_REGISTER_DEFAULT_LIMIT
        } else {
            self.limit.min(OPERATOR_REGISTER_MAX_LIMIT)
        };
        usize::try_from(raw).unwrap_or(50)
    }
}

/// Input for inserting a row into `operator_audit_log`.
#[derive(Debug, Clone)]
pub struct NewOperatorAudit<'a> {
    /// Authenticated operator user ID (`None` for Unix socket commands).
    pub actor_user_id: Option<&'a str>,
    /// Channel through which the command arrived.
    pub actor_channel: OperatorAuditChannel,
    /// Client IP address (`""` for Unix socket).
    pub client_ip: &'a str,
    /// Client `User-Agent` (`""` for Unix socket).
    pub user_agent: &'a str,
    /// Action verb recorded in the register.
    pub action: &'a str,
    /// Target data subject user ID, if applicable.
    pub subject_user_id: Option<&'a str>,
    /// Target shared organization ID, if applicable.
    pub target_org_id: Option<&'a str>,
    /// Non-empty trimmed reason.
    pub reason: &'a str,
    /// Action outcome.
    pub outcome: OperatorAuditOutcome,
    /// Non-PII structured metadata object.
    pub detail: Value,
    /// Event timestamp in milliseconds since the Unix epoch.
    pub created_at: i64,
}

/// Input for inserting a row into `admin_privilege_log`.
#[derive(Debug, Clone, Copy)]
pub struct NewAdminPrivilege<'a> {
    /// Acting administrator user ID (`None` for bootstrap/Unix socket/housekeeping erasure).
    pub actor_user_id: Option<&'a str>,
    /// Channel through which privileges changed.
    pub actor_channel: AdminPrivilegeChannel,
    /// Target user ID whose administrator privilege changed.
    pub target_user_id: &'a str,
    /// Grant or revoke.
    pub change: PrivilegeChange,
    /// Non-empty trimmed reason.
    pub reason: &'a str,
    /// Client IP address, if triggered over HTTP.
    pub client_ip: &'a str,
    /// Event timestamp in milliseconds since the Unix epoch.
    pub created_at: i64,
}

/// Input for inserting a row into `privacy_destruction_log` (0% PII).
///
/// The `reason` column is always derived from [`Self::kind`] as a fixed canonical code
/// (`"operator_erasure"`, `"grace_period_expired"`, `"expired_signup_purged"`) so
/// free-form operator text can never introduce PII into the destruction register.
#[derive(Debug, Clone)]
pub struct NewPrivacyDestruction<'a> {
    /// Irreversible reference digest (`sha256:<hex>`), never raw PII or raw user ID.
    pub subject_ref: &'a str,
    /// Destruction trigger kind.
    pub kind: PrivacyDestructionKind,
    /// Channel through which destruction occurred.
    pub actor_channel: PrivacyDestructionChannel,
    /// Acting operator user ID, if triggered via `web_admin`.
    pub actor_user_id: Option<&'a str>,
    /// Non-PII counts and categories of destroyed items.
    pub destroyed_items: Value,
    /// Event timestamp in milliseconds since the Unix epoch.
    pub created_at: i64,
}

/// Metadata passed to `finish_account_erasure_with_audit` so legal destruction and admin
/// privilege revocation registers are recorded atomically in the erasure transaction.
#[derive(Debug, Clone, Copy)]
pub struct ErasureAudit<'a> {
    /// Whether this was grace-period erasure or immediate operator erasure.
    pub kind: PrivacyDestructionKind,
    /// Channel that triggered the erasure.
    pub actor_channel: PrivacyDestructionChannel,
    /// Operator account ID, if triggered via `web_admin`.
    pub actor_user_id: Option<&'a str>,
    /// Whether the erased account's personal space was removed during erasure.
    pub personal_space_destroyed: bool,
}

/// Fixed zero-PII canonical reason code stored in `privacy_destruction_log.reason`.
#[must_use]
pub const fn canonical_destruction_reason(kind: PrivacyDestructionKind) -> &'static str {
    match kind {
        PrivacyDestructionKind::AccountErasedGrace => "grace_period_expired",
        PrivacyDestructionKind::AccountErasedOperator => "operator_erasure",
        PrivacyDestructionKind::ExpiredSignupPurged => "expired_signup_purged",
    }
}

/// Counts of destroyed user records captured during `finish_account_erasure`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ErasedCounts {
    pub(crate) identities: u64,
    pub(crate) sessions: u64,
    pub(crate) tokens: u64,
    pub(crate) consents: u64,
}

/// Input for inserting a row into `user_consent_log`.
#[derive(Debug, Clone, Copy)]
pub struct NewConsent<'a> {
    /// Subject user ID.
    pub user_id: &'a str,
    /// Terms of service version accepted (`""` if unversioned).
    pub terms_version: &'a str,
    /// Privacy policy version accepted (`""` if unversioned).
    pub privacy_version: &'a str,
    /// Whether 14+ age confirmation was asserted.
    pub age_confirmation: AgeConfirmation,
    /// Consent collection channel.
    pub source: ConsentSource,
    /// Consent timestamp in milliseconds since the Unix epoch.
    pub created_at: i64,
}

/// Input for `Store::record_reconsent`.
#[derive(Debug, Clone, Copy)]
pub struct ReconsentInput<'a> {
    /// Terms version accepted now (`Some` updates `users.terms_version`/`terms_accepted_at`).
    pub terms_version: Option<&'a str>,
    /// Privacy policy version accepted now (`Some` updates `users.privacy_version`/`privacy_accepted_at`).
    pub privacy_version: Option<&'a str>,
    /// Whether 14+ age confirmation was asserted now.
    pub age_confirmation: AgeConfirmation,
    /// Timestamp in milliseconds since the Unix epoch.
    pub now: i64,
}

/// Result of [`Store::operator_set_processing_suspended`].
#[must_use = "close ended WebSocket sessions with Hub::close"]
#[derive(Debug, PartialEq, Eq)]
pub enum SuspensionOutcome {
    /// Processing suspension state was updated (and any audit entry committed in the
    /// same transaction).
    Applied(SuspensionApplied),
    /// Suspending the target account would leave the instance without an active,
    /// unsuspended instance administrator; nothing changed.
    LastAdmin,
}

/// Applied suspension state and ended sessions.
#[must_use = "close ended WebSocket sessions with Hub::close"]
#[derive(Debug, PartialEq, Eq)]
pub struct SuspensionApplied {
    /// Updated suspension state for the response.
    pub result: OperatorSuspensionResult,
    /// Sessions ended when processing was suspended.
    pub ended: SessionsEnded,
}

/// Result of `Store::operator_verify_user_email`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyEmailOutcome {
    /// The account's email address was marked verified now.
    Verified,
    /// The account's email address was already verified.
    AlreadyVerified,
    /// The account has no email address to verify.
    NoEmail,
}

/// Computes an irreversible SHA-256 reference key for `privacy_destruction_log.subject_ref`
/// so no raw email, username, or user ID is ever stored in the destruction register.
#[must_use]
pub fn subject_ref_hash(namespace: &str, raw_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(namespace.as_bytes());
    hasher.update(b":");
    hasher.update(raw_id.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(7 + digest.len() * 2);
    out.push_str("sha256:");
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

impl Store {
    /// Reads the active instance policy versions (`terms_version`, `privacy_version`,
    /// `policy_updated_at`).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn instance_policies(&self) -> Result<OperatorPolicies, StoreError> {
        self.with_conn(async |scope| read_instance_policies(scope).await)
            .await
    }

    /// Updates the active instance policy versions (`terms_version`, `privacy_version`),
    /// stamps `policy_updated_at = now`, and optionally commits `audit` into
    /// `operator_audit_log` in the same transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails.
    pub async fn update_instance_policies(
        &self,
        terms_version: &str,
        privacy_version: &str,
        now: i64,
        audit: Option<&NewOperatorAudit<'_>>,
    ) -> Result<OperatorPolicies, StoreError> {
        self.transaction(async |scope| {
            let mut sql = scope.sql("UPDATE instance SET terms_version = ");
            sql.bind(terms_version)
                .push_bind(", privacy_version = ", privacy_version)
                .push_bind(", policy_updated_at = ", Time(now))
                .push(" WHERE id = 1");
            scope.execute(sql).await?;
            let policies = read_instance_policies(scope).await?;
            if let Some(entry) = audit {
                record_operator_audit_in_tx(scope, entry).await?;
            }
            Ok(policies)
        })
        .await
    }

    /// Records explicit re-consent on `users` and appends a `reconsent` entry to
    /// `user_consent_log` in the same transaction.
    ///
    /// Idempotent: when the account already accepted the exact requested active policy
    /// versions and age confirmation, returns the existing user without duplicating a
    /// `user_consent_log` row.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::UserNotFound`] if no active user has `user_id`, and
    /// [`StoreError::Database`] if a statement fails.
    pub async fn record_reconsent(
        &self,
        user_id: &str,
        input: ReconsentInput<'_>,
    ) -> Result<User, StoreError> {
        self.transaction(async |scope| {
            users::lock_user(scope, user_id).await?;
            let current = users::get_user_by_id(scope, user_id).await?;
            let terms_already = input.terms_version.is_none_or(|version| {
                current.terms_accepted_at.is_some()
                    && current.terms_version.as_deref() == Some(version)
            });
            let privacy_already = input.privacy_version.is_none_or(|version| {
                current.privacy_accepted_at.is_some()
                    && current.privacy_version.as_deref() == Some(version)
            });
            let age_already = input.age_confirmation == AgeConfirmation::NotConfirmed
                || current.age_confirmed_at.is_some();
            if terms_already && privacy_already && age_already {
                return Ok(current);
            }
            let mut sql = scope.sql("UPDATE users SET updated_at = ");
            sql.bind(Time(input.now));
            if let Some(version) = input.terms_version {
                sql.push_bind(", terms_version = ", version)
                    .push_bind(", terms_accepted_at = ", Time(input.now));
            }
            if let Some(version) = input.privacy_version {
                sql.push_bind(", privacy_version = ", version)
                    .push_bind(", privacy_accepted_at = ", Time(input.now));
            }
            if input.age_confirmation == AgeConfirmation::Confirmed {
                sql.push_bind(", age_confirmed_at = ", Time(input.now));
            }
            sql.push_bind(" WHERE id = ", Id(user_id));
            scope.execute(sql).await?;

            record_user_consent_in_tx(
                scope,
                &NewConsent {
                    user_id,
                    terms_version: input.terms_version.unwrap_or_default(),
                    privacy_version: input.privacy_version.unwrap_or_default(),
                    age_confirmation: input.age_confirmation,
                    source: ConsentSource::Reconsent,
                    created_at: input.now,
                },
            )
            .await?;
            users::get_user_by_id(scope, user_id).await
        })
        .await
    }

    /// Returns `true` if `user_id` currently has `processing_suspended_at IS NOT NULL`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn is_processing_suspended(&self, user_id: &str) -> Result<bool, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope
                .sql("SELECT 1 FROM users WHERE processing_suspended_at IS NOT NULL AND id = ");
            sql.bind(Id(user_id)).push(" LIMIT 1");
            scope.exists(sql).await
        })
        .await
    }

    /// Builds a PIPA Article 35 personal data package for `user_id`. Personal spaces,
    /// diaries, and customer content are strictly excluded.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the account does not exist or has been erased,
    /// and [`StoreError::Database`] if a query fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "PIPA package spans user shared orgs"
    )]
    pub async fn personal_data_package(
        &self,
        user_id: &str,
        now: i64,
    ) -> Result<PersonalDataPackage, StoreError> {
        self.system()
            .with_conn(async |scope| package::read_package(scope, user_id, now).await)
            .await
    }

    /// Reads the SaaS operator compliance overview (metadata counts and active policy
    /// versions only; personal spaces are never counted).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if any query fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "operator overview counts shared orgs"
    )]
    pub async fn operator_overview(&self) -> Result<OperatorOverview, StoreError> {
        self.system()
            .with_conn(async |scope| {
                let active_user_count =
                    count_query(scope, "SELECT COUNT(*) FROM users WHERE deleted_at IS NULL")
                        .await?;
                let suspended_user_count = count_query(
                    scope,
                    "SELECT COUNT(*) FROM users \
                     WHERE deleted_at IS NULL AND processing_suspended_at IS NOT NULL",
                )
                .await?;
                let pending_deletion_user_count = count_query(
                    scope,
                    "SELECT COUNT(*) FROM users \
                     WHERE delete_after IS NOT NULL AND erased_at IS NULL",
                )
                .await?;
                let shared_organization_count = {
                    let mut sql = scope.sql(
                        "SELECT COUNT(*) FROM organizations \
                         WHERE kind = 'shared' AND deleted_at IS NULL AND is_system = ",
                    );
                    sql.bind(false);
                    scope.first(sql).await?.unwrap_or(0)
                };
                let uninspected_audit_count = count_query(
                    scope,
                    "SELECT COUNT(*) FROM operator_audit_log WHERE inspected_at IS NULL",
                )
                .await?;
                let sql = scope.sql(
                    "SELECT MAX(inspected_at) FROM operator_audit_log \
                     WHERE inspected_at IS NOT NULL",
                );
                let last_audit_inspected_at = scope
                    .fetch_optional(sql)
                    .await?
                    .map(|row| row.opt_time(0))
                    .transpose()?
                    .flatten();
                let policies = read_instance_policies(scope).await?;
                Ok(OperatorOverview {
                    active_user_count,
                    suspended_user_count,
                    pending_deletion_user_count,
                    shared_organization_count,
                    uninspected_audit_count,
                    last_audit_inspected_at,
                    terms_version: policies.terms_version,
                    privacy_version: policies.privacy_version,
                    policy_updated_at: policies.policy_updated_at,
                })
            })
            .await
    }

    /// Searches non-erased accounts by exact ID or case-insensitive substring on
    /// `username`, `email`, or `display_name`, attaching only `shared` organization
    /// memberships (personal spaces are never returned).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a query fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "operator search lists shared orgs"
    )]
    pub async fn operator_search_users(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<OperatorUserSummary>, StoreError> {
        let cap = i64::from(limit.clamp(1, OPERATOR_SEARCH_MAX_RESULTS));
        let needle = query.trim().to_lowercase();
        if needle.is_empty() || needle.contains('\0') {
            return Ok(Vec::new());
        }
        self.system()
            .with_conn(async |scope| {
                let mut sql = scope.sql(
                    "SELECT id, username, email, display_name, is_admin, email_verified_at, \
                     created_at, deleted_at, delete_after, processing_suspended_at, \
                     processing_suspended_reason, terms_version, privacy_version \
                     FROM users WHERE erased_at IS NULL AND (",
                );
                if fvoci_model::is_id(&needle) {
                    sql.push_bind("id = ", Id(&needle)).push(" OR ");
                }
                sql.push_bind("strpos(lower(username), ", needle.as_str())
                    .push(") > 0 OR ")
                    .push_bind("strpos(lower(email), ", needle.as_str())
                    .push(") > 0 OR ")
                    .push_bind("strpos(lower(display_name), ", needle.as_str())
                    .push_bind(") > 0) ORDER BY created_at DESC, id DESC LIMIT ", cap);
                let mut matched = Vec::new();
                for row in scope.fetch_all(sql).await? {
                    matched.push(OperatorUserSummary {
                        id: row.id(0)?,
                        username: row.text(1)?,
                        email: row.text(2)?,
                        display_name: row.text(3)?,
                        is_admin: row.bool(4)?,
                        email_verified_at: row.opt_time(5)?,
                        created_at: row.time(6)?,
                        deleted_at: row.opt_time(7)?,
                        delete_after: row.opt_time(8)?,
                        processing_suspended_at: row.opt_time(9)?,
                        processing_suspended_reason: row.opt_text(10)?,
                        terms_version: row.opt_text(11)?,
                        privacy_version: row.opt_text(12)?,
                        shared_organizations: Vec::new(),
                    });
                }
                attach_shared_organizations(scope, &mut matched).await?;
                Ok(matched)
            })
            .await
    }

    /// Sets or clears processing suspension on an active account, optionally committing
    /// `audit` into `operator_audit_log` in the same transaction.
    ///
    /// Suspending holds the instance lock and refuses (`SuspensionOutcome::LastAdmin`) if
    /// the target is the last active, unsuspended instance administrator. Active login
    /// sessions are ended while personal API tokens stay in place so token calls receive
    /// `403 processing_suspended`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::UserNotFound`] if no active user has `user_id`, and
    /// [`StoreError::Database`] if a statement fails.
    pub async fn operator_set_processing_suspended(
        &self,
        user_id: &str,
        action: SuspensionAction<'_>,
        now: i64,
        audit: Option<&NewOperatorAudit<'_>>,
    ) -> Result<SuspensionOutcome, StoreError> {
        self.transaction(async |scope| {
            let _held_instance = users::lock_instance(scope).await?;
            users::lock_user(scope, user_id).await?;
            match action {
                SuspensionAction::Suspend { reason } => {
                    let mut admin_sql = scope.sql("SELECT is_admin FROM users WHERE id = ");
                    admin_sql.bind(Id(user_id));
                    if scope.first::<bool>(admin_sql).await?.unwrap_or(false)
                        && !users::has_another_active_admin(scope, user_id).await?
                    {
                        return Ok(SuspensionOutcome::LastAdmin);
                    }
                    let mut sql = scope.sql("UPDATE users SET processing_suspended_at = ");
                    sql.bind(Time(now))
                        .push_bind(", processing_suspended_reason = ", reason)
                        .push_bind(", updated_at = ", Time(now))
                        .push_bind(" WHERE id = ", Id(user_id));
                    scope.execute(sql).await?;
                    let ended = sessions::end_sessions_for_suspension(scope, user_id).await?;
                    if let Some(entry) = audit {
                        record_operator_audit_in_tx(scope, entry).await?;
                    }
                    Ok(SuspensionOutcome::Applied(SuspensionApplied {
                        result: OperatorSuspensionResult {
                            user_id: user_id.to_owned(),
                            processing_suspended_at: Some(now),
                            processing_suspended_reason: Some(reason.to_owned()),
                        },
                        ended,
                    }))
                }
                SuspensionAction::Resume => {
                    let mut sql = scope.sql(
                        "UPDATE users SET processing_suspended_at = NULL, \
                         processing_suspended_reason = NULL, updated_at = ",
                    );
                    sql.bind(Time(now)).push_bind(" WHERE id = ", Id(user_id));
                    scope.execute(sql).await?;
                    if let Some(entry) = audit {
                        record_operator_audit_in_tx(scope, entry).await?;
                    }
                    Ok(SuspensionOutcome::Applied(SuspensionApplied {
                        result: OperatorSuspensionResult {
                            user_id: user_id.to_owned(),
                            processing_suspended_at: None,
                            processing_suspended_reason: None,
                        },
                        ended: SessionsEnded::none(),
                    }))
                }
            }
        })
        .await
    }

    /// Marks an active user's email address as verified at `now`, optionally committing
    /// `audit` into `operator_audit_log` in the same transaction when the outcome is
    /// [`VerifyEmailOutcome::Verified`] or [`VerifyEmailOutcome::AlreadyVerified`].
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::UserNotFound`] if no active user has `user_id`, and
    /// [`StoreError::Database`] if a statement fails.
    pub async fn operator_verify_user_email(
        &self,
        user_id: &str,
        now: i64,
        audit: Option<&NewOperatorAudit<'_>>,
    ) -> Result<VerifyEmailOutcome, StoreError> {
        self.transaction(async |scope| {
            users::lock_user(scope, user_id).await?;
            let mut sql = scope.sql("SELECT email, email_verified_at FROM users WHERE id = ");
            sql.bind(Id(user_id));
            let Some(row) = scope.fetch_optional(sql).await? else {
                return Err(StoreError::UserNotFound(user_id.to_owned()));
            };
            if row.text(0)?.trim().is_empty() {
                return Ok(VerifyEmailOutcome::NoEmail);
            }
            let outcome = if row.opt_time(1)?.is_some() {
                VerifyEmailOutcome::AlreadyVerified
            } else {
                let mut update = scope.sql("UPDATE users SET email_verified_at = ");
                update
                    .bind(Time(now))
                    .push_bind(", updated_at = ", Time(now))
                    .push_bind(" WHERE id = ", Id(user_id));
                scope.execute(update).await?;
                VerifyEmailOutcome::Verified
            };
            if let Some(entry) = audit {
                record_operator_audit_in_tx(scope, entry).await?;
            }
            Ok(outcome)
        })
        .await
    }

    /// Appends one immutable record to `operator_audit_log` and returns its ID.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the insert fails.
    pub async fn record_operator_audit(
        &self,
        entry: &NewOperatorAudit<'_>,
    ) -> Result<String, StoreError> {
        self.with_write_conn(async |scope| record_operator_audit_in_tx(scope, entry).await)
            .await
    }

    /// Lists one page of `operator_audit_log`, newest first.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a query fails.
    pub async fn list_operator_audit(
        &self,
        query: RegisterQuery<'_>,
        filter: AuditListScope,
    ) -> Result<OperatorAuditPage, StoreError> {
        self.with_conn(async |scope| registers::list_audit(scope, query, filter).await)
            .await
    }

    /// Signs off monthly inspection for uninspected `operator_audit_log` rows up to and
    /// including `up_to_id`, recording the sign-off audit entry in the same transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `up_to_id` does not exist in
    /// `operator_audit_log`, and [`StoreError::Database`] if a statement fails.
    pub async fn inspect_operator_audit(
        &self,
        actor_user_id: &str,
        up_to_id: &str,
        now: i64,
        audit_entry: &NewOperatorAudit<'_>,
    ) -> Result<OperatorAuditInspectResult, StoreError> {
        self.transaction(async |scope| {
            registers::inspect_audit(scope, actor_user_id, up_to_id, now, audit_entry).await
        })
        .await
    }

    /// Lists one page of `admin_privilege_log`, newest first.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a query fails.
    pub async fn list_admin_privileges(
        &self,
        query: RegisterQuery<'_>,
    ) -> Result<AdminPrivilegePage, StoreError> {
        self.with_conn(async |scope| registers::list_privileges(scope, query).await)
            .await
    }

    /// Lists one page of `privacy_destruction_log`, newest first.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a query fails.
    pub async fn list_privacy_destructions(
        &self,
        query: RegisterQuery<'_>,
    ) -> Result<PrivacyDestructionPage, StoreError> {
        self.with_conn(async |scope| registers::list_destructions(scope, query).await)
            .await
    }
}

pub(crate) async fn record_operator_audit_in_tx(
    scope: &mut Scope<'_>,
    entry: &NewOperatorAudit<'_>,
) -> Result<String, StoreError> {
    let id = new_id();
    let detail_json = Param::jsonb(&entry.detail)?;
    let mut sql = scope.sql(
        "INSERT INTO operator_audit_log (id, actor_user_id, actor_channel, client_ip, \
         user_agent, action, subject_user_id, target_org_id, reason, outcome, detail, \
         created_at) VALUES (",
    );
    sql.bind(Id(&id))
        .push_bind(", ", OptId(entry.actor_user_id.unwrap_or_default()))
        .push_bind(", ", entry.actor_channel.as_str())
        .push_bind(", ", entry.client_ip)
        .push_bind(", ", entry.user_agent)
        .push_bind(", ", entry.action)
        .push_bind(", ", OptId(entry.subject_user_id.unwrap_or_default()))
        .push_bind(", ", OptId(entry.target_org_id.unwrap_or_default()))
        .push_bind(", ", entry.reason)
        .push_bind(", ", entry.outcome.as_str())
        .push_bind(", ", detail_json)
        .push_bind(", ", Time(entry.created_at))
        .push(")");
    scope.execute(sql).await?;
    Ok(id)
}

pub(crate) async fn record_admin_privilege_in_tx(
    scope: &mut Scope<'_>,
    entry: &NewAdminPrivilege<'_>,
) -> Result<(), StoreError> {
    let id = new_id();
    let mut sql = scope.sql(
        "INSERT INTO admin_privilege_log (id, actor_user_id, actor_channel, target_user_id, \
         granted, reason, client_ip, created_at) VALUES (",
    );
    sql.bind(Id(&id))
        .push_bind(", ", OptId(entry.actor_user_id.unwrap_or_default()))
        .push_bind(", ", entry.actor_channel.as_str())
        .push_bind(", ", Id(entry.target_user_id))
        .push_bind(", ", entry.change.is_granted())
        .push_bind(", ", entry.reason)
        .push_bind(", ", entry.client_ip)
        .push_bind(", ", Time(entry.created_at))
        .push(")");
    scope.execute(sql).await?;
    Ok(())
}

pub(crate) async fn record_privacy_destruction_in_tx(
    scope: &mut Scope<'_>,
    entry: &NewPrivacyDestruction<'_>,
) -> Result<(), StoreError> {
    let id = new_id();
    let items_json = Param::jsonb(&entry.destroyed_items)?;
    let reason = canonical_destruction_reason(entry.kind);
    let mut sql = scope.sql(
        "INSERT INTO privacy_destruction_log (id, subject_ref, kind, actor_channel, \
         actor_user_id, reason, destroyed_items, created_at) VALUES (",
    );
    sql.bind(Id(&id))
        .push_bind(", ", entry.subject_ref)
        .push_bind(", ", entry.kind.as_str())
        .push_bind(", ", entry.actor_channel.as_str())
        .push_bind(", ", OptId(entry.actor_user_id.unwrap_or_default()))
        .push_bind(", ", reason)
        .push_bind(", ", items_json)
        .push_bind(", ", Time(entry.created_at))
        .push(")");
    scope.execute(sql).await?;
    Ok(())
}

pub(crate) async fn record_user_consent_in_tx(
    scope: &mut Scope<'_>,
    entry: &NewConsent<'_>,
) -> Result<(), StoreError> {
    let id = new_id();
    let mut sql = scope.sql(
        "INSERT INTO user_consent_log (id, user_id, terms_version, privacy_version, \
         age_confirmed, source, created_at) VALUES (",
    );
    sql.bind(Id(&id))
        .push_bind(", ", Id(entry.user_id))
        .push_bind(", ", entry.terms_version)
        .push_bind(", ", entry.privacy_version)
        .push_bind(", ", entry.age_confirmation.as_bool())
        .push_bind(", ", entry.source.as_str())
        .push_bind(", ", Time(entry.created_at))
        .push(")");
    scope.execute(sql).await?;
    Ok(())
}

/// Records legal registers inside `finish_account_erasure`: admin privilege revocation
/// (if the erased account was an admin) and the PII-free privacy destruction register.
pub(crate) async fn record_account_erasure_registers(
    scope: &mut Scope<'_>,
    user_id: &str,
    was_admin: Option<()>,
    counts: ErasedCounts,
    audit: ErasureAudit<'_>,
    now: i64,
) -> Result<(), StoreError> {
    if was_admin.is_some() {
        record_admin_privilege_in_tx(
            scope,
            &NewAdminPrivilege {
                actor_user_id: audit.actor_user_id,
                actor_channel: AdminPrivilegeChannel::Erasure,
                target_user_id: user_id,
                change: PrivilegeChange::Revoke,
                reason: canonical_destruction_reason(audit.kind),
                client_ip: "",
                created_at: now,
            },
        )
        .await?;
    }
    let subject_ref = subject_ref_hash("account", user_id);
    record_privacy_destruction_in_tx(
        scope,
        &NewPrivacyDestruction {
            subject_ref: &subject_ref,
            kind: audit.kind,
            actor_channel: audit.actor_channel,
            actor_user_id: audit.actor_user_id,
            destroyed_items: json!({
                "profile": true,
                "identities": counts.identities,
                "sessions": counts.sessions,
                "tokens": counts.tokens,
                "consents": counts.consents,
                "personalSpace": audit.personal_space_destroyed,
            }),
            created_at: now,
        },
    )
    .await
}

async fn read_instance_policies(scope: &mut Scope<'_>) -> Result<OperatorPolicies, StoreError> {
    let sql = scope
        .sql("SELECT terms_version, privacy_version, policy_updated_at FROM instance WHERE id = 1");
    match scope.fetch_optional(sql).await? {
        Some(row) => Ok(OperatorPolicies {
            terms_version: row.text(0)?,
            privacy_version: row.text(1)?,
            policy_updated_at: row.opt_time(2)?,
        }),
        None => Ok(OperatorPolicies::default()),
    }
}

async fn count_query(scope: &mut Scope<'_>, query: &'static str) -> Result<i64, StoreError> {
    let sql = scope.sql(query);
    Ok(scope.first(sql).await?.unwrap_or(0))
}

async fn attach_shared_organizations(
    scope: &mut Scope<'_>,
    users: &mut [OperatorUserSummary],
) -> Result<(), StoreError> {
    if users.is_empty() {
        return Ok(());
    }
    let mut sql = scope.sql(
        "SELECT om.user_id, o.id, o.name, om.role \
         FROM organization_members AS om \
         JOIN organizations AS o ON o.id = om.org_id \
         WHERE om.user_id IN (",
    );
    sql.bind_list(users.iter().map(|user| Id(&user.id)))
        .push_bind(") AND o.kind = 'shared' AND o.is_system = ", false)
        .push(" AND o.deleted_at IS NULL ORDER BY om.created_at ASC, o.id ASC");
    let mut by_user: HashMap<String, Vec<OperatorUserOrganization>> = HashMap::new();
    for row in scope.fetch_all(sql).await? {
        let user_id = row.id(0)?;
        let role = row
            .text(3)?
            .parse::<OrgRole>()
            .map_err(|error| StoreError::Corrupt {
                column: "role",
                reason: error.to_string(),
            })?;
        by_user
            .entry(user_id)
            .or_default()
            .push(OperatorUserOrganization {
                org_id: row.id(1)?,
                name: row.text(2)?,
                role,
            });
    }
    for user in users {
        if let Some(orgs) = by_user.remove(&user.id) {
            user.shared_organizations = orgs;
        }
    }
    Ok(())
}
