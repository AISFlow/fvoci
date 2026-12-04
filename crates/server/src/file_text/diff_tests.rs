use super::*;
use crate::file_text::ExtractedText;

/// Reconstructs `to` by applying `hunks` onto `from` and verifies every line number.
fn apply_hunks_and_verify(from: &str, to: &str, summary: &DiffSummary) {
    assert!(!summary.truncated, "expected non-truncated exact diff");
    let from_lines: Vec<&str> = split_lines(from);
    let to_lines: Vec<&str> = split_lines(to);

    let mut reconstructed: Vec<String> = Vec::new();
    let mut cursor_from = 0usize;

    for hunk in &summary.hunks {
        let mut f_count = 0u32;
        let mut t_count = 0u32;

        let first_from_idx = hunk
            .lines
            .iter()
            .find_map(|line| line.from_line)
            .map_or(usize::try_from(hunk.from_start).unwrap_or(0), |n| {
                usize::try_from(n - 1).unwrap_or(0)
            });
        while cursor_from < first_from_idx {
            reconstructed.push(from_lines[cursor_from].to_owned());
            cursor_from += 1;
        }

        for line in &hunk.lines {
            match line.kind {
                FileVersionDiffLineKind::Equal => {
                    let fl =
                        usize::try_from(line.from_line.expect("from_line") - 1).expect("usize");
                    let tl = usize::try_from(line.to_line.expect("to_line") - 1).expect("usize");
                    assert_eq!(fl, cursor_from, "equal line aligns with cursor");
                    assert_eq!(from_lines[fl], line.text);
                    assert_eq!(to_lines[tl], line.text);
                    reconstructed.push(line.text.clone());
                    cursor_from += 1;
                    f_count += 1;
                    t_count += 1;
                }
                FileVersionDiffLineKind::Removed => {
                    let fl =
                        usize::try_from(line.from_line.expect("from_line") - 1).expect("usize");
                    assert!(line.to_line.is_none());
                    assert_eq!(fl, cursor_from, "removed line aligns with cursor");
                    assert_eq!(from_lines[fl], line.text);
                    cursor_from += 1;
                    f_count += 1;
                }
                FileVersionDiffLineKind::Added => {
                    let tl = usize::try_from(line.to_line.expect("to_line") - 1).expect("usize");
                    assert!(line.from_line.is_none());
                    assert_eq!(to_lines[tl], line.text);
                    reconstructed.push(line.text.clone());
                    t_count += 1;
                }
            }
        }
        assert_eq!(f_count, hunk.from_count, "hunk from_count matches lines");
        assert_eq!(t_count, hunk.to_count, "hunk to_count matches lines");
    }
    while cursor_from < from_lines.len() {
        reconstructed.push(from_lines[cursor_from].to_owned());
        cursor_from += 1;
    }
    let expected: Vec<String> = to_lines.into_iter().map(str::to_owned).collect();
    assert_eq!(reconstructed, expected, "hunks reconstruct target exactly");
}

#[test]
fn identical_and_empty_inputs_produce_zero_hunks_across_line_endings() {
    for (a, b) in [
        ("", ""),
        ("한 줄", "한 줄"),
        ("가\n나\n다", "가\r\n나\r\n다"),
        ("가\r나\r다", "가\n나\n다"),
        ("가\r나\r", "가\r\n나\r\n"),
    ] {
        let diff = compute_line_diff(a, b);
        assert!(diff.hunks.is_empty(), "a={a:?}, b={b:?}");
        assert_eq!(diff.added_lines, 0);
        assert_eq!(diff.removed_lines, 0);
        assert!(!diff.truncated);
    }
}

