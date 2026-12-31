//! The branches pull requests go into, fetched to look for conflicts with them (packages/runtime/src/workflow/conflicts/
//! bases.ts): a branch at most every few turns, which the worktrees of a repository share, and a remote that couldn't be
//! reached not tried again for each of them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use althar_connectors::model::{CodeHost, Repository};
use althar_git::GitFailed;
use althar_git::remotes::Which;

use super::conflicts::{BASE_TURNS, How};
use super::pushed::git_target;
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
    tip: String,
}

#[derive(Default)]
struct Kept {
    /// By the repository's binding and the ref.
    fetched: HashMap<(String, String), Fetched>,
    /// The remotes that couldn't be reached, by their URL, and when that was known.
    unreached: HashMap<String, (i64, GitFailed)>,
    /// The repository of each pull request listened to, by its link, as its host last had it.
    repositories: HashMap<String, Repository>,
}

#[derive(Default)]
pub(super) struct Bases(Mutex<Kept>);

impl Bases {
    fn with<T>(&self, of: impl FnOnce(&mut Kept) -> T) -> T {
        of(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// One moved, as Althar saw: each is fetched again.
    pub fn moved(&self) {
        self.with(|kept| {
            kept.fetched.clear();
            kept.unreached.clear();
        });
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
    async fn target_ref(&self, path: &Path, repository: &Repository, target: &str) -> String {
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
        let began = how.began.unwrap_or(at);
        let lately = at - (self.every * BASE_TURNS) as i64 + 1;
        let into = self.target_ref(clone.path, repository, branch).await;
        let key = (clone.binding.to_owned(), into);
        let since = if how.fresh { began } else { lately };
        let known = |kept: &mut Kept| {
            let known = kept.fetched.get(&key).filter(|known| known.at >= since);
            known.map(|known| known.tip.clone())
        };
        if let Some(tip) = self.looks.bases.with(known) {
            return Ok(tip);
        }
        let target = git_target(host.push_target(repository).await?);
        // One that couldn't be reached isn't tried again for each pull request of the same turn or sweep.
        let since = if how.fresh { began } else { began.min(lately) };
        let couldnt = |kept: &mut Kept| {
            let known = kept.unreached.get(&target.url);
            known
                .filter(|(at, _)| *at >= since)
                .map(|(_, failed)| failed.clone())
        };
        if let Some(failed) = self.looks.bases.with(couldnt) {
            return Err(failed.into());
        }
        let fetched = self.git.fetched_into(clone.path, &target, branch, &key.1);
        let fetched = fetched.await;
        let known_at = self.now();
        self.looks.bases.with(|kept| match &fetched {
            Ok(tip) => {
                kept.unreached.remove(&target.url);
                let tip = tip.clone();
                kept.fetched.insert(key, Fetched { at, tip });
            }
            Err(failed) if failed.stderr.contains(NO_BRANCH) => {}
            Err(failed) => {
                let url = target.url.clone();
                kept.unreached.insert(url, (known_at, failed.clone()));
            }
        });
        Ok(fetched?)
    }
}
