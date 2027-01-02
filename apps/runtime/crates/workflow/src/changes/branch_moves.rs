//! A worktree's move onto the branch its next pull request goes on (ADR-034; packages/runtime/src/workflow/changes/
//! branchMoves.ts). The branch is made off to the side (`aside.rs`), and the folder goes to it in one step of git's once all of
//! it is there: one that conflicts, that git can't sign or that a stop cuts short leaves the folder and its branch as they
//! were. What is kept of it in git is only that the branch is Althar's, until the record has it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use althar_domain::AggregateType;
use althar_kit::background::contained;
use althar_kit::errors::OpenRefusal;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_task;
use serde::{Deserialize, Serialize};

use super::aside::{asides_in, clear_aside_of, lines};
use super::next_branch::no_change;
use super::turns::Listening;
use crate::failed::Failed;

/// Where a folder's next branch is marked as Althar's, by the folder and that branch, from just before it goes there until the
/// record has it: a commit whose words are its [`Move`].
const SWITCHING: &str = "refs/althar/switching/";

/// Where the workspace keeps, by branch, what it last took of a worker (packages/runtime/src/workspace/workers/workerPush.ts).
const FROM_WORKER: &str = "refs/remotes/althar-worker/";

/// A move onto a next pull request's branch, as it is to be recorded. Either runtime takes up what the other marked, so its
/// keys are the TypeScript's.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Move {
    /// The commit the folder's branch is on, which it is read from.
    pub source: String,
    /// The commit the new branch is made at.
    pub made: String,
    /// The worktree's base from then on.
    pub base: Option<String>,
    /// The pull request it follows.
    pub follows: Option<String>,
    /// How many commits it is for.
    pub commits: i64,
    /// The Ship it is for, whose accepted commit it made again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship: Option<Shipped>,
    /// The step of a run it is for, the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<Stepped>,
}

/// What a Ship's accepted commit became on a next pull request's branch: kept on its run with the move, so a retry, or the
/// next launch, sends exactly the same.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Shipped {
    pub run: String,
    pub head: String,
}

/// The same of what a run's step was to send, kept with its attempt.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Stepped {
    pub attempt: String,
    pub head: String,
}

/// A worktree under a move, as its record has it still.
#[derive(Clone)]
pub(super) struct Moving {
    pub project_id: String,
    pub task_id: String,
    pub folder_id: String,
    pub path: PathBuf,
    pub branch: String,
}

fn moving_in(
    connection: &Connection,
    folder_id: &str,
) -> Result<Option<(Moving, String)>, ReadError> {
    first(
        connection,
        "SELECT id, project_id, task_id, path, branch, state FROM folders WHERE id = ?1 AND task_id IS NOT NULL",
        [folder_id],
        |row| {
            let moving = Moving {
                folder_id: row.get(0)?,
                project_id: row.get(1)?,
                task_id: row.get(2)?,
                path: row.get::<_, String>(3)?.into(),
                branch: row.get(4)?,
            };
            Ok((moving, row.get(5)?))
        },
    )
}

impl Listening {
    async fn mark(&self, moving: &Moving, fresh: &str, to: &Move) -> Result<(), Failed> {
        let (git, path) = (&self.git, moving.path.as_path());
        let mut parents = vec![to.made.as_str()];
        parents.extend((to.source != to.made).then_some(to.source.as_str()));
        let tree = format!("{}^{{tree}}", to.made);
        let words = serde_json::to_string(to).unwrap_or_default();
        let mark = git.commit_tree(path, &tree, &parents, &words).await?;
        let named = format!("{SWITCHING}{}/{fresh}", moving.folder_id);
        git.git(path, ["update-ref", &named, &mark]).await?;
        Ok(())
    }

    async fn unmark(&self, moving: &Moving, fresh: &str) {
        let named = format!("{SWITCHING}{}/{fresh}", moving.folder_id);
        let args = ["update-ref", "-d", &named];
        self.git.outcome(&moving.path, args).await;
    }

