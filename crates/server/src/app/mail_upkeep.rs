//! The mail the server sends by itself on a schedule: the reminders of due dates and
//! the yearly privacy notice, started and stopped together.

use super::App;
use super::{due_reminders, privacy_notice};
use crate::scheduler::RecurringTask;

/// The server's scheduled mail jobs, each `None` where it does not run.
pub(crate) struct MailUpkeep {
    due_reminders: Option<RecurringTask>,
    privacy_notices: Option<RecurringTask>,
}

impl MailUpkeep {
    /// Stops the jobs, waiting for a run under way to end.
    pub(crate) async fn cancel(self) {
        for task in [self.due_reminders, self.privacy_notices]
            .into_iter()
            .flatten()
        {
            task.cancel().await;
        }
    }
}

/// Starts the scheduled mail jobs the configuration asks for.
pub(crate) fn start(app: &App) -> MailUpkeep {
    MailUpkeep {
        due_reminders: due_reminders::start_upkeep(app),
        privacy_notices: privacy_notice::start_upkeep(app),
    }
}
