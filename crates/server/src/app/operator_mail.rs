//! What the operator does with the suppression list of outgoing mail
//! (`/api/v1/operator/mail-suppressions*`, behind the operator's step-up): reads a page
//! of it, which names no address, recorded as the register of privileges is (a fixed
//! reason, before the page is answered); and looks an address up, puts one on the list
//! by hand, or lifts a suppression, each with the operator's reason. Every record in
//! `operator_audit_log` names the address by its digest, never the address. Putting an
//! address on the list and lifting it commit their record in the same transaction.

use fvoci_model::{
    MailSuppression, MailSuppressionAddressRequest, MailSuppressionCursor, MailSuppressionLookup,
    MailSuppressionPage, OperatorAuditOutcome, OperatorReasonRequest,
};
use serde_json::json;

use super::App;
use super::OperatorContext;
use super::operator_compliance::{AuditTarget, audit_outcome, web_audit_entry};
use crate::auth::now_millis;
use crate::error::{AppError, Reason};

const LIST: &str = "list_mail_suppressions";
const LOOKUP: &str = "lookup_mail_suppression";
const SUPPRESS: &str = "suppress_mail_address";
const LIFT: &str = "lift_mail_suppression";

impl App {
    /// One page of the suppression list, the most recently suppressed first. The read
    /// is recorded as `list_mail_suppressions` before the page is answered, and a
    /// failed read is recorded too.
    ///
    /// # Errors
    ///
    /// Returns the store's error, of the read or of its record.
    pub async fn operator_list_mail_suppressions(
        &self,
        ctx: &OperatorContext<'_>,
        limit: u32,
        before: Option<&MailSuppressionCursor>,
    ) -> Result<MailSuppressionPage, AppError> {
        const REASON: &str = "list the suppression list of outgoing mail";
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        let listed = self
            .store()
            .list_mail_suppressions(limit, before)
            .await
            .map_err(AppError::from);
        let (outcome, detail) = match &listed {
            Ok(page) => (
                OperatorAuditOutcome::Succeeded,
                json!({ "entryCount": page.entries.len() }),
            ),
            Err(error) => (audit_outcome(error), json!({ "status": error.status() })),
        };
        let target = AuditTarget::default();
        self.write_web_audit(ctx, LIST, target, REASON, outcome, detail)
            .await?;
        listed
    }

    /// What the list holds of the request's address: its suppression, if any, and the
    /// bounces for a while counted of it in the current window.
    ///
    /// # Errors
    ///
    /// Returns 400 for an empty or invalid reason or address, 409
    /// (`secret_key_required`) if the server keeps no list, or the store's error.
    pub async fn operator_lookup_mail_suppression(
        &self,
        ctx: &OperatorContext<'_>,
        request: &MailSuppressionAddressRequest,
    ) -> Result<MailSuppressionLookup, AppError> {
        let target = AuditTarget::default();
        let reason = self
            .checked_reason(ctx, LOOKUP, target, &request.reason)
            .await?;
        let digest = self
            .audited_digest(ctx, LOOKUP, &reason, &request.address)
            .await?;
        let window_from = now_millis().saturating_sub(self.inner.mail_events.window_millis());
        let (suppression, soft_bounces) = self
            .store()
            .mail_suppression_lookup(&digest, window_from)
            .await?;
        let address_ref = format!("hmac-sha256:{digest}");
        let detail = json!({
            "addressRef": address_ref,
            "suppressionId": suppression.as_ref().map(|found| found.id.as_str()),
            "softBounces": soft_bounces,
        });
        self.write_web_audit(
            ctx,
            LOOKUP,
            target,
            &reason,
            OperatorAuditOutcome::Succeeded,
            detail,
        )
        .await?;
        Ok(MailSuppressionLookup {
            address_ref,
            suppression,
            soft_bounces,
        })
    }

