//! Answers kept by their ETags.

use std::collections::VecDeque;
use std::sync::Arc;

use althar_kit::js::length;

/// How many answers are kept by their ETags. Some URLs are asked for only a while, such as a commit's checks until the next
/// push, or comments since a time until there are newer ones: the answers asked for least lately go first, so those stop
/// being kept once they aren't asked for, and what is polled now stays.
pub const ETAGS_KEPT: usize = 500;

/// How much of their text is kept in all, in JavaScript's units.
pub const ETAG_TEXT_KEPT: usize = 16_000_000;

/// An answer, with its ETag.
#[derive(Clone)]
pub(super) struct Kept {
    pub(super) etag: String,
    pub(super) body: Arc<str>,
}

/// Answers by URL, the one asked for least lately first.
#[derive(Default)]
pub(super) struct Etags {
    kept: VecDeque<(String, Kept, usize)>,
    text: usize,
}

impl Etags {
    pub(super) fn get(&self, url: &str) -> Option<Kept> {
        let mut kept = self.kept.iter();
        kept.find_map(|(at, kept, _)| (at == url).then(|| kept.clone()))
    }

    pub(super) fn forget(&mut self, url: &str) {
        let at = self.kept.iter().position(|(at, ..)| at == url);
        if let Some((.., units)) = at.and_then(|at| self.kept.remove(at)) {
            self.text -= units;
        }
    }

    pub(super) fn keep(&mut self, url: &str, answer: Kept) {
        self.forget(url);
        let units = length(&answer.body);
        // An answer bigger than all that is kept is asked for whole each time.
        if units > ETAG_TEXT_KEPT {
            return;
        }
        self.kept.push_back((url.to_owned(), answer, units));
        self.text += units;
        while self.kept.len() > ETAGS_KEPT || self.text > ETAG_TEXT_KEPT {
            let Some((.., units)) = self.kept.pop_front() else {
                break;
            };
            self.text -= units;
        }
    }
}
