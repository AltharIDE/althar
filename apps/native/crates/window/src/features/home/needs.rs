//! What waits on the person across every project, as the home and the edge of the screen both list it: each call and
//! each task ready to accept, as a line of its kind with the one thing to know to answer it. A permission is answered
//! where it is; a stuck step opens its task. A ready change says what stands between it and merging, as its board card
//! does, and where the place offers it (the home), its button is the one next thing to do: push or accept and merge,
//! right there, saying why when that failed and offering to try again; asking its lead to fix the checks or resolve a
//! conflict is a link into its task, where the lead is told. Answered there, its line stays where it was, at its
//! height, and goes quiet, with what was said where its answers were, until the place is left.
//!
//! The line itself (`needLineOf`) is the view's, drawn on the kit's `NeedLine` (`view`).

use std::collections::HashMap;

use althar_contract::{
    AfterMergeReviewState, BoardCall, BoardTask, ChangeSummary, ChangeSummaryState,
    HomeEventStepResultStep, ProjectInk, StuckStep, StuckStepWhy, TaskKind,
};
use althar_words::args::{Stuck, StuckLimit};
use althar_words::words;
use jiff::Timestamp;

use crate::data::boards::{HomeAsked, HomeWork};
use crate::shared::calls::{
    Glance, Reply, ask_of, brief_of as question_brief, command_of, title_of, where_of,
};
use crate::shared::tasks::standing::{NextThing, facts_of, standing_of};
use crate::shared::tasks::waiting::{
    ReadyTask, is_unshipped, issues_word_of, kind_words, ready_text, ready_word_of,
    waits_to_come_back,
};
use crate::shared::tasks::{Waiting, abandoned_blocker};
use crate::shared::words::{clock, device};

/// A project as the home draws it: its mark, from its id, which outlives its name; its ink; its name.
// kit: home/ProjectRef once the kit is the model's to name.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectRef {
    pub seed: String,
    pub ink: ProjectInk,
    pub name: String,
}

/// What an answered call's line says, in the glossary's words.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub kind: String,
    pub said: String,
    pub note: String,
    pub denied: bool,
}

/// Something that waits on the person, said once for every place that lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub id: String,
    pub thread_id: String,
    pub kind: String,
    pub project: ProjectRef,
    pub title: String,
    /// The command a permission asks to run.
    pub command: Option<String>,
    /// Otherwise, what to answer by: why it stalled, or the change and what stands between it and merging.
    pub brief: Option<String>,
    /// A permission, which is answered in place.
    pub permission: Option<HomeAsked>,
    /// What its button says where it only opens its task, where that isn't Open: Review, for work to look over and
    /// accept.
    pub opens: Option<String>,
    /// A step stuck on its agent's sign-in, by the agent's id: its line signs it in again, as the task's card does.
    pub sign_in: Option<String>,
    /// A ready change: the task, and the one next thing its pull request needs, done from its line where the place
    /// offers it.
    pub ready: Option<(HomeWork, NextThing)>,
    /// Answered here: which way, what was said, and where it was kept or what to do instead.
    pub answer: Option<Answer>,
}

/// A permission answered here, kept where it was until the place is left: the call, and what was said.
#[derive(Clone, Debug, PartialEq)]
pub struct AnsweredCall {
    pub call: HomeAsked,
    pub reply: Reply,
}

/// What an answered call's line says, in the glossary's words.
fn answer_of(reply: &Reply, project: &ProjectRef) -> Answer {
    let t = &words().app.projects.needs.settled;
    let denied = !reply.allow;
    Answer {
        kind: if denied { t.denied } else { t.allowed }.to_owned(),
        said: match (&reply.always, denied) {
            (None, _) => t.once,
            (Some(_), true) => t.never,
            (Some(_), false) => t.always,
        }
        .to_owned(),
        note: if reply.always.is_some() {
            t.kept_in(&project.name)
        } else {
            reply
                .reason
                .clone()
                .unwrap_or_else(|| t.answered_in(&project.name))
        },
        denied,
    }
}

/// Whether one call came before another, in the store's order: when each came, then its id.
fn before(a: &BoardCall, b: &BoardCall) -> bool {
    a.created_at < b.created_at || (a.created_at == b.created_at && a.id < b.id)
}

/// The calls as the runtime lists them, with each answered here that it no longer lists put back where it came, so a
/// line answered stays where it was.
fn with_answered(calls: &[HomeAsked], answered: &[AnsweredCall]) -> Vec<HomeAsked> {
    let mut all = calls.to_vec();
    for one in answered {
        if calls
            .iter()
            .any(|listed| listed.call.id == one.call.call.id)
        {
            continue;
        }
        match all
            .iter()
            .position(|listed| before(&one.call.call, &listed.call))
        {
            Some(at) => all.insert(at, one.call.clone()),
            None => all.push(one.call.clone()),
        }
    }
    all
}

