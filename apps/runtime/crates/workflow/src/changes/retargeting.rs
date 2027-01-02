//! A task's change moved to work toward another branch at whatever stage it is (`askToward`, `checkToward`, `retarget`,
//! packages/runtime/src/workflow/changes/changePublishing.ts; ADR-093). It is asked first, which reads nothing of the remote
//! and answers at once, and moved behind the call, by the ask's own id, once its lead's turn ends (`runs/toward.rs`): a later
//! ask takes the place of one that waits.

use std::path::{Path, PathBuf};

use althar_domain::{AggregateType, ChangeTarget};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_place::projects::towards::ask_id;
use althar_rt_place::starts_from::{Start, start_of};
use althar_rt_place::worktrees::making::{
    Binding, StartCommit, branch_name, has_branch, start_commit_of, toward_in,
};
use althar_rt_store::cards::touch_card;
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::Changes;
use super::aside::lines;
use super::next_branch::files_word;
use super::publishing::{Did, Published};
use super::shipping::commits_word;
use super::turns::Listening;
use crate::conflicts::resolution::names;
use crate::failed::Failed;

/// An ask as it was kept, and the branch as it is said.
#[derive(Clone, Debug)]
pub(crate) struct AskedToward {
    pub id: String,
    pub branch: String,
}

/// What a move toward another branch did.
#[derive(Clone, Debug, Default)]
pub(crate) struct Retargeted {
    /// What it did in each repository, in words.
    pub said: Vec<String>,
    /// The folders moved onto a fresh branch, whose pull requests are to open.
    pub opens: Vec<String>,
    /// The files a rebase stopped on.
    pub conflicts: Vec<String>,
    /// A later ask took its place: nothing moved.
    pub superseded: bool,
}

/// How an ask is moved to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MovesToward<'a> {
    pub ask: &'a str,
    /// What isn't committed is committed first, as a work in progress.
    pub commit_left: bool,
}

/// A folder of a task's change here that a branch to work toward moves.
#[derive(Clone, Debug)]
struct Row {
    id: String,
    project_id: String,
    thread_id: Option<String>,
    path: PathBuf,
    branch: String,
    ready: bool,
    branched: bool,
    toward: Option<String>,
    asked: Option<String>,
    ask: Option<String>,
    base_commit: Option<String>,
    held: bool,
    repository: PathBuf,
    base: Option<String>,
    change_target: Option<ChangeTarget>,
    name: String,
}

/// Made and at work, a copy with no branch yet, or a worktree still to be made; never the person's checkout once a Local task
/// has given it back.
fn rows_of(
    connection: &Connection,
    device_id: &str,
    (task_id, change): (&str, Option<&str>),
) -> Result<Vec<Row>, ReadError> {
    rows(
        connection,
        "SELECT w.id, w.project_id, (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task') AS thread_id,
              w.path, w.branch, w.state = 'ready', w.branched_at IS NOT NULL AS branched, w.toward, w.toward_asked, w.toward_asked_id,
              w.base_commit, w.held_at IS NOT NULL, l.path AS repository, b.default_base_ref AS base, b.change_target, b.display_name AS name
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = w.device_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.reviewing IS NULL
              AND w.state IN ('ready', 'preparing') AND w.returned_at IS NULL AND w.name IS ?3
            ORDER BY b.created_at, b.rowid",
        (task_id, device_id, change),
        |row| {
            let target: Option<String> = row.get(14)?;
            Ok(Row {
                id: row.get(0)?,
                project_id: row.get(1)?,
                thread_id: row.get(2)?,
                path: row.get::<_, String>(3)?.into(),
                branch: row.get(4)?,
                ready: row.get(5)?,
                branched: row.get(6)?,
                toward: row.get(7)?,
                asked: row.get(8)?,
                ask: row.get(9)?,
                base_commit: row.get(10)?,
                held: row.get(11)?,
                repository: row.get::<_, String>(12)?.into(),
                base: row.get(13)?,
                change_target: target.as_deref().and_then(ChangeTarget::from_word),
                name: row.get(15)?,
            })
        },
    )
}

impl Row {
    /// Where it works toward now, as its lines say it.
    fn toward_words(&self) -> &str {
        let toward = self.toward.as_deref().or(self.base.as_deref());
        toward.unwrap_or("its default branch")
    }

