//! Opening a task's pull request as the person asks (`Runs.publish`, packages/runtime/src/workflow/runs/runs.ts): two quick
//! presses open one, and the second hears it has one. In each repository whose last pull request merged or closed with commits
//! after it, the task opens its next (ADR-034), whatever another repository's is doing; a merged task with such commits is
//! open again for it.

use althar_domain::{AggregateType, TaskState};
use althar_kit::errors::OpenRefusal;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::tasks::move_task;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::code_hosts::said_words::files_line;
use althar_rt_place::worktrees::bases_found::find_bases_again;
use althar_rt_place::worktrees::first_write::unbranched;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::Changes;
use super::next_branch::no_change;
use super::publishing::{Did, Of, Published};
use super::records::{Snapshot, links_of};
use super::turns::Listening;
use crate::failed::Failed;

/// Whose move it is.
const BY: &str = "Runs.publish";

/// How many of the files left out are named.
const NAMED: usize = 8;

/// A task's last run, whose work its pull request is.
struct Last {
    run_id: String,
    project_id: String,
    thread_id: String,
    state: String,
}

/// What a press reads first.
struct Asked {
    state: String,
    project_id: String,
    unbranched: bool,
    opened: Vec<Snapshot>,
    last: Option<Last>,
    /// The task's threads, any of which may be at a turn.
    threads: Vec<String>,
    /// What is on its way to an agent, or carries on by itself.
    coming: bool,
}

