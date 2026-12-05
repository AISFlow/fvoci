//! The yearly notice of how an account's personal data was collected, used and given
//! (PIPA Article 20-2), and the links the law's notices point to.
//!
//! A sweep reads the accounts by identifier, a window at a time, and claims those owed
//! the notice of the calendar year (UTC) in the transaction that records it
//! (`Store::claim_privacy_notices`): never more than the invitation queue has room for
//! beyond half of its places, so that invitations and due reminders always have theirs.
//! Each claimed notice is mailed in the background, and asked again whether it stands
//! (the account still owed it) before it is written. An account is owed the notice once
//! it is a year old ([`NOTICE_AGE`]): a year of use is what the notice reports on.
//!
//! What became of each notice is written to its claim: delivered when the mail server
//! took it, refused when it refused it for good, and the year's notice is not sent again
//! to either. Any other end (given up, withdrawn, lost with a stopped server) leaves the
//! claim to wait, and its account is owed the notice again a day after the claim
//! (`fvoci_store::CLAIM_ANSWERED_WITHIN`). The notice says what was given to third
//! parties as the operator tells it (`privacy_notice_provision`): without that, no
//! notice is sent.
//!
//! With `annual_privacy_notice` on, the server sweeps every five minutes while a sweep
//! stops short (the queue had no room left), and rests a day after a sweep that read
//! every account; the operator's command on the administration socket runs one sweep
//! now, from where the operator's last one stopped.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fvoci_model::PersonalDataPackage;
use fvoci_store::{NOTICE_WINDOW_MOST, NoticeClaim, NoticeOutcome, NoticeRecipient};
use serde::Serialize;

use super::App;
use super::language::Language;
use super::mail::{AnnualNotice, Content, Delivered, Letter, PrivacyContact, Provision, Queued};
use crate::auth::now_millis;
use crate::config::NoticeProvision;
use crate::error::AppError;
use crate::scheduler::RecurringTask;

/// How often the server looks for accounts owed the notice, while it is on: a sweep
/// that stopped for room goes on this soon after, as the queue empties.
const NOTICE_INTERVAL: Duration = Duration::from_mins(5);

/// How long the server rests after a sweep that read every account: an account turns a
/// year old by the day.
const NOTICE_REST_MILLIS: i64 = 24 * 60 * 60 * 1000;

/// How old an account is when it is first owed the notice: a year of use.
const NOTICE_AGE: i64 = 365 * 24 * 60 * 60 * 1000;

/// The most windows of [`NOTICE_WINDOW_MOST`] accounts one sweep reads: 50,000
/// accounts, past which the next sweep goes on from where it stopped.
const NOTICE_MOST_WINDOWS: usize = 100;

/// How many times the outcome of a notice the mail server answered is written before
/// the server gives up: a claim left without it is owed again a day later, and the
/// person sent the notice twice.
const OUTCOME_WRITES: u32 = 3;

/// How long the server waits before it writes an outcome again, doubled each time.
const OUTCOME_WRITE_PAUSE: Duration = Duration::from_millis(500);

/// The privacy policy and the server, as absolute URLs: where the law's notices send a
/// person to read the policy or to ask the operator; and what the yearly notice says
/// was given to third parties.
#[derive(Debug, Clone)]
pub(crate) struct PrivacyLinks {
    policy: Option<String>,
    server: String,
    provision: Option<Provision>,
}

impl PrivacyLinks {
    /// The links as a mail's notice names them.
    pub(crate) fn contact(&self) -> PrivacyContact<'_> {
        PrivacyContact {
            policy: self.policy.as_deref(),
            server: &self.server,
        }
    }

    /// What the yearly notice says was given to third parties, its record as an
    /// absolute URL; `None` while the operator has not said (`privacy_notice_provision`).
    fn provision(&self) -> Option<&Provision> {
        self.provision.as_ref()
    }
}

