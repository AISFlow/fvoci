use super::*;

#[test]
fn document_wrapper_and_empty_paragraph_byte_constants_match_serde_json() {
    let empty_doc = serde_json::to_vec(&json!({"type": "doc", "content": []})).expect("json");
    assert_eq!(empty_doc.len(), DOC_WRAPPER_BYTES);
    let empty_para = serde_json::to_vec(&json!({"type": "paragraph"})).expect("json");
    assert_eq!(empty_para.len(), EMPTY_PARAGRAPH_BYTES);

    let blocks = [
        json!({"type": "paragraph"}),
        json!({"type": "paragraph", "content": [{"type": "text", "text": "한글😀"}]}),
        json!({"type": "horizontalRule"}),
    ];
    let sum: u64 = blocks
        .iter()
        .map(|b| u64::try_from(json_size_of(b)).expect("fits"))
        .sum();
    let whole =
        u64::try_from(json_size_of(&json!({"type": "doc", "content": blocks}))).expect("fits");
    assert_eq!(whole, document_json_bytes(sum, blocks.len()));
}

fn apply_raw_update_with_delta(doc: &Doc, update_bytes: &[u8]) -> ApplyDelta {
    use yrs::updates::decoder::Decode as _;
    let mut txn = doc.transact_mut();
    let before = txn.state_vector();
    txn.apply_update(yrs::Update::decode_v1(update_bytes).expect("valid yrs v1 update"))
        .expect("applies");
    txn.commit();
    let after = txn.state_vector();
    // Collect every newly introduced nested branch ID across `before..after` (including
    // map entries, proving `BlockCache` rejects them even when present in `new_types`).
    let mut new_types = Vec::new();
    for (&client, &end_clock) in after.iter() {
        let start = before.get(&client);
        for clock in start..end_clock {
            let id = ID::new(client, clock);
            if BranchID::get_nested(&txn, &id).is_some() {
                new_types.push(id);
            }
        }
    }
    let changed_branches = txn
        .changed_parent_types()
        .iter()
        .filter_map(|branch| match branch.id() {
            BranchID::Nested(id) => Some(id),
            BranchID::Root(_) => None,
        })
        .collect();
    let delete_set = txn.delete_set().clone();
    ApplyDelta {
        changed_branches,
        delete_set,
        new_types,
    }
}

fn doc_with_paragraph(client: u64, text: &str) -> Doc {
    use yrs::{OffsetKind, Options, XmlElementPrelim, XmlTextPrelim};
    let doc = Doc::with_options(Options {
        offset_kind: OffsetKind::Utf16,
        skip_gc: true,
        ..Options::with_client_id(ClientID::new(client))
    });
    {
        let root = doc.get_or_insert_xml_fragment(FIELD);
        let mut txn = doc.transact_mut();
        let p = root.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
        p.push_back(&mut txn, XmlTextPrelim::new(text));
    }
    doc
}

