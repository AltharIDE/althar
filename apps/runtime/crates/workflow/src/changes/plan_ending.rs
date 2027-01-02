//! A plan's own ending: what its run committed published as the plan says, by the run's `publish` step (`publishForStep`,
//! packages/runtime/src/workflow/runs/runs.ts; stepPublishing.ts beside changePublishing.ts): each branch up to the commit it was
//! on as the step first published, kept with its attempt. Tried again, as once the person put right what stopped it, the same
//! goes up, and what was committed since is held for Ship, as it is had the pull request opened the first time; so it is where
//! the run ends with no publishing, as the person going on without it. What the step keeps of what came of it, and what its
//! thread shows, is the run's to write.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, set, sql};
use althar_rt_store::ReadError;
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_store::reads::first;

use super::ahead::{Ahead, Standing};
use super::cut_short;
use super::hands::open_of;
use super::open_change::{opened_of, summary_of};
use super::publishing::{Did, Of, Published, UpTo};
use super::pushed::behind_any;
use super::reaching::on_worker;
use super::shipping::{Heads, head_of};
use super::turns::Listening;
use crate::failed::Failed;

/// Whose ending it is: a run of the task, at its attempt to publish.
#[derive(Clone, Debug)]
pub struct Ending {
    pub run_id: String,
    pub attempt_id: String,
    pub end: TaskEnd,
    /// Whether a pull request of it opened, though the rest may fail after: said as it does, for whoever is to ask about it.
    pub opened: Arc<AtomicBool>,
}

/// What came of it.
#[derive(Clone, Debug)]
pub struct Ended {
    /// In words, as its thread says it.
    pub summary: String,
    /// The pull request it opened, for the thread to show: the first of several.
    pub change: Option<Json>,
    /// What it did in each repository, as the step keeps it.
    pub published: Json,
}

pub(super) fn published_json(published: &[Published]) -> Json {
    let one = |one: &Published| {
        let kind = match &one.did {
            Did::Opened(_) => "opened",
            Did::Pushed(_) => "pushed",
            Did::Nothing => "nothing",
            Did::Branch => "branch",
            Did::Kept(_) => "kept",
        };
        let change = match &one.did {
            Did::Opened(opened) => Some(opened.shown()),
            _ => None,
        };
        let branch = match &one.did {
            Did::Pushed(branch) => Some(branch.clone()),
            _ => None,
        };
        let attached = match &one.did {
            Did::Opened(opened) => opened.attached.then_some(true),
            _ => None,
        };
        let kept = match &one.did {
            Did::Kept(name) => Some(name.clone()),
            _ => None,
        };
        fields! {
            "kind" => kind,
            "change" if change,
            "attached" if attached,
            "branch" if branch,
            "pullRequest" if kept,
            "left" => one.left.clone(),
            "repository" => one.repository.as_str(),
        }
    };
    Json::List(published.iter().map(one).collect())
}

/// The commits said in `heads`, by folder.
fn heads_of(of: &str, heads: &Json) -> Result<Heads, ReadError> {
    let one = |(folder, head): &(String, Json)| match head {
        Json::Text(head) => Some((folder.clone(), head.clone())),
        _ => None,
    };
    let heads: Option<Heads> = heads.fields().unwrap_or_default().iter().map(one).collect();
    heads.ok_or_else(|| {
        let of = format!("what {of} was to send");
        ReadError::unreadable(of, "a commit isn't text".to_owned())
    })
}

fn heads_json(heads: &Heads) -> Json {
    let one = |(folder, head): &(String, String)| (folder.clone(), Json::from(head.as_str()));
    Json::Fields(heads.iter().map(one).collect())
}

