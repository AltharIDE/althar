//! The worktrees a Ship is of, and where each stood when its last review read it (`worktreesOf`, `reviewMarksOf`,
//! `onBranchAs`, `rewrittenAs`, packages/runtime/src/workflow/runs/runShipping.ts).

use std::path::{Path, PathBuf};

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use crate::changes::Changes;
use crate::changes::aside::lines;
use crate::changes::ship::pressing::texts;
use crate::changes::shipping::Heads;
use crate::changes::turns::Listening;
use crate::failed::Failed;

/// One of a task's worktrees here.
pub(in crate::changes) struct Worktree {
    id: String,
    pub path: PathBuf,
    base: Option<String>,
    /// The copy its last review read.
    read: Option<String>,
    /// What each move of its branch onto another made its commits again as, the oldest move first.
    moves: Vec<Vec<(String, String)>>,
}

/// What a folder was at as the person pressed: that commit as it is on its branch now, and whether nothing was committed since.
pub(super) struct AtPress {
    folder: String,
    head: String,
    is_last: bool,
}

/// The commits a move made again, each by the one it was.
fn rewritten(kept: &str) -> Vec<(String, String)> {
    let kept = Json::parse(kept).unwrap_or(Json::Null);
    let all = kept.fields().unwrap_or_default().iter();
    let of = |(old, new): &(String, Json)| match new {
        Json::Text(new) => Some((old.clone(), new.clone())),
        _ => None,
    };
    all.filter_map(of).collect()
}

