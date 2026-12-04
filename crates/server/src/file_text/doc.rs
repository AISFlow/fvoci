//! Pure-Rust Word 97-2003 (`.doc` MS-DOC) text extractor via FIB and `Clx` Piece Table.

use super::cfb::{Cfb, read_u16_le, read_u32_le};
use super::normalize::{TextCollector, decode_utf16le_at};

/// Word 97-2003 FIB magic identifier (`wIdent`).
const FIB_WORD_97: u16 = 0xA5EC;
/// `FibBase` flag bit 8 (`0x0100`): document is encrypted.
const FIB_FLAG_ENCRYPTED: u16 = 1 << 8;
/// `FibBase` flag bit 9 (`0x0200`): table stream is `1Table` when set, `0Table` when clear.
const FIB_FLAG_WHICH_TBL_STM: u16 = 1 << 9;
/// Index of `(fcClx, lcbClx)` in `FibRgFcLcb97` (offset `0x01A2` when `csw=14, cslw=22`).
const FIB_CLX_PAIR_INDEX: usize = 33;
/// `Clx` tag for a `Prc` (piece property modifier) entry preceding `Pcdt`.
const CLXT_PRC: u8 = 0x01;
/// `Clx` tag for `Pcdt` (piece descriptor table).
const CLXT_PCDT: u8 = 0x02;
/// Maximum `Prc` entries skipped before treating `Clx` as corrupt.
const MAX_PRC_ENTRIES: usize = 4_096;
/// Bit 30 of `FcCompressed.fc`: text is compressed 1-byte CP1252 when set, UTF-16LE when clear.
const FC_COMPRESSED_BIT: u32 = 1 << 30;
/// Low 30 bits of `FcCompressed.fc`.
const FC_OFFSET_MASK: u32 = 0x3FFF_FFFF;
/// Maximum nested Word field codes (`0x13`..`0x15`) tracked per document.
const MAX_FIELD_DEPTH: usize = 64;

/// Windows-1252 mapping for bytes `0x80..=0x9F`.
const CP1252_80_9F: [Option<char>; 32] = [
    Some('\u{20AC}'),
    None,
    Some('\u{201A}'),
    Some('\u{0192}'),
    Some('\u{201E}'),
    Some('\u{2026}'),
    Some('\u{2020}'),
    Some('\u{2021}'),
    Some('\u{02C6}'),
    Some('\u{2030}'),
    Some('\u{0160}'),
    Some('\u{2039}'),
    Some('\u{0152}'),
    None,
    Some('\u{017D}'),
    None,
    None,
    Some('\u{2018}'),
    Some('\u{2019}'),
    Some('\u{201C}'),
    Some('\u{201D}'),
    Some('\u{2022}'),
    Some('\u{2013}'),
    Some('\u{2014}'),
    Some('\u{02DC}'),
    Some('\u{2122}'),
    Some('\u{0161}'),
    Some('\u{203A}'),
    Some('\u{0153}'),
    None,
    Some('\u{017E}'),
    Some('\u{0178}'),
];

/// Parsed FIB metadata needed to locate and bound the Word piece table.
struct FibInfo {
    table_stream: &'static str,
    fc_clx: usize,
    lcb_clx: usize,
    total_ccp: u32,
}

/// Detects and extracts text from a Word 97-2003 `.doc` compound file.
///
/// Returns `true` if `cfb` is a `.doc` file (even if encrypted or empty), or `false`
/// otherwise.
pub(crate) fn extract_doc(cfb: &Cfb<'_>, budget: &mut u64, out: &mut TextCollector) -> bool {
    let Some(wd_idx) = cfb.root_stream("WordDocument") else {
        return false;
    };
    let Some(word_doc) = cfb.read_stream(wd_idx, budget) else {
        return false;
    };
    let Some(w_ident) = read_u16_le(&word_doc, 0) else {
        return false;
    };
    if w_ident != FIB_WORD_97 {
        return false;
    }
    let Some(fib) = parse_fib(&word_doc) else {
        return true;
    };
    if fib.total_ccp == 0 || fib.lcb_clx == 0 {
        return true;
    }
    let Some(tbl_idx) = cfb.root_stream(fib.table_stream) else {
        return true;
    };
    let Some(table_stream) = cfb.read_stream(tbl_idx, budget) else {
        return true;
    };
    let Some(clx_end) = fib.fc_clx.checked_add(fib.lcb_clx) else {
        return true;
    };
    let Some(clx) = table_stream.get(fib.fc_clx..clx_end) else {
        return true;
    };
    let Some(plc_pcd) = locate_plc_pcd(clx) else {
        return true;
    };
    decode_pieces(&word_doc, plc_pcd, fib.total_ccp, budget, out);
    true
}