/// What the run's step was to send: as its last attempt to publish kept it, else as its end did when it stopped before that.
fn sent_before(connection: &Connection, run_id: &str) -> Result<Option<Heads>, ReadError> {
    let last: Option<String> = first(
        connection,
        "SELECT a.input FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            JOIN workflow_executions e ON e.id = n.execution_id
            WHERE e.run_id = ?1 AND n.node_key = 'publish' AND json_type(a.input, '$.heads') = 'object'
            ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1",
        [run_id],
        |row| row.get(0),
    )?;
    let (kept, name) = match last {
        Some(input) => (Some(input), "heads"),
        None => {
            let run = "SELECT parameters FROM runs WHERE id = ?1";
            let parameters = first(connection, run, [run_id], |row| row.get(0))?;
            (parameters, "sends")
        }
    };
    let Some(kept) = kept else {
        return Ok(None);
    };
    let kept = Json::parse(&kept).map_err(|error| {
        ReadError::unreadable(format!("what {run_id} was to send"), error.to_string())
    })?;
    (kept.get(name))
        .map(|heads| heads_of(run_id, heads))
        .transpose()
}

/// Whether the task's last run has yet to send what its step was to: its publishing waits on the person, or it was stopped so.
/// What is committed meanwhile is no step's, and nothing but the run sends any of it.
pub(super) fn step_owes(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let owes: Option<()> = first(
        connection,
        "SELECT 1 FROM runs r WHERE r.id = (SELECT id FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1)
            AND r.state IN ('running', 'suspended') AND json_type(r.parameters, '$.ships') IS NULL
            AND (json_type(r.parameters, '$.sends') = 'object' OR EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
              JOIN workflow_executions e ON e.id = n.execution_id
              WHERE e.run_id = r.id AND n.node_key = 'publish' AND json_type(a.input, '$.heads') = 'object'))",
        [task_id],
        |_| Ok(()),
    )?;
    Ok(owes.is_some())
}

