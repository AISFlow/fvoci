//! Korean PIPA compliance application logic: data subject re-consent and portability
//! packages, SaaS operator 2-factor step-up authorization, automatic `operator_audit_log`
//! recording, and legal register queries.

use fvoci_model::{
    AdminPrivilegePage, Me, OPERATOR_SEARCH_MAX_RESULTS, OperatorAuditChannel,
    OperatorAuditInspectRequest, OperatorAuditInspectResult, OperatorAuditOutcome,
    OperatorAuditPage, OperatorOverview, OperatorPolicies, OperatorPoliciesRequest,
    OperatorSuspensionRequest, OperatorSuspensionResult, OperatorUserSearchRequest,
    OperatorUserSearchResponse, PersonalDataPackage, PrivacyDestructionPage, ReconsentRequest,
    RefusalReason, Refusals, Session, User, is_id, operator_note, operator_reason,
    operator_search_query, policy_version,
};
use fvoci_store::{
    AgeConfirmation, AuditListScope, NewOperatorAudit, ReconsentInput, RegisterQuery,
    SuspensionAction, SuspensionOutcome, VerifyEmailOutcome,
};
use serde_json::{Value, json};

use super::App;
use crate::auth::now_millis;
use crate::error::{AppError, Reason};

/// Maximum age of `sessions.password_confirmed_at` for `/api/v1/operator/*` step-up
/// authentication (15 minutes, in milliseconds).
pub const OPERATOR_STEP_UP_WINDOW_MILLIS: i64 = 15 * 60 * 1_000;

/// Sentinel recorded in `operator_audit_log.reason` when an operator request fails
/// validation because the supplied reason was blank or invalid (satisfies the non-empty
/// DB check constraint while preserving an immutable record of the refused attempt).
const REFUSED_EMPTY_REASON: &str = "(invalid or empty reason refused)";

/// Request metadata captured for every SaaS operator web action.
#[derive(Debug, Clone, Copy)]
pub struct OperatorContext<'a> {
    /// Authenticated administrator user ID.
    pub actor_user_id: &'a str,
    /// Client IP address (`""` if unknown).
    pub client_ip: &'a str,
    /// Client `User-Agent` (`""` if absent).
    pub user_agent: &'a str,
}

/// Filter for listing `operator_audit_log` from the HTTP API layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatorAuditFilter {
    /// Return all audit entries.
    All,
    /// Return only uninspected audit entries.
    UninspectedOnly,
}

/// Cursor pagination input for legal register listings from the HTTP API layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OperatorRegisterQuery<'a> {
    /// Maximum entries requested.
    pub limit: u32,
    /// Exclusive cursor entry ID from `nextBefore`.
    pub before: Option<&'a str>,
}

impl<'a> OperatorRegisterQuery<'a> {
    const fn into_store(self) -> RegisterQuery<'a> {
        RegisterQuery {
            limit: self.limit,
            before: self.before,
        }
    }
}

/// Target identifiers attached to an `operator_audit_log` row.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct AuditTarget<'a> {
    subject_user_id: Option<&'a str>,
    target_org_id: Option<&'a str>,
}

impl App {
    /// Verifies both operator authentication invariants for `/api/v1/operator/*`:
    /// 1. `users.is_admin == true` (otherwise `403 admin_required`), and
    /// 2. `sessions.password_confirmed_at` is within [`OPERATOR_STEP_UP_WINDOW_MILLIS`]
    ///    (otherwise `403 password_confirmation_required`).
    ///
    /// # Errors
    ///
    /// Returns `403` (`processing_suspended`, `admin_required`, or
    /// `password_confirmation_required`) or a store error.
    pub async fn require_operator_step_up(&self, session: &Session) -> Result<User, AppError> {
        if session.processing_suspended_at.is_some() {
            return Err(AppError::processing_suspended());
        }
        let user = self.user(&session.user_id).await?;
        if !user.is_admin {
            return Err(
                AppError::forbidden("only an administrator of the instance may do this")
                    .with_reason(Reason::AdminRequired),
            );
        }
        let now = now_millis();
        let confirmed_recently = session
            .password_confirmed_at
            .is_some_and(|at| now.saturating_sub(at) <= OPERATOR_STEP_UP_WINDOW_MILLIS);
        if !confirmed_recently {
            return Err(AppError::password_confirmation_required());
        }
        Ok(user)
    }

