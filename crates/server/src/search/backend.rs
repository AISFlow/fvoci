//! The search server as the rest of the search sees it, whichever it is: the requests
//! the upkeep and the searches make of it, and what its answers mean.
//!
//! [`SearchEngineBackend`] is the one place that tells the search servers apart
//! (`search_engine`). Each backend speaks its server's own language (its requests, its
//! query language, how it names an error); everything above it asks in terms of
//! [`Scope`], [`MatchBy`] and [`Operation`], and is answered in [`Hit`],
//! [`IndexFound`] and [`ClientError`].

use std::time::Duration;

use fvoci_model::SnippetPart;
use fvoci_store::SearchDocument;

use super::meilisearch::Meilisearch;
use super::opensearch::OpenSearch;
use super::query::{MATCH_END, MATCH_START, MatchBy, Scope};
use super::version::DocumentVersion;
use crate::config::search::{SearchEngine, SearchServer};

/// Why no answer came from the search server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoAnswer {
    /// The connection could not be opened: nothing listens there, or its certificate
    /// does not hold.
    Connection,
    /// The answer did not come in the time the request had.
    Timeout,
    /// Anything else: the connection broke, or the request could not be sent.
    Other,
}

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Connection => "no connection",
            Self::Timeout => "no answer in time",
            Self::Other => "the request failed",
        })
    }
}

impl From<&reqwest::Error> for NoAnswer {
    fn from(error: &reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else if error.is_connect() {
            Self::Connection
        } else {
            Self::Other
        }
    }
}

/// Why a request to the search server came to nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ClientError {
    /// No answer: the connection failed, or the answer did not come in time.
    #[error("the search server did not answer ({0})")]
    Unreachable(NoAnswer),
    /// A search was answered with a part of what matches, or a removal removed a
    /// part: the search server ran out of its own time, or some of the index did not
    /// answer.
    #[error("the search server did a request in part")]
    Partial,
    /// The search server has no analyser of Korean text.
    #[error("the search server has no nori analysis plugin")]
    NoNori,
    /// The search server holds, under the name of the index, what this server may
    /// not make its index of: an index it did not make, or one a newer server made.
    #[error("the search server holds another index under the name")]
    NoIndex,
    /// A task the search server queued did not succeed: the code of its error.
    #[error("the search server failed a task ({kind})")]
    TaskFailed {
        /// The code of its error, or `unknown`.
        kind: String,
        /// Whether the task failed for what it was asked to do (its error is of the
        /// type `invalid_request`, as for a document it will not take) and not for the
        /// state of the search server (an internal error, a task that was canceled).
        by_request: bool,
    },
    /// A task the search server queued was not done in time.
    #[error("the search server did not finish a task in time")]
    TaskLate,
    /// The search server refused the request: its status, and the name of its error.
    #[error("the search server answered {status} ({kind})")]
    Refused {
        /// The status of the answer.
        status: u16,
        /// The name of its error, or `unknown`.
        kind: String,
    },
    /// An answer that is not what the search server answers such a request with.
    #[error("the search server's answer could not be read")]
    Unreadable,
}

impl ClientError {
    /// Whether the search server said that the index is not there.
    pub(crate) fn is_missing_index(&self) -> bool {
        match self {
            Self::Refused { status: 404, kind } => {
                kind == "index_not_found_exception" || kind == "index_not_found"
            }
            Self::TaskFailed { kind, .. } => kind == "index_not_found",
            _ => false,
        }
    }
}

/// What is at the name of the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IndexFound {
    /// Nothing.
    Absent,
    /// An index with this server's mark, made from the definition of some version.
    Ours {
        /// The version of the definition it was made from
        /// ([`SearchEngineBackend::definition_version`]).
        version: i64,
        /// The identifier the search server gave it when it was made.
        uuid: String,
    },
    /// An index that does not say it is this server's.
    Foreign,
}

