//! The requests to Elasticsearch and `OpenSearch` (`search_engine` = `opensearch`), and
//! what their answers mean.
//!
//! The two take the same requests here: making and removing an index, describing it,
//! `_bulk`, and `_search`. Where the two differ, in how the server signs in and in what
//! an answer that refuses says, this file reads both.

mod index;
mod query;
mod source;

use std::time::Duration;

use serde_json::{Value, json};

use super::backend::{ClientError, Hit, IndexFound, Operation, Refused, snippet_parts};
use super::query::{MatchBy, Scope};
use super::transport::{Answer, INDEX_TIMEOUT, MOST_WRITTEN, Transport, kind_of};
use super::version::DocumentVersion;
use crate::config::search::SearchServer;

/// Where in the JSON of a refusal these servers name its error.
const ERROR_KIND_AT: &str = "/error/type";

/// What a line of `_bulk` says of the document it writes: its identifier and its
/// version. `external_gte` and not `external`: a removal by query
/// ([`OpenSearch::remove_documents`]) leaves a document's version one past the one it
/// was written with, and what is put after it, read later, may have just that one.
fn versioned(id: &str, version: DocumentVersion) -> Value {
    json!({"_id": id, "version": version.get(), "version_type": "external_gte"})
}

/// The lines of the operation in a `_bulk` request.
fn lines(operation: &Operation) -> String {
    match operation {
        Operation::Put { document, version } => format!(
            "{}\n{}\n",
            json!({"index": versioned(&document.id, *version)}),
            source::source(document, *version)
        ),
        Operation::Remove { id, version } => {
            format!("{}\n", json!({"delete": versioned(id, *version)}))
        }
    }
}

/// The member of an item of the answer that says what became of the operation.
fn answered_under(operation: &Operation) -> &'static str {
    match operation {
        Operation::Put { .. } => "index",
        Operation::Remove { .. } => "delete",
    }
}

/// The version a refusal of a write for its version says the search server holds of
/// the document: both say `… current version [N] is higher …` under the type
/// `version_conflict_engine_exception`. `None` for any other refusal.
fn version_held(outcome: &Value) -> Option<i64> {
    if outcome.pointer("/error/type")?.as_str()? != "version_conflict_engine_exception" {
        return None;
    }
    let reason = outcome.pointer("/error/reason")?.as_str()?;
    let (_, after) = reason.split_once("current version [")?;
    let (digits, _) = after.split_once(']')?;
    digits.parse().ok()
}

/// The client of Elasticsearch or `OpenSearch`.
#[derive(Debug, Clone)]
pub(crate) struct OpenSearch {
    transport: Transport,
    index: String,
}

impl OpenSearch {
    /// The version of [`index::definition`]: see [`index::VERSION`].
    pub(super) const DEFINITION_VERSION: i64 = index::VERSION;

    /// The client of the search server the configuration names.
    ///
    /// # Errors
    ///
    /// Returns an error if the TLS of the client cannot be set up.
    pub(super) fn new(server: &SearchServer) -> anyhow::Result<Self> {
        Ok(Self {
            transport: Transport::new(server, ERROR_KIND_AT)?,
            index: server.index.clone(),
        })
    }

    /// The name of the index.
    pub(super) fn index(&self) -> &str {
        &self.index
    }

    /// The path of the index, or of `under` it (`/_search`).
    fn path(&self, under: &str) -> String {
        format!("/{}{under}", self.index)
    }

    /// A `GET` to the index, or to `under` it.
    fn get(&self, under: &str) -> reqwest::RequestBuilder {
        self.transport.get(&self.path(under))
    }

    /// A `PUT` to the index, or to `under` it.
    fn put(&self, under: &str) -> reqwest::RequestBuilder {
        self.transport.put(&self.path(under))
    }

    /// A `POST` to the index, or to `under` it.
    fn post(&self, under: &str) -> reqwest::RequestBuilder {
        self.transport.post(&self.path(under))
    }

    /// A `DELETE` to the index, or to `under` it.
    fn delete(&self, under: &str) -> reqwest::RequestBuilder {
        self.transport.delete(&self.path(under))
    }

    async fn send(
        &self,
        request: reqwest::RequestBuilder,
        timeout: Duration,
    ) -> Result<Answer, ClientError> {
        self.transport.send(request, timeout).await
    }

