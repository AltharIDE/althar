//! What a task's lead does with git, followed rather than forbidden (a task is a conversation plus parts; `followBranches`,
//! `adoptOpen`, packages/runtime/src/workflow/changes/shipping.ts). A folder it left on another branch makes that branch a
//! change of the task's, working toward what the change it left did; the change it left keeps its branch and pull request, with
//! no folder (`away`) until it is worked on again. One left detached, or on the branch its change works toward, gets a line in
//! its thread, once, and the lead puts it right. A change with no open pull request recorded takes one its host has from its
//! own branch into what it works toward, opened by `gh pr create`, an MCP server or on the website.

use std::path::PathBuf;

use althar_connectors::model::ChangeState;
use althar_domain::{AggregateType, kinds};
use althar_git::forks::work_remotes;
use althar_git::remotes::Which;
use althar_kit::js::patterns;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::connections::HostOf;
use althar_rt_place::task_kinds::quick_in;
use althar_rt_store::cards::touch_task;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::attach::Attaches;
use super::hands::Turns;
use super::holding::Holdable;
use super::turns::Listening;
use crate::failed::Failed;

patterns! {
    COMMIT = new(r"^[0-9a-f]{40,64}$");
}

/// A change of the task's with its folder here.
#[derive(Clone)]
struct Row {
    id: String,
    project_id: String,
    binding_id: String,
    path: PathBuf,
    branch: String,
    name: Option<String>,
    toward: Option<String>,
    base_ref: Option<String>,
    base_commit: Option<String>,
    setup: Option<String>,
    /// The branch it works toward: its own, or its repository's.
    target: String,
    thread_id: String,
}

impl Row {
    fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.branch)
    }

    fn at(&self) -> At {
        At::of(&self.project_id, &self.thread_id)
    }
}

/// A change with no open pull request recorded, its folder here.
struct Unopened {
    path: PathBuf,
    branch: String,
    target: String,
    remotes: Vec<String>,
    at: At,
}

