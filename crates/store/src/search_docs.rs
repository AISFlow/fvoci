//! What the search server is to hold of the blocks: a document for each card and each
//! page on a board or in a wiki that is no template, but none for a block whose
//! `isTemplate` is `true` ([`fvoci_model::Block::is_template`]: for a card, a template
//! of its board's cards). One read says so, for the worker that sends the documents
//! and for the search that checks each of the search server's answers against it:
//! what is not read here is not found.

use std::collections::HashMap;

use fvoci_model::{BlockType, ContainerKind, SearchKind};

use crate::Store;
use crate::db::{FromRow, Id, Row, Scope, Sql};
use crate::error::StoreError;

/// Bounded parameters however many identifiers are asked for.
const BATCH: usize = 300;
/// Maximum cumulative extracted attachment text bytes appended to one search document.
/// Filenames (`[name]`) are always appended even after the body budget is exhausted.
const MAX_DOC_ATTACHMENT_TEXT_BYTES: usize = 1024 * 1024;
/// Maximum UTF-8 bytes kept for one sanitized attachment display name.
const MAX_ATTACHMENT_NAME_BYTES: usize = 255;

/// The byte span of one active attachment's `[filename]` and extracted text inside
/// [`SearchDocument::text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchAttachmentRange {
    /// Sanitized display filename shown in snippets (`[name]`).
    pub name: String,
    /// Byte offset in [`SearchDocument::text`] where `[name]` begins.
    pub start: usize,
    /// Byte offset in [`SearchDocument::text`] where the attachment's extracted body
    /// text begins (past `[name]` and its separating space, or equal to `end` if empty).
    pub content_start: usize,
    /// Exclusive byte offset in [`SearchDocument::text`] where this attachment ends.
    pub end: usize,
}

/// A card or a page as the search server is to hold it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchDocument {
    /// The identifier of the card or the page.
    pub id: String,
    /// The organization of its workspace.
    pub org_id: String,
    /// The workspace of its container.
    pub workspace_id: String,
    /// The board it is on, or the wiki it is in.
    pub container_id: String,
    /// What its container is. No document says so: the search asks the database.
    pub container_kind: ContainerKind,
    /// The title of its container; empty if untitled. No document says so: read from the database.
    pub container_title: String,
    /// What it is.
    pub kind: SearchKind,
    /// Its title.
    pub title: String,
    /// Combined searchable text: the block's own body (`..body_end`) followed by each
    /// active attachment's `[filename]` and extracted text.
    pub text: String,
    /// Exclusive byte offset of the block's own body text inside `text`.
    pub body_end: usize,
    /// Active attachments appended after `body_end` inside `text`, in order.
    pub attachments: Vec<SearchAttachmentRange>,
    /// A card's number on its board; `None` for a page, entry or unit.
    pub number: Option<u32>,
}

impl SearchDocument {
    /// The plain text of the block's own body, excluding appended attachment text.
    #[must_use]
    pub fn body_text(&self) -> &str {
        self.text.get(..self.body_end).unwrap_or(&self.text)
    }
}

/// The columns of a document, of the blocks `b`, their boards `bo` and the boards'
/// workspaces `w`.
const DOCUMENT_COLUMNS: &str = "b.id, w.org_id, bo.workspace_id, b.container_id, b.title, COALESCE(b.body_text, ''), b.type, bo.kind, b.number, bo.title";

/// Starts the statement that reads `columns` of the blocks that have a document, with
/// their boards `bo` and workspaces `w`: the cards and the pages of the boards and
/// wikis that are no templates, but no block whose `isTemplate` is `true` (for a card,
/// a template of its board's cards). What is in the trash is no block, and has none. More `AND` conditions on `b` may follow.
pub(crate) fn select_documents(scope: &Scope<'_>, columns: &'static str) -> Sql {
    // Only the JSON `true`, as `block_derived` reads it: not `1`, nor `"true"`.
    let no_template = scope.json_is_not_true("b.fields", fvoci_model::TEMPLATE_FIELD);
    let mut sql = scope.sql([
        "SELECT ",
        columns,
        " FROM blocks AS b JOIN containers AS bo ON bo.id = b.container_id",
    ]);
    sql.push(&scope.same_organization(&[("bo", "b")]))
        .push(" JOIN workspaces AS w ON w.id = bo.workspace_id")
        .push(&scope.same_organization(&[("w", "bo")]))
        .push(" WHERE bo.is_template = false AND bo.is_builtin = false AND ")
        .push(&no_template)
        .push(" AND b.type IN (")
        .bind_list(
            SearchKind::BLOCK_KINDS
                .iter()
                .filter_map(|kind| kind.block_type())
                .map(|ty| ty.as_str().to_owned()),
        )
        .push(")");
    if let Some(org_id) = scope.org_id() {
        sql.push_bind(" AND w.org_id = ", Id(&org_id));
    }
    sql
}

