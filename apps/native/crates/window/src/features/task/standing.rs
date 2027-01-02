//! Where a task stands, as its header says it (the renderer's `features/task/TaskView.tsx`: `statusOf`, `elapsedOf`,
//! `tookOf`, `stepsOf`, `openingFace`), and the face it opens on, all read from its thread's head and its items.

use althar_contract::{
    ChangeSummary, ChangeSummaryState, HeardAttentionRequest, IssueDraftState, PlanStepKey,
    ShipFar, ShipStop, ShipUnderWay, TaskKind, TaskPhase, ThreadItem, ThreadSnapshot,
    ThreadSnapshotTask, ThreadSnapshotTaskFolder,
};
use althar_words::words;

use crate::data::merges::{MERGE_QUEUE_STEP, in_merge_queue, shown_change_of};
use crate::shared::models::agents::{
    external_wait_words, held_why_words, queued_words, reconnects_words, waits_words,
};
use crate::shared::tasks::waiting::{ReadyTask, Reviewing, is_answered, kind_words, ready_word_of};
use crate::shared::tasks::{
    Standing, TaskStatus, Waiting, blocker_words, is_automated_step, step_index, step_names,
    step_now, stopped_words, task_status_of,
};
use crate::shared::words::running;

/// The task's faces: its conversation, what it made, and the steps it went through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    Talk,
    Out,
    Graph,
}

impl Face {
    pub const ALL: [Face; 3] = [Face::Talk, Face::Out, Face::Graph];

    /// As the header's switch names it, and its key.
    pub fn id(self) -> &'static str {
        match self {
            Face::Talk => "talk",
            Face::Out => "out",
            Face::Graph => "graph",
        }
    }

    pub fn of(id: &str) -> Option<Face> {
        Face::ALL.into_iter().find(|face| face.id() == id)
    }

    pub fn label(self) -> &'static str {
        let faces = words().app.task.view.faces;
        match self {
            Face::Talk => faces.talk,
            Face::Out => faces.out,
            Face::Graph => faces.graph,
        }
    }

    /// The key that shows it.
    pub fn key(self) -> &'static str {
        match self {
            Face::Talk => "c",
            Face::Out => "o",
            Face::Graph => "g",
        }
    }
}

/// Where a task stands, in its header: its status, the words, and why at length where there is more to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskStanding {
    pub status: TaskStatus,
    pub state: String,
    pub why: Option<String>,
}

/// What a task's standing is read with.
pub struct StandingBy<'a> {
    /// An agent's name by its id.
    pub agent_name: &'a dyn Fn(&str) -> String,
    /// The computer whose agents it waits for, by the window's name for it: This Mac, or the workspace's.
    pub place: &'a str,
    /// Whether a pull request waits to merge, as the card shows it from a press on; else as read.
    pub merge_waits: &'a dyn Fn(&ChangeSummary) -> bool,
    /// A time of day, from an instant.
    pub clock: &'a dyn Fn(&str) -> String,
}

/// Whether a pull request waits to merge once its checks pass, as it was read.
pub fn waits_as_read(change: &ChangeSummary) -> bool {
    change
        .when_green
        .as_ref()
        .is_some_and(|green| green.state.as_str() == "waiting")
}

/// Its Ship at its merge stop no longer goes as far as merged: called off, nothing more of it to show but its end.
pub fn ship_called_off(ship: Option<&ShipUnderWay>) -> bool {
    ship.is_some_and(|ship| ship.at == ShipStop::Merge && ship.route.far != ShipFar::Merge)
}

/// What of a review task says how far its review is.
pub fn reviewing_of(task: &ThreadSnapshotTask) -> Option<Reviewing> {
    task.review.as_ref().map(|review| Reviewing {
        posted: review.posted.is_some(),
        waiting: review.waiting,
        drafted: review.drafted,
    })
}

/// A ready task's word is read from its card's own fields, `change` the pull request it shows.
fn ready_of<'a>(task: &'a ThreadSnapshotTask, change: Option<&'a ChangeSummary>) -> ReadyTask<'a> {
    ReadyTask {
        kind: task.kind.as_ref().map(|kind| kind.as_str()),
        change,
        reviewing: reviewing_of(task),
        handed_back: task.handed_back.as_deref(),
        conflict_unsent: task.conflict_unsent.as_deref(),
        not_in_workspace: task.not_in_workspace.as_deref(),
        unshipped: task.unshipped.is_some(),
        nothing_built: task.nothing_built == Some(true),
        held: task.held.is_some(),
        replied: task.replied.is_some(),
        after_merge: task
            .after_merge
            .as_ref()
            .map(|after| (after.state.as_str(), after.findings.get())),
    }
}

