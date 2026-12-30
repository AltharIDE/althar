//! A plan's own ending: what its run committed published as the plan says, by the run's `publish` step (`publishForStep`,
//! packages/runtime/src/workflow/runs/runs.ts; stepPublishing.ts beside changePublishing.ts): each branch up to the commit it was
//! on as the step first published, kept with its attempt. Tried again, as once the person put right what stopped it, the same
//! goes up, and what was committed since is held for Ship, as it is had the pull request opened the first time. What the step
//! keeps of what came of it, and what its thread shows, is the run's to write.

use std::collections::HashMap;

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, set};
use althar_rt_store::ReadError;
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_store::reads::first;

use super::ahead::{Ahead, Standing};
use super::cut_short;
use super::hands::open_of;
use super::open_change::{opened_of, summary_of};
use super::publishing::{Did, Of, Published, UpTo};
use super::pushed::behind_any;
use super::shipping::{Heads, head_of};
use super::turns::Listening;
use crate::failed::Failed;

/// Whose ending it is: a run of the task, at its attempt to publish.
#[derive(Clone, Debug)]
pub struct Ending {
    pub run_id: String,
    pub attempt_id: String,
    pub end: TaskEnd,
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

/// The run's last attempt to publish that kept what it was to send, and that, by folder.
fn sent_before(
    connection: &Connection,
    run_id: &str,
) -> Result<Option<(String, Heads)>, ReadError> {
    let last: Option<(String, String)> = first(
        connection,
        "SELECT a.id, json_extract(a.input, '$.heads') AS heads FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            JOIN workflow_executions e ON e.id = n.execution_id
            WHERE e.run_id = ?1 AND n.node_key = 'publish' AND json_type(a.input, '$.heads') = 'object'
            ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((attempt, heads)) = last else {
        return Ok(None);
    };
    let unread = |why: String| ReadError::unreadable(format!("what {attempt} was to send"), why);
    let read = Json::parse(&heads).map_err(|error| unread(error.to_string()))?;
    let one = |(folder, head): &(String, Json)| match head {
        Json::Text(head) => Some((folder.clone(), head.clone())),
        _ => None,
    };
    let heads: Option<Heads> = read.fields().unwrap_or_default().iter().map(one).collect();
    let heads = heads.ok_or_else(|| unread("a commit isn't text".to_owned()))?;
    Ok(Some((attempt, heads)))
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

    /// Holds for Ship what was committed past what a step sent.
    async fn hold_since(&self, task_id: &str, heads: &Heads) -> Result<(), Failed> {
        let mut there = self.there(task_id).await?;
        let mut from = HashMap::new();
        for (folder, pinned) in heads {
            let sent = match there.remove(folder) {
                Some(sent) => Some(sent),
                None => self.memory.as_credited(pinned).await.pop(),
            };
            from.insert(folder.clone(), sent.unwrap_or_else(|| pinned.clone()));
        }
        let mut unheld = self.hold_after_turn(task_id, &from).await?;
        for (folder, _) in heads {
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
        self.is_here(task_id).await?;
        self.take_up_in(task_id).await?;
        let run = run_id.clone();
        let before = self.read(move |connection| sent_before(connection, &run));
        let before = before.await?;
        let heads = self
            .step_heads(task_id, before.as_ref().map(|(_, heads)| heads))
            .await?;
        let kept = heads
            .iter()
            .map(|(folder, head)| (folder.clone(), Json::from(head.as_str())));
        let kept = Json::Fields(kept.collect());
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
            }),
        });
        let published = publishing.await?;
        // Committed since an earlier try, it is held for Ship before anything else can send it.
        if before.is_some_and(|(last, _)| last != attempt_id) {
            self.hold_since(task_id, &heads).await?;
        }
        Ok(Ended {
            summary: summary_of(&published),
            change: opened_of(&published),
            published: published_json(&published),
        })
    }
}
