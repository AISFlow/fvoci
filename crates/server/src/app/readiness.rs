//! Whether the server is ready to serve: the database reads the table of the sessions,
//! and the file storage takes, gives back and removes a small file. Asked by the
//! readiness check of the API and by a scrape of the metrics, and kept for a few seconds,
//! so that neither asks the database every time.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::time::Instant;

use super::App;
use crate::metrics::ReadyCheck;

/// How long an answer of the database and local-disk checks stays fresh.
const FRESH_FOR: Duration = Duration::from_secs(5);

/// How long a successful S3 `.fvoci-ready` round-trip stays cached when no operational
/// S3 error has occurred (15 minutes).
const S3_READY_FRESH_FOR: Duration = Duration::from_mins(15);

/// How long one check may take before it counts as failing.
const CHECK_TIMEOUT: Duration = Duration::from_secs(2);

/// How long a caller that finds the answer stale waits in all for the one being made
/// anew, before it takes the stale one: a little more than a check may take.
const WAIT_FOR_ANSWER: Duration = Duration::from_millis(2500);

// A request of the object store unanswered for twice a check's time is taken for a
// failure ([`crate::storage::UNANSWERED_FOR`]): a check of its own would have failed.
const _: () = assert!(
    crate::storage::UNANSWERED_FOR.as_millis() == 2 * CHECK_TIMEOUT.as_millis(),
    "an object store request unanswered for two checks' time counts as a failure"
);

/// How one check came out. Its words are the whole answer: no cause of a failure
/// leaves the server, the log has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessCheck {
    /// It answered in time.
    Ok,
    /// It failed or did not answer in two seconds.
    Failing,
}

/// The checks of the readiness: what the server depends on to serve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Readiness {
    /// Whether the database reads the table of the sessions (it answers, and has not
    /// lost a table every signed-in request reads), and this process holds the lock of
    /// the server of the database in it.
    pub database: ReadinessCheck,
    /// Whether the file storage can be used: a small file is written to it, read back and
    /// removed, on the local disk as on the object store.
    pub files: ReadinessCheck,
}

impl Readiness {
    /// Why the server is not ready, in fixed words that name the failing checks; `None`
    /// if it is ready.
    pub fn refusal(&self) -> Option<&'static str> {
        use ReadinessCheck::{Failing, Ok};
        match (self.database, self.files) {
            (Ok, Ok) => None,
            (Failing, Ok) => Some("not ready: database"),
            (Ok, Failing) => Some("not ready: files"),
            (Failing, Failing) => Some("not ready: database, files"),
        }
    }
}

/// The last answer of the checks, and the turns of making it.
#[derive(Debug)]
pub(super) struct Kept {
    shared: Arc<Shared>,
    /// Held while the file storage is checked, also past the check's timeout: a check
    /// that hangs (a mount that does not answer) holds a thread, and the next is not
    /// started beside it but counted as failing.
    files_turn: Arc<tokio::sync::Semaphore>,
    /// Last successful S3 `.fvoci-ready` round-trip and the S3 failure epoch observed
    /// before that probe ran. Cleared on any probe failure and bypassed immediately if
    /// an operational S3 error increments the failure epoch.
    s3_ok: Mutex<Option<(Instant, u64)>>,
}

/// What the task that makes the answer anew shares with the callers.
#[derive(Debug, Default)]
struct Shared {
    /// The last answer, when it was made, and the S3 failure epoch observed before it ran.
    answer: Mutex<Option<(Instant, Readiness, Option<u64>)>>,
    /// Held while the answer is made: one at a time.
    making: Arc<tokio::sync::Mutex<()>>,
}

impl Shared {
    fn keep(&self, readiness: Readiness, s3_epoch: Option<u64>) {
        *self.answer.lock().expect("lock poisoned") = Some((Instant::now(), readiness, s3_epoch));
    }

    fn last(&self) -> Option<(Instant, Readiness, Option<u64>)> {
        *self.answer.lock().expect("lock poisoned")
    }