/// Attack scenario 1: injecting an invalid root list item (`XmlText("evil")`) together
/// with valid `XmlElement` entries in `root`'s map (`parent_sub = Some("k")`, including
/// `image`/`file` nodes and multi-client concurrent map entries) in a single update
/// must NOT satisfy `cache.len() == root_len`: repair must delete `XmlText("evil")`,
/// match `repaired(&ref_doc)` + `to_body(&doc)`, and never leak map-entry `file_ids`.
#[test]
fn root_map_entry_plus_evil_list_item_repairs_and_never_leaks_file_ids() {
    use yrs::updates::decoder::Decode as _;
    use yrs::{Map as _, OffsetKind, Options, XmlElementPrelim, XmlTextPrelim};

    let doc = doc_with_paragraph(1, "P1");
    let base_state = crate::update::state_of(&doc);
    let mut cache = BlockCache::build(&doc).expect("valid initial cache");
    assert_eq!(cache.len(), 1);

    // Build a single update on peer 20 that injects BOTH `XmlText("evil")` into
    // `root`'s sequence list AND a valid `paragraph` + `image`/`file` into `root`'s map
    // (`parent_sub = Some("k")` / `Some("f")`), plus a concurrent map entry on `"k"`
    // from peer 19 so `M_20.siblings().next_back()` is `Some(M_19)`!
    let make_peer = |cid: u64| {
        let peer = Doc::with_options(Options {
            offset_kind: OffsetKind::Utf16,
            skip_gc: true,
            ..Options::with_client_id(ClientID::new(cid))
        });
        peer.get_or_insert_xml_fragment(FIELD);
        peer.transact_mut()
            .apply_update(yrs::Update::decode_v1(&base_state).expect("base"))
            .expect("apply");
        peer
    };
    let peer_lo = make_peer(19);
    let before = peer_lo.transact().state_vector();
    {
        let root_map = peer_lo.get_or_insert_map(FIELD);
        let mut txn = peer_lo.transact_mut();
        let m_lo = root_map.insert(&mut txn, "k", XmlElementPrelim::empty("paragraph"));
        m_lo.push_back(&mut txn, XmlTextPrelim::new("concurrent-map-para"));
    }
    let u_lo = peer_lo.transact().encode_diff_v1(&before);

    let peer_hi = make_peer(20);
    {
        let root = peer_hi.get_or_insert_xml_fragment(FIELD);
        let root_map = peer_hi.get_or_insert_map(FIELD);
        let mut txn = peer_hi.transact_mut();
        root.push_back(&mut txn, XmlTextPrelim::new("evil"));
        let bq = root_map.insert(&mut txn, "k", XmlElementPrelim::empty("blockquote"));
        let img = bq.push_back(&mut txn, XmlElementPrelim::empty("image"));
        img.insert_attribute(&mut txn, "fileId", "secret-map.png");
        let file = root_map.insert(&mut txn, "f", XmlElementPrelim::empty("file"));
        file.insert_attribute(&mut txn, "fileId", "secret-map.pdf");
    }
    let u_hi = peer_hi.transact().encode_diff_v1(&before);
    let combined = yrs::merge_updates_v1([&u_lo, &u_hi]).expect("merged");

    let ref_doc = make_peer(99);
    ref_doc
        .transact_mut()
        .apply_update(yrs::Update::decode_v1(&combined).expect("decode"))
        .expect("apply ref");
    let expected = crate::repair::repaired(&ref_doc).expect("ref repairs");
    assert_eq!(expected.deleted, 1, "cold repair deletes XmlText(\"evil\")");

    let delta = apply_raw_update_with_delta(&doc, &combined);
    // Confirm `yrs 0.28` really reports `Some(XmlOut::Fragment(root))` for the map entries.
    {
        let txn = doc.transact();
        let root = txn.get_xml_fragment(FIELD).expect("root");
        let map_elements = delta
            .new_types
            .iter()
            .filter_map(|id| BranchID::get_nested(&txn, id))
            .filter_map(|b| XmlOut::try_from(b).ok())
            .filter(|out| {
                matches!(out, XmlOut::Element(el)
                    if matches!(el.parent(), Some(XmlOut::Fragment(p)) if p == root))
            })
            .count();
        assert_eq!(map_elements, 3, "all 3 map elements report root as parent");
    }

    let (got_repair, _) =
        crate::repair::validate_or_repair_in_place(&doc, &mut cache, &delta).expect("repairs");
    assert_eq!(got_repair.deleted, 1, "XmlText(\"evil\") must be repaired");
    assert_eq!(got_repair.update, expected.update);
    assert_eq!(crate::project::to_body(&doc), Ok(expected.body));
    assert_eq!(cache.len(), 1);
    assert_eq!(
        cache.file_ids_in_order(&doc),
        Vec::<String>::new(),
        "map-entry image/file IDs must never appear in file_ids()"
    );
}

