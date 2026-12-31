//! What waited for another change of its task's, once that one merged: what it goes into, with what merged, is brought into
//! its branch (`bringInWaiting`, packages/runtime/src/workflow/changes/changeHost.ts). Never over its lead's work, and never
//! into another branch than its own: a folder that can't take a merge now keeps its wait, which each turn of listening tries
//! again, as the merged pull request itself is listened to no more.

use std::path::{Path, PathBuf};

use althar_domain::AggregateType;
use althar_git::{Git, GitFailed};
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_place::worktrees::checkouts::{listed, midway_in, overwritten_by};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::heard::{Heard, hear, line, show};
use super::merged::{FOLDER, Folder, folder};
use super::push_left::Goes;
use super::records::{Link, Snapshot, links_of};
use super::turns::Listening;
use crate::failed::Failed;

/// That a folder waits still for what merged, kept on the merged pull request until it has it.
const WAITS: &str = "wait_kept";

/// How many turns a folder that can't take it keeps its wait with nothing said: as long as a commit or a merge by hand takes.
const SAID_AFTER: i64 = 4;

/// The folders of a task that wait for the change of its pull request at `url`.
fn waiting(connection: &Connection, task_id: &str, url: &str) -> Result<Vec<Folder>, ReadError> {
    let on_it = format!(
        "SELECT {FOLDER} FROM folders w WHERE w.task_id = ?1 AND w.waits_for IN (
            SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ?2)"
    );
    rows(connection, &on_it, [task_id, url], folder)
}

