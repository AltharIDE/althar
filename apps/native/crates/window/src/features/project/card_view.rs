//! A task's card in the coordinator's thread (the renderer's `features/project/Card.tsx`): once it runs, where it stands
//! and a way in; an aside's, lighter; and before it starts, its plan, which starts on its own unless the person holds it.

use std::rc::Rc;

use althar_contract::{ChangeSummaryState, TaskCard, TaskPhase};
use althar_kit::foundations::TaskStatus as KitStatus;
use althar_kit::primitives::{Button, ButtonSize};
use althar_kit_coordinator::{
    AsideCard, AsideCardProps, AsideState as KitAside, TaskCard as KitCard, TaskCardProps,
};
use althar_kit_thread::part::Held;
use althar_words::words;
use gpui_kit::{App, ParentElement, Styled, Window, div};
use jiff::Timestamp;

use super::card::{AsideState, aside_state_of, pull_request_of, status_of, status_text};
use crate::shared::models::agents::{
    external_wait_words, queued_words, reconnects_words, waits_words,
};
use crate::shared::models::model_names::ModelNames;
use crate::shared::tasks::standing::{facts_of, standing_of};
use crate::shared::tasks::waiting::{
    ReadyKind, ReadyTask, Reviewing, ready_kind_of, ready_kind_word,
};
use crate::shared::tasks::{TaskStatus, local, step_index, step_names, step_now, stopped_words};
use crate::shared::thread::kit;
use crate::shared::thread::view::id_of;
use crate::shared::words::{ago, clock, time_left};

/// What the person does with a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardAct {
    Open(String),
    Start(String),
    Hold(String),
}

pub type OnCard = Rc<dyn Fn(CardAct, &mut Window, &mut App)>;

/// Where a task stands on its card, and what it says beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardStanding {
    pub status: TaskStatus,
    /// The status's word, where the board says it otherwise than the status.
    pub said: Option<String>,
    pub now: Option<String>,
    /// Under its title: who stopped it, and why.
    pub why: Option<String>,
}

/// A ready task's word is read from where its pull request stands now, whatever its lead handed back.
fn kind_of(card: &TaskCard) -> ReadyKind {
    ready_kind_of(&ReadyTask {
        kind: Some(card.kind.as_str()),
        change: card.change.as_ref(),
        reviewing: card.reviewing.as_ref().map(|reviewing| Reviewing {
            posted: reviewing.posted.is_some(),
            waiting: reviewing.waiting,
            drafted: reviewing.drafted,
        }),
        handed_back: card.handed_back.as_deref(),
        conflict_unsent: card.conflict_unsent.as_deref(),
        not_in_workspace: card.not_in_workspace.as_deref(),
        unshipped: card.unshipped.is_some(),
        nothing_built: card.nothing_built == Some(true),
        held: card.held.is_some(),
        replied: card.replied.is_some(),
        after_merge: card
            .after_merge
            .as_ref()
            .map(|after| (after.state.as_str(), after.findings.get())),
    })
}

