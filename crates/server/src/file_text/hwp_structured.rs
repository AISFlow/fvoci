//! Structured Hancom HWP 5.0 OLE2 binary extractor (`DocInfo` + `BodyText/Section*`).

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::DeflateDecoder;

use super::cfb::{Cfb, CfbReadError, read_u16_le, read_u32_le};
use super::document::{
    DocBuilder, DocTableCell, DocTableData, DocTableRow, DocumentFormat, ExtractDocumentError,
    ExtractedDocument, append_bounded, heading_level_from_style_name, normalize_paragraph_text,
    outline_level_to_heading,
};
use super::hwp::{
    BLOCKED_FLAGS, EXTENDED_RECORD_SIZE, FILE_HEADER_MIN_LEN, FLAG_COMPRESSED, HWP_SIGNATURE,
    HWPTAG_PARA_TEXT, MAX_HWP_RECORDS, MAX_PARA_RECORD_BYTES, SKIP_CHUNK, sorted_sections,
};
use super::normalize::decode_utf16le_at;

/// `DocInfo` record tag for paragraph shape (`HWPTAG_PARA_SHAPE`).
const HWPTAG_PARA_SHAPE: u32 = 25;
/// `DocInfo` record tag for style definition (`HWPTAG_STYLE`).
const HWPTAG_STYLE: u32 = 26;
/// `BodyText` record tag for paragraph header (`HWPTAG_PARA_HEADER`).
const HWPTAG_PARA_HEADER: u32 = 66;
/// `BodyText` record tag for control header (`HWPTAG_CTRL_HEADER`).
const HWPTAG_CTRL_HEADER: u32 = 71;
/// `BodyText` record tag for paragraph list header (`HWPTAG_LIST_HEADER`).
const HWPTAG_LIST_HEADER: u32 = 72;
/// `BodyText` record tag for table properties (`HWPTAG_TABLE`).
const HWPTAG_TABLE: u32 = 77;
/// Maximum nested table depth tracked before flattening.
const MAX_TABLE_NESTING: usize = 8;
/// Maximum `DocInfo` style or para-shape entries kept in memory.
const MAX_DOC_INFO_ENTRIES: usize = 4_096;
/// Row-index ceiling below which sparse empty covered rows are preserved explicitly.
const PRESERVE_SPARSE_ROW_LIMIT: u16 = 200;

fn map_cfb_error(error: CfbReadError) -> ExtractDocumentError {
    match error {
        CfbReadError::Corrupt => ExtractDocumentError::Corrupt,
        CfbReadError::BudgetExceeded => ExtractDocumentError::LimitsExceeded,
    }
}

/// Detects and extracts a structured [`ExtractedDocument`] from an HWP 5.0 compound file.
///
/// Returns `None` if `cfb` is not an HWP 5.0 file (no `FileHeader` with the HWP
/// signature), or `Some(Result<...>)` once identified as HWP 5.0.
pub(crate) fn extract_hwp_document(
    cfb: &Cfb<'_>,
    budget: &mut u64,
) -> Option<Result<ExtractedDocument, ExtractDocumentError>> {
    let header_idx = cfb.root_stream("FileHeader")?;
    let header = match cfb.read_stream_strict(header_idx, budget) {
        Ok(bytes) => bytes,
        Err(error) => return Some(Err(map_cfb_error(error))),
    };
    if header.len() < FILE_HEADER_MIN_LEN
        || header.get(..HWP_SIGNATURE.len()) != Some(HWP_SIGNATURE)
    {
        return None;
    }
    Some(extract_identified_hwp(cfb, &header, budget))
}

/// Whether an HWP 5.0 stream (`DocInfo` / `BodyText/Section*`) is raw-DEFLATE compressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamCompression {
    Plain,
    Deflate,
}

/// Whether the first row of an HWP 5.0 table is marked as a repeating header row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TableHeaderMode {
    None,
    FirstRow,
}

