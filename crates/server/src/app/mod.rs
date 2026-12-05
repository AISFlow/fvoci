//! The application layer: what the server does, independent of HTTP.
//!
//! [`App`] holds the server's shared state. Its operations are spread over the modules of
//! this directory by area.

mod about;
mod accept_language;
mod access;
mod account_deletion;
mod account_erasure;
mod ai;
mod api_tokens;
mod assembly;
mod audience;
mod auth;
mod background;
mod blocks;
mod board_forms;
mod board_ops;
mod board_parts;
mod board_snapshot;
mod body_markdown;
mod body_versions;
mod calendar_feed;
mod caller;
mod card_filters;
mod card_reverts;
mod card_writes;
mod cards;
mod category;
mod category_containers;
mod changes;
mod comments;
mod container_copies;
mod container_members;
mod containers;
mod containers_and_blocks;
mod course_events;
mod course_schedules;
mod courses;
mod cross_workspace_copy;
mod diaries;
mod doomed;
mod download;
mod due_reminders;
mod email_change;
mod export;
mod export_markdown;
mod favorites;
mod file_leases;
mod file_name;
mod file_versions;
mod files;
mod geo;
mod housekeeping;
mod import;
mod invitations;
mod language;
mod limits;
mod list_page;
mod loose_objects;
mod mail;
mod mail_events;
mod mail_upkeep;
mod notification_triage;
mod notifications;
mod oidc;
mod oidc_account;
mod oidc_carry;
mod oidc_link;
mod oidc_pending;
mod oidc_purpose;
mod oidc_settings;
mod onboarding;
mod operator_compliance;
mod operator_mail;
mod org_admin;
mod organizations;
mod overview;
mod pages;
mod password_reset;
mod presence;
mod privacy_notice;
mod reach;
mod reached;
mod reactions;
mod readiness;
mod reconcile;
mod references;
mod request_wall;
mod search;
mod server_lock;
mod slots;
mod snapshots;
pub(crate) mod stamped;

pub use about::ServerMetadata;
pub use accept_language::Device;
pub use board_ops::{
    BoardStart, DELETE_CARDS_DENIED, DUPLICATE_CARD_DENIED, MOVE_CARDS_DENIED, PATCH_CARDS_DENIED,
    RESTORE_CARDS_DENIED,
};
pub use board_parts::{
    ATTACH_DENIED, ATTACHMENTS_DENIED, CREATE_VIEW_DENIED, DUPLICATE_VIEW_DENIED, MOVE_VIEW_DENIED,
    VIEWS_DENIED,
};
pub use card_reverts::REVERT_CARDS_DENIED;
pub use card_writes::{CREATE_CARD_DENIED, NewCardRequest, PATCH_CARD_DENIED};
pub(crate) use changes::Changes;
pub use comments::is_comment_on;
pub(crate) use download::download;
pub use mail::UnsentMail;
pub(crate) use mail_events::RelayEvent;
pub(crate) use mail_upkeep::start as start_mail_upkeep;
pub(crate) use notifications::start_upkeep as start_notification_upkeep;
pub use notifications::tend as tend_notifications;
pub(crate) use presence::PresenceAccess;
pub(crate) use server_lock::{HeldLock, take_server_lock};
pub use slots::Slot;
pub use stamped::{MAX_AGE as CACHED_READS_MAX_AGE, Reuse};
pub use startup::{check_database, migrate_database};
pub(crate) use startup::{open_store, prepare_store};
pub(crate) use template_stock::start_restock as start_template_restock;
mod form_submissions;
mod public_links;
mod shared_reads;
mod signups;
mod sso;
mod startup;
mod store_metrics;
mod subscriptions;
mod teams;
mod template_stock;
mod templates;
mod time_entries;
mod today;
mod trash;
mod tree;
mod trip_exports;
mod trip_xlsx;
mod trips;
mod unit_progress;
mod unit_reviews;
mod uploads;
mod users;
mod webhooks;
mod workspace_entry;
mod workspace_graph;
mod workspace_members;
mod workspaces;

