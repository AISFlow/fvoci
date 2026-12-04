//! Bounded, attribute-aware strict streaming XML parser for structured document extraction.
//!
//! Unlike [`super::xml`] (which fails open for search indexing), this parser enforces
//! strict well-formedness (balanced tags, valid UTF-8, bounded nesting) and explicitly
//! distinguishes decompression-budget exhaustion from corrupt XML so callers can refuse
//! hostile or broken documents with `422` Problem Details.

use std::io::Read;

use super::document::ExtractDocumentError;
use super::xml::{TagKind, TextMode, local_name};

/// Size of each read chunk pulled from the underlying XML stream.
const READ_CHUNK: usize = 8 * 1024;
/// Maximum bytes kept for a single XML tag or attribute name.
const MAX_NAME_LEN: usize = 256;
/// Maximum attributes collected per start tag (excess attributes are skipped cleanly).
const MAX_ATTRS_PER_TAG: usize = 64;
/// Maximum bytes kept for a single attribute value before truncating safely.
const MAX_ATTR_VALUE: usize = 1024;
/// Maximum bytes buffered for one XML entity or numeric character reference (`&...;`).
const MAX_ENTITY_LEN: usize = 16;
/// Maximum nested element depth allowed before refusing an XML document.
const MAX_XML_DEPTH: usize = 256;

/// One decoded XML attribute on a start tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct XmlAttr {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) truncated: bool,
}

/// Finds the first attribute whose local name equals `local`.
pub(crate) fn attr_value<'a>(attrs: &'a [XmlAttr], local: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|attr| local_name(&attr.name) == local)
        .map(|attr| attr.value.as_str())
}

/// Failure reason reported by [`parse_xml_strict`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum XmlStrictError {
    /// Underlying reader returned an I/O or decompression error.
    Io,
    /// Decompressed stream exceeded the shared byte budget.
    BudgetExhausted,
    /// XML syntax was malformed, truncated, unbalanced, invalid UTF-8, or too deep.
    Malformed,
    /// Handler aborted parsing with a structured extraction error.
    Handler(ExtractDocumentError),
}

impl From<XmlStrictError> for ExtractDocumentError {
    fn from(error: XmlStrictError) -> Self {
        match error {
            XmlStrictError::Io | XmlStrictError::Malformed => Self::Corrupt,
            XmlStrictError::BudgetExhausted => Self::LimitsExceeded,
            XmlStrictError::Handler(inner) => inner,
        }
    }
}

/// Callbacks driven by [`parse_xml_strict`] for each XML construct encountered.
pub(crate) trait StructuredXmlHandler {
    /// Called on an opening tag (`<name ...>`) or empty tag (`<name .../>`).
    fn on_start(
        &mut self,
        name: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<(), ExtractDocumentError>;

    /// Called on a closing tag (`</name>`).
    fn on_end(&mut self, name: &str) -> Result<(), ExtractDocumentError>;

    /// Called with decoded UTF-8 character data when [`Self::text_mode`] is [`TextMode::Emit`].
    fn on_text(&mut self, text: &str) -> Result<(), ExtractDocumentError>;

    /// Whether character data inside the current element should be decoded and forwarded.
    fn text_mode(&self) -> TextMode;
}

/// Bounded streaming byte source that distinguishes clean EOF, budget exhaustion, and I/O errors.
struct StrictByteSource<'a, R> {
    reader: R,
    budget: &'a mut u64,
    buf: [u8; READ_CHUNK],
    pos: usize,
    len: usize,
    eof: bool,
}

impl<'a, R: Read> StrictByteSource<'a, R> {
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

    fn refill(&mut self) -> Result<bool, XmlStrictError> {
        if self.eof {
            return Ok(false);
        }
        if *self.budget == 0 {
            let mut probe = [0_u8; 1];
            return match self.reader.read(&mut probe) {
                Ok(0) => {
                    self.eof = true;
                    Ok(false)
                }
                Ok(_) => Err(XmlStrictError::BudgetExhausted),
                Err(_) => Err(XmlStrictError::Io),
            };
        }
        let max_read = usize::try_from(*self.budget)
            .unwrap_or(READ_CHUNK)
            .min(READ_CHUNK);
        match self.reader.read(&mut self.buf[..max_read]) {
            Ok(0) => {
                self.eof = true;
                Ok(false)
            }
            Ok(read) => {
                *self.budget = self.budget.saturating_sub(u64::try_from(read).unwrap_or(0));
                self.pos = 0;
                self.len = read;
                Ok(true)
            }
            Err(_) => Err(XmlStrictError::Io),
        }
    }

