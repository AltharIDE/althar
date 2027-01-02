//! A listing read page after page.

use std::future::Future;

use crate::errors::ConnectorFailed;

/// How many pages of a listing are followed, at most: ten of a hundred, a thousand places to file an issue, is more than
/// anyone picks from, and keeps an account that sees a whole company's from asking without end.
pub const PAGES_FOLLOWED: usize = 10;

/// One page of a listing: what it holds, and where the next starts, if there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<A, At> {
    /// What it holds.
    pub items: Vec<A>,
    /// Where the next starts.
    pub next: Option<At>,
}

/// A listing, page after page from `first`, for at most `limit` pages. The bound keeps one pathological list, such as a pull
/// request with thousands of comments, from stalling a read; a listing with more is said to be left partly unread, rather
/// than look whole.
pub async fn paged_to<A, At, Asking>(
    limit: usize,
    first: At,
    page: impl Fn(At) -> Asking,
) -> Result<Vec<A>, ConnectorFailed>
where
    Asking: Future<Output = Result<Page<A, At>, ConnectorFailed>>,
{
    let mut all = Vec::new();
    let mut at = Some(first);
    for _ in 0..limit {
        let Some(from) = at.take() else { break };
        let read = page(from).await?;
        all.extend(read.items);
        at = read.next;
    }
    if at.is_some() {
        tracing::warn!("A listing reached its {limit}-page bound: more may have been left unread");
    }
    Ok(all)
}

/// A listing, for as many pages as one is followed.
pub async fn paged<A, At, Asking>(
    first: At,
    page: impl Fn(At) -> Asking,
) -> Result<Vec<A>, ConnectorFailed>
where
    Asking: Future<Output = Result<Page<A, At>, ConnectorFailed>>,
{
    paged_to(PAGES_FOLLOWED, first, page).await
}