    fn not_there(&self, branch: &str) -> Failed {
        ErrorCode::BranchNotFound {
            repository: self.name.clone(),
            branch: branch.to_owned(),
        }
        .into()
    }
}

/// Where a change works toward from now on, with what else its folder keeps of it, and the fact of it.
struct Pointed {
    set: althar_record::Set,
    payload: Json,
}

/// Keeps where a folder works toward, with the fact of it, and lets its ask go where no later one took its place.
fn point(
    writing: &Writing<'_>,
    actor_id: &str,
    row: &Row,
    ask: &str,
    pointed: &Pointed,
) -> Result<(), ActError> {
    let revision = writing.change(&row.id, &pointed.set)?;
    writing.record(&Fact {
        project_id: Some(&row.project_id),
        aggregate_type: AggregateType::Folder,
        aggregate_id: &row.id,
        revision,
        kind: "folder.toward_set",
        payload: pointed.payload.clone(),
        actor_id,
        command_id: None,
    })?;
    writing.run(
        sql!("UPDATE folders SET toward_asked = NULL, toward_asked_id = NULL WHERE id = ?1 AND toward_asked_id = ?2"),
        (&row.id, ask),
    )?;
    Ok(())
}

/// The pull request open from a folder's branch.
struct Open {
    id: String,
    url: String,
    number: i64,
}

fn open_of(connection: &Connection, row: &Row) -> Result<Option<Open>, ReadError> {
    first(
        connection,
        "SELECT l.id, l.url, json_extract(l.snapshot, '$.number') AS number FROM external_links l
              JOIN repository_changes c ON c.pull_request_url = l.url
              WHERE c.folder_id = ?1 AND l.kind = 'change' AND l.listening = 1
                AND l.state = 'open'
                AND coalesce(json_extract(l.snapshot, '$.source'), ?2) = ?2
              ORDER BY l.created_at DESC LIMIT 1",
        [&row.id, &row.branch],
        |found| {
            Ok(Open {
                id: found.get(0)?,
                url: found.get(1)?,
                number: found.get(2)?,
            })
        },
    )
}

/// What one folder's turn came to.
enum Went {
    /// It works toward that already.
    Already,
    Moved,
    /// It stays where it was: its commits conflict there.
    Stays,
}

impl Listening {
    async fn toward_rows(&self, task_id: &str, change: Option<&str>) -> Result<Vec<Row>, Failed> {
        let device = self.instance.device_id.clone();
        let (task, change) = (task_id.to_owned(), change.map(str::to_owned));
        let read =
            self.read(move |connection| rows_of(connection, &device, (&task, change.as_deref())));
        Ok(read.await?)
    }