    fn next_byte(&mut self) -> Result<Option<u8>, XmlStrictError> {
        if self.pos >= self.len && !self.refill()? {
            return Ok(None);
        }
        let byte = self.buf[self.pos];
        self.pos += 1;
        Ok(Some(byte))
    }

    fn peek_byte(&mut self) -> Result<Option<u8>, XmlStrictError> {
        if self.pos >= self.len && !self.refill()? {
            return Ok(None);
        }
        Ok(Some(self.buf[self.pos]))
    }
}

/// Streams XML strictly from `reader`, deducting bytes from `budget`, verifying balanced
/// tags and valid UTF-8, and forwarding events to `handler`.
pub(crate) fn parse_xml_strict<R: Read, H: StructuredXmlHandler>(
    reader: R,
    budget: &mut u64,
    handler: &mut H,
) -> Result<(), XmlStrictError> {
    let mut src = StrictByteSource::new(reader, budget);
    skip_utf8_bom(&mut src)?;

    let mut stack: Vec<String> = Vec::new();
    let mut attrs: Vec<XmlAttr> = Vec::new();
    let mut text_buf: Vec<u8> = Vec::with_capacity(256);
    let mut saw_root = false;

    while let Some(byte) = src.next_byte()? {
        if byte == b'<' {
            flush_text_strict(&mut text_buf, handler)?;
            handle_markup(&mut src, &mut stack, &mut attrs, &mut saw_root, handler)?;
            continue;
        }
        if handler.text_mode() == TextMode::Emit {
            if byte == b'&' {
                flush_text_strict(&mut text_buf, handler)?;
                let decoded = read_entity_strict(&mut src)?;
                let mut ch_buf = [0_u8; 4];
                handler
                    .on_text(decoded.encode_utf8(&mut ch_buf))
                    .map_err(XmlStrictError::Handler)?;
            } else {
                text_buf.push(byte);
                if text_buf.len() >= 1024 {
                    flush_valid_utf8_prefix_strict(&mut text_buf, handler)?;
                }
            }
        } else if (!saw_root || stack.is_empty()) && !byte.is_ascii_whitespace() {
            return Err(XmlStrictError::Malformed);
        }
    }

    flush_text_strict(&mut text_buf, handler)?;
    if !saw_root || !stack.is_empty() {
        return Err(XmlStrictError::Malformed);
    }
    Ok(())
}

/// Skips an optional UTF-8 BOM (`EF BB BF`) at the start of an XML stream.
fn skip_utf8_bom<R: Read>(src: &mut StrictByteSource<'_, R>) -> Result<(), XmlStrictError> {
    if src.peek_byte()? != Some(0xEF) {
        return Ok(());
    }
    let _ = src.next_byte()?;
    if src.next_byte()? != Some(0xBB) || src.next_byte()? != Some(0xBF) {
        return Err(XmlStrictError::Malformed);
    }
    Ok(())
}

fn flush_valid_utf8_prefix_strict<H: StructuredXmlHandler>(
    buf: &mut Vec<u8>,
    handler: &mut H,
) -> Result<(), XmlStrictError> {
    match std::str::from_utf8(buf) {
        Ok(valid) => {
            if handler.text_mode() == TextMode::Emit && !valid.is_empty() {
                handler.on_text(valid).map_err(XmlStrictError::Handler)?;
            }
            buf.clear();
            Ok(())
        }
        Err(error) => {
            if error.error_len().is_some() {
                return Err(XmlStrictError::Malformed);
            }
            let valid_len = error.valid_up_to();
            if valid_len > 0 && handler.text_mode() == TextMode::Emit {
                let valid = std::str::from_utf8(&buf[..valid_len])
                    .map_err(|_| XmlStrictError::Malformed)?;
                handler.on_text(valid).map_err(XmlStrictError::Handler)?;
            }
            let remaining = buf.len() - valid_len;
            buf.copy_within(valid_len.., 0);
            buf.truncate(remaining);
            Ok(())
        }
    }
}

