//! Minimal zero-dependency bounded streaming XML reader for OOXML and HWPX parts.

use std::io::Read;

use super::normalize::TextCollector;

/// Size of each read chunk pulled from the underlying XML stream.
const READ_CHUNK: usize = 8 * 1024;
/// Maximum bytes kept for a single XML tag name before truncating safely.
const MAX_TAG_NAME: usize = 256;
/// Maximum bytes buffered for one XML character/entity reference (`&...;`).
const MAX_ENTITY_LEN: usize = 16;

/// Whether an XML start tag is open (`<tag>`) or self-closing (`<tag/>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TagKind {
    /// Opening tag that will be closed by a matching `</tag>`.
    Open,
    /// Self-closing empty element tag (`<tag/>`).
    SelfClosing,
}

/// Whether buffered character data should be emitted into the collector or discarded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextMode {
    Emit,
    Skip,
}

/// Callbacks driven by [`parse_xml`] for each XML construct encountered.
pub(crate) trait XmlHandler {
    /// Called on an opening tag (`<name ...>`) or empty tag (`<name .../>`).
    fn on_start(&mut self, name: &str, kind: TagKind, out: &mut TextCollector);
    /// Called on a closing tag (`</name>`).
    fn on_end(&mut self, name: &str, out: &mut TextCollector);
    /// Whether character data inside the current element should be collected.
    fn text_mode(&self) -> TextMode;
}

/// Returns the local part of an XML qualified name (after `:`, or the whole name).
pub(crate) fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

/// Bounded streaming byte source that deducts every byte read from a shared `budget`.
struct ByteSource<'a, R> {
    reader: R,
    budget: &'a mut u64,
    buf: [u8; READ_CHUNK],
    pos: usize,
    len: usize,
    eof: bool,
}

impl<'a, R: Read> ByteSource<'a, R> {
    fn new(reader: R, budget: &'a mut u64) -> Self {
        Self {
            reader,
            budget,
            buf: [0; READ_CHUNK],
            pos: 0,
            len: 0,
            eof: false,
        }
    }

    fn refill(&mut self) -> bool {
        if self.eof || *self.budget == 0 {
            self.eof = true;
            return false;
        }
        let max_read = usize::try_from(*self.budget)
            .unwrap_or(READ_CHUNK)
            .min(READ_CHUNK);
        match self.reader.read(&mut self.buf[..max_read]) {
            Ok(0) | Err(_) => {
                self.eof = true;
                false
            }
            Ok(read) => {
                *self.budget = self.budget.saturating_sub(u64::try_from(read).unwrap_or(0));
                self.pos = 0;
                self.len = read;
                true
            }
        }
    }

    fn next_byte(&mut self) -> Option<u8> {
        if self.pos >= self.len && !self.refill() {
            return None;
        }
        let byte = self.buf[self.pos];
        self.pos += 1;
        Some(byte)
    }

    fn peek_byte(&mut self) -> Option<u8> {
        if self.pos >= self.len && !self.refill() {
            return None;
        }
        Some(self.buf[self.pos])
    }
}

/// Streams XML from `reader`, deducting bytes from `budget` and forwarding text/tags to
/// `handler` until EOF, budget exhaustion, or `out.is_full()`.
pub(crate) fn parse_xml<R: Read, H: XmlHandler>(
    reader: R,
    budget: &mut u64,
    handler: &mut H,
    out: &mut TextCollector,
) {
    let mut src = ByteSource::new(reader, budget);
    let mut text_buf = Vec::with_capacity(256);
    while !out.is_full() {
        let Some(byte) = src.next_byte() else {
            flush_text(&mut text_buf, handler.text_mode(), out);
            break;
        };
        if byte == b'<' {
            flush_text(&mut text_buf, handler.text_mode(), out);
            if !handle_markup(&mut src, handler, out) {
                break;
            }
            continue;
        }
        if handler.text_mode() == TextMode::Emit {
            if byte == b'&' {
                flush_text(&mut text_buf, TextMode::Emit, out);
                if let Some(decoded) = read_entity(&mut src) {
                    out.push_char(decoded);
                }
            } else {
                text_buf.push(byte);
                if text_buf.len() >= 1024 {
                    flush_valid_utf8_prefix(&mut text_buf, out);
                }
            }
        }
    }
}

