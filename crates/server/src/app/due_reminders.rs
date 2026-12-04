//! Automated `D-1` (day before) and `D-0` (due day) deadline reminders.
//!
//! Runs as an independent periodic sweep (`start_upkeep`) so due-date reminders arrive
//! promptly in each assignee's IANA time zone without coupling to hourly session cleanup.
//! Deduplication is persisted in `due_reminder_sent(org_id, user_id, block_id, due_date, kind)` so
//! server restarts never re-send a reminder.
//!
//! Privacy boundaries:
//! - Diaries (`ContainerKind::Diary`) and deleted, trashed, template, or revoked containers
//!   produce zero in-app notifications and zero emails.
//! - Personal spaces (`OrgKind::Personal`) may receive in-app notifications (visible only
//!   inside password-authenticated sessions), and NEVER send external reminder emails.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fvoci_model::{
    ContainerKinds, DueReminderKind, DueReminderTarget, OrgKind, TimeZone, add_days,
    classify_due_reminder, day_at,
};
use fvoci_store::DueSoonCardCandidate;

use super::App;
use super::language::Language;
use super::mail::{Content, DueReminderMail, Letter};
use crate::auth::now_millis;
use crate::error::AppError;
use crate::scheduler::RecurringTask;

/// Interval between scheduled due-reminder sweeps (15 minutes).
const DUE_REMINDER_INTERVAL: Duration = Duration::from_mins(15);

/// Maximum candidates inspected per paginated query round.
const DUE_REMINDER_ROUND: i64 = 500;

/// Maximum pagination rounds per sweep invocation: a safety limit of 50,000 candidates
/// (every assigned card due within the four days of the window, less those reminded
/// on their due day), past which the next sweep resumes where this one stopped.
const DUE_REMINDER_MAX_ROUNDS: usize = 100;

/// How long a reminder's record is kept (`due_reminder_sent`): it is asked about only
/// while its due date is a day or two away, and a card that repeats in place adds a
/// pair each cycle.
const DUE_REMINDER_KEPT: Duration = Duration::from_hours(24 * 30);

/// Maximum notifications retained per user (matches `notifications.rs`).
const MOST_NOTIFICATIONS_PER_USER: i64 = 10_000;

/// Reminder sources currently active in the periodic sweep.
///
/// Future Trip lodging free-cancellation sweeps plug in by adding
/// [`DueReminderTarget::TripLodgingCancellation`] here and sharing
/// [`classify_due_reminder`] and `Store::claim_due_reminder`.
const ACTIVE_TARGETS: &[DueReminderTarget] = &[DueReminderTarget::Card];

/// The last candidate a sweep inspected, in the order of
/// `Store::due_soon_card_candidates`: `(due_date, card_id, user_id)`.
type CardCursor = (String, String, String);

/// What one sweep of the cards did.
struct CardSweep {
    /// The notifications it created.
    sent: u64,
    /// Where it stopped at [`DUE_REMINDER_MAX_ROUNDS`] with candidates left after: the
    /// next sweep starts after it. `None` once it saw the last.
    stopped_at: Option<CardCursor>,
}

/// Starts the periodic due-reminder sweep task; returns `None` when
/// `notifications_by_hand` is enabled (tests drive sweeps directly). A sweep that
/// stops at its safety limit leaves where it stopped to the next, so that the
/// candidates after the limit are not starved by those before it.
pub(crate) fn start_upkeep(app: &App) -> Option<RecurringTask> {
    if app.config().notifications_by_hand {
        return None;
    }
    let app = app.clone();
    let resume: Arc<Mutex<Option<CardCursor>>> = Arc::default();
    Some(RecurringTask::spawn_starting_now(
        "dueReminders",
        DUE_REMINDER_INTERVAL,
        move || {
            let app = app.clone();
            let resume = Arc::clone(&resume);
            async move { app.notify_due_reminders_upkeep(&resume).await }
        },
    ))
}

impl App {
    /// Runs one full sweep across all active [`DueReminderTarget`] sources at `now`,
    /// returning the total number of notifications created.
    ///
    /// # Errors
    ///
    /// Returns an error if the server lock is not held or a database query fails.
    pub async fn notify_due_reminders(&self, now: i64) -> Result<u64, AppError> {
        Ok(self.sweep_due_reminders(now, None).await?.sent)
    }

