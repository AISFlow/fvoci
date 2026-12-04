//! Pure-Rust HWP 5.0 OLE2 binary text extractor (`BodyText/Section*`, `HWPTAG_PARA_TEXT`).

use std::io::Read;

use flate2::read::DeflateDecoder;

use super::cfb::{Cfb, read_u32_le};
use super::normalize::{TextCollector, decode_utf16le_at};

/// Prefix of the HWP 5.0 `FileHeader` stream.
pub(crate) const HWP_SIGNATURE: &[u8] = b"HWP Document File";
/// Minimum bytes in `FileHeader` needed to read signature, version, and flags.
pub(crate) const FILE_HEADER_MIN_LEN: usize = 40;
/// Flag bit 0: `BodyText/Section*` streams are raw-DEFLATE compressed.
pub(crate) const FLAG_COMPRESSED: u32 = 1 << 0;
/// Flag bit 1: document is password-encrypted.
const FLAG_ENCRYPTED: u32 = 1 << 1;
/// Flag bit 2: distribution (read-only encrypted `ViewText`) document.
const FLAG_DISTRIBUTED: u32 = 1 << 2;
/// Flag bit 4: DRM-protected document.
const FLAG_DRM: u32 = 1 << 4;
/// Flag bit 8: certificate-encrypted document.
const FLAG_CERT_ENCRYPTED: u32 = 1 << 8;
/// Flag bit 10: certificate DRM-protected document.
const FLAG_CERT_DRM: u32 = 1 << 10;
/// Combined flag mask for encrypted, distributed, or DRM-protected documents.
pub(crate) const BLOCKED_FLAGS: u32 =
    FLAG_ENCRYPTED | FLAG_DISTRIBUTED | FLAG_DRM | FLAG_CERT_ENCRYPTED | FLAG_CERT_DRM;
/// HWP 5.0 record tag ID for paragraph UTF-16LE text (`HWPTAG_PARA_TEXT`).
pub(crate) const HWPTAG_PARA_TEXT: u32 = 67;
/// Sentinel length in a 32-bit record header indicating a follow-up `u32` size field.
pub(crate) const EXTENDED_RECORD_SIZE: u32 = 0x0FFF;
/// Upper bound on a single `HWPTAG_PARA_TEXT` record buffer (1 MiB).
pub(crate) const MAX_PARA_RECORD_BYTES: usize = 1024 * 1024;
/// Scratch chunk size used when skipping non-text records without large allocations.
pub(crate) const SKIP_CHUNK: usize = 4 * 1024;
/// Maximum HWP records scanned per section so zero-filled deflate bombs stop quickly.
pub(crate) const MAX_HWP_RECORDS: usize = 500_000;

/// Outcome of reading a fixed-size record header or payload slice under a byte budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadStatus {
    Complete,
    CleanEof,
    BudgetExhausted,
    Corrupt,
}

/// Outcome of skipping a non-text or oversized record payload under a byte budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SkipStatus {
    Complete,
    BudgetExhausted,
    Corrupt,
}

/// Outcome of parsing one `BodyText/Section*` record stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionStatus {
    Ok,
    Corrupt,
}

/// Detects and extracts text from an HWP 5.0 compound file.
///
/// Returns `true` if `cfb` is an HWP 5.0 file (even if encrypted or empty), or `false`
/// if `cfb` is another OLE2 format (such as `.doc`).
pub(crate) fn extract_hwp(cfb: &Cfb<'_>, budget: &mut u64, out: &mut TextCollector) -> bool {
    let Some(header_idx) = cfb.root_stream("FileHeader") else {
        return false;
    };
    let Some(header) = cfb.read_stream(header_idx, budget) else {
        return false;
    };
    if header.len() < FILE_HEADER_MIN_LEN
        || header.get(..HWP_SIGNATURE.len()) != Some(HWP_SIGNATURE)
    {
        return false;
    }
    let Some(flags) = read_u32_le(&header, 36) else {
        return true;
    };
    if (flags & BLOCKED_FLAGS) != 0 {
        return true;
    }
    let compressed = (flags & FLAG_COMPRESSED) != 0;
    let Some(body_storage) = cfb.root_storage("BodyText") else {
        return true;
    };
    let sections = sorted_sections(cfb, body_storage);
    for section_idx in sections {
        if out.is_full() || *budget == 0 {
            break;
        }
        let Some(raw) = cfb.read_stream(section_idx, budget) else {
            out.clear();
            return true;
        };
        let status = if compressed {
            let mut decoder = DeflateDecoder::new(raw.as_slice());
            parse_section_records(&mut decoder, budget, out)
        } else {
            let mut cursor = raw.as_slice();
            parse_section_records(&mut cursor, budget, out)
        };
        if status == SectionStatus::Corrupt {
            out.clear();
            return true;
        }
        out.push_newline();
    }
    true
}