/// The merged pull requests of open tasks that a folder waits for still: the task of each, and its link.
fn waited_for(connection: &Connection) -> Result<Vec<(String, String)>, ReadError> {
    rows(
        connection,
        "SELECT DISTINCT l.task_id, l.id FROM observations o JOIN external_links l ON l.id = o.subject_id
            JOIN tasks k ON k.id = l.task_id JOIN projects p ON p.id = k.project_id
            WHERE o.subject_type = 'external_link' AND o.kind = ?1 AND k.state = 'open' AND p.archived_at IS NULL",
        [WAITS],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// How many turns something was in the way of what waits, up to the one its thread said so.
fn turns_of(connection: &Connection, link_id: &str, folder_id: &str) -> Result<i64, ReadError> {
    let turns: Option<i64> = first(
        connection,
        "SELECT json_extract(payload, '$.turns') FROM observations
            WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = ?2 AND json_extract(payload, '$.id') = ?3",
        [link_id, WAITS, folder_id],
        |row| row.get(0),
    )?;
    Ok(turns.unwrap_or_default())
}

/// Whether a turn of the task's lead is under way.
fn lead_works(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let turn: Option<i64> = first(
        connection,
        "SELECT 1 FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
            WHERE t.task_id = ?1 AND t.kind = 'task' AND d.ended_at IS NULL LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(turn.is_some())
}

impl Listening {
    /// Once a change merges, each change of the task that waited for it waits no more: what it goes into, with what merged, is
    /// brought into its branch, as keeping a branch current does. A conflict is its lead's, as any is.
    pub(super) async fn bring_in_waiting(
        &self,
        link: &Link,
        merged: &Snapshot,
    ) -> Result<(), Failed> {
        let (task, url) = (link.task_id.clone(), merged.url().to_owned());
        let waiting = self
            .read(move |connection| waiting(connection, &task, &url))
            .await?;
        let mut over = false;
        for one in waiting {
            let into = merged.target().map(str::to_owned).or(one.toward.clone());
            let into = into.unwrap_or_else(|| "main".to_owned());
            let brought = self.bring_in(&link.task_id, &one, &into).await?;
            let (merged_name, name) = (merged.name(), &one.name);
            let how = match brought {
                Brought::Merged => None,
                Brought::Conflicts => Some("conflicts"),
                Brought::Not => Some("didn’t work"),
                Brought::Later(why) => {
                    let waits = why.map(|why| {
                        format!(
                            "{merged_name} merged, but {name} can’t take {into} in yet: {why}. It comes in by itself once that is over."
                        )
                    });
                    self.waits_on(link, &one, waits).await?;
                    continue;
                }
            };
            let said = match how {
                None => {
                    format!("{merged_name} merged: {name} has {into} in now, and waits no more.")
                }
                Some(how) => format!(
                    "{merged_name} merged: {name} waits no more, but bringing {into} in {how}; its lead brings it in."
                ),
            };
            let (link, system) = (link.clone(), self.instance.system_id.clone());
            let url = merged.url().to_owned();
            let letting_go = move |writing: &Writing<'_>| {
                let waits = set!("folders"; "waits_for" => None::<String>);
                let revision = writing.change(&one.id, &waits)?;
                writing.record(&Fact {
                    project_id: Some(&one.project_id),
                    aggregate_type: AggregateType::Folder,
                    aggregate_id: &one.id,
                    revision,
                    kind: "folder.wait_over",
                    payload: fields! { "merged" => url },
                    actor_id: &system,
                    command_id: None,
                })?;
                waits_no_more(writing, &one.id)?;
                show(writing, &link, &line(said))?;
                touch_card(writing, &link.task_id)
            };
            self.ledger.write(None, letting_go).await?;
            over = true;
        }
        if over && let Err(error) = Box::pin(self.push_left(&link.task_id, Goes::Itself)).await {
            tracing::warn!(%error, "Could not push what came in with a merged change");
        }
        Ok(())
    }

    /// Keeps that a folder waits still, though what it waited for merged. What is in the way of it a few turns running is
    /// `said` in the thread, once.
    async fn waits_on(
        &self,
        link: &Link,
        one: &Folder,
        said: Option<String>,
    ) -> Result<(), Failed> {
        let (link, system) = (link.clone(), self.instance.system_id.clone());
        let folder_id = one.id.clone();
        let keeping = move |writing: &Writing<'_>| {
            let heard = Heard::new(WAITS, folder_id.clone(), fields! { "turns" => 0 });
            hear(writing, &system, &link, &heard, None)?;
            let Some(said) = said else {
                return Ok(());
            };
            let turns = writing.read(|connection| {
                Ok::<_, ActError>(turns_of(connection, &link.id, &folder_id)?)
            })?;
            if turns >= SAID_AFTER {
                return Ok(());
            }
            writing.run(
                sql!(
                    "UPDATE observations SET payload = json_set(payload, '$.turns', ?1)
                        WHERE subject_type = 'external_link' AND subject_id = ?2 AND kind = ?3 AND json_extract(payload, '$.id') = ?4"
                ),
                (turns + 1, &link.id, WAITS, &folder_id),
            )?;
            if turns + 1 == SAID_AFTER {
                show(writing, &link, &line(said))?;
            }
            Ok::<_, ActError>(())
        };
        Ok(self.ledger.write(None, keeping).await?)
    }

    /// Tries again what an earlier turn left waiting.
    pub(super) async fn bring_in_left(&self) -> Result<(), ReadError> {
        let left = self.read(waited_for).await?;
        for (task_id, link_id) in left {
            let trying = async {
                // Read once the task is free: what waited may have it since.
                let task = task_id.clone();
                let links = self
                    .read(move |connection| links_of(connection, &task))
                    .await?;
                let Some(link) = links.into_iter().find(|link| link.id == link_id) else {
                    return Ok(());
                };
                self.bring_in_waiting(&link, &link.seen()?).await
            };
            let tried: Result<(), Failed> = self.locks.with_lock(&task_id, trying).await;
            if let Err(error) = tried {
                tracing::warn!(error = %error, "Could not bring a merged change into what waited for it");
            }
        }
        Ok(())
    }

    async fn bring_in(&self, task_id: &str, one: &Folder, into: &str) -> Result<Brought, Failed> {
        // Its folder may be another change's by now, its lead gone on to that; its own branch has none to merge in then.
        if one.state != "ready" {
            return Ok(Brought::Not);
        }
        let task = task_id.to_owned();
        if self
            .read(move |connection| lead_works(connection, &task))
            .await?
        {
            // Its lead's turn is on its card already.
            return Ok(Brought::Later(None));
        }
        let path = PathBuf::from(&one.path);
        let on = format!("refs/heads/{}", one.branch);
        if let Some(why) = cannot_take(&self.git, &path, &on).await {
            return Ok(why);
        }
        // One that can't be fetched merges what is known of it here.
        self.git
            .outcome(
                &path,
                [
                    "fetch",
                    "--quiet",
                    "--recurse-submodules=no",
                    "origin",
                    into,
                ],
            )
            .await;
        let named = format!("refs/remotes/origin/{into}");
        let tip = self.git.commit_of(&path, &named).await;
        let Ok(tip) = tip else {
            return Ok(Brought::Not);
        };
        // Once it has begun it is seen through, a stop or not, so its folder is never left in the middle of a merge.
        let git = self.git.clone();
        let merging = async move { merge(&git, &path, &tip).await };
        let merging = self
            .background
            .finish("Changes.bringIn", &self.scope, merging);
        Ok(merging.join().await.done().unwrap_or(Brought::Later(None)))
    }
}

/// What a folder's wait was kept by is forgotten, as it is over.
fn waits_no_more(writing: &Writing<'_>, folder_id: &str) -> Result<(), ActError> {
    writing.run(
        sql!(
            "DELETE FROM observations WHERE subject_type = 'external_link' AND kind = ?1 AND json_extract(payload, '$.id') = ?2"
        ),
        (WAITS, folder_id),
    )?;
    Ok(())
}

/// Why a folder takes no merge as it is; none where it may. Not while anything in it isn't committed, or a step of git's is
/// under way, which is its lead's; nor on another branch than its own, whoever put it there.
async fn cannot_take(git: &Git, path: &Path, on: &str) -> Option<Brought> {
    let git_dir = match git.git(path, ["rev-parse", "--absolute-git-dir"]).await {
        Ok(git_dir) => PathBuf::from(git_dir),
        Err(failed) if stopped(&failed) => return Some(unanswered()),
        Err(_) => return Some(Brought::Not),
    };
    // Another git at work in it, or one that ended as it was: a merge would say it began and could neither go on nor back.
    if let Some(midway) = midway_in(&git_dir) {
        let step = match midway.as_str() {
            "am" => "patches are being applied",
            "merge" => "a merge is under way",
            "rebase" => "a rebase is under way",
            "revert" => "a revert is under way",
            _ => "a cherry-pick is under way",
        };
        return Some(Brought::Later(Some(format!("{step} in its folder"))));
    }
    if git_dir.join("index.lock").exists() {
        let held = "another git is at work in its folder, or one stopped there and left index.lock";
        return Some(Brought::Later(Some(held.to_owned())));
    }
    let head = git.outcome(path, ["symbolic-ref", "--quiet", "HEAD"]).await;
    match head.code {
        0 if head.stdout == on => {}
        0 | 1 => return Some(Brought::Not),
        _ => return Some(unanswered()),
    }
    match git.changed_files(path).await {
        Ok(changed) if changed.is_empty() => None,
        Ok(changed) => {
            let files = listed(&changed);
            let has = if changed.len() == 1 {
                "isn’t"
            } else {
                "aren’t"
            };
            Some(Brought::Later(Some(format!("{files} {has} committed"))))
        }
        Err(_) => Some(unanswered()),
    }
}

/// Merges a commit into what a clean folder is on: worked out first without touching it, so a conflict never does.
async fn merge(git: &Git, path: &Path, tip: &str) -> Brought {
    let tried = ["merge-tree", "--write-tree", "--no-messages", "HEAD", tip];
    if let Err(failed) = git.git(path, tried).await {
        match failed.code {
            _ if stopped(&failed) => return unanswered(),
            Some(1) => return Brought::Conflicts,
            // A git that knows no such merge says how it is used, and the merge itself tells.
            Some(129) => {}
            _ => return Brought::Not,
        }
    }
    let merge = [
        "-c",
        "user.name=Althar",
        "-c",
        "user.email=althar@localhost",
        "merge",
        "--no-edit",
        tip,
    ];
    let Err(failed) = git.git(path, merge).await else {
        return Brought::Merged;
    };
    // Its own, as there was none before it.
    let under_way = ["rev-parse", "--verify", "-q", "MERGE_HEAD"];
    let begun = git.outcome(path, under_way).await;
    if !begun.is_ok() || begun.stdout != tip {
        // It never began: a file of the person's in the way, the index held by another git, or its time over.
        let files = overwritten_by(&failed);
        if files.is_empty() {
            return unanswered();
        }
        let is = if files.len() == 1 { "is" } else { "are" };
        let files = listed(&files);
        return Brought::Later(Some(format!("{files} {is} in the way, not in git")));
    }
    let unmerged = ["diff", "--name-only", "--diff-filter=U"];
    let conflicts = !git.outcome(path, unmerged).await.stdout.is_empty();
    if !git.outcome(path, ["merge", "--abort"]).await.is_ok() {
        // The index was taken from under it: that a merge is under way goes all the same, or it would be its lead's to end.
        git.outcome(path, ["merge", "--quit"]).await;
        return unanswered();
    }
    if stopped(&failed) {
        unanswered()
    } else if conflicts {
        Brought::Conflicts
    } else {
        // Merged but not committed, as where what signs its commits didn't.
        Brought::Not
    }
}

/// Whether a git command didn't get to answer: its time ran out, something ended it, or it couldn't start.
fn stopped(failed: &GitFailed) -> bool {
    let couldnt_start = failed.reason.is_some() && !failed.gone;
    failed.timed_out.is_some() || failed.signal.is_some() || couldnt_start
}

/// How bringing a branch into another went.
#[derive(Debug)]
enum Brought {
    Merged,
    Conflicts,
    Not,
    /// Its folder couldn't take it now: it is tried again. With what is in the way, where the thread is to say it.
    Later(Option<String>),
}

/// One git didn't answer for: it is tried again.
fn unanswered() -> Brought {
    Brought::Later(Some("git couldn’t do it in its folder".to_owned()))
}
