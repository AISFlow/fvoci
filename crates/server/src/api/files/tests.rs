use super::*;

#[test]
fn parse_range_single_range() {
    assert_eq!(
        parse_range("bytes=0-7", 33),
        RangeResult::Satisfiable { start: 0, end: 7 },
        "a leading range"
    );
}

#[test]
fn parse_range_past_the_end_is_not_satisfiable() {
    assert_eq!(
        parse_range("bytes=1000-2000", 33),
        RangeResult::NotSatisfiable,
        "a range past the end"
    );
}

#[test]
fn parse_range_suffix_and_open_ends() {
    assert_eq!(
        parse_range("bytes=-5", 33),
        RangeResult::Satisfiable { start: 28, end: 32 },
        "the last five bytes"
    );
    assert_eq!(
        parse_range("bytes=10-", 33),
        RangeResult::Satisfiable { start: 10, end: 32 },
        "from an offset to the end"
    );
}

#[test]
fn parse_range_clamps_the_end() {
    assert_eq!(
        parse_range("bytes=0-99999", 33),
        RangeResult::Satisfiable { start: 0, end: 32 },
        "an end past the file is clamped"
    );
}

#[test]
fn parse_range_rejects_a_bad_unit_and_serves_multiple_whole() {
    assert_eq!(
        parse_range("lines=0-1", 33),
        RangeResult::Invalid,
        "a bad unit"
    );
    assert_eq!(
        parse_range("bytes=0-1,4-5", 33),
        RangeResult::Full,
        "more than one range serves the whole file"
    );
}

#[test]
fn a_name_is_percent_encoded_but_for_plain_letters() {
    assert_eq!(percent_encoded("My Pic.PNG"), "My%20Pic.PNG", "a space");
    assert_eq!(percent_encoded("plain-1_2~.png"), "plain-1_2~.png", "plain");
    assert_eq!(percent_encoded(r#"a"b.png"#), "a%22b.png", "a quote");
    assert_eq!(
        percent_encoded("보고서.pdf"),
        "%EB%B3%B4%EA%B3%A0%EC%84%9C.pdf",
        "the bytes of UTF-8"
    );
    // What `filename*` does not take as it is, and what would end a parameter.
    assert_eq!(
        percent_encoded("a:b=c@d;e'f*g%h\r\n"),
        "a%3Ab%3Dc%40d%3Be%27f%2Ag%25h%0D%0A",
        "special header bytes escaped"
    );
}

#[test]
fn a_download_is_saved_under_the_name_it_was_uploaded_with() {
    let stored = "7a.pdf";
    let disposition = |uploaded: &str| DownloadName::of(stored, uploaded).disposition("");
    assert_eq!(
        disposition("보고서 1.pdf"),
        "attachment;filename=\"7a.pdf\"; \
         filename*=UTF-8''%EB%B3%B4%EA%B3%A0%EC%84%9C%201.pdf",
        "NFC Korean download disposition"
    );
    // Nothing of a name ends the header, a parameter of it or its quotes.
    let hostile = disposition("a\"; filename*=UTF-8''evil.sh\r\nSet-Cookie: x=1");
    assert!(
        hostile
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte == b' '),
        "{hostile}"
    );
    assert_eq!(hostile.matches('"').count(), 2, "{hostile}");
    assert_eq!(hostile.matches(';').count(), 2, "{hostile}");
    assert_eq!(hostile.matches("filename*=").count(), 1, "{hostile}");
    // Only the last segment is a name, whichever way the directories are parted.
    for (uploaded, saved_as) in [
        ("../../etc/passwd", "passwd"),
        (r"..\..\boot.ini", "boot.ini"),
        (r"c:\dir/x.png", "x.png"),
    ] {
        assert_eq!(
            DownloadName::of(stored, uploaded).saved_as,
            saved_as,
            "{uploaded}"
        );
    }
    // A record without a name, or with one that is none, leaves the stored name.
    for uploaded in ["", "  ", ".", "..", "dir/", r"dir\", "a/.."] {
        assert_eq!(
            disposition(uploaded),
            "attachment;filename=\"7a.pdf\"; filename*=UTF-8''7a.pdf",
            "{uploaded:?}"
        );
    }
    // The longest name an upload in parts takes is the longest a download is saved under.
    let longest = "가".repeat(MAX_UPLOAD_NAME_CHARS);
    assert_eq!(
        DownloadName::of(stored, &longest).saved_as,
        longest,
        "max-length NFC preserved"
    );
    assert!(
        disposition(&longest).len() < 2400,
        "a header a proxy passes on"
    );
    let longer = "가".repeat(MAX_UPLOAD_NAME_CHARS + 1);
    assert_eq!(
        DownloadName::of(stored, &longer).saved_as,
        stored,
        "over-limit name falls back to stored"
    );
    assert!(
        DownloadName::of(stored, "a.png")
            .disposition("image/png")
            .starts_with("inline;"),
        "what a browser shows is shown"
    );
}

#[test]
fn download_name_normalizes_legacy_nfd_and_checks_length_after_nfc() {
    let stored = "7a.hwp";
    let nfd = "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8}.hwp";
    let name = DownloadName::of(stored, nfd);
    assert_eq!(name.saved_as, "회의록.hwp", "NFD normalizes to NFC");
    assert_eq!(
        name.disposition(""),
        "attachment;filename=\"7a.hwp\"; filename*=UTF-8''%ED%9A%8C%EC%9D%98%EB%A1%9D.hwp",
        "RFC 8187 filename* encodes NFC UTF-8 bytes"
    );

    // 100 Korean syllables in NFD = 300 code points (> 255), but 100 chars in NFC (<= 255).
    let nfd_100 = format!("{}.hwp", "\u{1100}\u{1161}\u{11A8}".repeat(100));
    assert!(
        nfd_100.chars().count() > MAX_UPLOAD_NAME_CHARS,
        "NFD exceeds 255 code points before normalization"
    );
    let expected_100 = format!("{}.hwp", "각".repeat(100));
    assert_eq!(
        DownloadName::of(stored, &nfd_100).saved_as,
        expected_100,
        "length check runs after NFC normalization"
    );
}

#[test]
fn content_type_rules() {
    assert_eq!(
        content_type_for(""),
        "application/octet-stream",
        "unknown is octet-stream"
    );
    assert_eq!(
        content_type_for("text/html; charset=utf-8"),
        "text/plain",
        "an unsafe type is plain text"
    );
    assert_eq!(
        content_type_for("image/png"),
        "image/png",
        "a safe type is kept"
    );
}
