use super::*;

#[test]
fn json_byte_constants_match_serde_json() {
    use serde_json::json;

    assert_eq!(
        EMPTY_PARAGRAPH_BYTES,
        serde_json::to_vec(&json!({"type": "paragraph"}))
            .expect("json")
            .len(),
        "empty paragraph bytes"
    );
    assert_eq!(
        ELEMENT_SHELL_BYTES + "heading".len(),
        serde_json::to_vec(&json!({"type": "heading"}))
            .expect("json")
            .len(),
        "element shell bytes"
    );
    assert_eq!(
        ELEMENT_SHELL_BYTES + "heading".len() + ATTRS_FIELD_OVERHEAD + r#""level":2"#.len(),
        serde_json::to_vec(&json!({"type": "heading", "attrs": {"level": 2}}))
            .expect("json")
            .len(),
        "attrs field overhead"
    );
    assert_eq!(
        ELEMENT_SHELL_BYTES + "paragraph".len() + CONTENT_FIELD_OVERHEAD,
        serde_json::to_vec(&json!({"type": "paragraph", "content": []}))
            .expect("json")
            .len(),
        "content field overhead"
    );
    assert_eq!(
        TEXT_SHELL_BYTES + "hello".len(),
        serde_json::to_vec(&json!({"type": "text", "text": "hello"}))
            .expect("json")
            .len(),
        "text shell bytes"
    );
    let plain_mark = serde_json::to_vec(&json!({"type": "bold"})).expect("json");
    assert_eq!(
        PLAIN_MARK_SHELL_BYTES + "bold".len(),
        plain_mark.len(),
        "plain mark shell bytes"
    );
    let href = "https://example.com/a?b=1&c=\"d\"";
    let link_mark =
        serde_json::to_vec(&json!({"type": "link", "attrs": {"href": href}})).expect("json");
    assert_eq!(
        LINK_MARK_SHELL_BYTES + json_str_len(href) + "link".len(),
        link_mark.len(),
        "link mark shell bytes"
    );
    let marked_text = serde_json::to_vec(&json!({
        "type": "text",
        "text": "hi",
        "marks": [{"type": "link", "attrs": {"href": href}}, {"type": "bold"}]
    }))
    .expect("json");
    assert_eq!(
        TEXT_SHELL_BYTES
            + "hi".len()
            + MARKS_FIELD_OVERHEAD
            + 1
            + link_mark.len()
            + plain_mark.len(),
        marked_text.len(),
        "marked text byte sum"
    );
}

#[test]
fn json_str_len_matches_serde_json_for_all_ascii_and_unicode() {
    for byte in 0_u8..=0x7f {
        let s = String::from(char::from(byte));
        let expected = serde_json::to_string(&s).expect("json").len();
        assert_eq!(json_str_len(&s), expected, "byte 0x{byte:02x}");
    }
    for sample in [
        "",
        "plain",
        "한글😀",
        "line\n\t\"\\break\x00\x1f",
        "\u{2028}\u{2029}",
    ] {
        let expected = serde_json::to_string(sample).expect("json").len();
        assert_eq!(json_str_len(sample), expected, "sample {sample:?}");
    }
}

#[test]
fn int_json_len_matches_display_len() {
    for n in [
        i64::MIN,
        -1_000_000,
        -10,
        -1,
        0,
        1,
        9,
        10,
        99,
        100,
        i64::MAX,
    ] {
        assert_eq!(int_json_len(n), n.to_string().len(), "n={n}");
    }
}

#[test]
fn prefill_rejects_every_rejected_body_vector() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/body-vectors.json");
    let text = std::fs::read_to_string(&path).expect("read body vectors");
    let file: Value = serde_json::from_str(&text).expect("parse body vectors");
    let cases = file["cases"].as_array().expect("cases array");
    let mut rejected = 0_usize;
    for case in cases {
        if case["expect"] != "reject" {
            continue;
        }
        rejected += 1;
        let name = case["name"].as_str().expect("case name");
        let doc = &case["input"];
        let block_count = doc
            .get("content")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let fake_ids: Vec<ID> = (0..block_count)
            .map(|i| ID::new(yrs::ClientID::new(1), u32::try_from(i).expect("idx")))
            .collect();
        assert!(
            prefill_block_cache(doc, &fake_ids).is_none(),
            "reject vector {name:?} must not prefill BlockCache"
        );
    }
    assert!(rejected > 0, "checked rejected body vectors");
}
