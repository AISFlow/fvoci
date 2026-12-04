use super::*;

#[test]
fn stored_extension_takes_the_last_dot_lower_cased() {
    assert_eq!(stored_extension("a.tar.GZ"), ".gz", "the last extension");
    assert_eq!(stored_extension("noext"), "", "no extension");
    assert_eq!(stored_extension("secret.JPEG"), ".jpg", "jpeg becomes jpg");
    assert_eq!(stored_extension("photo.png"), ".png", "others are kept");
}

#[test]
fn an_extension_that_is_not_plain_stays_out_of_the_stored_name() {
    for name in [
        "x.p/ng",
        "x.png ",
        "x.a b",
        "x.%2e",
        "x.ä",
        "x.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        assert_eq!(stored_extension(name), "", "name {name:?}");
    }
}

#[test]
fn a_new_place_is_a_key_of_its_organization_and_board() {
    let org = "01890000-0000-7000-8000-00000000000a";
    let board = "01890000-0000-7000-8000-000000000001";
    let place = FilePlace::new(org, board, "../My Photo.JPEG");
    let key = FileKey::parse(&place.path).expect("a key of the server's making");
    assert_eq!(
        (key.org_id, key.container_id),
        (org, board),
        "{}",
        place.path
    );
    assert!(!place.path.contains("Photo"), "no name in {}", place.path);
    assert!(!place.path.contains('.'), "no extension in {}", place.path);
    assert_eq!(
        place.stored_name,
        format!("{}.jpg", key.secret),
        "stored name keeps mapped extension"
    );
    assert_eq!(place.name, "My Photo.JPEG", "original display name kept");
    assert_eq!(
        FilePlace::at(&place.path, "../My Photo.JPEG"),
        place,
        "read back"
    );
    let plain = FilePlace::new(org, board, "noext");
    assert_eq!(
        plain.stored_name,
        plain.path.rsplit('/').next().unwrap_or_default(),
        "extensionless file has secret as stored name"
    );
    assert_ne!(
        FilePlace::new(org, board, "noext").path,
        plain.path,
        "a new secret"
    );
}

#[test]
fn file_place_normalizes_macos_nfd_korean_filenames_to_nfc() {
    let nfd = "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8}.hwp";
    let nfc = "회의록.hwp";
    assert_ne!(nfd, nfc, "sanity: NFD and NFC differ");
    let place = FilePlace::at("org/board/secret", &format!("dir/{nfd}"));
    assert_eq!(
        place.name, nfc,
        "FilePlace::at must store NFC original_name"
    );
    assert_eq!(place.extension, ".hwp", "extension preserved");
    assert!(
        !place
            .name
            .chars()
            .any(|c| ('\u{1100}'..='\u{11FF}').contains(&c)),
        "no Hangul Jamo left in normalized name"
    );
}

#[test]
fn base_name_keeps_only_the_last_segment() {
    assert_eq!(
        base_name("../../evil.sh"),
        "evil.sh",
        "traversal is stripped"
    );
    assert_eq!(base_name("plain.png"), "plain.png", "a plain name is kept");
    assert_eq!(
        base_name(r"c:\dir\x.png"),
        r"c:\dir\x.png",
        "backslashes stay"
    );
}
