use std::io::Write as _;

use flate2::Compression;
use flate2::write::DeflateEncoder;

use super::cfb::read_u32_le;
use super::fixtures::{
    DocPiece, DocProtection, DocTable, build_cfb_v3, build_doc, build_docx, build_hwp, build_hwpx,
    build_simple_docx, build_zip, hwp_para_text, hwp_para_text_units, hwp_record,
};
use super::normalize::TextCollector;
use super::xml::{TagKind, TextMode, XmlHandler, parse_xml};
use super::{MAX_EXTRACTED_BYTES, extract_file_text, may_have_extractable_text};

#[test]
fn docx_extracts_body_tables_headers_footers_and_notes() {
    let document = r#"<?xml version="1.0" encoding="UTF-8"?>
    <w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
      <w:body>
        <w:p><w:r><w:t>계약서 &amp; 약관</w:t><w:tab/><w:t>제1조</w:t><w:br/><w:t>둘째 줄</w:t></w:r></w:p>
        <w:tbl><w:tr>
          <w:tc><w:p><w:r><w:t>항목</w:t></w:r></w:p></w:tc>
          <w:tc><w:p><w:r><w:t>금액 100만원</w:t></w:r></w:p></w:tc>
        </w:tr></w:tbl>
      </w:body>
    </w:document>"#;
    let header = r"<w:hdr><w:p><w:r><w:t>머리글 기밀문서</w:t></w:r></w:p></w:hdr>";
    let footer = r"<w:ftr><w:p><w:r><w:t>바닥글 1쪽</w:t></w:r></w:p></w:ftr>";
    let footnotes = r"<w:footnotes><w:footnote><w:p><w:r><w:t>각주 참고사항</w:t></w:r></w:p></w:footnote></w:footnotes>";
    let endnotes = r"<w:endnotes><w:endnote><w:p><w:r><w:t>미주 출처</w:t></w:r></w:p></w:endnote></w:endnotes>";

    let bytes = build_docx(
        document,
        &[
            ("word/header1.xml", header),
            ("word/footer1.xml", footer),
            ("word/footnotes.xml", footnotes),
            ("word/endnotes.xml", endnotes),
        ],
    );
    assert!(may_have_extractable_text(&bytes), "ZIP magic recognized");
    let text = extract_file_text(&bytes);
    assert_eq!(
        text,
        "계약서 & 약관 제1조\n둘째 줄\n항목\n금액 100만원\n머리글 기밀문서\n바닥글 1쪽\n각주 참고사항\n미주 출처"
    );
}

#[test]
fn hwpx_extracts_multiple_sections_tables_and_spaces_in_numeric_order() {
    let sec0 = r"<hs:sec><hp:p><hp:run><hp:t>첫째 섹션<hp:fwSpace/>공백<hp:nbSpace/>묶음<hp:tab/>탭<hp:lineBreak/>개행</hp:t></hp:run></hp:p></hs:sec>";
    let sec1 = r"<hs:sec><hp:tbl><hp:tr><hp:tc><hp:p><hp:run><hp:t>표셀A</hp:t></hp:run></hp:p></hp:tc><hp:tc><hp:p><hp:run><hp:t>표셀B</hp:t></hp:run></hp:p></hp:tc></hp:tr></hp:tbl></hs:sec>";
    let sec2 = r"<hs:sec><hp:p><hp:run><hp:t>셋째 섹션 <![CDATA[특수<기호>]]></hp:t></hp:run></hp:p></hs:sec>";

    let bytes = build_hwpx(&[sec0, sec1, sec2]);
    let text = extract_file_text(&bytes);
    assert_eq!(
        text,
        "첫째 섹션 공백 묶음 탭\n개행\n표셀A\n표셀B\n셋째 섹션 특수<기호>"
    );
}

