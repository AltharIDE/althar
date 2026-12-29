//! A worktree's move onto the branch its next pull request goes on (ADR-034; packages/runtime/src/workflow/changes/
//! branchMoves.ts): the commits picked there, and what is kept of the move in git until the record has it, so one cut short
//! between the two is taken up where it stopped.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use althar_domain::AggregateType;
use althar_git::environment::Variables;
use althar_kit::background::contained;
use althar_kit::errors::OpenRefusal;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::worktrees::checkouts::Midway;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ReadError, content};
use serde::{Deserialize, Serialize};

use super::next_branch::no_change;
use super::turns::Listening;
use crate::failed::Failed;

/// Where a move is marked while it is made, by its worktree and the branch it goes to: a commit whose words are its [`Move`].
const MOVING: &str = "refs/althar/moving/";

/// Where the workspace keeps, by branch, what it last took of a worker (packages/runtime/src/workspace/workers/workerPush.ts).
const FROM_WORKER: &str = "refs/remotes/althar-worker/";

/// What stands between a commit's id and what it is known by, and after each.
const FIELD: char = '\u{1f}';
const ENTRY: char = '\u{1e}';

/// A move onto a next pull request's branch: what to record of it, and which commits it takes. Either runtime takes up what
/// the other marked, so its keys are the TypeScript's.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Move {
    /// The commit the branch starts from.
    pub started: String,
    /// The commits after it on the old branch go on the new one.
    pub after: String,
    /// The worktree's base from then on.
    pub base: Option<String>,
    /// The pull request it follows.
    pub follows: Option<String>,
    /// How many commits it is for.
    pub commits: i64,
}

/// A worktree under a move, as its record has it still.
#[derive(Clone)]
pub(super) struct Moving {
    pub project_id: String,
    pub task_id: String,
    pub thread_id: String,
    pub folder_id: String,
    pub path: PathBuf,
    pub branch: String,
}

/// What is left of a worktree's moves once they are taken up.
pub(super) enum Left {
    Nothing,
    /// For its lead to finish something first.
    Working,
    /// The files what is still to pick conflicts in, its worktree on the new branch.
    Conflicts(Vec<String>),
}

/// When a move that didn't go through is taken up: just then, or at a later try or launch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum When {
    Now,
    Later,
}

