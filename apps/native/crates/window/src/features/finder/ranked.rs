//! What the finder asks its ranking for, and whether what shows answers it. Ranking runs off the window's thread
//! ([`super::worker`]): the last rows stay while the next words are ranked, a stale reply is discarded, and what is
//! pending is said so, so Enter never opens an old hit.

use std::sync::Arc;

use super::model::{Ask, Context, Entry};

/// The entries ranked, and a version that moves only as they say something new: the catalog is read again whenever
/// anything changes, and most of its entries are made afresh the same.
#[derive(Clone, Debug, Default)]
pub struct Given {
    pub entries: Arc<Vec<Entry>>,
    pub version: u64,
}

impl Given {
    /// Entries made again, alike or not.
    pub fn read_again(&mut self, entries: Vec<Entry>) {
        if *self.entries != entries {
            self.entries = Arc::new(entries);
            self.version += 1;
        }
    }
}

/// What the ask and the context make of a request's key: the words the shown results answer, so the selection starts over
/// when they change, not as entries refresh. The ask's own text stands for its JSON.
pub fn key_of(query: &str, ask: &Ask, context: &Context) -> String {
    format!(
        "{query}|{ask:?}|{}|{}",
        context.project.as_deref().unwrap_or("null"),
        context.task.as_deref().unwrap_or("null"),
    )
}

/// The query last sent to the worker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requested {
    pub id: u64,
    pub key: String,
    pub query: String,
    pub version: u64,
}

impl Requested {
    /// The next request, after this one.
    pub fn next(&self, key: &str, query: &str, version: u64) -> Requested {
        Requested {
            id: self.id + 1,
            key: key.to_owned(),
            query: query.to_owned(),
            version,
        }
    }

    /// Whether a reply is to the latest request: the stale ones are discarded.
    pub fn answers(&self, id: u64) -> bool {
        self.id == id
    }
}

/// What the worker answered: for which request's words and entries, and what it found.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer<R> {
    pub key: String,
    pub query: String,
    pub version: u64,
    pub results: Vec<R>,
}

impl<R> Answer<R> {
    /// The answer to the request it was made for.
    pub fn to(requested: &Requested, results: Vec<R>) -> Answer<R> {
        Answer {
            key: requested.key.clone(),
            query: requested.query.clone(),
            version: requested.version,
            results,
        }
    }
}

/// Whether what shows isn't yet an answer to what is asked, of the entries as they are: Enter cannot open an old hit.
pub fn pending<R>(answer: Option<&Answer<R>>, key: &str, version: u64) -> bool {
    answer.is_none_or(|answer| answer.key != key || answer.version != version)
}

/// The words the shown results answer: the selection starts over when they change, not as entries refresh.
pub fn shown<R>(answer: Option<&Answer<R>>) -> &str {
    answer.map_or("", |answer| answer.key.as_str())
}

/// The words the shown results were for.
pub fn query_of<R>(answer: Option<&Answer<R>>) -> &str {
    answer.map_or("", |answer| answer.query.as_str())
}