/// Flushes complete UTF-8 sequences from `buf`, keeping up to 3 trailing incomplete bytes.
fn flush_valid_utf8_prefix(buf: &mut Vec<u8>, out: &mut TextCollector) {
    let mut offset = 0;
    while offset < buf.len() {
        match std::str::from_utf8(&buf[offset..]) {
            Ok(valid) => {
                out.push_str(valid);
                buf.clear();
                return;
            }
            Err(error) => {
                let valid_len = error.valid_up_to();
                if valid_len > 0
                    && let Ok(valid) = std::str::from_utf8(&buf[offset..offset + valid_len])
                {
                    out.push_str(valid);
                }
                offset += valid_len;
                if let Some(bad_len) = error.error_len() {
                    offset += bad_len;
                } else {
                    let remaining = buf.len() - offset;
                    buf.copy_within(offset.., 0);
                    buf.truncate(remaining);
                    return;
                }
            }
        }
    }
    buf.clear();
}

/// Flushes all remaining bytes in `buf` at a tag boundary or EOF.
fn flush_text(buf: &mut Vec<u8>, mode: TextMode, out: &mut TextCollector) {
    if mode == TextMode::Skip || buf.is_empty() {
        buf.clear();
        return;
    }
    let decoded = String::from_utf8_lossy(buf);
    out.push_str(&decoded);
    buf.clear();
}

/// Parses one markup construct after `<`. Returns `false` on EOF.
fn handle_markup<R: Read, H: XmlHandler>(
    src: &mut ByteSource<'_, R>,
    handler: &mut H,
    out: &mut TextCollector,
) -> bool {
    let Some(first) = src.next_byte() else {
        return false;
    };
    match first {
        b'/' => handle_end_tag(src, handler, out),
        b'?' => skip_until_pair(src, b'?', b'>'),
        b'!' => handle_bang(src, handler, out),
        byte => handle_start_tag(src, byte, handler, out),
    }
}

fn handle_end_tag<R: Read, H: XmlHandler>(
    src: &mut ByteSource<'_, R>,
    handler: &mut H,
    out: &mut TextCollector,
) -> bool {
    let mut name = Vec::new();
    let mut saw_space = false;
    while let Some(byte) = src.next_byte() {
        if byte == b'>' {
            if let Ok(tag) = std::str::from_utf8(&name)
                && !tag.is_empty()
            {
                handler.on_end(tag, out);
            }
            return true;
        }
        if byte.is_ascii_whitespace() {
            saw_space = true;
        } else if !saw_space && name.len() < MAX_TAG_NAME {
            name.push(byte);
        }
    }
    false
}