/// Scenario 2: injecting ONLY a valid `XmlElement("paragraph")` in `root`'s map
/// (`parent_sub = Some("k")`) leaves `cache.len() == root_len == 1` without triggering
/// a false `Dirty` error, and `deleting_with_cache` purges any pre-existing non-list
/// entry in `cache`.
#[test]
fn root_map_entry_alone_keeps_cache_consistent_and_purges_on_repair() {
    use yrs::updates::decoder::Decode as _;
    use yrs::{Map as _, OffsetKind, Options, XmlElementPrelim, XmlTextPrelim};

    let doc = doc_with_paragraph(1, "P1");
    let base_state = crate::update::state_of(&doc);
    let mut cache = BlockCache::build(&doc).expect("valid initial cache");

    let peer = Doc::with_options(Options {
        offset_kind: OffsetKind::Utf16,
        skip_gc: true,
        ..Options::with_client_id(ClientID::new(30))
    });
    peer.get_or_insert_xml_fragment(FIELD);
    peer.transact_mut()
        .apply_update(yrs::Update::decode_v1(&base_state).expect("base"))
        .expect("apply");
    let before = peer.transact().state_vector();
    {
        let root_map = peer.get_or_insert_map(FIELD);
        let mut txn = peer.transact_mut();
        let m = root_map.insert(&mut txn, "k", XmlElementPrelim::empty("paragraph"));
        m.push_back(&mut txn, XmlTextPrelim::new("map-only"));
    }
    let map_only = peer.transact().encode_diff_v1(&before);

    let ref_clean = {
        let d = Doc::with_options(Options {
            offset_kind: OffsetKind::Utf16,
            skip_gc: true,
            ..Options::with_client_id(ClientID::new(98))
        });
        d.get_or_insert_xml_fragment(FIELD);
        d.transact_mut()
            .apply_update(yrs::Update::decode_v1(&base_state).expect("base"))
            .expect("apply");
        d.transact_mut()
            .apply_update(yrs::Update::decode_v1(&map_only).expect("map_only"))
            .expect("apply");
        d
    };
    let expected = crate::repair::repaired(&ref_clean).expect("cold repair");
    assert_eq!(expected.deleted, 0);

    let delta = apply_raw_update_with_delta(&doc, &map_only);
    let map_id = *delta.new_types.first().expect("map element ID");
    let (got_repair, _) = crate::repair::validate_or_repair_in_place(&doc, &mut cache, &delta)
        .expect("map-only update must not trigger false Dirty error");
    assert_eq!(got_repair.deleted, 0);
    assert!(got_repair.update.is_none());
    assert_eq!(cache.len(), 1);
    assert_eq!(crate::project::to_body(&doc), Ok(expected.body.clone()));

    // Even if a non-list ID were somehow polluted into `cache`, `deleting_with_cache`
    // (`refresh_cache_after_repair`) purges it cleanly.
    cache.upsert(
        map_id,
        BlockEntry {
            summary: BlockSummary {
                nodes: 2,
                json_bytes: 40,
                is_empty_paragraph: false,
                has_empty_row_text: false,
                board_views: 0,
            },
            file_ids: vec!["bogus.png".to_owned()].into_boxed_slice(),
        },
    );
    assert_eq!(cache.len(), 2);
    let empty_delta = ApplyDelta {
        changed_branches: Vec::new(),
        delete_set: IdSet::new(),
        new_types: Vec::new(),
    };
    let (purged_repair, _) =
        crate::repair::validate_or_repair_in_place(&doc, &mut cache, &empty_delta)
            .expect("purges polluted map entry cleanly");
    assert_eq!(purged_repair.deleted, 0);
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.file_ids_in_order(&doc), Vec::<String>::new());
    assert_eq!(crate::project::to_body(&doc), Ok(expected.body));
}

/// What the cache says of the files of `doc` after a step: the names of a fresh
/// projection, in its order, and how many top-level blocks hold them, with their order
/// kept where two or more do.
fn assert_files(cache: &BlockCache, doc: &Doc, step: &str, names: &[&str], blocks: usize) {
    let projected: Vec<String> = crate::project::to_body(doc)
        .expect("a valid body")
        .map_or_default(|body| body.file_ids().into_iter().map(str::to_owned).collect());
    assert_eq!(projected, names, "{step}: the projection");
    assert_eq!(cache.file_ids_in_order(doc), names, "{step}: the cache");
    assert_eq!(cache.file_ids.len(), blocks, "{step}: blocks with files");
    assert_eq!(
        cache.file_order.is_some(),
        blocks >= 2,
        "{step}: the order is kept where two or more blocks hold files"
    );
}

