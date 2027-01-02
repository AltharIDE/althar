//! What has become of an errand's step, read from the host now, whatever its waits say (packages/runtime/src/workflow/
//! pullRequests/errandOutcome.ts): the goal it serves met another way (the release published, the tag on its commit, the pull
//! request merged), or out of reach (its run failed or was cancelled, the pull request closed, the tag taken on another
//! commit). An errand that only watched for its one event would wait on a draft for a week after its release was published; read
//! this way, it closes the first time it looks.

mod merges;
pub(super) mod releases;
mod tags;

use althar_connectors::model::ChangeRequest;
use althar_kit::js::{patterns, slice_to};
use althar_record::rusqlite::Connection;
use althar_rt_place::errands::labels::{NoteLink, label_of};
use althar_rt_place::errands::notes::Happened;
use althar_rt_place::errands::step_receipt;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};
use serde_json::Value;

use super::places::Projects;
use super::task_pulls::Pulled;
use crate::errands::Step;
use crate::errands::taking::MERGE;
use crate::failed::Failed;

patterns! {
    LAST_NAME = new(r"([a-z0-9-]+)\s*$");
    BETWEEN = new(r"[-\s]+");
}

/// Where a step stands, read now.
#[derive(Clone, Debug)]
pub(super) enum Stands {
    /// Its goal is met already, by whoever.
    Done(Happened),
    /// Every one of its waits has come, by what was seen: an older version's held step, not taken.
    Met(Happened),
    /// It can't go on, with what the person can do.
    Ended(Happened, &'static str),
    /// It waits on something only the person can do on the host: what, and what tells it from the next, to say it once.
    Yours(Happened, String),
    /// None of these, which is all a read that proves less, or fails, can say.
    Not,
}

fn happened(said: String, links: Vec<NoteLink>) -> Happened {
    Happened { said, links }
}

fn short(commit: &str) -> String {
    slice_to(commit, 8)
}

/// A pull request as people say it, linked: #957.
fn pull_said(change: &ChangeRequest) -> NoteLink {
    label_of(&change.url).unwrap_or_else(|| NoteLink {
        label: format!("#{}", change.number),
        url: change.url.clone(),
    })
}

fn word<'a>(wait: &'a Value, field: &str) -> &'a str {
    wait.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// A wait's kind, however an older version spelt it.
fn kind_of(wait: &Value) -> String {
    let kind = word(wait, "kind").to_lowercase();
    BETWEEN.replace_each(&kind, |[_]: [Option<&str>; 1]| "_".to_owned())
}

/// The kinds of wait, as older versions kept them, a pull request read now proves: by name, never by a word inside one
/// ("not_merged" is not a merge). A kind of today's is its watcher's to read, and never one of these, but `task_merged`.
const OPENED: [&str; 5] = [
    "pull_request_opened",
    "pr_opened",
    "pull_request_open",
    "opened",
    "open",
];
const MERGED: [&str; 4] = ["merged", "pr_merged", "pull_request_merged", "task_merged"];

/// The task a name means: a task:<slug>, a slug or id, or, in a record kept before steps were bound, a branch's last part, as
/// "… pull request from althar/release-prep".
fn task_named(
    connection: &Connection,
    project_id: &str,
    name: &str,
) -> Result<Option<String>, ReadError> {
    let bare = name.strip_prefix("task:").unwrap_or(name);
    let last = bare.rsplit('/').next().unwrap_or_default();
    let slug = LAST_NAME.exec::<2>(last).and_then(|[_, slug]| slug);
    for named in [bare, slug.unwrap_or(bare)] {
        let task = "SELECT id FROM tasks WHERE project_id = ?1 AND (id = ?2 OR slug = ?2)";
        let task = first(connection, task, [project_id, named], |row| row.get(0))?;
        if task.is_some() {
            return Ok(task);
        }
    }
    Ok(None)
}

/// An errand's step, as what has become of it is asked.
#[derive(Clone, Copy)]
struct At<'a> {
    project_id: &'a str,
    errand_id: &'a str,
    step: &'a Step,
}

/// How far an errand's waiting steps are.
pub(super) struct Walked {
    /// Those done already, by whoever, each by its key with what happened.
    pub done: Vec<(String, Happened)>,
    /// Where the first that isn't stands, and which it is.
    pub at: usize,
    pub next: Stands,
}

impl Projects {
    async fn task_of(
        &self,
        project_id: &str,
        name: Option<&str>,
    ) -> Result<Option<String>, ReadError> {
        let Some(name) = name else {
            return Ok(None);
        };
        let (project, name) = (project_id.to_owned(), name.to_owned());
        let read = move |connection: &Connection| task_named(connection, &project, &name);
        self.reads.run(Lane::Background, read).await
    }

    /// Its task's pull requests, as their hosts have them now; none where there is none, or one couldn't be read.
    async fn pulls_of(&self, at: At<'_>, task_id: &str) -> Vec<Pulled> {
        let pulls = self.task_pulls(at.project_id, task_id, Some(at.errand_id));
        pulls.await.unwrap_or_default()
    }

    /// What has become of a step, read now. A read that fails tells nothing, and is tried again on a later sweep. Any other
    /// tool's step is the agent's to read when it takes it.
    async fn step_now(&self, at: At<'_>) -> Stands {
        let read: Result<Stands, Failed> = match at.step.said.tool.as_str() {
            MERGE => self.merge_now(at).await,
            "push_tag" => self.tag_now(at).await,
            "approve_release_run" => self.approval_now(at).await,
            "publish_release" => self.publishing_now(at).await,
            _ => Ok(Stands::Not),
        };
        read.unwrap_or(Stands::Not)
    }

    /// An errand's waiting steps read in order. `stop` ends the walk at a step whose tool another watcher reads: an open errand's
    /// merge is the merge line's.
    pub(super) async fn walk(
        &self,
        (project_id, errand_id): (&str, &str),
        steps: &[Step],
        stop: fn(&Step) -> bool,
    ) -> Result<Walked, Failed> {
        let mut done = Vec::new();
        for (at, step) in steps.iter().enumerate() {
            // Another watcher's; or its own call is under way or its answer lost, and that call reads it back and finishes it,
            // never this.
            if stop(step) || self.receipt_of(project_id, step).await?.is_some() {
                let next = Stands::Not;
                return Ok(Walked { done, at, next });
            }
            let of = At {
                project_id,
                errand_id,
                step,
            };
            match Box::pin(self.step_now(of)).await {
                Stands::Done(happened) => done.push((step.key.clone(), happened)),
                next => return Ok(Walked { done, at, next }),
            }
        }
        Ok(Walked {
            done,
            at: steps.len(),
            next: Stands::Not,
        })
    }

    /// Whether a step's own call is under way, or its answer was lost.
    pub(super) async fn receipt_of(
        &self,
        project_id: &str,
        step: &Step,
    ) -> Result<Option<(String, althar_rt_place::errands::ReceiptState)>, ReadError> {
        let (project, said) = (project_id.to_owned(), &step.said);
        let (tool, target) = (said.tool.clone(), said.target.clone());
        let read =
            move |connection: &Connection| step_receipt(connection, &project, &tool, &target);
        self.reads.run(Lane::Background, read).await
    }
}