pub use access::{ContainerAccess, DeletedContainerAccess, as_managed};
pub use ai::{Assisting, Suggesting, ai_key_context};
pub use audience::{Audience, Former, UnsaidByLink};
pub use blocks::ChangeNotification;
pub use board_forms::OpenBoardForm;
pub(crate) use body_markdown::comment_text_of_markdown;
pub use body_markdown::{BodyInMarkdown, MarkdownReader, body_of_markdown};
pub use caller::{Caller, CallerAuth};
pub use card_filters::{CardsFilter, CardsOrder, CardsUnder};
pub use cards::CardPreviews;
pub use category_containers::DEFAULT_CATEGORY_CONTAINERS;
pub use course_events::MEETING_REMINDER_WINDOW_MILLIS;
pub use course_schedules::CourseEnrollment;
pub use courses::{
    CREATE_UNIT_DENIED, DELETE_UNIT_DENIED, MOVE_UNIT_DENIED, PATCH_UNIT_DENIED,
    UNDELETE_UNIT_DENIED, UNIT_TRASH_DENIED,
};
pub use diaries::{
    CREATE_ENTRY_DENIED, DELETE_ENTRY_DENIED, ENTRY_TRASH_DENIED, EntryAnswer, PATCH_ENTRY_DENIED,
    UNDELETE_ENTRY_DENIED,
};
pub use export::ExportedArchive;
pub(crate) use export::utc_day;
pub(crate) use file_name::check_file_name;
pub(crate) use files::FILE;
pub use form_submissions::{FORM_SUBMISSION_WINDOW, FormSubmissions, MAX_FORM_SUBMISSIONS};
pub use geo::geo_key_context;
pub use housekeeping::TrashPurged;
pub use import::{
    BundleLimits, IMPORT_PROPERTIES_DENIED, IMPORT_SPREADSHEET_DENIED, ImportCounts, ImportFormat,
    ImportSummary, ImportWarning, ImportWarningCode, Imported, MAX_REPORTED_WARNINGS,
    ParseImportFormatError, SpreadsheetUpload, require_spreadsheet_board,
};
pub use invitations::{Accepting, Admission, Inviting};
pub use limits::OrgLimits;
pub use list_page::{DEFAULT_PER_PAGE, ListPage, MAX_PER_PAGE};
pub use loose_objects::{RemovedObjects, WRITING_GRACE_MILLIS};
pub use oidc::{
    BackTo, CALLBACK_PATH, Callback, FinishedLogin, LOGIN_FLOW_LIFETIME_MILLIS, LoginFailure,
    Returned, StartedLogin,
};
pub use oidc_carry::HELD_SIGN_IN_LIFETIME_MILLIS;
pub use oidc_settings::secret_context;
pub use operator_compliance::{
    OPERATOR_STEP_UP_WINDOW_MILLIS, OperatorAuditFilter, OperatorContext, OperatorRegisterQuery,
};
pub use overview::OverviewReader;
pub use pages::{
    CREATE_PAGE_DENIED, DELETE_PAGE_DENIED, DUPLICATE_PAGE_DENIED, MOVE_PAGE_DENIED,
    PAGE_TRASH_DENIED, PATCH_PAGE_DENIED, UNDELETE_PAGE_DENIED,
};
pub use reached::{BlockAction, Reached};
pub(crate) use reached::{refusal, require_granted};
pub use readiness::{Readiness, ReadinessCheck};
pub use reconcile::{Found, Reconciliation, UNRECORDED_MIN_AGE_MILLIS, Unrecorded};
pub use references::MAX_REFERENCE_IDS;
pub use shared_reads::{MAX_SHARED_READ_FAILURES, SHARED_READ_WINDOW, SharedReads};
pub use signups::{ConfirmedSignup, Registrant, SignupMarker};
pub use sso::{Asker, SessionKept, SessionMade};
pub use teams::members_as_told;
pub use time_entries::TimeEntryQuery;
pub use trip_xlsx::MAX_XLSX_UPLOAD_BYTES;
pub use unit_progress::{PROGRESS_DENIED, require_progress_recorder};
pub(crate) use uploads::PART_IDLE_TIMEOUT;
pub use uploads::{
    CLOSED_UPLOAD_GRACE_MILLIS, CleanedUp, FileToUpload, MAX_OPEN_UPLOADS, MAX_UPLOAD_NAME_CHARS,
    PARTS_IN_MEMORY, PartDigest, UPLOAD_LIFETIME_MILLIS,
};
pub use users::sanitize;
pub use workspace_graph::GraphAsked;
pub use workspaces::Entered;

