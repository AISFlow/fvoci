//! Records about uploaded files.
//!
//! A file is one board's. It is stored and asked for under a name the server made up,
//! and the record ties that name to the board, to the place in the file storage and to
//! the name the file was uploaded with.

use std::collections::HashSet;

use fvoci_model::{Block, BlockType, ContainerKinds, FileRecord};

use crate::Store;
use crate::container_kinds;
use crate::db::{
    FromRow, Id, LockRank, OptId, OptTime, Param, Row, RowLock, Scope, Sql, SqlFragment, Time,
};
use crate::error::StoreError;

/// Display name and bounded extracted text of a file currently attached to a block
/// (`file_refs.in_block = true`), ordered deterministically by `(created_at, id)`.
#[derive(Clone, PartialEq, Eq)]
pub struct BlockAttachmentText {
    /// Original display filename (`files.original_name`).
    pub original_name: String,
    /// Trimmed extracted searchable text (`files.search_text`), sliced in SQL at a byte
    /// ceiling and decoded up to the last valid UTF-8 character boundary.
    pub search_text: String,
    /// True when the SQL cumulative byte budget truncated this attachment or omitted
    /// later non-empty attachments.
    pub truncated: bool,
}

impl std::fmt::Debug for BlockAttachmentText {
    /// Logs only byte lengths and truncation state, never raw filenames or text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlockAttachmentText")
            .field("name_bytes", &self.original_name.len())
            .field("text_bytes", &self.search_text.len())
            .field("truncated", &self.truncated)
            .finish()
    }
}

pub(crate) const FILE_COLUMNS: &str = "id, container_id, name, original_name, extension, size, path, created_at, version, created_by, updated_at, search_text, search_text_extracted, search_text_truncated";

/// How many columns [`FILE_COLUMNS`] names: the index of a column read after them.
pub(crate) const FILE_COLUMN_COUNT: usize = 14;

/// How many stored names one lookup of [`recorded_names`] binds.
const NAME_LOOKUP_CHUNK: usize = 500;

impl Store {
    /// Leaves out of `blocks`, the copies to be of blocks of the board `container_id`,
    /// each attachment whose file the board has no record of, as
    /// [`fvoci_model::drop_attachments`] does: the copy has no file to give it, and an
    /// attachment of the empty name is one of nothing. One that names no file stays as
    /// it is. Returns the identifiers of the attachments left out.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the records cannot be read.
    pub async fn drop_attachments_of_no_record(
        &self,
        container_id: &str,
        blocks: &mut Vec<Block>,
    ) -> Result<HashSet<String>, StoreError> {
        self.with_conn(async |scope| {
            drop_attachments_of_no_record(scope, container_id, blocks).await
        })
        .await
    }