    /// As [`App::notify_due_reminders`], starting the cards after `start_after`.
    async fn sweep_due_reminders(
        &self,
        now: i64,
        start_after: Option<CardCursor>,
    ) -> Result<CardSweep, AppError> {
        let mut swept = CardSweep {
            sent: 0,
            stopped_at: None,
        };
        for target in ACTIVE_TARGETS {
            match target {
                DueReminderTarget::Card => {
                    swept = self.notify_due_soon_cards(now, start_after.clone()).await?;
                }
                DueReminderTarget::TripLodgingCancellation => {}
            }
        }
        Ok(swept)
    }

    /// Creates `due_soon` (`D-1`) and `due_today` (`D-0`) notifications for incomplete
    /// assigned board cards whose local calendar due date is tomorrow or today in each
    /// assignee's IANA time zone, deduplicated via `due_reminder_sent`, from the
    /// candidates after `start_after`; first forgets the records of reminders older
    /// than [`DUE_REMINDER_KEPT`].
    ///
    /// When outgoing mail is configured, shared-organization reminders also queue one
    /// non-blocking background reminder email. Personal spaces (`OrgKind::Personal`) never
    /// emit external emails.
    ///
    /// # Errors
    ///
    /// Returns an error if the server lock is not held or a database query fails.
    async fn notify_due_soon_cards(
        &self,
        now: i64,
        start_after: Option<CardCursor>,
    ) -> Result<CardSweep, AppError> {
        #[expect(clippy::disallowed_methods, reason = "scheduled due reminders")]
        let app = self.housekeeping();
        app.require_server_lock()?;
        let kept_since =
            now.saturating_sub(i64::try_from(DUE_REMINDER_KEPT.as_millis()).unwrap_or(i64::MAX));
        app.store()
            .forget_due_reminders_sent_before(kept_since)
            .await?;
        let utc_day = day_at(now, &TimeZone::default())
            .ok_or_else(|| AppError::internal("current timestamp is outside supported years"))?;
        // The assignee's today is from the day before to the day after the UTC day
        // (UTC-12 to UTC+14), and a card is reminded of on its due day and the day
        // before: a due date from the day before to two days after the UTC day. A due
        // time is indexed by its UTC day (`due_date`), which lands in the same window.
        let min_due_date = add_days(&utc_day, -1).unwrap_or_else(|| utc_day.clone());
        let max_due_date = add_days(&utc_day, 2).unwrap_or(utc_day);

        let mut cursor = start_after;
        let mut sent = 0_u64;

        for _ in 0..DUE_REMINDER_MAX_ROUNDS {
            let after = cursor
                .as_ref()
                .map(|(due_date, card, user)| (due_date.as_str(), card.as_str(), user.as_str()));
            let batch = app
                .store()
                .due_soon_card_candidates(
                    Some(&min_due_date),
                    &max_due_date,
                    after,
                    DUE_REMINDER_ROUND,
                )
                .await?;
            let Some(last) = batch.last() else {
                return Ok(CardSweep {
                    sent,
                    stopped_at: None,
                });
            };
            cursor = Some((
                last.due_date.clone(),
                last.card_id.clone(),
                last.user_id.clone(),
            ));
            let reached_limit =
                i64::try_from(batch.len()).unwrap_or(i64::MAX) >= DUE_REMINDER_ROUND;
            for candidate in &batch {
                if app.notify_due_soon_card(candidate, now).await? {
                    sent += 1;
                }
            }
            if !reached_limit {
                return Ok(CardSweep {
                    sent,
                    stopped_at: None,
                });
            }
        }
        Ok(CardSweep {
            sent,
            stopped_at: cursor,
        })
    }

    /// Housekeeping entry point for [`App::notify_due_reminders`]: starts after where
    /// the sweep before stopped (`resume`), keeps where this one stops there, logs
    /// errors and leaves remaining work for the next scheduled run.
    async fn notify_due_reminders_upkeep(&self, resume: &Mutex<Option<CardCursor>>) {
        if self.config().notifications_by_hand || !self.holds_server_lock() {
            return;
        }
        let start_after = resume.lock().expect("lock poisoned").take();
        match self.sweep_due_reminders(now_millis(), start_after).await {
            Ok(swept) => {
                if swept.sent > 0 {
                    tracing::info!(sent = swept.sent, "sent due-date reminder notifications");
                }
                if swept.stopped_at.is_some() {
                    tracing::warn!(
                        "due-date reminders stopped at the sweep's limit; the next sweep resumes there"
                    );
                }
                *resume.lock().expect("lock poisoned") = swept.stopped_at;
            }
            Err(error) => tracing::error!(%error, "unable to send due-date reminder notifications"),
        }
    }

