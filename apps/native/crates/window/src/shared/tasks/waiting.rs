//! What waits on the person, the one rule every place says it by (the contract's `attention/waiting.ts`, which the
//! renderer's `shared/tasks/standing.ts` and `shared/calls/calls.ts` re-export): one word a kind (`kind_words`), and a
//! ready task's word (`ready_word_of`); and where each task waits on the person, if it does (`waiting_on`), which the board's
//! lanes, Home, the edge and the tabs all count by.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use althar_contract::ChangeSummary;
use althar_contract::ChangeSummaryState;
use althar_contract::{BlockerStanding, BoardCall, BoardTask, BoardTaskIssues, TaskPhase};
use althar_words::words;

use crate::data::merges::queued_to_merge;

use super::standing::{Blocker, NextThing, is_blocked, push_resolves, standing_of};

/// What waits on the person, by kind, in the words every place uses for it (docs/glossary.md).
pub mod kind_words {
    use althar_words::words;

    pub fn permission() -> &'static str {
        words().errors.work.waiting.permission
    }
    pub fn stuck() -> &'static str {
        words().errors.work.waiting.stuck
    }
    pub fn waiting() -> &'static str {
        words().errors.work.waiting.waiting
    }
    pub fn question() -> &'static str {
        words().errors.work.waiting.question
    }
    pub fn checkout() -> &'static str {
        words().errors.work.waiting.checkout
    }
    pub fn limit() -> &'static str {
        words().errors.work.waiting.limit
    }
    pub fn ready() -> &'static str {
        words().errors.work.waiting.ready
    }
    pub fn nothing_built() -> &'static str {
        words().errors.work.waiting.nothing_built
    }
    pub fn unshipped() -> &'static str {
        words().errors.work.waiting.unshipped
    }
    pub fn drafted() -> &'static str {
        words().errors.work.waiting.drafted
    }
    pub fn finished() -> &'static str {
        words().errors.work.waiting.finished
    }
    pub fn not_shipped() -> &'static str {
        words().errors.work.waiting.not_shipped
    }
    pub fn replied() -> &'static str {
        words().errors.work.waiting.replied
    }
    pub fn stopped() -> &'static str {
        words().errors.work.waiting.stopped
    }
    pub fn abandoned() -> &'static str {
        words().errors.work.waiting.abandoned
    }
    pub fn issues() -> &'static str {
        words().errors.work.waiting.issues
    }
    pub fn issue_changes() -> &'static str {
        words().errors.work.waiting.issue_changes
    }
}

/// A ready change's word, where it isn't plainly ready to accept (`readyText`).
pub mod ready_text {
    use althar_words::words;

    pub fn merge_conflict() -> &'static str {
        words().errors.work.ready.merge_conflict
    }
    pub fn blocked() -> &'static str {
        words().errors.work.ready.blocked
    }
    pub fn ready_on_push() -> &'static str {
        words().errors.work.ready.ready_on_push
    }
    pub fn checks_stuck() -> &'static str {
        words().errors.work.ready.checks_stuck
    }
    pub fn to_push() -> &'static str {
        words().errors.work.ready.to_push
    }
}

/// What a review after a merge found, in a word: how many.
pub fn found_words(n: f64) -> String {
    words().errors.work.found(n)
}

/// What a review task's card knows of its review: whether it was posted, whether a draft waits since, and whether it
/// ever had one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reviewing {
    /// Whether it was posted (`posted != null`).
    pub posted: bool,
    pub waiting: Option<bool>,
    pub drafted: Option<bool>,
}

/// A review whose review was posted, written to again, that its lead answered drafting nothing to post: finished, as a
/// quick task is.
pub fn is_answered(reviewing: Option<Reviewing>) -> bool {
    reviewing.is_some_and(|reviewing| reviewing.posted && reviewing.waiting == Some(false))
}

/// A review that never had a draft saved, as where its lead's draft couldn't be. Once its lead has finished, Done
/// settles it, as nothing will ever post. One whose draft the person discarded isn't.
pub fn is_undrafted(reviewing: Option<Reviewing>) -> bool {
    reviewing.is_some_and(|reviewing| reviewing.drafted == Some(false))
}

/// Whether a task has commits after its last pull request merged or closed (or with none), and no pull request open to
/// accept.
pub fn is_unshipped(unshipped: bool, change_state: Option<ChangeSummaryState>) -> bool {
    unshipped && change_state != Some(ChangeSummaryState::Open)
}