fn extract_identified_hwp(
    cfb: &Cfb<'_>,
    header: &[u8],
    budget: &mut u64,
) -> Result<ExtractedDocument, ExtractDocumentError> {
    let flags = read_u32_le(header, 36).ok_or(ExtractDocumentError::Corrupt)?;
    if (flags & BLOCKED_FLAGS) != 0 {
        return Err(ExtractDocumentError::Encrypted);
    }
    let compression = if (flags & FLAG_COMPRESSED) != 0 {
        StreamCompression::Deflate
    } else {
        StreamCompression::Plain
    };
    let doc_info = parse_doc_info(cfb, compression, budget)?;

    let body_storage = cfb
        .root_storage("BodyText")
        .ok_or(ExtractDocumentError::Corrupt)?;
    let sections = sorted_sections(cfb, body_storage);
    if sections.is_empty() {
        return Err(ExtractDocumentError::Corrupt);
    }

    let mut builder = DocBuilder::default();
    for section_idx in sections {
        let raw = cfb
            .read_stream_strict(section_idx, budget)
            .map_err(map_cfb_error)?;
        match compression {
            StreamCompression::Deflate => {
                let mut decoder = DeflateDecoder::new(raw.as_slice());
                parse_section_structured(&mut decoder, &doc_info, budget, &mut builder)?;
            }
            StreamCompression::Plain => {
                // `read_stream_strict` already deducted `raw.len()` from the shared budget.
                let mut stream_budget = u64::try_from(raw.len()).unwrap_or(u64::MAX);
                let mut cursor = raw.as_slice();
                parse_section_structured(&mut cursor, &doc_info, &mut stream_budget, &mut builder)?;
            }
        }
    }

    Ok(builder.finish(DocumentFormat::Hwp))
}

#[derive(Debug, Default)]
struct DocInfoStyles {
    para_shapes: Vec<Option<u8>>,
    styles: Vec<Option<u8>>,
}

impl DocInfoStyles {
    fn resolve(&self, para_shape_id: usize, style_id: usize) -> Option<u8> {
        self.para_shapes
            .get(para_shape_id)
            .copied()
            .flatten()
            .or_else(|| self.styles.get(style_id).copied().flatten())
    }
}

fn parse_doc_info(
    cfb: &Cfb<'_>,
    compression: StreamCompression,
    budget: &mut u64,
) -> Result<DocInfoStyles, ExtractDocumentError> {
    let Some(doc_info_idx) = cfb.root_stream("DocInfo") else {
        return Ok(DocInfoStyles::default());
    };
    let raw = cfb
        .read_stream_strict(doc_info_idx, budget)
        .map_err(map_cfb_error)?;
    let mut info = DocInfoStyles::default();
    match compression {
        StreamCompression::Deflate => {
            let mut decoder = DeflateDecoder::new(raw.as_slice());
            scan_doc_info_records(&mut decoder, budget, &mut info)?;
        }
        StreamCompression::Plain => {
            // `read_stream_strict` already deducted `raw.len()` from the shared budget.
            let mut stream_budget = u64::try_from(raw.len()).unwrap_or(u64::MAX);
            let mut cursor = raw.as_slice();
            scan_doc_info_records(&mut cursor, &mut stream_budget, &mut info)?;
        }
    }
    Ok(info)
}

fn scan_doc_info_records<R: Read>(
    reader: &mut R,
    budget: &mut u64,
    info: &mut DocInfoStyles,
) -> Result<(), ExtractDocumentError> {
    let mut payload = Vec::new();
    let mut records = 0_usize;
    while let Some((tag_id, _level, has_payload)) =
        read_next_record(reader, budget, &mut records, &mut payload, |tag| {
            tag == HWPTAG_PARA_SHAPE || tag == HWPTAG_STYLE
        })?
    {
        if !has_payload {
            continue;
        }
        if tag_id == HWPTAG_PARA_SHAPE && info.para_shapes.len() < MAX_DOC_INFO_ENTRIES {
            let level = read_u32_le(&payload, 0).and_then(|prop1| {
                let heading_type = (prop1 >> 23) & 0x3;
                let heading_level = (prop1 >> 25) & 0x7;
                (heading_type == 1)
                    .then(|| outline_level_to_heading(heading_level))
                    .flatten()
            });
            info.para_shapes.push(level);
        } else if tag_id == HWPTAG_STYLE && info.styles.len() < MAX_DOC_INFO_ENTRIES {
            let level = parse_style_heading(&payload, &info.para_shapes);
            info.styles.push(level);
        }
    }
    Ok(())
}