impl Listening {
    /// What each of the task's open pull requests has of its branch, by folder; one that can't be told isn't among them.
    async fn there(&self, task_id: &str) -> Result<HashMap<String, String>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let open = self.read(move |connection| open_of(connection, &device, &task));
        let mut there = HashMap::new();
        for one in open.await?.into_iter().filter(|one| one.path.exists()) {
            let known = [one.sent.as_deref(), one.seen.head_sha()];
            let Ahead { standing, .. } = self.ahead_of(&one.path, None, &known).await?;
            if let Standing::Ahead { from, .. } = standing {
                there.insert(one.folder.id, from);
            }
        }
        Ok(there)
    }

    /// The commits a step sends, by folder: what it first was to, `before`, but where that can't go up any more, as its lead
    /// having mended the branch since.
    async fn step_heads(&self, task_id: &str, before: Option<&Heads>) -> Result<Heads, Failed> {
        let (over, there) = match before {
            None => (Vec::new(), HashMap::new()),
            Some(before) => (
                self.overtaken(task_id, before).await?,
                self.there(task_id).await?,
            ),
        };
        let mut heads = Heads::new();
        for (folder, path, branch) in self.worktrees_of(task_id).await? {
            let pinned = before.map(|before| head_of(before, &folder));
            let head = match pinned {
                Some(None) => continue,
                Some(Some(pinned)) if !over.contains(&folder) => {
                    // Sent already, by an earlier try or its lead since: nothing older goes there.
                    let credited = self.memory.as_credited(pinned).await;
                    let credited: Vec<_> = credited.iter().map(String::as_str).collect();
                    match there.get(&folder) {
                        Some(there)
                            if behind_any(&self.git, &path, &credited, &[there.as_str()]).await =>
                        {
                            there.clone()
                        }
                        _ => pinned.to_owned(),
                    }
                }
                _ => {
                    let branch = format!("refs/heads/{branch}");
                    self.git.commit_of(&path, &branch).await?
                }
            };
            heads.push((folder, head));
        }
        Ok(heads)
    }

    /// Keeps what a run whose end stopped before its publishing could, on the run: each branch as it is now, before anything more
    /// is committed. A task on a worker has its work there yet, so nothing here says what it was to send.
    pub(super) async fn keep_sends(&self, task_id: &str, run_id: &str) -> Result<(), Failed> {
        let (task, run) = (task_id.to_owned(), run_id.to_owned());
        let known = self.read(move |connection| {
            Ok(sent_before(connection, &run)?.is_some() || on_worker(connection, &task)?)
        });
        if known.await? {
            return Ok(());
        }
        let sends = heads_json(&self.step_heads(task_id, None).await?).text();
        let run = run_id.to_owned();
        let keeping = move |writing: &Writing<'_>| {
            writing.run(
                sql!("UPDATE runs SET parameters = json_set(parameters, '$.sends', json(?1)), revision = revision + 1 WHERE id = ?2"),
                (sends, run),
            )
        };
        self.ledger.write(None, keeping).await?;
        Ok(())
    }

    /// Holds for Ship, in every folder, what was committed past what the run's step was to send, as its publishing goes on after
    /// it waited or the run ends without it. None where that isn't known.
    pub(super) async fn hold_past_step(&self, task_id: &str, run_id: &str) -> Result<(), Failed> {
        let run = run_id.to_owned();
        let before = self.read(move |connection| sent_before(connection, &run));
        let Some(before) = before.await? else {
            return Ok(());
        };
        let mut there = self.there(task_id).await?;
        let mut from = HashMap::new();
        for (folder, path, branch) in self.worktrees_of(task_id).await? {
            let Some(pinned) = head_of(&before, &folder) else {
                continue;
            };
            let sent = self.memory.as_credited(pinned).await;
            // Where it was as the step ended, nothing came since, though what is there may not have gone up.
            let now = format!("refs/heads/{branch}");
            if sent.contains(&self.git.commit_of(&path, &now).await?) {
                continue;
            }
            let known: Vec<_> = sent.iter().map(String::as_str).collect();
            let at = match there.remove(&folder) {
                Some(there) if behind_any(&self.git, &path, &known, &[there.as_str()]).await => {
                    there
                }
                _ => (sent.last()).map_or_else(|| pinned.to_owned(), Clone::clone),
            };
            from.insert(folder, at);
        }
        let folders: Vec<_> = from.keys().cloned().collect();
        let mut unheld = self.hold_after_turn(task_id, &from).await?;
        for folder in &folders {
            unheld.of(folder)?;
        }
        Ok(())
    }

    /// Publishes it, unless its run was stopped while it waited for the task.
    pub(super) async fn publish_ending(
        &self,
        task_id: &str,
        ending: Ending,
    ) -> Result<Ended, Failed> {
        let Ending {
            run_id,
            attempt_id,
            end,
            opened,
        } = ending;
        let its = (run_id.clone(), attempt_id.clone(), task_id.to_owned());
        let project: Option<String> = self
            .read(move |connection| {
                first(
                    connection,
                    "SELECT r.project_id FROM runs r JOIN node_attempts a ON a.id = ?2
                        JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id AND e.run_id = r.id
                        WHERE r.id = ?1 AND r.task_id = ?3 AND r.state = 'running' AND a.state = 'running'",
                    (&its.0, &its.1, &its.2),
                    |row| row.get(0),
                )
            })
            .await?;
        let Some(project_id) = project else {
            return Err(cut_short());
        };
        self.back_first(task_id).await?;
        self.take_up_in(task_id).await?;
        let run = run_id.clone();
        let before = self.read(move |connection| sent_before(connection, &run));
        let before = before.await?;
        let heads = self.step_heads(task_id, before.as_ref()).await?;
        let kept = heads_json(&heads);
        let of = attempt_id.clone();
        let keeping = move |writing: &Writing<'_>| {
            let input = fields! { "heads" => kept }.text();
            writing.change(&of, &set!("node_attempts"; "input" => input))
        };
        self.ledger.write(None, keeping).await?;
        let publishing = self.publish(Of {
            project_id: &project_id,
            task_id,
            run_id: &run_id,
            again: false,
            end,
            shipping: None,
            up_to: Some(UpTo {
                attempt: &attempt_id,
                heads: &heads,
                opened: &opened,
            }),
            only: None,
        });
        let published = publishing.await?;
        // Committed since an earlier try, it is held for Ship before anything else can send it.
        if before.is_some() {
            self.hold_past_step(task_id, &run_id).await?;
        }
        Ok(Ended {
            summary: summary_of(&published),
            change: opened_of(&published),
            published: published_json(&published),
        })
    }
}
