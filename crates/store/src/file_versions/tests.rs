use super::*;

#[test]
fn debug_formatting_redacts_search_text_on_version_types() {
    let secret = "TOP_SECRET_ATTACHMENT_BODY_MARKER_42";
    let version_text = VersionSearchText {
        text: secret,
        truncated: true,
    };
    let kept = KeptFileVersion {
        version: 2,
        path: "org/board/secret".to_owned(),
        size: 128,
        created_at: 1_700_000_000_000,
        created_by: "user-1".to_owned(),
        restored_from: None,
        is_current: true,
    };
    let file_version_text = FileVersionText {
        version: kept,
        search_text: Some(secret.to_owned()),
        search_text_truncated: true,
    };
    let restored = RestoredCopy {
        from: 1,
        path: "org/board/restored",
        by: "user-1",
        search_text: Some(version_text),
    };
    let new_bytes = NewBytes {
        path: "org/board/v2",
        size: 128,
        by: "user-1",
        restored_from: None,
        search_text: Some(version_text),
    };
    let new_row = NewRow {
        version: 2,
        path: "org/board/v2",
        size: 128,
        created_at: 1_700_000_000_000,
        created_by: "user-1",
        restored_from: None,
        search_text: Some(version_text),
    };
    let head = Head {
        id: "file-1".to_owned(),
        version: 2,
        path: "org/board/v2".to_owned(),
        size: 128,
        created_at: 1_700_000_000_000,
        created_by: "user-1".to_owned(),
        extension: ".docx".to_owned(),
        org_id: None,
    };

    for rendered in [
        format!("{version_text:?}"),
        format!("{file_version_text:?}"),
        format!("{restored:?}"),
        format!("{new_bytes:?}"),
        format!("{new_row:?}"),
        format!("{head:?}"),
    ] {
        assert!(
            !rendered.contains(secret),
            "Debug output must never leak document text: {rendered}"
        );
    }
    assert!(
        format!("{version_text:?}").contains(&format!("text_bytes: {}", secret.len())),
        "VersionSearchText Debug reports text byte length"
    );
    assert!(
        !Head::COLUMNS.contains("search_text"),
        "Head::COLUMNS must not select TOAST search_text column"
    );
}