fn flush_text_strict<H: StructuredXmlHandler>(
    buf: &mut Vec<u8>,
    handler: &mut H,
) -> Result<(), XmlStrictError> {
    if buf.is_empty() {
        return Ok(());
    }
    let valid = std::str::from_utf8(buf).map_err(|_| XmlStrictError::Malformed)?;
    if handler.text_mode() == TextMode::Emit {
        handler.on_text(valid).map_err(XmlStrictError::Handler)?;
    }
    buf.clear();
    Ok(())
}

fn handle_markup<R: Read, H: StructuredXmlHandler>(
    src: &mut StrictByteSource<'_, R>,
    stack: &mut Vec<String>,
    attrs: &mut Vec<XmlAttr>,
    saw_root: &mut bool,
    handler: &mut H,
) -> Result<(), XmlStrictError> {
    let first = src.next_byte()?.ok_or(XmlStrictError::Malformed)?;
    match first {
        b'/' => handle_end_tag(src, stack, handler),
        b'?' => skip_until_pair_strict(src, b'?', b'>'),
        b'!' => handle_bang_strict(src, handler),
        byte => handle_start_tag(src, byte, stack, attrs, saw_root, handler),
    }
}

fn handle_end_tag<R: Read, H: StructuredXmlHandler>(
    src: &mut StrictByteSource<'_, R>,
    stack: &mut Vec<String>,
    handler: &mut H,
) -> Result<(), XmlStrictError> {
    let mut name = Vec::new();
    let mut saw_space = false;
    while let Some(byte) = src.next_byte()? {
        if byte == b'>' {
            let tag = std::str::from_utf8(&name).map_err(|_| XmlStrictError::Malformed)?;
            if tag.is_empty() {
                return Err(XmlStrictError::Malformed);
            }
            let opened = stack.pop().ok_or(XmlStrictError::Malformed)?;
            if opened != tag {
                return Err(XmlStrictError::Malformed);
            }
            handler.on_end(tag).map_err(XmlStrictError::Handler)?;
            return Ok(());
        }
        if byte.is_ascii_whitespace() {
            saw_space = true;
        } else if saw_space {
            return Err(XmlStrictError::Malformed);
        } else {
            if name.len() >= MAX_NAME_LEN {
                return Err(XmlStrictError::Malformed);
            }
            name.push(byte);
        }
    }
    Err(XmlStrictError::Malformed)
}

fn handle_start_tag<R: Read, H: StructuredXmlHandler>(
    src: &mut StrictByteSource<'_, R>,
    first: u8,
    stack: &mut Vec<String>,
    attrs: &mut Vec<XmlAttr>,
    saw_root: &mut bool,
    handler: &mut H,
) -> Result<(), XmlStrictError> {
    if first.is_ascii_whitespace() || first == b'/' || first == b'>' || first == b'<' {
        return Err(XmlStrictError::Malformed);
    }
    let mut name = vec![first];
    let mut ended_with = None;
    while let Some(byte) = src.next_byte()? {
        if byte.is_ascii_whitespace() || byte == b'/' || byte == b'>' {
            ended_with = Some(byte);
            break;
        }
        if byte == b'<' || name.len() >= MAX_NAME_LEN {
            return Err(XmlStrictError::Malformed);
        }
        name.push(byte);
    }
    let stop = ended_with.ok_or(XmlStrictError::Malformed)?;
    let tag = std::str::from_utf8(&name)
        .map_err(|_| XmlStrictError::Malformed)?
        .to_owned();
    attrs.clear();

    let kind = match stop {
        b'>' => TagKind::Open,
        b'/' => {
            if src.next_byte()? != Some(b'>') {
                return Err(XmlStrictError::Malformed);
            }
            TagKind::SelfClosing
        }
        _ => read_attributes_strict(src, attrs)?,
    };

    if *saw_root && stack.is_empty() {
        return Err(XmlStrictError::Malformed);
    }
    *saw_root = true;
    if kind == TagKind::Open {
        if stack.len() >= MAX_XML_DEPTH {
            return Err(XmlStrictError::Malformed);
        }
        stack.push(tag.clone());
    }
    handler
        .on_start(&tag, attrs, kind)
        .map_err(XmlStrictError::Handler)
}

