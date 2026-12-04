//! The AI assistant of an organization: its settings as its administrators read and
//! change them, the try of a key, and what a member asks of it about a card, a page,
//! or a course unit.
//!
//! What a member asks about is found as reading it finds it, behind the wall the
//! handle was entered by: a request enters through the wall of the shared containers
//! (`InShared`), so a diary, and an entry of one, is not there, and nothing of it is
//! sent. The organization's key is sealed for the organization with the server's key,
//! like a provider's client secret, and opens only for it; a request uses it before the
//! operator's. Nothing reaches the provider before the checks of the request, of the
//! block, of the settings and of the limits have passed, in that order.

use std::time::Duration;

use fvoci_model::{
    AI_MAX_ATTACHMENTS_BYTES, AiAction, AiAssistRequest, AiAssistResult, AiKeySource, AiStatus,
    AiTestOutcome, AiUsage, Block, BlockType, OrgAiSettingsChange, OrgAiSettingsView,
    OrgAiTestRequest, OrgAiTestResult, OrgKind, RefusalReason, Refusals, ai_key_hint,
};
use fvoci_store::{ApiKeyChange, OrgAiChange, OrgAiSettings};

use super::App;
use crate::ai::{
    Answering, Ask, Attachment, CUT_SHORT, Failure, Finished, Piece, check_context_length,
};
use crate::config::ai::ApiKey;
use crate::error::{AppError, OrMissing as _, Reason};
use crate::permissions::ContainerPermission;

/// What is said to who may not read a block the assistant is asked about.
const READ_DENIED: &str = "access denied to the block";

/// The context an organization's API key is sealed under: bound to the organization,
/// so that a key sealed for one does not open as another's.
#[must_use]
pub fn ai_key_context(org_id: &str) -> Vec<u8> {
    let mut context = b"org ai api key".to_vec();
    let length = u64::try_from(org_id.len()).unwrap_or(u64::MAX);
    context.extend_from_slice(&length.to_be_bytes());
    context.extend_from_slice(org_id.as_bytes());
    context
}

/// Whose key a request of the organization uses.
enum Effective {
    /// The organization's own, opened.
    Org(ApiKey),
    /// The operator's.
    Operator(ApiKey),
    /// Nobody's.
    None,
    /// The organization's, which does not open: it is not replaced by the operator's.
    Unreadable,
}

impl Effective {
    fn source(&self) -> AiKeySource {
        match self {
            Self::Org(_) | Self::Unreadable => AiKeySource::Org,
            Self::Operator(_) => AiKeySource::Operator,
            Self::None => AiKeySource::None,
        }
    }
}

fn ai_disabled() -> AppError {
    AppError::forbidden("the organization has the AI assistant turned off")
        .with_reason(Reason::AiDisabled)
}

fn ai_not_configured() -> AppError {
    AppError::service_unavailable("no API key is set for the AI assistant")
        .with_reason(Reason::AiNotConfigured)
}

fn ai_key_unreadable() -> AppError {
    AppError::service_unavailable(
        "the organization's API key does not open with the server's key; store it again",
    )
    .with_reason(Reason::AiKeyUnreadable)
}

/// The error of a request the provider gave no whole answer to: logged by its name.
fn ai_failure(failure: &Failure) -> AppError {
    tracing::warn!(failure = failure.kind(), "the AI provider gave no answer");
    match failure {
        Failure::Refused => {
            AppError::conflict("the model declined to answer").with_reason(Reason::AiRefused)
        }
        _ => AppError::service_unavailable("the AI assistant did not answer; try again later")
            .with_reason(Reason::AiUnavailable),
    }
}

impl App {
    /// The identifier of the handle's organization.
    fn handle_org_id(&self) -> Result<String, AppError> {
        self.store()
            .tenant()
            .org_id()
            .ok_or_else(|| AppError::internal("the handle names no organization"))
    }

    /// Whose key the organization `org_id`, with its stored settings, uses.
    fn effective_key(&self, org_id: &str, stored: &OrgAiSettings) -> Effective {
        if let Some(sealed) = &stored.sealed_api_key {
            let opened = self
                .config()
                .secret_key
                .as_ref()
                .and_then(|key| key.open(sealed, &ai_key_context(org_id)).ok())
                .and_then(|plain| ApiKey::new(&plain));
            return opened.map_or(Effective::Unreadable, Effective::Org);
        }
        self.inner
            .assistant
            .service()
            .operator_key
            .clone()
            .map_or(Effective::None, Effective::Operator)
    }

