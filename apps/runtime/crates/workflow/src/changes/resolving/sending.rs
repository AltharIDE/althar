//! What a round's lead made, pushed to its pull request (`resolved`, `fixed`, `pushRound`, packages/runtime/src/workflow/
//! conflicts/changeConflicts.ts): the one push of a lead's commits that isn't the person's (ADR-030), and only of the merge and
//! its fix. By the commit's id, and never forced: one that went before a stop is found on its pull request, and kept.

use std::path::PathBuf;

use althar_git::GitFailed;
use althar_kit::errors::{ErrorCode, ShipRefusal};
use althar_record::{Writing, fields};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::super::turns::Listening;
use crate::conflicts::keeping::{self, Ended, Notice};
use crate::conflicts::resolution::{Made, only_the_fix, only_the_resolution};
use crate::conflicts::rounds::Round;
use crate::conflicts::words::{Conflict, change_of, where_line};
use crate::failed::Failed;

/// What of a branch goes up for a round, or stays.
struct Sending<'a> {
    url: &'a str,
    /// Up to this commit.
    head: &'a str,
    /// What its lead did, and what that is.
    said: &'a str,
    what: &'static str,
    place: Option<&'a str>,
}

/// Whether a push was refused as its commits are held for Ship.
fn is_held(failed: &Failed) -> bool {
    let Failed::Act(ActError::Refused(code)) = failed else {
        return false;
    };
    let held = ShipRefusal::Held;
    matches!(&**code, ErrorCode::ShipRefused { why } if *why == held)
}

fn unread<T: Default>(judged: Result<T, GitFailed>) -> T {
    judged.unwrap_or_else(|failed| {
        tracing::warn!(error = %failed, "Could not read what a lead made of a conflict");
        T::default()
    })
}

impl Listening {
    /// Whether anything but the round asked the lead since it last did: the person, or what the pull request passes on. What the
    /// lead committed may then be for that, and isn't Althar's to push.
    async fn asked_since(&self, round: &Round) -> Result<bool, Failed> {
        let (thread_id, sequence) = (round.thread_id.clone(), round.asked_sequence);
        let read = self.read(move |connection| {
            let other: Option<i64> = first(
                connection,
                "SELECT 1 FROM user_inputs WHERE thread_id = ?1 AND sequence > ?2 LIMIT 1",
                (thread_id, sequence),
                |row| row.get(0),
            )?;
            Ok(other.is_some())
        });
        Ok(read.await?)
    }

    /// Where a round on a pull request left its one repository's branch here: its worktree, and the commit it is at; none where
    /// it is gone.
    async fn branch_here(
        &self,
        task_id: &str,
        ended: &Ended,
    ) -> Result<Option<(PathBuf, String)>, Failed> {
        let slugs = ended.iter().map(|(slug, _)| slug.clone()).collect();
        let folders = self.folders_of(task_id, slugs).await?.into_iter();
        let mut here = folders
            .zip(ended)
            .filter_map(|(folder, (_, head))| Some((folder?, head.clone())));
        Ok(here.next())
    }

    /// A conflict resolved. Merging here, the person merges again. On a pull request, Althar pushes the merge itself: only where
    /// the pull request had the branch as it was when the lead was asked, the commits since are the merge alone, up to the head
    /// it settled at, and nothing else asked the lead meanwhile; otherwise the merge waits for the person to push it with the
    /// rest.
    pub(super) async fn resolved(
        &self,
        round: &Round,
        conflicts: &[Conflict],
        ended: Ended,
        place: Option<&str>,
    ) -> Result<(), Failed> {
        let said = format!(
            "The lead resolved the conflict with {}",
            where_line(conflicts)
        );
        let branch = self.branch_here(&round.task_id, &ended).await?;
        let (Some(url), Some(conflict), Some((worktree, head))) =
            (&round.url, conflicts.first(), branch)
        else {
            let said = Notice::info(format!("{said}.")).saying("Merge it again.");
            return self
                .end_round(round.clone(), Some(ended), Some(said), fields! {})
                .await;
        };
        let as_pushed = conflict.pushed.as_ref().and_then(Option::as_ref) == Some(&conflict.from);
        let mut made = None;
        if as_pushed && !self.asked_since(round).await? {
            made = unread(only_the_resolution(&self.git, &worktree, conflict, &head).await);
            let now = self.git.commit_of(&worktree, "HEAD").await;
            made = made.filter(|_| now.is_ok_and(|now| now == head));
        }
        let Some(made) = made else {
            return self.not_pushed(round, ended, &said, place).await;
        };
        let what = match made {
            Made::Merge => "the merge",
            Made::MergeAndFix => "the merge and its fix",
        };
        let sending = Sending {
            url,
            head: &head,
            said: &said,
            what,
            place,
        };
        self.send_round(round, sending, ended).await
    }