fn parse_style_heading(payload: &[u8], para_shapes: &[Option<u8>]) -> Option<u8> {
    let (local_name, after_local) = read_utf16_prefixed(payload, 0)?;
    let (eng_name, after_eng) = read_utf16_prefixed(payload, after_local)?;
    // After local_name and eng_name: kind (1), next_id (1), lang_id (2), para_shape_id (2).
    let para_shape_id = read_u16_le(payload, after_eng.checked_add(4)?).map(usize::from);
    para_shape_id
        .and_then(|id| para_shapes.get(id).copied().flatten())
        .or_else(|| heading_level_from_style_name(&eng_name))
        .or_else(|| heading_level_from_style_name(&local_name))
}

fn read_utf16_prefixed(payload: &[u8], offset: usize) -> Option<(String, usize)> {
    let len = usize::from(read_u16_le(payload, offset)?);
    let start = offset.checked_add(2)?;
    let byte_len = len.checked_mul(2)?;
    let end = start.checked_add(byte_len)?;
    let slice = payload.get(start..end)?;
    let units: Vec<u16> = slice
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    Some((String::from_utf16_lossy(&units), end))
}

#[derive(Debug)]
struct HwpCell {
    row_addr: u16,
    col_addr: u16,
    colspan: u16,
    rowspan: u16,
    paragraphs: Vec<String>,
}

#[derive(Debug)]
struct HwpTableState {
    ctrl_level: u32,
    saw_table_record: bool,
    header_mode: TableHeaderMode,
    declared_rows: Option<u16>,
    cells: Vec<HwpCell>,
    active_cell: Option<HwpCell>,
}

impl HwpTableState {
    fn new(ctrl_level: u32) -> Self {
        Self {
            ctrl_level,
            saw_table_record: false,
            header_mode: TableHeaderMode::None,
            declared_rows: None,
            cells: Vec::new(),
            active_cell: None,
        }
    }

    fn finish_active_cell(&mut self) {
        if let Some(cell) = self.active_cell.take() {
            self.cells.push(cell);
        }
    }
}

struct SectionState<'a> {
    doc_info: &'a DocInfoStyles,
    builder: &'a mut DocBuilder,
    skip_above_level: Option<u32>,
    pending_heading: Option<u8>,
    table_stack: Vec<HwpTableState>,
}

impl<'a> SectionState<'a> {
    fn new(doc_info: &'a DocInfoStyles, builder: &'a mut DocBuilder) -> Self {
        Self {
            doc_info,
            builder,
            skip_above_level: None,
            pending_heading: None,
            table_stack: Vec::new(),
        }
    }

    fn close_tables_above(&mut self, level: u32) -> Result<(), ExtractDocumentError> {
        while self
            .table_stack
            .last()
            .is_some_and(|table| level <= table.ctrl_level)
        {
            if let Some(table) = self.table_stack.pop() {
                self.emit_closed_table(table)?;
            }
        }
        Ok(())
    }

    fn close_all_tables(&mut self) -> Result<(), ExtractDocumentError> {
        while let Some(table) = self.table_stack.pop() {
            self.emit_closed_table(table)?;
        }
        Ok(())
    }

    fn emit_closed_table(&mut self, mut table: HwpTableState) -> Result<(), ExtractDocumentError> {
        table.finish_active_cell();
        let data = build_hwp_table_data(table.cells, table.header_mode, table.declared_rows);
        self.builder.charge_table_rows(data.rows.len())?;
        if self
            .table_stack
            .last()
            .and_then(|parent| parent.active_cell.as_ref())
            .is_some()
        {
            for row in data.rows {
                let line = row
                    .cells
                    .into_iter()
                    .map(|cell| cell.paragraphs.join(" "))
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(" | ");
                if !line.is_empty() {
                    self.builder.charge_table_paragraph(0)?;
                    if let Some(parent_cell) = self
                        .table_stack
                        .last_mut()
                        .and_then(|parent| parent.active_cell.as_mut())
                    {
                        parent_cell.paragraphs.push(line);
                    }
                }
            }
            return Ok(());
        }
        self.builder.push_table(data)
    }

