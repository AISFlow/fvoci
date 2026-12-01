//! One item of a lib0 v1 update, written straight into the bytes of its client's
//! chunk: its header, its neighbour or parent, and an attribute value as `Any`.

use serde_json::Value;
use yrs::encoding::write::Write as _;
use yrs::updates::encoder::Encoder;
use yrs::{Any, ClientID, ID, Number};

use crate::FIELD;
use crate::build::any_of;
use crate::reading::Holds;

/// lib0 v1 item header flags and content kind tags matching `yrs::block`.
pub(super) const HAS_RIGHT_ORIGIN: u8 = 0x40;
pub(super) const HAS_PARENT_SUB: u8 = 0x20;
pub(super) const CONTENT_STRING: u8 = 4;
pub(super) const CONTENT_FORMAT: u8 = 6;
pub(super) const CONTENT_TYPE: u8 = 7;
pub(super) const CONTENT_ANY: u8 = 8;
pub(super) const TYPE_XML_ELEMENT: u8 = 3;
pub(super) const TYPE_XML_TEXT: u8 = 6;

/// Reference to an item already emitted into an earlier or current client chunk.
#[derive(Debug, Clone, Copy)]
pub(super) struct EmittedRef {
    pub(super) id: ID,
    pub(super) client_idx: u16,
    pub(super) piece_idx: u32,
}

/// Parent target of an item emitted with `right == None`.
#[derive(Debug, Clone, Copy)]
pub(super) enum ParentRef {
    Root,
    Item(EmittedRef),
}

/// Metadata for one wire item emitted into the active [`super::ClientChunk`].
#[derive(Debug, Clone, Copy)]
pub(super) struct ItemSpec<'a> {
    pub(super) parent: ParentRef,
    pub(super) right: Option<EmittedRef>,
    pub(super) member: Option<&'a str>,
    pub(super) clock_len: u32,
    pub(super) content_kind: u8,
    pub(super) holds: Holds,
    pub(super) utf8_len: u32,
    pub(super) has_non_bmp: bool,
}

/// Zero-overhead lib0 v1 byte buffer implementing `yrs`'s [`Encoder`] directly onto a
/// single contiguous `Vec<u8>` so item byte lengths can be measured with `buf.len()`.
pub(super) struct ChunkEncoder(Vec<u8>);

impl ChunkEncoder {
    pub(super) fn with_capacity(cap: usize) -> Self {
        Self(Vec::with_capacity(cap))
    }

    #[inline]
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    #[inline]
    pub(super) fn as_slice(&self) -> &[u8] {
        &self.0
    }

    #[inline]
    fn write_id(&mut self, id: &ID) {
        self.write_var(id.client.get());
        self.write_var(id.clock);
    }
}

impl yrs::encoding::write::Write for ChunkEncoder {
    #[inline]
    fn write_all(&mut self, buf: &[u8]) {
        self.0.extend_from_slice(buf);
    }

    #[inline]
    fn write_u8(&mut self, value: u8) {
        self.0.push(value);
    }
}

impl Encoder for ChunkEncoder {
    #[inline]
    fn to_vec(self) -> Vec<u8> {
        self.0
    }

    #[inline]
    fn reset_ds_cur_val(&mut self) {}

    #[inline]
    fn write_ds_clock(&mut self, clock: u32) {
        self.write_var(clock);
    }

    #[inline]
    fn write_ds_len(&mut self, len: u32) {
        self.write_var(len);
    }

    #[inline]
    fn write_left_id(&mut self, id: &ID) {
        self.write_id(id);
    }

    #[inline]
    fn write_right_id(&mut self, id: &ID) {
        self.write_id(id);
    }

    #[inline]
    fn write_client(&mut self, client: ClientID) {
        self.write_var(client.get());
    }

    #[inline]
    fn write_info(&mut self, info: u8) {
        self.write_u8(info);
    }

    #[inline]
    fn write_parent_info(&mut self, is_y_key: bool) {
        self.write_var(u32::from(is_y_key));
    }

    #[inline]
    fn write_type_ref(&mut self, info: u8) {
        self.write_u8(info);
    }

    #[inline]
    fn write_len(&mut self, len: u32) {
        self.write_var(len);
    }

    #[inline]
    fn write_any(&mut self, any: &Any) {
        any.encode(self);
    }

    fn write_json(&mut self, any: &Any) {
        let mut buf = String::new();
        any.to_json(&mut buf);
        self.write_string(buf.as_str());
    }

    #[inline]
    fn write_key(&mut self, key: &str) {
        self.write_string(key);
    }
}

/// Encodes one lib0 v1 item directly into `enc` and returns the exact wire bytes written.
pub(super) fn write_wire_item(
    enc: &mut ChunkEncoder,
    spec: &ItemSpec<'_>,
    write_content: impl FnOnce(&mut ChunkEncoder),
) -> usize {
    let start = enc.len();
    let mut info = spec.content_kind;
    if spec.right.is_some() {
        info |= HAS_RIGHT_ORIGIN;
    }
    if spec.member.is_some() {
        info |= HAS_PARENT_SUB;
    }
    enc.write_info(info);
    if let Some(right_ref) = spec.right {
        enc.write_right_id(&right_ref.id);
    } else {
        match spec.parent {
            ParentRef::Root => {
                enc.write_parent_info(true);
                enc.write_string(FIELD);
            }
            ParentRef::Item(parent_ref) => {
                enc.write_parent_info(false);
                enc.write_left_id(&parent_ref.id);
            }
        }
        if let Some(key) = spec.member {
            enc.write_string(key);
        }
    }
    write_content(enc);
    enc.len() - start
}

/// Encodes a JSON attribute value directly in lib0 Any wire format without heap-allocating
/// an intermediate [`Any`] for primitives (`Null`, `Bool`, `Number`, `String`). Returns
/// `true` if `value` is complex or outside 53-bit integer bounds and needs post-decode
/// verification (`scan` / canonical re-encoding).
pub(super) fn encode_value_as_any(enc: &mut ChunkEncoder, value: &Value) -> bool {
    match value {
        Value::Null => {
            enc.write_u8(126);
            false
        }
        Value::Bool(truth) => {
            enc.write_u8(if *truth { 120 } else { 121 });
            false
        }
        Value::String(text) => {
            enc.write_u8(119);
            enc.write_string(text);
            false
        }
        Value::Number(number) => {
            let num = number.as_i64().map_or_else(
                || Number::try_i64(number.as_f64().unwrap_or(f64::NAN)),
                Number::Int,
            );
            Any::Number(num).encode(enc);
            matches!(
                num,
                Number::Int(n)
                    if !(Number::I64_MIN_SAFE_INTEGER..=Number::I64_MAX_SAFE_INTEGER).contains(&n)
            )
        }
        Value::Array(_) | Value::Object(_) => {
            any_of(value).encode(enc);
            true
        }
    }
}
