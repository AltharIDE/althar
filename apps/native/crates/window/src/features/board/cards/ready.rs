//! The card of work ready for the person (`readyCardOf`): a change to accept, with its pull request and checks; a review
//! drafted; a task that finished, with what it handed back, or else its branch; commits held for Ship; what a review after
//! a merge found. What it offers to do without opening its task is what `Acting` allows.

use althar_contract::{
    AfterMergeReviewState, BoardTask, ChangeSummary, ChangeSummaryState, HeldForShip, ReviewBrief,
    TaskKind, TaskPhase,
};
use althar_words::words;

use super::{
    Acting, Card, Corner, Fact, FactIcon, Foot, Next, Object, Press, Size, base_of, branch_chip,
    changed_of, is_empty, pull_chip, several_said, text, theirs, whole, with_handed,
};
use crate::features::board::work_actions::Action;
use crate::shared::calls::{ask_of, is_settleable, takes_done, takes_keep};
use crate::shared::tasks::TaskStatus;
use crate::shared::tasks::standing::{
    NextThing, ReadyTask, Tone, doing_words, done_here, facts_of, found_words, is_answered,
    is_undrafted, kind_words, label_words, next_words, ready_word_of, standing_of,
    waits_to_come_back,
};

/// A ready task's card: a change to accept, with its pull request and checks; a review drafted; or a plain task that
/// finished, with what it handed back, or else its branch, where its lead wrote in the repository: on this Mac, as no
/// pull request is coming.
pub fn ready_card_of(work: &BoardTask, actions: Option<&Acting<'_>>) -> Card {
    with_handed(work, not_in_workspace_of(work, ready_card(work, actions)))
}

/// A change, or commits held for Ship, whose lead's last work is still on its worker: not ready to accept, as its word
/// says, and no Ship or Merge to press until it comes home. Why is the task's to say, once: the card carries no line of
/// it. Done and Keep for later stay in its corner.
fn not_in_workspace_of(work: &BoardTask, mut card: Card) -> Card {
    let found = work
        .after_merge
        .as_ref()
        .is_some_and(|after| after.state == AfterMergeReviewState::Found);
    if found || !waits_to_come_back(&ReadyTask::of(work)) {
        return card;
    }
    card.next.clear();
    card.why = None;
    card.word = ready_word_of(&ReadyTask::of(work));
    card
}

/// What a review found, as its foot says it: how many, in ink, then how many block it and its verdict, quieter.
fn findings_of(reviewing: &ReviewBrief) -> Foot {
    let t = text();
    let mut detail = Vec::new();
    if reviewing.blocking > 0 {
        detail.push(t.blocking(reviewing.blocking as f64));
    }
    if let Some(verdict) = reviewing.verdict {
        detail.push(
            match verdict {
                althar_contract::ReviewVerdict::Approve => t.verdict.approve,
                althar_contract::ReviewVerdict::Changes => t.verdict.changes,
                althar_contract::ReviewVerdict::Comment => t.verdict.comment,
            }
            .to_owned(),
        );
    }
    Foot::Findings {
        count: reviewing.findings,
        detail: (!detail.is_empty()).then(|| detail.join(" · ")),
    }
}

