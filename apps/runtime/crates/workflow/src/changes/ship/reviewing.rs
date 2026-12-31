//! What a review of a task's work asks of its branches (`tinyFixOf`, `shipToReview`, `acceptShipWork` and `digestAll`,
//! packages/runtime/src/workflow/runs/runShipping.ts): what a Ship's reviewer is told to read, whether a fix is so small no
//! check needs to read it, and the commits a Ship sends once its lead's last fixes are taken as they are.

use std::path::Path;
use std::sync::Arc;

use althar_kit::js::{patterns, slice_to};
use althar_record::json::Json;
use althar_record::ledger::Cause;
use althar_record::rusqlite::Connection;
use althar_record::sql;
use althar_rt_read::standing::built_nothing;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use futures_util::future::BoxFuture;

use super::parameters::{by_folder, has_review};
use super::pressing::texts;
use super::records::Run;
use crate::changes::aside::lines;
use crate::changes::review_shown::Tiny;
use crate::changes::shipping::Heads;
use crate::changes::turns::Listening;
use crate::changes::{Changes, Inner};
use crate::failed::Failed;
use crate::runs::worktrees::{Tree, worktrees_of};

/// How many lines a fix no review reads again may change, across its files.
const TINY_LINES: i64 = 10;
/// How many of a branch's commits a Ship's reviewer is told by subject.
const SHIPPED_LISTED: usize = 12;

patterns! {
    BEFORE_PATH = new(r"^(?:\.?/)+");
}

/// A file as a finding or a diff names it, from its repository's root.
fn repository_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    BEFORE_PATH.replace_all(&path, "")
}

fn short(commit: &str) -> String {
    slice_to(commit, 12)
}

/// The run's last review, and the files its findings named.
struct LastRead {
    named: Vec<String>,
    /// Each of the task's worktrees, with the copy of it that review read.
    copies: Vec<(Tree, Option<String>)>,
}

fn last_read(
    connection: &Connection,
    device_id: &str,
    run: &Run,
) -> Result<Option<LastRead>, ReadError> {
    let last: Option<String> = first(
        connection,
        "SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            WHERE n.execution_id = ?1 AND n.node_key = 'review' AND a.state = 'succeeded'
            ORDER BY a.ended_at DESC, a.rowid DESC LIMIT 1",
        [&run.execution],
        |row| row.get(0),
    )?;
    let Some(attempt) = last else {
        return Ok(None);
    };
    let locations = "SELECT location FROM findings WHERE review_attempt_id = ?1";
    let locations: Vec<String> = rows(connection, locations, [&attempt], |row| row.get(0))?;
    let named = locations.iter().filter_map(|kept| {
        let kept = Json::parse(kept).ok()?;
        let file = kept.text_of("file").filter(|file| !file.is_empty())?;
        Some(repository_path(file))
    });
    let named = named.collect();
    let mut copies = Vec::new();
    for tree in worktrees_of(connection, device_id, &run.task)? {
        let read: Option<Option<String>> = first(
            connection,
            "SELECT commit_sha FROM folder_snapshots WHERE folder_id = ?1 AND node_attempt_id = ?2
              ORDER BY taken_at DESC, rowid DESC LIMIT 1",
            [&tree.id, &attempt],
            |row| row.get(0),
        )?;
        copies.push((tree, read.flatten()));
    }
    Ok(Some(LastRead { named, copies }))
}

/// A worktree a Ship's reviewer reads, and what came to it since.
struct Part {
    name: String,
    /// From where, in short.
    from: String,
    commits: Vec<String>,
    /// The merges of its base branch since, in short.
    merges: Vec<String>,
}

/// How what changed is seen: in one copy, or each by its name.
fn seen_by(parts: &[Part]) -> String {
    match parts {
        [one] => format!("with `git diff {}` in your copy", one.from),
        many => {
            let each = many.iter();
            each.map(|one| format!("\n- {}: `git diff {}`", one.name, one.from))
                .collect()
        }
    }
}

