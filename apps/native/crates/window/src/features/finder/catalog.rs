//! What the finder reads of the workspace's search catalog: what it asks first, what an answer says of the workspace,
//! and what an older workspace's whole catalog (`keys::search_documents_legacy`) holds of what is asked.

use althar_contract::{FinderQuery, SearchDocument, SearchDocuments};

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