fn ready_card(work: &BoardTask, actions: Option<&Acting<'_>>) -> Card {
    let t = text();
    let mut card = base_of(work, Some(TaskStatus::Yours));
    // What its review after a merge found comes first: the person's Fix it or Leave it, for the change that merged.
    if let Some(after) = work
        .after_merge
        .as_ref()
        .filter(|after| after.state == AfterMergeReviewState::Found)
    {
        card.word = found_words(after.findings.get());
        let (foot, next) = after_merge_of(work, actions);
        card.foot = foot;
        card.next = next;
        return card;
    }
    // Held for Ship, whatever kind it is: what waits, and Ship, which is all the person has to do for it; and Keep for
    // later in its corner where no pull request of it is open, its commits staying held.
    if let Some(held) = &work.held
        && work.kind != TaskKind::Review
    {
        let change = work
            .change
            .as_ref()
            .filter(|change| change.state == ChangeSummaryState::Open);
        card.word = kind_words::not_shipped().to_owned();
        card.object = match (change, &work.branch) {
            (Some(change), _) => Some(pull_chip(change)),
            (None, Some(branch)) => Some(branch_chip(branch, None)),
            (None, None) => None,
        };
        let (foot, next) = ship_of(work, held, change, actions);
        card.foot = Some(foot);
        card.next = next;
        card.corner = settle_ways_of(work, actions);
        return card;
    }
    match work.kind {
        TaskKind::Plain => {
            card.word = t.finished.to_owned();
            card.corner = settle_ways_of(work, actions);
            if let Some(branch) = &work.branch
                && !is_empty(changed_of(work))
            {
                card.object = Some(branch_chip(branch, changed_of(work)));
            }
        }
        TaskKind::Review => {
            // Its draft is posted or discarded in its task; here it is only kept for later. Posted and answered since,
            // it is finished.
            let reviewing = ReadyTask::of(work).reviewing;
            card.word = if is_answered(reviewing) {
                t.finished
            } else if is_undrafted(reviewing) && work.phase == TaskPhase::Ready {
                t.no_draft
            } else {
                t.review_drafted
            }
            .to_owned();
            if let Some(reviewing) = &work.reviewing {
                card.object = Some(theirs(reviewing));
                card.foot = Some(findings_of(reviewing));
            }
            card.corner = settle_ways_of(work, actions);
        }
        TaskKind::Change => ready_change(work, actions, &mut card),
    }
    card
}

/// A change's ready card: its pull request and what is in none, its word, and what stands between it and merging.
fn ready_change(work: &BoardTask, actions: Option<&Acting<'_>>, card: &mut Card) {
    // Commits after its last pull request merged or closed: its branch, as for work with none, until a new one opens;
    // with another of its repositories' pull requests open, that one, to accept, and the branch under it with what is
    // in none.
    let change = work
        .change
        .as_ref()
        .filter(|change| work.unshipped.is_none() || change.state == ChangeSummaryState::Open);
    let after = match (&work.unshipped, &work.branch) {
        (Some(unshipped), Some(name)) => Some((
            name,
            Size {
                add: unshipped.add as f64,
                del: unshipped.del as f64,
            },
        )),
        _ => None,
    };
    let size = Size {
        add: work
            .unshipped
            .as_ref()
            .map(|one| one.add as f64)
            .or_else(|| work.changed.as_ref().map(|one| one.add.get()))
            .unwrap_or(0.0),
        del: work
            .unshipped
            .as_ref()
            .map(|one| one.del as f64)
            .or_else(|| work.changed.as_ref().map(|one| one.del.get()))
            .unwrap_or(0.0),
    };
    let branch = work
        .branch
        .as_ref()
        .filter(|_| !is_empty(Some(size)))
        .map(|name| branch_chip(name, Some(size)));
    // Handed back (a conflict its lead couldn't resolve) says so first; else commits in no pull request yet; as its
    // header says.
    card.word = ready_word_of(&ReadyTask::of(work));
    card.object = match (change, after) {
        (None, _) => branch,
        (Some(change), None) => Some(pull_chip(change)),
        (Some(change), Some((name, size))) => {
            let mut chips = vec![pull_chip(change)];
            if !is_empty(Some(size)) {
                chips.push(branch_chip(name, Some(size)));
            }
            Some(Object::Chips(chips))
        }
    };
    // Nothing built: no accept to press; what its lead leaves to the person, and Done, which settles it where it is, in
    // its corner. Any other with no pull request open, as a prototype ending on its branch: Keep for later there.
    if work.nothing_built == Some(true) {
        card.why = ask_of(work.summary.as_deref());
    }
    card.corner = settle_ways_of(work, actions);
    // Its conflict the person's: not asked of its lead, why, and Resolve now, which asks it anyway; handed back by its
    // lead, why alone, as asking it again asks what it couldn't do, and the task, which the card opens, is where it is
    // settled (DEV-173).
    if let Some(why) = &work.handed_back {
        let (foot, next) = unsent_of(work, why, None);
        card.foot = Some(foot);
        card.next = next;
    } else if let Some(why) = &work.conflict_unsent {
        let (foot, next) = unsent_of(work, why, actions);
        card.foot = Some(foot);
        card.next = next;
    } else {
        match change.filter(|change| change.state == ChangeSummaryState::Open) {
            // One merged or closed has nothing in its way, and nothing to do to it.
            None => {
                if let Some(unchecked) = &work.conflict_unchecked {
                    card.foot = Some(Foot::Fact(Fact::new(Tone::Warm, unchecked.clone())));
                }
            }
            Some(change) => {
                let (foot, next) = ready_of(work, change, actions);
                card.foot = Some(foot);
                card.next = next;
            }
        }
    }
}

