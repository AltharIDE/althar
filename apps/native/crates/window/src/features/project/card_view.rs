//! A task's card in the coordinator's thread (the renderer's `features/project/Card.tsx`): once it runs, where it stands
//! and a way in; an aside's, lighter; and before it starts, its plan, which starts on its own unless the person holds it.

use std::rc::Rc;

use althar_contract::{
    AgentModels, AgentStatus, BoardTaskPlan, ChangeSummaryState, Draft, DraftStep, PlanStepKey,
    TaskCard, TaskEnd, TaskPhase, WorksIn,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::TaskStatus as KitStatus;
use althar_kit::foundations::vocabulary::{
    BlockerStands as KitStands, TaskEnd as KitEnd, WorksIn as KitWorksIn,
};
use althar_kit::primitives::{LinkButton, ModelInfo};
use althar_kit_composer::running::{Running, RunningProps};
use althar_kit_coordinator::{
    AsideCard, AsideCardProps, AsideState as KitAside, BlockerActs, IssueRefProps, LaunchBlocker,
    LaunchDrafting, LaunchEnded, LaunchPhase, LaunchPick, LaunchPlace as KitPlace, LaunchPreset,
    LaunchRunsOn, LaunchStep as KitStep, Near, PlaceKind as KitPlaceKind, PresetOffer,
    TaskCard as KitCard, TaskCardProps, TaskCardWords, TaskLaunch, TaskLaunchProps,
};
use althar_kit_thread::part::Held;
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window, div};
use jiff::Timestamp;

use super::card::{
    AsideState, COUNTDOWN, IssueRef, LaunchStep, aside_state_of, from_of, launch_steps, open_seats,
    pull_request_of, status_of, status_text, step_label,
};
use super::drafting_card::{Drafting, Ended, Placed, ended_of, phase_of};
use super::plan_card::{Plans, counting};
use super::runs_on::{LaunchPlace, PlaceKind};
use crate::shared::cards::holders::{left_of, stop_of, url_of};
use crate::shared::models::Choice;
use crate::shared::models::agents::{
    external_wait_words, holders_words, queued_words, reconnects_words, waits_words,
};
use crate::shared::models::browser::Browsing;
use crate::shared::models::model_names::{ModelNames, StepEfforts};
use crate::shared::models::view::{OnChoice, model_choice};
use crate::shared::tasks::running::held_by;
use crate::shared::tasks::standing::{facts_of, standing_of};
use crate::shared::tasks::waiting::{
    ReadyKind, ReadyTask, Reviewing, ready_kind_of, ready_kind_word,
};
use crate::shared::tasks::{TaskStatus, local, step_index, step_names, step_now, stopped_words};
use crate::shared::thread::kit;
use crate::shared::thread::view::id_of;
use crate::shared::words::{ago, clock, preset_about, preset_name, preset_name_of};
use crate::state::Saved;

static STYLES: Module = Module::new("renderer/features/project/Card.module.css");
static HOLDERS: Module = Module::new("renderer/shared/cards/Holders.module.css");

/// The preset whose task starts at once, its lead changed from its card.
const SMALL_CHANGE: &str = "Small change";

/// What the person does with a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardAct {
    /// Changes a small change's team, by its task: it has no countdown to change it in.
    ChangeTeam(String),
    /// Its thread.
    Open(String),
    /// An aside, over the coordinator's conversation where it is still one.
    OpenAside { task: String, thread: String },
    /// Where a command a task left running answers.
    OpenUrl(String),
    /// Asks the coordinator for the plan of a draft whose plan didn't come.
    PlanDraft {
        task: String,
        title: String,
        slug: String,
    },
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

/// What the coordinator's cards are drawn from.
#[derive(Clone)]
pub struct Cards {
    /// The project, by name.
    pub project: String,
    pub names: Rc<ModelNames>,
    pub agents: Rc<Vec<AgentStatus>>,
    pub models: Option<Rc<Vec<AgentModels>>>,
    pub saved: Saved,
    /// Every model there is, behind each step's picker.
    pub browsing: Browsing,
    pub plans: Plans,
    pub drafting: Drafting,
    pub placed: Rc<Placed>,
    /// The drafts whose plan was asked for and is still on its way: it isn't offered again until it isn't.
    pub asked: Rc<dyn Fn(&str) -> bool>,
    /// The one waiting task that shows who holds the places, the newest, by its thread: the others only wait.
    pub holders_on: Option<String>,
    pub now: Timestamp,
    pub on: OnCard,
}