    /// Validates and records explicit re-consent (`POST /users/me/consent`) against the
    /// active terms/privacy settings and policy versions.
    ///
    /// # Errors
    ///
    /// Returns `400` naming missing required consent flags, `404` if the user is missing,
    /// or the store's error.
    pub async fn record_reconsent(
        &self,
        user_id: &str,
        request: &ReconsentRequest,
    ) -> Result<Me, AppError> {
        let policies = self.store().instance_policies().await?;
        let legal = self.settings().legal();
        let terms_required = legal.terms.is_some() || !policies.terms_version.is_empty();
        let privacy_required = legal.privacy.is_some() || !policies.privacy_version.is_empty();
        let age_required = terms_required || privacy_required;
        let mut refused = Refusals::new();
        if terms_required && !request.accepted_terms {
            refused.refuse(
                "acceptedTerms",
                RefusalReason::Required,
                "agreement to the terms of service is required",
            );
        }
        if privacy_required && !request.accepted_privacy {
            refused.refuse(
                "acceptedPrivacy",
                RefusalReason::Required,
                "agreement to the privacy policy is required",
            );
        }
        if age_required && !request.confirmed_age {
            refused.refuse(
                "confirmedAge",
                RefusalReason::Required,
                "confirmation of age 14 or older is required",
            );
        }
        if !terms_required
            && !privacy_required
            && !request.accepted_terms
            && !request.accepted_privacy
            && !request.confirmed_age
        {
            refused.refuse(
                "acceptedTerms",
                RefusalReason::Required,
                "at least one consent confirmation is required",
            );
        }
        refused.into_result()?;

        let now = now_millis();
        let input = ReconsentInput {
            terms_version: request
                .accepted_terms
                .then_some(policies.terms_version.as_str()),
            privacy_version: request
                .accepted_privacy
                .then_some(policies.privacy_version.as_str()),
            age_confirmation: if request.confirmed_age {
                AgeConfirmation::Confirmed
            } else {
                AgeConfirmation::NotConfirmed
            },
            now,
        };
        let user = self.store().record_reconsent(user_id, input).await?;
        let pending = self.store().email_change_of(user_id, now).await?;
        Ok(Me::of(user, pending))
    }

    /// Returns the caller's PIPA Article 35 personal data portability package.
    ///
    /// # Errors
    ///
    /// Returns `404` if the user is missing or erased, and the store's error.
    pub async fn my_personal_data(&self, user_id: &str) -> Result<PersonalDataPackage, AppError> {
        self.store()
            .personal_data_package(user_id, now_millis())
            .await
            .map(|package| self.with_privacy_policy(package))
            .map_err(|error| {
                if error.is_not_found() {
                    AppError::not_found("user")
                } else {
                    error.into()
                }
            })
    }

    /// Returns the SaaS operator compliance overview (metadata counts and active policy
    /// versions only).
    ///
    /// # Errors
    ///
    /// Returns the store's error if a query fails.
    pub async fn operator_overview(&self) -> Result<OperatorOverview, AppError> {
        Ok(self.store().operator_overview().await?)
    }