#[test]
fn hwpx_is_detected_by_mimetype_even_without_manifest() {
    let sec0 =
        r"<hs:sec><hp:p><hp:run><hp:t>매니페스트 없는 한글문서</hp:t></hp:run></hp:p></hs:sec>";
    let bytes = build_zip(&[
        ("mimetype", b"application/hwp+zip"),
        ("Contents/section0.xml", sec0.as_bytes()),
    ]);
    assert_eq!(extract_file_text(&bytes), "매니페스트 없는 한글문서");
}

#[test]
fn hwp_extracts_compressed_and_uncompressed_with_control_codes_and_surrogates() {
    // Extended control code 11 (drawing/table anchor: 8 u16s) + inline tab + emoji surrogate pair.
    let mut units: Vec<u16> = Vec::new();
    units.extend("한글".encode_utf16());
    // 8-u16 extended control (code 11 + 6 bogus payload u16s that must NOT leak as text + 11)
    units.extend([11, 0xAC00, 0xAC01, 0xAC02, 0xAC03, 0xAC04, 0xAC05, 11]);
    // 8-u16 inline tab control (code 9 + 6 payload u16s + 9)
    units.extend([9, 0x1234, 0x5678, 0, 0, 0, 0, 9]);
    units.extend("본문".encode_utf16());
    // Single-u16 char control 0 and 24 (must be skipped cleanly)
    units.push(0);
    units.push(24);
    // Single-u16 line break (10)
    units.push(10);
    // Emoji (surrogate pair U+1F600) + Korean
    units.extend("😀완료".encode_utf16());
    units.push(13);

    let mut sec0 = Vec::new();
    // Non-text record (tag 66) must be skipped cleanly.
    sec0.extend_from_slice(&hwp_record(66, 0, &[0xAA; 24]));
    sec0.extend_from_slice(&hwp_para_text_units(&units));
    let sec1 = hwp_para_text("두 번째 구역");

    let compressed = build_hwp(1, &[&sec0, &sec1]);
    let uncompressed = build_hwp(0, &[&sec0, &sec1]);

    assert!(
        may_have_extractable_text(&compressed),
        "CFB magic recognized"
    );
    assert_eq!(
        extract_file_text(&compressed),
        "한글 본문\n😀완료\n두 번째 구역"
    );
    assert_eq!(
        extract_file_text(&uncompressed),
        "한글 본문\n😀완료\n두 번째 구역"
    );
}

#[test]
fn doc_extracts_mixed_utf16_korean_and_cp1252_english_pieces_and_skips_field_codes() {
    // Field code \x13 HYPERLINK "https://hidden" \x14 Visible \x15 + CP1252 smart quotes/euro.
    let cp1252_piece: Vec<u8> =
        b"Hello\tWorld\r\x80100 \x93Quoted\x94\x13HYPERLINK secret\x14Shown\x15\r".to_vec();
    let utf16_piece = "한국어 구형 워드 문서\x07표셀 다음줄\r";

    for table in [DocTable::Table0, DocTable::Table1] {
        let bytes = build_doc(
            &[
                DocPiece::Cp1252(&cp1252_piece),
                DocPiece::Utf16(utf16_piece),
            ],
            table,
            DocProtection::Plain,
        );
        let text = extract_file_text(&bytes);
        assert!(
            !text.contains("HYPERLINK") && !text.contains("secret"),
            "field instructions must not leak: {text:?}"
        );
        assert_eq!(
            text, "Hello World\n€100 “Quoted”Shown\n한국어 구형 워드 문서\n표셀 다음줄",
            "table={table:?}"
        );
    }
}

#[test]
fn encrypted_and_distributed_documents_fail_open_to_empty() {
    let sec = hwp_para_text("비밀 내용");
    let encrypted_hwp = build_hwp(1 | (1 << 1), &[&sec]);
    let distributed_hwp = build_hwp(1 | (1 << 2), &[&sec]);
    let encrypted_doc = build_doc(
        &[DocPiece::Utf16("비밀 워드")],
        DocTable::Table0,
        DocProtection::Encrypted,
    );

    assert_eq!(extract_file_text(&encrypted_hwp), "");
    assert_eq!(extract_file_text(&distributed_hwp), "");
    assert_eq!(extract_file_text(&encrypted_doc), "");
}

