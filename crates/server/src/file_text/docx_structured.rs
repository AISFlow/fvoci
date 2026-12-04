//! Structured OOXML (`.docx`) extractor producing headings, paragraphs, and tables.

mod xml_ns;

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use zip::ZipArchive;

use self::xml_ns::{AltStack, NsScopeStack};
use super::document::{
    DocBuilder, DocTableCell, DocTableData, DocTableRow, DocumentFormat, ExtractDocumentError,
    ExtractedDocument, append_bounded, heading_level_from_style_name, normalize_paragraph_text,
    outline_level_to_heading, zip_entry_is_encrypted,
};
use super::xml::{TagKind, TextMode};
use super::xml_strict::{StructuredXmlHandler, XmlAttr, parse_xml_strict};
use super::zip_docs::DOCX_MAIN;

const DOCX_STYLES: &str = "word/styles.xml";
const MAX_STYLES: usize = 2_048;
const MAX_STYLE_INHERITANCE: usize = 16;
/// Maximum logical column slots tracked for OOXML `<w:vMerge>` vertical merge resolution.
/// Tables wider than `TABLE_MAX_COLUMNS` (20) degrade to paragraphs, so capping vMerge
/// tracking well above 20 prevents `gridSpan` amplification while preserving merges.
const MAX_VMERGE_COLS: usize = 256;

/// Extracts a structured [`ExtractedDocument`] from a `.docx` ZIP archive.
pub(crate) fn extract_docx_document(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    names: &[String],
    budget: &mut u64,
) -> Result<ExtractedDocument, ExtractDocumentError> {
    if zip_entry_is_encrypted(archive, DOCX_MAIN) {
        return Err(ExtractDocumentError::Encrypted);
    }
    let styles = if names.iter().any(|name| name == DOCX_STYLES) {
        if zip_entry_is_encrypted(archive, DOCX_STYLES) {
            return Err(ExtractDocumentError::Encrypted);
        }
        let file = archive
            .by_name(DOCX_STYLES)
            .map_err(|_| ExtractDocumentError::Corrupt)?;
        let mut style_handler = StylesHandler::default();
        parse_xml_strict(file, budget, &mut style_handler).map_err(ExtractDocumentError::from)?;
        style_handler.resolve_heading_levels()
    } else {
        HashMap::new()
    };

    let file = archive
        .by_name(DOCX_MAIN)
        .map_err(|_| ExtractDocumentError::Corrupt)?;
    let mut handler = DocxBodyHandler::new(styles);
    parse_xml_strict(file, budget, &mut handler).map_err(ExtractDocumentError::from)?;
    Ok(handler.finish())
}

/// Explicit outline level declared on a style or paragraph.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum OutlineSpec {
    /// No `<w:outlineLvl>` declared; inherit from base style or fall back to style name.
    #[default]
    Inherit,
    /// Explicitly marked as body text (`outlineLvl >= 9`).
    BodyText,
    /// Explicitly marked as heading level `1..=3`.
    Heading(u8),
}

impl OutlineSpec {
    fn from_raw(level: u32) -> Self {
        outline_level_to_heading(level).map_or(Self::BodyText, Self::Heading)
    }
}

#[derive(Debug, Default)]
struct StyleEntry {
    name: Option<String>,
    based_on: Option<String>,
    outline: OutlineSpec,
}

#[derive(Debug, Default)]
struct StylesHandler {
    ns: NsScopeStack,
    alt: AltStack,
    styles: HashMap<String, StyleEntry>,
    current_id: Option<String>,
    current: StyleEntry,
    in_p_pr: bool,
}

impl StylesHandler {
    fn resolve_heading_levels(&self) -> HashMap<String, OutlineSpec> {
        let mut resolved = HashMap::new();
        for style_id in self.styles.keys() {
            let spec = self.resolve_one(style_id);
            if spec != OutlineSpec::Inherit {
                resolved.insert(style_id.clone(), spec);
            }
        }
        resolved
    }

    fn resolve_one(&self, style_id: &str) -> OutlineSpec {
        let mut cursor = Some(style_id);
        for _ in 0..MAX_STYLE_INHERITANCE {
            let Some(id) = cursor else {
                return OutlineSpec::Inherit;
            };
            let Some(entry) = self.styles.get(id) else {
                return OutlineSpec::Inherit;
            };
            match entry.outline {
                OutlineSpec::Heading(level) => return OutlineSpec::Heading(level),
                OutlineSpec::BodyText => return OutlineSpec::BodyText,
                OutlineSpec::Inherit => {}
            }
            if let Some(name) = entry.name.as_deref()
                && let Some(level) = heading_level_from_style_name(name)
            {
                return OutlineSpec::Heading(level);
            }
            if let Some(level) = heading_level_from_style_name(id) {
                return OutlineSpec::Heading(level);
            }
            cursor = entry.based_on.as_deref();
        }
        OutlineSpec::Inherit
    }
}