/// What of a ready task its word is read from: the card's own fields, `change` the pull request it shows.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReadyTask<'a> {
    pub kind: Option<&'a str>,
    pub change: Option<&'a ChangeSummary>,
    pub reviewing: Option<Reviewing>,
    pub handed_back: Option<&'a str>,
    pub conflict_unsent: Option<&'a str>,
    pub not_in_workspace: Option<&'a str>,
    pub unshipped: bool,
    pub nothing_built: bool,
    pub held: bool,
    pub replied: bool,
    /// `afterMerge`: its state and how many it found.
    pub after_merge: Option<(&'a str, f64)>,
}

impl<'a> ReadyTask<'a> {
    /// What a board's card says of it.
    pub fn of(task: &'a BoardTask) -> ReadyTask<'a> {
        ReadyTask {
            kind: Some(task.kind.as_str()),
            change: task.change.as_ref(),
            reviewing: task.reviewing.as_ref().map(|reviewing| Reviewing {
                posted: reviewing.posted.is_some(),
                waiting: reviewing.waiting,
                drafted: reviewing.drafted,
            }),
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
                .map(|after| (after.state.as_str(), after.findings.into())),
        }
    }
}

/// Whether a ready task's Ship or Merge waits for its lead's last work on its worker to come back.
pub fn waits_to_come_back(task: &ReadyTask<'_>) -> bool {
    task.not_in_workspace.is_some()
        && task.kind != Some("review")
        && (task.kind != Some("plain") || task.held)
}

/// Which word `ready_word_of` says, so a notification can say the same one in the window's language.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReadyKind {
    Found(f64),
    Drafted,
    Blocked,
    NotShipped,
    Finished,
    Replied,
    MergeConflict,
    NothingBuilt,
    Unshipped,
    Ready,
    ReadyOnPush,
    ToPush,
    ChecksStuck,
}

/// Which word a ready task is in, as its card, its header, the workspace, the edge, the bar and a notification all say
/// it. What a review after a merge found comes first; then a review drafted; a change whose lead's last work hasn't come
/// back; what waits for Ship; a task that isn't a change, finished. A change: its lead's answer, unread; a conflict that
/// is the person's; nothing built; commits for a new pull request; its open pull request with something in its way, or
/// what a push puts right, or checks still running that Althar gave up waiting on; else ready to accept.
pub fn ready_kind_of(task: &ReadyTask<'_>) -> ReadyKind {
    if let Some(("found", findings)) = task.after_merge {
        return ReadyKind::Found(findings);
    }
    if task.kind == Some("review") && !is_answered(task.reviewing) {
        return ReadyKind::Drafted;
    }
    // Its lead's last work still on its worker: nothing of it ships or merges until it comes back.
    if waits_to_come_back(task) {
        return ReadyKind::Blocked;
    }
    if task.held {
        return ReadyKind::NotShipped;
    }
    if matches!(task.kind, Some("plain" | "review")) {
        return ReadyKind::Finished;
    }
    let latest = task.change;
    let latest_open = latest.is_some_and(|change| change.state == ChangeSummaryState::Open);
    let change = if !task.unshipped || latest_open {
        latest
    } else {
        None
    };
    if task.replied && !latest_open && !task.unshipped {
        return ReadyKind::Replied;
    }
    // Its lead's answer, unread, beside an open pull request whose checks only run: reading it is what is asked.
    let blockers = match latest {
        Some(latest) if latest_open => standing_of(latest).blockers,
        _ => Vec::new(),
    };
    let quiet = blockers
        .iter()
        .any(|one| matches!(one, Blocker::Running { .. }))
        && blockers
            .iter()
            .all(|one| matches!(one, Blocker::Running { .. } | Blocker::Going { .. }));
    if task.replied && quiet && task.handed_back.is_none() && task.conflict_unsent.is_none() {
        return ReadyKind::Replied;
    }
    if task.handed_back.is_some() || task.conflict_unsent.is_some() {
        return ReadyKind::MergeConflict;
    }
    if task.nothing_built {
        return ReadyKind::NothingBuilt;
    }
    if change.is_none() && task.unshipped {
        return ReadyKind::Unshipped;
    }
    let Some(change) = change.filter(|change| change.state == ChangeSummaryState::Open) else {
        return ReadyKind::Ready;
    };
    let standing = standing_of(change);
    if is_blocked(&standing) {
        return ReadyKind::Blocked;
    }
    if push_resolves(&standing) {
        return ReadyKind::ReadyOnPush;
    }
    // Its checks still run: commits the person pushes come first, as pushing runs them again; else Althar gave up waiting
    // on them. Never "Ready to accept", nor a state alone.
    if standing
        .blockers
        .iter()
        .any(|one| matches!(one, Blocker::Running { .. }))
    {
        return if matches!(standing.next, Some(NextThing::Push { .. })) {
            ReadyKind::ToPush
        } else {
            ReadyKind::ChecksStuck
        };
    }
    ReadyKind::Ready
}

