//! Workspace search (`Cmd+K`) across readable `Trip` containers, itinerary stops, and bookings.

use fvoci_model::{ContainerKind, SearchHit, SearchKind, SnippetPart};

use crate::Store;
use crate::db::{Id, Scope, Sql};
use crate::error::StoreError;

/// Maximum number of trip hits returned per search request.
const MAX_TRIP_SEARCH_LIMIT: usize = 100;

/// Adds a case-insensitive substring check using `strpos`, never `LIKE`, avoiding
/// wildcard interpretation and quadratic pattern backtracking. ASCII letters alone are
/// put in lower case, as `lower` does under the collation `C`.
fn push_contains(sql: &mut Sql, column: &'static str, word: &str) {
    let needle = word.to_ascii_lowercase();
    sql.push_bind(["strpos(lower(", column, " COLLATE \"C\"), "], needle)
        .push(") > 0");
}

/// Builds snippet parts highlighting the first occurrence of any query word.
fn build_snippet(text: &str, words: &[String]) -> Vec<SnippetPart> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    let mut best: Option<(usize, usize)> = None;
    for w in words {
        let wl = w.to_ascii_lowercase();
        if wl.is_empty() {
            continue;
        }
        if let Some(pos) = lower.find(&wl) {
            let candidate = (pos, pos + wl.len());
            if best.is_none_or(|b| candidate.0 < b.0) {
                best = Some(candidate);
            }
        }
    }
    let Some((start, end)) = best else {
        return vec![SnippetPart {
            text: truncate_chars(trimmed, 160),
            matched: false,
        }];
    };
    let mut parts = Vec::new();
    if start > 0 && trimmed.is_char_boundary(start) {
        parts.push(SnippetPart {
            text: trimmed[..start].to_owned(),
            matched: false,
        });
    }
    if trimmed.is_char_boundary(start) && trimmed.is_char_boundary(end) {
        parts.push(SnippetPart {
            text: trimmed[start..end].to_owned(),
            matched: true,
        });
    }
    if end < trimmed.len() && trimmed.is_char_boundary(end) {
        parts.push(SnippetPart {
            text: truncate_chars(&trimmed[end..], 120),
            matched: false,
        });
    }
    parts
}

fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((idx, _)) => format!("{}…", &text[..idx]),
        None => text.to_owned(),
    }
}

impl Store {
    /// Searches readable `Trip` containers in `workspace_id` matching every word in `words`
    /// across:
    /// - Trip container title
    /// - Stop `title`, `place_name`, and `formatted_address`
    /// - Booking `provider`, `code_or_flight_no`, and `confirmation_no`
    ///
    /// Caller MUST pass only `readable_trip_ids` that the authenticated user is permitted to read.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if any query fails.
    pub async fn search_trip_content(
        &self,
        workspace_id: &str,
        readable_trip_ids: &[String],
        words: &[String],
        limit: usize,
    ) -> Result<Vec<SearchHit>, StoreError> {
        let words: Vec<String> = words
            .iter()
            .filter(|w| !w.is_empty() && !w.contains('\0'))
            .cloned()
            .collect();
        if readable_trip_ids.is_empty() || words.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let capped = limit.min(MAX_TRIP_SEARCH_LIMIT);
        let capped_i64 = i64::try_from(capped).unwrap_or(100);

        self.with_conn(async |scope| {
            let mut hits = Vec::new();
            search_trip_titles(
                scope,
                workspace_id,
                readable_trip_ids,
                &words,
                capped_i64,
                &mut hits,
            )
            .await?;
            if hits.len() < capped {
                search_trip_stops(
                    scope,
                    workspace_id,
                    readable_trip_ids,
                    &words,
                    capped_i64,
                    &mut hits,
                )
                .await?;
            }
            if hits.len() < capped {
                search_trip_bookings(
                    scope,
                    workspace_id,
                    readable_trip_ids,
                    &words,
                    capped_i64,
                    &mut hits,
                )
                .await?;
            }
            hits.truncate(capped);
            Ok(hits)
        })
        .await
    }
}

