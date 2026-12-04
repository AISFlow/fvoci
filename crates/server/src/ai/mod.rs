//! The AI assistant's way to the provider: the client of the Anthropic API, the stream
//! it answers with, the prompts of the actions, and the hourly limits of the requests.
//! Who may ask what, and about which block, is the application's (`app::ai`).

mod anthropic;
mod events;
mod limits;
mod prompt;

pub(crate) use anthropic::{Answering, Anthropic, CUT_SHORT, Failure, Finished, Piece};
pub(crate) use limits::HourlyLimits;
pub(crate) use prompt::{Ask, Attachment, check_context_length};

use crate::config::ai::AiService;

/// The assistant of the server: its client of the provider, the keys it was configured
/// with, and the limits of the requests.
#[derive(Debug)]
pub(crate) struct Assistant {
    anthropic: Anthropic,
    service: AiService,
    limits: HourlyLimits,
}

impl Assistant {
    /// The assistant the checked keys describe.
    ///
    /// # Errors
    ///
    /// Returns an error if the TLS of the client cannot be set up.
    pub(crate) fn new(service: AiService) -> anyhow::Result<Self> {
        Ok(Self {
            anthropic: Anthropic::new(&service)?,
            limits: HourlyLimits::new(service.per_user_hour, service.per_org_hour),
            service,
        })
    }

    /// The client of the provider.
    pub(crate) fn anthropic(&self) -> &Anthropic {
        &self.anthropic
    }

    /// The keys the assistant was configured with.
    pub(crate) fn service(&self) -> &AiService {
        &self.service
    }

    /// The limits of the requests.
    pub(crate) fn limits(&self) -> &HourlyLimits {
        &self.limits
    }
}