    /// Returns the record of the file a board has under a stored name.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the board has no file of that name. A file of
    /// another board is not found.
    pub async fn get_file_record(
        &self,
        container_id: &str,
        stored_name: &str,
    ) -> Result<FileRecord, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(["SELECT ", FILE_COLUMNS, " FROM files WHERE container_id = "]);
            sql.bind(Id(container_id))
                .push_bind(" AND name = ", stored_name);
            scope.one(sql, "file").await
        })
        .await
    }

    /// Returns every file record of a container, oldest first, in a single query.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn get_files_of_container(
        &self,
        container_id: &str,
    ) -> Result<Vec<FileRecord>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(["SELECT ", FILE_COLUMNS, " FROM files WHERE container_id = "]);
            sql.bind(Id(container_id)).push(" ORDER BY created_at, id");
            scope.all(sql).await
        })
        .await
    }

    /// Returns the original display names and bounded extracted text (`files.search_text`)
    /// of files currently attached to `block_id` within `container_id`
    /// (`file_refs.in_block = true`), covering both direct body file references and live
    /// child `attachment` blocks, ordered oldest-first by `(created_at, id)`.
    ///
    /// Both organization isolation (PostgreSQL `org_wall` RLS + `same_organization` +
    /// `workspaces.org_id` check) and `container_id` / `kinds` matching are enforced so
    /// files from another organization, another container, or a disallowed container kind
    /// (such as a diary when `kinds` is [`ContainerKinds::SHARED`]) can never be returned.
    ///
    /// `max_total_bytes` bounds the cumulative `search_text` payload materialized from SQL.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle names no organization,
    /// [`StoreError::InvalidId`] if an identifier is malformed, and [`StoreError::Database`]
    /// if the query fails.
    pub async fn block_attachment_texts(
        &self,
        container_id: &str,
        block_id: &str,
        kinds: ContainerKinds,
        max_total_bytes: usize,
    ) -> Result<Vec<BlockAttachmentText>, StoreError> {
        if max_total_bytes == 0 {
            return Ok(Vec::new());
        }
        let budget_i64 = i64::from(i32::try_from(max_total_bytes).unwrap_or(i32::MAX));
        self.with_conn(async |scope| {
            let org = scope.org()?;
            let sql =
                build_block_attachments_sql(scope, &org, container_id, block_id, kinds, budget_i64);
            scope.all(sql).await
        })
        .await
    }

    /// Returns the organization of a board or wiki, which the keys of its files begin
    /// with ([`fvoci_model::FileKey`]): that of its workspace.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the handle reaches no such container, and
    /// [`StoreError::Database`] if the query fails.
    pub async fn org_of_container(&self, container_id: &str) -> Result<String, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(
                "SELECT w.org_id FROM containers AS c JOIN workspaces AS w \
                 ON w.id = c.workspace_id WHERE c.id = ",
            );
            sql.bind(Id(container_id));
            scope.one(sql, "board").await
        })
        .await
    }

    /// Stores a record about a file.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidId`] if the record's or the board's identifier is not
    /// one, [`StoreError::InvalidPath`] for a place spelled otherwise than the one way,
    /// [`StoreError::NotFound`] if the board does not exist, and
    /// [`StoreError::Database`] if the board has a file of that stored name already.
    pub async fn save_file_record(&self, file: &FileRecord) -> Result<(), StoreError> {
        check_new_path(&file.path)?;
        self.with_write_conn(async |scope| save_file_record(scope, file).await)
            .await
    }

    /// Returns the total bytes stored or held open for the handle's organization across
    /// live `files`, archived `file_versions`, and open `uploads`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the handle names no organization, and
    /// [`StoreError::Database`] if the query fails.
    pub async fn organization_storage_bytes(&self) -> Result<i64, StoreError> {
        self.with_conn(async |scope| {
            // The wall keeps the sums to the handle's organization; one it does not
            // name is refused, not answered with nothing.
            scope.org()?;
            let sql = scope.sql(
                "SELECT CAST(\
                 COALESCE((SELECT SUM(size) FROM files), 0) + \
                 COALESCE((SELECT SUM(size) FROM file_versions), 0) + \
                 COALESCE((SELECT SUM(size) FROM uploads WHERE closed_at IS NULL), 0) \
                 AS BIGINT)",
            );
            Ok(scope.first(sql).await?.unwrap_or(0))
        })
        .await
    }
}

impl Store {
    /// Returns up to `limit` places that file records name, live or kept with a board in
    /// the trash, after `after` in their order: a page of every record the handle
    /// reaches, for the comparison of the records with the file storage.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn recorded_paths_after(
        &self,
        after: &str,
        limit: i64,
    ) -> Result<Vec<String>, StoreError> {
        self.with_conn(async |scope| {
            let trashed_path = scope.json_element_text("f", "path");
            let trashed_files = scope.json_elements("d.files", "f");
            // Each side takes its own page first, so that the live records are read a
            // page at a time by their index; the trash has none to read by.
            let mut sql =
                scope.sql("SELECT path FROM (SELECT * FROM (SELECT path FROM files WHERE path > ");
            sql.bind(after)
                .push_bind(" ORDER BY path LIMIT ", limit)
                .push(") AS live UNION SELECT * FROM (SELECT ")
                .push(&trashed_path)
                .push(" AS path FROM deleted_containers AS d, ")
                .push(&trashed_files)
                .push(" WHERE ")
                .push(&trashed_path)
                .push(" > ")
                .bind(after)
                .push_bind(" ORDER BY 1 LIMIT ", limit)
                // The bytes of the versions before a file's newest, which no record names.
                .push(") AS trashed UNION SELECT * FROM (SELECT path FROM file_versions WHERE path > ")
                .bind(after)
                .push_bind(" ORDER BY path LIMIT ", limit)
                .push_bind(") AS versions) AS recorded ORDER BY path LIMIT ", limit);
            scope.all(sql).await
        })
        .await
    }
}