#[test]
fn replacements_emit_removed_lines_before_added_lines() {
    let single = compute_line_diff("초판 문단", "개정 문단");
    apply_hunks_and_verify("초판 문단", "개정 문단", &single);
    assert_eq!(single.hunks.len(), 1);
    let kinds: Vec<_> = single.hunks[0].lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        vec![
            FileVersionDiffLineKind::Removed,
            FileVersionDiffLineKind::Added,
        ],
        "Removed must precede Added for single-line replacement"
    );

    let multi = compute_line_diff("머리말\n구1\n구2\n맺음말", "머리말\n신1\n신2\n신3\n맺음말");
    apply_hunks_and_verify(
        "머리말\n구1\n구2\n맺음말",
        "머리말\n신1\n신2\n신3\n맺음말",
        &multi,
    );
    let multi_kinds: Vec<_> = multi.hunks[0].lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        multi_kinds,
        vec![
            FileVersionDiffLineKind::Equal,
            FileVersionDiffLineKind::Removed,
            FileVersionDiffLineKind::Removed,
            FileVersionDiffLineKind::Added,
            FileVersionDiffLineKind::Added,
            FileVersionDiffLineKind::Added,
            FileVersionDiffLineKind::Equal,
        ],
        "Multi-line replacement groups all Removed lines before all Added lines"
    );
}

#[test]
fn pure_insert_and_pure_delete_on_empty_sides() {
    let inserted = compute_line_diff("", "제1조 목적\n제2조 정의");
    apply_hunks_and_verify("", "제1조 목적\n제2조 정의", &inserted);
    assert_eq!(inserted.added_lines, 2);
    assert_eq!(inserted.removed_lines, 0);
    assert_eq!(inserted.hunks[0].from_start, 0);
    assert_eq!(inserted.hunks[0].from_count, 0);
    assert_eq!(inserted.hunks[0].to_start, 1);
    assert_eq!(inserted.hunks[0].to_count, 2);

    let deleted = compute_line_diff("제1조 목적\n제2조 정의", "");
    apply_hunks_and_verify("제1조 목적\n제2조 정의", "", &deleted);
    assert_eq!(deleted.added_lines, 0);
    assert_eq!(deleted.removed_lines, 2);
    assert_eq!(deleted.hunks[0].from_start, 1);
    assert_eq!(deleted.hunks[0].from_count, 2);
    assert_eq!(deleted.hunks[0].to_start, 0);
    assert_eq!(deleted.hunks[0].to_count, 0);
}

#[test]
fn korean_paragraphs_split_distant_hunks_and_group_nearby_changes() {
    let v1 = [
        "제1장 총칙",
        "제1조 목적",
        "초판 설명입니다.",
        "공통 조항 1",
        "공통 조항 2",
        "공통 조항 3",
        "공통 조항 4",
        "공통 조항 5",
        "공통 조항 6",
        "공통 조항 7",
        "공통 조항 8",
        "제2장 부칙",
        "시행일: 2026년 1월 1일",
    ]
    .join("\n");
    let v2 = [
        "제1장 총칙",
        "제1조 목적",
        "개정판 상세 설명입니다.",
        "추가된 특약 조항입니다.",
        "공통 조항 1",
        "공통 조항 2",
        "공통 조항 3",
        "공통 조항 4",
        "공통 조항 5",
        "공통 조항 6",
        "공통 조항 7",
        "공통 조항 8",
        "제2장 부칙",
        "시행일: 2026년 12월 1일",
    ]
    .join("\n");

    let diff = compute_line_diff(&v1, &v2);
    apply_hunks_and_verify(&v1, &v2, &diff);
    assert_eq!(diff.hunks.len(), 2, "distant changes produce 2 hunks");
    assert_eq!(diff.added_lines, 3);
    assert_eq!(diff.removed_lines, 2);
}

#[test]
fn deterministic_property_sweep_reconstructs_target_for_diverse_pairs() {
    let mut seed: u64 = 0x5EED_CAFE_1234_5678;
    let mut next = || -> usize {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        usize::try_from((seed >> 33) & 0xFFFF).unwrap_or(0)
    };
    let vocab = ["가", "나", "다", "라", "마", "바", "사"];
    for _ in 0..250 {
        let n = next() % 18;
        let m = next() % 18;
        let a = (0..n)
            .map(|_| vocab[next() % vocab.len()])
            .collect::<Vec<_>>()
            .join("\n");
        let b = (0..m)
            .map(|_| vocab[next() % vocab.len()])
            .collect::<Vec<_>>()
            .join("\n");
        let diff = compute_line_diff(&a, &b);
        apply_hunks_and_verify(&a, &b, &diff);
    }
}

