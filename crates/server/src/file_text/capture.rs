//! Bounded streaming tee reader that captures upload bytes only when their leading magic
//! signature matches a supported document format (ZIP or OLE2).

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, ReadBuf};

use super::{MAGIC_PREFIX_LEN, MAX_EXTRACT_INPUT_BYTES, may_have_extractable_text};

/// Wraps an [`AsyncRead`] upload stream and captures up to [`MAX_EXTRACT_INPUT_BYTES`]
/// bytes only when the stream begins with a ZIP or OLE2 magic prefix.
///
/// Non-document uploads (images, video, PDF, archives without matching magic, or files
/// larger than [`MAX_EXTRACT_INPUT_BYTES`]) drop any capture buffer immediately without
/// affecting the underlying upload stream.
pub(crate) struct CaptureReader<'a> {
    inner: &'a mut (dyn AsyncRead + Send + Unpin),
    head: [u8; MAGIC_PREFIX_LEN],
    head_len: usize,
    state: CaptureState,
    buf: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureState {
    Peeking,
    Capturing,
    NotCandidate,
    TooLarge,
}

/// Outcome of streaming upload magic-header sniffing and bounded capture.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum CapturedUpload {
    /// Captured full payload of a candidate document container within [`MAX_EXTRACT_INPUT_BYTES`].
    Bytes(Vec<u8>),
    /// Matched a candidate document header but exceeded [`MAX_EXTRACT_INPUT_BYTES`].
    TooLarge,
    /// Stream did not match a ZIP or OLE2 document header.
    NotCandidate,
}

impl std::fmt::Debug for CapturedUpload {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bytes(bytes) => formatter.debug_tuple("Bytes").field(&bytes.len()).finish(),
            Self::TooLarge => formatter.write_str("TooLarge"),
            Self::NotCandidate => formatter.write_str("NotCandidate"),
        }
    }
}

impl<'a> CaptureReader<'a> {
    /// Wraps `inner` without allocating until a candidate document header is observed.
    pub(crate) fn new(inner: &'a mut (dyn AsyncRead + Send + Unpin)) -> Self {
        Self {
            inner,
            head: [0; MAGIC_PREFIX_LEN],
            head_len: 0,
            state: CaptureState::Peeking,
            buf: Vec::new(),
        }
    }

    /// Consumes the reader and classifies the observed upload payload.
    pub(crate) fn into_captured(self) -> CapturedUpload {
        match self.state {
            CaptureState::Capturing if !self.buf.is_empty() => CapturedUpload::Bytes(self.buf),
            CaptureState::Peeking if may_have_extractable_text(&self.head[..self.head_len]) => {
                CapturedUpload::Bytes(self.head[..self.head_len].to_vec())
            }
            CaptureState::TooLarge => CapturedUpload::TooLarge,
            _ => CapturedUpload::NotCandidate,
        }
    }

    fn observe(&mut self, mut chunk: &[u8]) {
        if matches!(
            self.state,
            CaptureState::NotCandidate | CaptureState::TooLarge
        ) || chunk.is_empty()
        {
            return;
        }
        if self.state == CaptureState::Peeking {
            let need = MAGIC_PREFIX_LEN.saturating_sub(self.head_len);
            let take = need.min(chunk.len());
            self.head[self.head_len..self.head_len + take].copy_from_slice(&chunk[..take]);
            self.head_len += take;
            chunk = &chunk[take..];
            if self.head_len < MAGIC_PREFIX_LEN {
                return;
            }
            if may_have_extractable_text(&self.head) {
                self.state = CaptureState::Capturing;
                self.buf.extend_from_slice(&self.head);
            } else {
                self.state = CaptureState::NotCandidate;
                return;
            }
        }
        if self.state == CaptureState::Capturing && !chunk.is_empty() {
            if self.buf.len().saturating_add(chunk.len()) <= MAX_EXTRACT_INPUT_BYTES {
                self.buf.extend_from_slice(chunk);
            } else {
                self.buf = Vec::new();
                self.state = CaptureState::TooLarge;
            }
        }
    }
}

impl AsyncRead for CaptureReader<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut *self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &poll {
            let filled = buf.filled();
            if filled.len() > before {
                self.observe(&filled[before..]);
            }
        }
        poll
    }
}
