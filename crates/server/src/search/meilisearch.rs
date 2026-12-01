//! The requests to Meilisearch (`search_engine` = `meilisearch`), and what its answers
//! mean.
//!
//! Meilisearch does what a request that changes something asks of it later, as a task
//! it numbers (`taskUid`), and answers at once. Every such request here waits for its
//! task to succeed ([`tasks::wait`]) before it returns, so that what the upkeep has
//! settled is done: a write that is not known to be done is a write that is sent again.
//! Tasks run in the order they were queued, which is what the versions of the writes to
//! the other search server are for: none are held here.
//!
//! Two limits of Meilisearch are known and not worked around: it indexes the first
//! 65,535 words of an attribute and no more (the end of the longest bodies is not
//! found), and reads the first ten words of what is asked for. A search is of the words
//! of the body and the title as Meilisearch's own tokenizers for Korean and English cut
//! them, not as the nori analysis plugin does.

mod filter;
mod index;
mod query;
mod source;
mod tasks;

use std::time::Duration;

use fvoci_model::new_id;
use serde_json::{Value, json};

use super::backend::{ClientError, Hit, IndexFound, Operation, Refused};
use super::query::{MatchBy, Scope};
use super::transport::{INDEX_TIMEOUT, MOST_WRITTEN, Transport};
use crate::config::search::SearchServer;
use tasks::Timings;

/// Where in the JSON of a refusal Meilisearch names its error.
const ERROR_KIND_AT: &str = "/code";

/// The error of an index that is not there.
const INDEX_NOT_FOUND: &str = "index_not_found";

/// The error of a document that is not there, in an index that is.
const DOCUMENT_NOT_FOUND: &str = "document_not_found";

/// One operation of a write, as what is sent of it.
enum Written {
    /// The JSON of a document.
    Put(Vec<u8>),
    /// The identifier of a document to remove.
    Remove(String),
}

impl Written {
    fn of(operation: &Operation) -> Self {
        match operation {
            Operation::Put { document, version } => {
                Self::Put(source::source(document, *version).to_string().into_bytes())
            }
            Operation::Remove { id, .. } => Self::Remove(id.clone()),
        }
    }

    /// About how many bytes it adds to a request.
    fn len(&self) -> usize {
        match self {
            Self::Put(json) => json.len() + 1,
            Self::Remove(id) => id.len() + 4,
        }
    }

    fn is_put(&self) -> bool {
        matches!(self, Self::Put(_))
    }
}

/// The client of Meilisearch.
#[derive(Debug, Clone)]
pub(crate) struct Meilisearch {
    transport: Transport,
    index: String,
    timings: Timings,
}