/// The calls waiting on the person this client knows.
pub fn calls_of(
    snapshot: &ThreadSnapshot,
) -> impl Iterator<Item = &althar_contract::AttentionRequest> {
    snapshot.attention.iter().filter_map(|call| match call {
        HeardAttentionRequest::AttentionRequest(call) => Some(call),
        HeardAttentionRequest::Unknown(_) => None,
    })
}

/// Where a task stands, for its header: the step it is on, by what it does there; a step held for a usage limit says whom
/// it waits for, and until when; one waiting for a free agent, that every agent this computer runs at once is busy; ready,
/// it waits on the person to accept it.
pub fn status_of(
    snapshot: &ThreadSnapshot,
    items: &[ThreadItem],
    by: &StandingBy<'_>,
) -> TaskStanding {
    let task = &snapshot.task;
    let text = &words().app.task.view;
    let steps = &words().app.shared.steps;
    let kit = &words().kit.foundations.task_status;
    let calls = snapshot.attention.len();
    // Its plan waits for other tasks: when it starts, as its row in Up next says it.
    let after = blocker_words(Waiting {
        phase: task.phase,
        waits_for: task.waits_for.as_deref(),
    });
    // In its merge queue as its card on the board is: by the pull request the card shows, not every one of the task's.
    let shown = shown_change_of(&task.changes);
    let in_queue = task.phase == Some(TaskPhase::Ready)
        && shown.is_some_and(|change| in_merge_queue(&[change]));
    let status = task_status_of(&Standing {
        phase: task.phase,
        calls: calls as u32,
        queued: task.queued.is_some(),
        waits: task.waits.is_some(),
        reconnects: task.reconnects.is_some(),
        waits_for_checkout: task.waits_for_checkout.is_some(),
        in_merge_queue: in_queue,
        folder: task.folder.as_ref().map(|folder| folder.as_str()),
        waits_for: task.waits_for.as_deref(),
    });
    let said = |state: String| TaskStanding {
        status,
        state,
        why: None,
    };
    if let Some(after) = after
        && calls == 0
    {
        return said(after);
    }
    if status == TaskStatus::Running
        && let Some(wait) = &task.external_wait
    {
        return TaskStanding {
            why: Some(external_wait_words(wait, by.clock)),
            ..said(text.waiting.to_owned())
        };
    }
    let step = task.step.as_deref();
    // A Ship called off at its merge stop merges nothing: it is said as the change it leaves behind, not as merging.
    let shipping = task.shipping.as_ref();
    let called_off = ship_called_off(shipping);
    let ship_at = shipping
        .filter(|_| !called_off)
        .map(|ship| ship.at)
        .filter(|at| matches!(at, ShipStop::Ready | ShipStop::Merge));
    // Its one merge wait, however it was asked for, in the same words, only while its checks still run: passed, it is
    // merging, and the wait is over.
    let line_waits = shown.is_some_and(|shown| {
        shown.state == ChangeSummaryState::Open
            && shown.queued != Some(true)
            && (by.merge_waits)(shown)
            && (step == Some("checks_running")
                || (step == Some("merging")
                    && shown
                        .checks
                        .as_ref()
                        .is_none_or(|checks| checks.outcome.as_str() != "passed")))
    });
    // Every merge it waited for called off, while the read still says it merges: not said any more, from the press on.
    let line_left = step == Some("merging")
        && task.changes.iter().any(waits_as_read)
        && !task.changes.iter().any(|one| {
            one.state == ChangeSummaryState::Open
                && (one.queued == Some(true) || (by.merge_waits)(one))
        });
    let doing = if step == Some("implement") && task.follow_up == Some(true) {
        Some(steps.following_up)
    } else if line_waits {
        Some(steps.ship_at.merge)
    } else if called_off || line_left {
        None
    } else {
        step_now(step, ship_at.as_ref().map(|at| at.as_str()))
    };
    let ready_word = || ready_word_of(&ready_of(task, shown));
    match status {
        TaskStatus::Yours => {
            if calls > 0 {
                return said(kit.you.to_owned());
            }
            // No call waits, yet the task does: issues its lead drafted wait to be filed, or changes it proposed to its
            // issue to be applied.
            if task.phase == Some(TaskPhase::Waiting) {
                let drafted = items.iter().any(|item| match item {
                    ThreadItem::IssueDraftItem(draft) => !matches!(
                        draft.content.state,
                        IssueDraftState::Filed | IssueDraftState::Discarded
                    ),
                    _ => false,
                });
                return said(
                    if drafted {
                        kind_words::issues()
                    } else {
                        kind_words::issue_changes()
                    }
                    .to_owned(),
                );
            }
            // A review drafted is the person's to post.
            if task.review.is_some() && !is_answered(reviewing_of(task)) {
                return said(text.drafted.to_owned());
            }
            // What its review after a merge found: the person's Fix it or Leave it, beside it.
            if let Some(after) = task
                .after_merge
                .as_ref()
                .filter(|after| after.state.as_str() == "found")
            {
                return said(
                    words()
                        .app
                        .shared
                        .after_merge
                        .sentence(after.findings.get(), &after.words),
                );
            }
            // Held for Ship: what waits on its branch, and Ship beside it, whatever kind of task it is.
            if let Some(held) = &task.held {
                return said(words().app.shared.ship.commits(held.commits.get()));
            }
            // A task that isn't a change, finished: settling it, or keeping it for later, is the person's.
            if matches!(task.kind, Some(TaskKind::Plain | TaskKind::Review)) {
                return said(text.finished.to_owned());
            }
            said(ready_word())
        }
        TaskStatus::Paused => {
            if let Some(waits) = &task.waits {
                return said(waits_words(
                    &(by.agent_name)(&waits.agent_id),
                    &(by.clock)(&waits.until),
                    Some(step),
                    waits.left.map(|left| left.get()),
                ));
            }
            // Held for the connection, it carries on by itself once it is back.
            if let Some(held) = &task.reconnects {
                return said(reconnects_words(held, by.clock));
            }
            // Kept for later: out of Needs you as it is, until the person writes to it or settles it.
            said(text.kept.to_owned())
        }
        TaskStatus::Queued => {
            // Held back for now, it says so and until when; why at length on hover.
            if let Some(queued) = &task.queued {
                return TaskStanding {
                    why: held_why_words(queued, Some(by.place)),
                    ..said(queued_words(queued))
                };
            }
            // Started Local, it waits for its checkout: another task's there, or the person's changes aren't committed.
            let local = &words().app.shared.local;
            TaskStanding {
                why: task
                    .waits_for_checkout
                    .as_ref()
                    .map(crate::shared::tasks::local::waits),
                ..said(local.word.to_owned())
            }
        }
        // Abandoned, it says so in place of where it stood, as stopped does.
        TaskStatus::Done => said(
            if task.state == "abandoned" {
                text.abandoned
            } else {
                kit.done
            }
            .to_owned(),
        ),
        TaskStatus::Stopped => TaskStanding {
            why: stopped_words(task.stopped.as_ref()),
            // Its pull request ready to merge as it is: said beside the word.
            ..said(
                if task.mergeable.is_some() {
                    steps.stopped_mergeable
                } else {
                    kit.stopped
                }
                .to_owned(),
            )
        },
        TaskStatus::Running => {
            // Accepted, and in its branch's merge queue: its host merges it once the queue's checks pass.
            if in_queue {
                return said(
                    step_now(Some(MERGE_QUEUE_STEP), None)
                        .map(str::to_owned)
                        .unwrap_or_else(ready_word),
                );
            }
            // Its folder coming back from its branch, set up again, before anything it was asked goes on.
            if task.folder == Some(ThreadSnapshotTaskFolder::Returning) {
                return said(text.returning.to_owned());
            }
            // On a step: what it does there, a review while its lead waits included.
            if let Some(doing) = doing {
                return said(doing.to_owned());
            }
            // Its merge called off, it stands as its pull request does, open and ready, while that ends.
            if called_off || line_left {
                return said(ready_word());
            }
            // Drafted by the coordinator, or its plan counting down or held: being planned.
            if matches!(
                task.phase,
                Some(TaskPhase::Drafting | TaskPhase::Planned | TaskPhase::Held)
            ) {
                return said(text.planning.to_owned());
            }
            // Its lead's session kept, with no turn running: idle; else at work, between agents, or on its way.
            let idle = snapshot
                .session
                .as_ref()
                .is_some_and(|session| session.held && !session.turn_running);
            said(if idle { text.idle } else { text.working }.to_owned())
        }
    }
}