/// A ready card of a task holding commits for Ship (a task is a conversation plus parts, "A tweak waits for Ship"): how
/// many wait, what else stands on its open pull request that Ship's push answers (a failed check, a conflict), and Ship,
/// done right there, as Push is. One that failed says why, and offers it again.
fn ship_of(
    work: &BoardTask,
    held: &HeldForShip,
    change: Option<&ChangeSummary>,
    actions: Option<&Acting<'_>>,
) -> (Foot, Vec<Next>) {
    let ship = words().app.shared.ship;
    let failed = actions.and_then(|actions| actions.failure_of(&work.task_id, Action::Ship));
    let commits = held.commits.get();
    let step = match actions.filter(|actions| actions.can_ship) {
        None => Next::open(ship.ship),
        Some(actions) => Next::Step {
            words: if failed.is_none() {
                ship.ship
            } else {
                words().app.shared.standing.next_failed.again
            }
            .to_owned(),
            signal: true,
            busy: actions.shipping.contains(&work.task_id),
            doing: Some(ship.shipping.to_owned()),
            label: Some(if failed.is_none() {
                ship.label(commits)
            } else {
                ship.again(commits)
            }),
            press: Some(Press::Ship {
                task_id: work.task_id.clone(),
            }),
        },
    };
    let mut facts = Vec::new();
    if let Some(failed) = failed {
        facts.push(Fact {
            alert: true,
            ..Fact::with(FactIcon::Close, Tone::Danger, ship.failed(failed))
        });
    }
    facts.push(Fact::with(FactIcon::Up, Tone::Warm, ship.commits(commits)));
    if let Some(change) = change {
        facts.extend(
            facts_of(change, &standing_of(change))
                .into_iter()
                .filter(|one| {
                    one.tone == Tone::Danger
                        || one.icon == Some(crate::shared::tasks::standing::Icon::Branch)
                })
                .map(|one| Fact::new(one.tone, one.words)),
        );
    }
    (Foot::FactLine(facts), vec![step])
}

/// What a task's review after a merge found (a task is a conversation plus parts): which merge, at its foot, and Fix it,
/// which hands the findings to the lead, with Leave it, quiet, before it.
fn after_merge_of(work: &BoardTask, actions: Option<&Acting<'_>>) -> (Option<Foot>, Vec<Next>) {
    let Some(found) = &work.after_merge else {
        return (None, Vec::new());
    };
    let t = words().app.shared.after_merge;
    let answering =
        actions.is_some_and(|actions| actions.answering_after_merge.contains(&work.task_id));
    let foot = Foot::FactLine(vec![Fact::with(
        FactIcon::Pr,
        Tone::Warm,
        t.after(&found.words),
    )]);
    let next = match actions.filter(|actions| actions.can_fix_after_merge) {
        None => vec![Next::open(t.fix)],
        Some(actions) => {
            let mut next = Vec::new();
            if actions.can_leave_after_merge {
                next.push(Next::Step {
                    words: t.leave.to_owned(),
                    signal: false,
                    busy: answering,
                    doing: Some(t.leaving.to_owned()),
                    label: Some(t.leave_hint.to_owned()),
                    press: Some(Press::LeaveAfterMerge {
                        task_id: work.task_id.clone(),
                    }),
                });
            }
            next.push(Next::Step {
                words: t.fix.to_owned(),
                signal: true,
                busy: answering,
                doing: Some(t.fixing.to_owned()),
                label: Some(t.fix_hint(&found.words)),
                press: Some(Press::FixAfterMerge {
                    task_id: work.task_id.clone(),
                }),
            });
            next
        }
    };
    (Some(foot), next)
}