/// A pull request's repository by its last part, then its name: `api #12`.
fn where_is(repository: &str, prefix: &str, number: impl std::fmt::Display) -> String {
    let short = repository.rsplit('/').next().unwrap_or(repository);
    format!("{short} {prefix}{number}")
}

fn change_where(change: &ChangeSummary) -> String {
    where_is(&change.repository, &change.prefix, change.number.get())
}

/// What a ready task's line says to accept it by: its change, where and how its checks went and how big, or what is on
/// its branch.
pub fn brief_of(task: &BoardTask) -> Option<String> {
    let text = &words().app.projects.needs;
    // A review drafted: their pull request, whose, and what the draft found.
    if let Some(reviewing) = &task.reviewing {
        return Some(
            [
                where_is(&reviewing.repository, "#", reviewing.number),
                text.by(&reviewing.author),
                text.findings(reviewing.findings as f64),
            ]
            .join(" · "),
        );
    }
    // A task that isn't a change, finished: what its lead said, in its first line; else where it wrote.
    if task.kind == TaskKind::Plain
        && let Some(said) = task
            .summary
            .as_deref()
            .and_then(|summary| summary.split('\n').find(|line| !line.trim().is_empty()))
    {
        return Some(said.to_owned());
    }
    // A change that built nothing: what its lead leaves to the person; its word says the rest.
    if task.nothing_built == Some(true) {
        return ask_of(task.summary.as_deref());
    }
    // What a review after a merge found: which merge it was about; its word says how many.
    if let Some(after) = &task.after_merge
        && after.state == AfterMergeReviewState::Found
    {
        return Some(words().app.shared.after_merge.after(&after.words));
    }
    let change = task.change.as_ref();
    let open = change.filter(|change| change.state == ChangeSummaryState::Open);
    // Held for Ship: how many commits wait, and on which pull request where one is open.
    if let Some(held) = &task.held {
        return Some(
            open.map(change_where)
                .into_iter()
                .chain([words().app.shared.ship.commits(held.commits.into())])
                .collect::<Vec<_>>()
                .join(" · "),
        );
    }
    // Commits after its last pull request merged or closed: a new one is the person's to open.
    if let Some(after) = &task.unshipped
        && is_unshipped(true, change.map(|change| change.state))
    {
        return Some(text.in_none(after.commits as f64, after.add as f64, after.del as f64));
    }
    let Some(change) = change else {
        return Some(match &task.changed {
            None => text.on_branch.to_owned(),
            Some(changed) => {
                text.branch_size(changed.files.into(), changed.add.into(), changed.del.into())
            }
        });
    };
    let at = change_where(change);
    // One merged or closed has nothing in its way; it says only which it was.
    if change.state != ChangeSummaryState::Open {
        return Some(at);
    }
    // What stands between it and merging, as the board's card says it, or how its checks went where nothing does; then
    // how big.
    let size = match (change.additions, change.deletions) {
        (Some(additions), Some(deletions)) => {
            Some(format!("+{} −{}", additions.get(), deletions.get()))
        }
        _ => None,
    };
    Some(
        [at].into_iter()
            .chain(
                facts_of(change, &standing_of(change))
                    .into_iter()
                    .map(|one| one.words),
            )
            .chain(size)
            .collect::<Vec<_>>()
            .join(" · "),
    )
}

/// A ready change whose conflict Althar didn't ask of its lead: its pull request, then why, as its card says.
fn unsent_brief_of(task: &BoardTask) -> Option<String> {
    let unsent = task.conflict_unsent.as_ref()?;
    Some(match &task.change {
        None => unsent.clone(),
        Some(change) => format!("{} · {unsent}", change_where(change)),
    })
}

/// The one next thing a ready task's open pull request needs, where it has one: none for a review, a plain task, a
/// conflict handed back, checks its lead brought to the person, or its lead's last work still on its worker.
pub fn next_of(task: &BoardTask) -> Option<NextThing> {
    if let Some(after) = &task.after_merge
        && after.state == AfterMergeReviewState::Found
    {
        return Some(NextThing::FixAfterMerge {
            words: after.words.clone(),
        });
    }
    // Neither Ship nor Merge until its lead's last work comes home from its worker, which its brief says.
    if waits_to_come_back(&ReadyTask::of(task)) {
        return None;
    }
    if let Some(held) = &task.held
        && task.kind != TaskKind::Review
    {
        return Some(NextThing::Ship {
            commits: held.commits.into(),
        });
    }
    if task.kind != TaskKind::Change || task.handed_back.is_some() || task.checks_back.is_some() {
        return None;
    }
    let change = task
        .change
        .as_ref()
        .filter(|change| change.state == ChangeSummaryState::Open)?;
    standing_of(change).next
}