    /// The model the organization's settings ask for.
    fn model_of(&self, stored: &OrgAiSettings) -> String {
        if stored.model.is_empty() {
            self.inner.assistant.service().default_model.clone()
        } else {
            stored.model.clone()
        }
    }

    fn view_of(&self, org_id: &str, stored: &OrgAiSettings) -> OrgAiSettingsView {
        let service = self.inner.assistant.service();
        OrgAiSettingsView {
            enabled: stored.enabled,
            provider: stored.provider.clone(),
            model: stored.model.clone(),
            default_model: service.default_model.clone(),
            has_org_api_key: stored.sealed_api_key.is_some(),
            key_hint: stored.key_hint.clone(),
            operator_key_available: service.operator_key.is_some(),
            effective_source: self.effective_key(org_id, stored).source(),
            updated_at: stored.updated_at,
        }
    }

    /// The settings of the AI assistant of the organization `org_id`, which the handle
    /// reaches, for its administrators.
    ///
    /// # Errors
    ///
    /// Returns the store's error.
    pub async fn org_ai_settings(&self, org_id: &str) -> Result<OrgAiSettingsView, AppError> {
        let stored = self.store().org_ai_settings().await?;
        Ok(self.view_of(org_id, &stored))
    }

    /// Stores the settings of the AI assistant of the organization `org_id`, as
    /// `actor_id`, its administrator, sets them: a new key sealed for the organization.
    ///
    /// # Errors
    ///
    /// Returns 400 for members that are refused, 409 (`secret_key_required`) for a key
    /// without the server's key to seal it with, 404 if the actor administers the
    /// organization no more, and the store's error.
    pub async fn put_org_ai_settings(
        &self,
        org_id: &str,
        actor_id: &str,
        change: &OrgAiSettingsChange,
    ) -> Result<OrgAiSettingsView, AppError> {
        change.validate()?;
        let api_key = match (&change.api_key, change.clear_api_key) {
            (Some(plain), _) => {
                let Some(key) = &self.config().secret_key else {
                    return Err(AppError::conflict(
                        "the server has no secret_key to seal the API key with",
                    )
                    .with_reason(Reason::SecretKeyRequired));
                };
                ApiKeyChange::Set {
                    sealed: key.seal(plain, &ai_key_context(org_id)),
                    hint: ai_key_hint(plain),
                }
            }
            (None, true) => ApiKeyChange::Clear,
            (None, false) => ApiKeyChange::Keep,
        };
        let stored = self
            .store()
            .put_org_ai_settings(
                &OrgAiChange {
                    enabled: change.enabled,
                    model: change.model.clone(),
                    api_key,
                },
                actor_id,
            )
            .await
            .or_missing("organization")?;
        Ok(self.view_of(org_id, &stored))
    }

    /// Tries a key with the provider for an administrator of the organization `org_id`:
    /// the one given, or the one a request would use now. It counts as a request of the
    /// administrator and of the organization.
    ///
    /// # Errors
    ///
    /// Returns 400 for members that are refused, 429 (`ai_rate_limited`) past the
    /// limits, 503 (`ai_key_unreadable`) for a stored key that does not open, and the
    /// store's error.
    pub async fn test_org_ai(
        &self,
        org_id: &str,
        user_id: &str,
        request: &OrgAiTestRequest,
    ) -> Result<OrgAiTestResult, AppError> {
        request.validate()?;
        let stored = self.store().org_ai_settings().await?;
        let model = request
            .model
            .clone()
            .filter(|model| !model.is_empty())
            .unwrap_or_else(|| self.model_of(&stored));
        let (source, key) = match &request.api_key {
            Some(plain) => (AiKeySource::Org, ApiKey::new(plain)),
            None => match self.effective_key(org_id, &stored) {
                Effective::Org(key) => (AiKeySource::Org, Some(key)),
                Effective::Operator(key) => (AiKeySource::Operator, Some(key)),
                Effective::None => (AiKeySource::None, None),
                Effective::Unreadable => return Err(ai_key_unreadable()),
            },
        };
        let Some(key) = key else {
            return Ok(OrgAiTestResult {
                outcome: AiTestOutcome::NoKey,
                source,
                model,
            });
        };
        self.take_ai_turn(user_id, org_id)?;
        let outcome = self.inner.assistant.anthropic().check(&key, &model).await;
        Ok(OrgAiTestResult {
            outcome,
            source,
            model,
        })
    }