/// A conflict that is the person's, handed back or not asked of its lead: why, in one line, at its foot, and Resolve now,
/// which asks the lead anyway, in its strip.
pub(super) fn unsent_of(
    work: &BoardTask,
    why: &str,
    actions: Option<&Acting<'_>>,
) -> (Foot, Vec<Next>) {
    let t = text();
    let next = match actions.filter(|actions| actions.can_resolve_now) {
        None => Vec::new(),
        Some(actions) => vec![Next::Step {
            words: t.resolve_now.to_owned(),
            signal: true,
            busy: actions.resolving.contains(&work.task_id),
            doing: Some(t.resolving_now.to_owned()),
            label: None,
            press: Some(Press::ResolveNow {
                task_id: work.task_id.clone(),
            }),
        }],
    };
    (
        Foot::FactLine(vec![Fact::with(FactIcon::Branch, Tone::Warm, why)]),
        next,
    )
}

/// A finished task's Done and Keep for later, for its card's corner. Done where it isn't a change, or built nothing: a
/// review with a draft only keeps, as it settles once posted. Keep for later for any kind, a prototype or a chat ending
/// on its branch included, but one whose pull request is open.
fn settle_ways_of(work: &BoardTask, actions: Option<&Acting<'_>>) -> Option<Corner> {
    let actions = actions.filter(|actions| actions.can_mark_done && actions.can_keep)?;
    let t = text();
    let kind = work.kind.as_str();
    let done = is_settleable(kind, work.phase.as_str(), work.nothing_built)
        && takes_done(kind, ReadyTask::of(work).reviewing, work.nothing_built);
    let keeps = takes_keep(
        work.phase.as_str(),
        Some(work.state.as_str()),
        work.change
            .as_ref()
            .is_some_and(|change| change.state == ChangeSummaryState::Open),
    );
    if !done && !keeps {
        return None;
    }
    let task_id = || work.task_id.clone();
    Some(Corner::SettleWays {
        done: done.then(|| {
            (
                Press::MarkDone { task_id: task_id() },
                t.done_hint.to_owned(),
            )
        }),
        keep: keeps.then(|| (Press::Keep { task_id: task_id() }, t.keep_hint.to_owned())),
        busy: actions.settling.contains(&work.task_id),
    })
}

/// What the next thing's failure is called, by which it was.
fn failed_words(next: &NextThing, why: &str) -> String {
    let failed = words().app.shared.standing.next_failed;
    match next {
        NextThing::Merge => failed.merge(why),
        NextThing::Push { .. } => failed.push(why),
        NextThing::Ship { .. } => failed.ship(why),
        NextThing::FixAfterMerge { .. } => failed.fix_after_merge(why),
        NextThing::Resolve | NextThing::Fix { .. } => String::new(),
    }
}

/// Which action a next thing done here is, for the failure that was its.
fn action_of(next: &NextThing) -> Option<Action> {
    match next {
        NextThing::Merge => Some(Action::Merge),
        NextThing::Push { .. } => Some(Action::Push),
        NextThing::Ship { .. } => Some(Action::Ship),
        _ => None,
    }
}

