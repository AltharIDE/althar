//! A merge kept for a task before it had a pull request, bound to those it has once they are ready (`bindTaskMerge`,
//! `bindTaskMerges`, `below`, `stillOpening`, packages/runtime/src/coordinator/mergeLine.ts): each a step of its own in the order
//! its card shows them, at the heads they have now, so the line then merges one after another, and the steps kept after wait
//! for the last. One stacked on another is left to a step that names the task still, bound once the one below is in and it goes
//! where that went.

use std::collections::BTreeSet;

use althar_connectors::model::{ChangeState, MergeMethod, Repository};
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, params};
use althar_record::{Writing, fields, set, sql};
use althar_rt_place::code_hosts::said_words::name_of;
use althar_rt_place::errands::labels::NoteLink;
use althar_rt_place::errands::step_notes::StepNote;
use althar_rt_read::standing::errands::{TaskWaits, task_waits};
use althar_rt_store::cards::touch_task;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use serde::Deserialize;
use serde_json::Value;

use super::Line;
use super::entries::Request;
use super::news::Wakes;
use super::notes::note;
use crate::changes::heard::line;
use crate::changes::records::json_of;
use crate::errands::taking::MERGE;
use crate::errands::{seen_in, stable};
use crate::failed::Failed;
use crate::pull_requests::task_pulls::Pulled;

/// A kept merge that names only its task.
#[derive(Clone, Debug)]
pub(super) struct TaskMerge {
    pub errand_id: String,
    pub step_key: String,
    position: i64,
    task_id: String,
    request: String,
    thread_id: String,
    waits: String,
    says: Option<String>,
}

impl TaskMerge {
    fn step(&self) -> String {
        format!("{}/{}", self.errand_id, self.step_key)
    }
}

/// How the person asked for it.
#[derive(Default, Deserialize)]
struct Asked {
    method: Option<String>,
    #[serde(default)]
    now: bool,
}

/// The way a pull request is merged: the one asked for, or its repository's first. Else, in words, why its repository can't merge
/// the way asked for.
pub(super) fn method_of(
    repository: &Repository,
    asked: Option<&str>,
) -> Result<MergeMethod, String> {
    let merges = &repository.merges;
    let Some(asked) = asked else {
        return Ok(merges.first().copied().unwrap_or(MergeMethod::Merge));
    };
    let ways = [MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase];
    let way = ways.into_iter().find(|way| way.as_str() == asked);
    let allowed = way.filter(|way| merges.is_empty() || merges.contains(way));
    allowed.ok_or_else(|| {
        let merges = if merges.is_empty() { &ways[..] } else { merges };
        let merges: Vec<&str> = merges.iter().map(|way| way.as_str()).collect();
        format!(
            "{} doesn’t allow {asked}: it allows {}.",
            repository.path.join("/"),
            merges.join(", ")
        )
    })
}

/// The merges still kept for a task by its name, each the next step of its errand, whose waits have all come: of every errand of
/// the project's, or of one, whose waits aren't asked.
fn task_merges(
    connection: &Connection,
    project_id: &str,
    only: Option<&str>,
) -> Result<Vec<TaskMerge>, ReadError> {
    let mut kept: Vec<TaskMerge> = rows(
        connection,
        "SELECT s.errand_id, s.step_key, s.position, s.task_id, s.request, e.thread_id, s.waits, s.says
          FROM errand_steps s JOIN errands e ON e.id = s.errand_id
          WHERE e.project_id = ?1 AND e.state = 'open' AND s.state = 'waiting' AND s.tool = ?2 AND (?3 IS NULL OR e.id = ?3)
            AND s.task_id IS NOT NULL AND s.target LIKE 'task:%' AND NOT EXISTS (SELECT 1 FROM errand_steps earlier
              WHERE earlier.errand_id = e.id AND earlier.position < s.position AND earlier.state <> 'done')",
        params![project_id, MERGE, only],
        |row| {
            Ok(TaskMerge {
                errand_id: row.get(0)?,
                step_key: row.get(1)?,
                position: row.get(2)?,
                task_id: row.get(3)?,
                request: row.get(4)?,
                thread_id: row.get(5)?,
                waits: row.get(6)?,
                says: row.get(7)?,
            })
        },
    )?;
    if only.is_none() {
        let mut ready = Vec::new();
        for one in kept {
            let waits: Vec<Value> = serde_json::from_str(&one.waits).unwrap_or_default();
            if task_waits(connection, project_id, &waits)? == TaskWaits::Ready {
                ready.push(one);
            }
        }
        kept = ready;
    }
    Ok(kept)
}

