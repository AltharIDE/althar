//! The links Althar unfurled in what the person said, where they pasted them (`shared/thread/pasted`). Addresses are found
//! as the runtime finds them (`linksIn`, in `@althar/connectors`), and each is known by the address the runtime unfurled,
//! or, on a link unfurled before it kept that, by the card's own.

use std::sync::LazyLock;

use althar_contract::{Product, Unfurl};
use regex::Regex;

/// An http(s) address, and the punctuation after one that isn't part of it.
static ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://[^\s<>()"'`]+"#).expect("an address reads"));
const AFTER: [char; 8] = ['.', ',', ';', ':', '!', '?', ')', ']'];

/// A piece of what the person said: their words, or a link that unfurled, where its address was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pasted<'a> {
    Words(&'a str),
    Link(&'a Unfurl),
}

/// What the person said in pieces.
pub fn pasted_in<'a>(text: &'a str, links: &'a [Unfurl]) -> Vec<Pasted<'a>> {
    let mut pieces = Vec::new();
    let mut from = 0;
    for found in ADDRESS.find_iter(text) {
        let address = found.as_str().trim_end_matches(AFTER);
        // The last of two with one address, as a map of them holds.
        let Some(link) = links
            .iter()
            .rev()
            .find(|link| addresses(link).any(|one| one == address))
        else {
            continue;
        };
        pieces.push(Pasted::Words(&text[from..found.start()]));
        pieces.push(Pasted::Link(link));
        from = found.start() + address.len();
    }
    pieces.push(Pasted::Words(&text[from..]));
    pieces.retain(|piece| *piece != Pasted::Words(""));
    pieces
}

fn addresses(link: &Unfurl) -> impl Iterator<Item = &str> {
    let (url, pasted) = match link {
        Unfurl::Issue(issue) => (&issue.url, &issue.pasted),
        Unfurl::Change(change) => (&change.url, &change.pasted),
    };
    [Some(url.as_str()), pasted.as_deref()]
        .into_iter()
        .flatten()
}

/// A link's key as running text says it: KES-231, or #1206 for a pull request, whose key is "PR #1206" in its host's words.
pub fn key_of(link: &Unfurl) -> &str {
    match link {
        Unfurl::Issue(issue) => &issue.key,
        Unfurl::Change(change) => change.key.rsplit(' ').next().unwrap_or(&change.key),
    }
}

/// Where a link's issue or pull request is.
pub fn product_of(link: &Unfurl) -> Product {
    match link {
        Unfurl::Issue(issue) => issue.product,
        Unfurl::Change(change) => change.product,
    }
}
