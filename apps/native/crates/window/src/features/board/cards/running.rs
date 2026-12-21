//! The cards of work under way and of work stopped: a running task's step and track, or Working; its branch or pull
//! request; and why it stands still, where it does (`runningCardOf`, `stoppedCardOf`), and Running's order.

use althar_contract::{BoardTask, ChangeSummary, ChangeSummaryState, TaskKind};
use althar_words::words;

use super::ready::{ready_of, unsent_of};
use super::{
    Acting, Card, Fact, FactIcon, Foot, MergeFeel, Next, Press, base_of, branch_chip, changed_of,
    is_empty, pull_chip, stamp, status_word, text, theirs, track_items, track_of, with_handed,
};
use crate::data::merges::{MERGE_QUEUE_STEP, MERGING_STEP};
use crate::features::board::lanes::{RunningOrder, Task};
use crate::shared::models::agents::{
    busy_words, external_wait_words, reconnects_words, waits_words,
};
use crate::shared::tasks::standing::{
    NextThing, Tone, check_failures_of, label_words, next_words, ran_checks,
};
use crate::shared::tasks::{TaskStatus, after_steps, step_now, stopped_words, task_status_of};
use crate::shared::words::{ago, clock, running_calmly};

/// Where a task stands: waiting on the person first; then held for a limit or the connection; then waiting its turn for
/// an agent; then by its phase (`taskStatusOf`, read off its card).
pub(crate) fn status_of(task: &BoardTask) -> TaskStatus {
    task_status_of(&crate::shared::tasks::Standing {
        phase: Some(task.phase),
        queued: task.queued.is_some(),
        waits: task.waits.is_some(),
        reconnects: task.reconnects.is_some(),
        waits_for_checkout: task.waits_for_checkout.is_some(),
        waits_for: task.waits_for.as_deref(),
        ..crate::shared::tasks::Standing::default()
    })
}

/// How a running change's checks stand, in one fact: all passed, some failed, or how many so far. None where it has none
/// to say, nor, while it is `merging`, that they passed: its word says what comes of that, and a wait already over is no
/// news.
fn checks_fact(change: &ChangeSummary, merging: bool) -> Option<Foot> {
    let checks = change.checks.as_ref()?;
    let (passed, total) = ran_checks(checks);
    if total == 0.0 {
        return None;
    }
    let t = text();
    // Only the checks its host requires show red; an optional one's failure holds nothing back (#1117).
    let failures = check_failures_of(change);
    if failures.failed > 0.0 {
        return Some(Foot::Fact(Fact::with(
            FactIcon::Close,
            Tone::Danger,
            t.checks.failed(failures.failed),
        )));
    }
    if !failures.optional.is_empty() {
        let names: Vec<&str> = failures.optional.iter().map(String::as_str).collect();
        return Some(Foot::Fact(Fact::new(
            Tone::Quiet,
            words().app.shared.standing.optional(&names),
        )));
    }
    if passed == total {
        return (!merging).then(|| {
            Foot::Fact(Fact::with(
                FactIcon::Check,
                Tone::Ok,
                t.checks.passed(passed),
            ))
        });
    }
    Some(Foot::Fact(Fact::new(
        Tone::Quiet,
        t.checks.so_far(passed, total),
    )))
}

/// The step a change is on, in its word: its step's name on its track, or what it does once its steps are done.
pub(crate) fn step_word_of(work: &BoardTask) -> String {
    let step = work.step.as_deref();
    if step == Some("publish") || after_steps(step) {
        return step_now(step, work.ship_at.map(|at| at.as_str()))
            .unwrap_or_default()
            .to_owned();
    }
    let track = track_of(work);
    track
        .steps
        .get(track.at)
        .cloned()
        .unwrap_or_else(|| status_word(TaskStatus::Running).to_owned())
}

