//! The block lines of a native archive, as [`super::decode_archive_block`] reads them.

use fvoci_model::{Block, BlockType, Body};
use serde_json::json;

use super::decode_archive_block;

/// A block with every field set to something other than its default, spelled out
/// without `..Default::default()`: a field `Block` gains has to be set here too.
fn every_field_set() -> Block {
    let fields = json!({"icon": "🧪", "isTemplate": false, "properties": {"p": "v"}});
    Block {
        id: "0197a5a0-0000-7000-8000-000000000001".to_owned(),
        parent_id: "0197a5a0-0000-7000-8000-000000000002".to_owned(),
        created_by: "0197a5a0-0000-7000-8000-000000000003".to_owned(),
        modified_by: "0197a5a0-0000-7000-8000-000000000004".to_owned(),
        block_type: BlockType::Card,
        title: "Every field".to_owned(),
        fields: fields.as_object().expect("an object").clone(),
        body: Some(Body::from_stored(json!({
            "type": "doc",
            "content": [{"type": "paragraph", "content": [{"type": "text", "text": "x"}]}],
        }))),
        created_at: 1_700_000_000_001,
        updated_at: 1_700_000_000_002,
        deleted_at: Some(1_700_000_000_003),
        container_id: "0197a5a0-0000-7000-8000-000000000005".to_owned(),
        number: Some(7),
        edited_at: 1_700_000_000_004,
    }
}

#[test]
fn an_archive_line_reads_back_every_field_of_its_block() {
    let block = every_field_set();
    let line = serde_json::to_string(&block).expect("a block is written");
    let read = decode_archive_block(&line, 1).expect("the line is read");
    assert_eq!(read, block, "the line of {line}");
}

#[test]
fn an_archive_line_reads_a_card_number_as_a_block_does() {
    for (sent, number) in [(json!(3), Some(3)), (json!(0), None), (json!("3"), None)] {
        let line = json!({"type": "card", "number": sent}).to_string();
        let read = decode_archive_block(&line, 1).expect("the line is read");
        let block: Block = serde_json::from_str(&line).expect("a block reads it");
        assert_eq!(read.number, number, "{line}");
        assert_eq!(read.number, block.number, "as a block: {line}");
    }
}