    /// The checks that failed on what Althar pushed, fixed: pushed in turn, where the branch has one commit on top of it, the fix,
    /// and nothing else asked the lead meanwhile; otherwise the round is over, and the fix waits for the person's push, as any
    /// does.
    pub(super) async fn fixed(
        &self,
        round: &Round,
        base: &str,
        ended: Ended,
        place: Option<&str>,
    ) -> Result<(), Failed> {
        let said = "The lead fixed the checks on the merge";
        let branch = self.branch_here(&round.task_id, &ended).await?;
        let (Some(url), Some((worktree, head))) = (&round.url, branch) else {
            return self.not_pushed(round, ended, said, place).await;
        };
        let alone = !self.asked_since(round).await?
            && unread(only_the_fix(&self.git, &worktree, base, &head).await);
        if !alone {
            return self.not_pushed(round, ended, said, place).await;
        }
        let sending = Sending {
            url,
            head: &head,
            said,
            what: "the fix",
            place,
        };
        self.send_round(round, sending, ended).await
    }

    async fn not_pushed(
        &self,
        round: &Round,
        ended: Ended,
        said: &str,
        place: Option<&str>,
    ) -> Result<(), Failed> {
        let stays = format!("Not pushed to {}.", change_of(place));
        let said = Notice::info(format!("{said}.")).saying(stays);
        self.end_round(round.clone(), Some(ended), Some(said), fields! {})
            .await
    }

    /// Pushes what a round has to its pull request: then the round waits for the checks on it. Where its commits are held for
    /// Ship, nothing failed: the round is over, and it goes up with Ship, after its review, as the task's Ship says. Where the
    /// push failed, the round is over, and the person pushes it from the card.
    async fn send_round(
        &self,
        round: &Round,
        sending: Sending<'_>,
        ended: Ended,
    ) -> Result<(), Failed> {
        let Sending {
            url,
            head,
            said,
            what,
            place,
        } = sending;
        let change = change_of(place);
        let head = match self.push_made(&round.task_id, head, url).await {
            Ok(head) => head,
            // Held for Ship: the way it goes, not a failure, and nothing for the person to do but Ship, which its card offers.
            Err(failed) if is_held(&failed) => {
                let said = Notice::info(format!("{said}. It goes up with Ship."));
                return self
                    .end_round(round.clone(), Some(ended), Some(said), fields! {})
                    .await;
            }
            Err(failed) => {
                // In the words the task's Push card would have for it.
                let why = (self.says)(failed);
                let title = format!("{said}, but Althar couldn’t push {what}.");
                let said =
                    Notice::warning(title).saying(format!("{why} Push it from {change}’s card."));
                return self
                    .end_round(round.clone(), Some(ended), Some(said), fields! {})
                    .await;
            }
        };
        let title = format!("{said}, and pushed {what} to {change}.");
        let (system, of) = (self.instance.system_id.clone(), round.clone());
        let keeping = move |writing: &Writing<'_>| {
            keeping::pushed(writing, &system, &of, (&head, &ended), title)
        };
        Ok(self.ledger.write(None, keeping).await?)
    }
}