/// Where a card in Running stands and the word it says: all Status sorts by, so apart from the rest of its card, which
/// is costly to build. Held for a usage limit or the connection, waiting for a free agent, or stopped, it says so
/// rather than that it runs: where it stands is its card's, as its header and the home say it (`taskStatusOf`).
fn running_said(work: &BoardTask) -> (TaskStatus, String) {
    let status = status_of(work);
    if status == TaskStatus::Running && work.external_wait.is_some() {
        return (status, status_word(TaskStatus::Queued).to_owned());
    }
    if (status == TaskStatus::Paused && (work.waits.is_some() || work.reconnects.is_some()))
        || status == TaskStatus::Queued
        || status == TaskStatus::Stopped
    {
        return (status, status_word(status).to_owned());
    }
    let t = text();
    // Its folder set up before its lead starts: what holds it, in place of the step its lead hasn't begun.
    if let Some(setting_up) = work.setting_up {
        let word = match setting_up {
            althar_contract::BoardTaskSettingUp::Install => t.setting_up.install,
            althar_contract::BoardTaskSettingUp::Kept => t.setting_up.kept,
        };
        return (TaskStatus::Running, word.to_owned());
    }
    let word = match work.kind {
        TaskKind::Plain => t.working.to_owned(),
        TaskKind::Review => t.reading.to_owned(),
        TaskKind::Change => step_word_of(work),
    };
    (TaskStatus::Running, word)
}

/// Who stopped a task and the reason they gave, or the task its work went on in, under its title; nothing where nothing
/// says.
fn why_stopped(work: &BoardTask) -> Option<String> {
    stopped_words(work.stopped.as_ref())
}

/// Under its word, why it stands still, where it does.
fn running_why(
    work: &BoardTask,
    status: TaskStatus,
    name: &dyn Fn(Option<&str>) -> String,
    now: &str,
) -> Option<String> {
    let at = |iso: &str| clock(iso, stamp(now));
    match status {
        TaskStatus::Running => work
            .external_wait
            .as_ref()
            .map(|wait| external_wait_words(wait, at)),
        TaskStatus::Paused => match (&work.waits, &work.reconnects) {
            (Some(waits), _) => Some(waits_words(
                &name(Some(&waits.agent_id)),
                &at(&waits.until),
                None,
                waits.left.map(|left| left.get()),
            )),
            (None, Some(held)) => Some(reconnects_words(held, at)),
            (None, None) => None,
        },
        TaskStatus::Queued => work.queued.as_ref().map(busy_words),
        TaskStatus::Stopped => why_stopped(work),
        _ => None,
    }
}

fn running_card(work: &BoardTask, now: &str, name: &dyn Fn(Option<&str>) -> String) -> Card {
    let (status, word) = running_said(work);
    let before_work = work.queued.is_some() && work.in_line == Some(true);
    let mut card = base_of(work, None);
    // Waiting before its first step has had an agent, nothing has run: no clock.
    card.at = match &work.started_at {
        Some(started) if !before_work && work.external_wait.is_none() => {
            Some(running_calmly(started, now))
        }
        _ => None,
    };
    card.status = Some(status);
    card.word = word;
    card.why = running_why(work, status_of(work), name, now);
    match work.kind {
        TaskKind::Plain => {}
        TaskKind::Review => {
            if let Some(reviewing) = &work.reviewing {
                card.object = Some(theirs(reviewing));
                card.foot = Some(Foot::Fact(Fact::new(
                    Tone::Quiet,
                    text().findings_so_far(reviewing.findings as f64),
                )));
            }
        }
        TaskKind::Change => {
            let track = track_of(work);
            // A track of one step says nothing more than its word; before any work it has no progress to show.
            if track.steps.len() > 1 && !before_work {
                card.track = track_items(&track.steps, track.at, track.at, track.done);
            }
            if !before_work {
                match &work.change {
                    Some(change) if change.state == ChangeSummaryState::Open => {
                        card.object = Some(pull_chip(change));
                        card.foot = checks_fact(
                            change,
                            matches!(work.step.as_deref(), Some(MERGING_STEP | MERGE_QUEUE_STEP)),
                        );
                    }
                    _ => {
                        if let Some(branch) = &work.branch
                            && !is_empty(changed_of(work))
                        {
                            card.object = Some(branch_chip(branch, changed_of(work)));
                        }
                    }
                }
            }
        }
    }
    card
}