/// Applies what `edit` does on `editor` to `doc` as an update, and the change to `cache`.
fn step(
    doc: &Doc,
    editor: &Doc,
    cache: &mut BlockCache,
    edit: impl FnOnce(&XmlFragmentRef, &mut yrs::TransactionMut<'_>),
) {
    let before = editor.transact().state_vector();
    {
        let root = editor.get_or_insert_xml_fragment(FIELD);
        let mut txn = editor.transact_mut();
        edit(&root, &mut txn);
    }
    let update = editor.transact().encode_diff_v1(&before);
    let delta = apply_raw_update_with_delta(doc, &update);
    cache
        .apply_delta(doc, &delta)
        .expect("the edit leaves a valid body");
}

/// The top-level element at `index` of the root.
fn top(root: &XmlFragmentRef, txn: &yrs::TransactionMut<'_>, index: u32) -> XmlElementRef {
    match root.get(txn, index) {
        Some(XmlOut::Element(element)) => element,
        other => panic!("no element at {index}: {other:?}"),
    }
}

/// A block whose file references are all taken out stops being one of the blocks with
/// files ([`BlockCache::upsert`] with no `file_ids`), in five edits each held to a fresh
/// projection: 2 blocks with files, 2, 1 (the block emptied of its files), 1, then 0.
#[test]
fn a_block_whose_files_all_go_leaves_the_files_of_the_document() {
    use yrs::{GetString as _, Text as _, XmlElementPrelim};

    let image = |file: &str| json!({"type": "image", "attrs": {"fileId": file}});
    let body = Body::parse(json!({"type": "doc", "content": [
        {"type": "blockquote", "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "q"}]},
            image("a.png"),
            image("b.png"),
        ]},
        {"type": "paragraph", "content": [{"type": "text", "text": "x"}]},
        {"type": "blockquote", "content": [
            {"type": "paragraph"},
            {"type": "file", "attrs": {"fileId": "c.pdf"}},
        ]},
    ]}))
    .expect("a body")
    .expect("not empty");
    let doc = crate::build::from_body_by(&body, 1);
    let editor = crate::update::copy_of(&doc, Some(7)).expect("a copy");
    let mut cache = BlockCache::build(&doc).expect("a valid cache");
    assert_files(&cache, &doc, "built", &["a.png", "b.png", "c.pdf"], 2);

    step(&doc, &editor, &mut cache, |root, txn| {
        let quote = top(root, txn, 0);
        let new = quote.insert(txn, 3, XmlElementPrelim::empty("image"));
        new.insert_attribute(txn, "fileId", "d.png");
    });
    assert_files(
        &cache,
        &doc,
        "1: d put in",
        &["a.png", "b.png", "d.png", "c.pdf"],
        2,
    );

    step(&doc, &editor, &mut cache, |root, txn| {
        top(root, txn, 0).remove_range(txn, 1, 2);
    });
    assert_files(&cache, &doc, "2: a and b taken out", &["d.png", "c.pdf"], 2);

    step(&doc, &editor, &mut cache, |root, txn| {
        top(root, txn, 0).remove_range(txn, 1, 1);
    });
    assert_files(
        &cache,
        &doc,
        "3: the first quote holds no file",
        &["c.pdf"],
        1,
    );

    step(&doc, &editor, &mut cache, |root, txn| {
        let paragraph = top(root, txn, 1);
        let Some(XmlOut::Text(text)) = paragraph.get(txn, 0) else {
            panic!("the paragraph holds its text");
        };
        text.insert(txn, 1, "y");
        assert_eq!(text.get_string(txn), "xy");
    });
    assert_files(&cache, &doc, "4: a letter typed elsewhere", &["c.pdf"], 1);

    step(&doc, &editor, &mut cache, |root, txn| {
        top(root, txn, 2).remove_range(txn, 1, 1);
    });
    assert_files(&cache, &doc, "5: the last file taken out", &[], 0);
    assert_eq!(cache.len(), 3, "every block stays");
}
