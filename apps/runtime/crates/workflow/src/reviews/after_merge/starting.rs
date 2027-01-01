//! A review owed, started: the copy its reviewer reads, its thread, its model as its agent offers it, and its session. One at a
//! time in a task; one that can't start waits, owed, and is tried again after a longer wait each time.

use std::path::{Path, PathBuf};

use althar_domain::kinds;
use althar_git::GitFailed;
use althar_kit::files::there;
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::set;
use althar_rt_place::agents::models::names::{Named, is_agent_default, known_model_name};
use althar_rt_place::worktrees::on_disk;
use althar_rt_place::worktrees::restored::forget_gone;
use althar_rt_place::worktrees::review_copy::{MERGE_REVIEW, merge_copy_of};
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, content};

use super::deciding::{Landed, landed};
use super::record::{
    Reviewer, Row, is_commit, owed_again, place_of, reviews_thread, row_of, say, set_state,
};
use super::{Inner, Place};
use crate::changes::aside::lines;
use crate::failed::Failed;

/// The longest a review that couldn't start waits before it is tried again: half a minute at first, doubling.
const LONGEST_WAIT: i64 = 10 * 60_000;

fn backoff(attempts: i64) -> i64 {
    let doubled = attempts.clamp(0, 10) as u32;
    (30_000 * (1_i64 << doubled)).min(LONGEST_WAIT)
}

/// A model as its agent offers it now.
enum Offer {
    /// By its id; none where none is asked for.
    Model(Option<String>),
    /// Not among those it offers. That is what the catalog says now, which may be the last session's while the agent is asked
    /// again (`probing`), so it isn't final.
    Not { probing: bool },
}

/// Words with nothing but their letters and digits, small.
fn squash(words: &str) -> String {
    let words = words.chars().flat_map(char::to_lowercase);
    words.filter(char::is_ascii_alphanumeric).collect()
}

impl Place {
    /// Where git can read the task's commits: its worktree where it still is, else the repository's own checkout.
    pub(super) async fn git_dir(&self) -> Option<PathBuf> {
        let path = self.path.clone();
        let stands = on_disk(move || there(&path)).await.unwrap_or(false);
        if stands {
            Some(self.path.clone())
        } else {
            self.repository.clone()
        }
    }
}

impl Inner {
    /// The merged head as a commit here: the head its host last said (`said`, and the pull request's number), where git has it,
    /// fetched by its pull request's ref where it hasn't; else what Althar last pushed of it; else its branch's tip. None where
    /// none is a commit here.
    pub(super) async fn merged_commit(
        &self,
        dir: &Path,
        (said, number): (Option<&str>, Option<i64>),
        place: &Place,
    ) -> Option<String> {
        if let Some(said) = said.filter(|said| is_commit(said)) {
            if let Ok(here) = self.git.commit_of(dir, said).await {
                return Some(here);
            }
            // What can't be fetched isn't there to be found just after.
            let _ = self.git.git(dir, ["fetch", "-q", "origin", said]).await;
            if let Some(number) = number {
                let head = format!("pull/{number}/head");
                let _ = self.git.git(dir, ["fetch", "-q", "origin", &head]).await;
            }
            if let Ok(fetched) = self.git.commit_of(dir, said).await {
                return Some(fetched);
            }
        }
        for named in [&place.pushed, &place.branch].into_iter().flatten() {
            if named.is_empty() {
                continue;
            }
            if let Ok(found) = self.git.commit_of(dir, named).await {
                return Some(found);
            }
        }
        None
    }