    /// What is at the name of the index.
    ///
    /// # Errors
    ///
    /// Returns why the search server did not say.
    pub(super) async fn describe_index(&self) -> Result<IndexFound, ClientError> {
        let answer = self.send(self.get(""), INDEX_TIMEOUT).await?;
        if answer.status == 404 {
            return Ok(IndexFound::Absent);
        }
        if let Some(refusal) = answer.refusal() {
            return Err(refusal);
        }
        // The description is under the name of the index, or under the name of the
        // index an alias of this name stands for: one index either way.
        let described = answer
            .body
            .as_object()
            .filter(|indices| indices.len() == 1)
            .and_then(|indices| indices.values().next())
            .ok_or(ClientError::Unreadable)?;
        let Some(version) = index::version_of(described) else {
            return Ok(IndexFound::Foreign);
        };
        let uuid = described
            .pointer("/settings/index/uuid")
            .and_then(Value::as_str)
            .ok_or(ClientError::Unreadable)?;
        Ok(IndexFound::Ours {
            version,
            uuid: uuid.to_owned(),
        })
    }

    /// Makes the index, from [`index::definition`].
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NoNori`] if the search server knows no nori, and
    /// otherwise why the index was not made: one that is there already is a refusal.
    pub(super) async fn create_index(&self) -> Result<(), ClientError> {
        let request = self.put("").json(&index::definition());
        let answer = self.send(request, INDEX_TIMEOUT).await?;
        let Some(refusal) = answer.refusal() else {
            return Ok(());
        };
        // Both say `Unknown tokenizer type [nori_tokenizer] for [...]`, or the same of
        // a filter of nori's, with the status 400.
        let names_nori = answer
            .body
            .pointer("/error/reason")
            .and_then(Value::as_str)
            .is_some_and(|reason| reason.contains("nori_"));
        if answer.status == 400 && names_nori {
            return Err(ClientError::NoNori);
        }
        Err(refusal)
    }

    /// Removes the index; one that is not there is removed.
    ///
    /// # Errors
    ///
    /// Returns why the index was not removed.
    pub(super) async fn delete_index(&self) -> Result<(), ClientError> {
        let answer = self.send(self.delete(""), INDEX_TIMEOUT).await?;
        match answer.refusal() {
            Some(refusal) if answer.status != 404 => Err(refusal),
            _ => Ok(()),
        }
    }

    /// Writes documents, in the order given. Returns what became of each: `None` for
    /// one that was written (a removal of what was not there too), or the name of the
    /// search server's error for one it refused.
    ///
    /// # Errors
    ///
    /// Returns why a request was not taken at all: then none of it was written, and
    /// what earlier requests of this call wrote stays.
    pub(super) async fn write(
        &self,
        operations: &[Operation],
    ) -> Result<Vec<Option<Refused>>, ClientError> {
        let mut refusals = Vec::with_capacity(operations.len());
        let mut sent = 0;
        while sent < operations.len() {
            let mut body = String::new();
            let mut count = 0;
            for operation in &operations[sent..] {
                let lines = lines(operation);
                if count > 0 && body.len() + lines.len() > MOST_WRITTEN {
                    break;
                }
                body.push_str(&lines);
                count += 1;
            }
            let batch = &operations[sent..sent + count];
            refusals.extend(self.write_batch(batch, body).await?);
            sent += count;
        }
        Ok(refusals)
    }

    /// One `_bulk` request of [`OpenSearch::write`].
    async fn write_batch(
        &self,
        operations: &[Operation],
        body: String,
    ) -> Result<Vec<Option<Refused>>, ClientError> {
        let request = self
            .post("/_bulk")
            .header("content-type", "application/x-ndjson")
            .body(body);
        let answer = self.send(request, INDEX_TIMEOUT).await?;
        if let Some(refusal) = answer.refusal() {
            return Err(refusal);
        }
        let items = answer
            .body
            .get("items")
            .and_then(Value::as_array)
            .filter(|items| items.len() == operations.len())
            .ok_or(ClientError::Unreadable)?;
        Ok(operations
            .iter()
            .zip(items)
            .map(|(operation, item)| {
                let outcome = &item[answered_under(operation)];
                let status = outcome["status"].as_u64().unwrap_or(0);
                let removed_nothing =
                    matches!(operation, Operation::Remove { .. }) && status == 404;
                if (200..300).contains(&status) || removed_nothing {
                    None
                } else {
                    Some(Refused {
                        kind: kind_of(outcome, ERROR_KIND_AT),
                        holds: version_held(outcome),
                    })
                }
            })
            .collect())
    }

    /// Makes what was written until now visible to searches and removals by query.
    ///
    /// # Errors
    ///
    /// Returns why the index was not refreshed.
    pub(super) async fn refresh(&self) -> Result<(), ClientError> {
        let answer = self.send(self.post("/_refresh"), INDEX_TIMEOUT).await?;
        answer.refusal().map_or(Ok(()), Err)
    }

    /// Removes every document of `scope` that searches see.
    ///
    /// # Errors
    ///
    /// Returns why the documents were not removed, all of them or some.
    pub(super) async fn remove_documents(&self, scope: &Scope<'_>) -> Result<(), ClientError> {
        let request = self
            .post("/_delete_by_query?refresh=true&conflicts=proceed")
            .json(&query::every_document(scope));
        let answer = self.send(request, INDEX_TIMEOUT).await?;
        if let Some(refusal) = answer.refusal() {
            return Err(refusal);
        }
        // What it did not get to, or left for a conflict, is still there.
        let count = |member: &str| answer.body[member].as_u64().unwrap_or(0);
        let failed = answer.body["failures"]
            .as_array()
            .is_some_and(|failures| !failures.is_empty());
        let timed_out = answer.body["timed_out"].as_bool().unwrap_or(false);
        if failed || timed_out || count("version_conflicts") > 0 {
            return Err(ClientError::Partial);
        }
        Ok(())
    }

    /// The highest version a document of the index was written with (`sent`), if it
    /// holds one.
    ///
    /// # Errors
    ///
    /// Returns why the search server did not say.
    pub(super) async fn highest_version(&self) -> Result<Option<i64>, ClientError> {
        // An aggregation reads what was refreshed.
        self.refresh().await?;
        let request = self.post("/_search").json(&json!({
            "size": 0,
            "track_total_hits": false,
            "aggs": {"sent": {"max": {"field": "sent"}}},
        }));
        let answer = self.send(request, INDEX_TIMEOUT).await?;
        if let Some(refusal) = answer.refusal() {
            return Err(refusal);
        }
        let highest = &answer.body["aggregations"]["sent"]["value"];
        if highest.is_null() {
            return Ok(None);
        }
        if let Some(highest) = highest.as_i64() {
            return Ok(Some(highest));
        }
        // Both answer the maximum as a JSON number, a float for a long: a version, a
        // whole number of microseconds, is well within a float's whole numbers, and is
        // read rounded up so that what follows it is past it.
        let highest = highest.as_f64().ok_or(ClientError::Unreadable)?.ceil();
        format!("{highest:.0}")
            .parse::<i64>()
            .map(Some)
            .map_err(|error| {
                tracing::warn!(%error, highest, "the highest version of the index could not be read");
                ClientError::Unreadable
            })
    }

    /// Finds up to `size` documents of `scope` by `match_by`, past the `from` that match
    /// best, the best match first, within `timeout`.
    ///
    /// # Errors
    ///
    /// Returns why nothing was found out: an index that is not there is a refusal, and
    /// an answer that holds a part of what matches is none.
    pub(super) async fn search(
        &self,
        scope: &Scope<'_>,
        match_by: MatchBy<'_>,
        from: usize,
        size: usize,
        timeout: Duration,
    ) -> Result<Vec<Hit>, ClientError> {
        let request = self
            .post("/_search")
            .json(&query::search(scope, match_by, from, size));
        let answer = self.send(request, timeout).await?;
        if let Some(refusal) = answer.refusal() {
            return Err(refusal);
        }
        let timed_out = answer.body["timed_out"].as_bool().unwrap_or(false);
        let failed_shards = answer
            .body
            .pointer("/_shards/failed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if timed_out || failed_shards > 0 {
            return Err(ClientError::Partial);
        }
        let hits = answer
            .body
            .pointer("/hits/hits")
            .and_then(Value::as_array)
            .ok_or(ClientError::Unreadable)?;
        hits.iter()
            .map(|hit| {
                let id = hit.get("_id").and_then(Value::as_str);
                Ok(Hit {
                    id: id.ok_or(ClientError::Unreadable)?.to_owned(),
                    digest: hit
                        .pointer("/_source/digest")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    snippet: hit
                        .pointer("/highlight/text/0")
                        .and_then(Value::as_str)
                        .map_or_default(snippet_parts),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_refusal_for_a_lower_version_says_the_version_held() {
        let refused = |kind: &str, reason: &str| json!({"status": 409, "error": {"type": kind, "reason": reason}});
        // As Elasticsearch and OpenSearch say it, for external_gte and for external.
        for reason in [
            "[c1]: version conflict, current version [1794747538116988] is higher than the one provided [17]",
            "[c1]: version conflict, current version [1794747538116988] is higher or equal to the one provided [17]",
        ] {
            assert_eq!(
                version_held(&refused("version_conflict_engine_exception", reason)),
                Some(1_794_747_538_116_988),
                "{reason}"
            );
        }
        assert_eq!(
            version_held(&refused("mapper_parsing_exception", "current version [3]")),
            None
        );
        assert_eq!(
            version_held(&refused("version_conflict_engine_exception", "no number")),
            None
        );
        assert_eq!(version_held(&json!({"status": 429})), None);
    }

    #[test]
    fn every_write_says_its_version_and_that_one_as_high_wins() {
        let version = crate::search::version::Versions::default().next();
        let removal = Operation::Remove {
            id: "c1".to_owned(),
            version,
        };
        let line: Value = serde_json::from_str(lines(&removal).trim()).expect("a line");
        assert_eq!(
            line,
            json!({"delete": {"_id": "c1", "version": version.get(), "version_type": "external_gte"}})
        );
    }
}