/// Where a task stands on its card, `agent_name` an agent's name by its id.
pub fn standing(
    card: &TaskCard,
    agent_name: &dyn Fn(&str) -> String,
    now: Timestamp,
) -> CardStanding {
    let kind = (card.phase == TaskPhase::Ready).then(|| kind_of(card));
    let why = (card.phase == TaskPhase::Ready)
        .then(|| {
            card.handed_back
                .clone()
                .or_else(|| card.checks_back.clone())
                .or_else(|| card.conflict_unsent.clone())
        })
        .flatten();
    // Something in its way is the person's, as the board has it in Needs you.
    let in_the_way = why.is_some()
        || matches!(
            kind,
            Some(
                ReadyKind::Blocked
                    | ReadyKind::ReadyOnPush
                    | ReadyKind::ToPush
                    | ReadyKind::ChecksStuck
            )
        );
    let discarded = card.discarded.is_some();
    let status = if discarded {
        TaskStatus::Stopped
    } else if card.queued.is_some() {
        TaskStatus::Queued
    } else if in_the_way {
        TaskStatus::Yours
    } else if (card.waits.is_some() || card.reconnects.is_some())
        && card.phase == TaskPhase::Running
    {
        TaskStatus::Paused
    } else {
        status_of(card.phase)
    };
    let said = (status == TaskStatus::Yours && in_the_way)
        .then(|| kind.map(ready_kind_word))
        .flatten();
    let stopped = status == TaskStatus::Stopped && card.phase == TaskPhase::Stopped;
    let at = |iso: &str| clock(iso, now);
    // Beside it, why, or what of its pull request stands first, as the board's card says it.
    let beside = said.as_ref().and_then(|_| {
        why.clone().or_else(|| {
            let change = card
                .change
                .as_ref()
                .filter(|change| change.state == ChangeSummaryState::Open)?;
            facts_of(change, &standing_of(change))
                .into_iter()
                .next()
                .map(|fact| fact.words)
        })
    });
    let line = if discarded || stopped {
        None
    } else if beside.is_some() {
        beside
    } else if status == TaskStatus::Done {
        card.summary
            .as_ref()
            .and_then(|summary| summary.lines().next().map(str::to_owned))
    } else if let Some(wait) = &card.external_wait {
        Some(external_wait_words(wait, at))
    } else if let Some(queued) = &card.queued {
        Some(queued_words(queued))
    } else if let Some(waits) = &card.waits {
        Some(waits_words(
            &agent_name(&waits.agent_id),
            &at(&waits.until),
            None,
            waits.left.map(|left| left.get()),
        ))
    } else if let Some(held) = &card.reconnects {
        Some(reconnects_words(held, at))
    } else {
        step_now(
            card.step.as_deref(),
            card.ship_at.as_ref().map(|at| at.as_str()),
        )
        .map(str::to_owned)
    };
    CardStanding {
        status,
        said,
        now: line,
        why: stopped
            .then(|| stopped_words(card.stopped.as_ref()))
            .flatten(),
    }
}

fn kit_status(status: TaskStatus) -> KitStatus {
    match status {
        TaskStatus::Running => KitStatus::Running,
        TaskStatus::Yours => KitStatus::Yours,
        TaskStatus::Done => KitStatus::Done,
        TaskStatus::Paused => KitStatus::Paused,
        TaskStatus::Queued => KitStatus::Queued,
        TaskStatus::Stopped => KitStatus::Stopped,
    }
}