/// Parses the FIB header, returning `None` for encrypted or malformed structures.
fn parse_fib(word_doc: &[u8]) -> Option<FibInfo> {
    let flags = read_u16_le(word_doc, 10)?;
    if (flags & FIB_FLAG_ENCRYPTED) != 0 {
        return None;
    }
    let table_stream = if (flags & FIB_FLAG_WHICH_TBL_STM) != 0 {
        "1Table"
    } else {
        "0Table"
    };
    let word_array_len = usize::from(read_u16_le(word_doc, 32)?);
    let dword_len_pos = 34_usize.checked_add(word_array_len.checked_mul(2)?)?;
    let dword_array_len = usize::from(read_u16_le(word_doc, dword_len_pos)?);
    let lw_start = dword_len_pos.checked_add(2)?;
    let total_ccp = read_total_ccp(word_doc, lw_start, dword_array_len)?;

    let fc_count_pos = lw_start.checked_add(dword_array_len.checked_mul(4)?)?;
    let cb_rg_fc_lcb = usize::from(read_u16_le(word_doc, fc_count_pos)?);
    if cb_rg_fc_lcb <= FIB_CLX_PAIR_INDEX {
        return None;
    }
    let clx_entry = fc_count_pos
        .checked_add(2)?
        .checked_add(FIB_CLX_PAIR_INDEX * 8)?;
    let fc_clx = usize::try_from(read_u32_le(word_doc, clx_entry)?).ok()?;
    let lcb_clx = usize::try_from(read_u32_le(word_doc, clx_entry.checked_add(4)?)?).ok()?;
    Some(FibInfo {
        table_stream,
        fc_clx,
        lcb_clx,
        total_ccp,
    })
}

/// Sums document character counts (`ccpText`, `ccpFtn`, `ccpHdd`, `ccpAtn`, `ccpEdn`,
/// `ccpTxbx`, `ccpHdrTxbx`) present within `FibRgLw`.
fn read_total_ccp(word_doc: &[u8], lw_start: usize, cslw: usize) -> Option<u32> {
    if cslw <= 3 {
        return None;
    }
    let mut total = 0_u32;
    for index in [3_usize, 4, 5, 7, 8, 9, 10] {
        if index < cslw {
            let value = read_u32_le(word_doc, lw_start.checked_add(index * 4)?)?;
            total = total.saturating_add(value);
        }
    }
    Some(total)
}

/// Skips leading `Prc` entries in `clx` and returns the `PlcPcd` slice from `Pcdt`.
fn locate_plc_pcd(clx: &[u8]) -> Option<&[u8]> {
    let mut pos = 0_usize;
    let mut prc_count = 0_usize;
    while let Some(&tag) = clx.get(pos) {
        match tag {
            CLXT_PRC => {
                if prc_count >= MAX_PRC_ENTRIES {
                    return None;
                }
                prc_count += 1;
                let cb_grpprl = usize::from(read_u16_le(clx, pos.checked_add(1)?)?);
                pos = pos.checked_add(3)?.checked_add(cb_grpprl)?;
            }
            CLXT_PCDT => {
                let lcb = usize::try_from(read_u32_le(clx, pos.checked_add(1)?)?).ok()?;
                let start = pos.checked_add(5)?;
                let end = start.checked_add(lcb)?;
                return clx.get(start..end);
            }
            _ => return None,
        }
    }
    None
}

/// Verifies that all `piece_count + 1` character positions in `plc_pcd` are non-decreasing.
fn has_monotonic_cps(plc_pcd: &[u8], piece_count: usize) -> bool {
    let Some(mut prev) = read_u32_le(plc_pcd, 0) else {
        return false;
    };
    for idx in 1..=piece_count {
        let Some(next) = read_u32_le(plc_pcd, idx * 4) else {
            return false;
        };
        if next < prev {
            return false;
        }
        prev = next;
    }
    true
}

/// Clamps `slice` to the remaining byte `budget` and deducts the allowed bytes.
fn take_budget_slice<'a>(slice: &'a [u8], budget: &mut u64) -> &'a [u8] {
    let allowed = usize::try_from(*budget)
        .unwrap_or(usize::MAX)
        .min(slice.len());
    *budget = budget.saturating_sub(u64::try_from(allowed).unwrap_or(u64::MAX));
    &slice[..allowed]
}