/// How a branch that merged its base in is read: what that brought is the base's, already reviewed there; only how it settled is
/// new.
fn merged_words(parts: &[Part]) -> String {
    let merges: Vec<&String> = parts.iter().flat_map(|part| &part.merges).collect();
    let which = match merges.len() {
        0 => return String::new(),
        1 => "the merge",
        _ => "each merge",
    };
    let shown = merges
        .iter()
        .map(|sha| format!("`git show --remerge-diff {sha}`"));
    let shown = shown.collect::<Vec<_>>().join(", ");
    format!(
        " It merged its base branch in since: what that brought isn't the task's work, and `git diff` from the last review shows it too. Read how {which} settled its conflicts with {shown}."
    )
}

/// What a Ship's reviewer is told by.
struct Shipped {
    /// The change it is of, by its folders, where its task has several.
    only: Option<Vec<String>>,
    /// Where each worktree stood when its last review read it, by path.
    from: Heads,
    review_only: bool,
    trees: Vec<Tree>,
    /// Its plan was made a change again since, from prototyping.
    back: bool,
}

impl Shipped {
    fn read(connection: &Connection, device_id: &str, run: &Run) -> Result<Self, ReadError> {
        let plan = run.plan(connection)?;
        let ship = run.ship(connection)?;
        let only = ship.as_ref().and_then(|ship| ship.only.clone());
        let from = plan
            .get("ships")
            .and_then(|ships| by_folder(ships.get("from")));
        let mut trees = worktrees_of(connection, device_id, &run.task)?;
        trees.retain(|tree| only.as_ref().is_none_or(|only| only.contains(&tree.id)));
        let back: Option<Option<String>> = first(
            connection,
            "SELECT json_extract(parameters, '$.reviewsFrom') AS since FROM task_plans
            WHERE task_id = ?1 AND state IN ('proposed', 'accepted') ORDER BY proposed_at DESC LIMIT 1",
            [&run.task],
            |row| row.get(0),
        )?;
        Ok(Self {
            only,
            from: from.unwrap_or_default(),
            review_only: ship.is_some_and(|ship| ship.review_only),
            trees,
            back: back.flatten().is_some(),
        })
    }

    fn read_from(&self, tree: &Tree) -> Option<&str> {
        let from = self.from.iter().find(|(path, _)| *path == tree.path);
        from.map(|(_, head)| head.as_str())
    }

    /// Whether any of them was reviewed before: where it was read from isn't where it started.
    fn has_earlier(&self) -> bool {
        self.trees.iter().any(|tree| {
            let from = self.read_from(tree);
            from.is_some() && from != tree.base.as_deref()
        })
    }

    /// `parts`, as the reviewer is told of them.
    fn words(&self, parts: &[Part]) -> String {
        let since = seen_by(parts);
        let whole = match parts {
            [one] => format!(": `git diff {}` in your copy shows it", one.from),
            _ => format!(", change by change:{since}"),
        };
        let merged = merged_words(parts);
        // A review the person added after the work went up: all of the change where none ran before, else what came after.
        if self.review_only {
            return match self.has_earlier() {
                true => format!(
                    "The person added a review to this change after its work went up. Review what changed since the last review, {since}. Look at the earlier work only where the new work touches it.{merged}"
                ),
                false => format!(
                    "The person added a review to this change after its work went up, and none has read it yet. Review all of it, as it stands on its branch now{whole}."
                ),
            };
        }
        let several = self.trees.len() > 1 && self.trees.iter().any(|tree| tree.change.is_some());
        let several = match several {
            true => {
                " Each change ships as its own pull request: review each on its own, and say which change each finding is in."
            }
            false => "",
        };
        // A change back from prototyping is read whole: no review before it stepped back counts, and none has read it since.
        if self.back && !self.has_earlier() {
            return format!(
                "The person ships this change, back from prototyping: they explored designs on its branch and picked a direction, which the lead built. Review all of it, as it stands on its branch now{whole}. What was only the prototype's (a lab page, a direction switcher, throwaway screens) has no place in it.{several}"
            );
        }
        // One change of several, named: the others ship apart, each after its own review.
        let what = match (&self.only, parts) {
            (Some(_), [one]) => format!(
                "{}, one of the task’s changes: what they and the lead did on it since its last review",
                one.name
            ),
            _ => "what they and the lead did since the last review".to_owned(),
        };
        let listed = parts.iter().map(|part| &part.commits);
        let listed = listed.filter(|commits| commits.len() <= SHIPPED_LISTED);
        let listed: Vec<&str> = listed.flatten().map(String::as_str).collect();
        let listed = match listed.is_empty() {
            true => String::new(),
            false => format!(":\n\n{}", listed.join("\n")),
        };
        format!(
            "More to review. The person ships {what}{listed}\n\nReview what changed since, {since}. Look at the earlier work only where the new work touches it.{merged}{several}"
        )
    }
}

