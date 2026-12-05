//! What the server runs besides its answers: the work that goes on after a response,
//! the places of the archives being made or read, and the numbers read for a scrape.

use tracing::Instrument as _;

use super::slots::Busy;
use super::{App, Slot, UnsentMail};
use crate::error::{AppError, Reason};
use crate::metrics::{OpenUploads, Pool};

impl App {
    /// Runs `work` in the background, after the caller has returned. Used for
    /// notifications that must not delay or fail a request. The work goes on in the
    /// caller's span: what a request leaves behind (its mail, its notifications) logs
    /// with its `request_id`, after the line of its answer.
    pub fn spawn_background(&self, work: impl Future<Output = ()> + Send + 'static) {
        self.inner.background.spawn(work.in_current_span());
    }

    /// Runs `work` as a task of its own and returns its handle. Used to let a request
    /// handler finish what it started when its client goes away; shutdown waits for these
    /// tasks as it does for background work. The task goes on in the caller's span: what
    /// a request's handler logs there, and an organization it names on the span, are of
    /// its request (`request_log::log_request`), as every API handler runs in such a task.
    pub(crate) fn spawn_tracked<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> tokio::task::JoinHandle<T> {
        self.inner.background.spawn(work.in_current_span())
    }

    /// The mail queued and not yet delivered or given up: for the shutdown to say what
    /// it leaves unsent.
    pub fn unsent_mail(&self) -> UnsentMail {
        self.inner.mail.unsent()
    }

    /// Logs how much mail still holds a place in its queue, if any: once the shutdown
    /// stops waiting for it, it is not sent.
    pub(crate) fn warn_of_unsent_mail(&self) {
        let unsent = self.unsent_mail();
        if !unsent.is_empty() {
            tracing::warn!(
                recovery = unsent.recovery,
                invitations = unsent.invitations,
                "mail still queued at shutdown: it is kept in memory and will not be sent"
            );
        }
    }

    /// Waits until all background work has finished, or `timeout` has passed. Returns
    /// `false` on timeout.
    pub async fn finish_background(&self, timeout: std::time::Duration) -> bool {
        self.inner.background.close();
        let finished = tokio::time::timeout(timeout, self.inner.background.wait())
            .await
            .is_ok();
        self.inner.background.reopen();
        finished
    }

    /// Takes the place of an export of the user's, given back when the [`Slot`] is
    /// dropped.
    ///
    /// # Errors
    ///
    /// Returns a 429 if the user has an export running (reason `export_running`) or the
    /// server runs as many as `max_concurrent_exports` (reason `server_exports_busy`).
    pub fn start_export(&self, user_id: &str) -> Result<Slot, AppError> {
        self.inner.exports.take(user_id).map_err(|busy| match busy {
            Busy::User => AppError::limited(
                "an export of yours is running; try again when it is done",
                Reason::ExportRunning,
            ),
            Busy::Server => AppError::limited(
                "the server runs as many exports as it may; try again later",
                Reason::ServerExportsBusy,
            ),
        })
    }

    /// How many exports and how many imports hold their place, as their limits count
    /// them: for the metrics.
    fn archives_running(&self) -> (usize, usize) {
        (self.inner.exports.held(), self.inner.imports.held())
    }

    /// Reads into the metrics what is measured by asking, for a scrape: the archives
    /// that hold their place, the connection pool, the open uploads and the live
    /// sessions. The last two stay as they were if the database cannot be read in time,
    /// which is counted, or another scrape is reading them.
    pub(crate) async fn read_storage_metrics(&self) {
        let metrics = self.metrics();
        if !metrics.is_kept() {
            return;
        }
        let (exports, imports) = self.archives_running();
        metrics.set_archives_running(exports, imports);
        // The queues' places are semaphores: what they say is what is queued, to the
        // message, and no count of ours can drift from it.
        let unsent = self.unsent_mail();
        metrics.set_mail_queue(unsent.recovery, unsent.invitations);
        let pool = self.store().pool_status();
        metrics.set_pool(Pool {
            connections: pool.connections,
            idle: pool.idle,
            max_connections: pool.max_connections,
        });
        let now = crate::auth::now_millis();
        let store = self.store().clone();
        let open_uploads = async move {
            let open = store.open_uploads(now).await?;
            Ok::<_, fvoci_store::StoreError>(OpenUploads {
                sessions: open.sessions,
                bytes: open.bytes,
            })
        };
        let idle_since = now.saturating_sub(self.config().session_idle_millis());
        let store = self.store().clone();
        let live_sessions = async move { store.count_live_sessions(now, idle_since).await };
        tokio::join!(
            metrics.read_open_uploads(open_uploads),
            metrics.read_live_sessions(live_sessions),
        );
    }

    /// Takes the place of an import of the user's, as [`Self::start_export`] does.
    ///
    /// # Errors
    ///
    /// Returns a 429 if the user has an import running (reason `import_running`) or the
    /// server runs as many as `max_concurrent_imports` (reason `server_imports_busy`).
    pub fn start_import(&self, user_id: &str) -> Result<Slot, AppError> {
        self.inner.imports.take(user_id).map_err(|busy| match busy {
            Busy::User => AppError::limited(
                "an import of yours is running; try again when it is done",
                Reason::ImportRunning,
            ),
            Busy::Server => AppError::limited(
                "the server runs as many imports as it may; try again later",
                Reason::ServerImportsBusy,
            ),
        })
    }
}