    /// The last answer, if it stands for a caller who read the S3 failure epoch `epoch`
    /// ([`stands`]).
    fn standing(&self, epoch: Option<u64>) -> Option<Readiness> {
        self.last()
            .filter(|&(at, readiness, made_at)| stands(at, readiness, made_at, epoch))
            .map(|(_, readiness, _)| readiness)
    }

    /// The last answer, or `stale` if there is none.
    fn last_or(&self, stale: Readiness) -> Readiness {
        self.last().map_or(stale, |(_, readiness, _)| readiness)
    }
}

/// Whether an answer made at `at`, after the S3 failure epoch read `made_at`, stands
/// for a caller who read `epoch`: it is younger than [`FRESH_FOR`], and either no S3
/// request failed since it was begun, or it says already that the files fail (a failure
/// since makes it no truer, and making it anew at every failure would only load the
/// database and the bucket while they fail).
fn stands(at: Instant, readiness: Readiness, made_at: Option<u64>, epoch: Option<u64>) -> bool {
    at.elapsed() < FRESH_FOR
        && (readiness.files == ReadinessCheck::Failing || no_failure_since(made_at, epoch))
}

/// Whether no S3 request failed after the epoch `made_at` was read, as of `epoch`: the
/// epoch only grows, and one read later may be the larger. Without S3 there is none.
fn no_failure_since(made_at: Option<u64>, epoch: Option<u64>) -> bool {
    epoch.is_none_or(|epoch| made_at.is_some_and(|made_at| made_at >= epoch))
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            shared: Arc::default(),
            files_turn: Arc::new(tokio::sync::Semaphore::new(1)),
            s3_ok: Mutex::new(None),
        }
    }
}

impl Kept {
    /// Whether the cached S3 `Ok` check is still within [`S3_READY_FRESH_FOR`] and no
    /// operational S3 error has incremented `epoch` since it was recorded.
    fn s3_ok_is_fresh(&self, epoch: u64) -> bool {
        matches!(
            *self.s3_ok.lock().expect("lock poisoned"),
            Some((at, cached_epoch))
                if cached_epoch >= epoch && at.elapsed() < S3_READY_FRESH_FOR
        )
    }

    /// Records a successful S3 readiness probe for the `epoch` observed before it ran.
    fn keep_s3_ok(&self, epoch: u64) {
        *self.s3_ok.lock().expect("lock poisoned") = Some((Instant::now(), epoch));
    }

    /// Drops any cached S3 `Ok` result so the next check re-probes the bucket.
    fn clear_s3_ok(&self) {
        *self.s3_ok.lock().expect("lock poisoned") = None;
    }

    /// The answer, made by `make` if none stands ([`stands`]). Callers at the same
    /// moment share one making of it, in a task of its own. The first caller ever waits
    /// for it; a caller that finds no standing answer waits for a new one too, but not
    /// longer than [`WAIT_FOR_ANSWER`] in all, after which it gets the last one.
    async fn get<F>(&self, s3_epoch: Option<u64>, make: impl FnOnce() -> F) -> Readiness
    where
        F: Future<Output = Readiness> + Send + 'static,
    {
        if let Some(readiness) = self.shared.standing(s3_epoch) {
            return readiness;
        }
        let Some((_, stale, _)) = self.shared.last() else {
            return self.first(s3_epoch, make).await;
        };
        let deadline = Instant::now() + WAIT_FOR_ANSWER;
        // The turn to make the answer: at once, or after the making under way, whose
        // answer may stand for this caller too.
        let making = if let Ok(making) = Arc::clone(&self.shared.making).try_lock_owned() {
            making
        } else {
            let waited = Arc::clone(&self.shared.making).lock_owned();
            let Ok(making) = tokio::time::timeout_at(deadline, waited).await else {
                return self.shared.last_or(stale);
            };
            if let Some(readiness) = self.shared.standing(s3_epoch) {
                return readiness;
            }
            making
        };
        let shared = Arc::clone(&self.shared);
        let checks = make();
        tokio::spawn(async move {
            let _making = making;
            shared.keep(checks.await, s3_epoch);
        });
        // The lock is fair: it comes once the making just begun has kept its answer, or
        // the time is up and the last answer is given.
        let _made = tokio::time::timeout_at(deadline, self.shared.making.lock()).await;
        self.shared.last_or(stale)
    }