/// A write of one document, of what was read from the database at `version`
/// ([`super::version::Versions`]). A search server that orders writes by their
/// versions does it unless it did a write of the same document of a higher version:
/// then it refuses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Operation {
    /// The document is put, in place of what the search server holds of its card or
    /// page.
    Put {
        document: SearchDocument,
        version: DocumentVersion,
    },
    /// The document of the card of this identifier is removed, if there is one.
    Remove {
        id: String,
        version: DocumentVersion,
    },
}

/// Why the search server did not do a write of one document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused {
    /// The name of its error, or `unknown`.
    pub(crate) kind: String,
    /// For a write of a version lower than what it holds of the document (or remembers
    /// of its removal): that version, as the search server says it.
    pub(crate) holds: Option<i64>,
}

/// What a search found of one document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hit {
    /// The identifier of the document, which is its card's or page's.
    pub(crate) id: String,
    /// The digest the document was indexed with.
    pub(crate) digest: String,
    /// A piece of the text it was indexed with.
    pub(crate) snippet: Vec<SnippetPart>,
}

/// The search server the configuration names, and the requests of its kind.
#[derive(Debug, Clone)]
pub(crate) enum SearchEngineBackend {
    /// Elasticsearch or `OpenSearch`, with the nori analysis plugin.
    OpenSearch(OpenSearch),
    /// Meilisearch.
    Meilisearch(Meilisearch),
}

impl SearchEngineBackend {
    /// The backend of the search server the configuration names.
    ///
    /// # Errors
    ///
    /// Returns an error if the TLS of the client cannot be set up.
    pub(crate) fn new(server: &SearchServer) -> anyhow::Result<Self> {
        match server.engine {
            SearchEngine::OpenSearch => Ok(Self::OpenSearch(OpenSearch::new(server)?)),
            SearchEngine::Meilisearch => Ok(Self::Meilisearch(Meilisearch::new(server)?)),
        }
    }

    /// The name of the index.
    pub(crate) fn index(&self) -> &str {
        match self {
            Self::OpenSearch(backend) => backend.index(),
            Self::Meilisearch(backend) => backend.index(),
        }
    }

    /// The version of the definition this backend makes its index from: an index made
    /// from another is made again.
    pub(crate) fn definition_version(&self) -> i64 {
        match self {
            Self::OpenSearch(_) => OpenSearch::DEFINITION_VERSION,
            Self::Meilisearch(_) => Meilisearch::DEFINITION_VERSION,
        }
    }

    /// What is at the name of the index.
    ///
    /// # Errors
    ///
    /// Returns why the search server did not say.
    pub(crate) async fn describe_index(&self) -> Result<IndexFound, ClientError> {
        match self {
            Self::OpenSearch(backend) => backend.describe_index().await,
            Self::Meilisearch(backend) => backend.describe_index().await,
        }
    }

    /// Makes the index, from the definition of the backend.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NoNori`] if the search server knows no nori, and
    /// otherwise why the index was not made: one that is there already is a refusal.
    pub(crate) async fn create_index(&self) -> Result<(), ClientError> {
        match self {
            Self::OpenSearch(backend) => backend.create_index().await,
            Self::Meilisearch(backend) => backend.create_index().await,
        }
    }

    /// Removes the index; one that is not there is removed.
    ///
    /// # Errors
    ///
    /// Returns why the index was not removed.
    pub(crate) async fn delete_index(&self) -> Result<(), ClientError> {
        match self {
            Self::OpenSearch(backend) => backend.delete_index().await,
            Self::Meilisearch(backend) => backend.delete_index().await,
        }
    }

    /// Writes documents, in the order given. Returns what became of each: `None` for
    /// one that was written (a removal of what was not there too), or why the search
    /// server refused it.
    ///
    /// # Errors
    ///
    /// Returns why a request was not taken at all: then none of it was written, and
    /// what earlier requests of this call wrote stays.
    pub(crate) async fn write(
        &self,
        operations: &[Operation],
    ) -> Result<Vec<Option<Refused>>, ClientError> {
        match self {
            Self::OpenSearch(backend) => backend.write(operations).await,
            Self::Meilisearch(backend) => backend.write(operations).await,
        }
    }