    fn handle_list_header(
        &mut self,
        level: u32,
        payload: &[u8],
    ) -> Result<(), ExtractDocumentError> {
        let matches_cell = self.table_stack.last().is_some_and(|table| {
            table.saw_table_record
                && level == table.ctrl_level.saturating_add(1)
                && payload.len() >= 16
        });
        if !matches_cell {
            return Ok(());
        }
        self.builder.charge_table_cell()?;
        if let Some(table) = self.table_stack.last_mut() {
            table.finish_active_cell();
            table.active_cell = Some(HwpCell {
                col_addr: read_u16_le(payload, 8).unwrap_or(0),
                row_addr: read_u16_le(payload, 10).unwrap_or(0),
                colspan: read_u16_le(payload, 12).unwrap_or(1).clamp(1, 1000),
                rowspan: read_u16_le(payload, 14).unwrap_or(1).clamp(1, 1000),
                paragraphs: Vec::new(),
            });
        }
        Ok(())
    }

    fn handle_record(
        &mut self,
        tag_id: u32,
        level: u32,
        payload: &[u8],
    ) -> Result<(), ExtractDocumentError> {
        if let Some(skip_level) = self.skip_above_level {
            if level > skip_level {
                return Ok(());
            }
            self.skip_above_level = None;
        }
        self.close_tables_above(level)?;

        match tag_id {
            HWPTAG_PARA_HEADER => {
                self.pending_heading = if self.table_stack.is_empty() && payload.len() >= 11 {
                    let para_shape_id = read_u16_le(payload, 8).map_or(usize::MAX, usize::from);
                    let style_id = usize::from(payload[10]);
                    self.doc_info.resolve(para_shape_id, style_id)
                } else {
                    None
                };
            }
            HWPTAG_PARA_TEXT => {
                let raw_text = decode_hwp_para_text_structured(payload)?;
                let heading = self.pending_heading.take();
                if self
                    .table_stack
                    .last()
                    .and_then(|table| table.active_cell.as_ref())
                    .is_some()
                {
                    let normalized = normalize_paragraph_text(&raw_text);
                    if !normalized.is_empty() {
                        self.builder.charge_table_paragraph(normalized.len())?;
                        if let Some(cell) = self
                            .table_stack
                            .last_mut()
                            .and_then(|table| table.active_cell.as_mut())
                        {
                            cell.paragraphs.push(normalized);
                        }
                    }
                } else if let Some(lvl) = heading {
                    self.builder.push_heading(lvl, &raw_text)?;
                } else {
                    self.builder.push_paragraph(&raw_text)?;
                }
            }
            HWPTAG_CTRL_HEADER => {
                if payload.len() >= 4 {
                    let ctrl = [payload[3], payload[2], payload[1], payload[0]];
                    if ctrl == *b"tbl " && self.table_stack.len() < MAX_TABLE_NESTING {
                        self.table_stack.push(HwpTableState::new(level));
                    } else if ctrl == *b"head" || ctrl == *b"foot" {
                        self.skip_above_level = Some(level);
                    }
                }
            }
            HWPTAG_TABLE => {
                if let Some(table) = self.table_stack.last_mut()
                    && level == table.ctrl_level.saturating_add(1)
                {
                    table.saw_table_record = true;
                    table.declared_rows = read_u16_le(payload, 4);
                    if let Some(props) = read_u32_le(payload, 0) {
                        // Bit 2 of table properties indicates "repeat title row" in HWP 5.0.
                        table.header_mode = if (props & (1 << 2)) != 0 {
                            TableHeaderMode::FirstRow
                        } else {
                            TableHeaderMode::None
                        };
                    }
                }
            }
            HWPTAG_LIST_HEADER => self.handle_list_header(level, payload)?,
            _ => {}
        }
        Ok(())
    }
}