/// The card, as its phase has it.
pub fn card(
    id: &str,
    card: &TaskCard,
    names: &ModelNames,
    agent_name: &dyn Fn(&str) -> String,
    now: Timestamp,
    on: &OnCard,
) -> Held {
    let does = |act: CardAct| {
        let on = on.clone();
        move |window: &mut Window, cx: &mut App| on(act.clone(), window, cx)
    };
    let plan = card.plan.as_ref();
    let counting =
        card.phase == TaskPhase::Planned && plan.is_some_and(|plan| plan.starts_at.is_some());
    // An aside has no steps to show or plan to change: its own card says so, whatever it waits for, but the one counting
    // down to its start.
    if card.scratch == Some(true) && !counting {
        let opens = does(CardAct::Open(card.thread_id.clone()));
        return Held::any(
            AsideCard::new(
                id_of("aside-card", id),
                AsideCardProps {
                    task: card.slug.clone().into(),
                    title: card.title.clone().into(),
                    state: kit_aside(aside_state_of(card)),
                    result: aside_said(card, agent_name, now).map(Into::into),
                },
            )
            .on_open(move |_, window, cx| opens(window, cx)),
        );
    }
    let stands = standing(card, agent_name, now);
    let steps = step_names(
        plan.filter(|_| card.reviewing.is_none())
            .map_or(&[][..], |plan| plan.steps.as_slice()),
        card.follow_up == Some(true),
    );
    let at = if stands.status == TaskStatus::Done || stands.said.is_some() {
        steps.len().saturating_sub(1)
    } else {
        step_index(&steps, card.step.as_deref())
    };
    let planned = plan.filter(|_| matches!(card.phase, TaskPhase::Planned | TaskPhase::Held));
    let launch = words().kit.coordinator.task_launch;
    let starts = planned
        .and_then(|plan| plan.starts_at.as_deref())
        .and_then(|at| time_left(at, now));
    let lead = card.lead.as_deref();
    let status = if planned.is_some() {
        KitStatus::Queued
    } else {
        kit_status(stands.status)
    };
    let mut drawn = KitCard::new(
        id_of("task-card", id),
        TaskCardProps {
            task: card.slug.clone().into(),
            errands: card
                .errands
                .iter()
                .flatten()
                .cloned()
                .map(Into::into)
                .collect(),
            title: card.title.clone().into(),
            status,
            steps: steps.iter().map(|step| (*step).into()).collect(),
            at,
            seen: None,
            now: if planned.is_some() {
                starts.map(Into::into)
            } else {
                stands.now.map(Into::into)
            },
            why: stands.why.map(Into::into),
            started: card
                .started_at
                .as_deref()
                .filter(|_| card.external_wait.is_none())
                .map(|at| ago(at, now))
                .unwrap_or_default()
                .into(),
            lead: kit::model(&names.model(lead, card.lead_model.as_deref(), None)),
            effort: names
                .effort(
                    lead,
                    card.lead_model.as_deref(),
                    card.lead_effort.as_deref(),
                )
                .map(Into::into),
            question: false,
            // Nothing in its way asks a question: its way in opens it.
            asks: (status == KitStatus::Yours && card.phase == TaskPhase::Ready).then_some(false),
            pr: card
                .change
                .as_ref()
                .map(|change| pull_request_of(change).into()),
            fresh: false,
            found: false,
        },
    )
    .on_open({
        let opens = does(CardAct::Open(card.thread_id.clone()));
        move |_, window, cx| opens(window, cx)
    });
    if card.discarded.is_some() {
        drawn = drawn.status_word(words().app.projects.card.discarded);
    } else if planned.is_none() {
        let word = stands
            .said
            .unwrap_or_else(|| status_text(stands.status).to_owned());
        drawn = drawn.status_word(word);
    }
    if card.phase == TaskPhase::Held {
        drawn = drawn.status_word(launch.held);
    }
    // kit: coordinator/TaskLaunch once ported: the plan's steps, its clock and its choices. Until then its two presses.
    if let Some(plan) = planned {
        let start = does(CardAct::Start(plan.id.clone()));
        let mut presses = div().flex().gap_2();
        if counting {
            let hold = does(CardAct::Hold(plan.id.clone()));
            presses = presses.child(
                Button::new(id_of("hold", &plan.id), launch.hold)
                    .size(ButtonSize::Small)
                    .on_click(move |_, window, cx| hold(window, cx)),
            );
        }
        drawn = drawn.foot_note(
            presses.child(
                Button::new(id_of("start", &plan.id), launch.start_now)
                    .size(ButtonSize::Small)
                    .on_click(move |_, window, cx| start(window, cx)),
            ),
        );
    }
    Held::any(drawn)
}

fn kit_aside(state: AsideState) -> KitAside {
    match state {
        AsideState::Ready => KitAside::Ready,
        AsideState::Yours => KitAside::Yours,
        AsideState::Kept => KitAside::Kept,
        AsideState::Stopped => KitAside::Stopped,
        AsideState::Failed => KitAside::Failed,
        AsideState::Waiting => KitAside::Waiting,
        AsideState::Paused => KitAside::Paused,
        AsideState::Running => KitAside::Running,
    }
}

/// What an aside's card says under its title: its answer, or what it waits for or is at.
pub fn aside_said(
    card: &TaskCard,
    agent_name: &dyn Fn(&str) -> String,
    now: Timestamp,
) -> Option<String> {
    let said = card
        .latest
        .as_ref()
        .filter(|latest| latest.by.as_str() == "lead")
        .map(|latest| latest.said.clone());
    let at = |iso: &str| clock(iso, now);
    match aside_state_of(card) {
        AsideState::Ready | AsideState::Kept | AsideState::Failed => card.answer.clone().or(said),
        AsideState::Stopped => stopped_words(card.stopped.as_ref()),
        AsideState::Waiting => match &card.queued {
            Some(queued) => Some(queued_words(queued)),
            None => card.waits_for_checkout.as_ref().map(local::waits),
        },
        AsideState::Paused => {
            if let Some(wait) = &card.external_wait {
                Some(external_wait_words(wait, at))
            } else if let Some(waits) = &card.waits {
                Some(waits_words(
                    &agent_name(&waits.agent_id),
                    &at(&waits.until),
                    None,
                    waits.left.map(|left| left.get()),
                ))
            } else if let Some(held) = &card.reconnects {
                Some(reconnects_words(held, at))
            } else {
                said
            }
        }
        AsideState::Yours | AsideState::Running => said,
    }
}