/// Whether an agent is on its way to work on a task, as its card counts it under way: a session starting, a step admitted, or
/// what carries on by itself: a step held for a place, a reset or the connection, its lead about to be asked about a conflict,
/// an answer kept for a place, or a thread waiting for one.
pub(super) fn is_coming(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let coming: Option<bool> = first(
        connection,
        "SELECT (SELECT count(*) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id WHERE h.task_id = ?1 AND s.state = 'starting')
              + (SELECT count(*) FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
                JOIN runs r ON r.id = e.run_id WHERE r.task_id = ?1 AND r.state = 'running' AND a.state IN ('admitted', 'held'))
              + (SELECT count(*) FROM conflict_resolutions c WHERE c.task_id = ?1 AND c.state = 'resolving' AND c.waiting IS NOT NULL)
              + (SELECT count(*) FROM attention_requests x WHERE x.task_id = ?1 AND x.kind = 'question' AND x.state = 'answered'
                AND json_extract(x.payload, '$.waitsForPlace') IS NOT NULL)
              + (SELECT count(*) FROM threads h WHERE h.task_id = ?1 AND h.waits_for_place IS NOT NULL) > 0 AS coming",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(coming.unwrap_or_default())
}

fn asked(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Option<Asked>, ReadError> {
    let task: Option<(String, String)> = first(
        connection,
        "SELECT state, project_id FROM tasks WHERE id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((state, project_id)) = task else {
        return Ok(None);
    };
    let opened = links_of(connection, task_id)?;
    let opened: Result<_, _> = opened.iter().map(|link| link.seen()).collect();
    let last = first(
        connection,
        "SELECT r.id AS run_id, r.project_id, t.id AS thread_id, r.state FROM runs r
            JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task'
            WHERE r.task_id = ?1 ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1",
        [task_id],
        |row| {
            Ok(Last {
                run_id: row.get(0)?,
                project_id: row.get(1)?,
                thread_id: row.get(2)?,
                state: row.get(3)?,
            })
        },
    )?;
    let of_task = "SELECT id FROM threads WHERE task_id = ?1";
    Ok(Some(Asked {
        state,
        project_id,
        unbranched: unbranched(connection, device_id, task_id)?,
        opened: opened?,
        last,
        threads: rows(connection, of_task, [task_id], |row| row.get(0))?,
        coming: is_coming(connection, task_id)?,
    }))
}

/// What publishing did, in words: in each repository, by name where there are several.
pub(super) fn summary_of(published: &[Published]) -> String {
    let lines = published.iter().map(|one| {
        let mut said = match &one.did {
            Did::Opened(opened) if opened.attached => {
                let (noun, number) = opened.seen.called();
                format!("Pushed to {noun} {number}, which the task follows.")
            }
            Did::Opened(opened) => {
                let (noun, number) = opened.seen.called();
                match opened.seen.draft() {
                    true => format!("Opened draft {noun} {number}."),
                    false => format!("Opened {noun} {number} for review."),
                }
            }
            Did::Pushed(branch) => format!("Pushed {branch}."),
            Did::Nothing => "Nothing to publish: no commits past the branch it goes into, so no pull request opened.".to_owned(),
            Did::Branch => {
                "It isn't on a code host Althar knows, so it ends on its branch.".to_owned()
            }
            Did::Kept(name) => format!(
                "It ends on its branch here: {name} stays as it is, and nothing more goes to it until it ends in a pull request again."
            ),
        };
        if !one.left.is_empty() {
            let left = files_line(&one.left, NAMED);
            said = format!("{said} Left out what the lead didn't commit: {left}.");
        }
        match published.len() {
            1 => said,
            _ => format!("{}: {said}", one.repository),
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The pull request publishing opened, for the thread to show: the first, where it opened several.
pub(super) fn opened_of(published: &[Published]) -> Option<Json> {
    published.iter().find_map(|one| match &one.did {
        Did::Opened(opened) => Some(opened.shown()),
        Did::Pushed(_) | Did::Nothing | Did::Branch | Did::Kept(_) => None,
    })
}

fn refused(why: OpenRefusal) -> Failed {
    no_change(why, Vec::new())
}

/// Who has a task's pull request opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asks {
    /// The person, by their own press: from work that stopped short too.
    Person,
    /// A round of work that ended, or a tool nobody asked, by itself: only as its work ended, and nothing began since.
    Itself,
}

impl Changes {
    /// Whether an agent is at work on a task, or on its way to it.
    pub(crate) async fn is_at_work(&self, task_id: &str) -> Result<bool, ReadError> {
        self.0.listening.is_task_at_work(task_id).await
    }
}

impl Listening {
    pub(super) async fn is_task_at_work(&self, task_id: &str) -> Result<bool, ReadError> {
        let task = task_id.to_owned();
        let read = self.read(move |connection| {
            let threads = "SELECT id FROM threads WHERE task_id = ?1";
            let threads: Vec<String> = rows(connection, threads, [&task], |row| row.get(0))?;
            Ok((threads, is_coming(connection, &task)?))
        });
        let (threads, coming) = read.await?;
        Ok(coming || threads.iter().any(|thread| self.going.at_turn(thread)))
    }

    /// Opens the task's pull request, a draft, from what its last run left on its branch.
    pub(super) async fn open_change(&self, task_id: &str, asks: Asks) -> Result<(), Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| asked(connection, &device, &task));
        let Some(task) = read.await? else {
            return Err(ActError::not_found("task", task_id).into());
        };
        // An abandoned task's branch stays as it is; so does a merged one's, but for commits after its pull requests.
        if task.state == TaskState::Abandoned.as_str() {
            return Err(refused(OpenRefusal::Settled));
        }
        self.back_first(task_id).await?;
        // A plain task that hasn't changed the repository has no branch: there is nothing to open one for.
        if task.unbranched {
            return Err(refused(OpenRefusal::Nothing));
        }
        let at_work = task.coming || task.threads.iter().any(|thread| self.going.at_turn(thread));
        // Work under way opens its pull request as it ends; work that stopped short, stopped or failed, opens it now, as a draft:
        // so does a run whose lead's turn was cut short, as the person interrupting it leaves it, with no agent at work on it.
        let last = task.last.filter(|last| match last.state.as_str() {
            "succeeded" => true,
            _ if asks == Asks::Itself => false,
            "suspended" | "failed" | "cancelled" => true,
            "running" => !at_work,
            _ => false,
        });
        let is_done = task.state == TaskState::Done.as_str();
        let again = !task.opened.is_empty();
        // A move onto its next branch that a stop kept from the record is taken up first: what is counted is on the branch the
        // record has.
        self.take_up_in(task_id).await?;
        self.bases_found(task_id).await?;
        // By repository: one whose pull request is open takes pushes, one whose last merged or closed with commits after it a new
        // one.
        let has_more = again && !self.unshipped_of(task_id).await?.is_empty();
        let open = task.opened.iter().any(Snapshot::is_open);
        // With nothing more to open, a folder on another branch is why: its change's commits weren't what was counted.
        if again && !has_more && !open {
            self.on_its_branches(task_id).await?;
        }
        if is_done && !has_more {
            return Err(refused(OpenRefusal::Settled));
        }
        let Some(last) = last else {
            return Err(refused(OpenRefusal::Working));
        };
        if again && !has_more {
            return Err(refused(match open {
                true => OpenRefusal::Opened,
                false => OpenRefusal::Nothing,
            }));
        }
        if is_done {
            self.reopen(&task.project_id, task_id).await?;
        }
        let of = Of {
            project_id: &last.project_id,
            task_id,
            run_id: &last.run_id,
            again,
            end: TaskEnd::Draft,
            shipping: None,
            up_to: None,
            only: None,
        };
        let published = self.publish(of).await?;
        self.say_published(&last, task_id, &published).await
    }

    /// Finds again each base a history rewrite pruned, before anything counts from it.
    pub(super) async fn bases_found(&self, task_id: &str) -> Result<(), Failed> {
        let (instance, whose) = (&self.instance, Some(task_id));
        let whose = (instance.device_id.as_str(), whose);
        find_bases_again(&self.git, &self.ledger, whose, &instance.system_id, false).await?;
        Ok(())
    }

    /// Its new work going out, a merged task is open again, until that merges too: before it goes, so a try that opens some of
    /// its pull requests and not others leaves it open, for the next.
    async fn reopen(&self, project_id: &str, task_id: &str) -> Result<(), Failed> {
        let (project, task) = (project_id.to_owned(), task_id.to_owned());
        let person = self.instance.person_id.clone();
        let opening = move |writing: &Writing<'_>| {
            let now: Option<String> = writing.read(|connection| {
                let state = "SELECT state FROM tasks WHERE id = ?1";
                first(connection, state, [&task], |row| row.get(0)).map_err(ActError::from)
            })?;
            if now.as_deref() != Some(TaskState::Done.as_str()) {
                return Ok::<_, ActError>(());
            }
            let edge = Move {
                to: TaskState::Open,
                set: set!("tasks"; "settled_at" => None::<String>),
                by: BY,
            };
            let revision = move_task(writing, &task, edge)?;
            writing.record(&Fact {
                project_id: Some(&project),
                aggregate_type: AggregateType::Task,
                aggregate_id: &task,
                revision,
                kind: "task.reopened",
                payload: fields! { "published" => true },
                actor_id: &person,
                command_id: None,
            })?;
            Ok(())
        };
        Ok(self.ledger.write(None, opening).await?)
    }

    /// Says in the thread what publishing did, with the pull request it opened: the first, where it opened several.
    async fn say_published(
        &self,
        last: &Last,
        task_id: &str,
        published: &[Published],
    ) -> Result<(), Failed> {
        let content = content!(StepResult;
            "step" => "publish",
            "round" => 0,
            "summary" => summary_of(published),
            "change" if opened_of(published),
        );
        let (at, task) = (
            At::of(&last.project_id, &last.thread_id),
            task_id.to_owned(),
        );
        let saying = move |writing: &Writing<'_>| add_item(writing, &at, &content).map(|_| ());
        self.ledger.write(None, saying).await?;
        let touching = move |writing: &Writing<'_>| touch_card(writing, &task);
        Ok(self.ledger.write(None, touching).await?)
    }
}
