//! The branches pull requests go into, fetched to look for conflicts with them (packages/runtime/src/workflow/conflicts/
//! bases.ts): a branch at most every few turns, which the worktrees of a repository share, and a remote that couldn't be
//! reached not tried again for each of them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use althar_connectors::model::{CodeHost, Repository};
use althar_git::GitFailed;
use althar_git::remotes::Which;
use althar_rt_place::connections::git_target;

use super::conflicts::{BASE_TURNS, How};
use super::records::Link;
use super::turns::Listening;
use crate::failed::Failed;

/// Where the branch a fork's pull request goes into is fetched, where none of its clone's remotes has its parent.
const PARENT_FETCHED: &str = "refs/althar/parent/";

/// What git says where a remote answers, but hasn't the branch.
const NO_BRANCH: &str = "couldn't find remote ref";

/// Where a branch was when last fetched, and when.
struct Fetched {
    at: i64,
    nth: u64,
    tip: String,
}

impl Fetched {
    /// Whether it stands for a look so made: fetched since it began, or lately then (`within`), where that will do. The look may
    /// have waited for its task since, which makes it none the older: it was fetched before the wait so as not to be in it.
    fn stands(&self, how: How, within: f64) -> bool {
        let lately = ((how.began.at - self.at) as f64) < within;
        self.nth > how.began.nth || (!how.fresh && lately)
    }
}

/// When a look began, and how many fetches had by then.
#[derive(Clone, Copy, Debug)]
pub(super) struct Began {
    at: i64,
    nth: u64,
}

#[derive(Default)]
struct Kept {
    /// By the repository's binding and the ref.
    fetched: HashMap<(String, String), Fetched>,
    /// The remotes that couldn't be reached, by their URL: not tried again for what a look, turn or sweep has still to look at.
    unreached: HashMap<String, (u64, GitFailed)>,
    /// How many fetches began: which came since a look did is told by it, not by a clock that may not have moved.
    fetches: u64,
    /// How many had begun when a branch last moved, as Althar saw: what one of those brings is from before it moved, so it isn't
    /// kept.
    before: u64,
    /// The repository of each pull request listened to, by its link, as its host last had it.
    repositories: HashMap<String, Repository>,
}

impl Kept {
    /// A fetch begins: which it is.
    fn begun(&mut self) -> u64 {
        self.fetches += 1;
        self.fetches
    }

    /// Where a fetch found a branch, kept unless it began before one moved. Of two at once, the later one's stands, whichever
    /// ended first.
    fn found(&mut self, key: (String, String), fetched: Fetched) {
        let later = |known: &Fetched| fetched.nth > known.nth;
        if fetched.nth > self.before && self.fetched.get(&key).is_none_or(later) {
            self.fetched.insert(key, fetched);
        }
    }

    /// A remote a fetch couldn't reach.
    fn missed(&mut self, url: String, nth: u64, failed: GitFailed) {
        if nth > self.before {
            self.unreached.insert(url, (nth, failed));
        }
    }

    /// One moved: each is fetched again, one whose fetch is under way too.
    fn moved(&mut self) {
        self.before = self.fetches;
        self.fetched.clear();
        self.unreached.clear();
    }
}

#[derive(Default)]
pub(super) struct Bases(Mutex<Kept>);

impl Bases {
    fn with<T>(&self, of: impl FnOnce(&mut Kept) -> T) -> T {
        of(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// One moved, as Althar saw: each is fetched again.
    pub fn moved(&self) {
        self.with(Kept::moved);
    }

    pub fn repository(&self, link_id: &str) -> Option<Repository> {
        self.with(|kept| kept.repositories.get(link_id).cloned())
    }

    pub fn is_of(&self, link_id: &str, repository: &Repository) {
        self.with(|kept| {
            let id = link_id.to_owned();
            kept.repositories.insert(id, repository.clone())
        });
    }

    /// Pull requests no longer listened to are forgotten.
    pub fn only(&self, listened: &[Link]) {
        let is_listened = |id: &String| listened.iter().any(|link| link.id == *id);
        self.with(|kept| kept.repositories.retain(|id, _| is_listened(id)));
    }
}

/// The clone a branch is fetched in, by its folder and its repository's binding.
#[derive(Clone, Copy)]
pub(super) struct Checkout<'a> {
    pub path: &'a Path,
    pub binding: &'a str,
}

impl Listening {
    /// Where the branch a pull request goes into is fetched to. Into the repository a fork came from, it is that remote's, by
    /// whatever name the clone has it; otherwise origin's, as `git fetch` names them. A parent among none of the clone's remotes
    /// has its branch fetched beside them, never into origin's, which is the fork's.
    async fn base_ref(&self, path: &Path, repository: &Repository, target: &str) -> String {
        let remotes = self.git.named_remotes(path, Which::Fetch).await;
        let fork = self.git.forks().fork_of(&remotes.unwrap_or_default());
        let named = |path: &[String]| path.join("/").to_lowercase();
        let parent = fork
            .map(|fork| fork.upstream)
            .filter(|parent| named(&parent.path) == named(&repository.path));
        match parent.map(|parent| parent.remote) {
            Some(None) => format!("{PARENT_FETCHED}{target}"),
            Some(Some(remote)) => format!("refs/remotes/{remote}/{target}"),
            None => format!("refs/remotes/origin/{target}"),
        }
    }