    /// Counts a request of `user_id` in `org_id` against the hourly limits.
    fn take_ai_turn(&self, user_id: &str, org_id: &str) -> Result<(), AppError> {
        self.inner
            .assistant
            .limits()
            .take(user_id, org_id)
            .map_err(|wait| {
                AppError::quota_reached(
                    "too many requests to the AI assistant in the hour",
                    Reason::AiRateLimited,
                    wait,
                )
            })
    }

    /// The key and the model a request of the handle's organization, of `kind`, uses.
    ///
    /// # Errors
    ///
    /// Returns 403 (`ai_disabled`) for an organization that has the assistant off, a
    /// user's own space among them, 503 (`ai_not_configured`) for one without a key to
    /// use, 503 (`ai_key_unreadable`) for one whose key does not open, and the store's
    /// error.
    async fn ai_key_and_model(&self, kind: OrgKind) -> Result<(ApiKey, String), AppError> {
        if kind == OrgKind::Personal {
            return Err(ai_disabled());
        }
        let stored = self.store().org_ai_settings().await?;
        if !stored.enabled {
            return Err(ai_disabled());
        }
        match self.effective_key(&self.handle_org_id()?, &stored) {
            Effective::Org(key) | Effective::Operator(key) => Ok((key, self.model_of(&stored))),
            Effective::None => Err(ai_not_configured()),
            Effective::Unreadable => Err(ai_key_unreadable()),
        }
    }

    /// Whether a member of the handle's organization, of `kind`, may use the assistant.
    ///
    /// # Errors
    ///
    /// Returns the store's error.
    pub async fn ai_status(&self, kind: OrgKind) -> Result<AiStatus, AppError> {
        let unavailable = [
            Reason::AiDisabled,
            Reason::AiNotConfigured,
            Reason::AiKeyUnreadable,
        ];
        let available = match self.ai_key_and_model(kind).await {
            Ok(_) => true,
            Err(error)
                if error
                    .reason()
                    .is_some_and(|reason| unavailable.contains(&reason)) =>
            {
                false
            }
            Err(error) => return Err(error),
        };
        Ok(AiStatus { available })
    }

    /// The card, page, or course unit `request` names, as `user_id` reads it through this
    /// handle: a block of another container, of another type (a chapter, comment, or
    /// entry), or of a container that is not there for the handle (a diary, behind its
    /// `InShared` wall) is not found.
    async fn ai_block(&self, user_id: &str, request: &AiAssistRequest) -> Result<Block, AppError> {
        const WHAT: &str = "block";
        let on = self.reach(user_id, &request.container_id).await?;
        on.require_through(ContainerPermission::View, READ_DENIED, WHAT)?;
        let block = self.block(&request.block_id).await.or_missing(WHAT)?;
        if !on.holds(&block)
            || !matches!(
                block.block_type,
                BlockType::Card | BlockType::Page | BlockType::Unit
            )
        {
            return Err(AppError::not_found(WHAT));
        }
        Ok(block)
    }

