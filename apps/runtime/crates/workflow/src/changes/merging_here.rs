//! Merging a task's work here, where it has no pull request (`mergeHere`, `repositoriesHere`, packages/runtime/src/workflow/
//! changes/changeHost.ts): into each repository's default branch, all of them or none.
//!
//! What is about to move is marked in git before any branch does, and until the record has it, so a stop on the way is made
//! good at the next try or launch: merged everywhere, it is recorded as it would have been; merged in some, those are put back.

use std::path::PathBuf;

use althar_kit::background::contained;
use althar_kit::clock::iso_of_millis;
use althar_kit::errors::{ErrorCode, MergeRefusal};
use althar_record::fields;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::device::this_device;
use althar_rt_store::items::Content;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};
use serde::{Deserialize, Serialize};

use super::askable::{Askable, Asking};
use super::heard::line;
use super::local_merge::{
    InTheWay, Move, Moving, Plan, Refused, apply_merges, checked_out, plan_merge, undo_merge,
    unhalve,
};
use super::resolving::task_on;
use super::settling::Here;
use super::turns::Listening;
use crate::failed::Failed;

/// Where a merge is marked while it is made, by its task: a commit whose words are its [`Mark`].
const MERGING: &str = "refs/althar/merging/";

/// A repository of the task's here, with its worktree and the default branch it merges into.
pub(super) struct Repository {
    folder_id: String,
    pub slug: String,
    pub name: String,
    pub base: String,
    pub root: PathBuf,
    pub worktree: PathBuf,
    pub branch: String,
    /// It has had a pull request, which it merges through.
    pub opened: bool,
}

/// The task's repositories here, in the order the project has them: those on a branch, as a plain task's with none yet has
/// nothing to merge or conflict (DEV-96).
pub(super) fn repositories_here(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Repository>, ReadError> {
    rows(
        connection,
        "SELECT w.id, b.slug, b.display_name AS name, coalesce(w.toward, b.default_base_ref, w.base_ref, '') AS base, l.path AS root,
              w.path AS worktree, w.branch,
              EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL) AS opened
            FROM folders w
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
            WHERE w.task_id = ?2 AND w.device_id = ?1 AND w.access = 'write' AND w.branched_at IS NOT NULL
            ORDER BY b.created_at, b.rowid",
        [device_id, task_id],
        |row| {
            Ok(Repository {
                folder_id: row.get(0)?,
                slug: row.get(1)?,
                name: row.get(2)?,
                base: row.get(3)?,
                root: row.get::<_, String>(4)?.into(),
                worktree: row.get::<_, String>(5)?.into(),
                branch: row.get(6)?,
                opened: row.get(7)?,
            })
        },
    )
}

/// The task as it merges.
struct Task {
    state: String,
    title: String,
}

fn task_of(connection: &Connection, task_id: &str) -> Result<Option<Task>, ReadError> {
    first(
        connection,
        "SELECT k.state, k.title FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1",
        [task_id],
        |row| {
            Ok(Task {
                state: row.get(0)?,
                title: row.get(1)?,
            })
        },
    )
}

/// A merge under way, as its mark has it.
#[derive(Serialize, Deserialize)]
struct Mark {
    /// When it began.
    at: String,
    merges: Vec<Merge>,
    /// What the person is told of who its merge commits were written as.
    warnings: Vec<String>,
}

/// Its part in one repository.
#[derive(Serialize, Deserialize)]
struct Merge {
    folder: String,
    base: String,
    from: String,
    to: String,
    /// The head the person saw.
    seen: String,
}

/// Why it can't be merged here.
struct Cant {
    why: MergeRefusal,
    into: Option<String>,
    files: Vec<String>,
    detail: String,
}

fn cant(why: MergeRefusal) -> Cant {
    Cant {
        why,
        into: None,
        files: Vec::new(),
        detail: String::new(),
    }
}

impl Cant {
    fn about(self, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        Self { detail, ..self }
    }

