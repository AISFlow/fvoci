//! Bounded UTF-8 text normalization and collection for extracted attachment content.

use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::{IsNormalized, UnicodeNormalization as _, is_nfc_quick};

use super::ExtractedText;

/// Maximum normalized UTF-8 bytes kept per extracted attachment (128 KiB).
pub const MAX_EXTRACTED_BYTES: usize = 128 * 1024;

/// Pending separator to emit before the next non-whitespace character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingGap {
    None,
    Space,
    Newline,
}

/// Accumulates normalized plain text up to a fixed UTF-8 byte limit of its NFC form.
///
/// Strips `NUL` and non-whitespace control characters, collapses runs of spaces and
/// newlines, trims leading and trailing whitespace, and stops cleanly on a UTF-8
/// character boundary once the limit is reached. The limit holds for the text in NFC:
/// decomposed letters (macOS NFD Hangul, three bytes a jamo) take the room of their
/// composed form, not of their parts.
#[derive(Debug)]
pub(crate) struct TextCollector {
    /// What is collected: in NFC up to `composed`, as pushed after it.
    buf: String,
    /// How many leading bytes of `buf` are known to be in NFC.
    composed: usize,
    limit: usize,
    gap: PendingGap,
    full: bool,
}

impl TextCollector {
    /// Creates an empty collector capped at `limit` UTF-8 bytes.
    pub(crate) fn with_limit(limit: usize) -> Self {
        Self {
            buf: String::new(),
            composed: 0,
            limit,
            gap: PendingGap::None,
            full: limit == 0,
        }
    }

    /// Creates an empty collector capped at [`MAX_EXTRACTED_BYTES`].
    pub(crate) fn new() -> Self {
        Self::with_limit(MAX_EXTRACTED_BYTES)
    }

    /// Whether no further non-whitespace characters can fit within the byte limit.
    pub(crate) const fn is_full(&self) -> bool {
        self.full
    }

    /// Records a word-separating space unless a newline is already pending.
    pub(crate) fn push_space(&mut self) {
        if !self.full && !self.buf.is_empty() && self.gap == PendingGap::None {
            self.gap = PendingGap::Space;
        }
    }

    /// Records a paragraph or line separator, superseding any pending space.
    pub(crate) fn push_newline(&mut self) {
        if !self.full && !self.buf.is_empty() {
            self.gap = PendingGap::Newline;
        }
    }

    /// Discards all collected text and resets the collector to empty.
    pub(crate) fn clear(&mut self) {
        self.buf.clear();
        self.composed = 0;
        self.gap = PendingGap::None;
        self.full = self.limit == 0;
    }

    /// Appends one decoded character, normalizing whitespace and control characters.
    pub(crate) fn push_char(&mut self, ch: char) {
        if self.full {
            return;
        }
        match ch {
            '\0' => {}
            '\r' | '\n' => self.push_newline(),
            '\t' | ' ' | '\u{00A0}' | '\u{3000}' => self.push_space(),
            c if c.is_whitespace() => self.push_space(),
            c if c.is_control() => {}
            c => {
                let sep = match self.gap {
                    PendingGap::None => None,
                    PendingGap::Space => Some(' '),
                    PendingGap::Newline => Some('\n'),
                };
                let needed = sep.map_or(0, char::len_utf8) + c.len_utf8();
                if self.buf.len().saturating_add(needed) > self.limit {
                    self.compose();
                    if self.buf.len().saturating_add(needed) > self.limit {
                        if sep.is_none() && self.compose_onto_last(c) {
                            return;
                        }
                        self.full = true;
                        return;
                    }
                }
                if let Some(sep_char) = sep {
                    self.buf.push(sep_char);
                }
                self.gap = PendingGap::None;
                self.buf.push(c);
            }
        }
    }

    /// Appends every character of `text`, stopping early if the byte limit is reached.
    pub(crate) fn push_str(&mut self, text: &str) {
        for ch in text.chars() {
            if self.full {
                break;
            }
            self.push_char(ch);
        }
    }

    /// Rewrites what was pushed since the last time in NFC: decomposed letters compose
    /// to fewer bytes, while a few characters (U+0958 and the other composition
    /// exclusions) take more. Called when the limit is reached; the room left shrinks by
    /// a third or more each time (NFC is at most three times shorter: a Hangul syllable
    /// of three jamo), so a text calls this a bounded number of times.
    fn compose(&mut self) {
        let pushed = &self.buf[self.composed..];
        let joins_composed = pushed
            .chars()
            .next()
            .is_some_and(|first| canonical_combining_class(first) != 0);
        if joins_composed || is_nfc_quick(pushed.chars()) != IsNormalized::Yes {
            self.buf = self.buf.nfc().collect();
        }
        // Otherwise nothing pushed composes, with itself or with the letters before it.
        self.composed = self.buf.len();
    }

    /// Appends `c` to a collector with no room for it as it is, if it composes with the
    /// letter at the end into one that fits: a jamo or a mark the limit would part from
    /// its letter. Returns whether it did.
    fn compose_onto_last(&mut self, c: char) -> bool {
        if is_nfc_quick(std::iter::once(c)) == IsNormalized::Yes {
            return false;
        }
        let start = self
            .buf
            .char_indices()
            .rev()
            .find(|&(_, ch)| canonical_combining_class(ch) == 0)
            .map_or(0, |(index, _)| index);
        let mut last = self.buf[start..].to_owned();
        last.push(c);
        let last: String = last.nfc().collect();
        if start.saturating_add(last.len()) > self.limit {
            return false;
        }
        self.buf.truncate(start);
        self.buf.push_str(&last);
        self.composed = self.composed.min(start);
        self.gap = PendingGap::None;
        true
    }

    /// Finishes collection and returns the text in NFC, bounded to the limit on a
    /// character boundary, and whether anything was left out: a push that found no
    /// room, or the end of a text NFC made longer than the limit.
    pub(crate) fn finish(self) -> ExtractedText {
        let mut text: String = self.buf.nfc().collect();
        let cut = text.len() > self.limit;
        if cut {
            text.truncate(text.floor_char_boundary(self.limit));
        }
        ExtractedText {
            text,
            truncated: self.full || cut,
        }
    }
}

/// Decodes one little-endian UTF-16 code unit starting at `index` in `pairs`, handling
/// surrogate pairs without allocating an intermediate `Vec<u16>`.
///
/// Returns `(Option<char>, consumed_units)`. Unpaired surrogates return `(None, 1)`.
pub(crate) fn decode_utf16le_at(pairs: &[[u8; 2]], index: usize) -> (Option<char>, usize) {
    let Some(&first) = pairs.get(index) else {
        return (None, 0);
    };
    let unit = u16::from_le_bytes(first);
    if (0xD800..=0xDBFF).contains(&unit) {
        if let Some(&second) = pairs.get(index.saturating_add(1)) {
            let low = u16::from_le_bytes(second);
            if (0xDC00..=0xDFFF).contains(&low) {
                let high_bits = u32::from(unit - 0xD800) << 10;
                let low_bits = u32::from(low - 0xDC00);
                return (char::from_u32(0x1_0000 + high_bits + low_bits), 2);
            }
        }
        return (None, 1);
    }
    if (0xDC00..=0xDFFF).contains(&unit) {
        return (None, 1);
    }
    (char::from_u32(u32::from(unit)), 1)
}