/// What the lines are said with: the projects by id, who an agent and a model are by name, how a command reads at a
/// glance (the kit's `commandGlance`), and the time, for when a usage limit resets.
#[derive(Clone, Copy)]
pub struct Saying<'a> {
    pub refs: &'a HashMap<String, ProjectRef>,
    pub agent_name: &'a dyn Fn(Option<&str>) -> String,
    /// A model by its name, for who asks a question; the agent's name without it.
    pub model_name: &'a dyn Fn(&str, Option<&str>) -> String,
    pub glance: &'a dyn Fn(&str) -> Glance,
    pub now: Timestamp,
}

/// What waits, each kind in its turn.
#[derive(Default)]
pub struct Waits<'a> {
    /// The calls as the runtime lists them, answered here or not.
    pub calls: &'a [HomeAsked],
    /// Calls answered here: each stays where it was, among the others, as it was answered.
    pub answered: &'a [AnsweredCall],
    /// Tasks that wait on issues their lead drafted, or changes to their issue, for the person to file or apply.
    pub issues: &'a [HomeWork],
    /// Plans that wait for a task that was abandoned: its page starts it anyway, reopens that one, or stops waiting.
    pub abandoned: &'a [HomeWork],
    pub ready: &'a [HomeWork],
}

/// A stuck step as its sentences read it.
fn stuck_words<'a>(stuck: &'a StuckStep) -> Stuck<'a> {
    Stuck {
        why: stuck.why.as_str(),
        detail: stuck.detail.as_deref(),
        service: stuck.service.as_deref(),
        round: stuck.round.into(),
        open: stuck.open.into(),
        limit: stuck.limit.as_ref().map(|limit| StuckLimit {
            left: limit.left.map(Into::into),
        }),
        queued: stuck.queued,
        into: stuck.into.as_deref(),
    }
}

/// What a stuck step's line says: what went wrong, in a few words (the task's `StuckCall`, its `text.what` and
/// `text.publishing`).
fn stuck_brief(stuck: &StuckStep, saying: &Saying<'_>) -> String {
    let text = &words().app.task.stuck;
    if stuck.step == HomeEventStepResultStep::Publish && stuck.why != StuckStepWhy::NotConnected {
        return text.publishing(&stuck_words(stuck));
    }
    let named = (saying.agent_name)(stuck.agent_id.as_deref());
    let agent = if named.is_empty() {
        words().app.projects.needs.the_agent
    } else {
        named.as_str()
    };
    let resets = stuck
        .limit
        .as_ref()
        .and_then(|limit| limit.resets_at.as_deref())
        .map(|at| clock(at, saying.now));
    text.what(&stuck_words(stuck), agent, device().this, resets.as_deref())
}

fn bare(id: &str, thread_id: &str, kind: &str, project: &ProjectRef, title: &str) -> Need {
    Need {
        id: id.to_owned(),
        thread_id: thread_id.to_owned(),
        kind: kind.to_owned(),
        project: project.clone(),
        title: title.to_owned(),
        command: None,
        brief: None,
        permission: None,
        opens: None,
        sign_in: None,
        ready: None,
        answer: None,
    }
}

/// The words of a change whose pull request, or branch, stands to be looked over and accepted.
fn to_accept(word: &str) -> bool {
    [
        kind_words::ready(),
        ready_text::blocked(),
        ready_text::ready_on_push(),
        ready_text::checks_stuck(),
    ]
    .contains(&word)
}

/// Whether a ready task's line opens it to review: a review drafted, or a change to look over and accept, whatever
/// stands in its way. Not what its lead handed back, a conflict or failing checks, which its task is where it is
/// settled, as its card on the board opens it, and not what else of it is the person's (its lead's answer, what waits
/// for Ship, what a review found).
fn reviews(task: &BoardTask, word: &str) -> bool {
    word == kind_words::drafted()
        || (task.handed_back.is_none() && task.checks_back.is_none() && to_accept(word))
}