/// Whether a task's pull requests are still being opened: its run is publishing, so more of them may come. Not a Ship past that,
/// marking them ready or waiting to merge them, which keeps its step running.
fn still_opening(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let publishing: Vec<String> = rows(
        connection,
        "SELECT r.parameters FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          JOIN runs r ON r.id = e.run_id
          WHERE r.task_id = ?1 AND r.state = 'running' AND n.node_key = 'publish' AND a.state IN ('admitted', 'running')",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(publishing.iter().any(|parameters| {
        let parameters: Value = serde_json::from_str(parameters).unwrap_or_default();
        parameters.pointer("/ships/at").is_none_or(Value::is_null)
    }))
}

/// Where the pull request of the task's that one goes into stands, as its own change's branch is what this one goes into, read
/// of what its host says now; none where it goes into a branch of no change of the task's.
fn below(
    connection: &Connection,
    task_id: &str,
    (url, target): (&str, &str),
) -> Result<Option<String>, ReadError> {
    let under = first(
        connection,
        "SELECT l.state FROM repository_changes c JOIN folders w ON w.id = c.folder_id
          JOIN folders a ON a.task_id = w.task_id AND a.binding_id = w.binding_id AND a.id <> w.id
          JOIN repository_changes ac ON ac.folder_id = a.id AND lower(ac.pull_request_url) = ?2
          JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.task_id = ?1
          WHERE w.task_id = ?1 AND w.branch = ?3 ORDER BY l.created_at DESC, l.rowid DESC LIMIT 1",
        (task_id, url.to_lowercase(), target),
        |row| row.get::<_, Option<String>>(0),
    )?;
    Ok(under.map(|state| state.unwrap_or_else(|| "open".to_owned())))
}

fn label(pull: &Pulled) -> String {
    let words = pull.host.words();
    name_of(words.short, words.prefix, pull.number)
}

/// A pull request a step is bound to, and what it asks for.
struct Bound {
    url: String,
    label: String,
    head: Option<String>,
    branch: String,
    request: Request,
}

/// What a kept merge is bound to.
struct Binding {
    kept: TaskMerge,
    ready: Vec<Bound>,
    /// Those stacked on another, by their names.
    later: Vec<String>,
    /// Those in already, by whoever, by their addresses.
    landed: Vec<String>,
}

