//! Where a ready change's open pull request stands (`shared/tasks/standing.ts`, and the contract's
//! `attention/standing.ts` it re-exports), in the window's words: the board's card says it as one line with the one
//! next thing at its end; the workspace's line, as its brief with that thing as its button. Both say it in the same
//! words, and both do the person's own (push, merge) right there; the lead's (resolve, fix) the card leaves to its task.
//!
//! What stands between a ready change's open pull request and merging it, read from the change as Althar last saw it,
//! most pressing first: commits not on it yet (pushing them runs the checks again, so they go first), a conflict with
//! the branch it merges into, checks that failed, checks still running, and checks that were cancelled. A draft isn't
//! in the way: merging marks it ready first. Then the one next thing to do.

use althar_contract::{
    ChangeSummary, ChangeSummaryState, ChecksSummary, ChecksSummaryListItemState,
    ChecksSummaryOutcome, MergeNeedKind, MergeNeedState, Product,
};
use althar_words::words;

pub use super::waiting::{
    ReadyKind, ReadyTask, Reviewing, found_words, is_answered, is_undrafted, is_unshipped,
    kind_words, ready_kind_of, ready_kind_word, ready_text, ready_word_of, waits_to_come_back,
};

/// A thing in the way.
#[derive(Clone, Debug, PartialEq)]
pub enum Blocker {
    /// The branch here and the pull request have parted, so a plain push would be refused.
    Parted,
    /// `held`: why they didn't go up on their own, where the project's rules push them so.
    Unpushed {
        commits: f64,
        held: Option<String>,
    },
    /// Going up on their own as the lead's turn ends: not the person's to push, but not on it to accept yet either.
    Going {
        commits: f64,
    },
    /// Waiting on a branch held for Ship: Ship sends them up, after its review, and no push does.
    Shipping {
        commits: f64,
    },
    Conflict {
        target: Option<String>,
    },
    Failed {
        failing: Vec<String>,
        failed: f64,
    },
    Running {
        passed: f64,
        total: f64,
    },
    Cancelled {
        cancelled: Vec<String>,
    },
}

/// The one next thing, where there is one the person can do from where they are.
#[derive(Clone, Debug, PartialEq)]
pub enum NextThing {
    Merge,
    Push {
        commits: f64,
    },
    /// What waits on its branch for Ship goes up, its review first where its plan has one.
    Ship {
        commits: f64,
    },
    Resolve,
    Fix {
        failing: Vec<String>,
    },
    /// What a review after a merge found goes to the lead, its fix shipping after the merged pull request.
    FixAfterMerge {
        words: String,
    },
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ChangeStanding {
    /// Most pressing first.
    pub blockers: Vec<Blocker>,
    pub next: Option<NextThing>,
    /// Checks that failed or were cancelled but that its host doesn't require: nothing in the way, said at most as a
    /// quiet note. Empty where there are none, or the host doesn't say which it requires.
    pub optional: Vec<String>,
}

/// The checks its host requires, by name, where it says; none where it doesn't, and every check counts.
pub fn required_checks_of(change: &ChangeSummary) -> Option<&[String]> {
    change
        .needs
        .as_ref()?
        .iter()
        .find(|one| one.kind == MergeNeedKind::Checks)?
        .required
        .as_deref()
}

/// Whether the commits here wait on a branch held for Ship.
pub fn for_ship(change: &ChangeSummary) -> bool {
    change.pushing.as_ref().and_then(|pushing| pushing.ship) == Some(true)
}

/// Whether the commits here are the person's to push: always, unless the project's rules push them on their own and
/// nothing held them, or they wait for Ship, which alone sends them up.
pub fn person_pushes(change: &ChangeSummary) -> bool {
    !for_ship(change)
        && change
            .pushing
            .as_ref()
            .is_none_or(|pushing| pushing.held.is_some())
}

/// Whether the commits here go up on their own as the lead's turn ends: not the person's, and on their way.
pub fn going_up(change: &ChangeSummary) -> bool {
    change
        .pushing
        .as_ref()
        .is_some_and(|pushing| pushing.held.is_none())
        && !for_ship(change)
}

/// A head's checks without the skipped ones: they never ran, so they are neither passed nor missing from the total.
pub fn ran_checks(checks: &ChecksSummary) -> (f64, f64) {
    let skipped = checks
        .list
        .iter()
        .filter(|check| check.state == ChecksSummaryListItemState::Skipped)
        .count();
    (checks.passed.get(), checks.total.get() - skipped as f64)
}

/// A head's checks that failed or were cancelled, those its host requires apart from the others.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckFailures {
    pub failing: Vec<String>,
    pub failed: f64,
    pub cancelled: Vec<String>,
    /// Failed or cancelled, but not required: nothing in the way.
    pub optional: Vec<String>,
    /// Required checks the head has no run of yet.
    pub missing: Vec<String>,
    /// The head's outcome as far as the checks that count go.
    pub outcome: ChecksSummaryOutcome,
}