    async fn asks_toward(
        &self,
        task_id: &str,
        asked: Option<&str>,
        change: Option<&str>,
        actor_id: &str,
    ) -> Result<Option<AskedToward>, Failed> {
        let rows = self.toward_rows(task_id, change).await?;
        let Some(first) = rows.first() else {
            return Err(Failed::Refused(match change {
                None => "The task has no repository here to work toward a branch in.".into(),
                Some(change) => {
                    format!("The task has no change “{change}” here: list_tasks names its changes.")
                        .into()
                }
            }));
        };
        let named = branch_name(asked.unwrap_or_default(), &[]).to_owned();
        let format = ["check-ref-format", "--branch", &named];
        if !named.is_empty() && !self.git.outcome(&first.repository, format).await.is_ok() {
            let why = format!("“{named}” isn’t a name git takes for a branch: nothing changed.");
            return Err(Failed::Refused(why.into()));
        }
        let toward = (!named.is_empty()).then(|| named.clone());
        let base = branch_name(first.base.as_deref().unwrap_or_default(), &[]);
        let branch = match &toward {
            Some(named) => named.clone(),
            None if base.is_empty() => "its default branch".to_owned(),
            None => base.to_owned(),
        };
        let mut moving = rows;
        moving.retain(|row| row.ask.is_some() || row.toward != toward);
        if moving.is_empty() {
            return Ok(None);
        }
        let actor = actor_id.to_owned();
        let write = move |writing: &Writing<'_>| {
            let id = ask_id(writing)?;
            for row in &moving {
                let whole = toward.as_ref().map(|named| format!("refs/heads/{named}"));
                let columns = set!("folders";
                    "toward_asked" => whole.unwrap_or_default(),
                    "toward_asked_id" => id.clone(),
                );
                let revision = writing.change(&row.id, &columns)?;
                writing.record(&Fact {
                    project_id: Some(&row.project_id),
                    aggregate_type: AggregateType::Folder,
                    aggregate_id: &row.id,
                    revision,
                    kind: "folder.toward_asked",
                    payload: fields! { "toward" => toward.clone(), "ask" => id.clone() },
                    actor_id: &actor,
                    command_id: None,
                })?;
            }
            Ok::<_, ActError>(id)
        };
        let id = self.ledger.write(None, write).await?;
        Ok(Some(AskedToward { id, branch }))
    }

    /// Where a folder's ask has it work toward, and where that starts.
    async fn asked_of(&self, row: &Row) -> (Option<String>, Start) {
        let binding = Binding {
            repository: &row.repository,
            base: row.base.as_deref(),
            change_target: row.change_target,
        };
        let toward = toward_in(&self.git, &binding, row.asked.as_deref()).await;
        let base = row.base.as_deref();
        let on = row.change_target;
        let start = start_of(&self.git, &row.repository, base, on, toward.as_deref()).await;
        (toward, start)
    }

    async fn checks_toward(
        &self,
        task_id: &str,
        change: Option<&str>,
        ask: &str,
    ) -> Result<(), Failed> {
        for row in self.toward_rows(task_id, change).await? {
            if row.ask.as_deref() != Some(ask) {
                continue;
            }
            let (toward, Start { remote, base }) = self.asked_of(&row).await;
            if toward == row.toward {
                continue;
            }
            if !has_branch(&self.git, &row.repository, &base, &remote, true).await {
                return Err(row.not_there(&base));
            }
        }
        Ok(())
    }

    async fn retargets(
        &self,
        task_id: &str,
        change: Option<&str>,
        moves: MovesToward<'_>,
    ) -> Result<Retargeted, Failed> {
        let mut rows = self.toward_rows(task_id, change).await?;
        rows.retain(|row| row.ask.as_deref() == Some(moves.ask));
        let mut done = Retargeted::default();
        if rows.is_empty() {
            // Its ask still kept, by a folder that is no longer the task's to move (gone, given back): said so, never waited on.
            let device = self.instance.device_id.clone();
            let (task, named, ask) = (
                task_id.to_owned(),
                change.map(str::to_owned),
                moves.ask.to_owned(),
            );
            let kept = self.read(move |connection| {
                let kept =
                    "SELECT id FROM folders WHERE task_id = ?1 AND device_id = ?2 AND name IS ?3
              AND toward_asked_id = ?4 LIMIT 1";
                first(connection, kept, (task, device, named, ask), |_| Ok(()))
            });
            if kept.await?.is_some() {
                let named = change.unwrap_or("The task’s change");
                let why = format!("{named} has no folder here to move any more.");
                return Err(Failed::Refused(why.into()));
            }
            done.superseded = true;
            return Ok(done);
        }
        let mut moved = 0;
        for row in &rows {
            let one = self.retargets_one(row, moves, &mut done);
            if matches!(Box::pin(one).await?, Went::Moved) {
                moved += 1;
            }
        }
        // Nothing moved, each kept where it was for its conflicts: refused, so whoever asked keeps the branch they named, and why.
        if moved == 0 && !done.said.is_empty() {
            return Err(Failed::Refused(done.said.join(" ").into()));
        }
        let task = task_id.to_owned();
        let touch = move |writing: &Writing<'_>| touch_card(writing, &task);
        self.ledger.write(None, touch).await?;
        Ok(done)
    }

    /// Keeps where a folder works toward now, and says so in its task's thread.
    async fn pointed(
        &self,
        row: &Row,
        ask: &str,
        pointed: Pointed,
        said: String,
    ) -> Result<(), Failed> {
        let (its, ask) = (row.clone(), ask.to_owned());
        let system = self.instance.system_id.clone();
        let write = move |writing: &Writing<'_>| point(writing, &system, &its, &ask, &pointed);
        self.ledger.write(None, write).await?;
        self.notices(row, "info", said).await
    }

    async fn notices(
        &self,
        row: &Row,
        severity: &'static str,
        title: String,
    ) -> Result<(), Failed> {
        let Some(thread) = &row.thread_id else {
            return Ok(());
        };
        let at = At::of(&row.project_id, thread);
        let say = move |writing: &Writing<'_>| {
            let notice = content!(Notice;
                "source" => "runtime",
                "severity" => severity,
                "title" => title,
            );
            add_item(writing, &at, &notice).map(drop)
        };
        Ok(self.ledger.write(None, say).await?)
    }

    /// Commits what a folder holds that isn't committed, as a work in progress.
    async fn commits_left(&self, row: &Row, left: &[String], base: &str) -> Result<(), Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let adding = ["add", "-A", "--"].into_iter();
        let adding: Vec<&str> = adding.chain(left.iter().map(String::as_str)).collect();
        git.git(path, adding).await?;
        let who = self.committer_of(row).await?;
        let words = format!("Work in progress, as the task moved to work toward {base}");
        git.git_with(who, path, ["commit", "-q", "-m", &words])
            .await?;
        git.made_by_althar(path).await;
        Ok(())
    }

    async fn committer_of(&self, row: &Row) -> Result<althar_git::environment::Variables, Failed> {
        let thread = row.thread_id.as_deref().unwrap_or_default();
        let to = At::of(&row.project_id, thread);
        self.committer_in(&row.path, &to).await
    }

    /// A folder's commits past another, oldest first, none of them a merge.
    async fn own_commits(&self, path: &Path, range: &str) -> Result<Vec<String>, Failed> {
        let listing = ["rev-list", "--reverse", "--no-merges", range];
        Ok(lines(&self.git.git(path, listing).await?))
    }

    async fn retargets_one(
        &self,
        row: &Row,
        moves: MovesToward<'_>,
        done: &mut Retargeted,
    ) -> Result<Went, Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let name = &row.name;
        let (toward, Start { remote, base }) = self.asked_of(row).await;
        if toward == row.toward {
            return Ok(Went::Already);
        }
        // Fetched just now, as it was looked at: a hold on its lead's turns lasts only as long as git here takes.
        if !has_branch(git, &row.repository, &base, &remote, false).await {
            return Err(row.not_there(&base));
        }
        // Its worktree not made yet, as a drafted or planned task's: it is made from the new branch, as its plan's would be.
        if !row.ready {
            let pointed = Pointed {
                set: set!("folders"; "toward" => toward.clone()),
                payload: fields! { "toward" => toward },
            };
            let said = format!("{name} works toward {base} now: its worktree starts from it.");
            done.said.push(said.clone());
            self.pointed(row, moves.ask, pointed, said).await?;
            return Ok(Went::Moved);
        }
        // Only the folder as the task left it: on its branch, or, with none yet, detached. Anything else (a rebase stopped
        // halfway, a branch switched to by hand) stays as it is, said so, with nothing staged, committed or moved.
        let on = git.current_branch(path).await;
        if on.as_ref() != row.branched.then_some(&row.branch) {
            let on = on.map_or_else(|| "on no branch".to_owned(), |on| format!("on {on}"));
            let its = if row.branched {
                format!("on its branch, {}", row.branch)
            } else {
                "detached where it started".to_owned()
            };
            let why = format!(
                "{name}’s folder is {on}, not {its}: it stays as it is until it is back there."
            );
            return Err(Failed::Refused(why.into()));
        }
        // A copy with no branch yet keeps what it hasn't committed as it moves, where git can carry it; a branch has it
        // committed first, where whoever asked isn't its lead, which can commit it itself.
        let left = if row.branched {
            self.local.left_in(&row.id, path).await?
        } else {
            Vec::new()
        };
        if !left.is_empty() {
            if !moves.commit_left {
                let files = files_word(&left);
                let why =
                    format!("Commit what's changed in {name} first ({files}): then it moves.");
                return Err(Failed::Refused(why.into()));
            }
            self.commits_left(row, &left, &base).await?;
        }
        let start = start_commit_of(git, &row.repository, &base, &remote, false).await?;
        let head = git.commit_of(path, "HEAD").await?;
        if !row.branched {
            self.moves_copy(row, moves.ask, (toward, &base), (&start, &head), done)
                .await?;
            return Ok(Went::Moved);
        }
        let to = To {
            toward,
            base,
            start,
            head,
            left: !left.is_empty(),
        };
        self.moves_branch(row, moves.ask, to, done).await
    }

    /// A copy with no branch yet (a quick task's, a prototype's), nothing of it committed: it moves to where the new branch is,
    /// what git ignores (its scratch folder, its setup's files) staying as it is.
    async fn moves_copy(
        &self,
        row: &Row,
        ask: &str,
        (toward, base): (Option<String>, &str),
        (start, head): (&StartCommit, &str),
        done: &mut Retargeted,
    ) -> Result<(), Failed> {
        let name = &row.name;
        if row
            .base_commit
            .as_ref()
            .is_some_and(|commit| commit != head)
        {
            let why = format!(
                "{name} has commits of its own and no branch for them yet: it takes one as its lead’s turn ends, and then it moves."
            );
            return Err(Failed::Refused(why.into()));
        }
        // Never over a file git ignores here that the new branch tracks, a setup's or the scratch folder's: refused, said so.
        let to = start.base_commit.as_str();
        let switching = ["switch", "--quiet", "--no-overwrite-ignore", "--detach", to];
        self.git.git(&row.path, switching).await?;
        let pointed = Pointed {
            set: set!("folders";
                "toward" => toward.clone(),
                "base_ref" => start.base_ref.clone(),
                "base_commit" => to.to_owned(),
            ),
            payload: fields! { "toward" => toward },
        };
        let said = format!("{name} works toward {base} now: its copy starts from it.");
        done.said.push(said.clone());
        self.pointed(row, ask, pointed, said).await
    }

    /// The change's branch moved: rebased onto the new one where nothing of it was pushed; else its own commits picked onto a
    /// fresh branch from there.
    async fn moves_branch(
        &self,
        row: &Row,
        ask: &str,
        to: To,
        done: &mut Retargeted,
    ) -> Result<Went, Failed> {
        let (git, path, name) = (&self.git, row.path.as_path(), &row.name);
        let start = to.start.base_commit.as_str();
        let from = row.base_commit.as_deref().unwrap_or(&to.head);
        let own = self
            .own_commits(path, &format!("{from}..{}", to.head))
            .await?;
        let its = row.clone();
        let open = self
            .read(move |connection| open_of(connection, &its))
            .await?;
        let mut stopped = Vec::new();
        let branch = if open.is_none() {
            stopped = self.rebases(row, (start, from), &to.base).await?;
            done.conflicts.extend(stopped.iter().cloned());
            row.branch.clone()
        } else {
            match self.picks_fresh(row, start, &own).await? {
                Ok(fresh) => fresh,
                Err(files) => {
                    // Put back as it was: nothing is left for its lead to resolve, which `conflicts` is for, and `said` says why.
                    done.said.push(format!(
                        "{name} still works toward {}: its commits conflict with {} in {}.",
                        row.toward_words(),
                        to.base,
                        files_word(&files)
                    ));
                    return Ok(Went::Stays);
                }
            }
        };
        let now = git.commit_of(path, "HEAD").await?;
        let copies = if stopped.is_empty() {
            self.own_commits(path, &format!("{start}..{now}")).await?
        } else {
            Vec::new()
        };
        let mut rewritten = Vec::new();
        if copies.len() == own.len() {
            let pairs = own.iter().cloned().zip(copies);
            rewritten = pairs.map(|(old, new)| (old, Json::from(new))).collect();
        }
        let mut payload = fields! {
            "toward" => to.toward.clone(),
            "from" => row.branch.as_str(),
            "branch" => branch.as_str(),
            "rewritten" => Json::Fields(rewritten),
        };
        if let Some(open) = &open {
            payload.set_before("left", open.url.as_str(), &[]);
        }
        let pointed = Pointed {
            set: set!("folders";
                "toward" => to.toward.clone(),
                "base_ref" => to.start.base_ref.clone(),
                "base_commit" => start.to_owned(),
                "branch" => branch.clone(),
            ),
            payload,
        };
        self.keeps_moved(row, ask, pointed, open.as_ref()).await?;
        let commits = commits_word(own.len() as u64);
        let base = &to.base;
        let mut said = match &open {
            Some(open) => {
                if !row.held {
                    done.opens.push(row.id.clone());
                }
                format!(
                    "{name} works toward {base} now, on {branch}: its {commits} cherry-picked from {}. PR #{} still goes into {}: close it once the new one is open.",
                    row.branch,
                    open.number,
                    row.toward_words()
                )
            }
            None if stopped.is_empty() => {
                format!("{name} works toward {base} now: its {commits} rebased onto it.")
            }
            None => format!(
                "{name} works toward {base} now, but rebasing onto it stopped on conflicts in {}.",
                files_word(&stopped)
            ),
        };
        if to.left {
            said.push_str(" What it hadn’t committed went in first, as a work in progress.");
        }
        done.said.push(said.clone());
        let severity = if stopped.is_empty() {
            "info"
        } else {
            "warning"
        };
        self.notices(row, severity, said).await?;
        Ok(Went::Moved)
    }

    async fn keeps_moved(
        &self,
        row: &Row,
        ask: &str,
        pointed: Pointed,
        open: Option<&Open>,
    ) -> Result<(), Failed> {
        let (its, ask) = (row.clone(), ask.to_owned());
        let left = open.map(|open| open.id.clone());
        let system = self.instance.system_id.clone();
        let write = move |writing: &Writing<'_>| {
            point(writing, &system, &its, &ask, &pointed)?;
            // The old pull request stays open on its host, for the person to close: Althar follows it no more. The new one is
            // marked to open, with the move, so a restart before it has opens it all the same.
            if let Some(left) = &left {
                let at = writing.timestamp()?;
                let columns = set!("external_links"; "listening" => 0_i64, "updated_at" => at);
                writing.change(left, &columns)?;
                if !its.held {
                    let opening = sql!("UPDATE folders SET toward_opening = 1 WHERE id = ?1");
                    writing.run(opening, [&its.id])?;
                }
            }
            Ok::<_, ActError>(())
        };
        Ok(self.ledger.write(None, write).await?)
    }

    /// Rebases a branch nothing of which was pushed, its commits written as the person's or Althar's: the files it stopped on. A
    /// conflict stops it there, for the lead to finish; anything else puts it back as it was.
    async fn rebases(
        &self,
        row: &Row,
        (onto, from): (&str, &str),
        base: &str,
    ) -> Result<Vec<String>, Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let who = self.committer_of(row).await?;
        let rebasing = ["rebase", "--onto", onto, from];
        if git.outcome_with(who, path, rebasing).await.is_ok() {
            return Ok(Vec::new());
        }
        let unmerged = ["diff", "--name-only", "--diff-filter=U", "-z"];
        let stopped = names(&git.outcome(path, unmerged).await.stdout);
        if stopped.is_empty() {
            git.outcome(path, ["rebase", "--abort"]).await;
            let why = format!(
                "{} couldn’t be rebased onto {base}, so it still works toward {}, as it was.",
                row.name,
                row.toward_words()
            );
            return Err(Failed::Refused(why.into()));
        }
        Ok(stopped)
    }

    /// Picks a pushed branch's own commits onto a fresh one from the new start, as its pull request can't change its history: the
    /// branch, or the files they conflict in, with the folder back as it was.
    async fn picks_fresh(
        &self,
        row: &Row,
        start: &str,
        own: &[String],
    ) -> Result<Result<String, Vec<String>>, Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let mut fresh = format!("{}-2", row.branch);
        let mut n = 3;
        while git.branch_exists(path, &fresh).await {
            fresh = format!("{}-{n}", row.branch);
            n += 1;
        }
        git.git(path, ["checkout", "-q", "-b", &fresh, start])
            .await?;
        let picked = async {
            let who = self.committer_of(row).await?;
            self.pick_onto(path, own, &who).await
        };
        let picked = picked.await;
        if !matches!(picked, Ok(None)) {
            git.outcome(path, ["checkout", "-q", &row.branch]).await;
            git.outcome(path, ["branch", "-D", &fresh]).await;
        }
        Ok(match picked? {
            None => Ok(fresh),
            Some(files) => Err(files),
        })
    }
}

