//! Asking the remote of each of a task's branches with no pull request where that branch is, as the person looks at the task
//! (`askRemotes`, packages/runtime/src/workflow/changes/changeHost.ts), in the background: the task's screens read it again once
//! it says.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use althar_git::remotes::{BranchOn, Which};
use althar_git::sign_in::Target;
use althar_rt_place::connections::HostOf;
use althar_rt_store::cards::touch_task;
use futures_util::future::join_all;

use super::Changes;
use super::branches::{Branch, branches_of};
use super::turns::Listening;
use crate::failed::Failed;

/// The tasks whose remotes are being asked now.
#[derive(Default)]
pub(super) struct Asking(Mutex<HashSet<String>>);

impl Asking {
    fn begins(&self, task_id: &str) -> bool {
        let mut asking = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asking.insert(task_id.to_owned())
    }

    fn ends(&self, task_id: &str) {
        let mut asking = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asking.remove(task_id);
    }
}

/// Takes a task off those being asked, however its asking ends.
struct Asked<'a>(&'a Asking, &'a str);

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        self.0.ends(self.1);
    }
}

impl Changes {
    /// Asks the remotes of a task's branches with no pull request where they are, apart; once at a time for a task, whoever
    /// looks.
    pub fn ask_remotes(&self, task_id: &str) {
        if !self.0.asking.begins(task_id) {
            return;
        }
        let (inner, task_id) = (self.0.clone(), task_id.to_owned());
        let listening = &self.0.listening;
        let asking = async move {
            let _asked = Asked(&inner.asking, &task_id);
            if let Err(error) = inner.listening.ask_remotes_of(&task_id).await {
                tracing::warn!(%error, "Could not ask where a task's branches are on their remotes");
            }
        };
        (listening.background).fork("Changes.askRemotes", &listening.scope, asking);
    }
}

impl Listening {
    async fn ask_remotes_of(&self, task_id: &str) -> Result<(), Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| branches_of(connection, &device, &task));
        let branches = read.await?;
        let said = join_all(branches.iter().map(|one| self.ask_remote(one))).await;
        if said.into_iter().any(|said| said) {
            let task = task_id.to_owned();
            let touching = move |writing: &althar_record::Writing<'_>| touch_task(writing, &task);
            self.ledger.write(None, touching).await?;
        }
        Ok(())
    }

    /// Asks a branch's remote where the branch is: through its host where Althar is connected, else with the person's own git.
    /// The branch's ref for that remote here then says what it said, fetched where the remote has commits this computer
    /// doesn't, gone where it has no such branch, so what isn't pushed is counted from that and not from a ref that never saw a
    /// push made elsewhere. What it says holds while the worktree stays where it was asked at. Whether any answered: where none
    /// did, nothing changes.
    async fn ask_remote(&self, one: &Branch) -> bool {
        let (git, root, branch) = (&self.git, one.root.as_path(), one.branch.as_str());
        let Some(remote) = git.branch_remote_in(root, &one.base, one.target).await else {
            return false;
        };
        let head = git.commits_of(&one.worktree, &["HEAD"]).await;
        let Some(head) = head.into_iter().flatten().next() else {
            return false;
        };
        let tracked = format!("refs/remotes/{remote}/{branch}");
        let own = Target {
            url: remote.clone(),
            header: None,
        };
        let signed = self.signed_in_to(one, &remote).await;
        for source in signed.into_iter().chain([own]) {
            match git.branch_on(root, &source, branch).await {
                BranchOn::Unasked => continue,
                BranchOn::NotThere => {
                    git.outcome(root, ["update-ref", "-d", &tracked]).await;
                }
                BranchOn::At(tip) => {
                    let known = git.commits_of(root, &[&tip]).await;
                    if known.into_iter().flatten().next().is_some() {
                        git.outcome(root, ["update-ref", &tracked, &tip]).await;
                    } else if (git.fetch_into(root, &source, branch, &tracked).await).is_none() {
                        continue;
                    }
                }
            }
            let keeping = &self.queries.reading.keeping;
            keeping.remote_said(&one.worktree, branch, &head);
            return true;
        }
        false
    }

    /// The remote as Althar's own connection signs in to it, where it has one.
    async fn signed_in_to(&self, one: &Branch, remote: &str) -> Option<Target> {
        let named = self.git.named_remotes(&one.root, Which::Fetch).await.ok()?;
        let url = named.into_iter().find(|named| named.name == remote)?.url;
        let found = self.connections.host_of(&[url], HostOf::default()).await;
        let found = found.ok().flatten()?;
        let repository = found.host.repository(&found.path).await.ok()?;
        let target = found.host.push_target(&repository).await.ok()?;
        Some(Target {
            url: target.url,
            header: target.header.map(|header| header.told().to_owned()),
        })
    }
}