impl Meilisearch {
    /// The version of [`index::settings`] and of the documents: see [`index::VERSION`].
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
            timings: Timings::default(),
        })
    }

    /// The same, looking at its tasks as `timings` say: for a test that cannot wait a
    /// minute.
    #[cfg(test)]
    fn with_timings(self, timings: Timings) -> Self {
        Self { timings, ..self }
    }

    /// The name of the index.
    pub(super) fn index(&self) -> &str {
        &self.index
    }

    /// The path of the index, or of `under` it (`/search`).
    fn path(&self, under: &str) -> String {
        format!("/indexes/{}{under}", self.index)
    }

    /// A `GET` to the index, or to `under` it.
    fn get(&self, under: &str) -> reqwest::RequestBuilder {
        self.transport.get(&self.path(under))
    }

    /// A `POST` to the index, or to `under` it.
    fn post(&self, under: &str) -> reqwest::RequestBuilder {
        self.transport.post(&self.path(under))
    }

    /// A `PATCH` to the index, or to `under` it.
    fn patch(&self, under: &str) -> reqwest::RequestBuilder {
        self.transport.patch(&self.path(under))
    }

    /// A `DELETE` to the index, or to `under` it.
    fn delete(&self, under: &str) -> reqwest::RequestBuilder {
        self.transport.delete(&self.path(under))
    }

    /// Sends a request that queues a task, and waits until the task has succeeded.
    async fn run(&self, request: reqwest::RequestBuilder) -> Result<(), ClientError> {
        let answer = self.transport.send(request, INDEX_TIMEOUT).await?;
        let uid = tasks::queued(&answer)?;
        tasks::wait(&self.transport, uid, self.timings).await
    }

    /// What is at the name of the index: the document that marks it is asked for, and
    /// an index without it is one this server did not make.
    ///
    /// # Errors
    ///
    /// Returns why the search server did not say.
    pub(super) async fn describe_index(&self) -> Result<IndexFound, ClientError> {
        let request = self.get(&format!("/documents/{}", index::MARKER_ID));
        let answer = self.transport.send(request, INDEX_TIMEOUT).await?;
        if answer.status == 404 {
            match answer.kind() {
                INDEX_NOT_FOUND => return Ok(IndexFound::Absent),
                DOCUMENT_NOT_FOUND => return Ok(IndexFound::Foreign),
                _ => {}
            }
        }
        if let Some(refusal) = answer.refusal() {
            return Err(refusal);
        }
        Ok(match index::read_marker(&answer.body) {
            Some((version, uuid)) => IndexFound::Ours { version, uuid },
            None => IndexFound::Foreign,
        })
    }

    /// Makes the index: by writing the document that marks it, which makes the index
    /// with the primary key `id` in the one task, and then setting it up
    /// ([`index::settings`]), which is the same every time it is done.
    ///
    /// The marker is written first and the settings last, so that an index that is
    /// there with no settings (the server stopped between the two) has a marker no list
    /// of changes was kept for, and is made again.
    ///
    /// # Errors
    ///
    /// Returns why the index was not made.
    pub(super) async fn create_index(&self) -> Result<(), ClientError> {
        let marker = [index::marker(&new_id())];
        let request = self.post("/documents?primaryKey=id").json(&marker);
        self.run(request).await?;
        let request = self.patch("/settings").json(&index::settings());
        self.run(request).await
    }

    /// Removes the index; one that is not there is removed.
    ///
    /// # Errors
    ///
    /// Returns why the index was not removed.
    pub(super) async fn delete_index(&self) -> Result<(), ClientError> {
        match self.run(self.delete("")).await {
            Err(error) if error.is_missing_index() => Ok(()),
            done => done,
        }
    }

    /// Writes documents, in the order given, and returns once every task has
    /// succeeded. Returns what became of each: `None` for one that was written, or why
    /// Meilisearch refused it. A batch of documents is one task, which fails whole when
    /// one of them is what Meilisearch will not take: then each is put by itself, so
    /// that only that one is refused. A document is made into JSON as the request it
    /// goes in is filled, so that no more than one request's worth of JSON (about
    /// [`MOST_WRITTEN`] bytes, and one document more) is held at a time.
    ///
    /// # Errors
    ///
    /// Returns why a request was not done at all: then what earlier requests of this
    /// call wrote stays.
    pub(super) async fn write(
        &self,
        operations: &[Operation],
    ) -> Result<Vec<Option<Refused>>, ClientError> {
        let mut refusals = Vec::with_capacity(operations.len());
        let mut chunk: Vec<Written> = Vec::new();
        let mut bytes = 0;
        for operation in operations {
            let written = Written::of(operation);
            if !chunk.is_empty() && bytes + written.len() > MOST_WRITTEN {
                refusals.extend(self.write_chunk(&chunk).await?);
                chunk.clear();
                bytes = 0;
            }
            bytes += written.len();
            chunk.push(written);
        }
        if !chunk.is_empty() {
            refusals.extend(self.write_chunk(&chunk).await?);
        }
        Ok(refusals)
    }

    /// One request's worth of [`Meilisearch::write`], in runs of puts and of removals
    /// that keep the order it was asked in.
    async fn write_chunk(&self, chunk: &[Written]) -> Result<Vec<Option<Refused>>, ClientError> {
        let mut refusals = Vec::with_capacity(chunk.len());
        for run in chunk.chunk_by(|a, b| a.is_put() == b.is_put()) {
            if run.first().is_some_and(Written::is_put) {
                let documents: Vec<&[u8]> = run
                    .iter()
                    .filter_map(|written| match written {
                        Written::Put(json) => Some(json.as_slice()),
                        Written::Remove(_) => None,
                    })
                    .collect();
                refusals.extend(self.put(&documents).await?);
            } else {
                let ids: Vec<&str> = run
                    .iter()
                    .filter_map(|written| match written {
                        Written::Remove(id) => Some(id.as_str()),
                        Written::Put(_) => None,
                    })
                    .collect();
                self.run(self.post("/documents/delete-batch").json(&ids))
                    .await?;
                refusals.extend(ids.iter().map(|_| None));
            }
        }
        Ok(refusals)
    }

    /// Puts documents of JSON text, in one task; one by one if that task failed for
    /// what it was asked to do. A task that failed otherwise (an internal error of the
    /// search server, a task that was canceled) is no document's fault: it is the
    /// failure of the whole call, and what is not done is sent again.
    async fn put(&self, documents: &[&[u8]]) -> Result<Vec<Option<Refused>>, ClientError> {
        match self.add(documents).await {
            Ok(()) => Ok(vec![None; documents.len()]),
            // An index that is not there is no document's fault: the upkeep makes it
            // again, and each document is not asked for one by one.
            Err(error @ ClientError::TaskFailed { .. }) if error.is_missing_index() => Err(error),
            Err(ClientError::TaskFailed {
                kind,
                by_request: true,
            }) if documents.len() == 1 => Ok(vec![Some(Refused { kind, holds: None })]),
            Err(ClientError::TaskFailed {
                by_request: true, ..
            }) => {
                let mut refusals = Vec::with_capacity(documents.len());
                for document in documents {
                    refusals.push(match self.add(&[document]).await {
                        Ok(()) => None,
                        Err(error @ ClientError::TaskFailed { .. }) if error.is_missing_index() => {
                            return Err(error);
                        }
                        Err(ClientError::TaskFailed {
                            kind,
                            by_request: true,
                        }) => Some(Refused { kind, holds: None }),
                        Err(error) => return Err(error),
                    });
                }
                Ok(refusals)
            }
            Err(error) => Err(error),
        }
    }

    /// The task that adds `documents`, of JSON text, or replaces those that are there.
    async fn add(&self, documents: &[&[u8]]) -> Result<(), ClientError> {
        let mut body =
            Vec::with_capacity(documents.iter().map(|json| json.len() + 1).sum::<usize>() + 2);
        body.push(b'[');
        for (position, json) in documents.iter().enumerate() {
            if position > 0 {
                body.push(b',');
            }
            body.extend_from_slice(json);
        }
        body.push(b']');
        let request = self
            .post("/documents")
            .header("content-type", "application/json")
            .body(body);
        self.run(request).await
    }

    /// Nothing to do: what a task has done is searched as soon as the task has
    /// succeeded. Not async, there being nothing to wait for.
    #[expect(
        clippy::unused_self,
        reason = "one of the requests every backend answers"
    )]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "as the request of every backend is"
    )]
    pub(super) fn refresh(&self) -> Result<(), ClientError> {
        Ok(())
    }

    /// Removes every document of `scope`.
    ///
    /// # Errors
    ///
    /// Returns why the documents were not removed.
    pub(super) async fn remove_documents(&self, scope: &Scope<'_>) -> Result<(), ClientError> {
        let request = self
            .post("/documents/delete")
            .json(&json!({"filter": filter::of_scope(scope)}));
        self.run(request).await
    }

    /// None: Meilisearch does tasks in the order they were queued, and holds no version
    /// of a document to be past. Not async, there being nothing to ask.
    #[expect(
        clippy::unused_self,
        reason = "one of the requests every backend answers"
    )]
    #[expect(
        clippy::unnecessary_wraps,
        reason = "as the request of every backend is"
    )]
    pub(super) fn highest_version(&self) -> Result<Option<i64>, ClientError> {
        Ok(None)
    }

    /// Finds up to `size` documents of `scope` by `match_by`, past the `from` that match
    /// best, the best match first, within `timeout`.
    ///
    /// # Errors
    ///
    /// Returns why nothing was found out: an index that is not there is a refusal.
    pub(super) async fn search(
        &self,
        scope: &Scope<'_>,
        match_by: MatchBy<'_>,
        from: usize,
        size: usize,
        timeout: Duration,
    ) -> Result<Vec<Hit>, ClientError> {
        let Some(body) = query::search(scope, match_by, from, size) else {
            return Ok(Vec::new());
        };
        let request = self.post("/search").json(&body);
        let answer = self.transport.send(request, timeout).await?;
        if let Some(refusal) = answer.refusal() {
            return Err(refusal);
        }
        let hits = answer
            .body
            .get("hits")
            .and_then(Value::as_array)
            .ok_or(ClientError::Unreadable)?;
        query::hits(hits, match_by).ok_or(ClientError::Unreadable)
    }
}

#[cfg(test)]
mod tests;
