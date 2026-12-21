//! What waits on the person, the one rule every place says it by (the contract's `attention/waiting.ts`, which the
//! renderer's `shared/tasks/standing.ts` and `shared/calls/calls.ts` re-export): one word a kind (`kind_words`), and a
//! ready task's word (`ready_word_of`).

use althar_contract::ChangeSummary;
use althar_contract::ChangeSummaryState;
use althar_words::words;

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
