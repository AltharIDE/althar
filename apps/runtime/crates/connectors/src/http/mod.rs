//! HTTP to a service's API, the way every adapter needs it: signed in by a header asked for on each call (so a refreshed
//! token is used), bounded in time and size, every answer checked against a shape, and every failure classified
//! (`ConnectorFailed`). A GET can be cached by its ETag, so asking "anything new?" of an unchanged resource is cheap, and
//! free of GitHub's rate limit.

mod allowance;
mod call;
mod etags;
mod failures;
mod fetch;
mod graphql;
mod paging;
mod together;

pub use allowance::*;
pub use call::*;
pub use etags::{ETAG_TEXT_KEPT, ETAGS_KEPT};
pub use failures::*;
pub use fetch::*;
pub use graphql::*;
pub use paging::*;
pub use together::*;

/// Trims a URL's trailing separators.
pub fn without_trailing_slashes(value: &str) -> &str {
    value.trim_end_matches('/')
}