/// Refuses a place of the file storage that a new record, mark or session would name
/// otherwise than the one way ([`fvoci_model::is_storage_path`]); the empty place of a
/// record or session that names none passes. A record the store held already, as one
/// that comes back from the trash, is taken as it was.
pub(crate) fn check_new_path(path: &str) -> Result<(), StoreError> {
    if path.is_empty() || fvoci_model::is_storage_path(path) {
        Ok(())
    } else {
        Err(StoreError::InvalidPath(path.to_owned()))
    }
}

/// The places that rows name otherwise than the one way: those that a rough condition
/// finds, checked with [`fvoci_model::is_storage_path`].
pub(crate) async fn other_spellings(scope: &mut Scope<'_>) -> Result<Vec<String>, StoreError> {
    let trashed_path = scope.json_element_text("f", "path");
    let trashed_files = scope.json_elements("d.files", "f");
    let rough = |p: &SqlFragment| -> SqlFragment {
        let mut rough = SqlFragment::new();
        rough.push_fragment(p).push(" <> '' AND (");
        for pattern in ["'%//%'", "'/%'", "'%/'", "'.%'", "'%/.%'"] {
            rough
                .push_fragment(p)
                .push(" LIKE ")
                .push(pattern)
                .push(" OR ");
        }
        rough
            .push("strpos(")
            .push_fragment(p)
            .push(", chr(92)) > 0)");
        rough
    };
    let rough_path = rough(&SqlFragment::of(&["path"]));
    let rough_trashed = rough(&trashed_path);
    let mut statement = SqlFragment::of(&["SELECT path FROM files WHERE "]);
    statement
        .push_fragment(&rough_path)
        .push(" UNION SELECT path FROM uploads WHERE ")
        .push_fragment(&rough_path)
        .push(" UNION SELECT path FROM loose_objects WHERE ")
        .push_fragment(&rough_path)
        .push(" UNION SELECT path FROM file_versions WHERE ")
        .push_fragment(&rough_path)
        .push(" UNION SELECT ")
        .push_fragment(&trashed_path)
        .push(" FROM deleted_containers AS d, ")
        .push_fragment(&trashed_files)
        .push(" WHERE ")
        .push_fragment(&rough_trashed);
    let sql = scope.sql(&statement);
    let mut found = Vec::new();
    for row in scope.fetch_all(sql).await? {
        let path = row.text(0)?;
        if !fvoci_model::is_storage_path(&path) {
            found.push(path);
        }
    }
    Ok(found)
}

pub(crate) async fn save_file_record(
    scope: &mut Scope<'_>,
    file: &FileRecord,
) -> Result<(), StoreError> {
    // A new file is shown by no block until one is written that shows it.
    let mut sql = scope.sql([
        "INSERT INTO files (",
        FILE_COLUMNS,
        ", unreferenced_at) VALUES (",
    ]);
    let extracted = file.search_text_extracted || !file.search_text.is_empty();
    sql.bind(Id(&file.id))
        .push_bind(", ", Id(&file.container_id))
        .push_bind(", ", &file.stored_name)
        .push_bind(", ", &file.name)
        .push_bind(", ", &file.extension)
        .push_bind(", ", file.size)
        .push_bind(", ", &file.path)
        .push_bind(", ", Time(file.created_at))
        .push_bind(", ", file.version)
        .push_bind(", ", OptId(&file.created_by))
        .push_bind(", ", OptTime(file.updated_at))
        .push_bind(", ", &file.search_text)
        .push_bind(", ", extracted)
        .push_bind(", ", file.search_text_truncated)
        .push_bind(", ", Time(file.created_at))
        .push(")");
    scope
        .execute(sql)
        .await
        .map_err(|error| error.missing_reference("board"))?;
    Ok(())
}

