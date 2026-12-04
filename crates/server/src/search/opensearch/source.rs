//! A card or a page as Elasticsearch and `OpenSearch` hold it.

use fvoci_model::SearchKind;
use fvoci_store::SearchDocument;
use serde_json::{Value, json};

use crate::search::document::digest;
use crate::search::version::DocumentVersion;

/// The document of a card or a page, written with `version`: what the mapping of the
/// index names, and nothing else.
pub(super) fn source(document: &SearchDocument, version: DocumentVersion) -> Value {
    let mut doc = json!({
        "sent": version.get(),
        "orgId": document.org_id,
        "workspaceId": document.workspace_id,
        "containerId": document.container_id,
        "kind": document.kind.as_str(),
        "digest": digest(&document.title, &document.text),
        "title": document.title,
        "text": document.text,
    });
    if document.kind == SearchKind::Card
        && let Some(number) = document.number
    {
        doc["number"] = json!(number);
    }
    doc
}

#[cfg(test)]
mod tests {
    use fvoci_model::SearchKind;

    use super::super::index;
    use super::*;

    #[test]
    fn a_document_has_the_members_the_index_maps_and_no_other() {
        let document = SearchDocument {
            id: "c".to_owned(),
            org_id: "o".to_owned(),
            workspace_id: "w".to_owned(),
            container_id: "b".to_owned(),
            container_kind: fvoci_model::ContainerKind::Board,
            container_title: "Board".to_owned(),
            kind: SearchKind::Card,
            title: "제목".to_owned(),
            text: "본문".to_owned(),
            body_end: "본문".len(),
            attachments: Vec::new(),
            number: Some(12),
        };
        let version = crate::search::version::Versions::default().next();
        let doc = source(&document, version);
        let definition = index::definition();
        let mapped = definition["mappings"]["properties"]
            .as_object()
            .expect("properties");
        for member in doc.as_object().expect("an object").keys() {
            assert!(mapped.contains_key(member), "{member} is mapped");
        }
        assert_eq!(doc["kind"], "card");
        assert_eq!(doc["containerId"], "b");
        assert_eq!(doc["number"], 12);
        assert_eq!(doc["digest"], digest("제목", "본문"));
        assert_eq!(doc["sent"], version.get());

        let page = SearchDocument {
            kind: SearchKind::Page,
            container_kind: fvoci_model::ContainerKind::Wiki,
            number: Some(12),
            ..document
        };
        assert!(
            source(&page, version).get("number").is_none(),
            "a page carries no card number"
        );
    }
}