impl Listening {
    /// What came to a worktree since `from`: its own commits, a merge of its base listed as the merge, not as its work.
    async fn part_of(&self, tree: &Tree, from: &str) -> Part {
        let (path, since) = (Path::new(&tree.path), format!("{from}..HEAD"));
        let own = [
            "log",
            "--reverse",
            "--first-parent",
            "--format=- %s",
            &since,
        ];
        let commits = self.git.git(path, own).await.unwrap_or_default();
        let merges = ["rev-list", "--merges", "--first-parent", &since];
        let merges = self.git.git(path, merges).await.unwrap_or_default();
        Part {
            // Among several changes, each is named, and read on its own: a stacked one from the one below's head.
            name: match &tree.change {
                None => tree.name.clone(),
                Some(change) => {
                    format!("{change} ({})", tree.branch)
                }
            },
            from: short(from),
            commits: lines(&commits),
            merges: lines(&merges).iter().map(|sha| short(sha)).collect(),
        }
    }

    /// How many lines each file of a worktree changed since the copy a review read: none where a file isn't named by a finding, or
    /// says no lines.
    async fn fixed_since(
        &self,
        tree: &Tree,
        read: &str,
        named: &[String],
    ) -> Option<Vec<(String, i64)>> {
        let path = Path::new(&tree.path);
        // Files git doesn't track aren't in its diff, so what they are isn't known here.
        let untracked = ["ls-files", "--others", "--exclude-standard", "-z"];
        if !self.git.git(path, untracked).await.ok()?.is_empty() {
            return None;
        }
        let changed = ["-c", "core.quotePath=false", "diff", "--numstat", read];
        let changed = self.git.git(path, changed).await.ok()?;
        let of = |line: &String| {
            let mut parts = line.split('\t');
            // A binary file changed says no lines: it isn't tiny.
            let (added, removed) = (parts.next()?.parse::<i64>(), parts.next()?.parse::<i64>());
            let path = parts.next()?;
            let named = named.contains(&repository_path(path));
            named.then_some((path.to_owned(), added.ok()? + removed.ok()?))
        };
        lines(&changed).iter().map(of).collect()
    }
}

impl Changes {
    /// What the task's worktrees hold, together: it changes when any of them does.
    pub(crate) async fn digest_all(&self, task_id: &str) -> Result<String, ReadError> {
        let listening = &self.0.listening;
        let mut held = Vec::new();
        for worktree in listening.worktrees(task_id).await? {
            let tree = listening.git.tree_of(&worktree.path).await;
            held.push(tree.unwrap_or_default());
        }
        Ok(held.join(" "))
    }

    /// What a fix after the run's last review changed, where it is tiny: a few lines, each in a file a finding of that review
    /// named. None where it isn't, or can't be read: then it is checked. It is read against the copy that review read, its
    /// uncommitted work and all.
    pub(crate) async fn tiny_fix(&self, run: &Run) -> Option<Tiny> {
        let listening = &self.0.listening;
        let (its, device) = (run.clone(), listening.instance.device_id.clone());
        let last = listening.read(move |connection| last_read(connection, &device, &its));
        let last = last.await.ok()??;
        let mut tiny = Tiny {
            files: Vec::new(),
            lines: 0,
        };
        for (tree, read) in &last.copies {
            let fixed = listening.fixed_since(tree, read.as_deref()?, &last.named);
            for (file, lines) in fixed.await? {
                tiny.files.push(file);
                tiny.lines += lines;
            }
        }
        (!tiny.files.is_empty() && tiny.lines <= TINY_LINES).then_some(tiny)
    }