    /// What the last review of the worktree read, as a commit under `head` with that tree; none where none read it, or none there
    /// holds what it read.
    pub(super) async fn reviewed_up_to(
        &self,
        folder_id: &str,
        dir: &Path,
        head: &str,
    ) -> Result<Option<String>, ActError> {
        let folder = folder_id.to_owned();
        let last = self.read(move |connection| {
            let last = "SELECT s.commit_sha FROM folder_snapshots s JOIN node_attempts a ON a.id = s.node_attempt_id
              JOIN nodes n ON n.id = a.node_id
              WHERE s.folder_id = ?1 AND n.node_key = 'review' AND s.commit_sha IS NOT NULL
                AND a.state = 'succeeded' AND json_extract(a.output, '$.verdict') IS NOT NULL
              ORDER BY s.taken_at DESC, s.rowid DESC LIMIT 1";
            first(connection, last, [folder], |row| row.get::<_, String>(0))
        });
        let Some(last) = last.await? else {
            return Ok(None);
        };
        let tree = format!("{last}^{{tree}}");
        let Ok(tree) = self.git.git(dir, ["rev-parse", &tree]).await else {
            return Ok(None);
        };
        let listed = self.git.git(dir, ["log", "--format=%H %T", head]).await;
        let listed = listed.unwrap_or_default();
        let read = lines(&listed).into_iter().find_map(|line| {
            let (commit, other) = line.split_once(' ')?;
            (other == tree).then(|| commit.to_owned())
        });
        Ok(read)
    }

    pub(super) async fn place(&self, row: &Row) -> Result<Option<Place>, ActError> {
        let (task, url) = (row.task_id.clone(), row.url.clone());
        let device = self.instance.device_id.clone();
        self.read(move |connection| place_of(connection, (&task, &url, &device)))
            .await
    }

    /// The copy the review reads: the merged head, checked out beside the task's other review copies.
    async fn copy_for(&self, row: &Row) -> Result<(), Failed> {
        let refused = |words: &'static str| Failed::Refused(words.into());
        let Some(place) = self.place(row).await? else {
            return Err(refused("Its worktree’s repository isn’t on this computer."));
        };
        let missing = || refused("Althar can’t find what merged on this computer.");
        let dir = place.git_dir().await.ok_or_else(missing)?;
        let said = (row.head.as_deref(), row.number);
        let head = self.merged_commit(&dir, said, &place).await;
        let head = head.ok_or_else(missing)?;
        let copy = merge_copy_of(&place.path, row.number);
        let at = copy.clone();
        if on_disk(move || there(&at)).await.unwrap_or(false) {
            let args = ["checkout", "--detach", "--force", &head];
            self.git.git(&copy, args).await?;
            self.git.git(&copy, ["clean", "-fdq"]).await?;
            return Ok(());
        }
        // Where git won't forget one that is gone, it says why as this one is added.
        let _: Result<(), GitFailed> = forget_gone(&self.git, &dir, &copy, None).await;
        let at = copy.to_string_lossy();
        let args = ["worktree", "add", "--detach", &at, &head];
        self.git.git(&dir, args).await?;
        Ok(())
    }

    /// The thread its reviewer works in: the task's own for reviews after a merge, made on the first.
    async fn thread_for(&self, row: &Row) -> Result<String, Failed> {
        let (task, project) = (row.task_id.clone(), row.project_id.clone());
        let made = self.write(move |writing| {
            let had = writing
                .read(|connection| reviews_thread(connection, &task).map_err(ActError::from))?;
            if had.is_some() {
                return Ok(had);
            }
            let execution: Option<String> = writing.read(|connection| {
                let last = "SELECT e.id FROM runs r JOIN workflow_executions e ON e.run_id = r.id
                  WHERE r.task_id = ?1 ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1";
                first(connection, last, [&task], |row| row.get(0)).map_err(ActError::from)
            })?;
            let Some(execution) = execution else {
                return Ok(None);
            };
            let id = writing.id::<kinds::Thread>()?;
            writing.insert(&set!("threads";
                "id" => id.clone(),
                "project_id" => project,
                "kind" => "step".to_owned(),
                "task_id" => task,
                "execution_id" => execution,
                "node_key" => MERGE_REVIEW.to_owned(),
                "created_at" => writing.timestamp()?,
            ))?;
            Ok(Some(id))
        });
        let never = "The task has never run, so it has no reviewer to start.";
        (made.await?).ok_or_else(|| Failed::Refused(never.into()))
    }