/// What one sweep did, as the operator's command answers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeSweep {
    /// The calendar year (UTC) whose notices it claimed.
    pub year: i32,
    /// How many notices it claimed and queued.
    pub queued: u64,
    /// Whether it read every account to the last: not when the mail queue had no room
    /// left, nor past [`NOTICE_MOST_WINDOWS`] windows.
    pub complete: bool,
    /// The account after which the next sweep reads where this one stopped; `None`
    /// from the first (and once it read every account).
    pub next_after: Option<String>,
}

/// What the checks of one notice's delivery read, and the address its message was
/// written to: the message is written once, and an attempt after the account's address
/// changed would take it to the old one.
#[derive(Debug, Default)]
struct NoticeTurn {
    /// Whom the last check found the notice goes to, for the message to be written to.
    read: Option<NoticeRecipient>,
    /// The address the message was written to, once it was.
    written_to: Option<String>,
}

impl NoticeTurn {
    /// Keeps `recipient`, as a check read it, and says whether the notice still stands:
    /// the account is still owed it and, once the message is written, still has the
    /// address it was written to.
    fn stands(&mut self, recipient: Option<NoticeRecipient>) -> bool {
        let stands = recipient.as_ref().is_some_and(|now| {
            self.written_to
                .as_ref()
                .is_none_or(|written_to| *written_to == now.email)
        });
        self.read = recipient;
        stands
    }

    /// The recipient the last check read, for the message to be written to now, whose
    /// address is kept as the one it was written to.
    fn take_to_write(&mut self) -> Option<NoticeRecipient> {
        let recipient = self.read.take();
        if let Some(recipient) = &recipient {
            self.written_to = Some(recipient.email.clone());
        }
        recipient
    }
}

/// Where the server's own sweeps stand: the year they are of, where the next goes on
/// from, and when the last one that read every account ended.
#[derive(Debug, Default)]
struct Progress {
    year: i32,
    after: Option<String>,
    finished_at: Option<i64>,
}

/// Starts the server's own sweeps of the yearly notice; `None` while
/// `annual_privacy_notice` or outgoing mail is off, or `privacy_notice_provision` is
/// not set (which the configuration's check warned of at start).
pub(crate) fn start_upkeep(app: &App) -> Option<RecurringTask> {
    let config = app.config();
    if !config.legal.annual_privacy_notice
        || !config.mail_enabled()
        || app.settings().legal().provision.is_none()
    {
        return None;
    }
    let app = app.clone();
    let progress: Arc<Mutex<Progress>> = Arc::default();
    Some(RecurringTask::spawn_starting_now(
        "privacyNotices",
        NOTICE_INTERVAL,
        move || {
            let app = app.clone();
            let progress = Arc::clone(&progress);
            async move { app.privacy_notice_upkeep(&progress).await }
        },
    ))
}

/// The calendar year, in UTC, of `millis`.
fn year_of(millis: i64) -> Result<i32, AppError> {
    jiff::Timestamp::from_millisecond(millis)
        .map(|time| i32::from(jiff::tz::TimeZone::UTC.to_datetime(time).year()))
        .map_err(|error| AppError::internal(format!("the time {millis} has no year: {error}")))
}

impl App {
    /// The privacy policy (`privacy_url`) and the record of what was given to third
    /// parties (`privacy_notice_provision`) as absolute URLs, a path of the server read
    /// at `server_url`, and the server's own address.
    pub(crate) fn privacy_links(&self) -> PrivacyLinks {
        let server = self.settings().server_url();
        let absolute = |url: &str| {
            if url.starts_with('/') {
                server.at(url)
            } else {
                url.to_owned()
            }
        };
        let legal = self.settings().legal();
        PrivacyLinks {
            policy: legal.privacy.as_ref().map(|url| absolute(url.as_str())),
            server: server.as_str().to_owned(),
            provision: legal.provision.as_ref().map(|provision| match provision {
                NoticeProvision::None => Provision::None,
                NoticeProvision::Record(record) => Provision::Record(absolute(record.as_str())),
            }),
        }
    }

