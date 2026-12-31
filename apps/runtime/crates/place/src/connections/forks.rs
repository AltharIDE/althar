//! What the hosts say of a project's forks (`canPushTo` and `askParent`, packages/runtime/src/api/projects.ts; ADR-085):
//! whether the person can push to the repository one was forked from, and whether `origin` is a fork at all, and of which.
//! Each asked as a project's repositories are read, and kept a while, so opening the project again doesn't ask again. A host
//! that doesn't answer soon holds nothing up.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use althar_connectors::model::{ForkedFrom, Repository};
use althar_git::forks::{Named, Parent};
use althar_git::remotes::Which;

use super::{Connections, HostOf, held};

/// How long what a host said about who can push to a repository is kept.
const PUSHABLE_KEPT: i64 = 5 * 60_000;

/// How long a repository's page waits for a host: it reads on without.
const WAIT: Duration = Duration::from_secs(5);

/// How long a host that didn't say whether a repository is a fork (it failed, took too long, or doesn't say) isn't asked
/// again.
const PARENT_RETRY: i64 = 5 * 60_000;

/// How long a host's answer about a fork's parent stands: it hardly ever changes.
const PARENT_KEPT: i64 = 60 * 60_000;

/// What hosts last said, by the repository's address, and when.
#[derive(Default)]
pub(super) struct Said {
    pushable: Mutex<HashMap<String, (i64, bool)>>,
    /// When each `origin` last had no answer.
    unanswered: Mutex<HashMap<String, i64>>,
}

fn parent_of(from: ForkedFrom) -> Parent {
    let source = from.source;
    Parent {
        named: Named {
            path: from.path,
            addresses: from.addresses.unwrap_or_default(),
        },
        source: source.map(|source| Named {
            path: source.path,
            addresses: source.addresses.unwrap_or_default(),
        }),
    }
}

impl Connections {
    /// A repository as its host has it, through the connection that reaches it, with whether that host's HTTPS addresses put
    /// `scm/` before its path: none where none reaches it, and nothing read where it doesn't answer soon.
    async fn told_soon(&self, url: &str) -> Option<Option<(Repository, bool)>> {
        let remotes = [url.to_owned()];
        let found = self.host_of(&remotes, HostOf::default()).await.ok()??;
        let read = found.host.repository(&found.path);
        let read = tokio::select! {
            read = read => read.ok(),
            () = self.clock().sleep(WAIT) => None,
        };
        Some(read.map(|read| (read, found.host.hosting().scm)))
    }

    /// Whether the person can push to a repository, as its host says: asked now where `fresh`. None where no connection
    /// reaches it, or the host couldn't say.
    pub async fn can_push_to(&self, url: &str, fresh: bool) -> Option<bool> {
        let now = self.now();
        let kept = held(&self.0.forks.pushable).get(url).copied();
        if let Some((_, can)) = kept.filter(|(at, _)| !fresh && now - at < PUSHABLE_KEPT) {
            return Some(can);
        }
        let can = self.told_soon(url).await??.0.can_push;
        held(&self.0.forks.pushable).insert(url.to_owned(), (now, can));
        Some(can)
    }

    /// Asks the host of a clone's `origin` whether it is a fork, and keeps the answer: whether it is a new one. A host that
    /// can't be reached, or doesn't say, leaves what was known.
    pub async fn ask_parent(&self, clone: &Path) -> bool {
        let git = &self.0.parts.git;
        let remotes = git.named_remotes(clone, Which::Fetch).await;
        let remotes = remotes.unwrap_or_default();
        let Some(origin) = remotes.iter().find(|remote| remote.name == "origin") else {
            return false;
        };
        let (url, now) = (origin.url.as_str(), self.now());
        let told_at = || git.forks().told_of(url).map(|told| told.at);
        if told_at().is_some_and(|at| now - at < PARENT_KEPT) {
            return false;
        }
        let missed = held(&self.0.forks.unanswered).get(url).copied();
        if missed.is_some_and(|missed| now - missed < PARENT_RETRY) {
            return false;
        }
        let Some(read) = self.told_soon(url).await else {
            return false;
        };
        let changed = match read {
            None => false,
            Some((read, scm)) => {
                let parent = read.parent.map(|parent| parent.map(parent_of));
                git.forks().tell_of(url, &read.path, parent, now, scm)
            }
        };
        let mut unanswered = held(&self.0.forks.unanswered);
        if told_at() == Some(now) {
            unanswered.remove(url);
        } else {
            unanswered.insert(url.to_owned(), now);
        }
        changed
    }
}
