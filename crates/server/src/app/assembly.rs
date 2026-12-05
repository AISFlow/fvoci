//! How an [`App`] is put together from a checked configuration, its store and its
//! files.

use std::sync::Arc;

use anyhow::Context as _;
use fvoci_store::{Store, Tenant};
use tokio_util::task::TaskTracker;

use super::reach::Reach;
use super::{
    App, Audience, FormSubmissions, Inner, SharedReads, file_leases, file_versions, mail,
    mail_events, reactions, readiness, request_wall, server_lock, slots, store_metrics,
    template_stock, uploads, webhooks,
};
use crate::auth::Authenticator;
use crate::auth::hash_queue::HashQueue;
use crate::auth::limiter::{Limits, LoginLimiter};
use crate::auth::oidc::fetch::{Addresses, Fetcher};
use crate::collab::Collab;
use crate::config::{Configuration, Settings};
use crate::realtime::Hub;
use crate::search::Search;
use crate::storage::FileBackend;
use crate::webhook::Webhook;

impl App {
    /// Assembles the application state of a configuration that was checked.
    ///
    /// # Errors
    ///
    /// Returns an error if webhooks are configured and their HTTP client cannot be set
    /// up, or if `metrics_address` is no address.
    pub fn new(settings: Settings, store: Store, files: FileBackend) -> anyhow::Result<Self> {
        let config = settings.config();
        let metrics = store_metrics::set_up(config, &store)?;
        store.set_comment_versions_kept(config.max_comment_versions);
        store.set_body_versions_kept(config.collab.collab_body_versions);
        store.set_body_versions_max_bytes(config.collab.body_versions_max_bytes);
        store.set_file_versions_kept(config.max_file_versions);
        // The authenticator reads what is no organization's (sessions), and asks the
        // directory whose a shared board is: it is given no organization to reach.
        let unscoped_store = store.scoped(Tenant::Unset);
        let auth = Authenticator::new(unscoped_store.clone(), &settings);
        let request_wall =
            request_wall::RequestWall::new(unscoped_store, auth.cached_reads_max_age().clone());
        let login_limiter =
            LoginLimiter::new(Limits::from_config(config)).with_metrics(metrics.clone());
        let password_work = HashQueue::new(
            usize::try_from(config.password_hash_concurrency).unwrap_or(usize::MAX),
            usize::try_from(config.password_hash_queue).unwrap_or(usize::MAX),
            std::time::Duration::from_secs(config.password_hash_queue_seconds),
        );
        let ws = Hub::new(
            Audience::new(store.clone()),
            auth.clone(),
            settings.websocket_ping(),
            metrics.clone(),
        );
        let files = files.measured(metrics.clone());
        let (webhook, oidc) = Self::outbound_clients(config)?;
        let part_memory = uploads::part_memory_kib(config.upload_part_bytes);
        let slots =
            |capacity: u32| slots::Slots::new(usize::try_from(capacity).unwrap_or(usize::MAX));
        let exports = slots(config.max_concurrent_exports);
        let imports = slots(config.max_concurrent_imports);
        let collab = Collab::with_metrics(&config.collab, &metrics)
            .context("unable to find the executable to start the collab workers from")?;
        let search = Search::from_config(&config.search).context("unable to set up the search")?;
        let assistant = crate::ai::Assistant::new(config.ai.service()?)
            .context("unable to set up the AI assistant")?;
        let geo = crate::geo::GeoProxy::new(config.geo.service()?)
            .context("unable to set up the Google Maps geo proxy")?;
        // From before the first request: what changes is noted for the search server.
        if search.configured() {
            store.keep_search_outbox();
        }
        let mail_events = mail_events::MailEvents::new(config)?;
        let mail = mail::Mailer::new(
            &config.smtp,
            &config.mail,
            settings.server_url().as_str(),
            metrics.clone(),
        )?
        .suppressing(mail_events.digests(), &store);
        Ok(Self {
            store,
            ws,
            reach: Reach::everything(),
            org_kind: Arc::new(tokio::sync::OnceCell::new()),
            inner: Arc::new(Inner {
                reset_limiter: LoginLimiter::new(Limits::from_config(config)),
                mail,
                mail_events,
                settings,
                auth,
                login_limiter,
                password_work,
                files,
                webhook,
                webhook_queue: webhooks::WebhookQueue::default(),
                oidc,
                metrics,
                background: TaskTracker::new(),
                default_category: tokio::sync::Mutex::new(()),
                opening_upload: tokio::sync::Mutex::new(()),
                telling: tokio::sync::Mutex::new(()),
                telling_reactions: reactions::TellingTurns::default(),
                upload_turns: uploads::UploadTurns::default(),
                receiving_parts: uploads::ReceivingParts::default(),
                part_memory: Arc::new(tokio::sync::Semaphore::new(part_memory)),
                file_version_diffs: Arc::new(tokio::sync::Semaphore::new(
                    file_versions::MAX_CONCURRENT_FILE_VERSION_DIFFS,
                )),
                readiness: readiness::Kept::default(),
                template_stock: template_stock::TemplateStock::default(),
                exports,
                imports,
                collab,
                server_lock: server_lock::Holder::default(),
                shared_reads: SharedReads::default(),
                form_submissions: FormSubmissions::default(),
                request_wall,
                file_leases: file_leases::FileLeases::default(),
                search,
                assistant,
                geo,
                #[cfg(feature = "test-util")]
                schedule_now_millis: std::sync::Mutex::default(),
            }),
        })
    }

    fn outbound_clients(config: &Configuration) -> anyhow::Result<(Webhook, Fetcher)> {
        let webhook = Webhook::with_addresses(
            config.block_change_webhooks.clone(),
            if config.webhook_allow_private_addresses {
                Addresses::Any
            } else {
                Addresses::PublicOnly
            },
        )
        .context("unable to set up the webhook client")?;
        let oidc = Fetcher::new(
            if config.oidc_allow_private_addresses {
                Addresses::Any
            } else {
                Addresses::PublicOnly
            },
            &config.oidc_trusted_roots()?,
        )
        .context("unable to set up the client of the providers")?;
        Ok((webhook, oidc))
    }
}