fn read_attributes_strict<R: Read>(
    src: &mut StrictByteSource<'_, R>,
    attrs: &mut Vec<XmlAttr>,
) -> Result<TagKind, XmlStrictError> {
    loop {
        let byte = skip_ws_strict(src)?.ok_or(XmlStrictError::Malformed)?;
        if byte == b'>' {
            return Ok(TagKind::Open);
        }
        if byte == b'/' {
            if src.next_byte()? != Some(b'>') {
                return Err(XmlStrictError::Malformed);
            }
            return Ok(TagKind::SelfClosing);
        }
        let attr_name = read_attr_name(src, byte)?;
        let eq = skip_ws_strict(src)?;
        if eq != Some(b'=') {
            return Err(XmlStrictError::Malformed);
        }
        let quote = skip_ws_strict(src)?;
        if quote != Some(b'"') && quote != Some(b'\'') {
            return Err(XmlStrictError::Malformed);
        }
        let (value, truncated) = read_attr_value(src, quote.unwrap_or(b'"'))?;
        if attrs.len() < MAX_ATTRS_PER_TAG {
            attrs.push(XmlAttr {
                name: attr_name,
                value,
                truncated,
            });
        }
    }
}

fn skip_ws_strict<R: Read>(
    src: &mut StrictByteSource<'_, R>,
) -> Result<Option<u8>, XmlStrictError> {
    while let Some(byte) = src.next_byte()? {
        if !byte.is_ascii_whitespace() {
            return Ok(Some(byte));
        }
    }
    Ok(None)
}

fn read_attr_name<R: Read>(
    src: &mut StrictByteSource<'_, R>,
    first: u8,
) -> Result<String, XmlStrictError> {
    if first == b'=' || first == b'<' || first == b'"' || first == b'\'' {
        return Err(XmlStrictError::Malformed);
    }
    let mut name = vec![first];
    while let Some(byte) = src.peek_byte()? {
        if byte.is_ascii_whitespace() || byte == b'=' {
            break;
        }
        if byte == b'<' || byte == b'>' || byte == b'/' || name.len() >= MAX_NAME_LEN {
            return Err(XmlStrictError::Malformed);
        }
        let _ = src.next_byte()?;
        name.push(byte);
    }
    String::from_utf8(name).map_err(|_| XmlStrictError::Malformed)
}

fn read_attr_value<R: Read>(
    src: &mut StrictByteSource<'_, R>,
    quote: u8,
) -> Result<(String, bool), XmlStrictError> {
    let mut raw = Vec::new();
    let mut truncated = false;
    while let Some(byte) = src.next_byte()? {
        if byte == quote {
            return match String::from_utf8(raw) {
                Ok(text) => Ok((text, truncated)),
                Err(err) if truncated && err.utf8_error().error_len().is_none() => {
                    let valid_up_to = err.utf8_error().valid_up_to();
                    let mut bytes = err.into_bytes();
                    bytes.truncate(valid_up_to);
                    let text = String::from_utf8(bytes).map_err(|_| XmlStrictError::Malformed)?;
                    Ok((text, true))
                }
                Err(_) => Err(XmlStrictError::Malformed),
            };
        }
        if byte == b'&' {
            let decoded = read_entity_strict(src)?;
            let mut ch_buf = [0_u8; 4];
            let bytes = decoded.encode_utf8(&mut ch_buf).as_bytes();
            if raw.len().saturating_add(bytes.len()) <= MAX_ATTR_VALUE {
                raw.extend_from_slice(bytes);
            } else {
                truncated = true;
            }
        } else if raw.len() < MAX_ATTR_VALUE {
            raw.push(byte);
        } else {
            truncated = true;
        }
    }
    Err(XmlStrictError::Malformed)
}

fn handle_bang_strict<R: Read, H: StructuredXmlHandler>(
    src: &mut StrictByteSource<'_, R>,
    handler: &mut H,
) -> Result<(), XmlStrictError> {
    let second = src.next_byte()?.ok_or(XmlStrictError::Malformed)?;
    if second == b'-' {
        if src.peek_byte()? == Some(b'-') {
            let _ = src.next_byte()?;
            return skip_comment_strict(src);
        }
        return skip_declaration_strict(src);
    }
    if second == b'[' {
        let mut prefix = [0_u8; 6];
        for slot in &mut prefix {
            *slot = src.next_byte()?.ok_or(XmlStrictError::Malformed)?;
        }
        if &prefix == b"CDATA[" {
            return read_cdata_strict(src, handler);
        }
    }
    skip_declaration_strict(src)
}