fn branched(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Row>, ReadError> {
    rows(
        connection,
        "SELECT w.id, w.project_id, w.binding_id, w.path, w.branch, w.name, w.toward, w.base_ref, w.base_commit, w.setup,
              coalesce(w.toward, b.default_base_ref, 'main') AS target,
              (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task') AS thread_id
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state = 'ready'
              AND w.reviewing IS NULL AND w.branched_at IS NOT NULL AND w.kind IS NOT 'checkout'
            ORDER BY w.created_at, w.rowid",
        [task_id, device_id],
        |row| {
            Ok(Row {
                id: row.get(0)?,
                project_id: row.get(1)?,
                binding_id: row.get(2)?,
                path: row.get::<_, String>(3)?.into(),
                branch: row.get(4)?,
                name: row.get(5)?,
                toward: row.get(6)?,
                base_ref: row.get(7)?,
                base_commit: row.get(8)?,
                setup: row.get(9)?,
                target: row.get(10)?,
                thread_id: row.get(11)?,
            })
        },
    )
}

fn unopened(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Unopened>, ReadError> {
    rows(
        connection,
        "SELECT w.path, w.branch, coalesce(w.toward, b.default_base_ref, 'main') AS target, b.remote_fingerprints AS remotes,
              (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task') AS thread_id, w.project_id
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state = 'ready'
              AND w.reviewing IS NULL AND w.branched_at IS NOT NULL
              AND NOT EXISTS (SELECT 1 FROM repository_changes c JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change'
                  AND l.task_id = w.task_id
                WHERE c.folder_id = w.id AND l.state = 'open')
              AND EXISTS (SELECT 1 FROM tasks k WHERE k.id = w.task_id AND k.state IN ('open', 'draft'))",
        [task_id, device_id],
        |row| {
            let remotes: String = row.get(3)?;
            Ok(Unopened {
                path: row.get::<_, String>(0)?.into(),
                branch: row.get(1)?,
                target: row.get(2)?,
                remotes: serde_json::from_str(&remotes).unwrap_or_default(),
                at: At::of(&row.get::<_, String>(5)?, &row.get::<_, String>(4)?),
            })
        },
    )
}

fn notice(severity: &'static str, title: String) -> Content {
    content!(Notice;
        "source" => "runtime",
        "severity" => severity,
        "title" => title,
        "description" => Json::Null,
    )
}

/// The change a folder was left for, as one write has it: another of the task's takes the folder back, else the branch is a
/// new change, and says so.
struct Switched {
    row: Row,
    task_id: String,
    device_id: String,
    system_id: String,
    /// The branch it is on.
    now: String,
    /// Where that branch left what the change works toward, where git can say.
    met: Option<String>,
    /// Its head, where some of its commits are the person's own: they wait for Ship.
    theirs: Option<String>,
}

impl Switched {
    fn record(
        &self,
        writing: &Writing<'_>,
        (id, revision): (&str, i64),
        kind: &'static str,
        payload: Json,
    ) -> Result<(), ActError> {
        writing.record(&Fact {
            project_id: Some(&self.row.project_id),
            aggregate_type: AggregateType::Folder,
            aggregate_id: id,
            revision,
            kind,
            payload,
            actor_id: &self.system_id,
            command_id: None,
        })?;
        Ok(())
    }

    /// Another change of the task's on that branch.
    fn other(&self, writing: &Writing<'_>) -> Result<Option<String>, ActError> {
        let row = &self.row;
        writing.read(|connection| {
            first(
                connection,
                "SELECT id FROM folders WHERE task_id = ?1 AND device_id = ?2 AND binding_id = ?3
                    AND branch = ?4 AND reviewing IS NULL AND id <> ?5 LIMIT 1",
                [
                    &self.task_id,
                    &self.device_id,
                    &row.binding_id,
                    &self.now,
                    &row.id,
                ],
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })
    }

    fn keep(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        let (row, now) = (&self.row, self.now.as_str());
        let other = self.other(writing)?;
        let away = writing.change(&row.id, &set!("folders"; "state" => "away".to_owned()))?;
        self.record(
            writing,
            (&row.id, away),
            "folder.folder_left",
            fields! { "to" => now },
        )?;
        let Some(other) = other else {
            self.begin(writing)?;
            let name = row.name();
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("New change · {now}, on {now}."),
                "description" => format!("Its lead switched {name}'s folder to it. {name} keeps its branch and pull request."),
                "step" => fields! {
                    "kind" => "new_change",
                    "name" => now,
                    "branch" => now,
                    "toward" => Json::Null,
                    "by" => "git",
                },
            );
            add_item(writing, &row.at(), &said)?;
            return touch_task(writing, &self.task_id);
        };
        let set = set!("folders"; "state" => "ready".to_owned(), "path" => row.path.to_string_lossy().into_owned());
        let back = writing.change(&other, &set)?;
        self.record(
            writing,
            (&other, back),
            "folder.folder_back",
            fields! { "from" => row.branch.as_str() },
        )?;
        touch_task(writing, &self.task_id)
    }

    /// The branch's own change, in the folder the one it left was set up in: set up already.
    fn begin(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        let (row, now, at) = (&self.row, self.now.as_str(), writing.timestamp()?);
        let id = writing.id::<kinds::Folder>()?;
        writing.insert(&set!("folders";
            "id" => id.clone(),
            "project_id" => row.project_id.clone(),
            "task_id" => self.task_id.clone(),
            "binding_id" => row.binding_id.clone(),
            "device_id" => self.device_id.clone(),
            "access" => "write".to_owned(),
            "path" => row.path.to_string_lossy().into_owned(),
            "base_ref" => row.base_ref.clone(),
            "base_commit" => self.met.clone().or_else(|| row.base_commit.clone()),
            "branch" => now.to_owned(),
            "state" => "ready".to_owned(),
            "created_at" => at.clone(),
            "branched_at" => at.clone(),
            "setup" => row.setup.clone(),
            "name" => now.to_owned(),
            "toward" => row.toward.clone(),
        ))?;
        let started = fields! {
            "name" => now,
            "branch" => now,
            "toward" => row.toward.clone(),
            "followed" => row.id.as_str(),
        };
        self.record(writing, (&id, 1), "folder.change_started", started)?;
        let Some(head) = &self.theirs else {
            return Ok(());
        };
        let held = writing.change(&id, &set!("folders"; "held_at" => at))?;
        let payload = fields! { "from" => self.met.clone(), "head" => head.as_str() };
        self.record(writing, (&id, held), "folder.held_for_ship", payload)
    }
}

impl Listening {
    /// Each of the task's folders its lead left on another branch than its change's is that branch's change from here on.
    pub(super) async fn follow_branches(&self, task_id: &str) -> Result<(), Failed> {
        // Althar's own branch for its next pull request, which a stop kept from the record, is no change of its lead's.
        self.take_up_in(task_id).await?;
        let (device, task) = (self.instance.device_id.clone(), task_id.to_owned());
        let read = self.read(move |connection| branched(connection, &device, &task));
        for row in read.await? {
            if !row.path.exists() {
                continue;
            }
            let now = self.branch_in(&row.path).await?;
            if now.as_deref() == Some(row.branch.as_str()) {
                continue;
            }
            let now = match now {
                Some(now) if now != row.target => now,
                now => {
                    self.say_off_its_branch(&row, now).await?;
                    continue;
                }
            };
            let met = ["merge-base", "HEAD", &row.target];
            let met = self.git.outcome(&row.path, met).await.stdout;
            let met = Some(met).filter(|met| COMMIT.test(met));
            let theirs = self.is_theirs_on(task_id, &row, met.as_deref()).await?;
            let switched = Switched {
                task_id: task_id.to_owned(),
                device_id: self.instance.device_id.clone(),
                system_id: self.instance.system_id.clone(),
                now,
                met,
                theirs,
                row,
            };
            let keeping = move |writing: &Writing<'_>| switched.keep(writing);
            self.ledger.write(None, keeping).await?;
        }
        Ok(())
    }

    /// The head of a branch its lead switched a folder to that has commits the person wrote, as one of their own has: theirs to
    /// send, as those they make by hand in a task's folder are. None of a quick task's ship.
    async fn is_theirs_on(
        &self,
        task_id: &str,
        row: &Row,
        met: Option<&str>,
    ) -> Result<Option<String>, Failed> {
        let Some(met) = met else {
            return Ok(None);
        };
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let (id, now) = (row.id.clone(), self.now());
        let read = self.read(move |connection| {
            let quick = format!(
                "SELECT 1 FROM tasks k WHERE k.id = ?1 AND {}",
                quick_in("k")
            );
            let quick: Option<i64> = first(connection, &quick, [&task], |row| row.get(0))?;
            let mut all = Holdable::of_task(connection, &device, &task)?.into_iter();
            let left = all.find(|one| one.id == id && quick.is_none());
            Ok((left, Turns::of(connection, &task, now)?))
        });
        let (Some(left), turns) = read.await? else {
            return Ok(None);
        };
        let mut refs = self.base_refs_of(&left).await;
        refs.push(format!("refs/heads/{}", row.branch));
        let head = self.git.commit_of(&row.path, "HEAD").await?;
        let by_hand = self.by_hand(&row.path, (met, &head), &refs, &turns).await;
        Ok(by_hand.then_some(head))
    }

    /// Where a change's folder is on no branch, or on the one it works toward, for its lead to put right.
    async fn say_off_its_branch(&self, row: &Row, now: Option<String>) -> Result<(), Failed> {
        let (name, branch) = (row.name(), &row.branch);
        let title = match &now {
            None => {
                format!("The folder of {name} is on no branch: its lead puts it back on {branch}.")
            }
            Some(now) => format!(
                "The folder of {name} is on {now}, the branch its change works toward: its lead puts it back on {branch}."
            ),
        };
        let key = format!("{}:{}", row.id, now.unwrap_or_default());
        let kind = format!("The folder of {name} is on ");
        self.say_once(key, &kind, row.at(), notice("warning", title))
            .await
    }

    /// A line about a change's folder or a pull request from its branch, said once: once a launch, and not where the last line
    /// its thread has of the same kind (`kind`, how its title begins), of what isn't undone, says it already, as what follows a
    /// turn's end an earlier launch said may be given again after a restart. A line of the kind said between the two lets it be
    /// said again: a folder off its branch again, after it was somewhere else, is told again.
    async fn say_once(&self, key: String, kind: &str, at: At, said: Content) -> Result<(), Failed> {
        if self.ends.has_said(&key) {
            return Ok(());
        }
        // The kind as its title begins in a notice as it is written, read whole rather than into.
        let written = Json::from(kind).text();
        let begins = format!(
            "\"title\":{}",
            written.strip_suffix('"').unwrap_or(&written)
        );
        let saying = move |writing: &Writing<'_>| {
            let last: Option<String> = writing.read(|connection| {
                first(
                    connection,
                    "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'notice' AND undone_at IS NULL
                        AND instr(content, ?2) > 0
                        ORDER BY sequence DESC LIMIT 1",
                    [&at.thread_id, &begins],
                    |row| row.get(0),
                )
                .map_err(ActError::from)
            })?;
            if last.as_deref() != Some(&said.stored()) {
                add_item(writing, &at, &said)?;
            }
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, saying).await?;
        self.ends.said(key);
        Ok(())
    }

    /// A change with no open pull request recorded takes the one its host has from its own branch into what it works toward;
    /// whether any did.
    pub(super) async fn adopt_open(&self, task_id: &str) -> Result<bool, Failed> {
        let (device, task) = (self.instance.device_id.clone(), task_id.to_owned());
        let read = self.read(move |connection| unopened(connection, &device, &task));
        let mut adopted = false;
        for row in read.await? {
            if !row.path.exists() {
                continue;
            }
            let named = self.git.named_remotes(&row.path, Which::Fetch).await;
            let named = named.unwrap_or_default();
            let remotes = match self.git.forks().fork_of(&named) {
                None => work_remotes(&named, &row.remotes),
                Some(fork) => vec![fork.fork.url],
            };
            let how = HostOf { from_cli: false };
            let Ok(Some(found)) = self.connections.host_of(&remotes, how).await else {
                continue;
            };
            let Ok(repository) = found.host.repository(&found.path).await else {
                continue;
            };
            let open = found.host.find_change(&repository, &row.branch, None).await;
            let Ok(Some(pull)) = open else {
                continue;
            };
            if pull.state != ChangeState::Open {
                continue;
            }
            // One from the change's branch into another base, such as a backport, isn't the change's: named in a line, not taken.
            let words = found.host.words();
            let name = format!("{} {}{}", words.short, words.prefix, pull.number);
            let target = &pull.target;
            if *target != row.target {
                let kind = format!("{name}, from ");
                let title = format!(
                    "{name}, from {} into {target}, isn't taken as its change's: attach it if it is.",
                    row.branch
                );
                let key = format!("{}:other", pull.url);
                self.say_once(key, &kind, row.at, notice("info", title))
                    .await?;
                continue;
            }
            match self.take(task_id, &pull.url, pull.number.to_string()).await {
                Ok(taken) => adopted |= taken,
                Err(error) => {
                    tracing::warn!(%error, "Could not take a pull request opened from a change’s branch");
                }
            }
        }
        Ok(adopted)
    }

    /// Attaches the task to the pull request from its own branch: by its number where the task has one repository, as it is that
    /// repository's; else by its link.
    async fn take(&self, task_id: &str, url: &str, number: String) -> Result<bool, Failed> {
        let task = task_id.to_owned();
        let several = "SELECT count(DISTINCT binding_id) > 1 FROM folders WHERE task_id = ?1 AND access = 'write' AND reviewing IS NULL";
        let read =
            self.read(move |connection| first(connection, several, [task], |row| row.get(0)));
        let asked = match read.await? {
            Some(true) => url.to_owned(),
            _ => format!("#{number}"),
        };
        let attaching = Box::pin(self.attach(task_id, &asked, Attaches::Found));
        let attaching = Box::pin(self.attaching.with_lock("", attaching));
        let attached = self.locks.with_lock(task_id, attaching).await?;
        Ok(!attached.asks)
    }
}