impl Binding {
    /// Its steps, in the record, where it still names only the task.
    fn write(self, writing: &Writing<'_>, project_id: &str) -> Result<bool, ActError> {
        let Self {
            kept,
            ready,
            later,
            landed,
        } = self;
        let errand = kept.errand_id.as_str();
        let steps: Vec<(String, i64)> = seen_in(writing, |connection| {
            let still = "SELECT 1 FROM errand_steps s JOIN errands e ON e.id = s.errand_id
                WHERE s.errand_id = ?1 AND s.step_key = ?2 AND s.state = 'waiting' AND s.target LIKE 'task:%' AND e.state = 'open'";
            if first(connection, still, [errand, &kept.step_key], |_| Ok(()))?.is_none() {
                return Ok(Vec::new());
            }
            let steps = "SELECT step_key, position FROM errand_steps WHERE errand_id = ?1 ORDER BY position DESC";
            rows(connection, steps, [errand], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        })?;
        // Called off, held or bound since it was read.
        if steps.is_empty() {
            return Ok(false);
        }
        let mut taken: BTreeSet<String> = steps.iter().map(|(key, _)| key.clone()).collect();
        let mut key_after = || {
            let keys = (2..).map(|n| format!("{}-{n}", kept.step_key));
            let mut free = keys.skip_while(|key| taken.contains(key));
            let key = free.next().unwrap_or_default();
            taken.insert(key.clone());
            key
        };
        let count = |all: usize| i64::try_from(all).unwrap_or(i64::MAX);
        let added = count(ready.len()) - 1 + i64::from(!later.is_empty());
        if added > 0 {
            // Each later step moves on by as many, the last first, as no two may share a place.
            let after = steps
                .iter()
                .filter(|(_, position)| *position > kept.position);
            for (key, position) in after {
                let moving = sql!(
                    "UPDATE errand_steps SET position = ?3 WHERE errand_id = ?1 AND step_key = ?2"
                );
                writing.run(moving, params![errand, key, position + added])?;
            }
        }
        let several = ready.len() + later.len() > 1;
        for (index, one) in (0_i64..).zip(&ready) {
            let key = match index {
                0 => kept.step_key.clone(),
                _ => key_after(),
            };
            let request = json_of(&one.request);
            // Said by its own name where its task has several; alone, in the words it was kept with.
            let says = match several {
                true => Some(format!("Merge {}", one.label)),
                false => kept.says.clone(),
            };
            if index == 0 {
                let binding = sql!(
                    "UPDATE errand_steps SET target = ?3, head = ?4, target_branch = ?5, request = ?6, says = ?7
                       WHERE errand_id = ?1 AND step_key = ?2"
                );
                let its = params![
                    errand,
                    key,
                    one.url,
                    one.head,
                    one.branch,
                    stable(&request),
                    says
                ];
                writing.run(binding, its)?;
            } else {
                writing.insert(&set!("errand_steps";
                    "target" => one.url.clone(),
                    "head" => one.head.clone(),
                    "target_branch" => one.branch.clone(),
                    "request" => stable(&request),
                    "says" => says,
                    "errand_id" => errand.to_owned(),
                    "project_id" => project_id.to_owned(),
                    "step_key" => key.clone(),
                    "position" => kept.position + index,
                    "tool" => MERGE.to_owned(),
                    "task_id" => kept.task_id.clone(),
                    "waits" => kept.waits.clone(),
                    "state" => "waiting".to_owned(),
                ))?;
            }
            let landed = (index == 0 && !landed.is_empty()).then(|| {
                let landed = landed.iter().map(|url| url.as_str().into());
                Json::List(landed.collect())
            });
            let said = fields! {
                "target" => one.url.as_str(),
                "head" => one.head.as_deref().map_or(Json::Null, Json::from),
                "branch" => one.branch.as_str(),
                "request" => request,
                "landed" if landed,
            };
            let (subject, id) = (format!("{errand}/{key}"), format!("task-pr:{key}"));
            note(writing, (project_id, &subject), "bound", &id, said)?;
        }
        if let Some(only) = later.first() {
            writing.insert(&set!("errand_steps";
                "errand_id" => errand.to_owned(),
                "project_id" => project_id.to_owned(),
                "step_key" => key_after(),
                "position" => kept.position + count(ready.len()),
                "tool" => MERGE.to_owned(),
                "task_id" => kept.task_id.clone(),
                "target" => format!("task:{}", kept.task_id),
                "request" => kept.request.clone(),
                "waits" => kept.waits.clone(),
                "state" => "waiting".to_owned(),
                "says" => (later.len() == 1).then(|| format!("Merge {only}")),
            ))?;
        }
        Ok(true)
    }
}

impl Line {
    /// Those of an errand's, just kept, each bound now.
    pub(super) async fn bind_merges_of(
        &self,
        project_id: &str,
        errand_id: &str,
    ) -> Result<(), Failed> {
        let (project, errand) = (project_id.to_owned(), errand_id.to_owned());
        let kept = self.read(move |connection| task_merges(connection, &project, Some(&errand)));
        for one in kept.await? {
            self.bind(project_id, one).await?;
        }
        Ok(())
    }