fn worktrees_in(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Worktree>, ReadError> {
    // A change back from prototyping is read whole, from where it started: no review from before it stepped back counts.
    let since: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(parameters, '$.reviewsFrom') AS since FROM task_plans
            WHERE task_id = ?1 AND state IN ('proposed', 'accepted') ORDER BY proposed_at DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let since = since.flatten();
    // Each change's own: a change whose folder another took (away) has none, and a pull request the task reviews isn't its work.
    let mut worktrees = rows(
        connection,
        "SELECT w.id, w.path, coalesce(w.base_commit, w.base_ref) AS base
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.state <> 'away' AND w.reviewing IS NULL
            ORDER BY b.created_at, b.rowid, w.created_at, w.rowid",
        [task_id, device_id],
        |row| {
            Ok(Worktree {
                id: row.get(0)?,
                path: row.get::<_, String>(1)?.into(),
                base: row.get(2)?,
                read: None,
                moves: Vec::new(),
            })
        },
    )?;
    for worktree in &mut worktrees {
        // A review stopped before it read anything read nothing.
        worktree.read = first(
            connection,
            "SELECT s.commit_sha FROM folder_snapshots s JOIN node_attempts a ON a.id = s.node_attempt_id
              JOIN nodes n ON n.id = a.node_id
              WHERE s.folder_id = ?1 AND n.node_key = 'review' AND s.commit_sha IS NOT NULL
                AND a.state NOT IN ('cancelled', 'failed') AND (?2 IS NULL OR s.taken_at > ?2)
              ORDER BY s.taken_at DESC, s.rowid DESC LIMIT 1",
            (&worktree.id, &since),
            |row| row.get(0),
        )?;
        let moves: Vec<String> = rows(
            connection,
            "SELECT json_extract(payload, '$.rewritten') AS rewritten FROM record_events
            WHERE aggregate_type = 'folder' AND aggregate_id = ?1 AND type = 'folder.toward_set'
              AND json_extract(payload, '$.rewritten') IS NOT NULL
            ORDER BY rowid",
            [&worktree.id],
            |row| row.get(0),
        )?;
        worktree.moves = moves.iter().map(|kept| rewritten(kept)).collect();
    }
    Ok(worktrees)
}

impl Listening {
    pub(in crate::changes) async fn worktrees(
        &self,
        task_id: &str,
    ) -> Result<Vec<Worktree>, ReadError> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| worktrees_in(connection, &device, &task));
        read.await
    }

    /// The commit each of the task's worktrees is on now, of `only` where one change ships: what a Ship is admitted at.
    pub(super) async fn ship_heads(
        &self,
        task_id: &str,
        only: Option<&[String]>,
    ) -> Result<Heads, Failed> {
        let mut heads = Vec::new();
        for worktree in self.worktrees(task_id).await? {
            if only.is_none_or(|only| only.contains(&worktree.id)) {
                let head = self.git.commit_of(&worktree.path, "HEAD").await?;
                heads.push((worktree.id, head));
            }
        }
        Ok(heads)
    }

    /// What each of the task's worktrees is at as the person presses, read before the press waits for its turn, behind a look whose
    /// host is slow to answer: what is committed meanwhile is for their next. One that can't be read says so once it is the
    /// press's turn. None for a task whose lead works on a worker: its work comes back here only once the press asks for it.
    pub(super) async fn heads_at_press(&self, task_id: &str) -> Result<Heads, Failed> {
        if self.work_back.worker_of(task_id).await?.is_some() {
            return Ok(Heads::new());
        }
        self.heads_here(task_id).await
    }

    /// What each of the task's worktrees here is at; none of one that can't be read.
    async fn heads_here(&self, task_id: &str) -> Result<Heads, Failed> {
        let mut heads = Heads::new();
        for worktree in self.worktrees(task_id).await? {
            if let Ok(head) = self.git.commit_of(&worktree.path, "HEAD").await {
                heads.push((worktree.id, head));
            }
        }
        Ok(heads)
    }

    /// Those, once it is the press's turn. One written again since isn't what they pressed on: they look again.
    pub(super) async fn at_press(
        &self,
        task_id: &str,
        pressed: &Heads,
    ) -> Result<Vec<AtPress>, Failed> {
        let mut at = Vec::new();
        for worktree in self.worktrees(task_id).await? {
            let its = pressed.iter().find(|(folder, _)| *folder == worktree.id);
            let Some((_, head)) = its else {
                continue;
            };
            let now = self.git.commit_of(&worktree.path, "HEAD").await?;
            let head = self.still_on(&worktree.path, head).await?;
            at.push(AtPress {
                is_last: head == now,
                folder: worktree.id,
                head,
            });
        }
        Ok(at)
    }

    /// `heads`, none past what the person pressed on. A move of Althar's own onto another branch since made that commit again:
    /// where it was the last, the branch as it is now is what they pressed on.
    pub(super) async fn up_to_press(
        &self,
        task_id: &str,
        at: &[AtPress],
        mut heads: Heads,
    ) -> Result<Heads, Failed> {
        for worktree in self.worktrees(task_id).await? {
            let its = at.iter().find(|at| at.folder == worktree.id);
            let head = heads.iter_mut().find(|(folder, _)| *folder == worktree.id);
            let (Some(at), Some((_, head))) = (its, head) else {
                continue;
            };
            match self.still_on(&worktree.path, &at.head).await {
                Ok(pressed) => *head = pressed,
                Err(_) if at.is_last => {}
                Err(moved) => return Err(moved),
            }
        }
        Ok(heads)
    }

    /// Each commit a Ship is to send, once the copies its last review read are the commits that hold what they had: never the
    /// branch as it is by then.
    pub(super) async fn reviewed_heads(
        &self,
        task_id: &str,
        (heads, snapshots): (Heads, &[(String, String)]),
    ) -> Result<Heads, Failed> {
        let mut heads = heads;
        for worktree in self.worktrees(task_id).await? {
            let its = snapshots.iter().find(|(folder, _)| *folder == worktree.id);
            let Some((_, snapshot)) = its else {
                continue;
            };
            let end = self.git.commit_of(&worktree.path, "HEAD").await?;
            let head = self.reviewed_commit(&worktree.path, snapshot, &end).await;
            let Some(head) = head else {
                let why = "The reviewed files have no matching commit on the task branch. Commit that reviewed work before retrying Ship.";
                return Err(Failed::Refused(why.into()));
            };
            match heads.iter_mut().find(|(folder, _)| *folder == worktree.id) {
                Some((_, at)) => *at = head,
                None => heads.push((worktree.id, head)),
            }
        }
        Ok(heads)
    }

    /// Where each of the task's worktrees stood when its last review read it, by path: the branch's commit under the copy that
    /// review read. One never reviewed, or whose branch no longer has that commit, from where it started, so all of it is read.
    /// Only of `only`, where one change ships.
    pub(super) async fn review_marks(
        &self,
        task_id: &str,
        only: Option<&[String]>,
    ) -> Result<Heads, Failed> {
        let mut marks: Heads = Vec::new();
        for worktree in self.worktrees(task_id).await? {
            if only.is_some_and(|only| !only.contains(&worktree.id)) {
                continue;
            }
            let mut read = None;
            if let Some(snapshot) = &worktree.read {
                read = self.on_branch_as(&worktree, snapshot).await;
                if read.is_none() {
                    read = self.rewritten_as(&worktree, snapshot).await;
                }
            }
            if let Some(from) = read.or(worktree.base) {
                let path = worktree.path.to_string_lossy().into_owned();
                match marks.iter_mut().find(|(at, _)| *at == path) {
                    Some((_, at)) => *at = from,
                    None => marks.push((path, from)),
                }
            }
        }
        Ok(marks)
    }

    async fn tree_of(&self, path: &Path, commit: &str) -> Option<String> {
        let tree = format!("{commit}^{{tree}}");
        self.git.git(path, ["rev-parse", &tree]).await.ok()
    }

    /// The newest commit on the branch here that holds what a review's copy read, by its tree: its own parent where the branch
    /// still has it, or the one that pushing it, or a rebase, made of it. None where the review read what wasn't committed since.
    async fn on_branch_as(&self, worktree: &Worktree, snapshot: &str) -> Option<String> {
        let path = worktree.path.as_path();
        let tree = self.tree_of(path, snapshot).await?;
        let range = match &worktree.base {
            None => "HEAD".to_owned(),
            Some(base) => format!("{base}..HEAD"),
        };
        let listed = ["log", "--format=%H %T", &range];
        let listed = self.git.git(path, listed).await.ok()?;
        let listed = lines(&listed);
        let its = listed.iter().filter_map(|line| line.split_once(' '));
        let mut its = its.filter(|(_, other)| *other == tree);
        its.next().map(|(commit, _)| commit.to_owned())
    }

    /// Where what a review read went when its branch was moved onto another to work toward: the commit it matched, by its tree,
    /// made again, as each move kept it, where the branch has that one.
    async fn rewritten_as(&self, worktree: &Worktree, snapshot: &str) -> Option<String> {
        if worktree.moves.is_empty() {
            return None;
        }
        let path = worktree.path.as_path();
        let tree = self.tree_of(path, snapshot).await?;
        let mut at: Option<String> = None;
        for rewritten in &worktree.moves {
            if let Some(was) = &at {
                let now = rewritten.iter().find(|(old, _)| old == was);
                at = now.map(|(_, new)| new.clone());
                continue;
            }
            for (old, new) in rewritten {
                if self.tree_of(path, old).await.as_ref() == Some(&tree) {
                    at = Some(new.clone());
                }
            }
        }
        let at = at?;
        self.git.on_head(path, &at).await.then_some(at)
    }
}

