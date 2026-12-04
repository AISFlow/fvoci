//! Structured KS X 6101 OWPML (`.hwpx`) extractor producing headings, paragraphs, and tables.

use std::collections::HashMap;
use std::io::Cursor;

use zip::ZipArchive;

use super::document::{
    DocBuilder, DocTableCell, DocTableData, DocTableRow, DocumentFormat, ExtractDocumentError,
    ExtractedDocument, append_bounded, heading_level_from_style_name, normalize_paragraph_text,
    outline_level_to_heading, zip_entry_is_encrypted,
};
use super::xml::{TagKind, TextMode, local_name};
use super::xml_strict::{StructuredXmlHandler, XmlAttr, attr_value, parse_xml_strict};
use super::zip_docs::numbered_xml_parts;

const HWPX_MANIFEST: &str = "META-INF/manifest.xml";
const HWPX_ENCRYPTION: &str = "META-INF/encryption.xml";
const HWPX_HEADER: &str = "Contents/header.xml";
const MAX_STYLES: usize = 2_048;

/// Extracts a structured [`ExtractedDocument`] from an `.hwpx` ZIP archive.
pub(crate) fn extract_hwpx_document(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    names: &[String],
    budget: &mut u64,
) -> Result<ExtractedDocument, ExtractDocumentError> {
    check_hwpx_encryption(archive, names, budget)?;

    let styles = parse_hwpx_header(archive, names, budget)?;
    let sections = numbered_xml_parts(names, "Contents/section", ".xml");
    if sections.is_empty() {
        return Err(ExtractDocumentError::Corrupt);
    }

    let mut builder = DocBuilder::default();
    for section in &sections {
        if zip_entry_is_encrypted(archive, section) {
            return Err(ExtractDocumentError::Encrypted);
        }
        let file = archive
            .by_name(section)
            .map_err(|_| ExtractDocumentError::Corrupt)?;
        let mut handler = HwpxSectionHandler::new(&styles, &mut builder);
        parse_xml_strict(file, budget, &mut handler).map_err(ExtractDocumentError::from)?;
    }

    Ok(builder.finish(DocumentFormat::Hwpx))
}