/// A ready task's word, by its kind, in the language in use.
pub fn ready_kind_word(kind: ReadyKind) -> String {
    match kind {
        ReadyKind::Found(findings) => found_words(findings),
        ReadyKind::Drafted => kind_words::drafted().to_string(),
        ReadyKind::Blocked => ready_text::blocked().to_string(),
        ReadyKind::NotShipped => kind_words::not_shipped().to_string(),
        ReadyKind::Finished => kind_words::finished().to_string(),
        ReadyKind::Replied => kind_words::replied().to_string(),
        ReadyKind::MergeConflict => ready_text::merge_conflict().to_string(),
        ReadyKind::NothingBuilt => kind_words::nothing_built().to_string(),
        ReadyKind::Unshipped => kind_words::unshipped().to_string(),
        ReadyKind::Ready => kind_words::ready().to_string(),
        ReadyKind::ReadyOnPush => ready_text::ready_on_push().to_string(),
        ReadyKind::ToPush => ready_text::to_push().to_string(),
        ReadyKind::ChecksStuck => ready_text::checks_stuck().to_string(),
    }
}

pub fn ready_word_of(task: &ReadyTask<'_>) -> String {
    ready_kind_word(ready_kind_of(task))
}

/// What a task's lead left for the person on a tracker, in a word: issues to file first, else changes to its issue
/// (`issuesWordOf`).
pub fn issues_word_of(issues: Option<&BoardTaskIssues>) -> &'static str {
    if issues.is_some_and(|issues| issues.drafts > 0) {
        kind_words::issues()
    } else {
        kind_words::issue_changes()
    }
}

/// What of a task's card placing it reads (`Placed`): a board's task, or Home's, which is one with its project.
pub trait Placed {
    fn card(&self) -> &BoardTask;

    /// The card, to hold: the same one where it is held already.
    fn shared(&self) -> Arc<BoardTask> {
        Arc::new(self.card().clone())
    }
}

impl Placed for BoardTask {
    fn card(&self) -> &BoardTask {
        self
    }
}

/// Whether a plan not started waits for a task that was abandoned (tasks wait for their blockers): it starts by itself
/// no more, and waits on the person instead, in Needs you, to start anyway, reopen that one or stop waiting
/// (`blockerAbandoned`).
pub fn blocker_abandoned(task: &BoardTask) -> bool {
    matches!(task.phase, TaskPhase::Planned | TaskPhase::Held)
        && task
            .waits_for
            .iter()
            .flatten()
            .any(|one| one.stands == BlockerStanding::Abandoned)
}

/// An aside, a chat on Scratch: off the board's lanes and every count, but for a call of its that waits, and once it is
/// settled (`isAside`).
pub fn is_aside(task: &BoardTask) -> bool {
    task.scratch == Some(true) && !matches!(task.phase, TaskPhase::Waiting | TaskPhase::Settled)
}

/// The calls that stand for what waits on the person: a task that waits on several shows its oldest, once (answering
/// it brings the next), and the calls no waiting task holds each stand alone. So a task with two calls is one thing
/// everywhere (`standingCalls`). By their place among `calls`.
pub fn standing_calls<T: Placed>(tasks: &[T], calls: &[BoardCall]) -> Vec<usize> {
    let waiting: HashSet<&str> = tasks
        .iter()
        .map(Placed::card)
        .filter(|task| matches!(task.phase, TaskPhase::Waiting | TaskPhase::Stopped))
        .map(|task| task.task_id.as_str())
        .collect();
    let mut oldest: HashMap<&str, usize> = HashMap::new();
    for (index, call) in calls.iter().enumerate() {
        let Some(task_id) = call.task_id.as_deref().filter(|id| waiting.contains(id)) else {
            continue;
        };
        match oldest.get(task_id) {
            Some(held) if calls[*held].created_at <= call.created_at => {}
            _ => {
                oldest.insert(task_id, index);
            }
        }
    }
    (0..calls.len())
        .filter(|index| match calls[*index].task_id.as_deref() {
            Some(task_id) if waiting.contains(task_id) => oldest.get(task_id) == Some(index),
            _ => true,
        })
        .collect()
}