/// A ready pull request's foot: what stands between it and merging, as one line, the most pressing first in its colour
/// (only it with its glyph), or how its checks went where nothing does; and its strip, the one next thing to do. Push and
/// Accept and merge are buttons that do it right there, as the task does, and say so while they run; one that failed says
/// why in the line and offers to try again. Asking the lead to resolve or fix is words, a link: the card opens its task,
/// where it is told.
pub(super) fn ready_of(
    work: &BoardTask,
    change: &ChangeSummary,
    actions: Option<&Acting<'_>>,
) -> (Foot, Vec<Next>) {
    let standing = standing_of(change);
    let next = standing.next.clone();
    let here = next
        .as_ref()
        .filter(|next| actions.is_some() && done_here(next));
    let failed = here
        .and_then(action_of)
        .and_then(|action| actions.and_then(|actions| actions.failure_of(&work.task_id, action)));
    // Not looked at for a conflict here, whatever its host says: why, first, as the host's word may be out of date.
    let unchecked = work.conflict_unchecked.as_deref();
    // Several changes: one sentence for them all, in place of the one pull request's facts.
    let several = work
        .change_marks
        .as_ref()
        .filter(|marks| marks.len() >= 2)
        .and_then(|marks| several_said(marks));
    let mut facts = Vec::new();
    if let (Some(here), Some(failed)) = (here, failed) {
        facts.push(Fact {
            alert: true,
            ..Fact::with(FactIcon::Close, Tone::Danger, failed_words(here, failed))
        });
    }
    if let Some(unchecked) = unchecked {
        facts.push(Fact::with(FactIcon::Branch, Tone::Warm, unchecked));
    }
    match &several {
        None => facts.extend(facts_of(change, &standing).into_iter().enumerate().map(
            |(at, one)| Fact {
                icon: if at == 0 && unchecked.is_some() {
                    None
                } else {
                    one.icon.map(Into::into)
                },
                ..Fact::new(one.tone, one.words)
            },
        )),
        Some(several) => facts.push(Fact::new(super::fact_tone(several.stands), &several.words)),
    }
    // Failing checks its lead brought to the person (ADR-070): not asking it again. Why is in its task, not on the card.
    let place = format!("{}{}", change.prefix, whole(change.number.get()));
    let step = match next.as_ref() {
        None => None,
        Some(NextThing::Fix { .. }) if work.checks_back.is_some() => None,
        Some(next) => Some(match (here, actions) {
            (Some(here), Some(actions)) => step_here(work, change, here, &place, failed, actions),
            _ => Next::open(next_words(next)),
        }),
    };
    (Foot::FactLine(facts), step.into_iter().collect())
}

/// The next thing the person does right there, as its button.
fn step_here(
    work: &BoardTask,
    change: &ChangeSummary,
    here: &NextThing,
    place: &str,
    failed: Option<&str>,
    actions: &Acting<'_>,
) -> Next {
    let again = words().app.shared.standing.next_failed.again;
    let press = |bypass: bool| Press::Merge {
        task_id: work.task_id.clone(),
        head: change.head.clone().unwrap_or_default(),
        url: change.url.clone(),
        bypass,
    };
    let label = label_words(here, place, failed.is_some());
    match here {
        NextThing::Merge => {
            let busy = actions.merging.contains(&work.task_id);
            Next::Merge {
                words: if busy {
                    doing_words(here)
                } else if failed.is_none() {
                    next_words(here)
                } else {
                    again.to_owned()
                },
                label,
                busy,
                press: press(false),
                bypass: (change.can_bypass_queue == Some(true)).then(|| press(true)),
            }
        }
        NextThing::Push { .. } => Next::Step {
            words: if failed.is_none() {
                next_words(here)
            } else {
                again.to_owned()
            },
            signal: true,
            busy: actions.pushing.contains(&work.task_id),
            doing: Some(doing_words(here)),
            label: Some(label),
            press: Some(Press::Push {
                task_id: work.task_id.clone(),
                head: change.local_head.clone().unwrap_or_default(),
                url: change.url.clone(),
            }),
        },
        _ => Next::Step {
            words: if failed.is_none() {
                next_words(here)
            } else {
                again.to_owned()
            },
            signal: true,
            busy: actions.merging.contains(&work.task_id),
            doing: Some(doing_words(here)),
            label: Some(label),
            press: Some(press(false)),
        },
    }
}