/// A task's clock runs while it is under way or waits on the person.
pub fn ticking(snapshot: &ThreadSnapshot) -> bool {
    snapshot
        .session
        .as_ref()
        .is_some_and(|session| session.turn_running)
        || matches!(
            snapshot.task.phase,
            Some(TaskPhase::Running | TaskPhase::Waiting)
        )
}

/// When an item was written.
fn created_at(item: &ThreadItem) -> Option<&str> {
    crate::shared::thread::blocks::common(item).map(|common| common.created_at)
}

/// How long a task has run: from its start until now while its clock runs; once ready, until its last step reported;
/// stopped, until the last thing it said; settled, until it settled. None before it starts.
pub fn elapsed_of(snapshot: &ThreadSnapshot, items: &[ThreadItem], now: &str) -> Option<String> {
    let task = &snapshot.task;
    let started = task.started_at.as_deref()?;
    if task.external_wait.is_some() {
        return None;
    }
    if let Some(settled) = &task.settled_at {
        return Some(running(started, settled));
    }
    if ticking(snapshot) {
        return Some(running(started, now));
    }
    let last = if task.phase == Some(TaskPhase::Ready) {
        items
            .iter()
            .rev()
            .find(|item| matches!(item, ThreadItem::StepResultItem(_)))
    } else {
        items.last()
    };
    Some(running(started, last.and_then(created_at).unwrap_or(now)))
}