/// A running task's card: its step and its track, or Working; its branch or pull request; and why it stands still, where
/// it does.
pub fn running_card_of(
    work: &BoardTask,
    now: &str,
    name: &dyn Fn(Option<&str>) -> String,
    actions: Option<&Acting<'_>>,
) -> Card {
    let mut card = with_handed(work, running_card(work, now, name));
    // Merge pressed on its strip in Needs you, it is here at once, merging: it answers that press as it comes
    // (MergeFeel), and goes on into its merge queue just after, the ring it came with still spreading.
    let pressed = actions.is_some_and(|actions| actions.merging.contains(&work.task_id));
    match work.step.as_deref() {
        Some(MERGING_STEP) if pressed => card.merge = Some(MergeFeel::Merging),
        Some(MERGE_QUEUE_STEP) if pressed => card.merge = Some(MergeFeel::Queued),
        _ => {}
    }
    // Stopped, or its lead not yet started, with a conflict not asked of it: why, in place of its foot, and Resolve now.
    if let Some(why) = &work.conflict_unsent {
        let (foot, next) = unsent_of(work, why, actions);
        card.foot = Some(foot);
        card.next = next;
    } else if let Some(why) = &work.conflict_unchecked {
        card.foot = Some(Foot::Fact(Fact::new(Tone::Warm, why.clone())));
    }
    card
}

/// The words a card in Running says, in the order Status puts them: what an agent or Althar is at work on, in the order
/// the work goes; then what waits on something. "Waiting" is what waits outside and what waits for a free agent alike.
fn said_in_order() -> Vec<Option<String>> {
    let t = text();
    let own = |word: &str| Some(word.to_owned());
    let now = |step: &str, at: Option<&str>| step_now(Some(step), at).map(str::to_owned);
    vec![
        own(t.setting_up.install),
        own(t.setting_up.kept),
        own(t.conversation),
        own(words().app.shared.steps.label.implement),
        own(t.follow_up),
        own(t.working),
        own(words().app.shared.steps.label.review),
        own(t.reading),
        now("conflict", None),
        now("checks", None),
        now("publish", None),
        now("publish", Some("ready")),
        now("pushing", None),
        now("merging", None),
        now("checks_running", None),
        now("publish", Some("merge")),
        now("merge_queue", None),
        own(status_word(TaskStatus::Queued)),
        own(status_word(TaskStatus::Paused)),
    ]
}

/// Where a card in Running goes by Status, from what it says: by its word; after those, one that needs the person;
/// stopped last.
fn said_rank(work: &BoardTask, order: &[Option<String>]) -> i64 {
    let (status, word) = running_said(work);
    if status == TaskStatus::Stopped {
        return order.len() as i64 + 1;
    }
    // A conflict its lead wasn't asked to resolve: its card says why, with Resolve now for the person.
    if work.conflict_unsent.is_some() {
        return order.len() as i64;
    }
    order
        .iter()
        .position(|said| said.as_deref() == Some(word.as_str()))
        .map_or(-1, |at| at as i64)
}

/// Running's cards in the order the person picked; by status, each keeps its place among those that say what it does.
pub fn running_in(running: &[Task], order: RunningOrder) -> Vec<Task> {
    let mut sorted = running.to_vec();
    if order == RunningOrder::Status {
        let said = said_in_order();
        sorted.sort_by_cached_key(|work| said_rank(work, &said));
    }
    sorted
}