#[test]
fn multibyte_byte_limit_truncates_precisely_on_utf8_boundaries() {
    // Exact Hangul boundary: "가" is 3 bytes, so byte cap 4 slices both "가나" and "가다" to "가".
    let small = compute_line_diff_with_limits(
        "가나",
        "가다",
        Limits {
            max_input_bytes: 4,
            ..Limits::DEFAULT
        },
    );
    assert!(small.truncated, "byte cap 4 marks truncated");
    assert!(
        small.hunks.is_empty(),
        "both sides slice to identical '가' before differing byte"
    );

    // 4-byte emoji boundary: "😀A" capped at 5 keeps full "😀A"; capped at 3 slices to "".
    let emoji_diff = compute_line_diff_with_limits(
        "😀A",
        "😀B",
        Limits {
            max_input_bytes: 3,
            ..Limits::DEFAULT
        },
    );
    assert!(emoji_diff.truncated, "emoji boundary slices cleanly");
    assert_eq!(
        emoji_diff.hunks,
        [],
        "emoji boundary slices both sides to empty"
    );

    // Realistic < 2,000 lines document exceeding 128 KiB triggers byte cap (not line cap).
    let long_line = "가".repeat(300); // 900 bytes per line
    let base = (0..200)
        .map(|_| long_line.as_str())
        .collect::<Vec<_>>()
        .join("\n"); // ~180 KiB, 200 lines
    let changed = format!("{base}\n꼬리 변경");
    let big = compute_line_diff(&base, &changed);
    assert!(
        big.truncated,
        "byte cap > 128 KiB sets truncated even at 200 lines"
    );
    assert!(
        big.hunks.is_empty(),
        "tail change past 128 KiB is beyond slice"
    );
}

#[test]
fn coarse_fallback_preserves_contiguous_line_numbers_and_redistributes_budget() {
    // Prefix (2) + differing middle (12 vs 2) + matching suffix (4).
    // With max_edit_distance = 2 and max_output_lines = 10, Myers falls back, middle is
    // omitted (12 + 2 > 10), so budget gives 2 to `to` and 8 to `from`, and suffix is omitted
    // to prevent discontinuous line-number jumps.
    let mut from_vec = vec!["pre-1".to_owned(), "pre-2".to_owned()];
    from_vec.extend((0..12).map(|i| format!("old-{i}")));
    from_vec.extend((0..4).map(|i| format!("suf-{i}")));

    let mut to_vec = vec!["pre-1".to_owned(), "pre-2".to_owned()];
    to_vec.extend((0..2).map(|i| format!("new-{i}")));
    to_vec.extend((0..4).map(|i| format!("suf-{i}")));

    let diff = compute_line_diff_with_limits(
        &from_vec.join("\n"),
        &to_vec.join("\n"),
        Limits {
            max_input_bytes: 8192,
            max_lines: 100,
            max_edit_distance: 2,
            max_ops: 10_000,
            max_output_lines: 10,
            context_lines: 1,
        },
    );
    assert!(diff.truncated);
    assert_eq!(diff.hunks.len(), 1);
    let lines = &diff.hunks[0].lines;
    // Context line (pre-2) + 8 removed + 1 added = 10 total output lines, or redistributed cleanly.
    assert!(lines.len() <= 10);
    assert!(
        !lines.iter().any(|l| l.text.starts_with("suf-")),
        "omitted middle must not append discontinuous suffix lines"
    );
    let mut last_from: Option<u32> = None;
    let mut last_to: Option<u32> = None;
    for line in lines {
        if let Some(fl) = line.from_line {
            if let Some(prev) = last_from {
                assert_eq!(fl, prev + 1, "from_line must remain strictly contiguous");
            }
            last_from = Some(fl);
        }
        if let Some(tl) = line.to_line {
            if let Some(prev) = last_to {
                assert_eq!(tl, prev + 1, "to_line must remain strictly contiguous");
            }
            last_to = Some(tl);
        }
    }
    // Budget redistribution: short `to` side (2) leaves 8 for `from` (vs 5 without redistribution).
    assert!(
        diff.removed_lines >= 8,
        "unused budget from short side redistributed to long side: removed={}",
        diff.removed_lines
    );
}