    /// Searches data subject accounts via `POST /operator/users/search` and records an
    /// immutable `operator_audit_log` entry (without storing the raw PII search query)
    /// fail-closed before returning any personal data.
    ///
    /// # Errors
    ///
    /// Returns `400` if `reason` or `query` is invalid, or the store's error (including if
    /// audit persistence fails).
    pub async fn operator_search_users(
        &self,
        ctx: &OperatorContext<'_>,
        request: &OperatorUserSearchRequest,
    ) -> Result<OperatorUserSearchResponse, AppError> {
        let reason = self
            .checked_reason(ctx, "users_search", AuditTarget::default(), &request.reason)
            .await?;
        let query = match operator_search_query(&request.query) {
            Ok(query) => query,
            Err(error) => {
                let err = AppError::from(error);
                self.write_web_audit(
                    ctx,
                    "users_search",
                    AuditTarget::default(),
                    &reason,
                    audit_outcome(&err),
                    json!({ "status": err.status() }),
                )
                .await?;
                return Err(err);
            }
        };
        let result = self
            .store()
            .operator_search_users(&query, OPERATOR_SEARCH_MAX_RESULTS)
            .await
            .map_err(AppError::from);
        match result {
            Ok(users) => {
                self.write_web_audit(
                    ctx,
                    "users_search",
                    AuditTarget::default(),
                    &reason,
                    OperatorAuditOutcome::Succeeded,
                    json!({ "resultCount": users.len() }),
                )
                .await?;
                Ok(OperatorUserSearchResponse { users })
            }
            Err(error) => {
                self.write_web_audit(
                    ctx,
                    "users_search",
                    AuditTarget::default(),
                    &reason,
                    audit_outcome(&error),
                    json!({ "status": error.status() }),
                )
                .await?;
                Err(error)
            }
        }
    }

    /// Builds a PIPA Article 35 personal data package for `user_id` on behalf of an
    /// operator (strictly excluding personal spaces, diaries, and customer content) and
    /// records an immutable `operator_audit_log` entry fail-closed before returning data.
    ///
    /// # Errors
    ///
    /// Returns `400` if `reason` is invalid, `404` if `user_id` is not a live/non-erased
    /// account, or the store's error (including if audit persistence fails).
    pub async fn operator_personal_data_package(
        &self,
        ctx: &OperatorContext<'_>,
        user_id: &str,
        raw_reason: &str,
    ) -> Result<PersonalDataPackage, AppError> {
        let target = AuditTarget {
            subject_user_id: is_id(user_id).then_some(user_id),
            target_org_id: None,
        };
        let reason = self
            .checked_reason(ctx, "personal_data_package", target, raw_reason)
            .await?;
        let result = if is_id(user_id) {
            self.my_personal_data(user_id).await
        } else {
            Err(AppError::not_found("user"))
        };
        match result {
            Ok(package) => {
                self.write_web_audit(
                    ctx,
                    "personal_data_package",
                    target,
                    &reason,
                    OperatorAuditOutcome::Succeeded,
                    json!({
                        "sharedOrganizationCount": package.organizations.len(),
                        "sharedWorkspaceCount": package.workspaces.len(),
                    }),
                )
                .await?;
                Ok(package)
            }
            Err(error) => {
                self.write_web_audit(
                    ctx,
                    "personal_data_package",
                    target,
                    &reason,
                    audit_outcome(&error),
                    json!({ "status": error.status() }),
                )
                .await?;
                Err(error)
            }
        }
    }

    /// Suspends or resumes personal data processing for `user_id` (PIPA Article 37),
    /// committing the state mutation and `operator_audit_log` row atomically in one
    /// database transaction and closing active WebSocket connections on suspension.
    ///
    /// # Errors
    ///
    /// Returns `400` if `reason` is invalid, `404` if `user_id` is not an active account,
    /// `409` (`last_admin`) if suspending would leave no active unsuspended instance
    /// administrator, or the store's error.
    pub async fn operator_set_suspension(
        &self,
        ctx: &OperatorContext<'_>,
        user_id: &str,
        request: &OperatorSuspensionRequest,
    ) -> Result<OperatorSuspensionResult, AppError> {
        let action = if request.suspended {
            "suspend_processing"
        } else {
            "resume_processing"
        };
        let target = AuditTarget {
            subject_user_id: is_id(user_id).then_some(user_id),
            target_org_id: None,
        };
        let reason = self
            .checked_reason(ctx, action, target, &request.reason)
            .await?;
        let now = now_millis();
        let audit = web_audit_entry(
            ctx,
            action,
            target,
            &reason,
            OperatorAuditOutcome::Succeeded,
            json!({ "suspended": request.suspended }),
            now,
        );
        let result = if is_id(user_id) {
            let suspension = if request.suspended {
                SuspensionAction::Suspend { reason: &reason }
            } else {
                SuspensionAction::Resume
            };
            match self
                .store()
                .operator_set_processing_suspended(user_id, suspension, now, Some(&audit))
                .await
            {
                Ok(SuspensionOutcome::Applied(applied)) => Ok(applied),
                Ok(SuspensionOutcome::LastAdmin) => Err(AppError::conflict(
                    "the instance must keep an administrator",
                )
                .with_reason(Reason::LastAdmin)),
                Err(error) => Err(AppError::from(error)),
            }
        } else {
            Err(AppError::not_found("user"))
        };
        match result {
            Ok(applied) => {
                self.ws().close(applied.ended.into_scope());
                Ok(applied.result)
            }
            Err(error) => {
                self.write_web_audit(
                    ctx,
                    action,
                    target,
                    &reason,
                    audit_outcome(&error),
                    json!({ "status": error.status() }),
                )
                .await?;
                Err(error)
            }
        }
    }