async fn search_trip_titles(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    trip_ids: &[String],
    words: &[String],
    limit: i64,
    hits: &mut Vec<SearchHit>,
) -> Result<(), StoreError> {
    let mut sql = scope.sql(
        "SELECT c.id, c.title FROM containers AS c \
         WHERE c.workspace_id = ",
    );
    sql.bind(Id(workspace_id))
        .push_bind(" AND c.kind = ", ContainerKind::Trip.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push(" AND c.id IN (")
        .bind_list(trip_ids.iter().map(|id| Id(id)))
        .push(")");
    for word in words {
        sql.push(" AND ");
        push_contains(&mut sql, "c.title", word);
    }
    sql.push(" ORDER BY c.updated_at DESC, c.id ASC")
        .push_bind(" LIMIT ", limit);
    for row in scope.fetch_all(sql).await? {
        let id = row.id(0)?;
        let title = row.text(1)?;
        hits.push(SearchHit {
            id: id.clone(),
            kind: SearchKind::Trip,
            container_id: id,
            container_kind: ContainerKind::Trip,
            container_title: title.clone(),
            title: title.clone(),
            number: None,
            snippet: build_snippet(&title, words),
        });
    }
    Ok(())
}

async fn search_trip_stops(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    trip_ids: &[String],
    words: &[String],
    limit: i64,
    hits: &mut Vec<SearchHit>,
) -> Result<(), StoreError> {
    let mut sql = scope.sql(
        "SELECT s.id, s.container_id, c.title, s.title, s.place_name, s.formatted_address \
         FROM trip_stops AS s \
         JOIN containers AS c ON c.id = s.container_id",
    );
    sql.push(&scope.same_organization(&[("s", "c")]))
        .push_bind(" WHERE c.workspace_id = ", Id(workspace_id))
        .push_bind(" AND c.kind = ", ContainerKind::Trip.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push_bind(" AND s.org_id = ", scope.org()?)
        .push(" AND s.container_id IN (")
        .bind_list(trip_ids.iter().map(|id| Id(id)))
        .push(")");
    for word in words {
        sql.push(" AND (");
        push_contains(&mut sql, "s.title", word);
        sql.push(" OR ");
        push_contains(&mut sql, "s.place_name", word);
        sql.push(" OR ");
        push_contains(&mut sql, "s.formatted_address", word);
        sql.push(")");
    }
    sql.push(" ORDER BY s.updated_at DESC, s.id ASC")
        .push_bind(" LIMIT ", limit);
    for row in scope.fetch_all(sql).await? {
        let stop_id = row.id(0)?;
        let container_id = row.id(1)?;
        let container_title = row.text(2)?;
        let title = row.text(3)?;
        let place = row.text(4)?;
        let addr = row.text(5)?;
        let combined = [place.as_str(), addr.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let snippet_src = if combined.is_empty() {
            title.as_str()
        } else {
            combined.as_str()
        };
        let snippet = build_snippet(snippet_src, words);
        hits.push(SearchHit {
            id: stop_id,
            kind: SearchKind::Trip,
            container_id,
            container_kind: ContainerKind::Trip,
            container_title,
            title,
            number: None,
            snippet,
        });
    }
    Ok(())
}

async fn search_trip_bookings(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    trip_ids: &[String],
    words: &[String],
    limit: i64,
    hits: &mut Vec<SearchHit>,
) -> Result<(), StoreError> {
    let mut sql = scope.sql(
        "SELECT b.id, b.container_id, c.title, b.provider, b.code_or_flight_no, \
         b.confirmation_no FROM trip_bookings AS b \
         JOIN containers AS c ON c.id = b.container_id",
    );
    sql.push(&scope.same_organization(&[("b", "c")]))
        .push_bind(" WHERE c.workspace_id = ", Id(workspace_id))
        .push_bind(" AND c.kind = ", ContainerKind::Trip.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push_bind(" AND b.org_id = ", scope.org()?)
        .push(" AND b.container_id IN (")
        .bind_list(trip_ids.iter().map(|id| Id(id)))
        .push(")");
    for word in words {
        sql.push(" AND (");
        push_contains(&mut sql, "b.provider", word);
        sql.push(" OR ");
        push_contains(&mut sql, "b.code_or_flight_no", word);
        sql.push(" OR ");
        push_contains(&mut sql, "b.confirmation_no", word);
        sql.push(")");
    }
    sql.push(" ORDER BY b.updated_at DESC, b.id ASC")
        .push_bind(" LIMIT ", limit);
    for row in scope.fetch_all(sql).await? {
        let booking_id = row.id(0)?;
        let container_id = row.id(1)?;
        let container_title = row.text(2)?;
        let provider = row.text(3)?;
        let code = row.text(4)?;
        let conf = row.text(5)?;
        let detail = [code.as_str(), conf.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let snippet_src = if detail.is_empty() {
            provider.as_str()
        } else {
            detail.as_str()
        };
        let snippet = build_snippet(snippet_src, words);
        hits.push(SearchHit {
            id: booking_id,
            kind: SearchKind::Trip,
            container_id,
            container_kind: ContainerKind::Trip,
            container_title,
            title: provider,
            number: None,
            snippet,
        });
    }
    Ok(())
}