fn handle_start_tag<R: Read, H: XmlHandler>(
    src: &mut ByteSource<'_, R>,
    first: u8,
    handler: &mut H,
    out: &mut TextCollector,
) -> bool {
    let mut name = Vec::new();
    let mut in_name = !first.is_ascii_whitespace() && first != b'/' && first != b'>';
    if in_name {
        name.push(first);
    }
    let mut last_non_ws = first;
    let mut quote: Option<u8> = None;
    if first == b'>' {
        return true;
    }
    while let Some(byte) = src.next_byte() {
        if let Some(q) = quote {
            if byte == q {
                quote = None;
            }
            continue;
        }
        if byte == b'>' {
            if let Ok(tag) = std::str::from_utf8(&name)
                && !tag.is_empty()
            {
                let kind = if last_non_ws == b'/' {
                    TagKind::SelfClosing
                } else {
                    TagKind::Open
                };
                handler.on_start(tag, kind, out);
            }
            return true;
        }
        if in_name {
            if byte.is_ascii_whitespace() || byte == b'/' {
                in_name = false;
            } else if name.len() < MAX_TAG_NAME {
                name.push(byte);
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
            last_non_ws = byte;
            continue;
        }
        if !byte.is_ascii_whitespace() {
            last_non_ws = byte;
        }
    }
    false
}

fn handle_bang<R: Read, H: XmlHandler>(
    src: &mut ByteSource<'_, R>,
    handler: &mut H,
    out: &mut TextCollector,
) -> bool {
    let Some(second) = src.next_byte() else {
        return false;
    };
    if second == b'-' {
        if src.peek_byte() == Some(b'-') {
            let _ = src.next_byte();
            return skip_comment(src);
        }
        return skip_declaration(src);
    }
    if second == b'[' {
        let mut prefix = [0_u8; 6];
        for slot in &mut prefix {
            let Some(byte) = src.next_byte() else {
                return false;
            };
            *slot = byte;
        }
        if &prefix == b"CDATA[" {
            return read_cdata(src, handler.text_mode(), out);
        }
    }
    skip_declaration(src)
}

fn read_cdata<R: Read>(
    src: &mut ByteSource<'_, R>,
    mode: TextMode,
    out: &mut TextCollector,
) -> bool {
    let mut buf = Vec::with_capacity(256);
    let mut brackets = 0_usize;
    while !out.is_full() {
        let Some(byte) = src.next_byte() else {
            flush_text(&mut buf, mode, out);
            return false;
        };
        if byte == b']' {
            brackets = brackets.saturating_add(1);
            if mode == TextMode::Emit && brackets >= 1024 {
                buf.extend(std::iter::repeat_n(b']', brackets - 2));
                flush_valid_utf8_prefix(&mut buf, out);
                brackets = 2;
            }
            continue;
        }
        if byte == b'>' && brackets >= 2 {
            if mode == TextMode::Emit {
                buf.extend(std::iter::repeat_n(b']', brackets - 2));
                flush_text(&mut buf, TextMode::Emit, out);
            }
            return true;
        }
        if mode == TextMode::Emit {
            buf.extend(std::iter::repeat_n(b']', brackets));
            buf.push(byte);
            if buf.len() >= 1024 {
                flush_valid_utf8_prefix(&mut buf, out);
            }
        }
        brackets = 0;
    }
    true
}

fn skip_comment<R: Read>(src: &mut ByteSource<'_, R>) -> bool {
    let mut dashes = 0_usize;
    while let Some(byte) = src.next_byte() {
        if byte == b'-' {
            dashes += 1;
        } else if byte == b'>' && dashes >= 2 {
            return true;
        } else {
            dashes = 0;
        }
    }
    false
}

fn skip_until_pair<R: Read>(src: &mut ByteSource<'_, R>, first: u8, second: u8) -> bool {
    let mut prev = 0_u8;
    while let Some(byte) = src.next_byte() {
        if prev == first && byte == second {
            return true;
        }
        prev = byte;
    }
    false
}

fn skip_declaration<R: Read>(src: &mut ByteSource<'_, R>) -> bool {
    let mut depth = 0_usize;
    let mut quote: Option<u8> = None;
    while let Some(byte) = src.next_byte() {
        if let Some(q) = quote {
            if byte == q {
                quote = None;
            }
            continue;
        }
        match byte {
            b'"' | b'\'' => quote = Some(byte),
            b'[' => depth = depth.saturating_add(1),
            b']' => depth = depth.saturating_sub(1),
            b'>' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// Decodes an XML entity reference after `&`. Returns `None` if malformed, unterminated,
/// or unrecognized.
fn read_entity<R: Read>(src: &mut ByteSource<'_, R>) -> Option<char> {
    let mut buf = [0_u8; MAX_ENTITY_LEN];
    let mut len = 0;
    let mut terminated = false;
    while let Some(byte) = src.peek_byte() {
        if byte == b';' {
            let _ = src.next_byte();
            terminated = true;
            break;
        }
        if byte == b'<' || byte == b'&' || byte.is_ascii_whitespace() || len >= MAX_ENTITY_LEN {
            return None;
        }
        buf[len] = byte;
        len += 1;
        let _ = src.next_byte();
    }
    if !terminated {
        return None;
    }
    let entity = std::str::from_utf8(&buf[..len]).ok()?;
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        numeric if numeric.starts_with("#x") || numeric.starts_with("#X") => {
            u32::from_str_radix(&numeric[2..], 16)
                .ok()
                .and_then(char::from_u32)
        }
        numeric if numeric.starts_with('#') => {
            numeric[1..].parse::<u32>().ok().and_then(char::from_u32)
        }
        _ => None,
    }
}