fn read_cdata_strict<R: Read, H: StructuredXmlHandler>(
    src: &mut StrictByteSource<'_, R>,
    handler: &mut H,
) -> Result<(), XmlStrictError> {
    let mut buf = Vec::with_capacity(256);
    let mut brackets = 0_usize;
    let emit = handler.text_mode() == TextMode::Emit;
    while let Some(byte) = src.next_byte()? {
        if byte == b']' {
            brackets = brackets.saturating_add(1);
            if emit && brackets >= 1024 {
                buf.extend(std::iter::repeat_n(b']', brackets - 2));
                flush_valid_utf8_prefix_strict(&mut buf, handler)?;
                brackets = 2;
            }
            continue;
        }
        if byte == b'>' && brackets >= 2 {
            if emit {
                buf.extend(std::iter::repeat_n(b']', brackets - 2));
                flush_text_strict(&mut buf, handler)?;
            }
            return Ok(());
        }
        if emit {
            buf.extend(std::iter::repeat_n(b']', brackets));
            buf.push(byte);
            if buf.len() >= 1024 {
                flush_valid_utf8_prefix_strict(&mut buf, handler)?;
            }
        }
        brackets = 0;
    }
    Err(XmlStrictError::Malformed)
}

fn skip_comment_strict<R: Read>(src: &mut StrictByteSource<'_, R>) -> Result<(), XmlStrictError> {
    let mut dashes = 0_usize;
    while let Some(byte) = src.next_byte()? {
        if byte == b'-' {
            dashes += 1;
        } else if byte == b'>' && dashes >= 2 {
            return Ok(());
        } else {
            dashes = 0;
        }
    }
    Err(XmlStrictError::Malformed)
}

fn skip_until_pair_strict<R: Read>(
    src: &mut StrictByteSource<'_, R>,
    first: u8,
    second: u8,
) -> Result<(), XmlStrictError> {
    let mut prev = 0_u8;
    while let Some(byte) = src.next_byte()? {
        if prev == first && byte == second {
            return Ok(());
        }
        prev = byte;
    }
    Err(XmlStrictError::Malformed)
}

fn skip_declaration_strict<R: Read>(
    src: &mut StrictByteSource<'_, R>,
) -> Result<(), XmlStrictError> {
    let mut depth = 0_usize;
    let mut quote: Option<u8> = None;
    while let Some(byte) = src.next_byte()? {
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
            b'>' if depth == 0 => return Ok(()),
            _ => {}
        }
    }
    Err(XmlStrictError::Malformed)
}

fn read_entity_strict<R: Read>(src: &mut StrictByteSource<'_, R>) -> Result<char, XmlStrictError> {
    let mut buf = [0_u8; MAX_ENTITY_LEN];
    let mut len = 0;
    let mut terminated = false;
    while let Some(byte) = src.next_byte()? {
        if byte == b';' {
            terminated = true;
            break;
        }
        if byte == b'<' || byte == b'&' || byte.is_ascii_whitespace() || len >= MAX_ENTITY_LEN {
            return Err(XmlStrictError::Malformed);
        }
        buf[len] = byte;
        len += 1;
    }
    if !terminated {
        return Err(XmlStrictError::Malformed);
    }
    let entity = std::str::from_utf8(&buf[..len]).map_err(|_| XmlStrictError::Malformed)?;
    match entity {
        "amp" => Ok('&'),
        "lt" => Ok('<'),
        "gt" => Ok('>'),
        "quot" => Ok('"'),
        "apos" => Ok('\''),
        numeric if numeric.starts_with("#x") || numeric.starts_with("#X") => {
            u32::from_str_radix(&numeric[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .ok_or(XmlStrictError::Malformed)
        }
        numeric if numeric.starts_with('#') => numeric[1..]
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .ok_or(XmlStrictError::Malformed),
        _ => Ok(' '),
    }
}
