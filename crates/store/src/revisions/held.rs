//! Writes that stay under way for as long as a test needs: the reads that depend on what
//! they write are not cached meanwhile, and nothing waits for them.

use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::{Store, StoreError};

/// A transaction of a test that ran one write and is held open until it is released.
#[derive(Debug)]
pub struct HeldWrite {
    release: Option<oneshot::Sender<()>>,
    done: JoinHandle<Result<(), StoreError>>,
}

impl HeldWrite {
    /// Lets the transaction commit, and waits until it did.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the write or its commit failed.
    ///
    /// # Panics
    ///
    /// Panics if the task that held the transaction panicked.
    pub async fn release(mut self) -> Result<(), StoreError> {
        drop(self.release.take());
        (&mut self.done).await.expect("the held write's task ends")
    }
}

impl HeldWrite {
    /// Gives the transaction up where it stands, between its write and its commit, as a
    /// request whose client went away does: what it wrote is not known to have ended,
    /// and the reads of it are not cached until the store's settle time passes.
    pub async fn abandon(mut self) {
        self.done.abort();
        let _ = (&mut self.done).await;
    }
}

impl Drop for HeldWrite {
    fn drop(&mut self) {
        drop(self.release.take());
    }
}

impl Store {
    /// Runs `statements` in a transaction of this handle and holds the transaction open,
    /// its writes under way, until the returned [`HeldWrite`] is released or dropped: a
    /// long import, or a copy of a large board, of whoever this handle is of.
    ///
    /// # Panics
    ///
    /// Panics if a statement fails before the transaction is held.
    pub async fn hold_write_for_test(&self, statements: &'static [&'static str]) -> HeldWrite {
        let store = self.clone();
        let (reached, held) = oneshot::channel();
        let (release, released) = oneshot::channel::<()>();
        let done = tokio::spawn(async move {
            store
                .transaction(async |scope| {
                    for text in statements {
                        let sql = scope.sql(*text);
                        scope.execute(sql).await?;
                    }
                    let _ = reached.send(());
                    let _ = released.await;
                    Ok(())
                })
                .await
        });
        if held.await.is_err() {
            let outcome = done.await;
            panic!("the held writes {statements:?} ran: {outcome:?}");
        }
        HeldWrite {
            release: Some(release),
            done,
        }
    }
}