/// Where a branch goes.
struct To {
    toward: Option<String>,
    base: String,
    start: StartCommit,
    head: String,
    /// Something it held was committed first.
    left: bool,
}

impl Changes {
    /// A task's change pointed at another branch, asked and nothing more: its folders keep the branch asked for
    /// (`toward_asked`, as `refs/heads/<name>`, so a branch named `origin/topic` stays that one; empty for the default) and the
    /// ask's own id. None where it works toward that already, with nothing else asked.
    pub(crate) async fn ask_toward(
        &self,
        task_id: &str,
        asked: Option<&str>,
        change: Option<&str>,
        actor_id: &str,
    ) -> Result<Option<AskedToward>, Failed> {
        let listening = &self.0.listening;
        listening
            .asks_toward(task_id, asked, change, actor_id)
            .await
    }

    /// Whether each branch an ask names is there to work toward, fetched now: what is looked at as soon as it is asked, while
    /// its lead's turn may still run, so a branch the host hasn't got is said at once. Nothing where the ask was let go.
    pub(crate) async fn check_toward(
        &self,
        task_id: &str,
        change: Option<&str>,
        ask: &str,
    ) -> Result<(), Failed> {
        self.0.listening.checks_toward(task_id, change, ask).await
    }

    /// An ask to work toward a branch let go, done or given up: in one statement, only where no later ask took its place.
    pub(crate) async fn toward_settled(
        &self,
        task_id: &str,
        change: Option<&str>,
        ask: &str,
    ) -> Result<(), Failed> {
        let listening = &self.0.listening;
        let device = listening.instance.device_id.clone();
        let (task, change, ask) = (
            task_id.to_owned(),
            change.map(str::to_owned),
            ask.to_owned(),
        );
        let write = move |writing: &Writing<'_>| {
            writing.run(
                sql!("UPDATE folders SET toward_asked = NULL, toward_asked_id = NULL, revision = revision + 1
                  WHERE task_id = ?1 AND device_id = ?2 AND name IS ?3 AND toward_asked_id = ?4"),
                (&task, &device, &change, &ask),
            )?;
            Ok::<_, ActError>(())
        };
        Ok(listening.ledger.write(None, write).await?)
    }