/// Returns child stream indices of `BodyText` named `Section<n>`, sorted numerically by `n`.
pub(crate) fn sorted_sections(cfb: &Cfb<'_>, body_storage: usize) -> Vec<usize> {
    let mut sections: Vec<(u32, usize)> = cfb
        .children_of(body_storage)
        .into_iter()
        .filter_map(|idx| {
            let entry = cfb.entry(idx)?;
            if entry.entry_type != 2 {
                return None;
            }
            let lower = entry.name.to_ascii_lowercase();
            let suffix = lower.strip_prefix("section")?;
            let number = suffix.parse::<u32>().ok()?;
            Some((number, idx))
        })
        .collect();
    sections.sort_unstable();
    sections.into_iter().map(|(_, idx)| idx).collect()
}

/// Streams HWP 5.0 records from `reader`, deducting every decompressed byte from `budget`.
/// Distinguishes clean EOF and intentional caps from unexpected mid-record truncation.
fn parse_section_records<R: Read>(
    reader: &mut R,
    budget: &mut u64,
    out: &mut TextCollector,
) -> SectionStatus {
    let mut header_buf = [0_u8; 4];
    let mut ext_buf = [0_u8; 4];
    let mut payload = Vec::new();
    let mut records = 0_usize;
    while !out.is_full() && *budget > 0 && records < MAX_HWP_RECORDS {
        records += 1;
        match read_exact_budget(reader, &mut header_buf, budget) {
            ReadStatus::Complete => {}
            ReadStatus::CleanEof | ReadStatus::BudgetExhausted => return SectionStatus::Ok,
            ReadStatus::Corrupt => return SectionStatus::Corrupt,
        }
        let header = u32::from_le_bytes(header_buf);
        let tag_id = header & 0x3FF;
        let raw_size = (header >> 20) & 0xFFF;
        let size = if raw_size == EXTENDED_RECORD_SIZE {
            match read_exact_budget(reader, &mut ext_buf, budget) {
                ReadStatus::Complete => u32::from_le_bytes(ext_buf),
                ReadStatus::BudgetExhausted => return SectionStatus::Ok,
                ReadStatus::CleanEof | ReadStatus::Corrupt => return SectionStatus::Corrupt,
            }
        } else {
            raw_size
        };
        let size_u64 = u64::from(size);
        if tag_id == HWPTAG_PARA_TEXT {
            if size_u64 > *budget {
                *budget = 0;
                return SectionStatus::Ok;
            }
            let Ok(size_usize) = usize::try_from(size) else {
                return SectionStatus::Corrupt;
            };
            if size_usize > MAX_PARA_RECORD_BYTES {
                match skip_budget(reader, size_u64, budget) {
                    SkipStatus::Complete => continue,
                    SkipStatus::BudgetExhausted => return SectionStatus::Ok,
                    SkipStatus::Corrupt => return SectionStatus::Corrupt,
                }
            }
            payload.resize(size_usize, 0);
            match read_exact_budget(reader, &mut payload, budget) {
                ReadStatus::Complete => {
                    decode_para_text(&payload, out);
                    out.push_newline();
                }
                ReadStatus::BudgetExhausted => return SectionStatus::Ok,
                ReadStatus::CleanEof | ReadStatus::Corrupt => return SectionStatus::Corrupt,
            }
        } else {
            match skip_budget(reader, size_u64, budget) {
                SkipStatus::Complete => {}
                SkipStatus::BudgetExhausted => return SectionStatus::Ok,
                SkipStatus::Corrupt => return SectionStatus::Corrupt,
            }
        }
    }
    SectionStatus::Ok
}