impl Cards {
    pub fn agent_name(&self, id: &str) -> String {
        self.agents
            .iter()
            .find(|agent| agent.id == id)
            .map_or_else(|| id.to_owned(), |agent| agent.name.clone())
    }

    fn does(&self, act: CardAct) -> impl Fn(&mut Window, &mut App) + 'static {
        let on = self.on.clone();
        move |window, cx| on(act.clone(), window, cx)
    }

    /// A plan's steps as the kit shows them.
    fn steps(&self, plan: &BoardTaskPlan, reviews: bool, elsewhere: bool) -> Vec<KitStep> {
        launch_steps(
            plan,
            |agent, model| kit::model(&self.names.model(Some(agent), model, None)),
            |agent, model, effort, elsewhere| {
                self.names.step_efforts(agent, model, effort, elsewhere)
            },
            reviews,
            elsewhere,
        )
        .into_iter()
        .map(kit_step)
        .collect()
    }
}

fn kit_step(step: LaunchStep<ModelInfo>) -> KitStep {
    KitStep {
        id: step.id.as_str().into(),
        label: step.label.into(),
        agents: step.agents,
        optional: step.optional,
        note: step.note.map(Into::into),
        skipped: step.skipped,
        effort: step.efforts.effort.map(Into::into),
        default_effort: step.efforts.default_effort.map(Into::into),
        ..KitStep::default()
    }
}

fn kit_issue(issue: IssueRef) -> IssueRefProps {
    IssueRefProps {
        mark: kit::brand(&format!("{:?}", issue.mark)),
        id: issue.id.into(),
        linear: Some(issue.linear),
        also: issue.also.into_iter().map(kit_issue).collect(),
    }
}

/// A name both the wire and the kit give.
pub(crate) fn kit_end(end: TaskEnd) -> KitEnd {
    kit::named(end.as_str()).unwrap_or(KitEnd::DraftPr)
}

fn kit_works_in(works_in: WorksIn) -> KitWorksIn {
    match works_in {
        WorksIn::Checkout => KitWorksIn::Local,
        WorksIn::Worktree => KitWorksIn::Worktree,
    }
}

fn kit_place(place: &LaunchPlace) -> KitPlace {
    KitPlace {
        value: place.value.clone().into(),
        label: place.label.clone().into(),
        kind: match place.kind {
            PlaceKind::Workspace => KitPlaceKind::Workspace,
            PlaceKind::Any => KitPlaceKind::Any,
            PlaceKind::Worker => KitPlaceKind::Worker,
        },
        hint: place.hint.clone().map(Into::into),
        disabled: place.disabled,
    }
}

/// How long it waits before it starts, where the plan says, else as it is without a rule for it.
fn wait_of(plan: &BoardTaskPlan) -> u32 {
    plan.starts_after
        .as_ref()
        .map_or(COUNTDOWN, |after| after.get().max(1.) as u32)
}