    /// Makes what was written until now visible to searches and removals by query.
    ///
    /// # Errors
    ///
    /// Returns why the index was not refreshed.
    pub(crate) async fn refresh(&self) -> Result<(), ClientError> {
        match self {
            Self::OpenSearch(backend) => backend.refresh().await,
            Self::Meilisearch(backend) => backend.refresh(),
        }
    }

    /// Removes every document of `scope` that searches see.
    ///
    /// # Errors
    ///
    /// Returns why the documents were not removed, all of them or some.
    pub(crate) async fn remove_documents(&self, scope: &Scope<'_>) -> Result<(), ClientError> {
        match self {
            Self::OpenSearch(backend) => backend.remove_documents(scope).await,
            Self::Meilisearch(backend) => backend.remove_documents(scope).await,
        }
    }

    /// The highest version a document of the index was written with, if it holds one
    /// and the search server orders writes by their versions.
    ///
    /// # Errors
    ///
    /// Returns why the search server did not say.
    pub(crate) async fn highest_version(&self) -> Result<Option<i64>, ClientError> {
        match self {
            Self::OpenSearch(backend) => backend.highest_version().await,
            Self::Meilisearch(backend) => backend.highest_version(),
        }
    }

    /// Finds up to `size` documents of `scope` by `match_by`, past the `from` that match
    /// best, the best match first, within `timeout`.
    ///
    /// # Errors
    ///
    /// Returns why nothing was found out: an index that is not there is a refusal, and
    /// an answer that holds a part of what matches is none.
    pub(crate) async fn search(
        &self,
        scope: &Scope<'_>,
        match_by: MatchBy<'_>,
        from: usize,
        size: usize,
        timeout: Duration,
    ) -> Result<Vec<Hit>, ClientError> {
        match self {
            Self::OpenSearch(backend) => backend.search(scope, match_by, from, size, timeout).await,
            Self::Meilisearch(backend) => {
                backend.search(scope, match_by, from, size, timeout).await
            }
        }
    }
}

/// A piece of text as the search server marked it, in stretches: those between
/// [`MATCH_START`] and [`MATCH_END`] matched. Marks that do not pair change nothing
/// but which stretch a character falls in; no mark is ever text.
pub(super) fn snippet_parts(marked: &str) -> Vec<SnippetPart> {
    let mut parts: Vec<SnippetPart> = Vec::new();
    let mut matched = false;
    for c in marked.chars() {
        match c {
            MATCH_START => matched = true,
            MATCH_END => matched = false,
            c => match parts.last_mut() {
                Some(part) if part.matched == matched => part.text.push(c),
                _ => parts.push(SnippetPart {
                    text: c.to_string(),
                    matched,
                }),
            },
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> SnippetPart {
        SnippetPart {
            text: text.to_owned(),
            matched: false,
        }
    }

    fn matched(text: &str) -> SnippetPart {
        SnippetPart {
            matched: true,
            ..plain(text)
        }
    }

    #[test]
    fn a_marked_piece_becomes_stretches_and_neighbouring_matches_one() {
        let marked =
            format!("지나면 {MATCH_START}환불{MATCH_END}{MATCH_START}규정{MATCH_END}을 따라");
        assert_eq!(
            snippet_parts(&marked),
            [plain("지나면 "), matched("환불규정"), plain("을 따라")]
        );
        assert_eq!(snippet_parts("no match"), [plain("no match")]);
        assert_eq!(snippet_parts(""), []);
        // Marks a body held itself, or that do not pair.
        assert_eq!(
            snippet_parts(&format!("a{MATCH_END}b{MATCH_START}c")),
            [plain("ab"), matched("c")]
        );
    }
}