    /// Takes a Ship's lead's fixes as they are, with no check of them: what its branches have now is what it sends, kept before
    /// anything goes up, so a restart sends that too. Nothing, for a run that is no Ship.
    pub(crate) async fn accepts_ship_work(&self, run: &Run) -> Result<(), Failed> {
        let listening = &self.0.listening;
        let its = run.clone();
        let ship = listening.read(move |connection| its.ship(connection));
        let Some(ship) = ship.await? else {
            return Ok(());
        };
        let folders = match &ship.heads {
            None => ship.only.clone(),
            Some(heads) => Some(heads.iter().map(|(folder, _)| folder.clone()).collect()),
        };
        let heads = listening.ship_heads(&run.task, folders.as_deref()).await?;
        let (id, heads) = (run.id.clone(), texts(&heads).text());
        let keeping = listening.ledger.write(None, move |writing| {
            writing.run(
                sql!(
                    "UPDATE runs SET parameters = json_remove(json_set(parameters, '$.ships.heads', json(?1)), '$.ships.snapshots'), revision = revision + 1 WHERE id = ?2"
                ),
                (heads, id),
            )?;
            Ok::<_, ActError>(())
        });
        Ok(keeping.await?)
    }

    /// What a reviewer is told of a Ship: the person shipped what they and the lead did since the last review, and how to see it
    /// in its copy; the commits, by subject, where there are a few.
    pub(crate) async fn ship_to_review(&self, run: &Run) -> Result<String, ReadError> {
        let listening = &self.0.listening;
        let (its, device) = (run.clone(), listening.instance.device_id.clone());
        let read = listening.read(move |connection| Shipped::read(connection, &device, &its));
        let shipped = read.await?;
        let mut parts = Vec::new();
        for tree in &shipped.trees {
            let from = shipped.read_from(tree).or(tree.base.as_deref());
            if let Some(from) = from.filter(|from| !from.is_empty()) {
                parts.push(listening.part_of(tree, from).await);
            }
        }
        Ok(shipped.words(&parts))
    }
}

/// What has an agent read a Ship's work before it goes up: the runs, which are made after the changes they send.
pub trait Reviews: Send + Sync {
    /// Has the Ship's reviewer read it, whose end carries it on.
    fn review(&self, run: Run) -> BoxFuture<'static, Result<(), ActError>>;

    /// Stops the review of the task's Ship, as `said`, which goes on to its push.
    fn skip(&self, task_id: String, said: Cause) -> BoxFuture<'static, Result<(), ActError>>;
}

impl Changes {
    /// What has a Ship's work read before it goes up, told once it is made.
    pub(crate) fn reviewed_by(&self, reviews: Arc<dyn Reviews>) {
        let _ = self.0.reviews.set(reviews);
    }
}

impl Inner {
    /// Begins a Ship just admitted, with its task's lock held: its run back where its reviewer reads it first, for
    /// [`Self::reviews`] once the lock is let go, as what the review leads to takes it again. With nothing to read, or no one to
    /// read it, it goes up at once.
    pub(super) async fn begins(self: &Arc<Self>, run: Run) -> Option<Run> {
        let (its, task) = (run.clone(), run.task.clone());
        let queries = &self.listening.queries;
        let reads = queries.read_afresh(Lane::Interactive, move |connection, reading| {
            let reviewed = has_review(&its.plan(connection)?);
            // What can't be read may be something to review.
            Ok(reviewed && !built_nothing(connection, reading, &task).unwrap_or(false))
        });
        if reads.await.unwrap_or(true) {
            return Some(run);
        }
        self.concludes(&run, None).await;
        None
    }

    pub(super) async fn reviews(&self, run: Run) {
        let Some(reviews) = self.reviews.get() else {
            return;
        };
        if let Err(error) = reviews.review(run).await
            && self.cut().is_ok()
        {
            tracing::warn!(%error, "Could not have a Ship reviewed");
        }
    }

    /// Stops the review of a Ship behind the press that turned it off, as Skip review stops it.
    pub(super) fn skips_review(self: &Arc<Self>, task_id: String, said: Cause) {
        let inner = self.clone();
        let skipping = Cause::carried(async move {
            let Some(reviews) = inner.reviews.get() else {
                return;
            };
            if let Err(error) = reviews.skip(task_id, said).await
                && inner.cut().is_ok()
            {
                tracing::warn!(%error, "Could not stop the review of a Ship");
            }
        });
        let listening = &self.listening;
        (listening.background).fork("Changes.skipReview", &listening.scope, skipping);
    }
}