fn parse_section_structured<R: Read>(
    reader: &mut R,
    doc_info: &DocInfoStyles,
    budget: &mut u64,
    builder: &mut DocBuilder,
) -> Result<(), ExtractDocumentError> {
    let mut state = SectionState::new(doc_info, builder);
    let mut payload = Vec::new();
    let mut records = 0_usize;

    while let Some((tag_id, level, has_payload)) =
        read_next_record(reader, budget, &mut records, &mut payload, |tag| {
            matches!(
                tag,
                HWPTAG_PARA_HEADER
                    | HWPTAG_PARA_TEXT
                    | HWPTAG_CTRL_HEADER
                    | HWPTAG_LIST_HEADER
                    | HWPTAG_TABLE
            )
        })?
    {
        let slice = if has_payload { payload.as_slice() } else { &[] };
        state.handle_record(tag_id, level, slice)?;
    }

    state.close_all_tables()
}

fn build_hwp_table_data(
    mut cells: Vec<HwpCell>,
    header_mode: TableHeaderMode,
    declared_rows: Option<u16>,
) -> DocTableData {
    if cells.is_empty() {
        return DocTableData::default();
    }
    cells.sort_by_key(|cell| (cell.row_addr, cell.col_addr));
    let max_row_addr = cells.iter().map(|cell| cell.row_addr).max().unwrap_or(0);
    let max_span_end = cells
        .iter()
        .map(|cell| {
            cell.row_addr
                .saturating_add(cell.rowspan.max(1))
                .saturating_sub(1)
        })
        .max()
        .unwrap_or(0);
    let declared_last = declared_rows.and_then(|count| count.checked_sub(1));
    let bounded_span_end = match declared_last {
        Some(last) => max_span_end.min(last.max(max_row_addr)),
        None => max_span_end,
    };
    let effective_end = max_row_addr.max(bounded_span_end);

    let mut by_row: BTreeMap<u16, Vec<DocTableCell>> = BTreeMap::new();
    for cell in cells {
        let header = header_mode == TableHeaderMode::FirstRow && cell.row_addr == 0;
        by_row.entry(cell.row_addr).or_default().push(DocTableCell {
            header,
            colspan: cell.colspan.max(1),
            rowspan: cell.rowspan.max(1),
            paragraphs: cell.paragraphs,
        });
    }

    let rows = if effective_end < PRESERVE_SPARSE_ROW_LIMIT {
        (0..=effective_end)
            .map(|row_idx| DocTableRow {
                cells: by_row.remove(&row_idx).unwrap_or_default(),
            })
            .collect()
    } else {
        by_row
            .into_values()
            .map(|row_cells| DocTableRow { cells: row_cells })
            .collect()
    };
    DocTableData { rows }
}