/// The calls first, then the tasks that wait on issues to file, those whose lead stopped, then the tasks ready to
/// accept; any in a project not known yet waits until it is.
pub fn needs_of(waits: &Waits<'_>, saying: &Saying<'_>) -> Vec<Need> {
    let mut needs = Vec::new();
    for asked in with_answered(waits.calls, waits.answered) {
        let Some(project) = saying.refs.get(&asked.project_id) else {
            continue;
        };
        let call = &asked.call;
        let command = call.command.as_deref();
        let title = || title_of(&call.title, command, saying.glance);
        let shown = || command_of(&call.title, command, call.label.as_deref(), saying.glance);
        let reply = waits
            .answered
            .iter()
            .find(|one| one.call.call.id == call.id)
            .map(|one| &one.reply);
        if let Some(reply) = reply {
            needs.push(Need {
                command: shown(),
                answer: Some(answer_of(reply, project)),
                ..bare(
                    &call.id,
                    &call.thread_id,
                    kind_words::permission(),
                    project,
                    title(),
                )
            });
            continue;
        }
        // An agent's question is answered where it was asked: its line says what it asks, and opens it there. A
        // question's line stays calm: what it asks first, why, and Answer takes the person to it, where its options
        // are.
        if call.kind.as_str() == "question" {
            needs.push(Need {
                brief: question_brief(
                    call.task_title.as_deref(),
                    call.question.as_ref(),
                    saying.model_name,
                ),
                ..bare(
                    &call.id,
                    &call.thread_id,
                    kind_words::question(),
                    project,
                    &call.title,
                )
            });
            continue;
        }
        needs.push(match &call.stuck {
            None => Need {
                command: shown(),
                permission: Some(asked.clone()),
                ..bare(
                    &call.id,
                    &call.thread_id,
                    kind_words::permission(),
                    project,
                    title(),
                )
            },
            Some(stuck) => Need {
                brief: Some(stuck_brief(stuck, saying)),
                sign_in: stuck.agent_id.clone().filter(|_| {
                    matches!(
                        stuck.why,
                        StuckStepWhy::SignedOut | StuckStepWhy::SignInEnded
                    )
                }),
                ..bare(
                    &call.id,
                    &call.thread_id,
                    call_kind(call),
                    project,
                    &where_of(call.task_title.as_deref()),
                )
            },
        });
    }
    // Issues to file, or changes to apply, in its task, where its lead drafted them.
    for work in waits.issues {
        if let Some(project) = saying.refs.get(&work.project_id) {
            let task = &work.task;
            needs.push(bare(
                &task.task_id,
                &task.thread_id,
                issues_word_of(task.issues.as_ref()),
                project,
                &task.title,
            ));
        }
    }
    // A plan that waits for a task that was abandoned, saying which.
    for work in waits.abandoned {
        if let Some(project) = saying.refs.get(&work.project_id) {
            let task = &work.task;
            let gone = abandoned_blocker(Waiting {
                phase: Some(task.phase),
                waits_for: task.waits_for.as_deref(),
            });
            needs.push(Need {
                brief: gone.map(|gone| words().app.shared.blockers.abandoned(&gone.title)),
                ..bare(
                    &task.task_id,
                    &task.thread_id,
                    kind_words::abandoned(),
                    project,
                    &task.title,
                )
            });
        }
    }
    for work in waits.ready {
        // `ready` is the tasks that wait on the person: a task that finished and isn't a change among them.
        let Some(project) = saying.refs.get(&work.project_id) else {
            continue;
        };
        let task = &work.task;
        let ready = ReadyTask::of(task);
        // Its conflict not asked of its lead (the person turned that off, say): why, beside the button, never the
        // button alone.
        let brief = task
            .checks_back
            .clone()
            .or_else(|| task.handed_back.clone())
            .or_else(|| unsent_brief_of(task))
            .or_else(|| {
                waits_to_come_back(&ready)
                    .then(|| task.not_in_workspace.clone())
                    .flatten()
            })
            .or_else(|| brief_of(task));
        let word = ready_word_of(&ready);
        needs.push(Need {
            opens: reviews(task, &word).then(|| words().app.projects.needs.review.to_owned()),
            brief,
            ready: next_of(task).map(|next| (work.clone(), next)),
            ..bare(&task.task_id, &task.thread_id, &word, project, &task.title)
        });
    }
    needs
}

/// A call's kind, in its word (`callKindOf`), read off the board's own call.
pub fn call_kind(call: &BoardCall) -> &'static str {
    match (call.kind.as_str(), &call.stuck) {
        ("question", _) => kind_words::question(),
        ("checkout", _) => kind_words::checkout(),
        (_, None) => kind_words::permission(),
        (_, Some(stuck)) => match stuck.why {
            StuckStepWhy::UsageLimit => kind_words::limit(),
            StuckStepWhy::WaitingOnPerson => kind_words::waiting(),
            _ => kind_words::stuck(),
        },
    }
}

/// The work in progress, counted, for the edge's one line: how much, and of it, how much is held for a reset. A task
/// whose lead stopped isn't in progress: it waits on the person, among what needs them, as on the board.
// kit: home/EdgeWork once the kit is the model's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct EdgeWork {
    pub in_progress: usize,
    pub held: usize,
}

pub fn work_of(working: &[HomeWork]) -> EdgeWork {
    EdgeWork {
        in_progress: working.len(),
        held: working
            .iter()
            .filter(|work| work.task.waits.is_some())
            .count(),
    }
}