use std::sync::Arc;

use fvoci_model::OrgKind;
use fvoci_store::Store;
use tokio_util::task::TaskTracker;

use self::reach::Reach;
use crate::auth::Authenticator;
use crate::auth::hash_queue::HashQueue;
use crate::auth::limiter::LoginLimiter;
use crate::auth::oidc::fetch::Fetcher;
use crate::collab::Collab;
use crate::config::{Configuration, Settings};
use crate::metrics::Metrics;
use crate::realtime::Hub;
use crate::search::Search;
use crate::storage::FileBackend;
use crate::webhook::Webhook;

/// The shared state of the server. Cloning is cheap; every clone is the same server.
///
/// A handle reaches the rows of one organization, the one its store names
/// ([`Tenant`](fvoci_store::Tenant)). [`App::scoped`] gives a handle to the same
/// server that reaches other rows; work that goes on after a request takes its handle
/// along, and with it the organization.
#[derive(Debug, Clone)]
pub struct App {
    inner: Arc<Inner>,
    store: Store,
    ws: Hub,
    /// What of its organization this handle reaches, as the request it serves entered.
    reach: Reach,
    /// The immutable kind of this handle's organization, populated on entry or read at
    /// most once per handle (`App::tell_webhooks`). Reset whenever [`App::scoped`]
    /// changes the tenant.
    org_kind: Arc<tokio::sync::OnceCell<OrgKind>>,
}

#[derive(Debug)]
struct Inner {
    settings: Settings,
    auth: Authenticator,
    login_limiter: LoginLimiter,
    reset_limiter: LoginLimiter,
    mail: mail::Mailer,
    mail_events: mail_events::MailEvents,
    password_work: HashQueue,
    files: FileBackend,
    webhook: Webhook,
    webhook_queue: webhooks::WebhookQueue,
    /// The client of the organizations' providers.
    oidc: Fetcher,
    /// The Prometheus metrics, kept if `metrics_address` is set.
    metrics: Metrics,
    /// Work that continues after a response was sent: websocket broadcasts and webhooks.
    background: TaskTracker,
    /// Held while a user's default category is looked for and created, so that two
    /// requests of a new user do not each create one.
    default_category: tokio::sync::Mutex<()>,
    /// Held while the limits on open uploads are checked and a session is stored, so
    /// that sessions opened at the same moment do not pass the limits together.
    opening_upload: tokio::sync::Mutex<()>,
    /// Held while the list of whom to tell is worked off (`notifications::tend`): one
    /// run at a time.
    telling: tokio::sync::Mutex<()>,
    /// The turns of telling the reactions to a block (`reactions::TellingTurns`): what
    /// is read last of a block is told last.
    telling_reactions: reactions::TellingTurns,
    /// The uploads' turns (`uploads::UploadTurns`).
    upload_turns: uploads::UploadTurns,
    /// Active `(upload_id, part_number)` receivers and per-user concurrency caps.
    receiving_parts: uploads::ReceivingParts,
    /// The memory the parts of uploads to the object store may take while they are
    /// received, in KiB (`uploads::PARTS_IN_MEMORY`).
    part_memory: Arc<tokio::sync::Semaphore>,
    /// Bounded concurrency slots for heavy file-version text extraction and diffing.
    file_version_diffs: Arc<tokio::sync::Semaphore>,
    /// The last answer of the readiness checks.
    readiness: readiness::Kept,
    /// Whether the built-in templates are owed.
    template_stock: template_stock::TemplateStock,
    /// The exports that run.
    exports: slots::Slots,
    /// The imports that run.
    imports: slots::Slots,
    /// The documents of the bodies being edited together.
    collab: Collab,
    /// Whether this process holds the lock of the server (`server_lock`).
    server_lock: server_lock::Holder,
    /// The limit on reads of shared boards whose token opens nothing.
    shared_reads: SharedReads,
    /// The limit on what the intake forms take from one address.
    form_submissions: FormSubmissions,
    /// Revision-exact cache for workspace entry, API token reach, and container access.
    request_wall: request_wall::RequestWall,
    /// Who has which file open in the editor (`file_leases`).
    file_leases: file_leases::FileLeases,
    /// The search of bodies, on the search server if one is configured.
    search: Search,
    /// The AI assistant's client of the provider, and its limits.
    assistant: crate::ai::Assistant,
    /// The server-side Google Maps Platform proxy and operator-key hourly limits.
    geo: crate::geo::GeoProxy,
    /// Optional fixed Unix timestamp in milliseconds for deterministic schedule timezone tests.
    #[cfg(feature = "test-util")]
    schedule_now_millis: std::sync::Mutex<Option<i64>>,
}

