//! Synthetic document fixture builders for unit and integration tests.
//!
//! Generates minimal valid `.docx`, `.hwpx`, `.hwp` (compressed and uncompressed), and
//! `.doc` (CP1252 + UTF-16LE Piece Table) payloads wholly in memory without copying any
//! external user files.

use std::io::{Cursor, Write as _};

use flate2::Compression;
use flate2::write::DeflateEncoder;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::cfb::CFB_SIGNATURE;

const SECTOR_SIZE: usize = 512;
const ENTRIES_PER_FAT_SECTOR: usize = SECTOR_SIZE / 4;
const MINI_SECTOR_SIZE: usize = 64;
const MINI_CUTOFF: usize = 4_096;
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const FREE_SECT: u32 = 0xFFFF_FFFF;
const FAT_SECT: u32 = 0xFFFF_FFFD;
const NO_STREAM: u32 = 0xFFFF_FFFF;

/// A `(name, bytes)` stream entry inside a synthetic CFB container.
pub type CfbStream<'a> = (&'a str, &'a [u8]);
/// A `(storage_name, child_streams)` sub-storage inside a synthetic CFB container.
pub type CfbChildStorage<'a> = (&'a str, &'a [CfbStream<'a>]);

/// Which Word binary table stream (`0Table` or `1Table`) holds the piece table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocTable {
    /// Use `0Table` (`fWhichTblStm = 0`).
    Table0,
    /// Use `1Table` (`fWhichTblStm = 1`).
    Table1,
}

/// Whether a synthetic `.doc` fixture sets the `fEncrypted` FIB flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocProtection {
    /// Unencrypted document.
    Plain,
    /// Encrypted document (`fEncrypted = 1`).
    Encrypted,
}

/// Builds a synthetic ZIP archive from `(entry_name, raw_bytes)` pairs using DEFLATE.
///
/// # Panics
///
/// Panics if writing to the in-memory ZIP archive fails.
#[must_use]
pub fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for &(name, data) in entries {
            writer
                .start_file(name, options)
                .expect("synthetic zip entry starts");
            writer.write_all(data).expect("synthetic zip entry writes");
        }
        writer.finish().expect("synthetic zip finishes");
    }
    cursor.into_inner()
}

/// Builds a minimal synthetic `.docx` containing `word/document.xml` and optional extra parts.
#[must_use]
pub fn build_docx(document_xml: &str, extra_parts: &[(&str, &str)]) -> Vec<u8> {
    let mut entries: Vec<(&str, &[u8])> = Vec::with_capacity(extra_parts.len() + 1);
    entries.push(("word/document.xml", document_xml.as_bytes()));
    for &(name, xml) in extra_parts {
        entries.push((name, xml.as_bytes()));
    }
    build_zip(&entries)
}

/// Builds a simple synthetic `.docx` from plain paragraphs.
#[must_use]
pub fn build_simple_docx(paragraphs: &[&str]) -> Vec<u8> {
    let mut body = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for para in paragraphs {
        body.push_str("<w:p><w:r><w:t>");
        body.push_str(&escape_xml(para));
        body.push_str("</w:t></w:r></w:p>");
    }
    body.push_str("</w:body></w:document>");
    build_docx(&body, &[])
}

/// Builds a synthetic `.hwpx` package with `mimetype`, `Contents/content.hpf`, and numbered sections.
///
/// # Panics
///
/// Panics if writing to the in-memory ZIP archive fails.
#[must_use]
pub fn build_hwpx(sections: &[&str]) -> Vec<u8> {
    build_hwpx_with_parts(sections, &[])
}

/// Builds a synthetic `.hwpx` package with optional extra entries (such as
/// `Contents/header.xml` or `META-INF/manifest.xml`).
///
/// # Panics
///
/// Panics if writing to the in-memory ZIP archive fails.
#[must_use]
pub fn build_hwpx_with_parts(sections: &[&str], extra_parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let deflated =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        writer
            .start_file("mimetype", stored)
            .expect("mimetype entry starts");
        writer
            .write_all(b"application/hwp+zip")
            .expect("mimetype writes");
        writer
            .start_file("Contents/content.hpf", deflated)
            .expect("manifest entry starts");
        writer
            .write_all(b"<opf:package/>")
            .expect("manifest writes");
        for &(name, data) in extra_parts {
            writer
                .start_file(name, deflated)
                .expect("extra hwpx entry starts");
            writer.write_all(data).expect("extra hwpx entry writes");
        }
        for (idx, section_xml) in sections.iter().enumerate() {
            let name = format!("Contents/section{idx}.xml");
            writer
                .start_file(name, deflated)
                .expect("section entry starts");
            writer
                .write_all(section_xml.as_bytes())
                .expect("section writes");
        }
        writer.finish().expect("hwpx finishes");
    }
    cursor.into_inner()
}