    /// Evaluates one candidate card assignment in the assignee's IANA time zone, verifies
    /// board readability, atomically claims the ledger slot and inserts the in-app
    /// notification, broadcasts via WebSocket, and queues an optional reminder email for
    /// shared organizations.
    async fn notify_due_soon_card(
        &self,
        candidate: &DueSoonCardCandidate,
        now: i64,
    ) -> Result<bool, AppError> {
        let tz: TimeZone = candidate.user_time_zone.parse().unwrap_or_default();
        let today = day_at(now, &tz)
            .or_else(|| day_at(now, &TimeZone::default()))
            .ok_or_else(|| AppError::internal("current timestamp is outside supported years"))?;
        let local_due_date = match candidate.due_millis {
            Some(ms) => day_at(ms, &tz)
                .or_else(|| day_at(ms, &TimeZone::default()))
                .unwrap_or_else(|| candidate.due_date.clone()),
            None => candidate.due_date.clone(),
        };
        let Some(reminder_kind) = classify_due_reminder(&today, &local_due_date) else {
            return Ok(false);
        };
        let org_app = self.in_organization(&candidate.org_id)?;
        let readable = org_app
            .in_workspace(&candidate.workspace_id)
            .reaching(ContainerKinds::BOARDS)
            .container_access(&candidate.user_id, &candidate.board_id)
            .await?
            .is_some_and(|access| access.grant.reads_on_joining() && !access.container.is_template);
        if !readable
            || !self
                .store()
                .notify_due_soon_card(
                    candidate,
                    &local_due_date,
                    reminder_kind,
                    now,
                    MOST_NOTIFICATIONS_PER_USER,
                )
                .await?
        {
            return Ok(false);
        }
        self.ws()
            .notifications_changed(&candidate.user_id, &[&candidate.org_id])
            .await;
        org_app.maybe_queue_due_reminder_mail(candidate, &local_due_date, reminder_kind);
        Ok(true)
    }

    /// Queues one background due-reminder email when outgoing mail is enabled and the
    /// card belongs to a shared organization. Personal spaces never emit external mail.
    fn maybe_queue_due_reminder_mail(
        &self,
        candidate: &DueSoonCardCandidate,
        local_due_date: &str,
        reminder_kind: DueReminderKind,
    ) {
        if candidate.org_kind != OrgKind::Shared
            || candidate.user_email.is_empty()
            || !self.inner.mail.is_enabled()
        {
            return;
        }
        let Some(queued) = self.inner.mail.queue_due_reminder(&candidate.user_id) else {
            return;
        };
        let link = self.settings().server_url().at(&format!(
            "/w/{}/boards/{}/-/{}",
            candidate.workspace_id, candidate.board_id, candidate.card_id
        ));
        let language = Language::written_in(&candidate.user_language).unwrap_or(Language::English);
        let app = self.clone();
        let candidate = candidate.clone();
        let due_date = local_due_date.to_owned();
        self.spawn_background(async move {
            let outcome = queued
                .deliver(
                    &app.inner.mail,
                    || {
                        let letter = Letter {
                            to: candidate.user_email.clone(),
                            content: Content::due_reminder(
                                &link,
                                language,
                                &DueReminderMail {
                                    card_title: &candidate.card_title,
                                    board_title: &candidate.board_title,
                                    due_date: &due_date,
                                    kind: reminder_kind,
                                },
                            ),
                        };
                        async move { Ok::<Letter, AppError>(letter) }
                    },
                    || {
                        let app = app.clone();
                        let candidate = candidate.clone();
                        async move {
                            Ok(app
                                .store()
                                .is_due_reminder_mail_still_eligible(&candidate)
                                .await?)
                        }
                    },
                )
                .await;
            if let Err(error) = outcome {
                tracing::warn!(%error, "unable to deliver due-date reminder email");
            }
        });
    }
}
