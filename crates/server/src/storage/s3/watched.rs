//! A writer to the object store and the bytes of a download from it, whose waits on the
//! bucket are watched as [`super::S3Files::watched`] watches a request: a wait that goes
//! on for [`UNANSWERED_FOR`] tells the readiness check.
//!
//! Only the stretches in which the bucket's side is pending count. For an upload: the
//! bucket's multipart upload being created, the parts in flight being as many as may be,
//! the last part or the one `PUT` of a small file being answered. For a download: the
//! next bytes of the answer being awaited. The time the upload's reader takes to give its
//! bytes, or the download's reader to take them, is no wait on the bucket and does not
//! count.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};

use bytes::Bytes;
use futures_util::Stream;
use tokio::io::AsyncWrite;
use tokio::time::Sleep;

use crate::storage::{StorageError, UNANSWERED_FOR, is_storage_failure};

/// The waits of one writer or download on the bucket, each told once it has gone on for
/// [`UNANSWERED_FOR`]: once a wait, however long it goes on.
struct Waits {
    /// What waits, for the log.
    what: &'static str,
    /// What the readiness check reads ([`super::S3Files::note_failure`]).
    failure_epoch: Arc<AtomicU64>,
    /// The wait under way, if the bucket's side is pending: when it has gone on too
    /// long, and whether that was told.
    wait: Option<(Pin<Box<Sleep>>, bool)>,
}

impl Waits {
    const fn new(what: &'static str, failure_epoch: Arc<AtomicU64>) -> Self {
        Self {
            what,
            failure_epoch,
            wait: None,
        }
    }

    /// Passes on `poll`, what the bucket's side answered, keeping the time of a wait: a
    /// wait ends with an answer, and one that goes on for [`UNANSWERED_FOR`] is told.
    fn watch<T>(&mut self, cx: &mut Context<'_>, poll: Poll<T>) -> Poll<T> {
        if poll.is_ready() {
            self.wait = None;
            return poll;
        }
        let (until, told) = self
            .wait
            .get_or_insert_with(|| (Box::pin(tokio::time::sleep(UNANSWERED_FOR)), false));
        // Polled for the waker too: the task wakes when the time is up.
        if !*told && until.as_mut().poll(cx).is_ready() {
            *told = true;
            let what = self.what;
            tracing::warn!(after = ?UNANSWERED_FOR, "{what} has no answer yet");
            self.note_failure();
        }
        Poll::Pending
    }

    /// Tells the readiness check that the bucket failed.
    fn note_failure(&self) {
        self.failure_epoch.fetch_add(1, Ordering::Release);
    }
}

/// `inner`, a writer to the bucket, whose waits bump `failure_epoch` once they have gone
/// on for [`UNANSWERED_FOR`].
pub(super) struct WatchedWriter<W> {
    /// The writer to the bucket.
    inner: W,
    waits: Waits,
}

impl<W> WatchedWriter<W> {
    pub(super) const fn new(inner: W, failure_epoch: Arc<AtomicU64>) -> Self {
        Self {
            inner,
            waits: Waits::new("an upload to the object store", failure_epoch),
        }
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for WatchedWriter<W> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        let poll = Pin::new(&mut this.inner).poll_write(cx, buf);
        this.waits.watch(cx, poll)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let poll = Pin::new(&mut this.inner).poll_flush(cx);
        this.waits.watch(cx, poll)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let poll = Pin::new(&mut this.inner).poll_shutdown(cx);
        this.waits.watch(cx, poll)
    }
}

/// `inner`, the bytes of a download from the bucket, whose waits for the next of them
/// bump `failure_epoch` once they have gone on for [`UNANSWERED_FOR`], and whose errors
/// of the storage bump it as they come.
pub(super) struct WatchedStream<S> {
    /// The bytes as the bucket sends them.
    inner: S,
    waits: Waits,
}

impl<S> WatchedStream<S> {
    pub(super) const fn new(inner: S, failure_epoch: Arc<AtomicU64>) -> Self {
        Self {
            inner,
            waits: Waits::new("a download from the object store", failure_epoch),
        }
    }
}