/// Builds a synthetic password-encrypted `.hwpx` using ODF `META-INF/manifest.xml`
/// `<odf:encryption-data>` metadata matching Hancom / KS X 6101 encrypted packages.
#[must_use]
pub fn build_encrypted_hwpx() -> Vec<u8> {
    let manifest = br#"<?xml version="1.0" encoding="UTF-8"?><odf:manifest xmlns:odf="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><odf:file-entry odf:full-path="Contents/section0.xml"><odf:encryption-data odf:checksum-type="SHA1"><odf:algorithm odf:algorithm-name="http://www.w3.org/2001/04/xmlenc#aes256-cbc"/></odf:encryption-data></odf:file-entry></odf:manifest>"#;
    build_hwpx_with_parts(
        &["ENCRYPTED_CIPHERTEXT_BYTES"],
        &[("META-INF/manifest.xml", manifest.as_slice())],
    )
}

/// Builds a synthetic password-encrypted `.docx` wrapped in an OLE2 CFB container with
/// `EncryptionInfo` and `EncryptedPackage` streams.
#[must_use]
pub fn build_encrypted_docx_cfb() -> Vec<u8> {
    build_cfb_v3(
        &[
            ("EncryptionInfo", b"\x04\x00\x04\x00\x40\x00\x00\x00"),
            ("EncryptedPackage", b"CIPHERTEXT_OOXML_PACKAGE"),
        ],
        None,
    )
}

/// Builds a simple synthetic `.hwpx` from plain paragraphs in `section0.xml`.
#[must_use]
pub fn build_simple_hwpx(paragraphs: &[&str]) -> Vec<u8> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">"#,
    );
    for para in paragraphs {
        xml.push_str("<hp:p><hp:run><hp:t>");
        xml.push_str(&escape_xml(para));
        xml.push_str("</hp:t></hp:run></hp:p>");
    }
    xml.push_str("</hs:sec>");
    build_hwpx(&[&xml])
}

/// Encodes one HWP 5.0 record (`tag_id`, `level`, `payload`).
///
/// # Panics
///
/// Panics if `payload.len()` exceeds `u32::MAX`.
#[must_use]
pub fn hwp_record(tag_id: u32, level: u32, payload: &[u8]) -> Vec<u8> {
    let size = u32::try_from(payload.len()).expect("record payload fits u32");
    let mut out = Vec::with_capacity(payload.len() + 8);
    if size < 0x0FFF {
        let header = (tag_id & 0x3FF) | ((level & 0x3FF) << 10) | ((size & 0xFFF) << 20);
        out.extend_from_slice(&header.to_le_bytes());
    } else {
        let header = (tag_id & 0x3FF) | ((level & 0x3FF) << 10) | (0x0FFF_u32 << 20);
        out.extend_from_slice(&header.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
    }
    out.extend_from_slice(payload);
    out
}

/// Encodes an `HWPTAG_PARA_TEXT` (tag 67) record from UTF-16 code units.
#[must_use]
pub fn hwp_para_text_units(units: &[u16]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(units.len() * 2);
    for &unit in units {
        payload.extend_from_slice(&unit.to_le_bytes());
    }
    hwp_record(67, 0, &payload)
}

/// Encodes a plain UTF-8 string into an `HWPTAG_PARA_TEXT` record ending with `0x000D`.
#[must_use]
pub fn hwp_para_text(text: &str) -> Vec<u8> {
    hwp_para_text_at(0, text)
}

/// Encodes a plain UTF-8 string into an `HWPTAG_PARA_TEXT` record at `level`.
#[must_use]
pub fn hwp_para_text_at(level: u32, text: &str) -> Vec<u8> {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    units.push(0x000D);
    let mut payload = Vec::with_capacity(units.len() * 2);
    for unit in units {
        payload.extend_from_slice(&unit.to_le_bytes());
    }
    hwp_record(67, level, &payload)
}

/// Encodes an `HWPTAG_PARA_SHAPE` (tag 25) record with optional 0-based outline heading level.
#[must_use]
pub fn hwp_para_shape(outline_level: Option<u32>) -> Vec<u8> {
    let mut payload = vec![0_u8; 42];
    if let Some(level) = outline_level {
        let prop1 = (1_u32 << 23) | ((level & 0x7) << 25);
        payload[0..4].copy_from_slice(&prop1.to_le_bytes());
    }
    hwp_record(25, 0, &payload)
}

/// Encodes an `HWPTAG_PARA_HEADER` (tag 66) record referencing `para_shape_id` and `style_id`.
#[must_use]
pub fn hwp_para_header(level: u32, para_shape_id: u16, style_id: u8) -> Vec<u8> {
    let mut payload = vec![0_u8; 22];
    payload[8..10].copy_from_slice(&para_shape_id.to_le_bytes());
    payload[10] = style_id;
    hwp_record(66, level, &payload)
}

/// Header-row repeat mode for [`hwp_table_records`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HwpTableHeader {
    /// Standard data rows without repeating header flag.
    Plain,
    /// First row marked with HWP 5.0 "repeat title row" flag.
    RepeatFirstRow,
}