impl StylesHandler {
    fn handle_start(&mut self, name: &str, attrs: &[XmlAttr], kind: TagKind) {
        let mc = self.ns.mc_tag(name);
        if self.alt.on_start(&self.ns, mc, attrs, kind) || self.alt.is_skipping() {
            return;
        }
        let Some(word) = self.ns.word_tag(name) else {
            return;
        };
        if word == "style" {
            let style_type = self.ns.word_attr(attrs, "type");
            if (style_type.is_none() || style_type == Some("paragraph"))
                && let Some(id) = self.ns.word_attr(attrs, "styleId")
                && self.styles.len() < MAX_STYLES
            {
                self.current_id = Some(id.to_owned());
                self.current = StyleEntry::default();
                if kind == TagKind::SelfClosing
                    && let Some(id) = self.current_id.take()
                {
                    self.styles.insert(id, std::mem::take(&mut self.current));
                }
            }
            return;
        }
        if self.current_id.is_none() {
            return;
        }
        match word {
            "pPr" if kind == TagKind::Open => self.in_p_pr = true,
            "name" => self.current.name = self.ns.word_attr(attrs, "val").map(str::to_owned),
            "basedOn" => self.current.based_on = self.ns.word_attr(attrs, "val").map(str::to_owned),
            "outlineLvl" if self.in_p_pr => {
                if let Some(num) = self
                    .ns
                    .word_attr(attrs, "val")
                    .and_then(|raw| raw.trim().parse::<u32>().ok())
                {
                    self.current.outline = OutlineSpec::from_raw(num);
                }
            }
            _ => {}
        }
    }
}