    fn going_into(self, into: impl Into<String>, files: Vec<String>) -> Self {
        let into = Some(into.into());
        Self {
            into,
            files,
            ..self
        }
    }
}

impl From<Cant> for Failed {
    fn from(cant: Cant) -> Self {
        let Cant {
            why,
            into,
            files,
            detail,
        } = cant;
        // Said by its code, but where this computer has no branch to merge into, which only the runtime here can name.
        let here = this_device().replacen('t', "T", 1);
        let words = format!("{here} has no {detail} branch to merge into.");
        let code = ErrorCode::CantMerge {
            why,
            into,
            files,
            detail,
            change: None,
        };
        match why {
            MergeRefusal::Missing => ActError::Said {
                code: Box::new(code),
                words,
            }
            .into(),
            _ => code.into(),
        }
    }
}

/// How what can't be merged is named, in a task of one repository or several.
struct Naming {
    several: bool,
}

impl Naming {
    fn named(&self, of: &Repository, what: &str) -> String {
        match self.several {
            true => format!("{}: {what}", of.name),
            false => what.to_owned(),
        }
    }

    /// The branch it merges into, in a few words.
    fn base(&self, of: &Repository) -> String {
        match self.several {
            true => format!("{}’s {}", of.name, of.base),
            false => of.base.clone(),
        }
    }

    /// A checkout a merge that was stopped left half moved, with files in it that are neither as they were nor as it has them.
    fn half_made(&self, of: &Repository, checkout: PathBuf, files: Vec<String>) -> Cant {
        let stopped = InTheWay::Busy {
            checkout,
            files,
            untracked: Vec::new(),
        };
        self.stopped(of, stopped)
    }

    fn stopped(&self, of: &Repository, stopped: InTheWay) -> Cant {
        match stopped {
            InTheWay::Unreadable { checkout, detail } => {
                let said = format!("{}\n{detail}", checkout.display());
                cant(MergeRefusal::Unreadable).about(self.named(of, &said))
            }
            InTheWay::Busy {
                checkout,
                files,
                untracked,
            } => {
                let (why, files) = match untracked.is_empty() {
                    true => (MergeRefusal::Busy, files),
                    false => (MergeRefusal::Untracked, untracked),
                };
                cant(why)
                    .about(checkout.display().to_string())
                    .going_into(self.base(of), files)
            }
            InTheWay::Submodule {
                checkout,
                submodule,
            } => {
                // By its path in the repository, not where it is on this computer.
                let within = submodule.strip_prefix(&checkout).unwrap_or(&submodule);
                let within = within.to_string_lossy().replace('\\', "/");
                cant(MergeRefusal::Submodule)
                    .about(self.named(of, &submodule.display().to_string()))
                    .going_into(self.base(of), vec![within])
            }
        }
    }
}

/// What stops several repositories' merge is said in this order, whichever is first: what can't be read, before anything else;
/// then conflicts, a branch that isn't there, changes in the way, and submodules.
fn first_to_say(stopped: &InTheWay) -> u8 {
    match stopped {
        InTheWay::Unreadable { .. } => 0,
        InTheWay::Busy { .. } => 1,
        InTheWay::Submodule { .. } => 2,
    }
}