/// Decodes one `HWPTAG_PARA_TEXT` UTF-16LE payload, honoring HWP 5.0 control codes.
fn decode_para_text(bytes: &[u8], out: &mut TextCollector) {
    let pairs = bytes.as_chunks::<2>().0;
    let unit_at = |i: usize| pairs.get(i).copied().map(u16::from_le_bytes);
    let mut idx = 0;
    while idx < pairs.len() && !out.is_full() {
        let code = u16::from_le_bytes(pairs[idx]);
        match code {
            // Extended controls always occupy 8 UTF-16 code units (code + 6 data + code).
            // Code 13 is paragraph break (1 code unit) and is handled below.
            1..=3 | 11..=12 | 14..=18 | 21..=23 => {
                idx = idx.saturating_add(8);
            }
            // Tab: in HWP 5.0 inline control form, occupies 8 code units closing with 9;
            // simplified single-unit tabs advance by 1.
            9 => {
                out.push_space();
                let step = if unit_at(idx.saturating_add(7)) == Some(9) {
                    8
                } else {
                    1
                };
                idx = idx.saturating_add(step);
            }
            // Line break (10) and paragraph end (13).
            10 | 13 => {
                out.push_newline();
                idx = idx.saturating_add(1);
            }
            // Inline controls in HWP 5.0 (4..=8, 19..=20): skip 8 units when closed by
            // the matching code at +7, otherwise treat as a 1-unit char control.
            4..=8 | 19..=20 => {
                let step = if unit_at(idx.saturating_add(7)) == Some(code) {
                    8
                } else {
                    1
                };
                idx = idx.saturating_add(step);
            }
            // Non-breaking space (30) and fixed-width space (31).
            30 | 31 => {
                out.push_space();
                idx = idx.saturating_add(1);
            }
            // Character controls (0, 24..=29).
            0 | 24..=29 => {
                idx = idx.saturating_add(1);
            }
            _ => {
                let (decoded, consumed) = decode_utf16le_at(pairs, idx);
                if let Some(ch) = decoded {
                    out.push_char(ch);
                }
                idx = idx.saturating_add(consumed.max(1));
            }
        }
    }
}

/// Reads exactly `buf.len()` bytes from `reader`, deducting each byte from `budget`.
fn read_exact_budget<R: Read>(reader: &mut R, buf: &mut [u8], budget: &mut u64) -> ReadStatus {
    if buf.is_empty() {
        return ReadStatus::Complete;
    }
    let want = u64::try_from(buf.len()).unwrap_or(u64::MAX);
    if want > *budget {
        *budget = 0;
        return ReadStatus::BudgetExhausted;
    }
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                return if filled == 0 {
                    ReadStatus::CleanEof
                } else {
                    ReadStatus::Corrupt
                };
            }
            Err(_) => return ReadStatus::Corrupt,
            Ok(read) => {
                filled += read;
                *budget = budget.saturating_sub(u64::try_from(read).unwrap_or(0));
            }
        }
    }
    ReadStatus::Complete
}

/// Discards `count` bytes from `reader` in bounded chunks, deducting each byte from `budget`.
fn skip_budget<R: Read>(reader: &mut R, mut count: u64, budget: &mut u64) -> SkipStatus {
    if count == 0 {
        return SkipStatus::Complete;
    }
    if count > *budget {
        *budget = 0;
        return SkipStatus::BudgetExhausted;
    }
    let mut scratch = [0_u8; SKIP_CHUNK];
    while count > 0 {
        let take = usize::try_from(count).unwrap_or(SKIP_CHUNK).min(SKIP_CHUNK);
        match reader.read(&mut scratch[..take]) {
            Ok(0) | Err(_) => return SkipStatus::Corrupt,
            Ok(read) => {
                let read_u64 = u64::try_from(read).unwrap_or(0);
                count = count.saturating_sub(read_u64);
                *budget = budget.saturating_sub(read_u64);
            }
        }
    }
    SkipStatus::Complete
}
