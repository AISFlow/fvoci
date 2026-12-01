//! The metrics of the processes that hold the documents being edited together: how
//! often one was started and how often it ended, and why. No label names a document, a
//! board or a user.

use prometheus::{IntCounter, IntCounterVec, Opts, Registry};

use super::{Metrics, PREFIX};

/// How an attempt to start a worker ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkerStart {
    /// The process ran and took its limits.
    Ok,
    /// The process could not be started, or did not take its limits.
    Failed,
}

impl WorkerStart {
    const ALL: [Self; 2] = [Self::Ok, Self::Failed];

    /// The value of the `outcome` label.
    fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
        }
    }

    /// The start's place in [`WorkerStart::ALL`].
    fn index(self) -> usize {
        match self {
            Self::Ok => 0,
            Self::Failed => 1,
        }
    }
}

/// Why a worker that ran ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkerExit {
    /// The process ended by itself, or broke a frame, and was killed.
    Died,
    /// It did not answer within the time limit, and was killed.
    TimedOut,
    /// The server ended it: it stopped, or asked it to end.
    Stopped,
}

impl WorkerExit {
    const ALL: [Self; 3] = [Self::Died, Self::TimedOut, Self::Stopped];

    /// The value of the `reason` label.
    fn as_str(self) -> &'static str {
        match self {
            Self::Died => "died",
            Self::TimedOut => "timed_out",
            Self::Stopped => "stopped",
        }
    }

    /// The reason's place in [`WorkerExit::ALL`].
    fn index(self) -> usize {
        match self {
            Self::Died => 0,
            Self::TimedOut => 1,
            Self::Stopped => 2,
        }
    }
}

/// The metrics of the collab workers.
#[derive(Debug)]
pub(super) struct CollabMetrics {
    /// By [`WorkerStart::index`].
    starts: [IntCounter; 2],
    /// By [`WorkerExit::index`].
    exits: [IntCounter; 3],
}

impl CollabMetrics {
    /// Makes the metrics and registers them in `registry`, every label value at zero.
    pub(super) fn register(registry: &Registry) -> prometheus::Result<Self> {
        let starts = IntCounterVec::new(
            Opts::new(
                "collab_worker_starts_total",
                "How many times the server tried to start a collab worker (the process \
                 that holds the documents being edited together), by outcome: ok, or \
                 failed (it could not be started, or did not take its limits; the log \
                 says why).",
            )
            .namespace(PREFIX),
            &["outcome"],
        )?;
        registry.register(Box::new(starts.clone()))?;
        let exits = IntCounterVec::new(
            Opts::new(
                "collab_worker_exits_total",
                "How many collab workers that ran ended, by reason: died (the process \
                 ended by itself or broke a frame), timed_out (it did not answer in \
                 time and was killed), stopped (the server ended it). The documents it \
                 held are opened again from what is stored.",
            )
            .namespace(PREFIX),
            &["reason"],
        )?;
        registry.register(Box::new(exits.clone()))?;
        let starts = WorkerStart::ALL.map(|outcome| {
            let counter = starts.with_label_values(&[outcome.as_str()]);
            counter.reset();
            counter
        });
        let exits = WorkerExit::ALL.map(|reason| {
            let counter = exits.with_label_values(&[reason.as_str()]);
            counter.reset();
            counter
        });
        Ok(Self { starts, exits })
    }
}

impl Metrics {
    /// Counts an attempt to start a collab worker that ended so.
    pub(crate) fn collab_worker_started(&self, outcome: WorkerStart) {
        if let Some(kept) = &self.kept {
            kept.collab.starts[outcome.index()].inc();
        }
    }

    /// Counts a collab worker that ran and ended so.
    pub(crate) fn collab_worker_exited(&self, reason: WorkerExit) {
        if let Some(kept) = &self.kept {
            kept.collab.exits[reason.index()].inc();
        }
    }

    /// How many starts ended `outcome`, for tests.
    #[cfg(test)]
    pub(crate) fn collab_worker_starts(&self, outcome: WorkerStart) -> u64 {
        self.kept
            .as_ref()
            .map_or(0, |kept| kept.collab.starts[outcome.index()].get())
    }

    /// How many workers ended for `reason`, for tests.
    #[cfg(test)]
    pub(crate) fn collab_worker_exits(&self, reason: WorkerExit) -> u64 {
        self.kept
            .as_ref()
            .map_or(0, |kept| kept.collab.exits[reason.index()].get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_outcome_and_reason_has_its_own_counter() {
        for (place, outcome) in WorkerStart::ALL.into_iter().enumerate() {
            assert_eq!(outcome.index(), place, "{outcome:?}");
        }
        for (place, reason) in WorkerExit::ALL.into_iter().enumerate() {
            assert_eq!(reason.index(), place, "{reason:?}");
        }
    }

    #[test]
    fn starts_and_exits_are_counted_apart() {
        let metrics = Metrics::kept().expect("the metrics register");
        metrics.collab_worker_started(WorkerStart::Ok);
        metrics.collab_worker_started(WorkerStart::Ok);
        metrics.collab_worker_started(WorkerStart::Failed);
        metrics.collab_worker_exited(WorkerExit::TimedOut);
        assert_eq!(metrics.collab_worker_starts(WorkerStart::Ok), 2);
        assert_eq!(metrics.collab_worker_starts(WorkerStart::Failed), 1);
        assert_eq!(metrics.collab_worker_exits(WorkerExit::TimedOut), 1);
        assert_eq!(metrics.collab_worker_exits(WorkerExit::Died), 0);
        assert_eq!(metrics.collab_worker_exits(WorkerExit::Stopped), 0);
    }

    #[test]
    fn metrics_that_are_not_kept_count_nothing() {
        let metrics = Metrics::none();
        metrics.collab_worker_started(WorkerStart::Failed);
        metrics.collab_worker_exited(WorkerExit::Died);
        assert_eq!(metrics.collab_worker_starts(WorkerStart::Failed), 0);
        assert_eq!(metrics.collab_worker_exits(WorkerExit::Died), 0);
    }
}
