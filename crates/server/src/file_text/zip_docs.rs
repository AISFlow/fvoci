//! Streaming text extraction for ZIP-packaged documents (`.docx` OOXML and `.hwpx` OWPML).

use std::io::{Cursor, Read};

use zip::ZipArchive;

use super::normalize::TextCollector;
use super::xml::{TagKind, TextMode, XmlHandler, local_name, parse_xml};

/// Maximum ZIP directory entries accepted before refusing an archive.
pub(crate) const MAX_ZIP_ENTRIES: usize = 4_096;

/// Main `WordprocessingML` document part inside a `.docx` archive.
pub(crate) const DOCX_MAIN: &str = "word/document.xml";
/// Standard media type stored in an HWPX archive's `mimetype` entry.
pub(crate) const HWPX_MIME_TYPE: &[u8] = b"application/hwp+zip";
/// Package manifest present in HWPX archives.
pub(crate) const HWPX_PACKAGE: &str = "Contents/content.hpf";
/// Upper bound on bytes read from the `mimetype` entry during HWPX detection.
pub(crate) const MIMETYPE_PEEK: u64 = 64;

/// Detects and extracts text from a `.docx` or `.hwpx` ZIP archive.
///
/// Returns `true` if `bytes` was recognized as `.docx` or `.hwpx` (even if no text was
/// extracted), or `false` if not a supported ZIP document.
pub(crate) fn extract_zip_document(
    bytes: &[u8],
    budget: &mut u64,
    out: &mut TextCollector,
) -> bool {
    let Ok(mut archive) = ZipArchive::new(Cursor::new(bytes)) else {
        return false;
    };
    if archive.len() > MAX_ZIP_ENTRIES {
        return false;
    }
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok().map(std::borrow::Cow::into_owned))
        .collect();

    if names.iter().any(|name| name == DOCX_MAIN) {
        extract_docx(&mut archive, &names, budget, out);
        return true;
    }
    if is_hwpx(&mut archive, &names) {
        extract_hwpx(&mut archive, &names, budget, out);
        return true;
    }
    false
}

fn is_hwpx(archive: &mut ZipArchive<Cursor<&[u8]>>, names: &[String]) -> bool {
    if names.iter().any(|name| name == HWPX_PACKAGE) {
        return true;
    }
    let Ok(entry) = archive.by_name("mimetype") else {
        return false;
    };
    let mut buf = Vec::with_capacity(32);
    if entry.take(MIMETYPE_PEEK).read_to_end(&mut buf).is_err() {
        return false;
    }
    buf.trim_ascii() == HWPX_MIME_TYPE
}

fn extract_docx(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    names: &[String],
    budget: &mut u64,
    out: &mut TextCollector,
) {
    let mut parts: Vec<String> = Vec::new();
    parts.push(DOCX_MAIN.to_owned());
    parts.extend(numbered_xml_parts(names, "word/header", ".xml"));
    parts.extend(numbered_xml_parts(names, "word/footer", ".xml"));
    for extra in ["word/footnotes.xml", "word/endnotes.xml"] {
        if names.iter().any(|name| name == extra) {
            parts.push(extra.to_owned());
        }
    }
    for part in parts {
        if out.is_full() || *budget == 0 {
            break;
        }
        if let Ok(file) = archive.by_name(&part) {
            let mut handler = DocxHandler::default();
            parse_xml(file, budget, &mut handler, out);
            out.push_newline();
        }
    }
}

fn extract_hwpx(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    names: &[String],
    budget: &mut u64,
    out: &mut TextCollector,
) {
    let sections = numbered_xml_parts(names, "Contents/section", ".xml");
    for section in sections {
        if out.is_full() || *budget == 0 {
            break;
        }
        if let Ok(file) = archive.by_name(&section) {
            let mut handler = HwpxHandler::default();
            parse_xml(file, budget, &mut handler, out);
            out.push_newline();
        }
    }
}

/// Collects archive entry names matching `prefix` + digits/text + `suffix`, ordered
/// numerically by their embedded index when present, then lexicographically.
pub(crate) fn numbered_xml_parts(names: &[String], prefix: &str, suffix: &str) -> Vec<String> {
    let mut matched: Vec<(u32, &str)> = names
        .iter()
        .filter_map(|name| {
            let middle = name.strip_prefix(prefix)?.strip_suffix(suffix)?;
            if middle.contains('/') {
                return None;
            }
            let order = middle.parse::<u32>().unwrap_or(u32::MAX);
            Some((order, name.as_str()))
        })
        .collect();
    matched.sort_unstable();
    matched.dedup();
    matched
        .into_iter()
        .map(|(_, name)| name.to_owned())
        .collect()
}

/// Streaming XML handler for OOXML `WordprocessingML` parts (`word/*.xml`).
#[derive(Debug, Default)]
struct DocxHandler {
    text_depth: usize,
}

impl DocxHandler {
    fn is_word_tag(name: &str, expected: &str) -> bool {
        match name.split_once(':') {
            Some((prefix, local)) => prefix == "w" && local == expected,
            None => name == expected,
        }
    }
}

impl XmlHandler for DocxHandler {
    fn on_start(&mut self, name: &str, kind: TagKind, out: &mut TextCollector) {
        if Self::is_word_tag(name, "t") && kind == TagKind::Open {
            self.text_depth = self.text_depth.saturating_add(1);
        } else if Self::is_word_tag(name, "tab") {
            out.push_space();
        } else if Self::is_word_tag(name, "br") || Self::is_word_tag(name, "cr") {
            out.push_newline();
        }
    }

    fn on_end(&mut self, name: &str, out: &mut TextCollector) {
        if Self::is_word_tag(name, "t") {
            self.text_depth = self.text_depth.saturating_sub(1);
        } else if Self::is_word_tag(name, "p") || Self::is_word_tag(name, "tr") {
            out.push_newline();
        } else if Self::is_word_tag(name, "tc") {
            out.push_space();
        }
    }

    fn text_mode(&self) -> TextMode {
        if self.text_depth > 0 {
            TextMode::Emit
        } else {
            TextMode::Skip
        }
    }
}

/// Streaming XML handler for KS X 6101 HWPX sections (`Contents/section*.xml`).
#[derive(Debug, Default)]
struct HwpxHandler {
    text_depth: usize,
}

impl XmlHandler for HwpxHandler {
    fn on_start(&mut self, name: &str, kind: TagKind, out: &mut TextCollector) {
        match local_name(name) {
            "t" if kind == TagKind::Open => {
                self.text_depth = self.text_depth.saturating_add(1);
            }
            "fwSpace" | "nbSpace" | "tab" => out.push_space(),
            "lineBreak" => out.push_newline(),
            _ => {}
        }
    }

    fn on_end(&mut self, name: &str, out: &mut TextCollector) {
        match local_name(name) {
            "t" => self.text_depth = self.text_depth.saturating_sub(1),
            "p" | "tr" => out.push_newline(),
            "tc" => out.push_space(),
            _ => {}
        }
    }

    fn text_mode(&self) -> TextMode {
        if self.text_depth > 0 {
            TextMode::Emit
        } else {
            TextMode::Skip
        }
    }
}
