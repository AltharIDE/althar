//! What the finder reads of the workspace's search catalog (`features/finder/catalog.ts`): the pure parts of its read.
//! The renderer's `catalogRead` is a TanStack query's options; here is what it decides, for the read the window makes:
//! what it asks first, what an answer says of the workspace, how an older workspace's pages are put together and
//! filtered, how long it stays fresh and when it is read again.

use althar_contract::{FinderQuery, SearchDocument, SearchDocuments};

/// The key the catalog's reads are kept under, the query's own after it.
pub const CATALOG_KEY: &str = "searchDocuments";

/// How long what was read is fresh, and kept, in milliseconds.
pub const FRESHNESS_MS: u64 = 30_000;

/// How often it is read again while the workspace is still indexing, in milliseconds.
pub const INDEXING_POLL_MS: u64 = 1000;

/// How much of what is typed a workspace is asked for, in UTF-16 units.
pub const TEXT_LIMIT: usize = 500;

/// What the catalog gives: its documents, and whether the workspace is still indexing them.
#[derive(Clone, Debug, PartialEq)]
pub struct Catalog {
    pub documents: Vec<SearchDocument>,
    pub indexing: bool,
}

/// How soon to read again, in milliseconds, given what was read last: while it is indexing, soon; else never.
pub fn refetch_interval(last: Option<&Catalog>) -> Option<u64> {
    last.is_some_and(|one| one.indexing)
        .then_some(INDEXING_POLL_MS)
}

/// What a workspace is first asked: the query, its text cut to what it takes.
pub fn first_query(input: &FinderQuery) -> FinderQuery {
    let units: Vec<u16> = input.text.encode_utf16().collect();
    FinderQuery {
        text: String::from_utf16_lossy(&units[..units.len().min(TEXT_LIMIT)]),
        ..input.clone()
    }
}

/// What a workspace that searches by itself answered, where it did: its documents, and whether it is indexing still. A
/// workspace that didn't (an older one) answers none, and is read by its pages.
pub fn answered(first: &SearchDocuments) -> Option<Catalog> {
    (first.indexed == Some(true)).then(|| Catalog {
        documents: first.documents.clone(),
        indexing: first.indexing == Some(true),
    })
}

/// An older workspace's whole catalog: the first answer's documents (or, with none, the first page asked for), then each
/// page after it, until none is next. `page` asks for one, after the cursor it is given, or the first with none.
pub fn older_catalog<E>(
    first: Option<SearchDocuments>,
    mut page: impl FnMut(Option<&str>) -> Result<SearchDocuments, E>,
) -> Result<Vec<SearchDocument>, E> {
    let start = match first {
        Some(first) => first,
        None => page(None)?,
    };
    let mut documents = start.documents;
    let mut after = start.next;
    while let Some(cursor) = after {
        let more = page(Some(&cursor))?;
        documents.extend(more.documents);
        after = more.next;
    }
    Ok(documents)
}

/// What an older workspace's catalog holds of what the query asks: its project's, and its kinds.
pub fn catalog_of_older(documents: Vec<SearchDocument>, input: &FinderQuery) -> Catalog {
    Catalog {
        documents: documents
            .into_iter()
            .filter(|document| {
                input
                    .project_id
                    .as_ref()
                    .is_none_or(|project| &document.project_id == project)
                    && input
                        .kinds
                        .as_ref()
                        .is_none_or(|kinds| kinds.contains(&document.kind))
            })
            .collect(),
        indexing: false,
    }
}