    /// The branches marked as a folder's next, each with its move.
    async fn marks_of(&self, folder_id: &str, path: &Path) -> Result<Vec<(String, Move)>, Failed> {
        let under = format!("{SWITCHING}{folder_id}/");
        let format = "--format=%(refname) %(contents:subject)";
        let listed = self.git.git(path, ["for-each-ref", format, &under]).await?;
        let marks = listed.lines().filter_map(|line| line.split_once(' '));
        let marks = marks.map(|(mark, said)| {
            let fresh = mark.strip_prefix(&under).unwrap_or_default();
            let to = serde_json::from_str(said).map_err(|error| {
                let of = format!("the move of {folder_id} onto {fresh}");
                ReadError::unreadable(of, error.to_string())
            })?;
            Ok((fresh.to_owned(), to))
        });
        marks.collect()
    }

    async fn tip_of(&self, path: &Path, branch: &str) -> Option<String> {
        let named = format!("refs/heads/{branch}");
        self.git.commit_of(path, &named).await.ok()
    }

    /// Records a worktree as moved onto its next pull request's branch.
    async fn record_moved(&self, moving: &Moving, fresh: &str, to: &Move) -> Result<(), Failed> {
        // What the workspace took of a worker for the old branch is where the worker's later work goes on from on this one.
        let (path, from) = (
            moving.path.as_path(),
            format!("{FROM_WORKER}{}", moving.branch),
        );
        if let Ok(took) = self.git.commit_of(path, &from).await {
            let onto = format!("{FROM_WORKER}{fresh}");
            self.git.outcome(path, ["update-ref", &onto, &took]).await;
        }
        let person = self.instance.person_id.clone();
        let payload = fields! {
            "from" => moving.branch.as_str(),
            "to" => fresh,
            "base" => to.base.clone(),
            "after" => to.follows.clone(),
            "commits" => to.commits,
        };
        let set = set!("folders"; "branch" => fresh.to_owned(), "base_commit" => to.base.clone());
        let (moving, ship, step) = (moving.clone(), to.ship.clone(), to.step.clone());
        let keeping = move |writing: &Writing<'_>| {
            if let Some(Shipped { run, head }) = &ship {
                let at = format!("$.ships.heads.\"{}\"", moving.folder_id);
                writing.run(
                    sql!("UPDATE runs SET parameters = json_set(parameters, ?1, ?2), revision = revision + 1 WHERE id = ?3"),
                    (at, head, run),
                )?;
            }
            if let Some(Stepped { attempt, head }) = &step {
                let at = format!("$.heads.\"{}\"", moving.folder_id);
                writing.run(
                    sql!("UPDATE node_attempts SET input = json_set(input, ?1, ?2), revision = revision + 1 WHERE id = ?3"),
                    (at, head, attempt),
                )?;
            }
            let revision = writing.change(&moving.folder_id, &set)?;
            writing.record(&Fact {
                project_id: Some(&moving.project_id),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &moving.folder_id,
                revision,
                kind: "folder.branched",
                payload,
                actor_id: &person,
                command_id: None,
            })?;
            index_task(writing, &moving.task_id)
        };
        Ok(self.ledger.write(None, keeping).await?)
    }

    /// Lets go of a branch the record isn't to have: the folder goes back to its own. Where something was committed on the new
    /// one already it stays there, marked, and the record has it the next time.
    async fn go_back(&self, moving: &Moving, fresh: &str, to: &Move) -> Result<(), Failed> {
        let (git, path) = (&self.git, moving.path.as_path());
        let alone = self.tip_of(path, fresh).await.as_ref() == Some(&to.made);
        if git.current_branch(path).await.as_deref() == Some(fresh) {
            if !alone {
                return Ok(());
            }
            git.git(path, ["checkout", "-q", &moving.branch]).await?;
        }
        // Not one a folder is on, which git keeps.
        if alone {
            git.outcome(path, ["branch", "-q", "-D", fresh]).await;
        }
        self.unmark(moving, fresh).await;
        Ok(())
    }

    /// Puts a folder on the branch made for its next pull request, in one step of git's, and records it. Only from its own
    /// branch, at the commit the new one was made from: what was committed meanwhile is on neither. Where git won't, as over a
    /// file the person has there, or the record fails, the folder is where it was and the new branch goes.
    pub(super) async fn move_onto(
        &self,
        moving: &Moving,
        fresh: &str,
        to: &Move,
    ) -> Result<(), Failed> {
        let moved = self.switched_onto(moving, fresh, to).await;
        if moved.is_err() {
            // One left marked is taken up at the next try, or as Althar next starts.
            let _ = self.go_back(moving, fresh, to).await;
        }
        moved
    }

    async fn switched_onto(&self, moving: &Moving, fresh: &str, to: &Move) -> Result<(), Failed> {
        let (git, path) = (&self.git, moving.path.as_path());
        self.mark(moving, fresh, to).await?;
        self.on_its_branch(path, &moving.branch).await?;
        self.stands(moving, to).await?;
        git.git(path, ["checkout", "-q", "-b", fresh, &to.made])
            .await?;
        self.stands(moving, to).await?;
        self.record_moved(moving, fresh, to).await?;
        self.unmark(moving, fresh).await;
        Ok(())
    }

    /// Refuses where a folder's branch isn't at the commit its next one was made from any more: its lead is at work.
    async fn stands(&self, moving: &Moving, to: &Move) -> Result<(), Failed> {
        match self.tip_of(&moving.path, &moving.branch).await {
            Some(tip) if tip == to.source => Ok(()),
            _ => Err(no_change(OpenRefusal::Working, Vec::new())),
        }
    }

    /// Takes up a move of a folder's that a stop cut short: on its new branch, all that was left of it is the record, which has
    /// it now, whatever was done there since; on its own still, it never moved, and the new branch goes. On any other it waits
    /// until the folder is back on one of the two.
    async fn take_up(&self, folder_id: &str) -> Result<(), Failed> {
        let folder = folder_id.to_owned();
        let read = self.read(move |connection| moving_in(connection, &folder));
        let Some((moving, state)) = read.await? else {
            return Ok(());
        };
        if !moving.path.exists() {
            return Ok(());
        }
        let path = moving.path.as_path();
        for (fresh, to) in self.marks_of(folder_id, path).await? {
            // Recorded already, or its folder another change's since: the mark alone is left.
            if fresh == moving.branch || state != "ready" {
                self.unmark(&moving, &fresh).await;
                continue;
            }
            let on = self.git.current_branch(path).await;
            if on.as_deref() == Some(moving.branch.as_str()) {
                self.go_back(&moving, &fresh, &to).await?;
            } else if on.as_deref() == Some(fresh.as_str()) {
                // Where its own branch went on since, with commits the new one hasn't, the new one is a branch like any other.
                if self.stands(&moving, &to).await.is_ok() {
                    self.record_moved(&moving, &fresh, &to).await?;
                    self.unmark(&moving, &fresh).await;
                    return Ok(());
                }
                self.unmark(&moving, &fresh).await;
            }
        }
        Ok(())
    }

    pub(super) async fn worktrees_of(
        &self,
        task_id: &str,
    ) -> Result<Vec<(String, PathBuf, String)>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            rows(
                connection,
                "SELECT id, path, branch FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'write'
                   AND state = 'ready' AND branched_at IS NOT NULL ORDER BY created_at, rowid",
                [task, device],
                |row| Ok((row.get(0)?, row.get::<_, String>(1)?.into(), row.get(2)?)),
            )
        });
        Ok(read.await?)
    }

    /// Takes up each move of a task's that a stop cut short, before anything of it is counted, sent or followed.
    pub(super) async fn take_up_in(&self, task_id: &str) -> Result<(), Failed> {
        for (folder_id, _, _) in self.worktrees_of(task_id).await? {
            self.take_up(&folder_id).await?;
        }
        Ok(())
    }

    /// Refuses a task a folder of which is on another branch than its change's: what is there isn't the change's to count.
    pub(super) async fn on_its_branches(&self, task_id: &str) -> Result<(), Failed> {
        for (_, path, branch) in self.worktrees_of(task_id).await? {
            self.on_its_branch(&path, &branch).await?;
        }
        Ok(())
    }

    async fn moving_of(&self, folder_id: &str) -> Result<Option<String>, ReadError> {
        let folder = folder_id.to_owned();
        let sql =
            "SELECT task_id FROM folders WHERE id = ?1 AND state = 'ready' AND task_id IS NOT NULL";
        self.read(move |connection| first(connection, sql, [folder], |row| row.get(0)))
            .await
    }

    /// What is marked under `prefix` in the repositories here, by the rest of each mark's name.
    pub(super) async fn marked_under(&self, prefix: &str) -> Result<HashSet<String>, Failed> {
        let mut marked = HashSet::new();
        for clone in self.clones().await? {
            let marks = ["for-each-ref", "--format=%(refname)", prefix];
            let marks = lines(&self.git.outcome(&clone, marks).await.stdout);
            let marks = marks.iter().filter_map(|mark| mark.strip_prefix(prefix));
            marked.extend(marks.map(str::to_owned));
        }
        Ok(marked)
    }

    /// The repositories on this computer, those that are there.
    async fn clones(&self) -> Result<Vec<PathBuf>, ReadError> {
        let device = self.instance.device_id.clone();
        let clones = self.read(move |connection| {
            let sql = "SELECT DISTINCT path FROM repository_locations WHERE device_id = ?1 AND state = 'ready'";
            rows(connection, sql, [device], |row| row.get::<_, String>(0))
        });
        let clones = clones.await?.into_iter().map(PathBuf::from);
        Ok(clones.filter(|clone| clone.exists()).collect())
    }

    /// The worktrees a move was under way in as Althar stopped, each with its task and its clone: a clone's worktrees share its
    /// marks. What is left of one whose folder the record has no more, or as gone, goes at once: its mark, and what was being
    /// made off to the side. The others' goes with their task's lock held, as a press may be making its next one there by now.
    async fn still_moving(&self) -> Result<HashMap<String, (String, PathBuf)>, Failed> {
        let (git, mut moving) = (&self.git, HashMap::new());
        for clone in self.clones().await? {
            let marks = ["for-each-ref", "--format=%(refname)", SWITCHING];
            for mark in lines(&git.outcome(&clone, marks).await.stdout) {
                let named = mark.strip_prefix(SWITCHING).unwrap_or_default();
                let folder = named.split('/').next().unwrap_or_default().to_owned();
                match self.moving_of(&folder).await? {
                    Some(task) => drop(moving.insert(folder, (task, clone.clone()))),
                    None => drop(git.outcome(&clone, ["update-ref", "-d", &mark]).await),
                }
            }
            for folder in asides_in(git, &clone).await {
                match self.moving_of(&folder).await? {
                    Some(task) => drop(moving.insert(folder, (task, clone.clone()))),
                    None => clear_aside_of(git, &clone, &folder).await,
                }
            }
        }
        Ok(moving)
    }

    /// As Althar starts: each move a stop left unrecorded is taken up, one that can't be leaving the rest.
    pub(super) async fn take_all_up(&self) {
        let moving = match self.still_moving().await {
            Ok(moving) => moving,
            Err(error) => {
                tracing::warn!(place = "Changes.sweep", %error, "Could not read which worktrees were moving to another branch as Althar stopped");
                return;
            }
        };
        for (folder_id, (task_id, clone)) in moving {
            let taking = Box::pin(async {
                clear_aside_of(&self.git, &clone, &folder_id).await;
                self.take_up(&folder_id).await
            });
            let took = contained(self.locks.with_lock(&task_id, taking)).await;
            if let Some(Err(error)) = took {
                tracing::warn!(place = "Changes.sweep", %error, "Could not finish a worktree’s move to its next pull request’s branch");
            }
        }
    }
}