fn check_hwpx_encryption(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    names: &[String],
    budget: &mut u64,
) -> Result<(), ExtractDocumentError> {
    if names.iter().any(|name| name == HWPX_ENCRYPTION) {
        return Err(ExtractDocumentError::Encrypted);
    }
    if names.iter().any(|name| name == HWPX_MANIFEST) {
        if zip_entry_is_encrypted(archive, HWPX_MANIFEST) {
            return Err(ExtractDocumentError::Encrypted);
        }
        let file = archive
            .by_name(HWPX_MANIFEST)
            .map_err(|_| ExtractDocumentError::Corrupt)?;
        let mut detector = ManifestEncryptionDetector::default();
        parse_xml_strict(file, budget, &mut detector).map_err(ExtractDocumentError::from)?;
        if detector.encrypted {
            return Err(ExtractDocumentError::Encrypted);
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
struct ManifestEncryptionDetector {
    encrypted: bool,
}

impl StructuredXmlHandler for ManifestEncryptionDetector {
    fn on_start(
        &mut self,
        name: &str,
        _attrs: &[XmlAttr],
        _kind: TagKind,
    ) -> Result<(), ExtractDocumentError> {
        if local_name(name) == "encryption-data" {
            self.encrypted = true;
            return Err(ExtractDocumentError::Encrypted);
        }
        Ok(())
    }

    fn on_end(&mut self, _name: &str) -> Result<(), ExtractDocumentError> {
        Ok(())
    }

    fn on_text(&mut self, _text: &str) -> Result<(), ExtractDocumentError> {
        Ok(())
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Skip
    }
}

#[derive(Debug, Default)]
struct HwpxStyles {
    para_pr_heading: HashMap<String, u8>,
    style_heading: HashMap<String, u8>,
}

fn parse_hwpx_header(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    names: &[String],
    budget: &mut u64,
) -> Result<HwpxStyles, ExtractDocumentError> {
    if !names.iter().any(|name| name == HWPX_HEADER) {
        return Ok(HwpxStyles::default());
    }
    if zip_entry_is_encrypted(archive, HWPX_HEADER) {
        return Err(ExtractDocumentError::Encrypted);
    }
    let file = archive
        .by_name(HWPX_HEADER)
        .map_err(|_| ExtractDocumentError::Corrupt)?;
    let mut handler = HeaderHandler::default();
    parse_xml_strict(file, budget, &mut handler).map_err(ExtractDocumentError::from)?;
    Ok(handler.finish())
}

#[derive(Debug)]
struct PendingStyle {
    id: String,
    para_pr_ref: Option<String>,
    name: Option<String>,
    eng_name: Option<String>,
}

#[derive(Debug, Default)]
struct HeaderHandler {
    current_para_pr_id: Option<String>,
    para_pr_heading: HashMap<String, u8>,
    pending_styles: Vec<PendingStyle>,
}

impl HeaderHandler {
    fn finish(self) -> HwpxStyles {
        let mut style_heading = HashMap::new();
        for style in self.pending_styles {
            let level = style
                .para_pr_ref
                .as_deref()
                .and_then(|id| self.para_pr_heading.get(id).copied())
                .or_else(|| {
                    style
                        .eng_name
                        .as_deref()
                        .and_then(heading_level_from_style_name)
                })
                .or_else(|| {
                    style
                        .name
                        .as_deref()
                        .and_then(heading_level_from_style_name)
                });
            if let Some(lvl) = level {
                style_heading.insert(style.id, lvl);
            }
        }
        HwpxStyles {
            para_pr_heading: self.para_pr_heading,
            style_heading,
        }
    }
}

impl StructuredXmlHandler for HeaderHandler {
    fn on_start(
        &mut self,
        name: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<(), ExtractDocumentError> {
        match local_name(name) {
            "paraPr" => {
                if kind == TagKind::Open
                    && self.para_pr_heading.len() < MAX_STYLES
                    && let Some(id) = attr_value(attrs, "id")
                {
                    self.current_para_pr_id = Some(id.to_owned());
                }
            }
            "heading" => {
                if let Some(para_id) = self.current_para_pr_id.as_ref()
                    && attr_value(attrs, "type")
                        .is_some_and(|kind_val| kind_val.eq_ignore_ascii_case("OUTLINE"))
                    && let Some(raw_level) = attr_value(attrs, "level")
                    && let Ok(num) = raw_level.trim().parse::<u32>()
                    && let Some(level) = outline_level_to_heading(num)
                {
                    self.para_pr_heading.insert(para_id.clone(), level);
                }
            }
            "style" => {
                let style_type = attr_value(attrs, "type");
                if (style_type.is_none() || style_type == Some("PARA"))
                    && self.pending_styles.len() < MAX_STYLES
                    && let Some(id) = attr_value(attrs, "id")
                {
                    self.pending_styles.push(PendingStyle {
                        id: id.to_owned(),
                        para_pr_ref: attr_value(attrs, "paraPrIDRef").map(str::to_owned),
                        name: attr_value(attrs, "name").map(str::to_owned),
                        eng_name: attr_value(attrs, "engName").map(str::to_owned),
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn on_end(&mut self, name: &str) -> Result<(), ExtractDocumentError> {
        if local_name(name) == "paraPr" {
            self.current_para_pr_id = None;
        }
        Ok(())
    }

    fn on_text(&mut self, _text: &str) -> Result<(), ExtractDocumentError> {
        Ok(())
    }

    fn text_mode(&self) -> TextMode {
        TextMode::Skip
    }
}

#[derive(Debug)]
struct HwpxPara {
    heading: Option<u8>,
    text: String,
    /// Table nesting depth at which this `<hp:p>` opened.
    table_depth: usize,
}

#[derive(Debug)]
struct HwpxCell {
    header: bool,
    col_addr: Option<u16>,
    colspan: u16,
    rowspan: u16,
    paragraphs: Vec<String>,
}

impl Default for HwpxCell {
    fn default() -> Self {
        Self {
            header: false,
            col_addr: None,
            colspan: 1,
            rowspan: 1,
            paragraphs: Vec::new(),
        }
    }
}

#[derive(Debug, Default)]
struct HwpxTable {
    rows: Vec<Vec<HwpxCell>>,
    active_row: Option<Vec<HwpxCell>>,
    active_cell: Option<HwpxCell>,
}

#[derive(Debug, Default)]
struct NestedRow {
    table_depth: usize,
    cells: Vec<String>,
    current_cell: String,
}

struct HwpxSectionHandler<'a> {
    styles: &'a HwpxStyles,
    builder: &'a mut DocBuilder,
    skip_depth: usize,
    switch_depth: usize,
    text_depth: usize,
    para_stack: Vec<HwpxPara>,
    table_depth: usize,
    active_table: Option<HwpxTable>,
    nested_rows: Vec<NestedRow>,
}

impl<'a> HwpxSectionHandler<'a> {
    fn new(styles: &'a HwpxStyles, builder: &'a mut DocBuilder) -> Self {
        Self {
            styles,
            builder,
            skip_depth: 0,
            switch_depth: 0,
            text_depth: 0,
            para_stack: Vec::new(),
            table_depth: 0,
            active_table: None,
            nested_rows: Vec::new(),
        }
    }

    fn resolve_heading(&self, attrs: &[XmlAttr]) -> Option<u8> {
        attr_value(attrs, "paraPrIDRef")
            .and_then(|id| self.styles.para_pr_heading.get(id).copied())
            .or_else(|| {
                attr_value(attrs, "styleIDRef")
                    .and_then(|id| self.styles.style_heading.get(id).copied())
            })
    }

    fn flush_enclosing_para_before_table(&mut self) -> Result<(), ExtractDocumentError> {
        let Some(para) = self.para_stack.last_mut() else {
            return Ok(());
        };
        if para.text.is_empty() || para.table_depth != self.table_depth {
            return Ok(());
        }
        let raw = std::mem::take(&mut para.text);
        if para.table_depth == 0 {
            if let Some(level) = para.heading {
                return self.builder.push_heading(level, &raw);
            }
            return self.builder.push_paragraph(&raw);
        }
        let text = normalize_paragraph_text(&raw);
        if text.is_empty() {
            return Ok(());
        }
        if para.table_depth == 1 {
            if self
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
        } else if let Some(row) = self
            .nested_rows
            .last_mut()
            .filter(|row| row.table_depth == para.table_depth)
        {
            self.builder
                .push_nested_cell_text(&mut row.current_cell, &text)?;
        }
        Ok(())
    }

    fn handle_table_start(
        &mut self,
        local: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<bool, ExtractDocumentError> {
        if local == "tbl" {
            if kind == TagKind::Open {
                self.flush_enclosing_para_before_table()?;
                if self.table_depth == 0 {
                    self.active_table = Some(HwpxTable::default());
                }
                self.table_depth = self.table_depth.saturating_add(1);
            }
            return Ok(true);
        }
        if self.table_depth == 1 {
            return self.handle_top_table_start(local, attrs, kind);
        }
        if self.table_depth > 1 {
            if local == "tr" {
                self.builder.charge_table_row()?;
                if kind == TagKind::Open {
                    self.nested_rows.push(NestedRow {
                        table_depth: self.table_depth,
                        ..NestedRow::default()
                    });
                }
                return Ok(true);
            }
            if local == "tc" {
                self.builder.charge_table_cell()?;
                if kind == TagKind::Open
                    && let Some(row) = self
                        .nested_rows
                        .last_mut()
                        .filter(|row| row.table_depth == self.table_depth)
                {
                    row.current_cell.clear();
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn handle_top_table_start(
        &mut self,
        local: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<bool, ExtractDocumentError> {
        if self.active_table.is_none() {
            return Ok(false);
        }
        match local {
            "tr" => {
                self.builder.charge_table_row()?;
                if kind == TagKind::Open
                    && let Some(table) = self.active_table.as_mut()
                {
                    table.active_row = Some(Vec::new());
                }
                return Ok(true);
            }
            "tc" => {
                self.builder.charge_table_cell()?;
                if kind == TagKind::Open {
                    let header = attr_value(attrs, "header")
                        .is_some_and(|val| val == "1" || val.eq_ignore_ascii_case("true"));
                    if let Some(table) = self.active_table.as_mut() {
                        table.active_cell = Some(HwpxCell {
                            header,
                            ..HwpxCell::default()
                        });
                    }
                }
                return Ok(true);
            }
            "cellAddr" => {
                if let Some(cell) = self
                    .active_table
                    .as_mut()
                    .and_then(|table| table.active_cell.as_mut())
                    && let Some(col) = attr_value(attrs, "colAddr")
                    && let Ok(parsed) = col.trim().parse::<u16>()
                {
                    cell.col_addr = Some(parsed);
                }
                return Ok(true);
            }
            "cellSpan" => {
                if let Some(cell) = self
                    .active_table
                    .as_mut()
                    .and_then(|table| table.active_cell.as_mut())
                {
                    if let Some(cs) = attr_value(attrs, "colSpan")
                        && let Ok(parsed) = cs.trim().parse::<u16>()
                    {
                        cell.colspan = parsed.clamp(1, 1000);
                    }
                    if let Some(rs) = attr_value(attrs, "rowSpan")
                        && let Ok(parsed) = rs.trim().parse::<u16>()
                    {
                        cell.rowspan = parsed.clamp(1, 1000);
                    }
                }
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }

    fn flush_para(&mut self, para: &HwpxPara) -> Result<(), ExtractDocumentError> {
        if para.table_depth == 1 {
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
        if para.table_depth > 1 {
            let text = normalize_paragraph_text(&para.text);
            if !text.is_empty()
                && let Some(row) = self
                    .nested_rows
                    .last_mut()
                    .filter(|row| row.table_depth == para.table_depth)
            {
                self.builder
                    .push_nested_cell_text(&mut row.current_cell, &text)?;
            }
            return Ok(());
        }
        if let Some(level) = para.heading {
            self.builder.push_heading(level, &para.text)
        } else {
            self.builder.push_paragraph(&para.text)
        }
    }

    fn handle_table_end(&mut self, local: &str) -> Result<(), ExtractDocumentError> {
        if local == "tbl" {
            if self.table_depth == 1
                && let Some(raw) = self.active_table.take()
            {
                let table = finalize_hwpx_table(raw);
                self.builder.push_table(table)?;
            }
            self.table_depth = self.table_depth.saturating_sub(1);
            return Ok(());
        }
        if self.table_depth == 1 {
            let Some(table) = self.active_table.as_mut() else {
                return Ok(());
            };
            if local == "tc" {
                if let (Some(row), Some(cell)) =
                    (table.active_row.as_mut(), table.active_cell.take())
                {
                    row.push(cell);
                }
            } else if local == "tr"
                && let Some(row) = table.active_row.take()
            {
                table.rows.push(row);
            }
        } else if self.table_depth > 1 {
            if local == "tc" {
                if let Some(row) = self
                    .nested_rows
                    .last_mut()
                    .filter(|row| row.table_depth == self.table_depth)
                {
                    row.cells.push(std::mem::take(&mut row.current_cell));
                }
            } else if local == "tr"
                && self
                    .nested_rows
                    .last()
                    .is_some_and(|row| row.table_depth == self.table_depth)
                && let Some(row) = self.nested_rows.pop()
            {
                self.finish_nested_row(row)?;
            }
        }
        Ok(())
    }

    fn finish_nested_row(&mut self, row: NestedRow) -> Result<(), ExtractDocumentError> {
        let non_empty: Vec<String> = row.cells.into_iter().filter(|c| !c.is_empty()).collect();
        if non_empty.is_empty() {
            return Ok(());
        }
        let join_bytes = non_empty.len().saturating_sub(1).saturating_mul(3);
        self.builder.charge_text_bytes(join_bytes)?;
        let line = non_empty.join(" | ");
        let parent_depth = self.table_depth;
        if let Some(parent_row) = self
            .nested_rows
            .iter_mut()
            .rev()
            .find(|candidate| candidate.table_depth < parent_depth)
        {
            // `line`'s bytes were charged as its paragraphs and separators came in: only the
            // space before it is new.
            if !parent_row.current_cell.is_empty() {
                self.builder.charge_text_bytes(1)?;
                parent_row.current_cell.push(' ');
            }
            parent_row.current_cell.push_str(&line);
            return Ok(());
        }
        if self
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
        Ok(())
    }
}

impl StructuredXmlHandler for HwpxSectionHandler<'_> {
    fn on_start(
        &mut self,
        name: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<(), ExtractDocumentError> {
        let local = local_name(name);
        if matches!(local, "header" | "footer") || (local == "case" && self.switch_depth > 0) {
            if kind == TagKind::Open {
                self.skip_depth = self.skip_depth.saturating_add(1);
            }
            return Ok(());
        }
        if self.skip_depth > 0 {
            return Ok(());
        }
        if local == "switch" {
            if kind == TagKind::Open {
                self.switch_depth = self.switch_depth.saturating_add(1);
            }
            return Ok(());
        }
        if self.handle_table_start(local, attrs, kind)? {
            return Ok(());
        }
        match local {
            "p" if kind == TagKind::Open => {
                let heading = if self.table_depth == 0 {
                    self.resolve_heading(attrs)
                } else {
                    None
                };
                self.para_stack.push(HwpxPara {
                    heading,
                    text: String::new(),
                    table_depth: self.table_depth,
                });
            }
            "t" if kind == TagKind::Open => {
                self.text_depth = self.text_depth.saturating_add(1);
            }
            "fwSpace" | "nbSpace" | "tab" => {
                if let Some(para) = self.para_stack.last_mut() {
                    append_bounded(&mut para.text, " ")?;
                }
            }
            "lineBreak" => {
                if let Some(para) = self.para_stack.last_mut() {
                    append_bounded(&mut para.text, "\n")?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn on_end(&mut self, name: &str) -> Result<(), ExtractDocumentError> {
        let local = local_name(name);
        if matches!(local, "header" | "footer") || (local == "case" && self.switch_depth > 0) {
            self.skip_depth = self.skip_depth.saturating_sub(1);
            return Ok(());
        }
        if self.skip_depth > 0 {
            return Ok(());
        }
        if local == "switch" {
            self.switch_depth = self.switch_depth.saturating_sub(1);
            return Ok(());
        }
        match local {
            "t" => self.text_depth = self.text_depth.saturating_sub(1),
            "p" => {
                if let Some(para) = self.para_stack.pop() {
                    self.flush_para(&para)?;
                }
            }
            _ => self.handle_table_end(local)?,
        }
        Ok(())
    }

    fn on_text(&mut self, text: &str) -> Result<(), ExtractDocumentError> {
        if let Some(para) = self.para_stack.last_mut() {
            append_bounded(&mut para.text, text)?;
        }
        Ok(())
    }

    fn text_mode(&self) -> TextMode {
        if self.skip_depth == 0 && self.text_depth > 0 {
            TextMode::Emit
        } else {
            TextMode::Skip
        }
    }
}

fn finalize_hwpx_table(raw: HwpxTable) -> DocTableData {
    let mut rows = Vec::with_capacity(raw.rows.len());
    for mut raw_row in raw.rows {
        if raw_row.iter().all(|cell| cell.col_addr.is_some()) {
            raw_row.sort_by_key(|cell| cell.col_addr.unwrap_or(u16::MAX));
        }
        let cells = raw_row
            .into_iter()
            .map(|cell| DocTableCell {
                header: cell.header,
                colspan: cell.colspan.max(1),
                rowspan: cell.rowspan.max(1),
                paragraphs: cell.paragraphs,
            })
            .collect();
        rows.push(DocTableRow { cells });
    }
    DocTableData { rows }
}