    /// Puts the request's address on the list by hand (`manual`), or answers its
    /// suppression if it is on the list already. Its count of bounces for a while ends.
    ///
    /// # Errors
    ///
    /// As [`App::operator_lookup_mail_suppression`].
    pub async fn operator_suppress_mail_address(
        &self,
        ctx: &OperatorContext<'_>,
        request: &MailSuppressionAddressRequest,
    ) -> Result<MailSuppression, AppError> {
        let target = AuditTarget::default();
        let reason = self
            .checked_reason(ctx, SUPPRESS, target, &request.reason)
            .await?;
        let digest = self
            .audited_digest(ctx, SUPPRESS, &reason, &request.address)
            .await?;
        let now = now_millis();
        let suppressed = self
            .store()
            .suppress_mail_by_hand(&digest, now, |suppression, added| {
                let detail = json!({
                    "addressRef": suppression.address_ref,
                    "suppressionId": suppression.id,
                    "added": added,
                });
                let succeeded = OperatorAuditOutcome::Succeeded;
                web_audit_entry(ctx, SUPPRESS, target, &reason, succeeded, detail, now)
            })
            .await;
        match suppressed {
            Ok((suppression, _)) => Ok(suppression),
            Err(error) => {
                let error = AppError::from(error);
                self.write_web_audit(ctx, SUPPRESS, target, &reason, audit_outcome(&error), {
                    json!({ "status": error.status() })
                })
                .await?;
                Err(error)
            }
        }
    }

    /// Lifts the suppression `suppression_id`: its address is mailed again, until an
    /// event puts it back. Answers what was lifted.
    ///
    /// # Errors
    ///
    /// Returns 400 for an empty or invalid reason, 404 if no such suppression is on the
    /// list, or the store's error.
    pub async fn operator_lift_mail_suppression(
        &self,
        ctx: &OperatorContext<'_>,
        suppression_id: &str,
        request: &OperatorReasonRequest,
    ) -> Result<MailSuppression, AppError> {
        let target = AuditTarget::default();
        let reason = self
            .checked_reason(ctx, LIFT, target, &request.reason)
            .await?;
        let now = now_millis();
        let is_id = fvoci_model::is_id(suppression_id);
        let lifted = if is_id {
            self.store()
                .lift_mail_suppression(suppression_id, |suppression| {
                    let detail = json!({
                        "addressRef": suppression.address_ref,
                        "suppressionId": suppression.id,
                        "suppressionReason": suppression.reason.as_str(),
                    });
                    let succeeded = OperatorAuditOutcome::Succeeded;
                    web_audit_entry(ctx, LIFT, target, &reason, succeeded, detail, now)
                })
                .await
                .map_err(AppError::from)
        } else {
            Ok(None)
        };
        let error = match lifted {
            Ok(Some(suppression)) => return Ok(suppression),
            Ok(None) => AppError::not_found("mail suppression"),
            Err(error) => error,
        };
        // What is no identifier may be anything typed into the path, an address too: the
        // record says only that the lift failed.
        let detail = if is_id {
            json!({ "status": error.status(), "suppressionId": suppression_id })
        } else {
            json!({ "status": error.status() })
        };
        self.write_web_audit(ctx, LIFT, target, &reason, audit_outcome(&error), detail)
            .await?;
        Err(error)
    }

    /// The digest of `address` for `action`; a refusal is recorded with `reason`.
    async fn audited_digest(
        &self,
        ctx: &OperatorContext<'_>,
        action: &str,
        reason: &str,
        address: &str,
    ) -> Result<String, AppError> {
        let address = address.trim();
        let digest = match self.inner.mail_events.digests() {
            None => Err(AppError::conflict(
                "the server has no secret_key to keep the suppression list with",
            )
            .with_reason(Reason::SecretKeyRequired)),
            Some(_) if !fvoci_model::is_email_valid(address) => {
                Err(AppError::bad_request("address must be an email address").with_field("address"))
            }
            Some(digests) => Ok(digests.of(address)),
        };
        if let Err(error) = &digest {
            let detail = json!({ "status": error.status() });
            self.write_web_audit(
                ctx,
                action,
                AuditTarget::default(),
                reason,
                audit_outcome(error),
                detail,
            )
            .await?;
        }
        digest
    }
}