    /// The first answer ever, which every caller waits for: there is none to give
    /// instead.
    async fn first<F>(&self, s3_epoch: Option<u64>, make: impl FnOnce() -> F) -> Readiness
    where
        F: Future<Output = Readiness> + Send + 'static,
    {
        let _making = self.shared.making.lock().await;
        if let Some(readiness) = self.shared.standing(s3_epoch) {
            return readiness;
        }
        let readiness = make().await;
        self.shared.keep(readiness, s3_epoch);
        readiness
    }

    /// Runs `probe` for the file storage in a task of its own, honoring the 15-minute S3
    /// `Ok` cache when `s3_epoch` is `Some` and matches the cached epoch.
    async fn check_files_with<F, E>(
        &self,
        s3_epoch: Option<u64>,
        probe: impl FnOnce() -> F,
    ) -> ReadinessCheck
    where
        F: Future<Output = Result<(), E>> + Send + 'static,
        E: std::fmt::Display + Send + 'static,
    {
        if let Some(epoch) = s3_epoch
            && self.s3_ok_is_fresh(epoch)
        {
            return ReadinessCheck::Ok;
        }
        let Ok(turn) = Arc::clone(&self.files_turn).try_acquire_owned() else {
            tracing::warn!(
                check = "files",
                "the last check of the file storage has not ended"
            );
            if s3_epoch.is_some() {
                self.clear_s3_ok();
            }
            return ReadinessCheck::Failing;
        };
        let work = probe();
        let check = tokio::spawn(async move {
            let _turn = turn;
            work.await
        });
        let outcome = checked("files", async move {
            check
                .await
                .map_err(|error| format!("the check did not end: {error}"))?
                .map_err(|error| error.to_string())
        })
        .await;
        if let Some(epoch) = s3_epoch {
            match outcome {
                ReadinessCheck::Ok => self.keep_s3_ok(epoch),
                ReadinessCheck::Failing => self.clear_s3_ok(),
            }
        }
        outcome
    }
}

impl App {
    /// Whether the server is ready: the answer of the checks kept from the last five
    /// seconds if it stands, or made anew for this caller, the database and the file
    /// storage side by side, two seconds each at most. A passing probe of an S3 bucket
    /// is kept 15 minutes, as long as no request of the bucket fails or goes unanswered
    /// for four seconds (`storage::UNANSWERED_FOR`). See `Kept::get` for who waits.
    pub async fn readiness(&self) -> Readiness {
        let s3_epoch = self.files().s3_failure_epoch();
        let app = self.clone();
        self.inner
            .readiness
            .get(s3_epoch, move || async move {
                app.check_readiness(s3_epoch).await
            })
            .await
    }

    /// Makes the checks, and sets the gauges of the metrics from them. The database's
    /// check is one call of the store, measured as any other.
    async fn check_readiness(&self, s3_epoch: Option<u64>) -> Readiness {
        let (database, files) = tokio::join!(
            checked("database", self.check_ready_as_the_server()),
            self.check_files(s3_epoch),
        );
        let readiness = Readiness { database, files };
        self.metrics().set_ready([
            (
                ReadyCheck::Database,
                readiness.database == ReadinessCheck::Ok,
            ),
            (ReadyCheck::Files, readiness.files == ReadinessCheck::Ok),
        ]);
        readiness
    }

    /// Checks the file storage in a task of its own that holds the turn of the files
    /// until the check ends, whether or not it ended in time.
    async fn check_files(&self, s3_epoch: Option<u64>) -> ReadinessCheck {
        let files = self.files().clone();
        self.inner
            .readiness
            .check_files_with(s3_epoch, move || async move { files.check().await })
            .await
    }
}