impl Listening {
    async fn here(&self, task_id: &str) -> Result<(Task, Vec<Repository>), Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            let all = repositories_here(connection, &device, &task)?;
            Ok((task_of(connection, &task)?, all))
        });
        let (task, all) = read.await?;
        let task = task.ok_or_else(|| ActError::not_found("task", task_id))?;
        Ok((task, all))
    }

    /// Merges here the task's repositories that have no pull request, at the heads the person saw by their slugs, into each
    /// one's default branch: all of them or none. Those with one merge through it; the task is done once every one is merged,
    /// either way. Which branches they merged into.
    pub(super) async fn merge_here(
        &self,
        task_id: &str,
        heads: &[(String, String)],
    ) -> Result<Vec<String>, Failed> {
        let (task, all) = self.here(task_id).await?;
        if task.state != "open" {
            return Err(cant(MergeRefusal::Settled).into());
        }
        // What its lead did on its worker comes back first: merged without it, the default branch would leave it out unseen.
        self.back_first(task_id).await?;
        // One a stop kept from the record was this one, or is put back before it is made.
        let made = self.take_up_merge(task_id, &all).await?;
        let asked = |slug: &str| heads.iter().find(|(one, _)| one == slug);
        if made.is_some_and(|made| {
            let was = |(folder, seen): &(String, String)| {
                let of = all.iter().find(|one| one.folder_id == *folder);
                of.is_some_and(|of| asked(&of.slug).is_some_and(|(_, head)| head == seen))
            };
            made.iter().all(was) && made.len() == heads.len()
        }) {
            let merged = all.iter().filter(|one| asked(&one.slug).is_some());
            return Ok(merged.map(|one| one.base.clone()).collect());
        }
        // A base a history rewrite pruned is found again while the branch it goes into is still as it was: once the merge moves
        // it, its tip has the task's head, which would be taken for its base, and what merged for nothing of its own to push.
        self.bases_found(task_id).await?;
        let (_, all) = self.here(task_id).await?;
        // A plain task with no branch yet has nothing the person could have seen to merge.
        if all.is_empty() {
            return Err(cant(MergeRefusal::Changed).into());
        }
        let naming = Naming {
            several: all.len() > 1,
        };
        let here: Vec<Repository> = all.into_iter().filter(|one| !one.opened).collect();
        if here.is_empty() {
            return Err(cant(MergeRefusal::PullRequest).into());
        }
        // Worked out for every repository first: one that can't be merged stops them all.
        let mut plans = Vec::new();
        for one in &here {
            let Some((_, seen)) = asked(&one.slug) else {
                return Err(cant(MergeRefusal::Changed).into());
            };
            if !one.worktree.exists() {
                return Err(cant(MergeRefusal::Changed).into());
            }
            // What the person saw is on the task's own branch: a colleague's looked at in its folder is never merged as its.
            self.on_its_branch(&one.worktree, &one.branch).await?;
            // What lands on the person's own branch is credited as what is pushed is.
            let credited = self
                .credited(task_id, &one.worktree, &one.branch, seen, &[])
                .await?;
            let head = credited.head.as_str();
            if !self.git.on_head(&one.worktree, seen).await
                && !self.git.on_head(&one.worktree, head).await
            {
                return Err(cant(MergeRefusal::Changed).into());
            }
            let words = format!("Merge {}\n\n{}", one.branch, task.title);
            let into = (one.root.as_path(), one.base.as_str());
            let plan = plan_merge(&self.git, into, head, &words).await?;
            plans.push((one, plan, credited, seen));
        }
        // Nothing of the task's own is ahead of its default branch: its work is in already, so nothing is merged and nothing says
        // it was.
        if plans.iter().all(|(_, plan, ..)| *plan == Plan::Already) {
            let mut into: Vec<String> = Vec::new();
            for one in here.iter().map(|one| naming.base(one)) {
                if !into.contains(&one) {
                    into.push(one);
                }
            }
            let nothing = cant(MergeRefusal::Nothing);
            return Err(nothing.going_into(into.join(" and "), Vec::new()).into());
        }
        let mut stopped: Vec<(&Repository, &InTheWay)> = Vec::new();
        let mut conflicting: Vec<(&Repository, &[String])> = Vec::new();
        for (one, plan, ..) in &plans {
            match plan {
                Plan::Stopped(stop) => stopped.push((one, stop)),
                Plan::Conflicts(files) => conflicting.push((one, files)),
                _ => {}
            }
        }
        stopped.sort_by_key(|(_, stop)| first_to_say(stop));
        let first = stopped.first();
        if let Some((one, stop @ InTheWay::Unreadable { .. })) = first {
            return Err(naming.stopped(one, (*stop).clone()).into());
        }
        if !conflicting.is_empty() {
            return Err(self.conflicts_here(task_id, &naming, &conflicting).await?);
        }
        if let Some((one, ..)) = plans.iter().find(|(_, plan, ..)| *plan == Plan::Missing) {
            return Err(cant(MergeRefusal::Missing).about(&one.base).into());
        }
        if let Some((one, stop)) = first {
            return Err(naming.stopped(one, (*stop).clone()).into());
        }
        let moving = plans
            .into_iter()
            .filter_map(|(one, plan, credited, seen)| match plan {
                Plan::Move(to) => Some((one, to, credited, seen)),
                _ => None,
            });
        let moving: Vec<_> = moving.collect();
        let mut warnings: Vec<String> = Vec::new();
        for warning in moving.iter().filter_map(|(_, to, ..)| to.warning.as_ref()) {
            if !warnings.contains(warning) {
                warnings.push(warning.clone());
            }
        }
        let merges = moving.iter().map(|(one, to, _, seen)| Merge {
            folder: one.folder_id.clone(),
            base: one.base.clone(),
            from: to.from.clone(),
            to: to.to.clone(),
            seen: (*seen).clone(),
        });
        let mark = Mark {
            at: iso_of_millis(self.now()),
            merges: merges.collect(),
            warnings,
        };
        let merged: Vec<&Repository> = moving.iter().map(|(one, ..)| *one).collect();
        for (one, to, ..) in &moving {
            if let Err(error) = self.mark_merge(task_id, one, to, &mark).await {
                self.unmark_merge(task_id, merged.iter().copied()).await;
                return Err(error);
            }
        }
        let moves: Vec<Moving<'_>> = moving
            .iter()
            .map(|(one, to, ..)| Moving {
                root: &one.root,
                branch: &one.base,
                to,
            })
            .collect();
        let applied = apply_merges(&self.git, &moves).await;
        // One left half made stays marked, so it is put back once it can be.
        let left = matches!(applied, Ok(Err((_, Refused::CutShort { .. }))));
        if !left && !matches!(applied, Ok(Ok(()))) {
            self.unmark_merge(task_id, merged.iter().copied()).await;
        }
        if let Err((at, refused)) = applied? {
            let (one, to) = (moving[at].0, &moving[at].1);
            return Err(match (refused, &to.checkout) {
                (Refused::Stopped(stop), _) => naming.stopped(one, stop),
                (Refused::CutShort { checkout, files }, _) => {
                    naming.half_made(one, checkout, files)
                }
                (Refused::Git, Some(checkout)) => cant(MergeRefusal::Busy)
                    .about(checkout.display().to_string())
                    .going_into(naming.base(one), Vec::new()),
                (Refused::Git, None) | (Refused::Moved, _) => {
                    cant(MergeRefusal::Moved).about(naming.base(one))
                }
            }
            .into());
        }
        for (_, _, credited, _) in &moving {
            credited.settle().await;
        }
        self.keep_merge(task_id, &merged, &mark).await;
        Ok(merged.iter().map(|one| one.base.clone()).collect())
    }

    /// Why what conflicts isn't merged. Where the project says so, the lead resolves it unasked, and the person merges again
    /// after.
    async fn conflicts_here(
        &self,
        task_id: &str,
        naming: &Naming,
        conflicting: &[(&Repository, &[String])],
    ) -> Result<Failed, Failed> {
        let files = conflicting
            .iter()
            .flat_map(|(_, files)| files.iter().cloned());
        let files: Vec<String> = files.collect();
        let into = match conflicting {
            [(one, _)] => naming.base(one),
            _ => "their default branches".to_owned(),
        };
        let detail = conflicting
            .iter()
            .map(|(one, files)| naming.named(one, &files.join(", ")));
        let detail: Vec<String> = detail.collect();
        let why = match self.askable(task_id, None, Asking::default()).await? {
            Askable::Resolving | Askable::Checking => MergeRefusal::Resolving,
            // One whose lead this runtime reaches no way is the person's, as it stands.
            Askable::Yes if self.asks_nobody(task_id).await?.is_some() => MergeRefusal::Conflicts,
            Askable::Yes => {
                let mut found = Vec::new();
                for (one, files) in conflicting {
                    found.push(self.conflict_here(one, files.to_vec()).await?);
                }
                let task = task_id.to_owned();
                let task = self.read(move |connection| task_on(connection, &task));
                if let Some(task) = task.await? {
                    self.begin_round(task, None, found, None).await?;
                }
                MergeRefusal::Resolving
            }
            Askable::Off | Askable::Handed | Askable::Why { .. } => MergeRefusal::Conflicts,
        };
        Ok(cant(why)
            .about(detail.join("; "))
            .going_into(into, files)
            .into())
    }

    /// Marks a merge about to be made in one of its repositories: what its branch goes to and from is held by the mark.
    async fn mark_merge(
        &self,
        task_id: &str,
        one: &Repository,
        to: &Move,
        mark: &Mark,
    ) -> Result<(), Failed> {
        let words = serde_json::to_string(mark).unwrap_or_default();
        let tree = format!("{}^{{tree}}", to.to);
        let parents = [to.from.as_str(), to.to.as_str()];
        let marked = self
            .git
            .commit_tree(&one.root, &tree, &parents, &words)
            .await?;
        let named = format!("{MERGING}{task_id}");
        let args = ["update-ref", &named, &marked];
        self.git.git(&one.root, args).await?;
        Ok(())
    }

    async fn unmark_merge(&self, task_id: &str, of: impl Iterator<Item = &Repository>) {
        let named = format!("{MERGING}{task_id}");
        for one in of {
            let args = ["update-ref", "-d", &named];
            self.git.outcome(&one.root, args).await;
        }
    }

    /// The merge marked in the task's repositories, as the first that has it says.
    async fn merge_marked(
        &self,
        task_id: &str,
        all: &[Repository],
    ) -> Result<Option<Mark>, Failed> {
        let named = format!("{MERGING}{task_id}");
        for one in all {
            let args = ["for-each-ref", "--format=%(contents:subject)", &named];
            let said = self.git.git(&one.root, args).await?;
            if said.is_empty() {
                continue;
            }
            let mark = serde_json::from_str(&said).map_err(|error| {
                ReadError::unreadable(format!("the merge of {task_id} here"), error)
            })?;
            return Ok(Some(mark));
        }
        Ok(None)
    }

    /// Merged, the task is done, as a merged pull request's is, once any others it has are merged too: said and kept in one
    /// piece. One that can't be read stays marked, and is settled at the next try or launch.
    async fn keep_merge(&self, task_id: &str, merged: &[&Repository], mark: &Mark) {
        let title = match merged {
            [one] => format!("Merged into {} here.", one.base),
            several => format!("Merged {} repositories here.", several.len()),
        };
        let warnings = mark.warnings.iter().map(|warning| {
            content!(Notice;
                "source" => "runtime",
                "severity" => "warning",
                "title" => warning.as_str(),
                "description" => None::<String>,
            )
        });
        let lines: Vec<Content> = warnings.chain([line(title)]).collect();
        let named = |one: &&Repository| fields! { "repository" => one.name.as_str(), "branch" => one.base.as_str(), "already" => false };
        let here = Here {
            lines,
            merged: Json::List(merged.iter().map(named).collect()),
            since: mark.at.clone(),
        };
        match self.settle_merged_here(task_id, here).await {
            Ok(()) => self.unmark_merge(task_id, merged.iter().copied()).await,
            Err(error) => tracing::warn!(%error, "Could not settle a task merged here"),
        }
    }

    /// Makes good a merge a stop kept from the record: made in every repository, it is kept, and what it merged given back, each
    /// folder with the head the person saw; made in some, those go back to where they were, where nothing was done on them since.
    async fn take_up_merge(
        &self,
        task_id: &str,
        all: &[Repository],
    ) -> Result<Option<Vec<(String, String)>>, Failed> {
        let Some(mark) = self.merge_marked(task_id, all).await? else {
            return Ok(None);
        };
        let git = &self.git;
        let mut there = Vec::new();
        for merge in &mark.merges {
            // One whose folder or branch is gone since has nothing left to put back.
            let Some(one) = all.iter().find(|one| one.folder_id == merge.folder) else {
                continue;
            };
            let base = format!("refs/heads/{}", merge.base);
            let tip = git.commit_of(&one.root, &base).await.unwrap_or_default();
            let is_in = !tip.is_empty() && git.is_under(&one.root, &merge.to, &tip).await;
            there.push((one, merge, tip, is_in));
        }
        let made = there.len() == mark.merges.len() && there.iter().all(|(.., is_in)| *is_in);
        if made {
            for (one, merge, ..) in &there {
                // The task's branch goes onto its credited commits, as it would have.
                if one.worktree.exists() {
                    let credited =
                        self.credited(task_id, &one.worktree, &one.branch, &merge.seen, &[]);
                    credited.await?.settle().await;
                }
            }
            let merged: Vec<&Repository> = there.iter().map(|(one, ..)| *one).collect();
            self.keep_merge(task_id, &merged, &mark).await;
            let seen = mark.merges.into_iter();
            return Ok(Some(seen.map(|one| (one.folder, one.seen)).collect()));
        }
        let mut half_made = None;
        for (one, merge, tip, is_in) in there.iter().rev() {
            // One git was stopped partway through has its branch where it was, and may have files moved.
            let is_half = !is_in && *tip == merge.from;
            if !is_half && (!is_in || *tip != merge.to) {
                continue;
            }
            let to = Move {
                to: merge.to.clone(),
                from: merge.from.clone(),
                fast_forward: false,
                warning: None,
                checkout: checked_out(git, &one.root, &merge.base).await?,
            };
            let back = Moving {
                root: &one.root,
                branch: &merge.base,
                to: &to,
            };
            if is_half {
                let files = unhalve(git, back).await?;
                if let (false, Some(checkout)) = (files.is_empty(), &to.checkout) {
                    let naming = Naming {
                        several: all.len() > 1,
                    };
                    half_made = Some(naming.half_made(one, checkout.clone(), files));
                }
            } else if let Err(error) = undo_merge(git, back).await {
                tracing::warn!(%error, "Could not put a branch back after a merge that stopped");
            }
        }
        // It stays marked until what is neither as it was nor as the merge has it is seen to.
        if let Some(half_made) = half_made {
            return Err(half_made.into());
        }
        self.unmark_merge(task_id, all.iter()).await;
        Ok(None)
    }

    /// As Althar starts: each merge here a stop kept from the record is made good, one that can't be leaving the rest.
    pub(super) async fn take_merges_up(&self) {
        let marked = match self.marked_under(MERGING).await {
            Ok(marked) => marked,
            Err(error) => {
                tracing::warn!(%error, "Could not read which merges were under way as Althar stopped");
                return;
            }
        };
        for task_id in marked {
            let taking = Box::pin(async {
                let (task, all) = self.here(&task_id).await?;
                if task.state == "open" {
                    self.take_up_merge(&task_id, &all).await?;
                } else {
                    self.unmark_merge(&task_id, all.iter()).await;
                }
                Ok::<_, Failed>(())
            });
            let taking = self.branches.with_lock("", taking);
            let took = contained(self.locks.with_lock(&task_id, taking)).await;
            if let Some(Err(error)) = took {
                tracing::warn!(%error, "Could not finish a merge here that stopped");
            }
        }
    }
}