/// Where what waits on the person stands, each thing once (`WaitingOn`).
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingOn<T> {
    /// Tasks that wait on a call of the person's, with the call that stands for them: its oldest.
    pub waiting: Vec<(T, BoardCall)>,
    /// Tasks that wait on nothing but issues their lead drafted, or changes it proposed to their issue, for the person.
    pub issues: Vec<T>,
    /// Calls no waiting task holds: the coordinator's questions, a held plan's.
    pub calls: Vec<BoardCall>,
    /// Stopped tasks with no open call: held Up next until the person resumes them, outside Needs you.
    pub stopped: Vec<T>,
    /// Work ready for the person: every ready task, but one its host is merging.
    pub ready: Vec<T>,
    /// Plans that wait for a task that was abandoned: no longer Up next, but the person's (`blocker_abandoned`).
    pub abandoned: Vec<T>,
    /// Tasks said to wait whose call isn't read yet: under way until it is, never in Needs you for a moment (DEV-173).
    pub unread: Vec<T>,
}

impl<T> WaitingOn<T> {
    /// How many things wait on the person, each once: what the board's Needs you, its tab, the workspace, the edge and
    /// the Dock count (`waitingCount`).
    pub fn count(&self) -> usize {
        self.waiting.len()
            + self.issues.len()
            + self.calls.len()
            + self.ready.len()
            + self.abandoned.len()
    }
}

/// Where each task waits on the person, if it does, from its card and the calls that wait: on a call (its oldest
/// standing for it), on issues to file or apply, or ready, or a plan waiting for a task that was abandoned; stopped
/// tasks with no call wait Up next; an aside off all of it. `merging`: tasks the person is merging, at work until they
/// settle, as one in its merge queue (`waitingOn`).
pub fn waiting_on<T: Placed + Clone>(
    tasks: &[T],
    calls: &[BoardCall],
    merging: &HashSet<String>,
) -> WaitingOn<T> {
    let shown: Vec<&T> = tasks.iter().filter(|task| !is_aside(task.card())).collect();
    let standing: Vec<&BoardCall> = {
        let cards: Vec<&BoardTask> = shown.iter().map(|task| task.card()).collect();
        standing_calls(&cards, calls)
            .into_iter()
            .map(|index| &calls[index])
            .collect()
    };
    let held: HashMap<&str, &BoardCall> = standing
        .iter()
        .filter_map(|call| Some((call.task_id.as_deref()?, *call)))
        .collect();
    let waits: Vec<&T> = shown
        .iter()
        .copied()
        .filter(|task| {
            let card = task.card();
            card.phase == TaskPhase::Waiting
                || (card.phase == TaskPhase::Stopped && held.contains_key(card.task_id.as_str()))
        })
        .collect();
    let asked = |task: &BoardTask| {
        task.issues
            .as_ref()
            .is_some_and(|issues| issues.drafts + issues.changes > 0)
    };
    let holds = |task: &&T| held.contains_key(task.card().task_id.as_str());
    let folded: HashSet<&str> = waits
        .iter()
        .map(|task| task.card().task_id.as_str())
        .collect();
    WaitingOn {
        waiting: waits
            .iter()
            .filter_map(|task| {
                let call = held.get(task.card().task_id.as_str())?;
                Some(((*task).clone(), (*call).clone()))
            })
            .collect(),
        issues: waits
            .iter()
            .filter(|task| !holds(task) && asked(task.card()))
            .map(|task| (*task).clone())
            .collect(),
        calls: standing
            .iter()
            .filter(|call| {
                call.task_id
                    .as_deref()
                    .is_none_or(|task_id| !folded.contains(task_id))
            })
            .map(|call| (*call).clone())
            .collect(),
        stopped: shown
            .iter()
            .filter(|task| task.card().phase == TaskPhase::Stopped && !holds(task))
            .map(|task| (*task).clone())
            .collect(),
        ready: shown
            .iter()
            .filter(|task| {
                let card = task.card();
                card.phase == TaskPhase::Ready
                    && !queued_to_merge(card)
                    && !merging.contains(&card.task_id)
            })
            .map(|task| (*task).clone())
            .collect(),
        abandoned: shown
            .iter()
            .filter(|task| blocker_abandoned(task.card()))
            .map(|task| (*task).clone())
            .collect(),
        unread: waits
            .iter()
            .filter(|task| !holds(task) && !asked(task.card()))
            .map(|task| (*task).clone())
            .collect(),
    }
}

impl Placed for &BoardTask {
    fn card(&self) -> &BoardTask {
        self
    }
}

impl Placed for Arc<BoardTask> {
    fn card(&self) -> &BoardTask {
        self
    }

    fn shared(&self) -> Arc<BoardTask> {
        self.clone()
    }
}