/// See [`Store::drop_attachments_of_no_record`]: in the transaction of the copy.
pub(crate) async fn drop_attachments_of_no_record(
    scope: &mut Scope<'_>,
    container_id: &str,
    blocks: &mut Vec<Block>,
) -> Result<HashSet<String>, StoreError> {
    let named: Vec<&str> = blocks.iter().filter_map(Block::attachment_file).collect();
    if named.is_empty() {
        return Ok(HashSet::new());
    }
    let recorded = recorded_names(scope, container_id, &named).await?;
    Ok(fvoci_model::drop_attachments(blocks, |file| {
        file.is_none_or(|file| recorded.contains(file))
    }))
}

/// Which of `names` the board `container_id` has a file record of, by the board's unique
/// `(container_id, name)`. Read without a lock: a copy reads the board it copies, and a
/// built-in template's records are only read by an organization (`org_templates`).
async fn recorded_names(
    scope: &mut Scope<'_>,
    container_id: &str,
    names: &[&str],
) -> Result<HashSet<String>, StoreError> {
    let mut recorded = HashSet::new();
    for chunk in names.chunks(NAME_LOOKUP_CHUNK) {
        let mut sql = scope.sql("SELECT name FROM files WHERE container_id = ");
        sql.bind(Id(container_id))
            .push(" AND name IN (")
            .bind_list(chunk.iter().copied())
            .push(")");
        for row in scope.fetch_all(sql).await? {
            recorded.insert(row.text(0)?);
        }
    }
    Ok(recorded)
}

