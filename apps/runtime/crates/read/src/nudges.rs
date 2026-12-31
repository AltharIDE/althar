//! What needs the person, as a notification says it (packages/runtime/src/read/host/nudges.ts): each call that waits and each
//! task ready to accept, by a key that stays the same while it does; how many things that is, as the board's Needs you counts
//! them; and whether any work runs. The API says each new one once (`crates/api/src/attention.rs`), in words.

use althar_kit::js::{is_space, length, slice_to, trim};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_rules::shell::program_of;
use althar_rules::tools::plain_title;
use althar_wire::generated::{BlockerStanding, HomeEventStepResultStep, HomeTask, StuckStepWhy};
use rusqlite::Connection;
use serde_json::Value;

use crate::Reading;
use crate::attention::waiting_on;
use crate::calls::{CallRow, stuck_of};
use crate::home::waiting;
use crate::json::{parse, text};
use crate::ready::{ReadyKind, ready_kind_of};

/// The longest an agent's own question is said, in UTF-16 units.
const LONGEST: usize = 140;

/// A notification's sentence, by what it places (`NudgeCopy`).
#[derive(Clone, Debug, PartialEq)]
pub enum Copy {
    Usage {
        agent_id: String,
        step: HomeEventStepResultStep,
    },
    Stuck(HomeEventStepResultStep),
    Waiting(String),
    Question {
        asked: String,
        more: usize,
    },
    /// A command, by what it runs: its arguments, which may hold a secret, stay in the window.
    Command(String),
    Reason(String),
    Issues {
        drafts: i64,
        changes: i64,
    },
    Abandoned(Option<String>),
    Ready(String),
    Drafted {
        number: i64,
        author: String,
    },
    /// A ready task said in its card's word.
    Word(ReadyKind),
}

/// What a nudge is of, so the app can keep to what the person wants told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Call,
    Stopped,
    Ready,
}

/// One thing that needs the person.
#[derive(Clone, Debug, PartialEq)]
pub struct Nudge {
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub copy: Copy,
    pub thread_id: String,
}

/// Everything that needs the person now, and how many things that is: a task that waits on several calls is one, though each
/// call is said as it comes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Needs {
    pub nudges: Vec<Nudge>,
    pub count: usize,
}

/// An agent's words on one line, cut where they are long.
fn one_line(said: &str) -> String {
    let words: Vec<&str> = said
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    let said = words.join(" ");
    if length(&said) > LONGEST {
        format!("{}…", slice_to(&said, LONGEST - 1))
    } else {
        said
    }
}

/// A call, in the sentence a nudge says it (`callCopy`).
fn call_copy(call: &CallRow) -> Copy {
    let payload = parse(&call.payload);
    match call.kind.as_str() {
        "stuck" => {
            let stuck = stuck_of(&payload);
            match (stuck.why, stuck.agent_id) {
                (StuckStepWhy::UsageLimit, Some(agent_id)) => Copy::Usage {
                    agent_id,
                    step: stuck.step,
                },
                // The lead asks, and waits for the answer: the question is what the person sees first.
                (StuckStepWhy::WaitingOnPerson, _) => {
                    Copy::Waiting(one_line(&stuck.detail.unwrap_or_default()))
                }
                _ => Copy::Stuck(stuck.step),
            }
        }
        "question" => {
            let fields = payload.get("fields").and_then(Value::as_array);
            let fields = fields.map(Vec::as_slice).unwrap_or_default();
            let asked = fields.first().map_or("", |field| text(field, "question"));
            let asked = if asked.is_empty() {
                text(&payload, "message")
            } else {
                asked
            };
            Copy::Question {
                asked: one_line(asked),
                more: fields.len().saturating_sub(1),
            }
        }
        _ => {
            let runs = text(&payload, "kind") == "execute";
            let program = runs
                .then(|| program_of(text(&payload, "command")))
                .flatten();
            program.map_or_else(
                || Copy::Reason(text(&payload, "reason").to_owned()),
                Copy::Command,
            )
        }
    }
}

/// A ready task, in the sentence its nudge says it (`readyCopy`).
fn ready_copy(task: &HomeTask) -> Copy {
    match (ready_kind_of(task), &task.reviewing) {
        (ReadyKind::Drafted, Some(review)) => Copy::Drafted {
            number: review.number,
            author: review.author.clone(),
        },
        (ReadyKind::Ready | ReadyKind::Finished, _) => {
            let summary = trim(task.summary.as_deref().unwrap_or_default());
            let first = summary.split('\n').next().unwrap_or_default();
            Copy::Ready(trim(first).to_owned())
        }
        (word, _) => Copy::Word(word),
    }
}