    /// The package with where its person asks for the processing to stop: the privacy
    /// policy, as an absolute URL.
    pub(crate) fn with_privacy_policy(
        &self,
        mut package: PersonalDataPackage,
    ) -> PersonalDataPackage {
        package.collection_notice.suspension_right.privacy_url = self.privacy_links().policy;
        package
    }

    /// Runs one sweep of the yearly notice at `now`, reading the accounts after
    /// `after` (from the first for `None`), whether or not `annual_privacy_notice` is
    /// on: what the operator's command does.
    ///
    /// # Errors
    ///
    /// 404, as for a route that is not there, while outgoing mail is off; 409 while
    /// `privacy_notice_provision` is not set; an error if the server lock is not held or
    /// a query fails, after which the notices claimed before it are still sent.
    pub async fn send_privacy_notices(
        &self,
        now: i64,
        after: Option<String>,
    ) -> Result<NoticeSweep, AppError> {
        if !self.config().mail_enabled() {
            return Err(AppError::not_found("route"));
        }
        if self.settings().legal().provision.is_none() {
            return Err(AppError::conflict(
                "privacy_notice_provision is not set: the yearly notice must say what was \
                 given to third parties, \"none\" or the address of the record of it",
            ));
        }
        self.sweep_privacy_notices(now, after).await
    }

    async fn privacy_notice_upkeep(&self, progress: &Mutex<Progress>) {
        if !self.holds_server_lock() {
            return;
        }
        let now = now_millis();
        let Ok(year) = year_of(now) else {
            return;
        };
        let after = {
            let mut progress = progress.lock().expect("lock poisoned");
            if progress.year != year {
                *progress = Progress {
                    year,
                    ..Progress::default()
                };
            }
            let rested = progress
                .finished_at
                .is_none_or(|finished| now.saturating_sub(finished) >= NOTICE_REST_MILLIS);
            if !rested {
                return;
            }
            progress.after.clone()
        };
        match self.sweep_privacy_notices(now, after).await {
            Ok(swept) => {
                if swept.queued > 0 {
                    tracing::info!(queued = swept.queued, year, "queued yearly privacy notices");
                }
                let mut progress = progress.lock().expect("lock poisoned");
                if swept.year == progress.year {
                    progress.finished_at = swept.complete.then_some(now);
                    progress.after = swept.next_after;
                }
            }
            Err(error) => tracing::error!(%error, "unable to send the yearly privacy notices"),
        }
    }

    /// Claims and queues the notices of the year of `now` for the accounts after
    /// `after`, a window at a time, while the queue has room, for up to
    /// [`NOTICE_MOST_WINDOWS`] windows.
    async fn sweep_privacy_notices(
        &self,
        now: i64,
        mut after: Option<String>,
    ) -> Result<NoticeSweep, AppError> {
        #[expect(clippy::disallowed_methods, reason = "the yearly privacy notice")]
        let app = self.housekeeping();
        app.require_server_lock()?;
        let year = year_of(now)?;
        let window_most = usize::try_from(NOTICE_WINDOW_MOST).unwrap_or(usize::MAX);
        let mut queued = 0_u64;
        let mut complete = false;
        for _ in 0..NOTICE_MOST_WINDOWS {
            // A full queue stops the sweep where it is: the next goes on from there.
            let places = app.inner.mail.queue_privacy_notices(window_most);
            if places.is_empty() {
                break;
            }
            let batch = app
                .store()
                .claim_privacy_notices(NoticeClaim {
                    year,
                    after: after.as_deref(),
                    window: NOTICE_WINDOW_MOST,
                    most: places.len(),
                    made_before: now.saturating_sub(NOTICE_AGE),
                    now,
                })
                .await?;
            // The places the claim found nobody for are given back as they drop.
            for (user_id, place) in batch.claimed.into_iter().zip(places) {
                app.mail_privacy_notice(place, user_id, year, now);
                queued += 1;
            }
            after = batch.next_after;
            if after.is_none() {
                complete = true;
                break;
            }
        }
        Ok(NoticeSweep {
            year,
            queued,
            complete,
            next_after: after,
        })
    }