pub fn check_failures_of(change: &ChangeSummary) -> CheckFailures {
    check_failures_in(change.checks.as_ref(), required_checks_of(change))
}

/// A head's checks that failed or were cancelled, by the checks its host requires (`required`, none where it doesn't say,
/// and every check counts), and its outcome as far as those go.
pub fn check_failures_in(
    checks: Option<&ChecksSummary>,
    required: Option<&[String]>,
) -> CheckFailures {
    let Some(checks) = checks else {
        return CheckFailures {
            failing: Vec::new(),
            failed: 0.0,
            cancelled: Vec::new(),
            optional: Vec::new(),
            missing: Vec::new(),
            outcome: ChecksSummaryOutcome::None,
        };
    };
    let counts = |name: &String| required.is_none_or(|named| named.contains(name));
    let failing: Vec<String> = checks
        .failing
        .iter()
        .filter(|n| counts(n))
        .cloned()
        .collect();
    let cancelled_all: Vec<String> = checks
        .list
        .iter()
        .filter(|check| check.state == ChecksSummaryListItemState::Cancelled)
        .map(|check| check.name.clone())
        .collect();
    let failed = if required.is_none() {
        checks.failed.get()
    } else {
        failing.len() as f64
    };
    let cancelled: Vec<String> = cancelled_all
        .iter()
        .filter(|n| counts(n))
        .cloned()
        .collect();
    let missing: Vec<String> = required
        .map(|named| {
            named
                .iter()
                .filter(|name| !checks.list.iter().any(|check| &check.name == *name))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let mut optional: Vec<String> = Vec::new();
    for name in checks.failing.iter().chain(cancelled_all.iter()) {
        if !counts(name) && !optional.contains(name) {
            optional.push(name.clone());
        }
    }
    // Failed only on others: passed, or, while a required one hasn't reported yet, still to come.
    let outcome = if checks.outcome == ChecksSummaryOutcome::Failed
        && failed == 0.0
        && cancelled.is_empty()
    {
        if missing.is_empty() {
            ChecksSummaryOutcome::Passed
        } else {
            ChecksSummaryOutcome::Running
        }
    } else {
        checks.outcome
    };
    CheckFailures {
        failing,
        failed,
        cancelled,
        optional,
        missing,
        outcome,
    }
}

pub fn standing_of(change: &ChangeSummary) -> ChangeStanding {
    let checks = change.checks.as_ref();
    let mut blockers = Vec::new();
    // Commits here count only once the branch's head here is known, as the task's own Push does.
    if change.diverged.is_some() {
        blockers.push(Blocker::Parted);
    } else if change.local_head.is_some() && change.unpushed.get() > 0.0 {
        let commits = change.unpushed.get();
        blockers.push(if for_ship(change) {
            Blocker::Shipping { commits }
        } else if person_pushes(change) {
            Blocker::Unpushed {
                commits,
                held: change
                    .pushing
                    .as_ref()
                    .and_then(|pushing| pushing.held.clone()),
            }
        } else {
            Blocker::Going { commits }
        });
    }
    if change.conflicts == Some(true) {
        blockers.push(Blocker::Conflict {
            target: change.target.clone(),
        });
    }
    let CheckFailures {
        failing,
        failed,
        cancelled,
        optional,
        outcome,
        ..
    } = check_failures_of(change);
    // The checks say one thing: one failed, or they're still running, or, once done, one was cancelled.
    if checks.is_some() && failed > 0.0 {
        blockers.push(Blocker::Failed { failing, failed });
    } else if let Some(checks) = checks
        && (checks.running.get() > 0.0
            || checks.outcome == ChecksSummaryOutcome::Running
            || outcome == ChecksSummaryOutcome::Running)
    {
        let (passed, total) = ran_checks(checks);
        blockers.push(Blocker::Running { passed, total });
    } else if !cancelled.is_empty() {
        blockers.push(Blocker::Cancelled { cancelled });
    }
    ChangeStanding {
        next: next_of(blockers.first()),
        blockers,
        optional,
    }
}

fn next_of(first: Option<&Blocker>) -> Option<NextThing> {
    match first {
        None => Some(NextThing::Merge),
        Some(Blocker::Unpushed { commits, .. }) => Some(NextThing::Push { commits: *commits }),
        Some(Blocker::Conflict { .. }) => Some(NextThing::Resolve),
        Some(Blocker::Failed { failing, .. }) => Some(NextThing::Fix {
            failing: failing.clone(),
        }),
        // Parted, it is sorted out in the task; going up or running, there's nothing to do but wait; cancelled, they're
        // run again on the host. Held for Ship, Ship is offered where the task's hold is.
        Some(
            Blocker::Parted
            | Blocker::Going { .. }
            | Blocker::Shipping { .. }
            | Blocker::Running { .. }
            | Blocker::Cancelled { .. },
        ) => None,
    }
}

/// Whether pushing the commits here is what clears the conflict: the lead brings the branch it conflicts with into its
/// own, and that merge is among the commits not on the pull request yet.
pub fn push_resolves(standing: &ChangeStanding) -> bool {
    standing
        .blockers
        .iter()
        .any(|one| matches!(one, Blocker::Conflict { .. }))
        && standing.blockers.iter().any(|one| {
            matches!(
                one,
                Blocker::Unpushed { .. } | Blocker::Going { .. } | Blocker::Shipping { .. }
            )
        })
}

/// Whether the change is not ready to accept as it stands, and pushing won't make it so.
pub fn is_blocked(standing: &ChangeStanding) -> bool {
    standing.blockers.iter().any(|one| match one {
        Blocker::Conflict { .. } => !push_resolves(standing),
        Blocker::Unpushed { .. }
        | Blocker::Going { .. }
        | Blocker::Shipping { .. }
        | Blocker::Running { .. } => false,
        _ => true,
    })
}

/// Whether only its checks, still running, stand between an open pull request and merging.
pub fn merges_when_green(change: &ChangeSummary, standing: &ChangeStanding) -> bool {
    change.state == ChangeSummaryState::Open
        // Bitbucket Cloud's merge can't be held to a head.
        && change.product != Product::BitbucketCloud
        // Stacked on another open pull request: Merge merges that one first and retargets this.
        && change.change.as_ref().is_none_or(|stacked| stacked.below.is_none())
        && !change.draft
        && change.queued != Some(true)
        && standing.blockers.len() == 1
        && matches!(standing.blockers[0], Blocker::Running { .. })
}

/// Whether a change's card and its row in the parts menu offer Merge when checks pass: the one rule both go by.
#[derive(Clone, Copy, Debug)]
pub struct MergeNow<'a> {
    pub merging: Option<&'a str>,
    pub awaits: bool,
    pub held: bool,
    pub waits_on_ship: bool,
}

pub fn offers_merge_when_green(change: &ChangeSummary, now: MergeNow<'_>) -> bool {
    now.merging.is_none()
        && !now.awaits
        && !now.held
        && !now.waits_on_ship
        && change.unpushed.get() == 0.0
        && merges_when_green(change, &standing_of(change))
}

/// A thing in the way, as a fact says it: its glyph and its tone.
// kit: foundations/IconName once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Branch,
    Up,
    Close,
    Stop,
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Ok,
    Warm,
    Danger,
    Live,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub words: String,
    pub icon: Option<Icon>,
    pub tone: Tone,
}