/// A task whose lead stopped with no agent on it: the person's to carry on or abandon. When it stopped, not a running
/// time, and why in plain words, with its branch and what changed in it, and Carry on, which tells the lead to go on. A
/// conflict with the default branch is one line under that, not why it waits: Carry on tells the lead to merge it in
/// first.
pub fn stopped_card_of(work: &BoardTask, now: &str, actions: Option<&Acting<'_>>) -> Card {
    let t = text();
    let mut card = with_handed(work, running_card(work, "", &|_| String::new()));
    let send_back = actions.is_some_and(|actions| actions.can_send_back);
    let merges = work.mergeable.is_some()
        && work
            .change
            .as_ref()
            .is_some_and(|change| change.state == ChangeSummaryState::Open)
        && actions.is_some();
    card.status = Some(TaskStatus::Stopped);
    // A draft whose plan never came didn't stop: it has no plan, and nothing stopped it.
    let unplanned = work.unplanned.is_some();
    card.word = if unplanned {
        t.unplanned.to_owned()
    } else {
        status_word(TaskStatus::Stopped).to_owned()
    };
    // Who stopped it and why, where something says; the word Stopped says the rest.
    if !unplanned && let Some(why) = why_stopped(work) {
        card.why = Some(why);
    }
    // When, where something says; else no time.
    card.at = work
        .stopped
        .as_ref()
        .and_then(|stopped| stopped.at.as_deref())
        .map(|at| ago(at, stamp(now)));
    if !send_back && work.conflict_unsent.is_none() {
        return card;
    }
    // What stopped it leads; a conflict is one line under it, which Carry on settles on the way.
    match (&work.conflict_unsent, &work.change) {
        (None, Some(change)) if merges => card.foot = Some(ready_of(work, change, None).0),
        (None, _) => {}
        (Some(_), _) => {
            card.foot = Some(Foot::FactLine(vec![Fact::with(
                FactIcon::Branch,
                Tone::Warm,
                t.conflicts,
            )]));
        }
    }
    // Carry on on the strip at its foot, and, where its pull request is ready as it stands, Accept and merge before it: a
    // stopped task never hides the way to merge work that is ready.
    if !send_back && !merges {
        return card;
    }
    // Its strip is Merge: pressed, the whole card answers.
    if merges {
        card.merge = Some(
            if actions.is_some_and(|actions| actions.merging.contains(&work.task_id)) {
                MergeFeel::Merging
            } else {
                MergeFeel::Ready
            },
        );
    }
    if let (true, Some(change), Some(actions)) = (merges, &work.change, actions) {
        let place = format!("{}{}", change.prefix, super::whole(change.number.get()));
        let press = |bypass: bool| Press::Merge {
            task_id: work.task_id.clone(),
            head: change.head.clone().unwrap_or_default(),
            url: change.url.clone(),
            bypass,
        };
        card.next.push(Next::Merge {
            words: next_words(&NextThing::Merge),
            label: label_words(&NextThing::Merge, &place, false),
            busy: actions.merging.contains(&work.task_id),
            press: press(false),
            bypass: (change.can_bypass_queue == Some(true)
                && change.unpushed.get() == 0.0
                && work.held.is_none())
            .then(|| press(true)),
        });
    }
    if let Some(actions) = actions.filter(|actions| actions.can_send_back) {
        card.next.push(Next::Step {
            words: if unplanned { t.plan_it } else { t.carry_on }.to_owned(),
            signal: !merges,
            busy: actions.sending.contains(&work.task_id),
            doing: Some(if unplanned { t.planning } else { t.carrying_on }.to_owned()),
            label: None,
            press: Some(Press::SendBack {
                task_id: work.task_id.clone(),
                note: if work.conflict_unsent.is_none() {
                    t.carry_on_note
                } else {
                    t.carry_on_merging_note
                }
                .to_owned(),
            }),
        });
    }
    card
}