    /// Asks the assistant what `request` asks about a card, page, or course unit `user_id`
    /// reads, in the handle's organization, of `kind`: the answer begins to stream.
    ///
    /// # Errors
    ///
    /// Returns 400 for a request that is refused (including `quiz` on a block that is not
    /// a course unit, or `improve` on a body past the context limit), 404 for a block that
    /// is not there for the user, 403 for one they may not read, the errors of the settings
    /// ([`App::ai_status`] says which make it unavailable), 429 (`ai_rate_limited`)
    /// past the limits, and 503 (`ai_unavailable`) or 409 (`ai_refused`) for a request
    /// the provider did not take.
    pub async fn ai_assist(
        &self,
        user_id: &str,
        kind: OrgKind,
        request: &AiAssistRequest,
    ) -> Result<Assisting, AppError> {
        request.validate()?;
        let block = self.ai_block(user_id, request).await?;
        if request.action == AiAction::Quiz && block.block_type != BlockType::Unit {
            let mut refused = Refusals::new();
            refused.refuse(
                "action",
                RefusalReason::Invalid,
                "quiz is only available for course units",
            );
            return Err(refused.into());
        }
        let (key, model) = self.ai_key_and_model(kind).await?;
        self.collab()
            .write_bodies(self, std::slice::from_ref(&block.id))
            .await?;
        let block = self.block(&block.id).await.or_missing("block")?;
        if block.container_id != request.container_id {
            return Err(AppError::not_found("block"));
        }
        let text = block.body.as_ref().map_or_default(fvoci_model::Body::text);
        check_context_length(request.action, &block.title, &text)?;
        let stored_attachments = if request.include_attachments {
            self.store()
                .block_attachment_texts(
                    &block.container_id,
                    &block.id,
                    self.reach.kinds,
                    AI_MAX_ATTACHMENTS_BYTES + 4,
                )
                .await?
        } else {
            Vec::new()
        };
        let attachments: Vec<Attachment<'_>> = stored_attachments
            .iter()
            .map(|item| Attachment {
                name: &item.original_name,
                text: &item.search_text,
                truncated: item.truncated,
            })
            .collect();
        let prompt = Ask {
            action: request.action,
            title: &block.title,
            text: &text,
            attachments: &attachments,
            request: request.prompt.as_deref(),
            language: request.language.as_deref(),
        }
        .prompt()?;
        self.take_ai_turn(user_id, &self.handle_org_id()?)?;
        let answering = self
            .inner
            .assistant
            .anthropic()
            .ask(&key, &model, &prompt)
            .await
            .map_err(|failure| ai_failure(&failure))?;
        tracing::debug!(
            user_id,
            block_id = %block.id,
            action = ?request.action,
            include_attachments = request.include_attachments,
            attachment_count = attachments.len(),
            "AiAssist"
        );
        Ok(Assisting {
            answering,
            model,
            result: String::new(),
            keep_alive: self.inner.assistant.service().keep_alive,
        })
    }
}

/// A piece of what the assistant suggests, as it comes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suggesting {
    /// Text that follows what came before.
    Text(String),
    /// The provider is still there, while the model thinks or between pieces: a stream
    /// passes it on, so that a proxy in front does not take the quiet for an end.
    Ping,
    /// The suggestion, whole.
    Done(AiAssistResult),
}

/// An answer of the assistant that streams: read with [`Assisting::next`], or whole
/// with [`Assisting::whole`].
#[derive(Debug)]
pub struct Assisting {
    answering: Answering,
    /// The model asked, until the answer names the one that answered.
    model: String,
    result: String,
    keep_alive: Duration,
}

impl Assisting {
    /// How long a stream of the answer may send its reader nothing before it sends a
    /// comment, so that a proxy in front does not end it.
    #[must_use]
    pub fn keep_alive(&self) -> Duration {
        self.keep_alive
    }

    /// The next piece of the suggestion; `None` after [`Suggesting::Done`].
    ///
    /// Cancel-safe: a future of it dropped before its piece is ready loses nothing, as
    /// the stream is read a whole chunk at a time.
    ///
    /// # Errors
    ///
    /// Returns 503 (`ai_unavailable`) for an answer that broke off, and 409
    /// (`ai_refused`) for one the model declined: what came before is not to be used.
    pub async fn next(&mut self) -> Result<Option<Suggesting>, AppError> {
        match self.answering.next().await {
            Ok(Some(Piece::Text(text))) => {
                self.result.push_str(&text);
                Ok(Some(Suggesting::Text(text)))
            }
            Ok(Some(Piece::Ping)) => Ok(Some(Suggesting::Ping)),
            Ok(Some(Piece::Done(finished))) => Ok(Some(Suggesting::Done(self.result_of(finished)))),
            Ok(None) => Ok(None),
            Err(failure) => Err(ai_failure(&failure)),
        }
    }

    /// The suggestion, read whole.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Assisting::next`].
    pub async fn whole(mut self) -> Result<AiAssistResult, AppError> {
        while let Some(piece) = self.next().await? {
            if let Suggesting::Done(result) = piece {
                return Ok(result);
            }
        }
        Err(ai_failure(&Failure::Broken(CUT_SHORT.to_owned())))
    }

    fn result_of(&self, finished: Finished) -> AiAssistResult {
        let usage = match (finished.input_tokens, finished.output_tokens) {
            (None, None) => None,
            (input, output) => Some(AiUsage {
                input_tokens: input.unwrap_or_default(),
                output_tokens: output.unwrap_or_default(),
            }),
        };
        AiAssistResult {
            result: self.result.trim().to_owned(),
            model: finished.model.unwrap_or_else(|| self.model.clone()),
            usage,
            truncated: finished.truncated,
        }
    }
}