fn said(words: String, icon: Option<Icon>, tone: Tone) -> Said {
    Said { words, icon, tone }
}

fn strs(names: &[String]) -> Vec<&str> {
    names.iter().map(String::as_str).collect()
}

pub fn said_of(blocker: &Blocker, change: &ChangeSummary) -> Said {
    let text = words().app.shared.standing;
    match blocker {
        Blocker::Parted => said(text.parted(&change.short), Some(Icon::Branch), Tone::Warm),
        Blocker::Unpushed { commits, held } => said(
            held.clone()
                .unwrap_or_else(|| text.unpushed(*commits, &change.short)),
            Some(Icon::Up),
            Tone::Warm,
        ),
        Blocker::Going { commits } => said(
            text.going(*commits, &change.short),
            Some(Icon::Up),
            Tone::Live,
        ),
        Blocker::Shipping { commits } => said(
            words().app.shared.ship.commits(*commits),
            Some(Icon::Up),
            Tone::Warm,
        ),
        Blocker::Conflict { target } => said(
            text.conflict(target.as_deref()),
            Some(Icon::Branch),
            Tone::Warm,
        ),
        Blocker::Failed { failing, failed } => said(
            text.failed(&strs(failing), *failed),
            Some(Icon::Close),
            Tone::Danger,
        ),
        Blocker::Running { passed, total } => said(text.running(*passed, *total), None, Tone::Live),
        Blocker::Cancelled { cancelled } => said(
            text.cancelled(&strs(cancelled)),
            Some(Icon::Stop),
            Tone::Warm,
        ),
    }
}