    /// The model its agent offers for the reviewer's, as the plan names it: by its id, else by its name. As it is where the agent's
    /// models aren't known.
    async fn offered_as(&self, reviewer: &Reviewer) -> Offer {
        let Some(model) = &reviewer.model else {
            return Offer::Model(None);
        };
        let agent_id = reviewer.agent_id.as_str();
        let catalog = (self.models)().await;
        let offered = catalog.iter().find(|one| one.agent_id == agent_id);
        let Some(offered) = offered.filter(|one| !one.models.is_empty()) else {
            return Offer::Model(Some(model.clone()));
        };
        let agent = self.agents.find(agent_id);
        let name = agent.map_or_else(|| agent_id.to_owned(), |agent| agent.entry().name.clone());
        let agent = Named {
            id: agent_id,
            name: &name,
        };
        let wanted = squash(model.rsplit('/').next().unwrap_or(model));
        let mut models = offered.models.iter();
        let by_id = models.clone().find(|one| one.id == *model);
        let one = by_id.or_else(|| {
            models.find(|one| {
                !is_agent_default(&one.name)
                    && (squash(&one.id) == wanted
                        || squash(&known_model_name(agent, one.named())) == wanted)
            })
        });
        match one {
            Some(one) => Offer::Model(Some(one.id.clone())),
            None => Offer::Not {
                probing: offered.probing,
            },
        }
    }

    /// Starts a review owed, or one a restart cut short, where no other of the task's runs: one at a time, in its thread. Its
    /// caller holds the task's lock: the merge's own start and a listening turn's come together, and the one after reads what the
    /// first did.
    pub(super) async fn start(&self, url: &str) -> Result<(), ActError> {
        let at = url.to_owned();
        let kept = self.read(move |connection| {
            let Some(row) = row_of(connection, &at)? else {
                return Ok(None);
            };
            let thread = reviews_thread(connection, &row.task_id)?;
            Ok(Some((row, thread)))
        });
        let Some((kept, thread)) = kept.await?.filter(|(row, _)| row.is_under_way()) else {
            return Ok(());
        };
        // One running whose reviewer is still at work here is left to it; one a restart cut short is owed again.
        let on = thread.is_some_and(|thread| self.sessions.on(&thread).is_some());
        if kept.state == "running" && on {
            return Ok(());
        }
        let system = self.instance.system_id.clone();
        let ready = self.write(move |writing| {
            if kept.state == "running" {
                set_state(writing, &kept.url, ("owed", None))?;
            }
            // Owed before it merged, it waits for the merge.
            let Landed::Yes(row) = landed(writing, &system, kept)? else {
                return Ok(None);
            };
            let other = writing.read(|connection| {
                let other = "SELECT 1 FROM merge_reviews WHERE task_id = ?1 AND state = 'running' AND url <> ?2 LIMIT 1";
                first(connection, other, [&row.task_id, &row.url], |_| Ok(())).map_err(ActError::from)
            })?;
            if other.is_some() {
                return Ok(None);
            }
            let reviewer = row.reviewer();
            if reviewer.is_none() {
                set_state(writing, &row.url, ("stopped", Some("Its plan names no reviewer.")))?;
            }
            Ok(reviewer.map(|reviewer| (row, reviewer)))
        });
        let Some((row, reviewer)) = ready.await? else {
            return Ok(());
        };
        // One its agent doesn't offer starts no session: it waits, owed, with why, and is looked at again after a longer wait each
        // time, as the agent may offer it once asked again. While it is being asked, there is nothing to say yet.
        let model = match self.offered_as(&reviewer).await {
            Offer::Model(model) => model,
            Offer::Not { probing: true } => return Ok(()),
            Offer::Not { probing: false } => return self.not_offered(row, &reviewer).await,
        };
        match self.begins(&row, (&reviewer, model)).await {
            Ok(()) => {
                self.write(move |writing| touch_task(writing, &row.task_id))
                    .await
            }
            // Althar is closing: what it had begun is a restart's to start again.
            Err(None) => Ok(()),
            Err(Some(failed)) => self.not_started(row, (self.says)(failed)).await,
        }
    }

    async fn not_offered(&self, row: Row, reviewer: &Reviewer) -> Result<(), ActError> {
        let model = reviewer.model.as_deref().unwrap_or("its model");
        let agent = &reviewer.agent_id;
        let why = format!("{agent} doesn’t offer {model}, so its review can’t start yet.");
        self.write(move |writing| {
            owed_again(writing, &row.url, &why)?;
            touch_task(writing, &row.task_id)
        })
        .await
    }