    /// Immediately erases `user_id` on behalf of a web operator (preserving `last_admin`
    /// and `last_org_admin` invariants and atomically recording `privacy_destruction_log`
    /// and `operator_audit_log` in the finishing transaction).
    ///
    /// # Errors
    ///
    /// Returns `400` if `reason` is invalid, `404` if not found, `409` if erasure is
    /// refused, or the store's error.
    pub async fn operator_erase_user(
        &self,
        ctx: &OperatorContext<'_>,
        user_id: &str,
        raw_reason: &str,
    ) -> Result<(), AppError> {
        let target = AuditTarget {
            subject_user_id: is_id(user_id).then_some(user_id),
            target_org_id: None,
        };
        let reason = self
            .checked_reason(ctx, "erase_account", target, raw_reason)
            .await?;
        let audit = web_audit_entry(
            ctx,
            "erase_account",
            target,
            &reason,
            OperatorAuditOutcome::Succeeded,
            json!({}),
            now_millis(),
        );
        let result = if is_id(user_id) {
            self.erase_account_by_id_as_web_operator(user_id, ctx.actor_user_id, &audit)
                .await
        } else {
            Err(AppError::not_found("user"))
        };
        if let Err(error) = result {
            self.write_web_audit(
                ctx,
                "erase_account",
                target,
                &reason,
                audit_outcome(&error),
                json!({ "status": error.status() }),
            )
            .await?;
            return Err(error);
        }
        Ok(())
    }

    /// Verifies a pending signup (bound directly to exact `signup_id`) or active account's
    /// email address by `user_id` on behalf of a web operator, committing the mutation and
    /// `operator_audit_log` atomically in one transaction.
    ///
    /// # Errors
    ///
    /// Returns `400` if `reason` is invalid or the account has no email address, `404` if
    /// no matching signup or active account exists, or the store's error.
    pub async fn operator_verify_email(
        &self,
        ctx: &OperatorContext<'_>,
        user_id: &str,
        raw_reason: &str,
    ) -> Result<(), AppError> {
        let target = AuditTarget {
            subject_user_id: is_id(user_id).then_some(user_id),
            target_org_id: None,
        };
        let reason = self
            .checked_reason(ctx, "verify_email", target, raw_reason)
            .await?;
        let now = now_millis();
        let audit = web_audit_entry(
            ctx,
            "verify_email",
            target,
            &reason,
            OperatorAuditOutcome::Succeeded,
            json!({}),
            now,
        );
        let result = if is_id(user_id) {
            match self
                .confirm_signup_by_operator_id(user_id, now, &audit)
                .await
            {
                Ok(Some(_)) => Ok(()),
                Ok(None) => match self
                    .store()
                    .operator_verify_user_email(user_id, now, Some(&audit))
                    .await
                {
                    Ok(VerifyEmailOutcome::Verified | VerifyEmailOutcome::AlreadyVerified) => {
                        Ok(())
                    }
                    Ok(VerifyEmailOutcome::NoEmail) => Err(AppError::bad_request(
                        "account has no email address to verify",
                    )),
                    Err(error) => Err(error.into()),
                },
                Err(error) => Err(error),
            }
        } else {
            Err(AppError::not_found("user"))
        };
        if let Err(error) = result {
            self.write_web_audit(
                ctx,
                "verify_email",
                target,
                &reason,
                audit_outcome(&error),
                json!({ "status": error.status() }),
            )
            .await?;
            return Err(error);
        }
        Ok(())
    }