impl Store {
    /// The documents of those of `ids` that have one, among the rows this handle
    /// reaches, by identifier. What is no identifier has none.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn search_documents(
        &self,
        ids: &[impl AsRef<str>],
    ) -> Result<Vec<SearchDocument>, StoreError> {
        let mut ids: Vec<&str> = ids
            .iter()
            .map(AsRef::as_ref)
            .filter(|id| fvoci_model::is_id(id))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        self.with_conn(async |scope| {
            let mut documents = Vec::with_capacity(ids.len());
            for batch in ids.chunks(BATCH) {
                let mut sql = select_documents(scope, DOCUMENT_COLUMNS);
                sql.push(" AND b.id IN (")
                    .bind_list(batch.iter().map(|id| Id(id)))
                    .push(") ORDER BY b.id");
                for row in scope.fetch_all(sql).await? {
                    documents.push(SearchDocument::from_row(&row)?);
                }
            }
            attach_files(scope, &mut documents).await?;
            Ok(documents)
        })
        .await
    }

    /// Up to `limit` documents of the blocks of a board or a wiki, by identifier, those after
    /// the identifier `after` (`None` for the first): for sending a board whole, a page
    /// at a time. A board that is a template, or is not there, has none.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn search_documents_of_container(
        &self,
        container_id: &str,
        after: Option<&str>,
        limit: i64,
    ) -> Result<Vec<SearchDocument>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = select_documents(scope, DOCUMENT_COLUMNS);
            sql.push_bind(" AND b.container_id = ", Id(container_id));
            if let Some(after) = after {
                sql.push_bind(" AND b.id > ", Id(after));
            }
            sql.push_bind(" ORDER BY b.id LIMIT ", limit);
            let mut documents: Vec<SearchDocument> = scope.all(sql).await?;
            attach_files(scope, &mut documents).await?;
            Ok(documents)
        })
        .await
    }
}

/// Streams active (`in_block = true`) attachments for `documents` (both direct body file
/// references and live child `attachment` blocks) and incrementally appends `[filename]` +
/// bounded extracted text per parent without materializing unbounded attachment text in RAM.
async fn attach_files(
    scope: &mut Scope<'_>,
    documents: &mut [SearchDocument],
) -> Result<(), StoreError> {
    if documents.is_empty() {
        return Ok(());
    }
    for chunk in documents.chunks_mut(BATCH) {
        let index_by_id: HashMap<String, usize> = chunk
            .iter()
            .enumerate()
            .map(|(idx, doc)| (doc.id.clone(), idx))
            .collect();
        let mut remaining = vec![MAX_DOC_ATTACHMENT_TEXT_BYTES; chunk.len()];
        let sql = build_attachments_sql(scope, chunk);
        scope
            .fetch_each(sql, |row| {
                let parent_id = row.id(0)?;
                let Some(&doc_idx) = index_by_id.get(&parent_id) else {
                    return Ok(());
                };
                let original_name = row.text(2)?;
                let remaining_budget = &mut remaining[doc_idx];
                if *remaining_budget > 0 {
                    let search_text = row.text(3)?;
                    append_one_attachment(
                        &mut chunk[doc_idx],
                        remaining_budget,
                        &original_name,
                        &search_text,
                    );
                } else {
                    append_one_attachment(
                        &mut chunk[doc_idx],
                        remaining_budget,
                        &original_name,
                        "",
                    );
                }
                Ok(())
            })
            .await?;
    }
    Ok(())
}