/// Cell specification for [`hwp_table_records`]: `(row, col, colspan, rowspan, paragraphs)`.
pub type HwpTableCellSpec<'a> = (u16, u16, u16, u16, &'a [&'a str]);

/// Encodes an HWP 5.0 table (`HWPTAG_CTRL_HEADER("tbl ")` + `HWPTAG_TABLE` + cell
/// `HWPTAG_LIST_HEADER` and paragraph records) anchored at `ctrl_level`.
#[must_use]
pub fn hwp_table_records(
    ctrl_level: u32,
    header: HwpTableHeader,
    row_count: u16,
    col_count: u16,
    cells: &[HwpTableCellSpec<'_>],
) -> Vec<u8> {
    let mut out = Vec::new();
    // Anchor paragraph holding extended control 11 ("tbl ").
    let anchor_level = ctrl_level.saturating_sub(1);
    out.extend_from_slice(&hwp_para_header(anchor_level, 0, 0));
    let mut anchor_units = vec![0x000B_u16, 0, 0, 0, 0, 0, 0, 0x000B, 0x000D];
    let mut anchor_bytes = Vec::with_capacity(anchor_units.len() * 2);
    for unit in anchor_units.drain(..) {
        anchor_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&hwp_record(67, ctrl_level, &anchor_bytes));

    // HWPTAG_CTRL_HEADER ("tbl " stored little-endian as b" lbt").
    out.extend_from_slice(&hwp_record(71, ctrl_level, b" lbt"));

    // HWPTAG_TABLE (tag 77).
    let child_level = ctrl_level + 1;
    let mut tbl_payload = vec![0_u8; 18];
    let flags: u32 = match header {
        HwpTableHeader::RepeatFirstRow => 1 << 2,
        HwpTableHeader::Plain => 0,
    };
    tbl_payload[0..4].copy_from_slice(&flags.to_le_bytes());
    tbl_payload[4..6].copy_from_slice(&row_count.to_le_bytes());
    tbl_payload[6..8].copy_from_slice(&col_count.to_le_bytes());
    out.extend_from_slice(&hwp_record(77, child_level, &tbl_payload));

    for &(row, col, colspan, rowspan, paragraphs) in cells {
        let mut list_hdr = vec![0_u8; 26];
        let para_count = u16::try_from(paragraphs.len().max(1)).unwrap_or(u16::MAX);
        list_hdr[0..2].copy_from_slice(&para_count.to_le_bytes());
        list_hdr[8..10].copy_from_slice(&col.to_le_bytes());
        list_hdr[10..12].copy_from_slice(&row.to_le_bytes());
        list_hdr[12..14].copy_from_slice(&colspan.to_le_bytes());
        list_hdr[14..16].copy_from_slice(&rowspan.to_le_bytes());
        out.extend_from_slice(&hwp_record(72, child_level, &list_hdr));
        for &para in paragraphs {
            out.extend_from_slice(&hwp_para_header(child_level, 0, 0));
            out.extend_from_slice(&hwp_para_text_at(child_level + 1, para));
        }
    }
    out
}

/// Builds a synthetic HWP 5.0 OLE2 file from `flags` and raw `BodyText/Section*` payloads.
///
/// When bit 0 (`0x01`) of `flags` is set, each section payload is raw-DEFLATE compressed.
#[must_use]
pub fn build_hwp(flags: u32, sections: &[&[u8]]) -> Vec<u8> {
    build_hwp_with_doc_info(flags, None, sections)
}

/// Builds a synthetic HWP 5.0 OLE2 file with an optional `DocInfo` stream.
#[must_use]
pub fn build_hwp_with_doc_info(flags: u32, doc_info: Option<&[u8]>, sections: &[&[u8]]) -> Vec<u8> {
    let mut file_header = vec![0_u8; 256];
    file_header[..17].copy_from_slice(b"HWP Document File");
    file_header[32..36].copy_from_slice(&0x0500_0000_u32.to_le_bytes());
    file_header[36..40].copy_from_slice(&flags.to_le_bytes());

    let compressed = (flags & 1) != 0;
    let encoded_doc_info = doc_info.map(|raw| {
        if compressed {
            deflate_raw(raw)
        } else {
            raw.to_vec()
        }
    });
    let encoded_sections: Vec<(String, Vec<u8>)> = sections
        .iter()
        .enumerate()
        .map(|(idx, raw)| {
            let bytes = if compressed {
                deflate_raw(raw)
            } else {
                (*raw).to_vec()
            };
            (format!("Section{idx}"), bytes)
        })
        .collect();

    let mut root_streams: Vec<(&str, &[u8])> = vec![("FileHeader", file_header.as_slice())];
    if let Some(ref di) = encoded_doc_info {
        root_streams.push(("DocInfo", di.as_slice()));
    }
    let section_refs: Vec<(&str, &[u8])> = encoded_sections
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    build_cfb_v3(&root_streams, Some(("BodyText", &section_refs)))
}

/// Builds a simple compressed synthetic `.hwp` containing plain paragraphs.
#[must_use]
pub fn build_simple_hwp(paragraphs: &[&str]) -> Vec<u8> {
    let mut section = Vec::new();
    for para in paragraphs {
        section.extend_from_slice(&hwp_para_text(para));
    }
    build_hwp(1, &[&section])
}

/// Piece specification for [`build_doc`]: either compressed CP1252 or uncompressed UTF-16LE.
#[derive(Debug, Clone, Copy)]
pub enum DocPiece<'a> {
    /// Compressed 1-byte-per-char Windows-1252 slice.
    Cp1252(&'a [u8]),
    /// Uncompressed 2-byte-per-char UTF-16LE text.
    Utf16(&'a str),
}

/// Builds a synthetic Word 97-2003 `.doc` OLE2 binary with FIB + `0Table`/`1Table` + `Clx`.
///
/// # Panics
///
/// Panics if synthetic fixture sizes overflow 32-bit FIB offsets.
#[must_use]
pub fn build_doc(pieces: &[DocPiece<'_>], table: DocTable, protection: DocProtection) -> Vec<u8> {
    let mut word_doc = vec![0_u8; 4_096];
    word_doc[0..2].copy_from_slice(&0xA5EC_u16.to_le_bytes());
    word_doc[2..4].copy_from_slice(&0x00C1_u16.to_le_bytes());
    let mut flags = 0_u16;
    if protection == DocProtection::Encrypted {
        flags |= 1 << 8;
    }
    if table == DocTable::Table1 {
        flags |= 1 << 9;
    }
    word_doc[10..12].copy_from_slice(&flags.to_le_bytes());
    // Standard FibRgW (14 u16s) and FibRgLw (22 u32s) and FibRgFcLcb (93 pairs).
    word_doc[32..34].copy_from_slice(&14_u16.to_le_bytes());
    word_doc[62..64].copy_from_slice(&22_u16.to_le_bytes());
    word_doc[152..154].copy_from_slice(&93_u16.to_le_bytes());

    let mut text_offset = 1024_usize;
    let mut cps: Vec<u32> = vec![0];
    let mut pcds: Vec<[u8; 8]> = Vec::with_capacity(pieces.len());
    let mut total_cp = 0_u32;

    for piece in pieces {
        match *piece {
            DocPiece::Cp1252(bytes) => {
                let end = text_offset + bytes.len();
                if end > word_doc.len() {
                    word_doc.resize(end, 0);
                }
                word_doc[text_offset..end].copy_from_slice(bytes);
                let fc = (u32::try_from(text_offset).expect("offset fits") * 2) | (1 << 30);
                let mut pcd = [0_u8; 8];
                pcd[2..6].copy_from_slice(&fc.to_le_bytes());
                pcds.push(pcd);
                total_cp += u32::try_from(bytes.len()).expect("len fits");
                cps.push(total_cp);
                text_offset = end;
            }
            DocPiece::Utf16(text) => {
                let units: Vec<u16> = text.encode_utf16().collect();
                let byte_len = units.len() * 2;
                let end = text_offset + byte_len;
                if end > word_doc.len() {
                    word_doc.resize(end, 0);
                }
                for (i, unit) in units.iter().enumerate() {
                    let at = text_offset + i * 2;
                    word_doc[at..at + 2].copy_from_slice(&unit.to_le_bytes());
                }
                let fc = u32::try_from(text_offset).expect("offset fits");
                let mut pcd = [0_u8; 8];
                pcd[2..6].copy_from_slice(&fc.to_le_bytes());
                pcds.push(pcd);
                total_cp += u32::try_from(units.len()).expect("len fits");
                cps.push(total_cp);
                text_offset = end;
            }
        }
    }

    // ccpText sits at FibRgLw index 3 -> byte offset 64 + 12 = 76.
    word_doc[76..80].copy_from_slice(&total_cp.to_le_bytes());

    let mut clx = Vec::new();
    clx.push(0x02); // Pcdt
    let lcb_plc = u32::try_from(cps.len() * 4 + pcds.len() * 8).expect("plc fits");
    clx.extend_from_slice(&lcb_plc.to_le_bytes());
    for cp in cps {
        clx.extend_from_slice(&cp.to_le_bytes());
    }
    for pcd in pcds {
        clx.extend_from_slice(&pcd);
    }

    // fcClx / lcbClx sit at offset 0x01A2 (418) and 0x01A6 (422).
    word_doc[418..422].copy_from_slice(&0_u32.to_le_bytes());
    let lcb_clx = u32::try_from(clx.len()).expect("clx fits");
    word_doc[422..426].copy_from_slice(&lcb_clx.to_le_bytes());

    let table_name = match table {
        DocTable::Table0 => "0Table",
        DocTable::Table1 => "1Table",
    };
    build_cfb_v3(
        &[
            ("WordDocument", word_doc.as_slice()),
            (table_name, clx.as_slice()),
        ],
        None,
    )
}

/// Builds a minimal valid CFB v3 container with root streams and one optional child storage.
///
/// # Panics
///
/// Panics if synthetic sector or directory counts overflow 32-bit CFB fields.
#[must_use]
pub fn build_cfb_v3(
    root_streams: &[CfbStream<'_>],
    child_storage: Option<CfbChildStorage<'_>>,
) -> Vec<u8> {
    let mut builder = CfbBuilder::default();
    let mut dir_entries: Vec<[u8; 128]> = vec![[0_u8; 128]];
    let mut root_child_ids = builder.add_streams(&mut dir_entries, root_streams);

    if let Some((storage_name, children)) = child_storage {
        let storage_id = u32::try_from(dir_entries.len()).expect("storage id fits");
        dir_entries.push([0_u8; 128]);
        let child_ids = builder.add_streams(&mut dir_entries, children);
        link_siblings(&mut dir_entries, &child_ids);
        let first_child = child_ids.first().copied().unwrap_or(NO_STREAM);
        dir_entries[usize::try_from(storage_id).expect("idx")] =
            make_dir_entry(storage_name, 1, NO_STREAM, NO_STREAM, first_child, 0, 0);
        root_child_ids.push(storage_id);
    }

    link_siblings(&mut dir_entries, &root_child_ids);
    builder.finish(
        dir_entries,
        root_child_ids.first().copied().unwrap_or(NO_STREAM),
    )
}

#[derive(Default)]
struct CfbBuilder {
    sectors: Vec<[u8; SECTOR_SIZE]>,
    fat: Vec<u32>,
    mini_data: Vec<u8>,
    mini_fat: Vec<u32>,
}

impl CfbBuilder {
    fn alloc_regular(&mut self, data: &[u8]) -> u32 {
        if data.is_empty() {
            return END_OF_CHAIN;
        }
        let start = u32::try_from(self.sectors.len()).expect("sector fits");
        let count = data.len().div_ceil(SECTOR_SIZE);
        for i in 0..count {
            let mut block = [0_u8; SECTOR_SIZE];
            let from = i * SECTOR_SIZE;
            let to = (from + SECTOR_SIZE).min(data.len());
            block[..to - from].copy_from_slice(&data[from..to]);
            self.sectors.push(block);
            let next = if i + 1 < count {
                start + u32::try_from(i + 1).expect("idx fits")
            } else {
                END_OF_CHAIN
            };
            self.fat.push(next);
        }
        start
    }

    fn alloc_mini(&mut self, data: &[u8]) -> u32 {
        if data.is_empty() {
            return END_OF_CHAIN;
        }
        let start = u32::try_from(self.mini_fat.len()).expect("mini sector fits");
        let count = data.len().div_ceil(MINI_SECTOR_SIZE);
        for i in 0..count {
            let from = i * MINI_SECTOR_SIZE;
            let to = (from + MINI_SECTOR_SIZE).min(data.len());
            self.mini_data.extend_from_slice(&data[from..to]);
            self.mini_data
                .resize(self.mini_data.len() + MINI_SECTOR_SIZE - (to - from), 0);
            let next = if i + 1 < count {
                start + u32::try_from(i + 1).expect("idx fits")
            } else {
                END_OF_CHAIN
            };
            self.mini_fat.push(next);
        }
        start
    }

    fn add_streams(
        &mut self,
        dir_entries: &mut Vec<[u8; 128]>,
        streams: &[(&str, &[u8])],
    ) -> Vec<u32> {
        let mut ids = Vec::with_capacity(streams.len());
        for &(name, data) in streams {
            let start = if data.len() < MINI_CUTOFF {
                self.alloc_mini(data)
            } else {
                self.alloc_regular(data)
            };
            let id = u32::try_from(dir_entries.len()).expect("entry id fits");
            dir_entries.push(make_dir_entry(
                name,
                2,
                NO_STREAM,
                NO_STREAM,
                NO_STREAM,
                start,
                data.len(),
            ));
            ids.push(id);
        }
        ids
    }

    fn finish(mut self, mut dir_entries: Vec<[u8; 128]>, root_child: u32) -> Vec<u8> {
        let mini_data = std::mem::take(&mut self.mini_data);
        let mini_stream_start = self.alloc_regular(&mini_data);
        let (mini_fat_start, num_mini_fat_sectors) = if self.mini_fat.is_empty() {
            (END_OF_CHAIN, 0_u32)
        } else {
            let mut bytes = Vec::with_capacity(self.mini_fat.len() * 4);
            for val in &self.mini_fat {
                bytes.extend_from_slice(&val.to_le_bytes());
            }
            let count = u32::try_from(bytes.len().div_ceil(SECTOR_SIZE)).expect("count fits");
            (self.alloc_regular(&bytes), count)
        };

        dir_entries[0] = make_dir_entry(
            "Root Entry",
            5,
            NO_STREAM,
            NO_STREAM,
            root_child,
            mini_stream_start,
            mini_data.len(),
        );

        let mut dir_bytes = Vec::with_capacity(dir_entries.len() * 128);
        for entry in &dir_entries {
            dir_bytes.extend_from_slice(entry);
        }
        let dir_start = self.alloc_regular(&dir_bytes);

        // Each 512-byte FAT sector holds 128 entries, one of which describes the FAT sector
        // itself (`FAT_SECT`), leaving 127 usable entries per FAT sector for non-FAT sectors.
        let fat_sectors_needed = self.fat.len().div_ceil(ENTRIES_PER_FAT_SECTOR - 1).max(1);
        assert!(
            fat_sectors_needed <= 109,
            "synthetic CFB v3 builder supports up to 109 header-DIFAT FAT sectors"
        );
        let first_fat_sector = u32::try_from(self.sectors.len()).expect("fat sector fits");
        for _ in 0..fat_sectors_needed {
            self.fat.push(FAT_SECT);
        }
        self.fat
            .resize(fat_sectors_needed * (SECTOR_SIZE / 4), FREE_SECT);
        for chunk in self.fat.as_chunks::<{ SECTOR_SIZE / 4 }>().0 {
            let mut block = [0_u8; SECTOR_SIZE];
            for (i, &val) in chunk.iter().enumerate() {
                block[i * 4..i * 4 + 4].copy_from_slice(&val.to_le_bytes());
            }
            self.sectors.push(block);
        }

        let header = build_cfb_header(
            fat_sectors_needed,
            first_fat_sector,
            dir_start,
            mini_fat_start,
            num_mini_fat_sectors,
        );
        let mut file = Vec::with_capacity((self.sectors.len() + 1) * SECTOR_SIZE);
        file.extend_from_slice(&header);
        for sector in self.sectors {
            file.extend_from_slice(&sector);
        }
        file
    }
}

fn build_cfb_header(
    fat_sectors_needed: usize,
    first_fat_sector: u32,
    dir_start: u32,
    mini_fat_start: u32,
    num_mini_fat_sectors: u32,
) -> [u8; SECTOR_SIZE] {
    let mut header = [0_u8; SECTOR_SIZE];
    header[0..8].copy_from_slice(&CFB_SIGNATURE);
    header[24..26].copy_from_slice(&0x003E_u16.to_le_bytes());
    header[26..28].copy_from_slice(&3_u16.to_le_bytes());
    header[28..30].copy_from_slice(&0xFFFE_u16.to_le_bytes());
    header[30..32].copy_from_slice(&9_u16.to_le_bytes());
    header[32..34].copy_from_slice(&6_u16.to_le_bytes());
    header[44..48].copy_from_slice(
        &u32::try_from(fat_sectors_needed)
            .expect("fit")
            .to_le_bytes(),
    );
    header[48..52].copy_from_slice(&dir_start.to_le_bytes());
    header[56..60].copy_from_slice(&u32::try_from(MINI_CUTOFF).expect("fit").to_le_bytes());
    header[60..64].copy_from_slice(&mini_fat_start.to_le_bytes());
    header[64..68].copy_from_slice(&num_mini_fat_sectors.to_le_bytes());
    header[68..72].copy_from_slice(&END_OF_CHAIN.to_le_bytes());
    header[72..76].copy_from_slice(&0_u32.to_le_bytes());
    for i in 0..109 {
        let val = if i < fat_sectors_needed {
            first_fat_sector + u32::try_from(i).expect("idx fits")
        } else {
            FREE_SECT
        };
        header[76 + i * 4..80 + i * 4].copy_from_slice(&val.to_le_bytes());
    }
    header
}

fn make_dir_entry(
    name: &str,
    entry_type: u8,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    size: usize,
) -> [u8; 128] {
    let mut entry = [0_u8; 128];
    let units: Vec<u16> = name.encode_utf16().take(31).collect();
    for (i, unit) in units.iter().enumerate() {
        entry[i * 2..i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
    }
    let name_len = u16::try_from((units.len() + 1) * 2).expect("name len fits");
    entry[64..66].copy_from_slice(&name_len.to_le_bytes());
    entry[66] = entry_type;
    entry[67] = 1; // black color
    entry[68..72].copy_from_slice(&left.to_le_bytes());
    entry[72..76].copy_from_slice(&right.to_le_bytes());
    entry[76..80].copy_from_slice(&child.to_le_bytes());
    entry[116..120].copy_from_slice(&start.to_le_bytes());
    entry[120..124].copy_from_slice(&u32::try_from(size).expect("size fits").to_le_bytes());
    entry
}

fn link_siblings(entries: &mut [[u8; 128]], ids: &[u32]) {
    for window in ids.windows(2) {
        let current = usize::try_from(window[0]).expect("id fits");
        entries[current][72..76].copy_from_slice(&window[1].to_le_bytes());
    }
}

fn deflate_raw(raw: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(raw).expect("deflate writes");
    encoder.finish().expect("deflate finishes")
}

fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