    /// Releases SSO enforcement on `org_id` on behalf of a web operator, committing the
    /// release and `operator_audit_log` atomically in one transaction.
    ///
    /// # Errors
    ///
    /// Returns `400` if `reason` is invalid, `404` if `org_id` is not a live shared
    /// organization, or the store's error.
    pub async fn operator_release_sso(
        &self,
        ctx: &OperatorContext<'_>,
        org_id: &str,
        raw_reason: &str,
    ) -> Result<(), AppError> {
        let target = AuditTarget {
            subject_user_id: None,
            target_org_id: is_id(org_id).then_some(org_id),
        };
        let reason = self
            .checked_reason(ctx, "release_sso", target, raw_reason)
            .await?;
        let audit = web_audit_entry(
            ctx,
            "release_sso",
            target,
            &reason,
            OperatorAuditOutcome::Succeeded,
            json!({}),
            now_millis(),
        );
        let result = self
            .release_sso_as_operator_with_audit(org_id, Some(&audit))
            .await;
        if let Err(error) = result {
            self.write_web_audit(
                ctx,
                "release_sso",
                target,
                &reason,
                audit_outcome(&error),
                json!({ "status": error.status() }),
            )
            .await?;
            return Err(error);
        }
        Ok(())
    }

    /// Lists one page of `operator_audit_log`.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the query fails.
    pub async fn operator_list_audit(
        &self,
        query: OperatorRegisterQuery<'_>,
        filter: OperatorAuditFilter,
    ) -> Result<OperatorAuditPage, AppError> {
        let scope_filter = match filter {
            OperatorAuditFilter::All => AuditListScope::All,
            OperatorAuditFilter::UninspectedOnly => AuditListScope::UninspectedOnly,
        };
        Ok(self
            .store()
            .list_operator_audit(query.into_store(), scope_filter)
            .await?)
    }

    /// Signs off monthly inspection of `operator_audit_log` up to `request.up_to_id` and
    /// records the inspection event in the same transaction.
    ///
    /// # Errors
    ///
    /// Returns `400` if `upToId` or `note` is invalid, `404` if `upToId` does not exist,
    /// or the store's error.
    pub async fn operator_inspect_audit(
        &self,
        ctx: &OperatorContext<'_>,
        request: &OperatorAuditInspectRequest,
    ) -> Result<OperatorAuditInspectResult, AppError> {
        let up_to_id = request.up_to_id.trim();
        if up_to_id.is_empty() || !is_id(up_to_id) {
            return Err(
                AppError::bad_request("upToId must be a valid identifier").with_field("upToId")
            );
        }
        let note = operator_note(&request.note)?;
        let reason = if note.is_empty() {
            "monthly operator audit log inspection sign-off"
        } else {
            note.as_str()
        };
        let now = now_millis();
        let entry = NewOperatorAudit {
            actor_user_id: Some(ctx.actor_user_id),
            actor_channel: OperatorAuditChannel::WebAdmin,
            client_ip: ctx.client_ip,
            user_agent: ctx.user_agent,
            action: "inspect_audit_log",
            subject_user_id: None,
            target_org_id: None,
            reason,
            outcome: OperatorAuditOutcome::Succeeded,
            detail: json!({ "upToId": up_to_id }),
            created_at: now,
        };
        Ok(self
            .store()
            .inspect_operator_audit(ctx.actor_user_id, up_to_id, now, &entry)
            .await?)
    }