/// How the check `name` that is `work` came out; a failure is logged with its cause.
async fn checked<E: std::fmt::Display>(
    name: &'static str,
    work: impl Future<Output = Result<(), E>>,
) -> ReadinessCheck {
    match tokio::time::timeout(CHECK_TIMEOUT, work).await {
        Ok(Ok(())) => ReadinessCheck::Ok,
        Ok(Err(error)) => {
            tracing::warn!(check = name, %error, "a readiness check failed");
            ReadinessCheck::Failing
        }
        Err(_) => {
            tracing::warn!(check = name, "a readiness check did not answer in time");
            ReadinessCheck::Failing
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    const READY: Readiness = Readiness {
        database: ReadinessCheck::Ok,
        files: ReadinessCheck::Ok,
    };
    const NOT_READY: Readiness = Readiness {
        database: ReadinessCheck::Failing,
        files: ReadinessCheck::Ok,
    };

    /// A maker of answers that counts how often it made one, and answers `answer`.
    fn maker(
        made: &Arc<AtomicU32>,
        answer: Readiness,
    ) -> impl FnOnce() -> std::future::Ready<Readiness> {
        let made = Arc::clone(made);
        move || {
            made.fetch_add(1, Ordering::SeqCst);
            std::future::ready(answer)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_is_kept_fresh_and_made_anew_once_when_stale() {
        let kept = Kept::default();
        let made = Arc::new(AtomicU32::new(0));
        assert_eq!(
            kept.get(None, maker(&made, READY)).await,
            READY,
            "the first waits"
        );
        assert_eq!(
            kept.get(None, maker(&made, NOT_READY)).await,
            READY,
            "fresh"
        );
        assert_eq!(made.load(Ordering::SeqCst), 1, "first check ran once");

        tokio::time::advance(FRESH_FOR).await;
        let (first, second) = tokio::join!(
            kept.get(None, maker(&made, NOT_READY)),
            kept.get(None, maker(&made, READY)),
        );
        assert_eq!(
            (first, second),
            (NOT_READY, NOT_READY),
            "stale: the new answer"
        );
        assert_eq!(made.load(Ordering::SeqCst), 2, "made anew once");
        assert_eq!(
            kept.get(None, maker(&made, READY)).await,
            NOT_READY,
            "fresh again"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_stale_answer_is_given_if_the_new_one_takes_too_long() {
        let kept = Kept::default();
        let made = Arc::new(AtomicU32::new(0));
        kept.get(None, maker(&made, READY)).await;
        tokio::time::advance(FRESH_FOR).await;
        let slow = || async {
            tokio::time::sleep(WAIT_FOR_ANSWER * 2).await;
            NOT_READY
        };
        assert_eq!(kept.get(None, slow).await, READY, "the stale one, in time");
    }

    #[tokio::test]
    async fn callers_of_the_first_answer_share_it() {
        let kept = Kept::default();
        let made = Arc::new(AtomicU32::new(0));
        let (first, second) = tokio::join!(
            kept.get(None, maker(&made, READY)),
            kept.get(None, maker(&made, NOT_READY)),
        );
        assert_eq!((first, second), (READY, READY), "both receive first result");
        assert_eq!(made.load(Ordering::SeqCst), 1, "only one check ran");
    }

    #[tokio::test(start_paused = true)]
    async fn s3_ok_is_cached_for_15_minutes_and_invalidated_immediately_on_error() {
        let kept = Arc::new(Kept::default());
        let db_checks = Arc::new(AtomicU32::new(0));
        let s3_probes = Arc::new(AtomicU32::new(0));
        let s3_healthy = Arc::new(std::sync::atomic::AtomicBool::new(true));

        let run = |epoch: u64| {
            let kept = Arc::clone(&kept);
            let db_checks = Arc::clone(&db_checks);
            let s3_probes = Arc::clone(&s3_probes);
            let s3_healthy = Arc::clone(&s3_healthy);
            async move {
                let kept_for_make = Arc::clone(&kept);
                kept.get(Some(epoch), move || async move {
                    db_checks.fetch_add(1, Ordering::SeqCst);
                    let files = kept_for_make
                        .check_files_with(Some(epoch), move || async move {
                            s3_probes.fetch_add(1, Ordering::SeqCst);
                            if s3_healthy.load(Ordering::SeqCst) {
                                Ok::<(), &'static str>(())
                            } else {
                                Err("s3 outage")
                            }
                        })
                        .await;
                    Readiness {
                        database: ReadinessCheck::Ok,
                        files,
                    }
                })
                .await
            }
        };

        assert_eq!(run(0).await, READY, "initial check probes S3 once");
        assert_eq!(db_checks.load(Ordering::SeqCst), 1, "initial DB check");
        assert_eq!(s3_probes.load(Ordering::SeqCst), 1, "initial S3 probe");

        // After 5s, DB is re-checked, while healthy S3 stays cached for 15 minutes.
        tokio::time::advance(FRESH_FOR).await;
        assert_eq!(run(0).await, READY, "healthy S3 cached across DB refresh");
        assert_eq!(db_checks.load(Ordering::SeqCst), 2, "DB re-checked at 5s");
        assert_eq!(s3_probes.load(Ordering::SeqCst), 1, "S3 still cached at 5s");

        // Still cached just before 15 minutes (5s + 894s = 899s < 900s).
        tokio::time::advance(Duration::from_secs(894)).await;
        assert_eq!(run(0).await, READY, "healthy S3 still cached before 900s");
        assert_eq!(db_checks.load(Ordering::SeqCst), 3, "DB re-checked");
        assert_eq!(s3_probes.load(Ordering::SeqCst), 1, "S3 still cached");

        // At 900s, S3 cache expires and re-probes once.
        tokio::time::advance(Duration::from_secs(6)).await;
        assert_eq!(run(0).await, READY, "S3 re-probed after 900s");
        assert_eq!(
            s3_probes.load(Ordering::SeqCst),
            2,
            "second S3 probe at 900s"
        );

        // Operational S3 error bumps epoch 0 -> 1: immediately invalidates even within 5s.
        s3_healthy.store(false, Ordering::SeqCst);
        let failed = run(1).await;
        assert_eq!(
            failed,
            Readiness {
                database: ReadinessCheck::Ok,
                files: ReadinessCheck::Failing,
            },
            "operational S3 error forces immediate re-probe"
        );
        assert_eq!(
            s3_probes.load(Ordering::SeqCst),
            3,
            "re-probed immediately on epoch bump"
        );

        // A failing S3 check is NOT cached for 15 minutes: recovers at the next 5s refresh.
        s3_healthy.store(true, Ordering::SeqCst);
        tokio::time::advance(FRESH_FOR).await;
        assert_eq!(run(1).await, READY, "recovers after 5s without waiting 15m");
        assert_eq!(
            s3_probes.load(Ordering::SeqCst),
            4,
            "re-probed after failing"
        );
    }

    const FILES_FAILING: Readiness = Readiness {
        database: ReadinessCheck::Ok,
        files: ReadinessCheck::Failing,
    };

    /// A maker of answers that takes `after` to answer `answer`.
    fn slow(after: Duration, answer: Readiness) -> impl FnOnce() -> SlowAnswer {
        move || {
            Box::pin(async move {
                tokio::time::sleep(after).await;
                answer
            })
        }
    }

    type SlowAnswer = std::pin::Pin<Box<dyn Future<Output = Readiness> + Send>>;

    /// A caller that waits for a making under way, finds its answer made before an S3
    /// failure it read, and makes one anew, waits [`WAIT_FOR_ANSWER`] in all, not that
    /// time twice.
    #[tokio::test(start_paused = true)]
    async fn a_caller_waits_for_an_answer_no_longer_than_once_in_all() {
        let kept = Kept::default();
        let made = Arc::new(AtomicU32::new(0));
        kept.get(Some(0), maker(&made, READY)).await;
        tokio::time::advance(FRESH_FOR).await;

        let begun = Instant::now();
        let (first, second) =
            tokio::join!(kept.get(Some(0), slow(CHECK_TIMEOUT, NOT_READY)), async {
                let answer = kept.get(Some(1), slow(CHECK_TIMEOUT, FILES_FAILING)).await;
                (answer, begun.elapsed())
            },);
        assert_eq!(first, NOT_READY, "the first waits for the answer it makes");
        let (answer, waited) = second;
        assert!(
            waited <= WAIT_FOR_ANSWER,
            "waited {waited:?}, more than {WAIT_FOR_ANSWER:?} in all"
        );
        assert_eq!(answer, NOT_READY, "out of time: the last answer made");

        tokio::time::sleep(CHECK_TIMEOUT).await;
        assert_eq!(
            kept.get(Some(1), maker(&made, READY)).await,
            FILES_FAILING,
            "the answer made for the S3 failure is kept once made"
        );
    }

    /// An answer that says the files fail stands its five seconds whatever S3 requests
    /// fail meanwhile: neither the database nor the bucket is asked at each failure.
    #[tokio::test(start_paused = true)]
    async fn a_failing_answer_stands_while_s3_errors_go_on() {
        let kept = Kept::default();
        let made = Arc::new(AtomicU32::new(0));
        assert_eq!(
            kept.get(Some(0), maker(&made, FILES_FAILING)).await,
            FILES_FAILING
        );
        for epoch in 1..=20 {
            assert_eq!(
                kept.get(Some(epoch), maker(&made, READY)).await,
                FILES_FAILING,
                "epoch {epoch}: still fresh"
            );
        }
        assert_eq!(made.load(Ordering::SeqCst), 1, "made once");

        tokio::time::advance(FRESH_FOR).await;
        assert_eq!(kept.get(Some(21), maker(&made, READY)).await, READY);
        assert_eq!(made.load(Ordering::SeqCst), 2, "made anew once stale");
    }

    /// The S3 failure epoch only grows: an answer begun after a later epoch stands for a
    /// caller who read an earlier one, and a passing answer begun before a failure does
    /// not stand for a caller who read it.
    #[tokio::test(start_paused = true)]
    async fn epochs_are_compared_by_order() {
        let kept = Kept::default();
        let made = Arc::new(AtomicU32::new(0));
        assert_eq!(kept.get(Some(3), maker(&made, READY)).await, READY);
        assert_eq!(
            kept.get(Some(2), maker(&made, NOT_READY)).await,
            READY,
            "made after the epoch read"
        );
        assert_eq!(made.load(Ordering::SeqCst), 1);
        assert_eq!(
            kept.get(Some(4), maker(&made, FILES_FAILING)).await,
            FILES_FAILING,
            "an S3 failure since the passing answer was begun"
        );
        assert_eq!(made.load(Ordering::SeqCst), 2);

        let ok = Kept::default();
        ok.keep_s3_ok(5);
        assert!(
            ok.s3_ok_is_fresh(4) && ok.s3_ok_is_fresh(5),
            "no failure since"
        );
        assert!(!ok.s3_ok_is_fresh(6), "a failure since");
    }

    #[tokio::test(start_paused = true)]
    async fn a_check_that_does_not_answer_is_failing() {
        let check = checked("x", std::future::pending::<Result<(), String>>()).await;
        assert_eq!(check, ReadinessCheck::Failing);
    }

    #[test]
    fn the_refusal_names_the_failing_checks_in_fixed_words() {
        use ReadinessCheck::{Failing, Ok};
        let refusal = |database, files| Readiness { database, files }.refusal();
        assert_eq!(refusal(Ok, Ok), None);
        assert_eq!(refusal(Failing, Ok), Some("not ready: database"));
        assert_eq!(refusal(Ok, Failing), Some("not ready: files"));
        assert_eq!(
            refusal(Failing, Failing),
            Some("not ready: database, files")
        );
    }
}