/// Nothing in the way: how its checks went, green only where every one passed, or that none ran.
pub fn clear_of(change: &ChangeSummary) -> Said {
    let text = words().app.shared.standing;
    let ran = change.checks.as_ref().map(ran_checks);
    match ran {
        Some((passed, total)) if total != 0.0 => {
            if passed == total {
                said(text.passed(total), Some(Icon::Check), Tone::Ok)
            } else {
                said(text.so_far(passed, total), None, Tone::Quiet)
            }
        }
        _ => said(text.none.to_string(), None, Tone::Quiet),
    }
}

fn read_order(blocker: &Blocker) -> u8 {
    match blocker {
        Blocker::Parted
        | Blocker::Conflict { .. }
        | Blocker::Failed { .. }
        | Blocker::Cancelled { .. } => 0,
        Blocker::Unpushed { .. } | Blocker::Shipping { .. } => 1,
        Blocker::Going { .. } | Blocker::Running { .. } => 2,
    }
}

/// What stands, as facts: what blocks first (a conflict, failed checks), then checks running, or, where nothing is in
/// the way, how its checks went. Commits to push aren't a fact of their own, as the button that pushes them says their
/// count, unless Althar held them where it pushes a lead's commits on its own: then why. Only that pushing clears a
/// conflict is said, in place of it.
pub fn facts_of(change: &ChangeSummary, standing: &ChangeStanding) -> Vec<Said> {
    let text = words().app.shared.standing;
    let together = push_resolves(standing);
    let mut shown: Vec<&Blocker> = standing
        .blockers
        .iter()
        .filter(|one| !matches!(one, Blocker::Unpushed { held: None, .. }))
        .collect();
    shown.sort_by_key(|one| read_order(one));
    let facts: Vec<Said> = shown
        .into_iter()
        .map(|one| match one {
            Blocker::Conflict { target } if together => said(
                text.push_resolves(target.as_deref()),
                Some(Icon::Up),
                Tone::Warm,
            ),
            _ => said_of(one, change),
        })
        .collect();
    // Optional checks that failed hold nothing back: a quiet note after the rest, never red.
    let optional: Vec<Said> = if standing.optional.is_empty() {
        Vec::new()
    } else {
        vec![said(
            text.optional(&strs(&standing.optional)),
            None,
            Tone::Quiet,
        )]
    };
    if facts.is_empty() {
        let mut all = vec![required_clear_of(change, standing)];
        all.extend(optional);
        all
    } else {
        let mut all = facts;
        all.extend(optional);
        all
    }
}

