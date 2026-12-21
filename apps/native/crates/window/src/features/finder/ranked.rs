//! What the ranking worker is to hold of the entries, and what it is sent (the renderer's `features/finder/useRanked.ts`).
//! Ranking runs off the UI thread. Keep the last rows during the next query, discard stale replies, and expose pending so
//! Enter cannot open an old hit. The worker is sent only the entries that changed, and only when some did: the catalog is
//! read again on every change, its entries made afresh, and most of them the same ([`super::held`]).
//!
//! What is ranked from what, and what changed, are here. The hook `useRanked` is the model's, and so is the worker. For its
//! author, the hook keeps:
//!
//! - the [`Given`] (`held`), moved on whenever the entries given are another list (`given`);
//! - `latest`, the last of that, for a worker started again, and `has`, the version the worker holds, so each change is
//!   sent once ([`changes_to_send`]);
//! - `requested` ([`Requested`]) and `answer` ([`Answer`]), the latest reply the worker made to what was asked, and
//!   `failed` and `attempt`, for the worker's failing to start or its `onerror`, and `again()` starting another.
//!
//! Its worker is started per attempt: where it can't be, the hook is `failed`; a started one is sent everything held
//! ([`for_new_worker`]) and `has` is set to the version held; a reply is taken only as the latest request's
//! ([`Requested::answers`]), which clears `failed`. Each change of the held entries is sent as `entries` changes; each
//! change of the version, the query, the context, the ask or the attempt makes a new request (`id + 1`) and sends it as a
//! `query` message with the context and the ask.

use super::held::{EntryChanges, Held, all_of, changes_to, nothing_held, with_changes};
use super::model::{Ask, Context, Entry};

/// What the worker is to hold of the entries, from the entries given: what changed last, and a version that moves only
/// then.
#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    pub entries: Vec<Entry>,
    pub held: Held,
    pub changes: Option<EntryChanges>,
    pub version: u64,
}

impl Given {
    /// Before any entries are: nothing held, at version 0.
    pub fn nothing() -> Given {
        Given {
            entries: Vec::new(),
            held: nothing_held(),
            changes: None,
            version: 0,
        }
    }

    /// What the hook starts with, from the entries it is first given.
    pub fn first(entries: &[Entry]) -> Given {
        given(&Given::nothing(), entries)
    }
}

/// Entries made again, alike or not: what the worker is to hold moves on only where they say something new.
pub fn given(from: &Given, entries: &[Entry]) -> Given {
    match changes_to(&from.held, entries) {
        None => Given {
            entries: entries.to_vec(),
            ..from.clone()
        },
        Some(changes) => Given {
            entries: entries.to_vec(),
            held: with_changes(&from.held, &changes),
            changes: Some(changes),
            version: from.version + 1,
        },
    }
}

/// What the worker is sent as the held entries move on, when it holds `has`: the last changes, once; none where there are
/// none or the worker has them.
pub fn changes_to_send(held: &Given, has: u64) -> Option<&EntryChanges> {
    match &held.changes {
        Some(changes) if held.version > has => Some(changes),
        _ => None,
    }
}

/// What a worker started holds nothing yet, so it is sent all there is, if there is any.
pub fn for_new_worker(latest: &Held) -> Option<EntryChanges> {
    (!latest.order.is_empty()).then(|| all_of(latest))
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