/// Where Althar keeps, by worktree, the commit it was on when the task's last run ended.
const RESTED: &str = "refs/althar/rested/";

impl Changes {
    /// Keeps where each of a task's worktrees is, as a run of it ends ([`Listening::rest`]).
    pub(crate) async fn rests(&self, task_id: &str) {
        self.0.listening.rest(task_id).await;
    }

    /// Where each of a task's worktrees is, by its id, as a turn begins; none of one that can't be read.
    pub(crate) async fn heads_now(&self, task_id: &str) -> Result<Json, Failed> {
        Ok(texts(&self.0.listening.heads_here(task_id).await?))
    }
}

impl Listening {
    /// Keeps where each of the task's worktrees is as a run of it ends, so a round its lead's report opens later knows what came
    /// after. Nothing, where git can't say.
    pub(super) async fn rest(&self, task_id: &str) {
        for worktree in self.worktrees(task_id).await.unwrap_or_default() {
            let at = format!("{RESTED}{}", worktree.id);
            if let Err(error) = self
                .git
                .git(&worktree.path, ["update-ref", &at, "HEAD"])
                .await
            {
                tracing::debug!(%error, "Could not keep where a task's worktree rested");
            }
        }
    }

    /// Whether any of a task's worktrees is at another commit than it was once the task's last run of work was over (ADR-034).
    /// What it hadn't committed counts as there already.
    pub(in crate::changes) async fn made_since_rest(
        &self,
        task_id: &str,
    ) -> Result<bool, ReadError> {
        for worktree in self.worktrees(task_id).await? {
            let head = self.git.commit_of(&worktree.path, "HEAD").await;
            if head.unwrap_or_default() != self.rested(&worktree).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Where a worktree stood once its task's last run of work was over: the nearest its head of where it was as that run ended
    /// ([`Self::rest`]), what its pull request was last sent, and what its last review read. Where none of them is on its
    /// branch, as for a run that ended before Althar kept that, where its branch started: everything counts as new, so nothing
    /// goes unreviewed.
    async fn rested(&self, worktree: &Worktree) -> Result<String, ReadError> {
        let id = worktree.id.clone();
        let known = self.read(move |connection| {
            let known = "SELECT (SELECT head_commit FROM repository_changes WHERE folder_id = ?1 AND head_commit IS NOT NULL
                  ORDER BY updated_at DESC, rowid DESC LIMIT 1) AS sent,
                (SELECT commit_sha FROM folder_snapshots WHERE folder_id = ?1
                  ORDER BY taken_at DESC, rowid DESC LIMIT 1) AS reviewed";
            first(connection, known, [&id], |row| {
                Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?))
            })
        });
        let (sent, reviewed) = known.await?.unwrap_or_default();
        let kept = Some(format!("{RESTED}{}", worktree.id));
        let candidates = [kept, sent, reviewed.map(|reviewed| format!("{reviewed}^"))];
        let mut nearest: Option<(String, u64)> = None;
        for candidate in candidates.into_iter().flatten() {
            let commit = self.git.commit_of(&worktree.path, &candidate).await;
            let Ok(commit) = commit.map(|commit| commit.to_string()) else {
                continue;
            };
            if !self.git.on_head(&worktree.path, &commit).await {
                continue;
            }
            let after = self
                .git
                .commits_ahead(&worktree.path, &commit, "HEAD")
                .await;
            let after = after.unwrap_or(u64::MAX);
            if nearest.as_ref().is_none_or(|(_, least)| after < *least) {
                nearest = Some((commit, after));
            }
        }
        let started = || worktree.base.clone().unwrap_or_default();
        Ok(nearest.map_or_else(started, |(commit, _)| commit))
    }
}