    /// Lists one page of `admin_privilege_log` and records `list_privilege_register`
    /// fail-closed in `operator_audit_log` before returning data.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the query or audit write fails.
    pub async fn operator_list_privileges(
        &self,
        ctx: &OperatorContext<'_>,
        query: OperatorRegisterQuery<'_>,
    ) -> Result<AdminPrivilegePage, AppError> {
        const REASON: &str = "list admin privilege register";
        match self
            .store()
            .list_admin_privileges(query.into_store())
            .await
            .map_err(AppError::from)
        {
            Ok(page) => {
                self.write_web_audit(
                    ctx,
                    "list_privilege_register",
                    AuditTarget::default(),
                    REASON,
                    OperatorAuditOutcome::Succeeded,
                    json!({ "entryCount": page.entries.len() }),
                )
                .await?;
                Ok(page)
            }
            Err(error) => {
                self.write_web_audit(
                    ctx,
                    "list_privilege_register",
                    AuditTarget::default(),
                    REASON,
                    audit_outcome(&error),
                    json!({ "status": error.status() }),
                )
                .await?;
                Err(error)
            }
        }
    }

    /// Lists one page of `privacy_destruction_log`.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the query fails.
    pub async fn operator_list_destructions(
        &self,
        query: OperatorRegisterQuery<'_>,
    ) -> Result<PrivacyDestructionPage, AppError> {
        Ok(self
            .store()
            .list_privacy_destructions(query.into_store())
            .await?)
    }

    /// Updates the active instance policy versions (`termsVersion`, `privacyVersion`) and
    /// commits `operator_audit_log` atomically in the same transaction.
    ///
    /// # Errors
    ///
    /// Returns `400` if `reason`, `termsVersion`, or `privacyVersion` is invalid, or the
    /// store's error.
    pub async fn operator_update_policies(
        &self,
        ctx: &OperatorContext<'_>,
        request: &OperatorPoliciesRequest,
    ) -> Result<OperatorPolicies, AppError> {
        let reason = self
            .checked_reason(
                ctx,
                "update_policies",
                AuditTarget::default(),
                &request.reason,
            )
            .await?;
        let terms = match policy_version("termsVersion", &request.terms_version) {
            Ok(version) => version,
            Err(error) => {
                let err = AppError::from(error);
                self.write_web_audit(
                    ctx,
                    "update_policies",
                    AuditTarget::default(),
                    &reason,
                    audit_outcome(&err),
                    json!({ "status": err.status() }),
                )
                .await?;
                return Err(err);
            }
        };
        let privacy = match policy_version("privacyVersion", &request.privacy_version) {
            Ok(version) => version,
            Err(error) => {
                let err = AppError::from(error);
                self.write_web_audit(
                    ctx,
                    "update_policies",
                    AuditTarget::default(),
                    &reason,
                    audit_outcome(&err),
                    json!({ "status": err.status() }),
                )
                .await?;
                return Err(err);
            }
        };
        let now = now_millis();
        let audit = web_audit_entry(
            ctx,
            "update_policies",
            AuditTarget::default(),
            &reason,
            OperatorAuditOutcome::Succeeded,
            json!({
                "termsVersion": terms,
                "privacyVersion": privacy,
            }),
            now,
        );
        match self
            .store()
            .update_instance_policies(&terms, &privacy, now, Some(&audit))
            .await
            .map_err(AppError::from)
        {
            Ok(policies) => Ok(policies),
            Err(error) => {
                self.write_web_audit(
                    ctx,
                    "update_policies",
                    AuditTarget::default(),
                    &reason,
                    audit_outcome(&error),
                    json!({ "status": error.status() }),
                )
                .await?;
                Err(error)
            }
        }
    }