/// Builds a bounded query that deduplicates active attachment links before joining `files`
/// and suppresses `search_text` payloads in SQL once a parent's cumulative budget is spent.
fn build_attachments_sql(scope: &Scope<'_>, chunk: &[SearchDocument]) -> Sql {
    let budget_i64 = i64::try_from(MAX_DOC_ATTACHMENT_TEXT_BYTES).unwrap_or(i64::MAX);
    let trim_expr = r"btrim(f.search_text, E' \t\r\n')";
    let byte_len_expr = r"octet_length(btrim(f.search_text, E' \t\r\n'))";
    let mut sql = scope.sql("SELECT parent_id, id, original_name, CASE WHEN prior_bytes < ");
    sql.bind(budget_i64)
        .push(" THEN substr(trimmed_text, 1, CAST(")
        .bind(budget_i64)
        .push([
            " - prior_bytes AS INTEGER)) ELSE '' END, created_at FROM (SELECT a.parent_id, f.id, f.original_name, ",
            trim_expr,
            " AS trimmed_text, f.created_at, COALESCE(SUM(",
            byte_len_expr,
            ") OVER (PARTITION BY a.parent_id ORDER BY f.created_at, f.id \
             ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING), 0) AS prior_bytes \
             FROM (SELECT r.block_id AS parent_id, r.container_id, r.name, r.org_id \
             FROM file_refs AS r \
             JOIN blocks AS b ON b.id = r.block_id AND b.container_id = r.container_id",
        ])
        .push(&scope.same_organization(&[("b", "r")]))
        .push_bind(" WHERE r.in_block = ", true)
        .push(" AND r.block_id IN (")
        .bind_list(chunk.iter().map(|doc| Id(&doc.id)))
        .push(
            ") UNION SELECT att.parent_id AS parent_id, r.container_id, r.name, r.org_id \
             FROM blocks AS att \
             JOIN blocks AS p ON p.id = att.parent_id AND p.container_id = att.container_id",
        )
        .push(&scope.same_organization(&[("p", "att")]))
        .push(" JOIN file_refs AS r ON r.block_id = att.id AND r.container_id = att.container_id")
        .push(&scope.same_organization(&[("r", "att")]))
        .push_bind(" WHERE att.type = ", BlockType::Attachment.as_str())
        .push_bind(" AND r.in_block = ", true)
        .push(" AND att.parent_id IN (")
        .bind_list(chunk.iter().map(|doc| Id(&doc.id)))
        .push(")) AS a JOIN files AS f ON f.container_id = a.container_id AND f.name = a.name")
        .push(&scope.same_organization(&[("f", "a")]))
        .push(") AS ranked ORDER BY parent_id, created_at, id");
    sql
}

fn append_one_attachment(
    doc: &mut SearchDocument,
    remaining_text: &mut usize,
    raw_name: &str,
    raw_text: &str,
) {
    let name = sanitize_attachment_name(raw_name);
    let trimmed = raw_text.trim();
    let excerpt = truncate_utf8(trimmed, *remaining_text).trim_end();
    if name.is_empty() && excerpt.is_empty() {
        return;
    }
    if !doc.text.is_empty() {
        doc.text.push_str("\n\n");
    }
    let start = doc.text.len();
    if !name.is_empty() {
        doc.text.push('[');
        doc.text.push_str(&name);
        doc.text.push(']');
    }
    let content_start = if excerpt.is_empty() {
        doc.text.len()
    } else {
        if !name.is_empty() {
            doc.text.push(' ');
        }
        let at = doc.text.len();
        doc.text.push_str(excerpt);
        *remaining_text = remaining_text.saturating_sub(excerpt.len());
        at
    };
    let end = doc.text.len();
    doc.attachments.push(SearchAttachmentRange {
        name,
        start,
        content_start,
        end,
    });
}

/// Strips NUL and control characters from an attachment filename and bounds its UTF-8
/// byte length so every indexed `[filename]` is clean single-line text.
fn sanitize_attachment_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_ATTACHMENT_NAME_BYTES));
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch == '\0' {
            continue;
        }
        if ch.is_control() || ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        let sep_len = usize::from(pending_space);
        if out.len() + sep_len + ch.len_utf8() > MAX_ATTACHMENT_NAME_BYTES {
            break;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut cut = max_bytes;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

impl FromRow for SearchDocument {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        let block_type = crate::blocks::block_type_column(row, 6, "type")?;
        let kind = SearchKind::of_block(&block_type).ok_or_else(|| StoreError::Corrupt {
            column: "type",
            reason: format!("a document of a block of type {block_type}"),
        })?;
        let number = if kind == SearchKind::Card {
            crate::card_numbers::number_from_row(row, 8)?
        } else {
            None
        };
        let text = row.text(5)?;
        let body_end = text.len();
        Ok(SearchDocument {
            id: row.id(0)?,
            org_id: row.id(1)?,
            workspace_id: row.id(2)?,
            container_id: row.id(3)?,
            container_kind: crate::container_kinds::kind_from_text(&row.text(7)?)?,
            container_title: row.text(9)?,
            kind,
            title: row.text(4)?,
            text,
            body_end,
            attachments: Vec::new(),
            number,
        })
    }
}
