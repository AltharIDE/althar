//! Althar's news, for its tab and its page (the renderer's `features/news`): the release this Althar is, and whether it's
//! news to the person ([`News`]), what the page reads of the notes and the roadmap ([`notes`]), and the page ([`view`]).
//!
//! An update is news until they look at it or close its tab, and only where the release has notes of its own. Their
//! first launch with this has none: what runs is what they've seen. Closed, the tab stays closed until the next update
//! brings news.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::Saved;

pub mod notes;
#[cfg(feature = "views")]
pub mod view;

use notes::{Release, compare_versions, release_for};

/// What the window keeps it under, as the renderer did.
const STORED: &str = "althar.news";

/// What Althar's tab keeps, there at the next launch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsState {
    /// The version whose news was looked at last; none before Althar's first launch with this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    /// The version the person had before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The tab was closed: it stays so until there's news again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

/// What was kept, as far as it reads: nothing where it doesn't.
pub fn news_from(stored: Option<&str>) -> NewsState {
    let value: Value = stored
        .and_then(|stored| serde_json::from_str(stored).ok())
        .unwrap_or_default();
    let text = |key: &str| {
        let text = value.get(key)?.as_str()?;
        (!text.is_empty()).then(|| text.to_owned())
    };
    NewsState {
        seen: text("seen"),
        from: text("from"),
        closed: value.get("closed") == Some(&Value::Bool(true)),
    }
}

/// Althar's news on this computer: this app's, on whichever workspace the window is.
pub struct News {
    saved: Saved,
    /// The version running; none until the app says it.
    version: Option<String>,
}

impl News {
    pub fn new(saved: Saved, version: Option<String>) -> News {
        let news = News { saved, version };
        // The first launch with this, on whatever version: nothing is news yet.
        let kept = news.kept();
        if kept.seen.is_none() && news.version.is_some() {
            news.keep(&NewsState {
                seen: news.version.clone(),
                ..kept
            });
        }
        news
    }

    pub fn kept(&self) -> NewsState {
        news_from(self.saved.get(STORED).as_deref())
    }

    fn keep(&self, state: &NewsState) {
        self.saved.set_json(STORED, state);
    }

    pub fn release(&self) -> Option<&'static Release> {
        release_for(self.version.as_deref()).0
    }

    fn newer_than(&self, seen: Option<&String>) -> bool {
        let version = self.version.as_ref().zip(seen);
        version.is_some_and(|(now, seen)| compare_versions(now, seen) == Ordering::Greater)
    }

    /// An update with notes the person hasn't looked at: the tab's dot.
    pub fn unseen(&self) -> bool {
        release_for(self.version.as_deref()).1 && self.newer_than(self.kept().seen.as_ref())
    }

    /// The version they updated from, where they updated.
    pub fn from(&self) -> Option<String> {
        let kept = self.kept();
        if self.unseen() {
            return kept.seen;
        }
        kept.from.filter(|from| self.newer_than(Some(from)))
    }

    /// Althar's tab is in the window's bar.
    pub fn tab(&self) -> bool {
        !self.kept().closed || self.unseen()
    }

    /// Looked at or closed: an update's news becomes what was seen, the version before it where they came from.
    fn settle(&self, closed: bool) {
        let now = self.kept();
        let next = match self.newer_than(now.seen.as_ref()) {
            true => NewsState {
                seen: self.version.clone(),
                from: now.seen,
                closed,
            },
            false => NewsState { closed, ..now },
        };
        self.keep(&next);
    }

    /// They looked: it isn't news any more, and the tab is open.
    pub fn look(&self) {
        let now = self.kept();
        if now.closed || self.newer_than(now.seen.as_ref()) {
            self.settle(false);
        }
    }

    /// They closed the tab: it isn't news any more either.
    pub fn close(&self) {
        self.settle(true);
    }
}