pub(super) fn lines(said: &str) -> Vec<String> {
    let lines = said.split('\n').filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

fn moving_in(
    connection: &Connection,
    folder_id: &str,
) -> Result<Option<(Moving, String)>, ReadError> {
    first(
        connection,
        "SELECT w.id AS folder_id, w.project_id, w.task_id, t.id AS thread_id, w.path, w.branch, w.state
            FROM folders w JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task' WHERE w.id = ?1",
        [folder_id],
        |row| {
            let moving = Moving {
                folder_id: row.get(0)?,
                project_id: row.get(1)?,
                task_id: row.get(2)?,
                thread_id: row.get(3)?,
                path: row.get::<_, String>(4)?.into(),
                branch: row.get(5)?,
            };
            Ok((moving, row.get(6)?))
        },
    )
}

impl Listening {
    /// Who what Althar commits in a worktree is written as: the person, as their own git commits, or Althar where git would
    /// write no one or a test, which is said in the task's thread.
    pub(super) async fn committer_in(&self, path: &Path, to: &At) -> Result<Variables, Failed> {
        let git = &self.git;
        let who = git.committer_identity(path, git.environment()).await;
        if let Some(warning) = who.warning {
            let to = to.clone();
            let saying = move |writing: &Writing<'_>| {
                let content = content!(Notice;
                    "source" => "runtime",
                    "severity" => "warning",
                    "title" => warning,
                    "description" => None::<String>,
                );
                add_item(writing, &to, &content).map(|_| ())
            };
            self.ledger.write(None, saying).await?;
        }
        Ok(who.env)
    }

    /// Cherry-picks commits onto the worktree's HEAD, written as `who`, one by one: one whose change is there already is left
    /// out. The files they conflict in, with nothing picked left half done; none once all are on it. One git couldn't commit, as
    /// where the person's signing key is locked, fails in git's words: it is on the branch or it is said, never lost.
    pub(super) async fn pick_onto(
        &self,
        path: &Path,
        commits: &[String],
        who: &Variables,
    ) -> Result<Option<Vec<String>>, Failed> {
        let git = &self.git;
        for commit in commits {
            let picking = ["cherry-pick", commit];
            let Err(failed) = git.git_with(who.clone(), path, picking).await else {
                continue;
            };
            let unmerged = ["diff", "--name-only", "--diff-filter=U"];
            let conflicted = lines(&git.outcome(path, unmerged).await.stdout);
            if conflicted.is_empty() && self.picked_nothing(path).await {
                // Picked with nothing of it left to commit: its change is there already. Anything it still holds isn't.
                let skip = ["cherry-pick", "--skip"];
                if git.outcome_with(who.clone(), path, skip).await.is_ok() {
                    continue;
                }
            }
            git.outcome(path, ["cherry-pick", "--abort"]).await;
            if conflicted.is_empty() {
                return Err(failed.into());
            }
            return Ok(Some(conflicted));
        }
        Ok(None)
    }

    /// Whether a pick under way has nothing to commit.
    async fn picked_nothing(&self, path: &Path) -> bool {
        let picking = ["rev-parse", "--verify", "-q", "CHERRY_PICK_HEAD"];
        let held = [
            "diff",
            "--cached",
            "--quiet",
            "--ignore-submodules=none",
            "HEAD",
        ];
        self.git.outcome(path, picking).await.is_ok() && self.git.outcome(path, held).await.is_ok()
    }

    /// Marks a move about to be made: its branch isn't there yet, and what it takes and starts from is held by the mark.
    pub(super) async fn mark_move(
        &self,
        moving: &Moving,
        fresh: &str,
        source: &str,
        to: &Move,
    ) -> Result<(), Failed> {
        let (git, path) = (&self.git, moving.path.as_path());
        let mut parents = vec![to.started.as_str()];
        parents.extend((source != to.started).then_some(source));
        let tree = format!("{}^{{tree}}", to.started);
        let words = serde_json::to_string(to).unwrap_or_default();
        let mark = git.commit_tree(path, &tree, &parents, &words).await?;
        let named = format!("{MOVING}{}/{fresh}", moving.folder_id);
        git.git(path, ["update-ref", &named, &mark]).await?;
        Ok(())
    }

    pub(super) async fn unmark_move(&self, moving: &Moving, fresh: &str) {
        let named = format!("{MOVING}{}/{fresh}", moving.folder_id);
        let args = ["update-ref", "-d", &named];
        self.git.outcome(&moving.path, args).await;
    }

    /// The moves marked in a worktree, each by the branch it goes to, with its words.
    async fn marks_of(
        &self,
        folder_id: &str,
        path: &Path,
    ) -> Result<Vec<(String, String)>, Failed> {
        let marked = format!("{MOVING}{folder_id}/");
        let args = [
            "for-each-ref",
            "--format=%(refname) %(contents:subject)",
            &marked,
        ];
        let listed = self.git.git(path, args).await?;
        let marks = listed.lines().filter_map(|line| line.split_once(' '));
        let marks = marks.map(|(mark, said)| {
            let fresh = mark.strip_prefix(&marked).unwrap_or_default();
            (fresh.to_owned(), said.to_owned())
        });
        Ok(marks.collect())
    }

    /// Records a worktree as moved onto its next pull request's branch.
    pub(super) async fn record_moved(
        &self,
        moving: &Moving,
        fresh: &str,
        to: &Move,
    ) -> Result<(), Failed> {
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
        let moving = moving.clone();
        let keeping = move |writing: &Writing<'_>| {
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

    /// Commits by who wrote them, when and their words, which a pick keeps however its change came out: each with its id.
    async fn named(&self, path: &Path, range: &[&str]) -> Result<Vec<(String, String)>, Failed> {
        let format = "--format=%H%x1f%an%x1f%ae%x1f%at%x1f%B%x1e";
        let args = ["log", "--no-merges", format];
        let args = args.into_iter().chain(range.iter().copied());
        let listed = self.git.git(path, args).await?;
        let entries = listed.split(ENTRY).map(str::trim);
        let entries = entries.filter_map(|entry| entry.split_once(FIELD));
        let entries = entries.map(|(commit, name)| (commit.to_owned(), name.trim().to_owned()));
        Ok(entries.collect())
    }

    /// Whether all a new branch has beside where it started is what the move picked: each commit on the old branch too, by its
    /// change, and none a merge. Then going back to the old one loses nothing. Just after it was picked, one whose change came
    /// out otherwise beside what is there is known by its name; later, it may be one its lead amended.
    async fn is_picked_alone(
        &self,
        moving: &Moving,
        tip: &str,
        to: &Move,
        when: When,
    ) -> Result<bool, Failed> {
        let (git, path) = (&self.git, moving.path.as_path());
        let since = format!("{}..{tip}", to.started);
        let merges = ["rev-list", "--merges", "-n", "1", &since];
        if !git.git(path, merges).await?.is_empty() {
            return Ok(false);
        }
        let both = format!("refs/heads/{}...{tip}", moving.branch);
        let not = format!("^{}", to.started);
        let others = ["rev-list", "--right-only", "--cherry-pick", &both, &not];
        let others = lines(&git.git(path, others).await?);
        if others.is_empty() || when == When::Later {
            return Ok(others.is_empty());
        }
        let took = format!("{}..refs/heads/{}", to.after, moving.branch);
        let took = self.named(path, &[&took]).await?.into_iter();
        let took: HashSet<String> = took.map(|(_, name)| name).collect();
        let others: Vec<&str> = others.iter().map(String::as_str).collect();
        let range = [&["--no-walk"], others.as_slice()].concat();
        let others = self.named(path, &range).await?;
        Ok(others.iter().all(|(_, name)| took.contains(name)))
    }

    /// What of the old branch a new one is still to have, oldest first: neither there by its change, nor picked and changed
    /// there since.
    async fn still_to_pick(
        &self,
        moving: &Moving,
        tip: &str,
        to: &Move,
    ) -> Result<Vec<String>, Failed> {
        let path = moving.path.as_path();
        let both = format!("refs/heads/{}...{tip}", moving.branch);
        let not = format!("^{}", to.after);
        let left = [
            "rev-list",
            "--reverse",
            "--no-merges",
            "--left-only",
            "--cherry-pick",
            &both,
            &not,
        ];
        let mut left = lines(&self.git.git(path, left).await?);
        if left.is_empty() {
            return Ok(left);
        }
        let since = format!("{}..{tip}", to.started);
        let picked = self.named(path, &[&since]).await?.into_iter();
        let picked: HashSet<String> = picked.map(|(_, name)| name).collect();
        let range: Vec<&str> = (std::iter::once("--no-walk"))
            .chain(left.iter().map(String::as_str))
            .collect();
        let names: HashMap<String, String> = self.named(path, &range).await?.into_iter().collect();
        left.retain(|commit| !names.get(commit).is_some_and(|name| picked.contains(name)));
        Ok(left)
    }

    /// Takes up the moves cut short in a worktree between git's switch and the record of it. Where the new branch has nothing
    /// but what the move picked, the worktree goes back to the branch the record has and the new one goes, for the next try to
    /// make again. Where anything was committed there since, or merged into it, the move is finished: what it hadn't picked yet
    /// follows, and the record says the new branch. Where that conflicts it stays marked, on the new branch, and so does one on
    /// neither branch, or with a step of git's under way that isn't the move's.
    pub(super) async fn take_up(&self, folder_id: &str, when: When) -> Result<Left, Failed> {
        let folder = folder_id.to_owned();
        let read = self.read(move |connection| moving_in(connection, &folder));
        let Some((moving, state)) = read.await? else {
            return Ok(Left::Nothing);
        };
        if !moving.path.exists() {
            return Ok(Left::Nothing);
        }
        let (git, path) = (&self.git, moving.path.as_path());
        let branch = moving.branch.as_str();
        for (fresh, said) in self.marks_of(folder_id, path).await? {
            // Recorded already, never made, or its folder another change's since, as its lead's own branch is: the mark alone is
            // left.
            if fresh == branch || state != "ready" || !git.branch_exists(path, &fresh).await {
                self.unmark_move(&moving, &fresh).await;
                continue;
            }
            let to: Move = serde_json::from_str(&said).map_err(|error| {
                let of = format!("the move of {folder_id} onto {fresh}");
                ReadError::unreadable(of, error.to_string())
            })?;
            let on = git.current_branch(path).await;
            let on_fresh = on.as_deref() == Some(fresh.as_str());
            if !on_fresh && on.as_deref() != Some(branch) {
                return Ok(Left::Working);
            }
            if let Some(midway) = self.midway_of(path).await? {
                // The move's own takes from the old branch; any other is someone's work.
                let from = format!("refs/heads/{branch}");
                let own = ["merge-base", "--is-ancestor", "CHERRY_PICK_HEAD", &from];
                let picking = midway == Midway::CherryPick && on_fresh;
                if !picking || !git.outcome(path, own).await.is_ok() {
                    return Ok(Left::Working);
                }
                git.git(path, ["cherry-pick", "--abort"]).await?;
            }
            let there = format!("refs/heads/{fresh}");
            let tip = git.commit_of(path, &there).await?;
            if self.is_picked_alone(&moving, &tip, &to, when).await? {
                if on_fresh {
                    git.git(path, ["checkout", "-q", branch]).await?;
                }
                // Only as it was read: a commit made on it meanwhile keeps it, and the move is finished the next time.
                git.git(path, ["update-ref", "-d", &there, &tip]).await?;
                self.unmark_move(&moving, &fresh).await;
                continue;
            }
            if !on_fresh {
                git.git(path, ["checkout", "-q", &fresh]).await?;
            }
            let rest = self.still_to_pick(&moving, &tip, &to).await?;
            if !rest.is_empty() {
                let at = At::of(&moving.project_id, &moving.thread_id);
                let who = self.committer_in(path, &at).await?;
                if let Some(conflicted) = self.pick_onto(path, &rest, &who).await? {
                    return Ok(Left::Conflicts(conflicted));
                }
            }
            self.record_moved(&moving, &fresh, &to).await?;
            self.unmark_move(&moving, &fresh).await;
            return Ok(Left::Nothing);
        }
        Ok(Left::Nothing)
    }

    /// Takes up what a move onto a next pull request's branch left half done in the task's worktrees, before anything of it is
    /// counted or sent: the branch the record has isn't where its work is. With an agent at work there it waits for that.
    pub(super) async fn none_moving(&self, task_id: &str, at_work: bool) -> Result<(), Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let folders = self.read(move |connection| {
            rows(
                connection,
                "SELECT id, path FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'write' AND branched_at IS NOT NULL
                   ORDER BY created_at, rowid",
                [task, device],
                |row| Ok((row.get::<_, String>(0)?, PathBuf::from(row.get::<_, String>(1)?))),
            )
        });
        for (folder_id, path) in folders.await? {
            if !path.exists() || self.marks_of(&folder_id, &path).await?.is_empty() {
                continue;
            }
            if at_work {
                return Err(no_change(OpenRefusal::Working, Vec::new()));
            }
            match self.take_up(&folder_id, When::Later).await? {
                Left::Nothing => {}
                Left::Working => return Err(no_change(OpenRefusal::Working, Vec::new())),
                Left::Conflicts(files) => return Err(no_change(OpenRefusal::Conflicts, files)),
            }
        }
        Ok(())
    }

    /// The worktrees a move was under way in as Althar stopped, each with its task: a clone's worktrees share its marks.
    async fn still_moving(&self) -> Result<Vec<(String, String)>, Failed> {
        let device = self.instance.device_id.clone();
        let clones = self.read(move |connection| {
            let sql = "SELECT DISTINCT path FROM repository_locations WHERE device_id = ?1 AND state = 'ready'";
            rows(connection, sql, [device], |row| row.get::<_, String>(0))
        });
        let mut marked = HashSet::new();
        for path in clones.await? {
            let args = ["for-each-ref", "--format=%(refname)", MOVING];
            let marks = self.git.outcome(Path::new(&path), args).await;
            let folders = marks.stdout.lines().filter_map(|mark| {
                let (folder, _) = mark.strip_prefix(MOVING)?.split_once('/')?;
                Some(folder.to_owned())
            });
            marked.extend(folders);
        }
        let read = self.read(move |connection| {
            let task = "SELECT task_id FROM folders WHERE id = ?1 AND task_id IS NOT NULL";
            let found = marked.into_iter().filter_map(|folder| {
                let task = first(connection, task, [&folder], |row| row.get(0));
                task.transpose().map(|task| Ok((folder, task?)))
            });
            found.collect::<Result<Vec<_>, ReadError>>()
        });
        Ok(read.await?)
    }

    /// As Althar starts: each move a stop left unrecorded is taken up, one that can't be leaving the rest.
    pub(super) async fn take_all_up(&self) {
        let moving = match self.still_moving().await {
            Ok(moving) => moving,
            Err(error) => {
                tracing::warn!(%error, "Could not read which worktrees were moving to another branch as Althar stopped");
                return;
            }
        };
        for (folder_id, task_id) in moving {
            let taking = Box::pin(self.take_up(&folder_id, When::Later));
            let took = contained(self.locks.with_lock(&task_id, taking)).await;
            if let Some(Err(error)) = took {
                tracing::warn!(%error, "Could not finish a worktree’s move to its next pull request’s branch");
            }
        }
    }
}