/// Everything that needs the person now, from the cards the card watcher keeps.
pub fn needs(connection: &Connection, reading: &Reading) -> Result<Needs, ReadError> {
    let (tasks, calls) = waiting(connection, reading)?;
    let on = waiting_on(&tasks, &calls.iter().collect::<Vec<_>>());
    let mut nudges: Vec<Nudge> = Vec::new();
    for call in &calls {
        nudges.push(Nudge {
            key: format!("call:{}", call.id),
            kind: if call.kind == "stuck" {
                Kind::Stopped
            } else {
                Kind::Call
            },
            title: plain_title(call.task_title.as_ref().unwrap_or(&call.project_name)),
            copy: call_copy(call),
            thread_id: call.thread_id.clone(),
        });
    }
    let of = |task: &HomeTask, key: String, kind: Kind, copy: Copy| Nudge {
        key,
        kind,
        title: task.title.clone(),
        copy,
        thread_id: task.thread_id.clone(),
    };
    // Issues a lead drafted, or changes it proposed to its issue: one nudge for a task, whatever the number.
    for task in &on.issues {
        let issues = task.issues.as_ref();
        let copy = Copy::Issues {
            drafts: issues.map_or(0, |issues| issues.drafts),
            changes: issues.map_or(0, |issues| issues.changes),
        };
        nudges.push(of(
            task,
            format!("issues:{}", task.thread_id),
            Kind::Call,
            copy,
        ));
    }
    // A plan that waits for a task that was abandoned: the person's to start anyway, reopen it, or stop waiting.
    for task in &on.abandoned {
        let mut waits_for = task.waits_for.iter().flatten();
        let gone = waits_for.find(|one| one.stands == BlockerStanding::Abandoned);
        let copy = Copy::Abandoned(gone.map(|gone| gone.title.clone()));
        nudges.push(of(
            task,
            format!("abandoned:{}", task.task_id),
            Kind::Call,
            copy,
        ));
    }
    for task in &on.ready {
        let key = format!("ready:{}", task.task_id);
        nudges.push(of(task, key, Kind::Ready, ready_copy(task)));
    }
    Ok(Needs {
        nudges,
        count: on.count(),
    })
}

/// Whether work runs, as far as the store says, and else the threads whose agents may be mid-turn, which only their sessions
/// know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Works {
    Yes,
    IfTurning(Vec<String>),
}

/// An agent on a task's step, or on its way to one; a step held until a usage limit resets, which starts again by itself; or a
/// plan counting down to its start. A task stopped, or stuck on the person, runs no more.
pub fn works(connection: &Connection) -> Result<Works, ReadError> {
    let sql = "SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            JOIN runs r ON r.id = e.run_id JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = k.project_id AND p.archived_at IS NULL
          WHERE r.state IN ('admitted', 'running') AND k.state NOT IN ('done', 'abandoned')
            AND (a.state IN ('admitted', 'held') OR (a.state = 'running' AND EXISTS (SELECT 1 FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
              WHERE h.task_id = k.id AND s.state IN ('starting', 'active', 'waiting_approval', 'cancelling'))))
          UNION ALL
          SELECT t.id FROM task_plans t JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = k.project_id AND p.archived_at IS NULL
          WHERE t.state = 'proposed' AND t.starts_at IS NOT NULL AND k.state NOT IN ('done', 'abandoned')
          UNION ALL
          SELECT id FROM provider_sessions WHERE state = 'starting'
          LIMIT 1";
    if first(connection, sql, [], |_| Ok(()))?.is_some() {
        return Ok(Works::Yes);
    }
    let sql = "SELECT DISTINCT thread_id FROM provider_sessions WHERE state IN ('active', 'waiting_approval', 'cancelling')";
    Ok(Works::IfTurning(rows(connection, sql, [], |row| {
        row.get(0)
    })?))
}

/// Whether a change after `cursor` bears on what needs the person. A thread's items, most of what is recorded, never do.
pub fn moved_since(connection: &Connection, cursor: i64) -> Result<bool, ReadError> {
    let sql = "SELECT 1 FROM change_log WHERE cursor > ?1 AND aggregate_type IN ('attention_request', 'card', 'project', 'task',
              'task_plan', 'run', 'node_attempt', 'provider_session', 'turn_delivery', 'review_draft', 'issue_draft') LIMIT 1";
    Ok(first(connection, sql, [cursor], |_| Ok(()))?.is_some())
}