#[test]
fn corrupt_truncated_and_unknown_bytes_never_panic_and_return_empty() {
    let valid_docx = build_simple_docx(&["정상 문단"]);
    let valid_hwp = build_hwp(1, &[&hwp_para_text("정상 한글")]);
    let valid_doc = build_doc(
        &[DocPiece::Utf16("정상 워드")],
        DocTable::Table0,
        DocProtection::Plain,
    );

    for sample in [
        &b""[..],
        &b"plain text file"[..],
        &b"%PDF-1.7\nhello"[..],
        &b"\x89PNG\r\n\x1a\n"[..],
        &b"PK\x03\x04corrupt"[..],
        &valid_docx[..valid_docx.len() / 2],
        &valid_hwp[..64],
        &valid_hwp[..valid_hwp.len() / 2],
        &valid_doc[..200],
        &valid_doc[..valid_doc.len() / 2],
    ] {
        let extracted = extract_file_text(sample);
        assert!(
            extracted.is_empty(),
            "corrupt/truncated/unknown input len={} should yield empty, got {extracted:?}",
            sample.len()
        );
    }
}

#[test]
fn zip_bomb_and_excessive_entries_stop_fast_within_bounds() {
    // 1. Archive with > 4,096 entries is refused immediately.
    let many_names: Vec<String> = (0..4_100).map(|i| format!("entry_{i}.txt")).collect();
    let mut entries: Vec<(&str, &[u8])> = Vec::with_capacity(many_names.len() + 1);
    entries.push((
        "word/document.xml",
        b"<w:document><w:body><w:p><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>",
    ));
    for name in &many_names {
        entries.push((name.as_str(), b"x"));
    }
    let too_many = build_zip(&entries);
    assert_eq!(extract_file_text(&too_many), "");

    // 2. Deflate bomb inside word/document.xml: 40 MiB of empty XML tags compresses to ~40 KiB.
    let mut huge_xml = String::from("<w:document><w:body>");
    let chunk = "<w:r/>";
    while huge_xml.len() < 40 * 1024 * 1024 {
        huge_xml.push_str(chunk);
    }
    huge_xml
        .push_str("<w:p><w:r><w:t>도달하면 안되는 끝부분</w:t></w:r></w:p></w:body></w:document>");
    let bomb = build_docx(&huge_xml, &[]);

    let extracted = extract_file_text(&bomb);
    assert_eq!(
        extracted, "",
        "32 MiB budget halts deterministically before end of 40 MiB bomb"
    );
}

#[test]
fn hwp_deflate_bomb_stops_within_budget_without_reaching_tail() {
    // 40 MiB of zeroes followed by a real paragraph record compressed into BodyText/Section0.
    let mut raw = vec![0_u8; 40 * 1024 * 1024];
    raw.extend_from_slice(&hwp_para_text("도달하면안되는폭탄꼬리"));
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&raw).expect("deflate bomb encodes");
    let compressed_bomb = encoder.finish().expect("deflate bomb finishes");

    let mut file_header = vec![0_u8; 256];
    file_header[..17].copy_from_slice(b"HWP Document File");
    file_header[36..40].copy_from_slice(&1_u32.to_le_bytes());

    let hwp_bomb = build_cfb_v3(
        &[("FileHeader", file_header.as_slice())],
        Some(("BodyText", &[("Section0", compressed_bomb.as_slice())])),
    );
    let extracted = extract_file_text(&hwp_bomb);
    assert_eq!(
        extracted, "",
        "32 MiB budget / record cap halts deterministically before tail"
    );
}

#[test]
fn cyclic_fat_in_cfb_fails_open_to_empty() {
    let mut hwp = build_hwp(0, &[&hwp_para_text("순환 테스트")]);
    // Corrupt the FAT sector so sector 0 points back to sector 0 (direct cycle).
    let fat_sector = read_u32_le(&hwp, 76).expect("first fat sector");
    let fat_offset = (usize::try_from(fat_sector).expect("sector") + 1) * 512;
    hwp[fat_offset..fat_offset + 4].copy_from_slice(&0_u32.to_le_bytes());

    assert_eq!(extract_file_text(&hwp), "");
}

