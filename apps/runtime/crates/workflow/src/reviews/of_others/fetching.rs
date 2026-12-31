//! A pull request's head and its target fetched, and where its change starts (`fetchReviewRefs`, `mergedBase`, packages/
//! runtime/src/workflow/reviews/reviews.ts): as a push is signed in, into refs of Althar's own, so nothing is a branch here.

use std::path::Path;

use althar_connectors::code_hosts::host_reviews::review_commit_matches;
use althar_connectors::model::{ChangeState, ChangeToReview, CodeHost, Repository};
use althar_git::said::git_summary;
use althar_git::{Git, GitFailed, remotes::RefInto};
use althar_kit::errors::ReviewRefusedWhy as Why;
use althar_rt_store::ActError;

use super::{Refusal, of_host};
use althar_rt_place::connections::git_target;

/// What was fetched: its head, and where its change starts.
pub(super) struct Fetched {
    pub head: String,
    pub base_commit: String,
}

/// Why one couldn't be.
enum NotFetched {
    Git(GitFailed),
    Act(ActError),
}

impl From<GitFailed> for NotFetched {
    fn from(failed: GitFailed) -> Self {
        Self::Git(failed)
    }
}

impl From<ActError> for NotFetched {
    fn from(error: ActError) -> Self {
        Self::Act(error)
    }
}

/// The host it is on, its repository there, and the project's own one here.
pub(super) struct FetchedFrom<'a> {
    pub git: &'a Git,
    pub host: &'a dyn CodeHost,
    pub repository: &'a Repository,
    pub path: &'a [String],
    pub here: &'a Path,
}

impl FetchedFrom<'_> {
    /// Fetches it: refused where git can't, with what it said, or where its head moved since its host was asked. `name` is what
    /// the refusal calls it.
    pub async fn fetch(&self, pull: &ChangeToReview, name: &str) -> Result<Fetched, ActError> {
        let change = &pull.change;
        let refs = format!(
            "refs/althar/reviews/{}/{}",
            self.path.join("/"),
            change.number
        );
        let head = match self.brings(pull, &refs).await {
            Ok(head) => head,
            Err(NotFetched::Act(error)) => return Err(error),
            Err(NotFetched::Git(failed)) => {
                tracing::warn!(error = %failed, "Could not fetch a pull request to review");
                let said = git_summary(&failed, None);
                return Err(Refusal::of(Why::Unfetched).called(name).said(said).into());
            }
        };
        if change.head_sha.is_some() && !review_commit_matches(&head, change.head_sha.as_deref()) {
            return Err(Refusal::of(Why::HeadMoved).called(name).into());
        }
        // Where its head meets its base; or, for histories that never meet, its base.
        let base = format!("{refs}/base");
        let met = self.git.outcome(self.here, ["merge-base", &base, &head]);
        let met = met.await;
        let met = match met.is_ok() {
            true => met.stdout,
            false => self.commit_of(&base).await?,
        };
        // Merged, its head is in its target's history now: its change starts where the head meets the target's tip before the
        // merge, not at the head, or a review after the merge would read nothing, or that tip's own work as reverted.
        let base_commit = match change.state == ChangeState::Merged && met == head {
            true => {
                self.merged_base(&base, &head, pull.base_sha.as_deref())
                    .await?
            }
            false => met,
        };
        Ok(Fetched { head, base_commit })
    }

    async fn commit_of(&self, name: &str) -> Result<String, ActError> {
        let commit = self.git.commit_of(self.here, name).await;
        commit.map_err(|failed| ActError::Read(failed.into()))
    }

    /// Fetches its head and its target into `refs`: its head's commit.
    async fn brings(&self, pull: &ChangeToReview, refs: &str) -> Result<String, NotFetched> {
        let (host, change) = (self.host, &pull.change);
        let target = host.push_target(self.repository).await.map_err(of_host)?;
        let target = git_target(target);
        let (head, base) = (format!("{refs}/head"), format!("{refs}/base"));
        // The host's own ref for its head, which a fork's has too; where it keeps none, its branch, on the fork it is on.
        let kept = (host.hosting().change_ref)(change.number);
        let on_a_fork = pull.fork.as_ref().filter(|_| kept.is_none());
        let from = kept.unwrap_or_else(|| format!("refs/heads/{}", change.source));
        let (its_head, its_base) = (
            RefInto {
                from: &from,
                into: &head,
            },
            RefInto {
                from: &format!("refs/heads/{}", change.target),
                into: &base,
            },
        );
        if let Some(fork) = on_a_fork {
            let source = host.repository(fork).await.map_err(of_host)?;
            let signed = host.push_target(&source).await.map_err(of_host)?;
            let signed = git_target(signed);
            (self.git.fetched_refs(self.here, &signed, &[its_head])).await?;
            (self.git.fetched_refs(self.here, &target, &[its_base])).await?;
        } else {
            let both = [its_head, its_base];
            self.git.fetched_refs(self.here, &target, &both).await?;
        }
        Ok(self.git.commit_of(self.here, &head).await?)
    }

    /// Where a merged change starts, its head already in its target. A merge commit is where it landed: its first parent is the
    /// target's tip before the merge, so the change starts where its head meets that, not at the target's own later work. A
    /// fast-forward keeps no merge commit, so the host's base before the merge stands where the host says one; else the head.
    async fn merged_base(
        &self,
        base: &str,
        head: &str,
        hosts: Option<&str>,
    ) -> Result<String, ActError> {
        // The oldest commit on the target that has the head: the merge that brought it in, or the next one after a
        // fast-forward.
        let after = format!("{head}..{base}");
        let args = ["rev-list", "--ancestry-path", "--reverse", &after];
        let first = self.git.outcome(self.here, args).await;
        let first = first.is_ok().then_some(first.stdout);
        let brought = first.as_deref().and_then(|listed| {
            let mut lines = listed.split('\n');
            lines.find(|line| !line.is_empty())
        });
        if let Some(brought) = brought {
            let args = ["rev-list", "--parents", "-n", "1", brought];
            let parents = self.git.outcome(self.here, args).await;
            let said = parents.is_ok().then_some(parents.stdout);
            let said = said.unwrap_or_default();
            let parents: Vec<&str> = said.split(' ').skip(1).collect();
            // A merge commit of the head: its first parent is the target's tip before the merge.
            if parents.len() >= 2 && parents.contains(&head) {
                let args = ["merge-base", head, parents[0]];
                let met = self.git.outcome(self.here, args).await;
                return Ok(match met.is_ok() {
                    true => met.stdout,
                    false => parents[0].to_owned(),
                });
            }
        }
        if let Some(hosts) = hosts.filter(|hosts| *hosts != head && *hosts != base) {
            let args = ["merge-base", "--is-ancestor", hosts, head];
            if self.git.outcome(self.here, args).await.is_ok() {
                return Ok(hosts.to_owned());
            }
        }
        Ok(head.to_owned())
    }
}
