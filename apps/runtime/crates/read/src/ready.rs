//! Which word a ready task is in (`readyKindOf`, packages/contracts/src/attention/waiting.ts), as its card, its header and a
//! notification all say it: what the person is asked, never a state alone.

use althar_wire::generated::{AfterMergeReviewState, HomeTask, TaskKind};
use serde_json::Value;

use crate::merge_needs::{Blocker, Change, blockers, is_open};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReadyKind {
    /// What a review after a merge found: how many.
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

impl ReadyKind {
    /// As the wire names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Found(_) => "found",
            Self::Drafted => "drafted",
            Self::Blocked => "blocked",
            Self::NotShipped => "notShipped",
            Self::Finished => "finished",
            Self::Replied => "replied",
            Self::MergeConflict => "mergeConflict",
            Self::NothingBuilt => "nothingBuilt",
            Self::Unshipped => "unshipped",
            Self::Ready => "ready",
            Self::ReadyOnPush => "readyOnPush",
            Self::ToPush => "toPush",
            Self::ChecksStuck => "checksStuck",
        }
    }
}

/// A review whose review was posted, written to again, that its lead answered drafting nothing to post: finished (ADR-051).
fn is_answered(task: &HomeTask) -> bool {
    let reviewing = task.reviewing.as_ref();
    reviewing.is_some_and(|review| review.posted.is_some() && review.waiting == Some(false))
}

/// Whether its Ship or Merge waits for its lead's last work on its worker to come back.
fn waits_to_come_back(task: &HomeTask) -> bool {
    task.not_in_workspace.is_some()
        && task.kind != TaskKind::Review
        && (task.kind != TaskKind::Plain || task.held.is_some())
}

/// The word of a ready task.
pub fn ready_kind_of(task: &HomeTask) -> ReadyKind {
    if let Some(review) = &task.after_merge
        && review.state == AfterMergeReviewState::Found
    {
        return ReadyKind::Found(review.findings.into());
    }
    if task.kind == TaskKind::Review && !is_answered(task) {
        return ReadyKind::Drafted;
    }
    // Its lead's last work still on its worker: nothing of it ships or merges until it comes back.
    if waits_to_come_back(task) {
        return ReadyKind::Blocked;
    }
    if task.held.is_some() {
        return ReadyKind::NotShipped;
    }
    if matches!(task.kind, TaskKind::Plain | TaskKind::Review) {
        return ReadyKind::Finished;
    }
    let change = task.change.as_ref();
    let change = change.and_then(|change| serde_json::to_value(change).ok());
    let latest: Option<Change> = match change {
        Some(Value::Object(change)) => Some(change),
        _ => None,
    };
    let open = latest.as_ref().filter(|change| is_open(change));
    let unshipped = task.unshipped.is_some();
    let replied = task.replied.is_some();
    if replied && open.is_none() && !unshipped {
        return ReadyKind::Replied;
    }
    let in_its_way = open.map(blockers).unwrap_or_default();
    let is_in_it = |blocker| in_its_way.contains(&blocker);
    // Its lead's answer, unread, beside an open pull request whose checks only run: reading it is what is asked, not the checks.
    let goes = |blocker: &Blocker| matches!(blocker, Blocker::Running | Blocker::Going);
    let quiet = is_in_it(Blocker::Running) && in_its_way.iter().all(goes);
    let conflict = task.handed_back.is_some() || task.conflict_unsent.is_some();
    if replied && quiet && !conflict {
        return ReadyKind::Replied;
    }
    if conflict {
        return ReadyKind::MergeConflict;
    }
    if task.nothing_built == Some(true) {
        return ReadyKind::NothingBuilt;
    }
    if open.is_none() {
        return if unshipped {
            ReadyKind::Unshipped
        } else {
            ReadyKind::Ready
        };
    }
    let commits =
        is_in_it(Blocker::Unpushed) || is_in_it(Blocker::Going) || is_in_it(Blocker::Shipping);
    // Any commits beside a conflict are taken to be what clears it, so pushing them does.
    let resolves = is_in_it(Blocker::Conflict) && commits;
    let blocks = |blocker: &Blocker| match blocker {
        Blocker::Conflict => !resolves,
        Blocker::Parted | Blocker::Failed | Blocker::Cancelled => true,
        Blocker::Unpushed | Blocker::Going | Blocker::Shipping | Blocker::Running => false,
    };
    if in_its_way.iter().any(blocks) {
        return ReadyKind::Blocked;
    }
    if resolves {
        return ReadyKind::ReadyOnPush;
    }
    // Its checks still run: commits the person pushes come first, as pushing runs them again; else Althar gave up waiting on
    // them, the person's to look at.
    if is_in_it(Blocker::Running) {
        return if in_its_way.first() == Some(&Blocker::Unpushed) {
            ReadyKind::ToPush
        } else {
            ReadyKind::ChecksStuck
        };
    }
    ReadyKind::Ready
}