    /// Mails the notice of `year` claimed for `user_id` at `claimed_at`, in the
    /// background, while the account is still owed it when its turn comes, and, once
    /// the message is written, while the account's address is still the one it was
    /// written to; and writes to the claim what became of it.
    fn mail_privacy_notice(&self, place: Queued, user_id: String, year: i32, claimed_at: i64) {
        let app = self.clone();
        let links = self.privacy_links();
        let settings = self.settings().server_url().at("/?settings=privacy");
        // What `still` read is what `write` writes: it is asked first, by the kind.
        let read: Arc<Mutex<NoticeTurn>> = Arc::default();
        let written = Arc::clone(&read);
        self.spawn_background(async move {
            let outcome = place
                .deliver(
                    &app.inner.mail,
                    || {
                        let recipient = written.lock().expect("lock poisoned").take_to_write();
                        async move {
                            let recipient = recipient.ok_or_else(|| {
                                AppError::internal("a yearly notice written before it was asked")
                            })?;
                            let provision = links.provision().ok_or_else(|| {
                                AppError::internal("a yearly notice with no word of provision")
                            })?;
                            let notice = AnnualNotice {
                                year,
                                sources: &recipient.sources,
                                settings: &settings,
                                contact: links.contact(),
                                provision,
                            };
                            let language = Language::written_in(&recipient.language);
                            Ok::<Letter, AppError>(Letter {
                                content: Content::annual_privacy_notice(&notice, language)?,
                                to: recipient.email,
                            })
                        }
                    },
                    || {
                        let app = app.clone();
                        let user_id = user_id.clone();
                        let read = Arc::clone(&read);
                        async move {
                            let recipient = app
                                .store()
                                .privacy_notice_recipient(&user_id, year, claimed_at)
                                .await?;
                            Ok::<bool, AppError>(
                                read.lock().expect("lock poisoned").stands(recipient),
                            )
                        }
                    },
                )
                .await;
            app.record_notice_outcome(&user_id, year, claimed_at, outcome)
                .await;
        });
    }

    /// Writes to the claim of `user_id`'s notice of `year`, made at `claimed_at`, what
    /// became of its message: delivered or refused, tried up to [`OUTCOME_WRITES`]
    /// times in all while the database fails. Any other end, or a write that
    /// never succeeds, leaves the claim, and the account is owed the notice again a day
    /// after it: the notice goes at least once, and twice only after a database error.
    /// `deliver` logged and counted the message's end already.
    async fn record_notice_outcome(
        &self,
        user_id: &str,
        year: i32,
        claimed_at: i64,
        outcome: Result<Delivered, AppError>,
    ) {
        let written = match outcome {
            Ok(Delivered::Sent) => NoticeOutcome::Delivered,
            Ok(Delivered::Refused) => NoticeOutcome::Refused,
            Ok(Delivered::GivenUp | Delivered::Withdrawn | Delivered::Unwritten) => {
                tracing::debug!(
                    year,
                    "a yearly privacy notice is owed again a day after its claim"
                );
                return;
            }
            Err(error) => {
                tracing::warn!(%error, year, "unable to deliver a yearly privacy notice");
                return;
            }
        };
        let at = now_millis();
        let mut pause = OUTCOME_WRITE_PAUSE;
        for attempt in 1..=OUTCOME_WRITES {
            match self
                .store()
                .record_privacy_notice_outcome(user_id, year, claimed_at, written, at)
                .await
            {
                Ok(true) => return,
                Ok(false) => {
                    tracing::debug!(
                        year,
                        "the claim of a yearly privacy notice was made again or ended meanwhile"
                    );
                    return;
                }
                Err(error) if attempt < OUTCOME_WRITES => {
                    tracing::debug!(
                        %error,
                        year,
                        attempt,
                        "writing what became of a yearly privacy notice again"
                    );
                    tokio::time::sleep(pause).await;
                    pause = pause.saturating_mul(2);
                }
                Err(error) => tracing::warn!(
                    %error,
                    year,
                    "unable to record what became of a yearly privacy notice: it is sent \
                     again a day after its claim"
                ),
            }
        }
    }
}