impl<S> Stream for WatchedStream<S>
where
    S: Stream<Item = object_store::Result<Bytes>> + Unpin,
{
    type Item = Result<Bytes, StorageError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        let poll = Pin::new(&mut this.inner).poll_next(cx);
        let next = std::task::ready!(this.waits.watch(cx, poll));
        Poll::Ready(next.map(|bytes| {
            bytes.map_err(|error| {
                let error = StorageError::ObjectStore(error);
                if is_storage_failure(&error) {
                    this.waits.note_failure();
                }
                error
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::{StreamExt as _, TryStreamExt as _};
    use tokio::io::{AsyncRead, AsyncWriteExt as _, ReadBuf};

    use super::*;

    /// A bucket that holds the bytes it is given for `write`, and the end of the upload
    /// for `shutdown`, counted from when it is made.
    struct SlowBucket {
        write: Pin<Box<Sleep>>,
        shutdown: Pin<Box<Sleep>>,
    }

    impl SlowBucket {
        fn new(write: Duration, shutdown: Duration) -> Self {
            Self {
                write: Box::pin(tokio::time::sleep(write)),
                shutdown: Box::pin(tokio::time::sleep(shutdown)),
            }
        }
    }

    impl AsyncWrite for SlowBucket {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            self.write.as_mut().poll(cx).map(|()| Ok(buf.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            self.shutdown.as_mut().poll(cx).map(Ok)
        }
    }

    /// An upload whose bytes come `after` it is made, then end.
    struct SlowUpload {
        after: Pin<Box<Sleep>>,
        given: bool,
    }

    impl AsyncRead for SlowUpload {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            std::task::ready!(self.after.as_mut().poll(cx));
            if !self.given {
                buf.put_slice(b"the bytes of the file");
                self.given = true;
            }
            Poll::Ready(Ok(()))
        }
    }

    /// How many waits writing and ending an upload to `bucket` told.
    async fn told(bucket: SlowBucket) -> u64 {
        let epoch = Arc::new(AtomicU64::new(0));
        let mut writer = WatchedWriter::new(bucket, Arc::clone(&epoch));
        writer.write_all(b"bytes").await.expect("written");
        writer.shutdown().await.expect("ended");
        epoch.load(Ordering::Acquire)
    }

    #[tokio::test(start_paused = true)]
    async fn a_bucket_that_holds_the_bytes_four_seconds_is_told_once() {
        let long = UNANSWERED_FOR + Duration::from_secs(1);
        let longer = 3 * UNANSWERED_FOR;
        assert_eq!(told(SlowBucket::new(long, Duration::ZERO)).await, 1);
        assert_eq!(told(SlowBucket::new(longer, Duration::ZERO)).await, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_bucket_that_holds_the_end_of_the_upload_four_seconds_is_told() {
        let long = UNANSWERED_FOR + Duration::from_secs(1);
        assert_eq!(told(SlowBucket::new(Duration::ZERO, long)).await, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_bucket_that_answers_within_four_seconds_is_not_told() {
        let short = UNANSWERED_FOR.saturating_sub(Duration::from_millis(500));
        assert_eq!(told(SlowBucket::new(short, short)).await, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_time_the_upload_takes_to_come_is_no_wait_on_the_bucket() {
        let epoch = Arc::new(AtomicU64::new(0));
        let mut upload = SlowUpload {
            after: Box::pin(tokio::time::sleep(3 * UNANSWERED_FOR)),
            given: false,
        };
        let mut writer = WatchedWriter::new(tokio::io::sink(), Arc::clone(&epoch));
        let copied = tokio::io::copy(&mut upload, &mut writer)
            .await
            .expect("copied");
        writer.shutdown().await.expect("ended");
        assert_eq!(copied, 21);
        assert_eq!(
            epoch.load(Ordering::Acquire),
            0,
            "a slow upload is no wait on the bucket"
        );
    }

    /// A download whose one part the bucket sends `after` it is asked for.
    fn held_bytes(after: Duration) -> impl Stream<Item = object_store::Result<Bytes>> + Unpin {
        Box::pin(futures_util::stream::once(async move {
            tokio::time::sleep(after).await;
            Ok(Bytes::from_static(b"the bytes of the file"))
        }))
    }

    /// How many waits reading `download` to its end told.
    async fn told_reading(
        download: impl Stream<Item = object_store::Result<Bytes>> + Unpin,
    ) -> u64 {
        let epoch = Arc::new(AtomicU64::new(0));
        let read: Vec<Bytes> = WatchedStream::new(download, Arc::clone(&epoch))
            .try_collect()
            .await
            .expect("read");
        assert_eq!(read.concat(), b"the bytes of the file");
        epoch.load(Ordering::Acquire)
    }

    #[tokio::test(start_paused = true)]
    async fn a_bucket_that_holds_the_bytes_of_a_download_four_seconds_is_told_once() {
        let long = UNANSWERED_FOR + Duration::from_secs(1);
        let longer = 3 * UNANSWERED_FOR;
        assert_eq!(told_reading(held_bytes(long)).await, 1);
        assert_eq!(told_reading(held_bytes(longer)).await, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_whose_bytes_come_within_four_seconds_is_not_told() {
        let short = UNANSWERED_FOR.saturating_sub(Duration::from_millis(500));
        assert_eq!(told_reading(held_bytes(short)).await, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_time_the_download_takes_to_be_read_is_no_wait_on_the_bucket() {
        let epoch = Arc::new(AtomicU64::new(0));
        let parts = [
            Bytes::from_static(b"the bytes "),
            Bytes::from_static(b"of it"),
        ];
        let mut download = WatchedStream::new(
            futures_util::stream::iter(parts.map(Ok)),
            Arc::clone(&epoch),
        );
        let mut read = 0;
        while let Some(part) = download.next().await {
            read += part.expect("a part").len();
            tokio::time::sleep(3 * UNANSWERED_FOR).await;
        }
        assert_eq!(read, 15);
        assert_eq!(
            epoch.load(Ordering::Acquire),
            0,
            "a slow reader is no wait on the bucket"
        );
    }

    #[tokio::test]
    async fn an_error_of_the_bucket_in_a_download_is_told_and_a_missing_object_is_not() {
        let broken = object_store::Error::Generic {
            store: "S3",
            source: "the connection was reset".into(),
        };
        let missing = object_store::Error::NotFound {
            path: "a/b".to_owned(),
            source: "NoSuchKey".into(),
        };
        for (error, expected) in [(broken, 1), (missing, 0)] {
            let epoch = Arc::new(AtomicU64::new(0));
            let mut download =
                WatchedStream::new(futures_util::stream::iter([Err(error)]), Arc::clone(&epoch));
            let next = download.next().await;
            assert!(
                matches!(next, Some(Err(StorageError::ObjectStore(_)))),
                "the error is the object store's: {next:?}"
            );
            assert_eq!(epoch.load(Ordering::Acquire), expected, "{next:?}");
        }
    }
}