    /// A task's change moved to the branch an ask names, at whatever stage: a worktree still to be made is made from it; a copy
    /// with no branch yet moves there; a branch is rebased, or, pushed, its own commits picked onto a fresh one, whose pull
    /// request is marked to open (`toward_opening`) in the same transaction. Its own commits are what it has past where it
    /// started; each it rewrites is kept beside its copy (`rewritten`), so the mark of what its last review read moves with it.
    pub(crate) async fn retarget(
        &self,
        task_id: &str,
        change: Option<&str>,
        moves: MovesToward<'_>,
    ) -> Result<Retargeted, Failed> {
        let listening = &self.0.listening;
        // Its checkouts held, as giving one back holds them, from the look at where each folder is until git is done with it.
        let moving = Box::pin(listening.retargets(task_id, change, moves));
        listening
            .local
            .holding_checkouts_of(task_id, moving)
            .await?
    }

    /// Opens the pull requests of changes moved onto fresh branches: the folders in `only`, and nothing else of the task's.
    pub(crate) async fn open_toward(
        &self,
        (project_id, task_id, run_id): (&str, &str, &str),
        only: &[String],
    ) -> Result<(), Failed> {
        let of = super::publishing::Of {
            project_id,
            task_id,
            run_id,
            again: false,
            end: althar_rt_store::plan_parameters::TaskEnd::Draft,
            shipping: None,
            up_to: None,
            only: Some(only),
        };
        let listening = &self.0.listening;
        // A move onto its next branch that a stop kept from the record, and a base a history rewrite pruned, are taken up first.
        listening.take_up_in(task_id).await?;
        listening.bases_found(task_id).await?;
        let published = Box::pin(listening.publish(of)).await;
        // What opened is asked about at once, as after any opening, one of several before a host's no included.
        let opened = |one: &Published| matches!(one.did, Did::Opened(_));
        let opened = published.as_ref().map(|all| all.iter().any(opened));
        if opened.unwrap_or(only.len() > 1) {
            self.0.wake.offer(Some(task_id.to_owned()));
        }
        published.map(drop)
    }
}