/// The plan, before it runs: who does each step, on which model and how hard it thinks, where it works and runs, and the
/// time it starts on its own, which the runtime keeps. `queued` is what it waits for, once started.
fn plan_card(
    task: &TaskCard,
    plan: &BoardTaskPlan,
    cards: &Cards,
    queued: Option<(String, Option<String>)>,
) -> Held {
    let plans = &cards.plans;
    let agent_name = |id: &str| cards.agent_name(id);
    let now = plans.now(task, plan, &cards.names, &agent_name);
    let shown = BoardTaskPlan {
        steps: now.chosen.steps.clone(),
        ..plan.clone()
    };
    let reviews = task.reviewing.is_some();
    let waits_for = plans.waits_for(task);
    let placement = now.placement.as_ref().filter(|placement| placement.shown);
    let problem = now
        .placement
        .as_ref()
        .and_then(|placement| placement.problem.clone());
    let works_in_why = plan
        .works_in_why
        .clone()
        .filter(|_| now.chosen.works_in == plan.works_in);
    let branches = plan
        .branches
        .clone()
        .filter(|_| plan.default_branch.is_some());
    let props = TaskLaunchProps {
        task: task.slug.clone().into(),
        preset: plan.preset.clone().map(Into::into),
        preset_label: plan
            .preset
            .as_deref()
            .map(|preset| preset_name_of(preset).into()),
        presets: plans
            .presets(reviews)
            .iter()
            .map(|one| LaunchPreset {
                name: one.name.clone().into(),
                about: preset_about(one).into(),
                label: Some(preset_name(&one.id, &one.name, one.builtin).into()),
            })
            .collect(),
        title: task.title.clone().into(),
        from: from_of(task).map(kit_issue),
        steps: cards.steps(&shown, reviews, now.lead_elsewhere),
        end: now.chosen.end.map(kit_end),
        // Where the repository's host isn't connected, the task ends on its branch: there is no ending to pick.
        hide_end: now.chosen.end.is_none(),
        no_rule: true,
        project: cards.project.clone().into(),
        wait: Some(wait_of(plan)),
        starts_at: plan
            .starts_at
            .as_deref()
            .and_then(|at| at.parse::<Timestamp>().ok())
            .map(|at| at.as_millisecond()),
        held: Some(now.held),
        queued_title: queued
            .as_ref()
            .and_then(|(_, title)| title.clone())
            .map(Into::into),
        queued: queued.map(|(queued, _)| queued.into()),
        works_in: now.chosen.works_in.map(kit_works_in),
        works_in_why: works_in_why.map(Into::into),
        local_taken: plan
            .local_taken
            .as_ref()
            .map(|taken| taken.title.clone().into()),
        runs_on: placement.map(|placement| LaunchRunsOn {
            value: now.selected.clone().into(),
            places: placement.places.iter().map(kit_place).collect(),
            note: (!placement.note.is_empty()).then(|| placement.note.clone().into()),
            problem: problem.clone().map(Into::into),
        }),
        toward: branches
            .is_some()
            .then(|| now.chosen.toward.clone().or(plan.default_branch.clone()))
            .flatten()
            .map(Into::into),
        default_branch: plan.default_branch.clone().map(Into::into),
        branches: branches
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(Into::into)
            .collect(),
        start_disabled: problem.is_some(),
        waits_for: waits_for
            .iter()
            .map(|one| LaunchBlocker {
                id: one.task_id.clone().into(),
                name: one.title.clone().into(),
                stands: kit::named(one.stands.as_str()).unwrap_or(KitStands::Planned),
            })
            .collect(),
        ..TaskLaunchProps::default()
    };
    let plan = Rc::new(plan.clone());
    let task = Rc::new(task.clone());
    let picker = {
        let (cards, plan, steps) = (cards.clone(), plan.clone(), now.chosen.steps.clone());
        move |pick: LaunchPick, _: &mut Window, _: &mut App| {
            let Some(step) = steps
                .iter()
                .find(|step| step.key.as_str() == pick.step.id.as_ref())
            else {
                return div().into_any_element();
            };
            let value = Choice {
                agent_id: step.agent_id.clone(),
                model: step.model.clone(),
                effort: step.effort.clone().flatten(),
            };
            let pick_id = id_of("plan-pick", &format!("{}-{}", plan.id, pick.step.id));
            let (plans, plan, key) = (cards.plans.clone(), plan.clone(), step.key);
            let known = cards.models.as_deref().map_or(&[][..], Vec::as_slice);
            let on_change: OnChoice =
                Rc::new(move |choice, _, _| plans.choose(&plan, key, &choice));
            let choice = model_choice(
                pick_id,
                &pick.owner,
                known,
                &cards.agents,
                &value,
                &cards.saved,
                on_change.clone(),
            );
            let choice = (cards.browsing).offer(choice, known, &cards.agents, &value, on_change);
            let opened = pick.on_open_change;
            let choice = choice.on_open_change(move |open, window, cx| opened(open, window, cx));
            match pick.skip {
                Some((label, skip)) => choice
                    .in_a_row(Some(label))
                    .on_remove(move |window, cx| skip(window, cx)),
                None => choice.in_a_row(None),
            }
            .into_any_element()
        }
    };
    let counts = counting(&task, &plan);
    let id = id_of("plan", &format!("{}-{}", plan.id, now.attempt));
    let mut launch = TaskLaunch::new(id, props, picker)
        .on_start({
            let (plans, plan) = (plans.clone(), plan.clone());
            move |_, _, _, _| plans.start(&plan)
        })
        .on_held_change({
            let (plans, plan) = (plans.clone(), plan.clone());
            move |held, _, _| {
                if held {
                    plans.hold(&plan);
                }
            }
        })
        .on_steps_change({
            let (plans, plan) = (plans.clone(), plan.clone());
            move |next: Vec<KitStep>, _, _| {
                plans.skip(&plan, |key| {
                    next.iter()
                        .find(|step| step.id.as_ref() == key.as_str())
                        .map(|step| step.skipped)
                });
            }
        })
        .on_preset_change({
            let (plans, plan) = (plans.clone(), plan.clone());
            move |preset, _, _| plans.preset(&plan, &preset)
        });
    if now.chosen.end.is_some() {
        let (plans, plan) = (plans.clone(), plan.clone());
        launch = launch.on_end_change(move |end: KitEnd, _, _| {
            if let Some(end) = kit::named(end.as_str()) {
                plans.end(&plan, end);
            }
        });
    }
    if now.chosen.works_in.is_some() {
        let (cards, plan) = (cards.clone(), plan.clone());
        launch = launch.on_works_in_change(move |next: KitWorksIn, _, _| {
            let next = match next {
                KitWorksIn::Local => WorksIn::Checkout,
                KitWorksIn::Worktree => WorksIn::Worktree,
            };
            let named = |id: &str| cards.agent_name(id);
            let holds = counts
                && cards
                    .plans
                    .problem_at(&plan, None, Some(next), &cards.names, &named);
            cards.plans.work_in(&plan, next, holds);
        });
    }
    if placement.is_some() {
        let (cards, plan, task) = (cards.clone(), plan.clone(), task.clone());
        launch = launch.on_runs_on_change(move |place, _, _| {
            let named = |id: &str| cards.agent_name(id);
            let holds = counts
                && cards
                    .plans
                    .problem_at(&plan, Some(&place), None, &cards.names, &named);
            cards.plans.place(&task, &plan, &place, holds);
        });
    }
    if branches.is_some() {
        let (towards, towards_plan) = (plans.clone(), plan.clone());
        launch =
            launch.on_toward_change(move |branch, _, _| towards.toward(&towards_plan, &branch));
        if plan.repository_id.is_some() {
            let (plans, plan) = (plans.clone(), plan.clone());
            launch =
                launch.on_create_branch(move |branch, _, _| plans.create_branch(&plan, &branch));
        }
    }
    if let Some(offer) = preset_offer(&task, &cards.plans) {
        launch = launch.foot_note(offer);
    }
    for one in waits_for {
        let (open, on) = (
            cards.does(CardAct::Open(one.thread_id.clone())),
            one.task_id.clone(),
        );
        let (reopens, stops, task_id, stopped) = (
            plans.clone(),
            plans.clone(),
            task.task_id.clone(),
            on.clone(),
        );
        launch = launch.blocker(
            on.clone(),
            BlockerActs {
                on_open: Some(Rc::new(open)),
                on_reopen: Some(Rc::new(move |_, _| reopens.reopen(&on))),
                on_stop_waiting: Some(Rc::new(move |_, _| stops.stop_waiting(&task_id, &stopped))),
            },
        );
    }
    Held::any(launch)
}