/// Decodes one `HWPTAG_PARA_TEXT` UTF-16LE payload into a UTF-8 string preserving line breaks.
fn decode_hwp_para_text_structured(bytes: &[u8]) -> Result<String, ExtractDocumentError> {
    let pairs = bytes.as_chunks::<2>().0;
    let unit_at = |i: usize| pairs.get(i).copied().map(u16::from_le_bytes);
    let mut out = String::new();
    let mut idx = 0_usize;

    while idx < pairs.len() {
        let code = u16::from_le_bytes(pairs[idx]);
        match code {
            1..=3 | 11..=12 | 14..=18 | 21..=23 => {
                idx = idx.saturating_add(8);
            }
            9 => {
                append_bounded(&mut out, " ")?;
                let step = if unit_at(idx.saturating_add(7)) == Some(9) {
                    8
                } else {
                    1
                };
                idx = idx.saturating_add(step);
            }
            10 => {
                append_bounded(&mut out, "\n")?;
                idx = idx.saturating_add(1);
            }
            4..=8 | 19..=20 => {
                let step = if unit_at(idx.saturating_add(7)) == Some(code) {
                    8
                } else {
                    1
                };
                idx = idx.saturating_add(step);
            }
            30 | 31 => {
                append_bounded(&mut out, " ")?;
                idx = idx.saturating_add(1);
            }
            0 | 13 | 24..=29 => {
                idx = idx.saturating_add(1);
            }
            _ => {
                let (decoded, consumed) = decode_utf16le_at(pairs, idx);
                if let Some(ch) = decoded {
                    let mut ch_buf = [0_u8; 4];
                    append_bounded(&mut out, ch.encode_utf8(&mut ch_buf))?;
                }
                idx = idx.saturating_add(consumed.max(1));
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StrictRead {
    Complete,
    CleanEof,
}

/// Reads the next HWP 5.0 record strictly under `budget`, returning `Ok(None)` at clean EOF.
fn read_next_record<R: Read, F: Fn(u32) -> bool>(
    reader: &mut R,
    budget: &mut u64,
    records: &mut usize,
    payload: &mut Vec<u8>,
    want_payload: F,
) -> Result<Option<(u32, u32, bool)>, ExtractDocumentError> {
    let mut header_buf = [0_u8; 4];
    match read_exact_strict(reader, &mut header_buf, budget)? {
        StrictRead::CleanEof => return Ok(None),
        StrictRead::Complete => {}
    }
    *records = records.saturating_add(1);
    if *records > MAX_HWP_RECORDS {
        return Err(ExtractDocumentError::LimitsExceeded);
    }

    let header = u32::from_le_bytes(header_buf);
    let tag_id = header & 0x3FF;
    let level = (header >> 10) & 0x3FF;
    let raw_size = (header >> 20) & 0xFFF;
    let size = if raw_size == EXTENDED_RECORD_SIZE {
        let mut ext_buf = [0_u8; 4];
        match read_exact_strict(reader, &mut ext_buf, budget)? {
            StrictRead::Complete => u32::from_le_bytes(ext_buf),
            StrictRead::CleanEof => return Err(ExtractDocumentError::Corrupt),
        }
    } else {
        raw_size
    };

    let size_u64 = u64::from(size);
    if want_payload(tag_id) {
        let size_usize = usize::try_from(size).map_err(|_| ExtractDocumentError::Corrupt)?;
        if size_usize > MAX_PARA_RECORD_BYTES || size_u64 > *budget {
            return Err(ExtractDocumentError::LimitsExceeded);
        }
        payload.resize(size_usize, 0);
        match read_exact_strict(reader, payload, budget)? {
            StrictRead::Complete => Ok(Some((tag_id, level, true))),
            StrictRead::CleanEof => Err(ExtractDocumentError::Corrupt),
        }
    } else {
        skip_strict(reader, size_u64, budget)?;
        payload.clear();
        Ok(Some((tag_id, level, false)))
    }
}

fn read_exact_strict<R: Read>(
    reader: &mut R,
    buf: &mut [u8],
    budget: &mut u64,
) -> Result<StrictRead, ExtractDocumentError> {
    if buf.is_empty() {
        return Ok(StrictRead::Complete);
    }
    let want = u64::try_from(buf.len()).unwrap_or(u64::MAX);
    if want > *budget {
        // Distinguish exact-budget clean EOF from an overflow bomb.
        let mut probe = [0_u8; 1];
        return match reader.read(&mut probe) {
            Ok(0) => Ok(StrictRead::CleanEof),
            Ok(_) => Err(ExtractDocumentError::LimitsExceeded),
            Err(_) => Err(ExtractDocumentError::Corrupt),
        };
    }
    let mut filled = 0_usize;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                return if filled == 0 {
                    Ok(StrictRead::CleanEof)
                } else {
                    Err(ExtractDocumentError::Corrupt)
                };
            }
            Err(_) => return Err(ExtractDocumentError::Corrupt),
            Ok(read) => {
                filled += read;
                *budget = budget.saturating_sub(u64::try_from(read).unwrap_or(0));
            }
        }
    }
    Ok(StrictRead::Complete)
}

fn skip_strict<R: Read>(
    reader: &mut R,
    mut count: u64,
    budget: &mut u64,
) -> Result<(), ExtractDocumentError> {
    if count == 0 {
        return Ok(());
    }
    if count > *budget {
        return Err(ExtractDocumentError::LimitsExceeded);
    }
    let mut scratch = [0_u8; SKIP_CHUNK];
    while count > 0 {
        let take = usize::try_from(count).unwrap_or(SKIP_CHUNK).min(SKIP_CHUNK);
        match reader.read(&mut scratch[..take]) {
            Ok(0) | Err(_) => return Err(ExtractDocumentError::Corrupt),
            Ok(read) => {
                let read_u64 = u64::try_from(read).unwrap_or(0);
                count = count.saturating_sub(read_u64);
                *budget = budget.saturating_sub(read_u64);
            }
        }
    }
    Ok(())
}