/// The records of every file of a board, oldest first, held on PostgreSQL until the
/// transaction ends: the board's deletion takes them to the trash, and a collection of
/// the files no block shows skips them meanwhile (PostgreSQL); or it took one before,
/// and that one is not taken to the trash.
pub(crate) async fn files_of_container(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Vec<FileRecord>, StoreError> {
    let mut sql = scope.sql(["SELECT ", FILE_COLUMNS, " FROM files WHERE container_id = "]);
    sql.bind(Id(container_id))
        .push(" ORDER BY created_at, id")
        .push_lock(scope.row_lock(LockRank::Container, container_id, RowLock::Update));
    scope.all(sql).await
}

/// Builds the bounded query reading active (`file_refs.in_block = true`) attachment display
/// names and trimmed extracted text for one block within `container_id`, `kinds`, and `org`,
/// covering both direct body file references and live child `attachment` blocks.
fn build_block_attachments_sql(
    scope: &Scope<'_>,
    org: &Param,
    container_id: &str,
    block_id: &str,
    kinds: ContainerKinds,
    budget_i64: i64,
) -> Sql {
    let trim_expr = r"btrim(f.search_text, E' \t\r\n')";
    let byte_len_expr = r"octet_length(btrim(f.search_text, E' \t\r\n'))";
    let mut sql = scope
        .sql("SELECT original_name, substring(convert_to(trimmed_text, 'UTF8') FROM 1 FOR CAST(");
    sql.bind(budget_i64)
        .push(" - prior_bytes AS INTEGER)), (total_bytes > ")
        .bind(budget_i64)
        .push([
            ") AS truncated FROM (SELECT f.id, f.original_name, ",
            trim_expr,
            " AS trimmed_text, f.created_at, COALESCE(SUM(",
            byte_len_expr,
            ") OVER (ORDER BY f.created_at, f.id \
             ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING), 0) AS prior_bytes, \
             SUM(",
            byte_len_expr,
            ") OVER () AS total_bytes \
             FROM (SELECT r.container_id, r.name, r.org_id FROM file_refs AS r \
             JOIN blocks AS b ON b.id = r.block_id AND b.container_id = r.container_id",
        ])
        .push(&scope.same_organization(&[("b", "r")]))
        .push(" JOIN containers AS c ON c.id = b.container_id")
        .push(&scope.same_organization(&[("c", "b")]))
        .push(" JOIN workspaces AS w ON w.id = c.workspace_id")
        .push(&scope.same_organization(&[("w", "c")]))
        .push_bind(" WHERE r.in_block = ", true)
        .push_bind(" AND r.block_id = ", Id(block_id))
        .push_bind(" AND r.container_id = ", Id(container_id))
        .push_bind(" AND w.org_id = ", org.clone())
        .push(" AND w.deleted_at IS NULL");
    container_kinds::push_kinds(&mut sql, "c.kind", kinds);
    sql.push(
        " UNION SELECT r.container_id, r.name, r.org_id FROM blocks AS att \
         JOIN blocks AS p ON p.id = att.parent_id AND p.container_id = att.container_id",
    )
    .push(&scope.same_organization(&[("p", "att")]))
    .push(" JOIN containers AS c ON c.id = p.container_id")
    .push(&scope.same_organization(&[("c", "p")]))
    .push(" JOIN workspaces AS w ON w.id = c.workspace_id")
    .push(&scope.same_organization(&[("w", "c")]))
    .push(" JOIN file_refs AS r ON r.block_id = att.id AND r.container_id = att.container_id")
    .push(&scope.same_organization(&[("r", "att")]))
    .push_bind(" WHERE att.type = ", BlockType::Attachment.as_str())
    .push_bind(" AND r.in_block = ", true)
    .push_bind(" AND att.parent_id = ", Id(block_id))
    .push_bind(" AND att.container_id = ", Id(container_id))
    .push_bind(" AND w.org_id = ", org.clone())
    .push(" AND w.deleted_at IS NULL");
    container_kinds::push_kinds(&mut sql, "c.kind", kinds);
    sql.push(") AS a JOIN files AS f ON f.container_id = a.container_id AND f.name = a.name")
        .push(&scope.same_organization(&[("f", "a")]))
        .push_bind(" WHERE f.container_id = ", Id(container_id))
        .push([
            " AND ",
            byte_len_expr,
            " > 0) AS ranked WHERE prior_bytes < ",
        ])
        .bind(budget_i64)
        .push(" ORDER BY created_at, id");
    sql
}

/// Decodes the longest valid UTF-8 prefix of `raw`, dropping any partial trailing
/// multi-byte sequence produced by byte-level SQL slicing.
fn utf8_prefix(raw: Vec<u8>) -> String {
    match String::from_utf8(raw) {
        Ok(text) => text,
        Err(err) => {
            let valid = err.utf8_error().valid_up_to();
            let mut bytes = err.into_bytes();
            bytes.truncate(valid);
            String::from_utf8(bytes).expect("bytes before valid_up_to are valid UTF-8")
        }
    }
}

impl FromRow for BlockAttachmentText {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        Ok(Self {
            original_name: row.text(0)?,
            search_text: utf8_prefix(row.bytes(1)?),
            truncated: row.bool(2)?,
        })
    }
}

impl FromRow for FileRecord {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        Ok(FileRecord {
            id: row.id(0)?,
            container_id: row.id(1)?,
            stored_name: row.text(2)?,
            name: row.text(3)?,
            extension: row.text(4)?,
            size: row.int(5)?,
            path: row.text(6)?,
            created_at: row.time(7)?,
            version: row.int(8)?,
            created_by: row.id(9)?,
            updated_at: row.opt_time(10)?,
            search_text: row.text(11)?,
            search_text_extracted: row.bool(12)?,
            search_text_truncated: row.bool(13)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_of_the_columns_is_the_columns() {
        assert_eq!(
            FILE_COLUMNS.split(',').count(),
            FILE_COLUMN_COUNT,
            "{FILE_COLUMNS}"
        );
    }
}