/// Its parts, offered to keep as a preset, quiet in its card's foot: Keep saves them from the task as a new preset by the
/// name given (a name another preset has is refused, and the form says so), Undo removes what was kept, and the person can
/// say not to offer them again. The card says what came of it once the runtime reads it again.
fn preset_offer(card: &TaskCard, plans: &Plans) -> Option<PresetOffer> {
    let offer = card.preset_offer.as_ref()?;
    let (keeps, declines, undoes) = (plans.clone(), plans.clone(), plans.clone());
    let (parts, task, declined) = (
        offer.parts.clone(),
        card.task_id.clone(),
        card.task_id.clone(),
    );
    let mut shown = PresetOffer::new(
        id_of("preset-offer", &card.task_id),
        offer.name.clone(),
        move |name, _, cx| {
            let kept = keeps.keep_preset(name, &parts, &task);
            Some(cx.spawn(async move |_| kept.await.map_err(SharedString::from)))
        },
        move |_, _| declines.decline_preset(&declined),
    );
    if let Some(near) = &offer.near {
        shown = shown.near(Near {
            preset: near.preset.clone().into(),
            differs: near.differs.clone().into(),
        });
    }
    if let Some(kept) = &offer.kept {
        let id = kept.id.clone();
        shown = shown
            .kept(kept.name.clone())
            .on_undo(move |_, _| undoes.remove_preset(&id));
    }
    Some(shown)
}