    /// Binds each task's merge that is due; the usual line then reads checks and review gates.
    pub(super) async fn bind_task_merges(&self, project_id: &str) -> Result<(), Failed> {
        let project = project_id.to_owned();
        let kept = self.read(move |connection| task_merges(connection, &project, None));
        for one in kept.await? {
            let Err(failed) = Box::pin(self.bind(project_id, one.clone())).await else {
                continue;
            };
            let why = failed.says();
            tracing::warn!(%why, "Could not bind a task’s merge to its pull requests");
            // In words on its card, with Merge there to press; its thread hears it once, and it is read again each sweep.
            let unread = "Not merged: Althar couldn’t read this task’s pull requests.";
            self.stand_unbound(project_id, &one, "unbound", Some((unread, None)))
                .await?;
            let reason = match &failed {
                Failed::Refused(words) => words.to_string(),
                _ => "its pull requests couldn’t be read".to_owned(),
            };
            self.say_unread(project_id, &one, reason).await?;
        }
        Ok(())
    }

    async fn say_unread(
        &self,
        project_id: &str,
        kept: &TaskMerge,
        reason: String,
    ) -> Result<(), Failed> {
        let (project, step, thread) = (project_id.to_owned(), kept.step(), kept.thread_id.clone());
        let why = reason.clone();
        let saying = move |writing: &Writing<'_>| {
            let of = (project.as_str(), step.as_str());
            let is_new = note(writing, of, "binding_failed", &why, fields! {})?;
            if is_new {
                let said = "Althar couldn’t read the task’s pull requests to merge them. It tries again by itself.";
                add_item(writing, &At::of(&project, &thread), &line(said.to_owned()))?;
            }
            Ok::<_, ActError>(is_new)
        };
        if self.ledger.write(None, saying).await? && self.hears.hears() {
            let mut wakes = Wakes::default();
            let errand = &kept.errand_id;
            wakes.push(&kept.thread_id, format!("- Errand {errand} could not read its task’s pull requests: {reason}. Say so to the person in a line; it is read again by itself."));
            self.tell(wakes).await;
        }
        Ok(())
    }

    /// Notes where a merge its task's name alone says stands, with why it can't go on, and which pull request that is said of.
    async fn stand_unbound(
        &self,
        project_id: &str,
        kept: &TaskMerge,
        state: &'static str,
        why: Option<(&str, Option<&str>)>,
    ) -> Result<(), Failed> {
        let of = (project_id, kept.step());
        let task = Some(kept.task_id.clone());
        let (why, url) = why.map_or((None, None), |(why, url)| {
            (Some(why.to_owned()), url.map(str::to_owned))
        });
        self.stand(of, task, state, (why, url)).await
    }