impl StructuredXmlHandler for StylesHandler {
    fn on_start(
        &mut self,
        name: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<(), ExtractDocumentError> {
        let checkpoint = self.ns.enter_tag(attrs);
        self.handle_start(name, attrs, kind);
        self.ns.finish_start(checkpoint, kind);
        Ok(())
    }

    fn on_end(&mut self, name: &str) -> Result<(), ExtractDocumentError> {
        if !self.alt.on_end() && !self.alt.is_skipping() {
            match self.ns.word_tag(name) {
                Some("pPr") => self.in_p_pr = false,
                Some("style") => {
                    if let Some(id) = self.current_id.take() {
                        self.in_p_pr = false;
                        self.styles.insert(id, std::mem::take(&mut self.current));
                    }
                }
                _ => {}
            }
        }
        self.ns.pop_frame();
        Ok(())
    }

    fn on_text(&mut self, _text: &str) -> Result<(), ExtractDocumentError> {
        Ok(())
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Skip
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VMerge {
    None,
    Restart,
    Continue,
}

#[derive(Debug, Default)]
struct ActivePara {
    style_id: Option<String>,
    outline_override: OutlineSpec,
    text: String,
    in_p_pr: bool,
}

#[derive(Debug)]
struct RawCell {
    colspan: u16,
    vmerge: VMerge,
    paragraphs: Vec<String>,
    in_tc_pr: bool,
}

impl Default for RawCell {
    fn default() -> Self {
        Self {
            colspan: 1,
            vmerge: VMerge::None,
            paragraphs: Vec::new(),
            in_tc_pr: false,
        }
    }
}

#[derive(Debug, Default)]
struct RawRow {
    header: bool,
    in_tr_pr: bool,
    cells: Vec<RawCell>,
}

#[derive(Debug, Default)]
struct RawTable {
    rows: Vec<RawRow>,
    active_row: Option<RawRow>,
    active_cell: Option<RawCell>,
}

#[derive(Debug, Default)]
struct NestedRow {
    cells: Vec<String>,
    current_cell: String,
}

#[derive(Debug)]
struct DocxBodyHandler {
    ns: NsScopeStack,
    styles: HashMap<String, OutlineSpec>,
    builder: DocBuilder,
    in_body: bool,
    skip_depth: usize,
    alt: AltStack,
    text_depth: usize,
    para_stack: Vec<ActivePara>,
    table_depth: usize,
    active_table: Option<RawTable>,
    nested_rows: Vec<NestedRow>,
}

impl DocxBodyHandler {
    fn new(styles: HashMap<String, OutlineSpec>) -> Self {
        Self {
            ns: NsScopeStack::default(),
            styles,
            builder: DocBuilder::default(),
            in_body: false,
            skip_depth: 0,
            alt: AltStack::default(),
            text_depth: 0,
            para_stack: Vec::new(),
            table_depth: 0,
            active_table: None,
            nested_rows: Vec::new(),
        }
    }

    fn finish(self) -> ExtractedDocument {
        self.builder.finish(DocumentFormat::Docx)
    }

    fn resolve_heading(&self, para: &ActivePara) -> Option<u8> {
        match para.outline_override {
            OutlineSpec::Heading(level) => return Some(level),
            OutlineSpec::BodyText => return None,
            OutlineSpec::Inherit => {}
        }
        let style_id = para.style_id.as_deref()?;
        match self.styles.get(style_id).copied() {
            Some(OutlineSpec::Heading(level)) => Some(level),
            Some(OutlineSpec::BodyText) => None,
            Some(OutlineSpec::Inherit) | None => heading_level_from_style_name(style_id),
        }
    }

    fn handle_table_start(
        &mut self,
        word: Option<&str>,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<bool, ExtractDocumentError> {
        if word == Some("tbl") {
            if kind == TagKind::Open {
                self.table_depth = self.table_depth.saturating_add(1);
                if self.table_depth == 1 {
                    self.active_table = Some(RawTable::default());
                }
            }
            return Ok(true);
        }
        if self.table_depth == 1 {
            return self.handle_top_table_start(word, attrs, kind);
        }
        if self.table_depth > 1 {
            match word {
                Some("tr") => {
                    self.builder.charge_table_row()?;
                    if kind == TagKind::Open {
                        self.nested_rows.push(NestedRow::default());
                    }
                    return Ok(true);
                }
                Some("tc") => {
                    self.builder.charge_table_cell()?;
                    if kind == TagKind::Open
                        && let Some(row) = self.nested_rows.last_mut()
                    {
                        row.current_cell.clear();
                    }
                    return Ok(true);
                }
                _ => {}
            }
        }
        Ok(false)
    }

    fn handle_top_table_start(
        &mut self,
        word: Option<&str>,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<bool, ExtractDocumentError> {
        let Some(word) = word else {
            return Ok(false);
        };
        if self.active_table.is_none() {
            return Ok(false);
        }
        if word == "tr" {
            self.builder.charge_table_row()?;
            if kind == TagKind::Open
                && let Some(table) = self.active_table.as_mut()
            {
                table.active_row = Some(RawRow::default());
            }
            return Ok(true);
        }
        if word == "tc" {
            self.builder.charge_table_cell()?;
            if kind == TagKind::Open
                && let Some(table) = self.active_table.as_mut()
            {
                table.active_cell = Some(RawCell::default());
            }
            return Ok(true);
        }
        let val_attr = self.ns.word_attr(attrs, "val");
        let Some(table) = self.active_table.as_mut() else {
            return Ok(false);
        };
        match word {
            "trPr" if kind == TagKind::Open => {
                if let Some(row) = table.active_row.as_mut() {
                    row.in_tr_pr = true;
                }
            }
            "tblHeader" => {
                if let Some(row) = table.active_row.as_mut()
                    && row.in_tr_pr
                    && val_attr != Some("0")
                    && val_attr != Some("false")
                {
                    row.header = true;
                }
            }
            "tcPr" if kind == TagKind::Open => {
                if let Some(cell) = table.active_cell.as_mut() {
                    cell.in_tc_pr = true;
                }
            }
            "gridSpan" => {
                if let Some(cell) = table.active_cell.as_mut()
                    && cell.in_tc_pr
                    && let Some(span) = val_attr.and_then(|v| v.trim().parse::<u16>().ok())
                {
                    cell.colspan = span.clamp(1, 1000);
                }
            }
            "vMerge" => {
                if let Some(cell) = table.active_cell.as_mut()
                    && cell.in_tc_pr
                {
                    cell.vmerge = if val_attr == Some("restart") {
                        VMerge::Restart
                    } else {
                        VMerge::Continue
                    };
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn flush_paragraph(&mut self, para: &ActivePara) -> Result<(), ExtractDocumentError> {
        if self.table_depth == 1 {
            let text = normalize_paragraph_text(&para.text);
            if !text.is_empty()
                && self
                    .active_table
                    .as_ref()
                    .and_then(|table| table.active_cell.as_ref())
                    .is_some()
            {
                self.builder.charge_table_paragraph(text.len())?;
                if let Some(cell) = self
                    .active_table
                    .as_mut()
                    .and_then(|table| table.active_cell.as_mut())
                {
                    cell.paragraphs.push(text);
                }
            }
            return Ok(());
        }
        if self.table_depth > 1 {
            let text = normalize_paragraph_text(&para.text);
            if !text.is_empty()
                && let Some(row) = self.nested_rows.last_mut()
            {
                self.builder
                    .push_nested_cell_text(&mut row.current_cell, &text)?;
            }
            return Ok(());
        }
        if let Some(level) = self.resolve_heading(para) {
            self.builder.push_heading(level, &para.text)
        } else {
            self.builder.push_paragraph(&para.text)
        }
    }
}

impl DocxBodyHandler {
    fn is_skipped_word(word: Option<&str>) -> bool {
        matches!(
            word,
            Some("del" | "moveFrom" | "instrText" | "delInstrText")
        )
    }

    fn handle_body_start(
        &mut self,
        name: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<(), ExtractDocumentError> {
        let word = self.ns.word_tag(name);
        let mc = self.ns.mc_tag(name);
        if self.skip_depth > 0 {
            self.alt.note_skipped_open(kind);
            if kind == TagKind::Open && Self::is_skipped_word(word) {
                self.skip_depth = self.skip_depth.saturating_add(1);
            }
            return Ok(());
        }
        if self.alt.on_start(&self.ns, mc, attrs, kind) || self.alt.is_skipping() {
            return Ok(());
        }
        if word == Some("body") {
            if kind == TagKind::Open {
                self.in_body = true;
            }
            return Ok(());
        }
        if !self.in_body {
            return Ok(());
        }
        if Self::is_skipped_word(word) {
            if kind == TagKind::Open {
                self.skip_depth = self.skip_depth.saturating_add(1);
            }
            return Ok(());
        }
        if self.handle_table_start(word, attrs, kind)? {
            return Ok(());
        }
        if word == Some("p") {
            if kind == TagKind::Open {
                self.para_stack.push(ActivePara::default());
            }
            return Ok(());
        }
        let val_attr = self.ns.word_attr(attrs, "val");
        if let Some(para) = self.para_stack.last_mut() {
            match word {
                Some("pPr") if kind == TagKind::Open => para.in_p_pr = true,
                Some("pStyle") if para.in_p_pr => para.style_id = val_attr.map(str::to_owned),
                Some("outlineLvl") if para.in_p_pr => {
                    if let Some(num) = val_attr.and_then(|raw| raw.trim().parse::<u32>().ok()) {
                        para.outline_override = OutlineSpec::from_raw(num);
                    }
                }
                Some("t") if kind == TagKind::Open => {
                    self.text_depth = self.text_depth.saturating_add(1);
                }
                Some("tab") => append_bounded(&mut para.text, " ")?,
                Some("br" | "cr") => append_bounded(&mut para.text, "\n")?,
                _ => {}
            }
        }
        Ok(())
    }

    fn handle_body_end(&mut self, name: &str) -> Result<(), ExtractDocumentError> {
        let word = self.ns.word_tag(name);
        if self.skip_depth > 0 {
            self.alt.note_skipped_close();
            if Self::is_skipped_word(word) {
                self.skip_depth = self.skip_depth.saturating_sub(1);
            }
            return Ok(());
        }
        if self.alt.on_end() || self.alt.is_skipping() {
            return Ok(());
        }
        if word == Some("body") {
            self.in_body = false;
            return Ok(());
        }
        if !self.in_body {
            return Ok(());
        }
        match word {
            Some("t") => {
                self.text_depth = self.text_depth.saturating_sub(1);
                Ok(())
            }
            Some("pPr") => {
                if let Some(para) = self.para_stack.last_mut() {
                    para.in_p_pr = false;
                }
                Ok(())
            }
            Some("p") => {
                if let Some(para) = self.para_stack.pop() {
                    self.flush_paragraph(&para)?;
                }
                Ok(())
            }
            _ => self.handle_table_end(word),
        }
    }
}

impl StructuredXmlHandler for DocxBodyHandler {
    fn on_start(
        &mut self,
        name: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<(), ExtractDocumentError> {
        let checkpoint = self.ns.enter_tag(attrs);
        let result = self.handle_body_start(name, attrs, kind);
        self.ns.finish_start(checkpoint, kind);
        result
    }

    fn on_end(&mut self, name: &str) -> Result<(), ExtractDocumentError> {
        let result = self.handle_body_end(name);
        self.ns.pop_frame();
        result
    }

    fn on_text(&mut self, text: &str) -> Result<(), ExtractDocumentError> {
        if let Some(para) = self.para_stack.last_mut() {
            append_bounded(&mut para.text, text)?;
        }
        Ok(())
    }

    fn text_mode(&self) -> TextMode {
        if self.in_body && self.skip_depth == 0 && !self.alt.is_skipping() && self.text_depth > 0 {
            TextMode::Emit
        } else {
            TextMode::Skip
        }
    }
}

impl DocxBodyHandler {
    fn handle_table_end(&mut self, word: Option<&str>) -> Result<(), ExtractDocumentError> {
        let Some(word) = word else {
            return Ok(());
        };
        if word == "tbl" {
            if self.table_depth == 1
                && let Some(raw) = self.active_table.take()
            {
                let resolved = resolve_docx_table(raw);
                self.builder.push_table(resolved)?;
            }
            self.table_depth = self.table_depth.saturating_sub(1);
            return Ok(());
        }
        if self.table_depth == 1 {
            let Some(table) = self.active_table.as_mut() else {
                return Ok(());
            };
            match word {
                "tcPr" => {
                    if let Some(cell) = table.active_cell.as_mut() {
                        cell.in_tc_pr = false;
                    }
                }
                "tc" => {
                    if let (Some(row), Some(cell)) =
                        (table.active_row.as_mut(), table.active_cell.take())
                    {
                        row.cells.push(cell);
                    }
                }
                "trPr" => {
                    if let Some(row) = table.active_row.as_mut() {
                        row.in_tr_pr = false;
                    }
                }
                "tr" => {
                    if let Some(row) = table.active_row.take() {
                        table.rows.push(row);
                    }
                }
                _ => {}
            }
        } else if self.table_depth > 1 {
            if word == "tc" {
                if let Some(row) = self.nested_rows.last_mut() {
                    let cell_text = std::mem::take(&mut row.current_cell);
                    row.cells.push(cell_text);
                }
            } else if word == "tr"
                && let Some(row) = self.nested_rows.pop()
            {
                let line = row
                    .cells
                    .into_iter()
                    .filter(|cell| !cell.is_empty())
                    .collect::<Vec<_>>()
                    .join(" | ");
                if !line.is_empty()
                    && self
                        .active_table
                        .as_ref()
                        .and_then(|table| table.active_cell.as_ref())
                        .is_some()
                {
                    self.builder.charge_table_paragraph(0)?;
                    if let Some(outer_cell) = self
                        .active_table
                        .as_mut()
                        .and_then(|table| table.active_cell.as_mut())
                    {
                        outer_cell.paragraphs.push(line);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Converts raw OOXML table rows (using `<w:gridSpan>` and `<w:vMerge>`) into
/// [`DocTableData`] with explicit `colspan` and `rowspan` values.
fn resolve_docx_table(raw: RawTable) -> DocTableData {
    let mut rows: Vec<DocTableRow> = Vec::with_capacity(raw.rows.len());
    let mut active_vmerge: Vec<Option<(usize, usize)>> = Vec::new();

    for raw_row in raw.rows {
        let row_idx = rows.len();
        let mut out_cells: Vec<DocTableCell> = Vec::with_capacity(raw_row.cells.len());
        let mut incremented: HashSet<(usize, usize)> = HashSet::new();
        let mut col = 0_usize;

        for raw_cell in raw_row.cells {
            let colspan = usize::from(raw_cell.colspan.max(1));
            let track_end = col.saturating_add(colspan).min(MAX_VMERGE_COLS);
            if active_vmerge.len() < track_end {
                active_vmerge.resize(track_end, None);
            }
            if raw_cell.vmerge == VMerge::Continue
                && let Some(&(orig_row, orig_col)) = active_vmerge.get(col).and_then(Option::as_ref)
            {
                if incremented.insert((orig_row, orig_col))
                    && let Some(origin) = rows
                        .get_mut(orig_row)
                        .and_then(|row| row.cells.get_mut(orig_col))
                {
                    origin.rowspan = origin.rowspan.saturating_add(1);
                    origin.paragraphs.extend(raw_cell.paragraphs);
                }
                col = col.saturating_add(colspan);
                continue;
            }
            let cell_idx = out_cells.len();
            out_cells.push(DocTableCell {
                header: raw_row.header,
                colspan: raw_cell.colspan.max(1),
                rowspan: 1,
                paragraphs: raw_cell.paragraphs,
            });
            let marker = if raw_cell.vmerge == VMerge::Restart {
                Some((row_idx, cell_idx))
            } else {
                None
            };
            if col < track_end {
                active_vmerge[col..track_end].fill(marker);
            }
            col = col.saturating_add(colspan);
        }
        rows.push(DocTableRow { cells: out_cells });
    }
    DocTableData { rows }
}