/// A task that never began, as its card stays: drafted with no plan, which it says plainly, offering to plan it or discard
/// it; or discarded before it began, which it says where its foot said when it starts.
fn not_begun(task: &TaskCard, cards: &Cards) -> Held {
    let plan = task.plan.as_ref();
    let discarded = task.discarded.is_some() || cards.plans.discarding(&task.task_id);
    let props = TaskLaunchProps {
        task: task.slug.clone().into(),
        title: task.title.clone().into(),
        preset: plan.and_then(|plan| plan.preset.clone()).map(Into::into),
        preset_label: plan
            .and_then(|plan| plan.preset.as_deref())
            .map(|preset| preset_name_of(preset).into()),
        project: cards.project.clone().into(),
        steps: match plan {
            Some(plan) => cards.steps(plan, task.reviewing.is_some(), false),
            None => open_seats().into_iter().map(kit_step).collect(),
        },
        end: plan.and_then(|plan| plan.end).map(kit_end),
        hide_end: plan.is_some_and(|plan| plan.end.is_none()),
        drafting: Some(LaunchDrafting {
            phase: LaunchPhase::End,
            ended: Some(if discarded {
                LaunchEnded::Discarded
            } else {
                LaunchEnded::Unplanned
            }),
        }),
        ..TaskLaunchProps::default()
    };
    let mut launch = TaskLaunch::new(id_of("draft", &task.task_id), props, |_, _, _| {
        div().into_any_element()
    });
    if !discarded {
        let (plans, id) = (cards.plans.clone(), task.task_id.clone());
        launch = launch.on_discard(move |_, _| plans.discard(&id));
        if !(cards.asked)(&task.task_id) {
            launch = launch.on_plan(cards.does(CardAct::PlanDraft {
                task: task.task_id.clone(),
                title: task.title.clone(),
                slug: task.slug.clone(),
            }));
        }
    }
    Held::any(launch)
}

fn kit_phase(phase: super::drafting_card::LaunchPhase) -> LaunchPhase {
    use super::drafting_card::LaunchPhase as At;
    match phase {
        At::Writing => LaunchPhase::Writing,
        At::Sizing => LaunchPhase::Sizing,
        At::Lead => LaunchPhase::Lead,
        At::Review => LaunchPhase::Review,
        At::End => LaunchPhase::End,
    }
}