/// Nothing in the way where only optional checks failed: the required ones met, as its host's checks need says, green
/// only where it says so. "Passed" only where each required one has a passing run; one skipped or neutral is met, not
/// passed. Else how many ran passed, quietly.
fn required_clear_of(change: &ChangeSummary, standing: &ChangeStanding) -> Said {
    if standing.optional.is_empty() {
        return clear_of(change);
    }
    let text = words().app.shared.standing;
    let need = change
        .needs
        .as_ref()
        .and_then(|needs| needs.iter().find(|one| one.kind == MergeNeedKind::Checks));
    let Some(need) = need else {
        return clear_of(change);
    };
    let Some(count) = need
        .need
        .map(|n| n.get())
        .filter(|n| need.state == MergeNeedState::Met && *n > 0.0)
    else {
        return clear_of(change);
    };
    let runs = change
        .checks
        .as_ref()
        .map(|c| c.list.as_slice())
        .unwrap_or(&[]);
    let passed = need.required.as_ref().is_some_and(|required| {
        !required.is_empty()
            && required.iter().all(|name| {
                runs.iter()
                    .any(|run| &run.name == name && run.state == ChecksSummaryListItemState::Passed)
            })
    });
    said(
        if passed {
            text.passed_required(count)
        } else {
            text.met_required(count)
        },
        Some(Icon::Check),
        Tone::Ok,
    )
}

/// Whether the next thing is the person's own, done from where it is shown: pushing, merging and shipping. The others are
/// the lead's, and open the task.
pub fn done_here(next: &NextThing) -> bool {
    matches!(
        next,
        NextThing::Merge
            | NextThing::Push { .. }
            | NextThing::Ship { .. }
            | NextThing::FixAfterMerge { .. }
    )
}

/// The next thing while it is under way. Only for one `done_here` says is the person's.
pub fn doing_words(next: &NextThing) -> String {
    let text = words().app.shared;
    match next {
        NextThing::Merge => text.standing.doing.merge.to_string(),
        NextThing::Ship { .. } => text.ship.shipping.to_string(),
        NextThing::FixAfterMerge { .. } => text.after_merge.fixing.to_string(),
        NextThing::Push { commits } => text.standing.doing.push(*commits),
        NextThing::Resolve | NextThing::Fix { .. } => String::new(),
    }
}

/// The next thing's button, for a screen reader: what it does and to which pull request; or, after it failed, that it
/// tries again.
pub fn label_words(next: &NextThing, place: &str, failed: bool) -> String {
    let text = words().app.shared;
    let label = text.standing.label;
    match next {
        NextThing::Ship { commits } => {
            if failed {
                text.ship.again(*commits)
            } else {
                text.ship.label(*commits)
            }
        }
        NextThing::FixAfterMerge { words } => text.after_merge.fix_hint(words),
        NextThing::Merge => {
            if failed {
                label.merge_again(place)
            } else {
                label.merge(place)
            }
        }
        NextThing::Push { commits } => {
            if failed {
                label.push_again(*commits, place)
            } else {
                label.push(*commits, place)
            }
        }
        NextThing::Resolve | NextThing::Fix { .. } => String::new(),
    }
}

/// The next thing, in its words.
pub fn next_words(next: &NextThing) -> String {
    let text = words().app.shared;
    match next {
        NextThing::Merge => text.standing.next.merge.to_string(),
        NextThing::Push { commits } => text.standing.next.push(*commits),
        NextThing::Ship { .. } => text.ship.ship.to_string(),
        NextThing::Resolve => text.standing.next.resolve.to_string(),
        NextThing::Fix { .. } => text.standing.next.fix.to_string(),
        NextThing::FixAfterMerge { .. } => text.after_merge.fix.to_string(),
    }
}