impl App {
    /// The Prometheus metrics; they do nothing unless `metrics_address` is set.
    pub fn metrics(&self) -> &Metrics {
        &self.inner.metrics
    }

    /// The documents of the bodies being edited together.
    pub fn collab(&self) -> &Collab {
        &self.inner.collab
    }

    /// The server configuration.
    pub fn config(&self) -> &Configuration {
        self.inner.settings.config()
    }

    /// What the check of the server configuration read from it.
    pub fn settings(&self) -> &Settings {
        &self.inner.settings
    }

    /// Current Unix timestamp in milliseconds used by course schedule and review "today"
    /// lookups, backed by the store's monotonic clock unless overridden in tests.
    pub(crate) fn schedule_now_millis(&self) -> i64 {
        #[cfg(feature = "test-util")]
        if let Some(fixed) = *self
            .inner
            .schedule_now_millis
            .lock()
            .expect("schedule clock lock poisoned")
        {
            return fixed;
        }
        self.store.clock().now_millis()
    }

    /// Overrides the clock used by course schedule "today" calculations in tests.
    /// Pass `None` to restore the real system clock.
    ///
    /// # Panics
    ///
    /// Panics if the internal test clock mutex is poisoned.
    #[cfg(feature = "test-util")]
    pub fn set_schedule_now_millis(&self, now: Option<i64>) {
        *self
            .inner
            .schedule_now_millis
            .lock()
            .expect("schedule clock lock poisoned") = now;
    }

    /// The database, as this handle reaches it.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The client of the organizations' providers.
    pub(crate) fn oidc_fetcher(&self) -> &Fetcher {
        &self.inner.oidc
    }

    /// The session and read-token checks.
    pub fn authenticator(&self) -> &Authenticator {
        &self.inner.auth
    }

    /// The search of bodies.
    pub fn search(&self) -> &Search {
        &self.inner.search
    }

    /// The limit on reads of shared boards whose token opens nothing.
    pub(crate) fn shared_reads(&self) -> &SharedReads {
        &self.inner.shared_reads
    }

    /// The limit on what the intake forms take from one address.
    pub(crate) fn form_submissions(&self) -> &FormSubmissions {
        &self.inner.form_submissions
    }

    /// Who has which file open in the editor.
    fn file_leases(&self) -> &file_leases::FileLeases {
        &self.inner.file_leases
    }

    /// The limits on login attempts.
    pub(crate) fn login_limiter(&self) -> &LoginLimiter {
        &self.inner.login_limiter
    }

    /// The queue passwords are hashed and checked in.
    pub(crate) fn inner_password_work(&self) -> &HashQueue {
        &self.inner.password_work
    }

    /// The websocket hub.
    pub fn ws(&self) -> &Hub {
        &self.ws
    }

    /// The file storage.
    pub fn files(&self) -> &FileBackend {
        &self.inner.files
    }

    /// Waits for the turn to create a user's default category.
    pub(crate) async fn default_category_turn(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.inner.default_category.lock().await
    }

    /// Waits for the turn to check the limits on open uploads and store a session.
    pub(crate) async fn opening_upload_turn(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.inner.opening_upload.lock().await
    }

    /// The turns of the uploads.
    pub(crate) fn upload_turns(&self) -> &uploads::UploadTurns {
        &self.inner.upload_turns
    }

    /// Active part-upload guards and per-user concurrency semaphores.
    pub(crate) fn receiving_parts(&self) -> &uploads::ReceivingParts {
        &self.inner.receiving_parts
    }

    /// The memory parts of uploads to the object store may take, in KiB.
    pub(crate) fn part_memory(&self) -> &Arc<tokio::sync::Semaphore> {
        &self.inner.part_memory
    }
}