/// A task's card while the coordinator drafts it: the plan card's own, filling in as the draft is written. Hold is its one
/// action, until its plan didn't come, when it can be asked for or the task discarded.
pub fn drafting(draft: &Draft, cards: &Cards) -> Held {
    let discarding = draft
        .task_id
        .as_deref()
        .is_some_and(|task| cards.plans.discarding(task));
    let ended = ended_of(draft, discarding).map(|ended| match ended {
        Ended::Discarded => LaunchEnded::Discarded,
        Ended::Unplanned => LaunchEnded::Unplanned,
    });
    let step = |key: PlanStepKey, who: Option<&DraftStep>| LaunchStep {
        id: key,
        label: step_label(key, false),
        agents: who
            .map(|who| {
                kit::model(
                    &cards
                        .names
                        .model(Some(&who.agent_id), who.model.as_deref(), None),
                )
            })
            .into_iter()
            .collect(),
        optional: false,
        skipped: false,
        note: None,
        efforts: who.map_or_else(StepEfforts::default, |who| {
            cards.names.step_efforts(
                &who.agent_id,
                who.model.as_deref(),
                who.effort.as_deref(),
                false,
            )
        }),
    };
    // A plan made without a review has no row for one; until that is known, its seat waits.
    let mut steps = vec![step(PlanStepKey::Implement, draft.lead.as_ref())];
    if !draft.no_review {
        steps.push(step(PlanStepKey::Review, draft.review.as_ref()));
    }
    let props = TaskLaunchProps {
        task: draft.slug.clone().unwrap_or_default().into(),
        title: draft.title.clone().unwrap_or_default().into(),
        preset: draft.preset.clone().map(Into::into),
        preset_label: draft
            .preset
            .as_deref()
            .map(|preset| preset_name_of(preset).into()),
        project: cards.project.clone().into(),
        steps: steps.into_iter().map(kit_step).collect(),
        held: Some(cards.drafting.held(draft)),
        drafting: Some(LaunchDrafting {
            phase: kit_phase(phase_of(draft)),
            ended,
        }),
        ..TaskLaunchProps::default()
    };
    // By its draft, which its task's card is until its plan is in.
    let mut launch = TaskLaunch::new(id_of("drafting", &draft.key), props, |_, _, _| {
        div().into_any_element()
    })
    .on_held_change({
        let (drafting, draft) = (cards.drafting.clone(), draft.clone());
        move |held, _, _| {
            if held {
                drafting.hold(&draft);
            }
        }
    });
    if let (Some(task), Some(slug), Some(title), false) = (
        draft.task_id.clone(),
        draft.slug.clone(),
        draft.title.clone(),
        ended == Some(LaunchEnded::Discarded),
    ) {
        let (plans, id) = (cards.plans.clone(), task.clone());
        launch = launch.on_discard(move |_, _| plans.discard(&id));
        if !(cards.asked)(&task) {
            launch = launch.on_plan(cards.does(CardAct::PlanDraft { task, title, slug }));
        }
    }
    Held::any(launch)
}

/// A task's card, with, while it waits for a free agent and is the newest to, the servers that keep a place.
pub fn card(id: &str, card: &TaskCard, cards: &Cards) -> Held {
    let face = shown(id, card, cards);
    let left = left_of((card.queued.as_ref()).and_then(|queued| queued.holders.as_deref()));
    if left.is_empty() || cards.holders_on.as_ref() != Some(&card.thread_id) {
        return face;
    }
    let (plans, opens) = (cards.plans.clone(), cards.on.clone());
    let (stops, urls) = (Rc::new(left), words().app.conversation.holders);
    let answers = stops.clone();
    let running = Running::new(
        id_of("holders", id),
        RunningProps {
            processes: held_by(&stops, cards.now),
            ..RunningProps::default()
        },
    )
    .title(urls.holding)
    .on_stop(move |id, _, _| {
        if let Some((thread, command)) = stop_of(&stops, id) {
            plans.stop_background(thread, command);
        }
    })
    .on_open_url(move |id, window, cx| {
        if let Some(url) = url_of(&answers, id) {
            opens(CardAct::OpenUrl(url.to_owned()), window, cx);
        }
    });
    Held::El(
        face.into(el(&STYLES, "stack"))
            .child(el(&HOLDERS, "holders").element(running)),
    )
}