#[test]
fn extracted_output_truncates_at_128_kib_on_utf8_char_boundary() {
    // Each Hangul character is 3 bytes in UTF-8; 60_000 chars = 180_000 bytes > 128 KiB.
    let huge_korean = "가".repeat(60_000);
    let docx = build_simple_docx(&[&huge_korean]);
    let text = extract_file_text(&docx);
    assert!(
        text.len() <= MAX_EXTRACTED_BYTES,
        "length {} exceeded {MAX_EXTRACTED_BYTES}",
        text.len()
    );
    // 128 KiB = 131_072 bytes; largest multiple of 3 <= 131_072 is 131_070 bytes (43_690 chars).
    assert_eq!(text.len(), (MAX_EXTRACTED_BYTES / 3) * 3);
    assert!(text.chars().all(|c| c == '가'), "clean UTF-8 boundary cut");
}

/// Builds a synthetic Word 97 `.doc` from raw `WordDocument` bytes and custom `(cps, pcds)`.
fn build_custom_doc(
    w_ident: u16,
    word_doc: &mut Vec<u8>,
    cps: &[u32],
    pcds: &[[u8; 8]],
) -> Vec<u8> {
    word_doc[0..2].copy_from_slice(&w_ident.to_le_bytes());
    word_doc[2..4].copy_from_slice(&0x00C1_u16.to_le_bytes());
    word_doc[10..12].copy_from_slice(&0_u16.to_le_bytes());
    word_doc[32..34].copy_from_slice(&14_u16.to_le_bytes());
    word_doc[62..64].copy_from_slice(&22_u16.to_le_bytes());
    word_doc[152..154].copy_from_slice(&93_u16.to_le_bytes());
    let total_cp = cps.iter().copied().max().unwrap_or(0);
    word_doc[76..80].copy_from_slice(&total_cp.to_le_bytes());

    let mut clx = Vec::new();
    clx.push(0x02);
    let lcb_plc = u32::try_from(cps.len() * 4 + pcds.len() * 8).expect("plc fits");
    clx.extend_from_slice(&lcb_plc.to_le_bytes());
    for &cp in cps {
        clx.extend_from_slice(&cp.to_le_bytes());
    }
    for pcd in pcds {
        clx.extend_from_slice(pcd);
    }
    word_doc[418..422].copy_from_slice(&0_u32.to_le_bytes());
    let lcb_clx = u32::try_from(clx.len()).expect("clx fits");
    word_doc[422..426].copy_from_slice(&lcb_clx.to_le_bytes());
    build_cfb_v3(
        &[
            ("WordDocument", word_doc.as_slice()),
            ("0Table", clx.as_slice()),
        ],
        None,
    )
}

#[test]
fn doc_piece_table_amplification_bomb_is_bounded_by_budget() {
    // 32 KiB of NUL bytes + a short trailing visible word; 2,500 pieces each point to the
    // same 32 KiB NUL region (> 78 MiB virtual decoded text) before one final visible piece.
    let nul_offset = 1_024_usize;
    let nul_len = 32 * 1024_usize;
    let tail = b"UNREACHABLE_DOC_TAIL";
    let tail_offset = nul_offset + nul_len;
    let mut word_doc = vec![0_u8; tail_offset + tail.len()];
    word_doc[tail_offset..tail_offset + tail.len()].copy_from_slice(tail);

    let repeat_pieces = 2_500_u32;
    let chunk_cp = u32::try_from(nul_len).expect("chunk fits");
    let mut cps = Vec::with_capacity(usize::try_from(repeat_pieces).expect("fit") + 2);
    let mut pcds = Vec::with_capacity(usize::try_from(repeat_pieces).expect("fit") + 1);
    let nul_fc = (u32::try_from(nul_offset).expect("off fits") * 2) | (1 << 30);
    let mut nul_pcd = [0_u8; 8];
    nul_pcd[2..6].copy_from_slice(&nul_fc.to_le_bytes());

    let mut cp = 0_u32;
    cps.push(cp);
    for _ in 0..repeat_pieces {
        cp += chunk_cp;
        cps.push(cp);
        pcds.push(nul_pcd);
    }
    cp += u32::try_from(tail.len()).expect("tail fits");
    cps.push(cp);
    let tail_fc = (u32::try_from(tail_offset).expect("off fits") * 2) | (1 << 30);
    let mut tail_pcd = [0_u8; 8];
    tail_pcd[2..6].copy_from_slice(&tail_fc.to_le_bytes());
    pcds.push(tail_pcd);

    let bomb = build_custom_doc(0xA5EC, &mut word_doc, &cps, &pcds);
    assert_eq!(
        extract_file_text(&bomb),
        "",
        "piece-table decoding must deduct every slice from budget and stop before tail"
    );
}