    /// Its copy, its thread and its session; none said where only Althar closing called it off.
    async fn begins(
        &self,
        row: &Row,
        (reviewer, model): (&Reviewer, Option<String>),
    ) -> Result<(), Option<Failed>> {
        self.copy_for(row).await.map_err(Some)?;
        let thread = self.thread_for(row).await.map_err(Some)?;
        let url = row.url.clone();
        let running = self.write(move |writing| set_state(writing, &url, ("running", None)));
        running.await.map_err(|error| Some(error.into()))?;
        if self.sessions.on(&thread).is_some()
            && let Err(error) = self.sessions.stop_agent(&thread, None).await
        {
            tracing::warn!(%error, thread, "Could not stop a reviewer before the next review");
        }
        let asked = Asked {
            thread_id: thread,
            agent_id: reviewer.agent_id.clone(),
            model,
            effort: reviewer.effort.clone(),
            account_id: None,
        };
        let Err(failed) = Box::pin(self.sessions.start(asked)).await else {
            return Ok(());
        };
        Err(match failed.error {
            error if error.is_quit() => None,
            SessionError::Failed(failed) => Some(Failed::Unstarted(failed.summary)),
            SessionError::Act(error) => Some(Failed::Act(error)),
        })
    }

    /// Kept owed, with why, said once in the task's thread and tried again: the try counted and its line in one transaction, so
    /// nothing reads the one without the other.
    async fn not_started(&self, row: Row, why: String) -> Result<(), ActError> {
        self.write(move |writing| {
            owed_again(writing, &row.url, &why)?;
            if row.attempts > 0 {
                return Ok(());
            }
            let words = row.words();
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "warning",
                "title" => format!("The review after {words} merged didn’t start: {why} Althar tries again."),
                "description" => Json::Null,
            );
            say(writing, &row, &said)
        })
        .await
    }

    /// Every review owed whose wait is over, and one a restart cut short, started again, each task's in turn.
    pub(super) async fn retry(&self) -> Result<(), ActError> {
        let waiting = self.read(|connection| {
            let waiting = "SELECT r.url, r.task_id FROM merge_reviews r JOIN tasks k ON k.id = r.task_id
              JOIN projects p ON p.id = k.project_id
              WHERE r.state IN ('owed', 'running') AND k.state <> 'abandoned' AND p.archived_at IS NULL
              ORDER BY r.created_at, r.rowid";
            rows(connection, waiting, [], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        });
        for (url, task_id) in waiting.await? {
            let trying = Box::pin(async {
                if self.is_due(&url).await? {
                    self.start(&url).await?;
                }
                Ok::<_, ActError>(())
            });
            if let Err(error) = self.decisions.with_lock(&task_id, trying).await {
                tracing::warn!(%error, "Could not start a review after a merge");
            }
        }
        Ok(())
    }

    /// Whether one is to be tried now: one that couldn't start waits longer each time, not a try for every listening turn, as each
    /// is a session starting on the task.
    async fn is_due(&self, url: &str) -> Result<bool, ActError> {
        let url = url.to_owned();
        let last = self.read(move |connection| {
            let last = "SELECT attempts, updated_at FROM merge_reviews WHERE url = ?1 AND state = 'owed' AND attempts > 0";
            first(connection, last, [url], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
        });
        let Some((attempts, at)) = last.await? else {
            return Ok(true);
        };
        let (at, now) = (date_parse(&at), self.background.clock().now_millis());
        Ok(at.is_none_or(|at| at + backoff(attempts) <= now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_waits_longer_each_time_up_to_ten_minutes() {
        let waits = [0, 1, 2, 4, 5, 40].map(backoff);
        let expected = [30_000, 60_000, 120_000, 480_000, 600_000, 600_000];
        assert_eq!(waits, expected);
    }

    #[test]
    fn a_model_is_known_by_its_letters() {
        assert_eq!(squash("Made-Up 5.5 (fast)"), "madeup55fast");
    }
}