    /// Builds a [`NewOperatorAudit`] entry for a succeeded local Unix administration socket
    /// command so mutating commands can commit it atomically inside their store transaction.
    #[must_use]
    pub(crate) fn unix_operator_audit_entry<'a>(
        action: &'a str,
        subject_user_id: Option<&'a str>,
        target_org_id: Option<&'a str>,
        status: u16,
    ) -> NewOperatorAudit<'a> {
        NewOperatorAudit {
            actor_user_id: None,
            actor_channel: OperatorAuditChannel::UnixSocket,
            client_ip: "",
            user_agent: "",
            action,
            subject_user_id: subject_user_id.filter(|id| is_id(id)),
            target_org_id: target_org_id.filter(|id| is_id(id)),
            reason: "unix socket operator command",
            outcome: OperatorAuditOutcome::Succeeded,
            detail: json!({ "status": status }),
            created_at: now_millis(),
        }
    }

    /// Records a local Unix administration socket command in `operator_audit_log`,
    /// propagating persistence errors fail-closed.
    ///
    /// # Errors
    ///
    /// Returns the store's error if persisting the audit row fails.
    pub async fn record_unix_operator_audit(
        &self,
        action: &str,
        subject_user_id: Option<&str>,
        target_org_id: Option<&str>,
        outcome: OperatorAuditOutcome,
        status: u16,
    ) -> Result<(), AppError> {
        let entry = NewOperatorAudit {
            actor_user_id: None,
            actor_channel: OperatorAuditChannel::UnixSocket,
            client_ip: "",
            user_agent: "",
            action,
            subject_user_id: subject_user_id.filter(|id| is_id(id)),
            target_org_id: target_org_id.filter(|id| is_id(id)),
            reason: "unix socket operator command",
            outcome,
            detail: json!({ "status": status }),
            created_at: now_millis(),
        };
        self.store().record_operator_audit(&entry).await?;
        Ok(())
    }

    pub(super) async fn checked_reason(
        &self,
        ctx: &OperatorContext<'_>,
        action: &str,
        target: AuditTarget<'_>,
        raw_reason: &str,
    ) -> Result<String, AppError> {
        match operator_reason(raw_reason) {
            Ok(reason) => Ok(reason),
            Err(error) => {
                let err = AppError::from(error);
                self.write_web_audit(
                    ctx,
                    action,
                    target,
                    REFUSED_EMPTY_REASON,
                    OperatorAuditOutcome::Refused,
                    json!({ "status": err.status() }),
                )
                .await?;
                Err(err)
            }
        }
    }

    pub(super) async fn write_web_audit(
        &self,
        ctx: &OperatorContext<'_>,
        action: &str,
        target: AuditTarget<'_>,
        reason: &str,
        outcome: OperatorAuditOutcome,
        detail: Value,
    ) -> Result<(), AppError> {
        let entry = web_audit_entry(ctx, action, target, reason, outcome, detail, now_millis());
        self.store().record_operator_audit(&entry).await?;
        Ok(())
    }

    /// As [`App::reset_user_password`], optionally committing `operator_audit` in the
    /// same transaction as the password reset.
    ///
    /// # Errors
    ///
    /// As [`App::reset_user_password`].
    pub(crate) async fn reset_user_password_with_audit(
        &self,
        username: &str,
        password: &str,
        operator_audit: Option<&NewOperatorAudit<'_>>,
    ) -> Result<(), AppError> {
        if password.is_empty() {
            fvoci_model::check_new_password(password)?;
        }
        let user = self
            .store()
            .account_by_username(username)
            .await
            .map_err(|error| {
                if error.is_not_found() {
                    fvoci_store::StoreError::UserNotFound(username.to_owned())
                } else {
                    error
                }
            })?;
        fvoci_model::check_new_password_for(password, Some(&user.username), Some(&user.email))?;
        let set = self
            .store()
            .reset_user_password_with_audit(username, &self.hash(password).await?, operator_audit)
            .await?;
        self.ws().close(set.ended.into_scope());
        Ok(())
    }
}

pub(super) fn web_audit_entry<'a>(
    ctx: &OperatorContext<'a>,
    action: &'a str,
    target: AuditTarget<'a>,
    reason: &'a str,
    outcome: OperatorAuditOutcome,
    detail: Value,
    created_at: i64,
) -> NewOperatorAudit<'a> {
    NewOperatorAudit {
        actor_user_id: Some(ctx.actor_user_id),
        actor_channel: OperatorAuditChannel::WebAdmin,
        client_ip: ctx.client_ip,
        user_agent: ctx.user_agent,
        action,
        subject_user_id: target.subject_user_id,
        target_org_id: target.target_org_id,
        reason,
        outcome,
        detail,
        created_at,
    }
}

pub(super) fn audit_outcome(error: &AppError) -> OperatorAuditOutcome {
    if error.status() >= 500 {
        OperatorAuditOutcome::Failed
    } else {
        OperatorAuditOutcome::Refused
    }
}
