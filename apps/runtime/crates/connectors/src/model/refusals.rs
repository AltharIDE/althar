//! What Althar says of a call a host or a tracker can't take, in words an agent or the person is told, and of a listing
//! refused for a permission.

use super::changes::ChangeState;
use super::hosting::ChangeWords;
use super::issues::IssueField;
use super::kinds::Product;
use crate::errors::{CallRefused, ConnectorFailed, Reason};

fn rejected(product: Product, message: impl Into<String>) -> ConnectorFailed {
    ConnectorFailed::new(product, Reason::Rejected, message)
}

/// A call the host can't take as it was asked, refused by Althar: the host said nothing.
pub fn cant_take(product: Product, message: impl Into<String>) -> CallRefused {
    CallRefused {
        product,
        message: message.into(),
    }
}

/// A host's refusal of a picture, where it has no `capabilities.pictures`.
pub fn no_pictures(product: Product) -> ConnectorFailed {
    rejected(product, "This host takes no pictures in its conversations")
}

/// A host's refusal to open a declined change again, where it has no `capabilities.reopen`.
pub fn no_reopen(
    product: Product,
    words: ChangeWords,
    number: impl std::fmt::Display,
) -> ConnectorFailed {
    let ChangeWords {
        short,
        prefix,
        noun,
    } = words;
    rejected(
        product,
        format!(
            "{short} {prefix}{number} was declined, and Bitbucket can’t open a declined {noun} again. Make a new one from its branch."
        ),
    )
}

/// A change that can't be opened again because it was merged.
pub fn merged_for_good(
    product: Product,
    words: ChangeWords,
    number: impl std::fmt::Display,
) -> ConnectorFailed {
    let ChangeWords { short, prefix, .. } = words;
    rejected(
        product,
        format!("{short} {prefix}{number} is merged, so it can’t be opened again."),
    )
}

/// A host's refusal to run a check again, where it has no `capabilities.rerun`: whose build it is, and where to run it.
pub fn not_our_build(product: Product, name: &str, url: Option<&str>) -> ConnectorFailed {
    let page = url.map(|url| format!(" Its page: {url}"));
    let page = page.unwrap_or_default();
    rejected(
        product,
        format!(
            "{name} is built by another service (Jenkins, Bamboo or the like), not by Bitbucket Data Center, so only it can run it again.{page}"
        ),
    )
}

/// A host's refusal of a review, where it has no `capabilities.reviews`.
pub fn no_reviews(product: Product, words: ChangeWords) -> ConnectorFailed {
    rejected(
        product,
        format!("Althar can’t review a {} on this host yet.", words.noun),
    )
}

/// A host's refusal to delete the branch of a change still open: deleting it would close the change, or orphan it.
pub fn still_open(
    product: Product,
    words: ChangeWords,
    number: impl std::fmt::Display,
) -> ConnectorFailed {
    let ChangeWords { short, prefix, .. } = words;
    rejected(
        product,
        format!("{short} {prefix}{number} is still open, so its branch stays."),
    )
}

/// A host's refusal to bring up to date the branch of a change that is no longer open: it would be merged into for nothing.
pub fn not_open(
    product: Product,
    words: ChangeWords,
    number: impl std::fmt::Display,
    state: ChangeState,
) -> ConnectorFailed {
    let ChangeWords { short, prefix, .. } = words;
    rejected(
        product,
        format!("{short} {prefix}{number} is {state}, so its branch isn’t brought up to date."),
    )
}

/// A host's refusal to list changes, or to narrow them as asked: `why`, or in its words for a change.
pub fn no_listing(product: Product, words: ChangeWords, why: Option<&str>) -> ConnectorFailed {
    let said = || format!("Althar can’t list {}s on this host yet.", words.noun);
    rejected(product, why.map_or_else(said, str::to_owned))
}

/// A listing refused for a permission: `forbidden`, with the scope (or a fine-grained token's permission) it needs and the
/// host's own words. Any other failure is left as it is.
pub fn lacking(scope: &str) -> impl Fn(ConnectorFailed) -> ConnectorFailed {
    let scope = scope.to_owned();
    move |failed| match failed.reason {
        Reason::Forbidden => ConnectorFailed {
            status: failed.status,
            scope: Some(scope.clone()),
            ..ConnectorFailed::new(failed.product, failed.reason, failed.message)
        },
        _ => failed,
    }
}

/// A tracker's refusal of a search it can't make as asked: said in words an agent can pass on.
pub fn cant_find(product: Product, why: impl Into<String>) -> ConnectorFailed {
    rejected(product, why)
}

/// A tracker's refusal of a change it can't make: said for the field, in words an agent can pass on.
pub fn cant_change(product: Product, field: IssueField, why: &str) -> ConnectorFailed {
    rejected(
        product,
        format!("Althar can’t change an issue’s {field} here: {why}"),
    )
}