#[test]
fn doc_rejects_non_monotonic_plc_pcd_and_word95_magic() {
    let mut word_doc = vec![0_u8; 4_096];
    let text = b"HelloWorld1234567890";
    word_doc[1_024..1_024 + text.len()].copy_from_slice(text);
    let fc = (1_024_u32 * 2) | (1 << 30);
    let mut pcd = [0_u8; 8];
    pcd[2..6].copy_from_slice(&fc.to_le_bytes());

    // Non-monotonic CPs: 0 -> 10 -> 5 -> 20 must fail open to empty rather than skipping.
    let non_monotonic = build_custom_doc(0xA5EC, &mut word_doc, &[0, 10, 5, 20], &[pcd, pcd, pcd]);
    assert_eq!(extract_file_text(&non_monotonic), "");

    // Legacy Word 95 magic 0xA5DC must fail open cleanly.
    let word95 = build_custom_doc(0xA5DC, &mut word_doc, &[0, 10], &[pcd]);
    assert_eq!(extract_file_text(&word95), "");
}

#[test]
fn hwp_cert_flags_and_mid_record_truncation_fail_open_to_empty() {
    let sec = hwp_para_text("인증서보호문구");
    let cert_encrypted = build_hwp(1 | (1 << 8), &[&sec]);
    let cert_drm = build_hwp(1 | (1 << 10), &[&sec]);
    assert_eq!(extract_file_text(&cert_encrypted), "");
    assert_eq!(extract_file_text(&cert_drm), "");

    // Valid first paragraph followed by a truncated second record claiming 64 bytes with only 8 present.
    let mut truncated_sec = hwp_para_text("버려져야할앞부분");
    let header_64 = 0x0043_u32 | (0x40_u32 << 20);
    truncated_sec.extend_from_slice(&header_64.to_le_bytes());
    truncated_sec.extend_from_slice(&[0x41_u8; 8]);

    let truncated_plain = build_hwp(0, &[&truncated_sec]);
    let truncated_deflate = build_hwp(1, &[&truncated_sec]);
    assert_eq!(
        extract_file_text(&truncated_plain),
        "",
        "mid-record EOF in uncompressed HWP must discard partial text"
    );
    assert_eq!(
        extract_file_text(&truncated_deflate),
        "",
        "mid-record EOF in compressed HWP must discard partial text"
    );
}

struct EmitAllXml;

impl XmlHandler for EmitAllXml {
    fn on_start(&mut self, _name: &str, _kind: TagKind, _out: &mut TextCollector) {}
    fn on_end(&mut self, _name: &str, _out: &mut TextCollector) {}
    fn text_mode(&self) -> TextMode {
        TextMode::Emit
    }
}