    async fn bind(&self, project_id: &str, kept: TaskMerge) -> Result<(), Failed> {
        let task = kept.task_id.clone();
        if self
            .read(move |connection| still_opening(connection, &task))
            .await?
        {
            return Ok(());
        }
        let all = self
            .projects
            .task_pulls(project_id, &kept.task_id, None)
            .await?;
        if all.is_empty() {
            return Ok(());
        }
        let count = all.len();
        let is = |state| move |pull: &&Pulled| pull.change.state == state;
        let mut open: Vec<Pulled> = all.iter().filter(is(ChangeState::Open)).cloned().collect();
        // Those in already, by whoever: kept with the errand as its merges are named, so a step after them, a tag in any of their
        // repositories, still finds its own.
        let mut landed: Vec<Pulled> = (all.iter().filter(is(ChangeState::Merged)))
            .cloned()
            .collect();
        if open.is_empty() {
            // All in already: the last is bound as it is, and the line settles it as done.
            let Some(merged) = landed.pop() else {
                let why = match count > 1 {
                    true => "The task’s pull requests were closed before their merge.",
                    false => "The task’s pull request was closed before its merge step.",
                };
                return Ok(self.errands.pause(&kept.errand_id, why).await?);
            };
            open.push(merged);
        }
        let is_ready = |pull: &&Pulled| !pull.change.draft && pull.change.head_sha.is_some();
        if let Some(unready) = open.iter().find(|pull| !is_ready(pull)) {
            // Its own card shows a draft as one; several wait for it together, which the first that could go says.
            let what = match unready.change.draft {
                true => "is a draft",
                false => "has no commits",
            };
            let why = format!("Not merged: {} {what}.", label(unready));
            let first = open.iter().find(is_ready);
            let why = first.map(|first| (why.as_str(), Some(first.url.as_str())));
            return self.stand_unbound(project_id, &kept, "draft", why).await;
        }
        let task = kept.task_id.clone();
        let into: Vec<(String, String)> = (open.iter())
            .map(|pull| (pull.url.clone(), pull.change.target.clone()))
            .collect();
        let under = self.read(move |connection| {
            let under = into.iter();
            let under = under.map(|(url, target)| below(connection, &task, (url, target)));
            under.collect::<Result<Vec<_>, _>>()
        });
        let placed: Vec<(&Pulled, Option<String>)> = open.iter().zip(under.await?).collect();
        let (later, ready): (Vec<_>, Vec<_>) =
            placed.into_iter().partition(|(_, under)| under.is_some());
        if ready.is_empty()
            && let Some((one, under)) = later.first()
        {
            // What they go into merged, or closed, and their host didn't point them on: the person does, or asks again.
            let into = match under.as_deref() {
                Some("merged") => "which is merged already",
                _ => "another of this task’s branches",
            };
            let why = format!(
                "Not merged: it still goes into {}, {into}.",
                one.change.target
            );
            let why = Some((why.as_str(), Some(one.url.as_str())));
            return self.stand_unbound(project_id, &kept, "unbound", why).await;
        }
        let asked: Asked = serde_json::from_str(&kept.request).unwrap_or_default();
        // The way asked for is part of what the person asked: where one of the repositories doesn't allow it, none is merged, in
        // another way least of all, and the person is told, to ask again.
        for pull in open.iter().filter(is(ChangeState::Open)) {
            if let Err(not) = method_of(&pull.repository, asked.method.as_deref()) {
                self.stand(
                    (project_id, kept.step()),
                    Some(kept.task_id.clone()),
                    "unbound",
                    (None, Some(pull.url.clone())),
                )
                .await?;
                return Ok(self.errands.pause(&kept.errand_id, &not).await?);
            }
        }
        let named: Vec<NoteLink> = (ready.iter().chain(&later))
            .map(|(pull, _)| NoteLink {
                label: label(pull),
                url: pull.url.clone(),
            })
            .collect();
        let bound = ready.iter().map(|(pull, _)| Bound {
            url: pull.url.clone(),
            label: label(pull),
            head: pull.change.head_sha.clone(),
            branch: pull.change.target.clone(),
            request: Request {
                repository: format!(
                    "{}:{}",
                    pull.host.product().as_str(),
                    pull.repository.path.join("/")
                ),
                number: pull.number,
                method: method_of(&pull.repository, asked.method.as_deref())
                    .unwrap_or(MergeMethod::Merge),
                now: asked.now,
                title: Some(pull.change.title.clone()),
            },
        });
        let binding = Binding {
            kept: kept.clone(),
            ready: bound.collect(),
            later: later.iter().map(|(pull, _)| label(pull)).collect(),
            landed: landed.into_iter().map(|pull| pull.url).collect(),
        };
        let project = project_id.to_owned();
        let writing = move |writing: &Writing<'_>| binding.write(writing, &project);
        if !self.ledger.write(None, writing).await? {
            return Ok(());
        }
        // What held it back, if anything did, is over.
        self.stand_unbound(project_id, &kept, "wait", None).await?;
        let task = kept.task_id.clone();
        let touching = move |writing: &Writing<'_>| touch_task(writing, &task);
        self.ledger.write(None, touching).await?;
        // The thread's merging line follows them from their task's name to their numbers.
        let title = match named.split_last() {
            Some((only, [])) => format!("Its task’s pull request is {}", only.label),
            Some((last, rest)) => {
                let rest: Vec<&str> = rest.iter().map(|one| one.label.as_str()).collect();
                format!(
                    "Its task’s pull requests are {} and {}",
                    rest.join(", "),
                    last.label
                )
            }
            None => return Ok(()),
        };
        let renamed = StepNote {
            title,
            links: named,
            details: None,
        };
        Ok(self.errands.retell(&kept.errand_id, renamed).await?)
    }
}