/// How long the step it is on has run, while it runs: what its header's card says beside that step.
pub fn took_of(snapshot: &ThreadSnapshot, now: &str) -> Option<String> {
    let task = &snapshot.task;
    if task.external_wait.is_some() || task.phase != Some(TaskPhase::Running) {
        return None;
    }
    task.step.as_ref()?;
    Some(running(task.step_at.as_deref()?, now))
}

/// Where a step of a task's stands on its track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStands {
    Done,
    Now,
    Todo,
}

/// A step of its plan, for its header, with who does it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderStep {
    pub label: String,
    pub stands: StepStands,
    pub who: String,
}

/// Its plan's steps, for its header, each with who does it: the work its lead, the one on it now or last, and each review
/// the agent its plan names.
pub fn steps_of(
    snapshot: &ThreadSnapshot,
    lead: &str,
    named: &dyn Fn(&str, Option<&str>) -> String,
) -> Vec<HeaderStep> {
    let task = &snapshot.task;
    let names = step_names(&task.steps, task.follow_up == Some(true));
    let step = task.step.as_deref();
    let at = step_index(&names, step);
    let done = matches!(task.phase, Some(TaskPhase::Ready | TaskPhase::Settled))
        || is_automated_step(step);
    names
        .iter()
        .zip(task.steps.iter().filter(|one| !one.skipped))
        .enumerate()
        .map(|(index, (label, one))| HeaderStep {
            label: (*label).to_owned(),
            stands: if done || index < at {
                StepStands::Done
            } else if index == at {
                StepStands::Now
            } else {
                StepStands::Todo
            },
            who: match one.key {
                PlanStepKey::Implement => lead.to_owned(),
                PlanStepKey::Review => named(&one.agent_id, one.model.as_deref()),
            },
        })
        .collect()
}

/// Whether a task has outputs to show: a pull request, or anything changed or committed on its branch (`Outputs.tsx`'s
/// `hasOutputs`).
pub fn has_outputs(snapshot: &ThreadSnapshot) -> bool {
    let task = &snapshot.task;
    !task.changes.is_empty()
        || !task.files.is_empty()
        || task.commits.get() > 0.0
        || !task.here.is_empty()
        || !task.merged.is_empty()
}

/// The face a task opens on. A call waiting on the person is answered in the conversation, whatever the task is. Otherwise
/// a change that is ready, or merged here with its remote still to have it, opens on what it made; any other task has
/// nothing to accept in its outputs, so it opens on its conversation.
pub fn opening_face(snapshot: &ThreadSnapshot) -> Face {
    let task = &snapshot.task;
    let change = task.kind.is_none_or(|kind| kind == TaskKind::Change);
    if !snapshot.attention.is_empty() || !change {
        return Face::Talk;
    }
    let to_accept =
        matches!(task.phase, Some(TaskPhase::Ready | TaskPhase::Kept)) && has_outputs(snapshot);
    if to_accept || task.merged.iter().any(|one| one.ahead.get() > 0.0) {
        Face::Out
    } else {
        Face::Talk
    }
}