#[test]
fn xml_flushes_long_cdata_bracket_runs_and_rejects_unterminated_entity_at_eof() {
    // 2,500 consecutive `]` inside CDATA followed by text, and 2,050 `]` directly before `]]>`.
    let mid_brackets = "]".repeat(2_500);
    let end_brackets = "]".repeat(2_050);
    let cdata_xml = format!(
        "<w:document><w:body><w:p><w:r><w:t><![CDATA[앞{mid_brackets}중간]]></w:t><w:t><![CDATA[끝{end_brackets}]]></w:t></w:r></w:p></w:body></w:document>"
    );
    let docx = build_docx(&cdata_xml, &[]);
    let extracted = extract_file_text(&docx);
    assert_eq!(extracted, format!("앞{mid_brackets}중간끝{end_brackets}"));

    // Unterminated `&amp` right at EOF must NOT decode to `&`.
    let mut budget = 1024_u64;
    let mut out = TextCollector::new();
    let mut handler = EmitAllXml;
    parse_xml(&b"hello &amp"[..], &mut budget, &mut handler, &mut out);
    assert_eq!(out.finish().text, "hello");
}

#[test]
fn normalize_converts_unicode_nel_whitespace_to_space() {
    let mut out = TextCollector::new();
    out.push_str("A\u{0085}B\u{0007}C");
    assert_eq!(out.finish().text, "A BC");
}

#[test]
fn cfb_validates_minifat_count_and_reads_large_v3_stream_above_two_mib() {
    // 1. Corrupt num_mini_fat_sectors in header (offset 64) so it mismatches the MiniFAT chain.
    let mut mismatched = build_hwp(0, &[&hwp_para_text("미니팻검증")]);
    let actual_mini_fat = read_u32_le(&mismatched, 64).expect("mini fat count");
    assert!(actual_mini_fat > 0, "small HWP uses MiniFAT");
    mismatched[64..68].copy_from_slice(&(actual_mini_fat + 1).to_le_bytes());
    assert_eq!(extract_file_text(&mismatched), "");

    // 2. Valid >2 MiB CFB v3 `.doc` (> 4,500 512-byte sectors) extracts cleanly within budget.
    let filler = vec![b' '; 2_300_000];
    let marker = "대용량CFB추출성공";
    let large_doc = build_doc(
        &[DocPiece::Cp1252(&filler), DocPiece::Utf16(marker)],
        DocTable::Table0,
        DocProtection::Plain,
    );
    assert!(
        large_doc.len() > 2 * 1024 * 1024,
        "fixture exceeds legacy 4096-sector 2 MiB v3 cap"
    );
    assert_eq!(extract_file_text(&large_doc), marker);
}

#[test]
fn text_collector_normalizes_nfd_korean_to_nfc_within_limit() {
    let nfd = "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8} \u{110E}\u{1169}\u{110B}\u{1161}\u{11AB}";
    let mut out = TextCollector::new();
    out.push_str(nfd);
    let finished = out.finish();
    assert_eq!(finished.text, "회의록 초안", "NFD text composes to NFC");
    assert!(!finished.truncated, "nothing left out");
    assert!(
        !finished
            .text
            .chars()
            .any(|ch| ('\u{1100}'..='\u{11FF}').contains(&ch)),
        "no Hangul Jamo remain: {finished:?}"
    );

    let mut tiny = TextCollector::with_limit(6);
    tiny.push_str("가나다");
    let bounded = tiny.finish();
    assert_eq!(bounded.text, "가나", "limit respected");
    assert!(bounded.truncated, "the third syllable was left out");
}

