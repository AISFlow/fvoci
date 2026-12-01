//! The members of the fields of blocks, as [`super`] reads and writes them.

use serde_json::json;

use super::*;
use crate::block::BlockType;

fn block(id: &str, block_type: BlockType, fields: Value) -> Block {
    let Value::Object(fields) = fields else {
        panic!("fields are an object: {fields}");
    };
    Block {
        id: id.to_owned(),
        block_type,
        fields,
        ..Block::default()
    }
}

#[test]
fn only_the_json_true_makes_a_template() {
    for (fields, template) in [
        (json!({"isTemplate": true}), true),
        (json!({"isTemplate": "true"}), false),
        (json!({"isTemplate": 1}), false),
        (json!({"isTemplate": null}), false),
        (json!({}), false),
    ] {
        let card = block("c", BlockType::Card, fields.clone());
        assert_eq!(card.is_template(), template, "{fields}");
        assert_eq!(card.fields.says_template(), template, "{fields}");
    }
    let mut card = block("c", BlockType::Card, json!({"isTemplate": "true"}));
    card.mark_template();
    assert_eq!(
        Value::Object(card.fields.clone()),
        json!({"isTemplate": true})
    );
    assert!(card.is_template());
}

#[test]
fn an_attachment_names_its_file_by_file_id_first() {
    for (fields, file) in [
        (
            json!({"fileId": "a.png", "attachmentId": "b.png"}),
            Some("a.png"),
        ),
        (json!({"attachmentId": "b.png"}), Some("b.png")),
        (json!({"fileId": 3, "attachmentId": "b.png"}), Some("b.png")),
        // An empty `fileId` is no name, and `attachmentId` is not read past it.
        (json!({"fileId": "", "attachmentId": "b.png"}), None),
        (json!({}), None),
    ] {
        let attachment = block("a", BlockType::Attachment, fields.clone());
        assert_eq!(attachment.attachment_file(), file, "{fields}");
        let card = block("c", BlockType::Card, fields.clone());
        assert_eq!(card.attachment_file(), None, "a card has no file: {fields}");
    }
    let mut attachment = block(
        "a",
        BlockType::Attachment,
        json!({"attachmentId": "b.png", "size": 3}),
    );
    attachment.set_attachment_file("copy.png".to_owned());
    assert_eq!(
        Value::Object(attachment.fields),
        json!({"fileId": "copy.png", "size": 3})
    );
}

#[test]
fn the_members_of_a_view_and_a_card_are_read_where_they_are_of_their_kind() {
    let view = block(
        "v",
        BlockType::View,
        json!({
            "viewType": "gantt",
            "defaultTemplateId": "t",
            "filter": {"operation": "and", "filters": []},
        }),
    );
    assert_eq!(view.fields.view_type(), Some("gantt"));
    assert_eq!(view.fields.default_template_id(), Some("t"));
    assert_eq!(
        view.fields.view_filter(),
        Some(&json!({"operation": "and", "filters": []}))
    );
    let odd = block(
        "v",
        BlockType::View,
        json!({"viewType": 1, "defaultTemplateId": 2, "properties": []}),
    );
    assert_eq!(odd.fields.view_type(), None);
    assert_eq!(odd.fields.default_template_id(), None);
    assert_eq!(odd.card_values(), None, "properties that are no object");
    let card = block("c", BlockType::Card, json!({"properties": {"p": "x"}}));
    assert_eq!(card.card_values(), json!({"p": "x"}).as_object());
}

#[test]
fn a_copy_leaves_out_the_attachments_it_does_not_keep_and_their_places() {
    let blocks = || {
        vec![
            block(
                "card",
                BlockType::Card,
                json!({"contentOrder": ["kept", "gone", "empty", 7]}),
            ),
            block("kept", BlockType::Attachment, json!({"fileId": "kept.png"})),
            block("gone", BlockType::Attachment, json!({"fileId": "gone.png"})),
            block("empty", BlockType::Attachment, json!({"fileId": ""})),
            block("view", BlockType::View, json!({"contentOrder": "gone"})),
            block("other", BlockType::Card, json!({"fileId": "gone.png"})),
        ]
    };
    let ids = |blocks: &[Block]| -> Vec<String> { blocks.iter().map(|b| b.id.clone()).collect() };

    // A copy of the stored board: what names no file stays as it was.
    let mut stored = blocks();
    let dropped = drop_attachments(&mut stored, |file| {
        file.is_none_or(|file| file == "kept.png")
    });
    assert_eq!(dropped, HashSet::from(["gone".to_owned()]));
    assert_eq!(
        ids(&stored),
        ["card", "kept", "empty", "view", "other"],
        "only attachments go"
    );
    assert_eq!(
        stored[0].fields["contentOrder"],
        json!(["kept", "empty", 7])
    );
    assert_eq!(
        stored[3].fields["contentOrder"],
        json!("gone"),
        "no array, nothing to take"
    );

    // A copy to another workspace: an attachment that names no file goes too.
    let mut elsewhere = blocks();
    let dropped = drop_attachments(&mut elsewhere, |file| file == Some("kept.png"));
    assert_eq!(
        dropped,
        HashSet::from(["gone".to_owned(), "empty".to_owned()])
    );
    assert_eq!(elsewhere[0].fields["contentOrder"], json!(["kept", 7]));
}

/// U+0000 anywhere in the fields, in a name or in a text however deep, is refused for
/// the block, as in its title: PostgreSQL's `jsonb` cannot store it, and SQLite answers
/// as PostgreSQL does.
#[test]
fn a_nul_in_the_fields_is_refused() {
    for fields in [
        json!({"icon": "a\u{0}"}),
        json!({"a\u{0}": "b"}),
        json!({"note": ["x", {"y": "\u{0}"}]}),
        json!({"note": {"a\u{0}b": 1}}),
    ] {
        let mut card = block("c", BlockType::Card, fields.clone());
        card.container_id = "b".to_owned();
        assert!(
            matches!(card.validate(), Err(crate::BlockError::NulInFields)),
            "{fields}"
        );
    }
    let mut card = block(
        "c",
        BlockType::Card,
        json!({"icon": "a\\u0000", "note": ["0"]}),
    );
    card.container_id = "b".to_owned();
    assert_eq!(card.validate(), Ok(()), "the escape written out is text");
}