    /// A look that begins now, or a turn or sweep of them.
    pub(super) fn begins(&self) -> How {
        let (at, nth) = (self.now(), self.looks.bases.with(|kept| kept.fetches));
        How {
            force: false,
            fresh: false,
            sweep: false,
            began: Began { at, nth },
            answered: None,
            apart: false,
        }
    }

    /// Where a branch pull requests go into was as last fetched, by its clone's binding and its ref, where that stands for a look
    /// made so.
    fn lately(&self, key: &(String, String), how: How) -> Option<String> {
        self.looks.bases.with(|kept| {
            let known = kept.fetched.get(key);
            let known = known.filter(|known| known.stands(how, self.every * BASE_TURNS));
            known.map(|known| known.tip.clone())
        })
    }

    pub(super) async fn base_known(
        &self,
        clone: Checkout<'_>,
        repository: &Repository,
        branch: &str,
        how: How,
    ) -> Option<String> {
        let into = self.base_ref(clone.path, repository, branch).await;
        self.lately(&(clone.binding.to_owned(), into), how)
    }

    /// The ref the lead merges for it: `origin/main`.
    pub(super) async fn merged_as(
        &self,
        path: &Path,
        repository: &Repository,
        branch: &str,
    ) -> String {
        let into = self.base_ref(path, repository, branch).await;
        into.strip_prefix("refs/remotes/")
            .map_or(into.clone(), str::to_owned)
    }

    /// Where the branch a pull request goes into is, fetched where it was a while ago, or not since the look began where
    /// `fresh`.
    pub(super) async fn base_tip(
        &self,
        clone: Checkout<'_>,
        (host, repository): (&dyn CodeHost, &Repository),
        branch: &str,
        how: How,
    ) -> Result<String, Failed> {
        let at = self.now();
        let since = |nth: u64| nth > how.began.nth;
        let into = self.base_ref(clone.path, repository, branch).await;
        let key = (clone.binding.to_owned(), into);
        if let Some(tip) = self.lately(&key, how) {
            return Ok(tip);
        }
        let target = git_target(host.push_target(repository).await?);
        // One that couldn't be reached isn't tried again for each pull request of the same turn or sweep.
        let couldnt = self.looks.bases.with(|kept| {
            let known = kept.unreached.get(&target.url);
            let known = known.filter(|(nth, _)| since(*nth));
            known.map(|(_, failed)| failed.clone())
        });
        if let Some(failed) = couldnt {
            return Err(failed.into());
        }
        let nth = self.looks.bases.with(Kept::begun);
        let fetched = self.git.fetched_into(clone.path, &target, branch, &key.1);
        let fetched = fetched.await;
        self.looks.bases.with(|kept| match &fetched {
            Ok(tip) => {
                kept.unreached.remove(&target.url);
                let tip = tip.clone();
                kept.found(key, Fetched { at, nth, tip });
            }
            Err(failed) if failed.stderr.contains(NO_BRANCH) => {}
            Err(failed) => kept.missed(target.url.clone(), nth, failed.clone()),
        });
        Ok(fetched?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_fetched_lately_as_a_look_began_stands_for_it_however_long_it_waited() {
        let how = |at, fresh| How {
            force: false,
            fresh,
            sweep: false,
            began: Began { at, nth: 3 },
            answered: None,
            apart: false,
        };
        let fetched = |at, nth| Fetched {
            at,
            nth,
            tip: String::new(),
        };
        assert!(fetched(1_000, 3).stands(how(1_099, false), 100.0));
        assert!(!fetched(1_000, 3).stands(how(1_100, false), 100.0));
        // Asked for afresh, only what was fetched since it began.
        assert!(!fetched(1_000, 3).stands(how(1_000, true), 100.0));
        assert!(fetched(1_000, 4).stands(how(1_000, true), 100.0));
    }

    #[test]
    fn what_a_fetch_from_before_a_branch_moved_brings_is_not_kept() {
        let bases = Bases::default();
        let key = || ("bind".to_owned(), "refs/remotes/origin/main".to_owned());
        let found = |nth, tip: &str| {
            let tip = tip.to_owned();
            bases.with(|kept| kept.found(key(), Fetched { at: 0, nth, tip }));
        };
        let kept = || {
            let of = |kept: &mut Kept| kept.fetched.get(&key()).map(|known| known.tip.clone());
            bases.with(of)
        };
        let old = bases.with(Kept::begun);
        bases.moved();
        found(old, "old");
        assert_eq!(kept(), None);
        // Of two at once, the later one's stands, though the earlier ends last.
        let [first, second] = [bases.with(Kept::begun), bases.with(Kept::begun)];
        found(second, "second");
        found(first, "first");
        assert_eq!(kept().as_deref(), Some("second"));
    }
}