/// The card itself, as its phase has it.
fn shown(id: &str, card: &TaskCard, cards: &Cards) -> Held {
    // Still being drafted: the live draft fills its card's place, until its plan is in.
    if let Some(draft) = cards.placed.in_place(card) {
        return drafting(&draft, cards);
    }
    let (names, now) = (&cards.names, cards.now);
    let agent_name = |id: &str| cards.agent_name(id);
    let agent_name: &dyn Fn(&str) -> String = &agent_name;
    // Never begun: drafted with no plan, or discarded before it started, wherever it was then.
    if card.unplanned.is_some() || (card.discarded.is_some() && card.started_at.is_none()) {
        return not_begun(card, cards);
    }
    let plan = card.plan.as_ref();
    let counts = plan.is_some_and(|plan| counting(card, plan));
    // An aside has no steps to show or plan to change: its own card says so, whatever it waits for, but the one counting
    // down to its start.
    if card.scratch == Some(true) && !counts {
        let opens = cards.does(CardAct::OpenAside {
            task: card.task_id.clone(),
            thread: card.thread_id.clone(),
        });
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
    if let Some(plan) = plan {
        if matches!(card.phase, TaskPhase::Planned | TaskPhase::Held) {
            return plan_card(card, plan, cards, None);
        }
        // Started, its first step waiting for a free agent, or for the checkout, the plan can still be changed: it says
        // what it waits for where the clock was.
        let waits = (card.plan_waits == Some(true))
            .then(|| match (&card.queued, &card.waits_for_checkout) {
                (Some(queued), _) => Some((queued_words(queued), holders_words(queued))),
                (None, Some(checkout)) => Some((local::waits(checkout), None)),
                _ => None,
            })
            .flatten();
        if waits.is_some() {
            return plan_card(card, plan, cards, waits);
        }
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
    let status = kit_status(stands.status);
    let word = if card.discarded.is_some() {
        words().app.projects.card.discarded.to_owned()
    } else {
        stands
            .said
            .clone()
            .unwrap_or_else(|| status_text(stands.status).to_owned())
    };
    // A small change's card names who leads from its next turn, which its plan's lead is as the runtime reads it.
    let next = plan
        .filter(|plan| plan.preset.as_deref() == Some(SMALL_CHANGE) && card.reviewing.is_none())
        .and_then(|plan| {
            plan.steps
                .iter()
                .find(|step| step.key == PlanStepKey::Implement)
        });
    let (lead, model, effort) = match next {
        Some(step) => (
            Some(step.agent_id.as_str()),
            step.model.as_deref(),
            step.effort.as_ref().and_then(|effort| effort.as_deref()),
        ),
        None => (
            card.lead.as_deref(),
            card.lead_model.as_deref(),
            card.lead_effort.as_deref(),
        ),
    };
    let mut shown = KitCard::new(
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
            now: stands.now.map(Into::into),
            why: stands.why.map(Into::into),
            started: card
                .started_at
                .as_deref()
                .filter(|_| card.external_wait.is_none())
                .map(|at| ago(at, now))
                .unwrap_or_default()
                .into(),
            lead: kit::model(&names.model(lead, model, None)),
            effort: names.effort(lead, model, effort).map(Into::into),
            question: false,
            // Nothing in its way asks a question: its way in opens it.
            asks: stands.said.is_some().then_some(false),
            from: from_of(card).map(kit_issue),
            pr: card
                .change
                .as_ref()
                .map(|change| pull_request_of(change).into()),
            fresh: false,
            found: false,
            text: TaskCardWords::status(status, word),
        },
    )
    .on_open({
        let opens = cards.does(CardAct::Open(card.thread_id.clone()));
        move |_, window, cx| opens(window, cx)
    });
    let mut foot: Vec<AnyElement> = Vec::new();
    // A small change has no countdown to change its team in: at work its card still offers it, until it is settled.
    if next.is_some() && !matches!(card.phase, TaskPhase::Drafting | TaskPhase::Settled) {
        let changes = cards.does(CardAct::ChangeTeam(card.task_id.clone()));
        let link = LinkButton::new(
            id_of("change-team", id),
            words().app.projects.card.change_team,
        )
        .on_click(move |_, window, cx| changes(window, cx));
        foot.push(link.into_any_element());
    }
    foot.extend(preset_offer(card, &cards.plans).map(IntoElement::into_any_element));
    if !foot.is_empty() {
        let foot = (foot.into_iter()).fold(El::new().style("display", "contents"), |all, one| {
            all.element(one)
        });
        shown = shown.foot_note(foot);
    }
    Held::any(crate::views::opens(&card.thread_id, shown))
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