/// Walks every piece descriptor in `plc_pcd` and decodes its slice from `word_doc`
/// within the shared `budget`. Rejects non-monotonic/corrupt `PlcPcd` tables upfront.
fn decode_pieces(
    word_doc: &[u8],
    plc_pcd: &[u8],
    total_ccp: u32,
    budget: &mut u64,
    out: &mut TextCollector,
) {
    if plc_pcd.len() < 16 || !(plc_pcd.len() - 4).is_multiple_of(12) {
        return;
    }
    let piece_count = (plc_pcd.len() - 4) / 12;
    if !has_monotonic_cps(plc_pcd, piece_count) {
        return;
    }
    let pcd_base = (piece_count + 1) * 4;
    let mut field_stack: Vec<bool> = Vec::new();

    for piece in 0..piece_count {
        if out.is_full() || *budget == 0 {
            break;
        }
        let Some(cp_start) = read_u32_le(plc_pcd, piece * 4) else {
            break;
        };
        let Some(cp_end) = read_u32_le(plc_pcd, (piece + 1) * 4) else {
            break;
        };
        if cp_start >= total_ccp {
            break;
        }
        let clamped_end = cp_end.min(total_ccp);
        if clamped_end <= cp_start {
            continue;
        }
        let Ok(char_count) = usize::try_from(clamped_end - cp_start) else {
            break;
        };
        let Some(fc_raw) = read_u32_le(plc_pcd, pcd_base + piece * 8 + 2) else {
            break;
        };
        let compressed = (fc_raw & FC_COMPRESSED_BIT) != 0;
        let masked = fc_raw & FC_OFFSET_MASK;
        if compressed {
            let Ok(offset) = usize::try_from(masked / 2) else {
                continue;
            };
            let Some(end) = offset.checked_add(char_count) else {
                continue;
            };
            let Some(slice) = word_doc.get(offset..end) else {
                continue;
            };
            let bounded = take_budget_slice(slice, budget);
            decode_cp1252_piece(bounded, &mut field_stack, out);
        } else {
            let Ok(offset) = usize::try_from(masked) else {
                continue;
            };
            let Some(byte_len) = char_count.checked_mul(2) else {
                continue;
            };
            let Some(end) = offset.checked_add(byte_len) else {
                continue;
            };
            let Some(slice) = word_doc.get(offset..end) else {
                continue;
            };
            let bounded = take_budget_slice(slice, budget);
            decode_utf16_piece(bounded, &mut field_stack, out);
        }
    }
}

fn decode_cp1252_piece(bytes: &[u8], field_stack: &mut Vec<bool>, out: &mut TextCollector) {
    for &byte in bytes {
        if out.is_full() {
            break;
        }
        let ch = match byte {
            0x80..=0x9F => CP1252_80_9F[usize::from(byte - 0x80)],
            _ => Some(char::from(byte)),
        };
        if let Some(ch) = ch {
            emit_doc_char(ch, field_stack, out);
        }
    }
}

fn decode_utf16_piece(bytes: &[u8], field_stack: &mut Vec<bool>, out: &mut TextCollector) {
    let pairs = bytes.as_chunks::<2>().0;
    let mut idx = 0;
    while idx < pairs.len() && !out.is_full() {
        let (decoded, consumed) = decode_utf16le_at(pairs, idx);
        if let Some(ch) = decoded {
            emit_doc_char(ch, field_stack, out);
        }
        idx = idx.saturating_add(consumed.max(1));
    }
}

/// Applies Word binary control-character rules (field instructions, cell/paragraph ends).
fn emit_doc_char(ch: char, field_stack: &mut Vec<bool>, out: &mut TextCollector) {
    match ch {
        // Field begin (0x13): enter field code section (hidden until separator 0x14).
        '\u{0013}' => {
            if field_stack.len() < MAX_FIELD_DEPTH {
                field_stack.push(true);
            }
        }
        // Field separator (0x14): switch innermost field to visible result text.
        '\u{0014}' => {
            if let Some(in_code) = field_stack.last_mut() {
                *in_code = false;
            }
        }
        // Field end (0x15): leave innermost field.
        '\u{0015}' => {
            field_stack.pop();
        }
        _ if field_stack.iter().any(|&in_code| in_code) => {}
        // Paragraph end, vertical tab, page break, and table cell/row delimiter.
        '\u{000D}' | '\u{000B}' | '\u{000C}' | '\u{0007}' => out.push_newline(),
        '\u{0009}' => out.push_space(),
        // Non-text inline anchors and low control bytes.
        '\u{0000}'..='\u{001F}' => {}
        _ => out.push_char(ch),
    }
}