#[test]
fn output_limit_mid_leading_context_never_emits_context_only_hunk() {
    let v1 = [
        "change-1-old",
        "ctx-1",
        "ctx-2",
        "ctx-3",
        "ctx-4",
        "ctx-5",
        "ctx-6",
        "ctx-7",
        "change-2-old",
    ]
    .join("\n");
    let v2 = [
        "change-1-new",
        "ctx-1",
        "ctx-2",
        "ctx-3",
        "ctx-4",
        "ctx-5",
        "ctx-6",
        "ctx-7",
        "change-2-new",
    ]
    .join("\n");
    // Hunk 1 uses 5 lines (Removed, Added, 3 trailing Equal). Cap of 7 leaves 2 lines for
    // hunk 2's 3 leading Equal context lines — hunk 2 must NOT be emitted as a ghost hunk.
    let diff = compute_line_diff_with_limits(
        &v1,
        &v2,
        Limits {
            max_input_bytes: 4096,
            max_lines: 100,
            max_edit_distance: 64,
            max_ops: 10_000,
            max_output_lines: 7,
            context_lines: 3,
        },
    );
    assert!(diff.truncated, "hitting output limit sets truncated");
    assert_eq!(
        diff.hunks.len(),
        1,
        "second context-only ghost hunk dropped"
    );
    for hunk in &diff.hunks {
        assert!(
            hunk.lines
                .iter()
                .any(|l| l.kind != FileVersionDiffLineKind::Equal),
            "every emitted hunk must contain at least one change"
        );
    }
}

#[test]
fn tight_ops_limit_independently_triggers_coarse_fallback() {
    let a = (0..12)
        .map(|i| format!("a-{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let b = (0..12)
        .map(|i| format!("b-{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    // Ample edit distance (100 > 24), ample output lines (100), ONLY max_ops is tight.
    let limited = compute_line_diff_with_limits(
        &a,
        &b,
        Limits {
            max_input_bytes: 4096,
            max_lines: 100,
            max_edit_distance: 100,
            max_ops: 15,
            max_output_lines: 100,
            context_lines: 2,
        },
    );
    assert!(limited.truncated, "max_ops alone must trigger fallback");

    // Same input with generous max_ops succeeds without truncation.
    let exact = compute_line_diff_with_limits(
        &a,
        &b,
        Limits {
            max_input_bytes: 4096,
            max_lines: 100,
            max_edit_distance: 100,
            max_ops: 10_000,
            max_output_lines: 100,
            context_lines: 2,
        },
    );
    assert!(
        !exact.truncated,
        "same input succeeds once max_ops suffices"
    );
    apply_hunks_and_verify(&a, &b, &exact);
}

#[test]
fn diff_summary_and_extracted_text_debug_redact_document_content() {
    let secret = "SECRET_BODY_MARKER_DO_NOT_LOG_777";
    let summary = compute_line_diff("unchanged", secret);
    let summary_dbg = format!("{summary:?}");
    assert!(
        !summary_dbg.contains(secret),
        "DiffSummary Debug must not leak text: {summary_dbg}"
    );
    let extracted = ExtractedText {
        text: secret.to_owned(),
        truncated: true,
    };
    let extracted_dbg = format!("{extracted:?}");
    assert!(
        !extracted_dbg.contains(secret),
        "ExtractedText Debug must not leak text: {extracted_dbg}"
    );
    assert!(extracted_dbg.contains(&format!("text_bytes: {}", secret.len())));
}

#[test]
fn diffable_extension_matches_document_formats_case_insensitively() {
    for ext in [
        ".hwp", ".HWP", ".hwpx", ".HWPX", ".docx", ".Docx", ".doc", ".DOC",
    ] {
        assert!(is_text_diffable_extension(ext), "{ext}");
    }
    for ext in [".png", ".jpg", ".pdf", ".xlsx", ".pptx", ".txt", ""] {
        assert!(!is_text_diffable_extension(ext), "{ext}");
    }
}