/// The limit is of the NFC text: 20,000 decomposed syllables are 180,000 bytes as
/// pushed but 60,000 once composed, well within [`MAX_EXTRACTED_BYTES`].
#[test]
fn text_collector_budgets_decomposed_hangul_by_its_composed_bytes() {
    let syllable_nfd = "\u{1100}\u{1161}\u{11A8}";
    let pushed = syllable_nfd.repeat(20_000);
    assert!(pushed.len() > MAX_EXTRACTED_BYTES, "{} bytes", pushed.len());
    let mut out = TextCollector::new();
    out.push_str(&pushed);
    assert!(!out.is_full(), "room is left once the jamo compose");
    let finished = out.finish();
    assert_eq!(finished.text, "각".repeat(20_000), "every syllable is kept");
    assert_eq!(finished.text.len(), 60_000);
    assert!(!finished.truncated, "nothing was left out");

    // Past the limit even when composed: cut at the limit and said so.
    let mut over = TextCollector::new();
    over.push_str(&syllable_nfd.repeat(50_000));
    assert!(over.is_full(), "150,000 composed bytes do not fit");
    let finished = over.finish();
    assert!(finished.truncated, "the end was left out");
    assert!(finished.text.len() <= MAX_EXTRACTED_BYTES);
    assert!(
        finished.text.len() > MAX_EXTRACTED_BYTES - 3,
        "filled to the limit"
    );
    assert!(finished.text.chars().all(|ch| ch == '각'), "all composed");

    // A syllable the limit falls inside of composes onto its first jamo, across pushes.
    let mut split = TextCollector::with_limit(3);
    split.push_str("\u{1100}");
    split.push_str("\u{1161}");
    split.push_char('\u{11A8}');
    assert!(
        !split.is_full(),
        "the jamo composed into the room of one syllable"
    );
    split.push_char('\u{1100}');
    assert!(split.is_full(), "a new syllable has no room");
    let finished = split.finish();
    assert_eq!((finished.text.as_str(), finished.truncated), ("각", true));
}

/// NFC makes U+0958 (a composition exclusion) longer: three bytes as pushed, six once
/// normalized. A text within the limit as pushed but not in NFC is cut, and says so.
#[test]
fn text_collector_reports_truncation_when_nfc_expands_past_the_limit() {
    let mut out = TextCollector::with_limit(9);
    out.push_str("\u{0958}\u{0958}\u{0958}");
    assert!(!out.is_full(), "nine bytes as pushed fit");
    let finished = out.finish();
    assert!(
        finished.truncated,
        "NFC expansion past the limit is a truncation"
    );
    assert!(finished.text.len() <= 9, "{} bytes", finished.text.len());
    assert_eq!(
        finished.text, "\u{0915}\u{093C}\u{0915}",
        "cut on a character boundary"
    );

    let raw = "\u{0958}".repeat(MAX_EXTRACTED_BYTES / 3);
    let docx = build_simple_docx(&[&raw]);
    let extracted = super::extract_file_text_with_status(&docx);
    assert!(extracted.truncated, "{extracted:?}");
    assert!(extracted.text.len() <= MAX_EXTRACTED_BYTES);
    assert!(
        extracted.text.len() > MAX_EXTRACTED_BYTES - 3,
        "{extracted:?}"
    );
}

#[test]
fn extraction_class_reads_documents_skips_media_and_sniffs_the_rest() {
    use super::{ExtractionClass, extraction_class};
    for ext in [
        ".docx", ".DOCX", ".docm", ".dotx", ".dotm", ".hwpx", ".HWPX", ".hwp", ".hwt", ".doc",
        ".dot",
    ] {
        assert_eq!(extraction_class(ext), ExtractionClass::Document, "{ext}");
    }
    for ext in [
        ".mp4", ".MOV", ".avi", ".mkv", ".webm", ".mp3", ".wav", ".flac", ".m4a", ".png", ".jpg",
        ".jpeg", ".gif", ".webp", ".avif", ".bmp", ".ico", ".heic", ".heif", ".svg", ".zip",
        ".tar", ".gz", ".bz2", ".xz", ".7z", ".rar", ".dmg", ".pkg", ".exe", ".msi", ".iso",
        ".wasm", ".woff", ".woff2", ".ttf", ".otf", ".xlsx", ".pptx",
    ] {
        assert_eq!(extraction_class(ext), ExtractionClass::NoText, "{ext}");
    }
    for ext in [
        "",
        ".pdf",
        ".txt",
        ".md",
        ".markdown",
        ".csv",
        ".tsv",
        ".json",
        ".bak",
        ".bin",
        ".unknown",
    ] {
        assert_eq!(extraction_class(ext), ExtractionClass::Sniffed, "{ext:?}");
    }
}
