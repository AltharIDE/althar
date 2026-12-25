//! What the person changes on a plan's card before it starts (the renderer's `PlanCard` in `features/project/Card.tsx`):
//! who does each step, the ending, where it works, the branch it goes toward, where it runs, and what it waits for. Each
//! shows from the press; the runtime's copy takes its place once it comes back, and the plan as it was where it doesn't
//! go.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{HERE, Workspace, command_id};
use althar_contract::{
    BoardTaskPlan, DeclinePresetOfferPayload, Lane, PlanStep, PlanStepKey, Preset, PresetParts,
    ProjectWorker, RemovePresetPayload, SavePresetPayload, TaskBlocker, TaskCard, TaskEnd,
    TaskPhase, WorksIn, calls,
};
use futures_lite::future::BoxedLocal;
use serde_json::json;

use super::room::ProjectRoom;
use super::runs_on::{ANY, HOME, Placement, PlacementInput, placement_of};
use crate::model::{Scope, State};
use crate::shared::models::Choice;
use crate::shared::models::model_names::ModelNames;
use crate::shared::tasks::{Waiting, open_blockers};
use crate::shared::words::name_of;

/// How often the workers are read again while a plan shows them.
const WORKERS_AGAIN: u64 = 5_000;

/// A plan's choices as its card shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub steps: Vec<PlanStep>,
    pub end: Option<TaskEnd>,
    pub works_in: Option<WorksIn>,
    pub toward: Option<String>,
}

impl Chosen {
    fn of(plan: &BoardTaskPlan) -> Chosen {
        Chosen {
            steps: plan.steps.clone(),
            end: plan.end,
            works_in: plan.works_in,
            toward: plan.toward.clone(),
        }
    }
}

#[derive(Clone)]
struct Held<T> {
    request: u64,
    value: T,
}

/// What the person pressed that the runtime hasn't said yet, by plan.
#[derive(Clone, Default)]
struct Pressed {
    chosen: HashMap<String, Held<Chosen>>,
    /// Where it runs, and when it was chosen: later than the last, so the runtime keeps the latest whatever order they
    /// reach it in.
    places: HashMap<String, (String, f64)>,
    /// A countdown shown held until the press that holds it is done.
    holding: HashMap<String, u64>,
    /// The tasks a plan was let go of waiting for: the task, and the one it waited for.
    let_go: HashSet<(String, String)>,
    /// How many times its start was turned down: its card is another then, which can be started again.
    turned_down: HashMap<String, u32>,
    discarding: HashSet<String>,
}

/// A plan as its card shows it now.
pub struct PlanNow {
    pub chosen: Chosen,
    pub held: bool,
    /// Its place can still change: it counts down, is held, or waits for room on the workspace.
    pub placeable: bool,
    /// `HOME`, `ANY`, or a worker's id.
    pub selected: String,
    pub placement: Option<Placement>,
    /// Its lead runs on a worker.
    pub lead_elsewhere: bool,
    /// How many times its start was turned down.
    pub attempt: u32,
}

struct Inner {
    room: ProjectRoom,
    pressed: State<Pressed>,
    requests: Cell<u64>,
    last_chosen: Cell<f64>,
    workers: Watch<Vec<ProjectWorker>>,
    presets: Watch<Vec<Preset>>,
    workspace: Rc<Workspace>,
    project_id: String,
    shown: Cell<bool>,
    polling: Cell<bool>,
    scope: Scope,
}

/// The plans of a project's coordinator. Clones are the same.
#[derive(Clone)]
pub struct Plans(Rc<Inner>);

/// The person's presets changed: Settings and the project's own list read them again.
fn presets_again(workspace: &Workspace) {
    let reads = workspace.reads();
    for key in reads.keys("presets", None) {
        reads.invalidate(&key, Again::Shown, Lane::Immediate);
    }
}

/// A plan counting down to its start.
pub fn counting(card: &TaskCard, plan: &BoardTaskPlan) -> bool {
    card.phase == TaskPhase::Planned && plan.starts_at.is_some()
}

/// Started, waiting for room among the agents at work on the workspace: a worker can take it now.
pub fn waits_here(card: &TaskCard) -> bool {
    card.plan_waits == Some(true)
        && card
            .queued
            .as_ref()
            .is_some_and(|queued| queued.worker.is_none())
}

impl Plans {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        room: ProjectRoom,
        scope: &Scope,
    ) -> Plans {
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        Plans(Rc::new(Inner {
            workers: workspace
                .reads()
                .watch(&keys::project_workers(project_id), false, told()),
            presets: workspace
                .reads()
                .watch(&keys::presets(project_id), false, told()),
            room,
            pressed: State::new(Pressed::default(), scope),
            requests: Cell::new(0),
            last_chosen: Cell::new(0.),
            workspace,
            project_id: project_id.to_owned(),
            shown: Cell::new(false),
            polling: Cell::new(false),
            scope: scope.clone(),
        }))
    }

    /// While they show, the workers are read again every few seconds: how they stand moves without the workspace saying.
    pub fn set_shown(&self, shown: bool) {
        self.0.shown.set(shown);
        self.0.workers.set_shown(shown);
        self.0.presets.set_shown(shown);
        if !shown || self.0.polling.replace(true) {
            return;
        }
        let (weak, scope) = (Rc::downgrade(&self.0), self.0.scope.clone());
        self.0.scope.detach(async move {
            loop {
                scope.sleep(WORKERS_AGAIN).await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if !inner.shown.get() {
                    inner.polling.set(false);
                    return;
                }
                inner.workspace.reads().refetch(
                    &keys::project_workers(&inner.project_id).key,
                    althar_contract::Lane::Background,
                );
            }
        });
    }

    pub fn room(&self) -> &ProjectRoom {
        &self.0.room
    }

    /// The workspace as the window names it: this computer, or the remote workspace's own name.
    pub fn workspace_title(&self) -> String {
        name_of(&self.0.workspace).title
    }

    /// Whether the window has yet to know what the workspace is called.
    pub fn workspace_unnamed(&self) -> bool {
        self.0.workspace.id != HERE && self.0.workspace.named().is_none()
    }

    /// The presets a plan can start from instead: a review only reviews, and work never becomes one.
    pub fn presets(&self, reviews: bool) -> Vec<Preset> {
        self.0
            .presets
            .data()
            .iter()
            .flat_map(|presets| presets.iter())
            .filter(|one| (one.parts.reviews == Some(true)) == reviews)
            .cloned()
            .collect()
    }

    /// The tasks its card says it waits for: one the person stops waiting for goes at once.
    pub fn waits_for<'a>(&self, card: &'a TaskCard) -> Vec<&'a TaskBlocker> {
        let pressed = self.0.pressed.get();
        open_blockers(Waiting {
            phase: Some(card.phase),
            waits_for: card.waits_for.as_deref(),
        })
        .into_iter()
        .filter(|one| {
            !pressed
                .let_go
                .contains(&(card.task_id.clone(), one.task_id.clone()))
        })
        .collect()
    }

    pub fn discarding(&self, task_id: &str) -> bool {
        self.0.pressed.get().discarding.contains(task_id)
    }

    fn chosen(&self, plan: &BoardTaskPlan) -> Chosen {
        self.0
            .pressed
            .get()
            .chosen
            .get(&plan.id)
            .map_or_else(|| Chosen::of(plan), |held| held.value.clone())
    }

    /// The plan of `card` as it stands, with what the person pressed.
    pub fn now(
        &self,
        card: &TaskCard,
        plan: &BoardTaskPlan,
        names: &ModelNames,
        agent_name: &dyn Fn(&str) -> String,
    ) -> PlanNow {
        let chosen = self.chosen(plan);
        let pressed = self.0.pressed.get();
        let counts = counting(card, plan);
        let held =
            card.phase == TaskPhase::Held || (counts && pressed.holding.contains_key(&plan.id));
        let placeable = card.phase == TaskPhase::Held || counts || waits_here(card);
        let selected = if placeable {
            self.selected(plan)
        } else {
            HOME.to_owned()
        };
        let placement =
            placeable.then(|| self.placement(plan, &chosen, &selected, names, agent_name));
        let runs_on = if placeable {
            selected.as_str()
        } else {
            plan.runs_on.as_deref().unwrap_or(HOME)
        };
        PlanNow {
            held,
            placeable,
            lead_elsewhere: runs_on != HOME,
            selected,
            placement,
            attempt: pressed.turned_down.get(&plan.id).copied().unwrap_or(0),
            chosen,
        }
    }

    /// Where it runs: as pressed, until the plan's copy has it or a later choice.
    fn selected(&self, plan: &BoardTaskPlan) -> String {
        let said = plan.runs_on_chosen_at.as_ref().map_or(-1., |at| at.get());
        self.0
            .pressed
            .get()
            .places
            .get(&plan.id)
            .filter(|(_, at)| said < *at)
            .map(|(place, _)| place.clone())
            .or_else(|| plan.runs_on.clone())
            .unwrap_or_else(|| HOME.to_owned())
    }

    fn placement(
        &self,
        plan: &BoardTaskPlan,
        chosen: &Chosen,
        selected: &str,
        names: &ModelNames,
        agent_name: &dyn Fn(&str) -> String,
    ) -> Placement {
        let failed = self.0.workers.failed().is_some();
        let workers = self.0.workers.data();
        placement_of(PlacementInput {
            confirmed: workers.is_some() && !failed,
            workers: workers.map(|workers| (*workers).clone()),
            failed,
            selected: selected.to_owned(),
            steps: chosen.steps.clone(),
            requirements: plan.worker_requirements.clone(),
            works_in: chosen.works_in,
            workspace: Some(self.workspace_title()),
            agent_name,
            model_name: Some(&|agent: &str, model: &str| {
                names.model(Some(agent), Some(model), None).name
            }),
        })
    }

    fn request(&self) -> u64 {
        let next = self.0.requests.get() + 1;
        self.0.requests.set(next);
        next
    }

    /// Runs `sent` to its end, then `after` with whether it went.
    fn then(&self, sent: BoxedLocal<bool>, after: impl FnOnce(&Plans, bool) + 'static) {
        let plans = self.clone();
        self.0.scope.detach(async move {
            let went = sent.await;
            after(&plans, went);
        });
    }

    /// Shows a plan changed, sends it, and shows the runtime's copy once it is read again.
    fn change(
        &self,
        plan: &BoardTaskPlan,
        next: Chosen,
        works_in: Option<WorksIn>,
        toward: Option<Option<String>>,
        holds: bool,
    ) {
        let request = self.request();
        let id = plan.id.clone();
        let (steps, end) = (json!(next.steps), Some(json!(next.end)));
        self.0.pressed.update(|pressed| {
            if holds {
                pressed.holding.insert(id.clone(), request);
            }
            pressed.chosen.insert(
                id.clone(),
                Held {
                    request,
                    value: next,
                },
            );
        });
        let sent = self.0.room.change_plan(
            &id,
            steps,
            end,
            works_in.map(|works_in| json!(works_in)),
            toward.map(|toward| json!(toward)),
        );
        self.then(sent, move |plans, _| plans.settled(&id, request));
    }

    /// A change's own press is over: what it showed is the runtime's now, or gone.
    fn settled(&self, id: &str, request: u64) {
        self.0.pressed.update(|pressed| {
            if pressed
                .chosen
                .get(id)
                .is_some_and(|held| held.request == request)
            {
                pressed.chosen.remove(id);
            }
            if pressed.holding.get(id) == Some(&request) {
                pressed.holding.remove(id);
            }
        });
    }

    /// Skips the steps named, and no other.
    pub fn skip(&self, plan: &BoardTaskPlan, skipped: impl Fn(PlanStepKey) -> Option<bool>) {
        let mut next = self.chosen(plan);
        for step in &mut next.steps {
            step.skipped = skipped(step.key).unwrap_or(step.skipped);
        }
        self.change(plan, next, None, None, false);
    }

    /// Who does a step, on which model and how hard it thinks.
    pub fn choose(&self, plan: &BoardTaskPlan, key: PlanStepKey, choice: &Choice) {
        let mut next = self.chosen(plan);
        for step in next.steps.iter_mut().filter(|step| step.key == key) {
            step.agent_id = choice.agent_id.clone();
            step.model = choice.model.clone();
            step.effort = Some(choice.effort.clone());
        }
        self.change(plan, next, None, None, false);
    }

    pub fn end(&self, plan: &BoardTaskPlan, end: TaskEnd) {
        let next = Chosen {
            end: Some(end),
            ..self.chosen(plan)
        };
        self.change(plan, next, None, None, false);
    }

    /// Where it works. Somewhere the place chosen can't take it, the runtime stops its countdown as it changes it: shown
    /// so at once (`holds`).
    pub fn work_in(&self, plan: &BoardTaskPlan, works_in: WorksIn, holds: bool) {
        let next = Chosen {
            works_in: Some(works_in),
            ..self.chosen(plan)
        };
        self.change(plan, next, Some(works_in), None, holds);
    }

    /// The branch it goes toward; the default branch is none of its own.
    pub fn toward(&self, plan: &BoardTaskPlan, branch: &str) {
        let toward = (plan.default_branch.as_deref() != Some(branch)).then(|| branch.to_owned());
        let next = Chosen {
            toward: toward.clone(),
            ..self.chosen(plan)
        };
        self.change(plan, next, None, Some(toward), false);
    }

    /// A branch the remote doesn't have, made for it: shown at once as one picked is, and the plan moves to it once the
    /// remote has it.
    pub fn create_branch(&self, plan: &BoardTaskPlan, branch: &str) {
        let Some(repository) = plan.repository_id.clone() else {
            return;
        };
        let request = self.request();
        let id = plan.id.clone();
        let next = Chosen {
            toward: Some(branch.to_owned()),
            ..self.chosen(plan)
        };
        let sent = self.0.room.change_plan_to_new_branch(
            &id,
            json!(next.steps),
            Some(json!(next.end)),
            &repository,
            branch,
        );
        self.0.pressed.update(|pressed| {
            pressed.chosen.insert(
                id.clone(),
                Held {
                    request,
                    value: next,
                },
            );
        });
        self.then(sent, move |plans, _| plans.settled(&id, request));
    }

    pub fn preset(&self, plan: &BoardTaskPlan, preset: &str) {
        let sent = self.0.room.apply_preset(&plan.id, preset);
        self.then(sent, |_, _| {});
    }

    /// Where it runs once it starts. One counting down that the place can't take is held (`holds`). One that waits for
    /// room on the workspace is there already.
    pub fn place(&self, card: &TaskCard, plan: &BoardTaskPlan, place: &str, holds: bool) {
        let id = plan.id.clone();
        if waits_here(card) && place == HOME {
            self.0.pressed.update(|pressed| {
                pressed.places.remove(&id);
            });
            return;
        }
        let request = self.request();
        let now = althar_words::clock::now().as_millisecond() as f64;
        let at = now.max(self.0.last_chosen.get() + 1.);
        self.0.last_chosen.set(at);
        self.0.pressed.update(|pressed| {
            pressed.places.insert(id.clone(), (place.to_owned(), at));
            if holds {
                pressed.holding.insert(id.clone(), request);
            }
        });
        let sent = self
            .0
            .room
            .place_plan(&id, (place != HOME).then_some(place), Some(at));
        self.then(sent, move |plans, went| {
            plans.settled(&id, request);
            // Turned down: as it was, the line saying why.
            if !went {
                plans.0.pressed.update(|pressed| {
                    if pressed.places.get(&id).is_some_and(|(_, was)| *was == at) {
                        pressed.places.remove(&id);
                    }
                });
            }
        });
    }

    /// Whether `place`, or working in `works_in`, is somewhere the plan can't start.
    pub fn problem_at(
        &self,
        plan: &BoardTaskPlan,
        place: Option<&str>,
        works_in: Option<WorksIn>,
        names: &ModelNames,
        agent_name: &dyn Fn(&str) -> String,
    ) -> bool {
        let mut chosen = self.chosen(plan);
        chosen.works_in = works_in.or(chosen.works_in);
        let selected = place.map_or_else(|| self.selected(plan), str::to_owned);
        self.placement(plan, &chosen, &selected, names, agent_name)
            .problem
            .is_some()
    }

    /// Starts it now, where it was placed. The workspace is said by name where a place was chosen, so one chosen before and
    /// still being changed can't take its place; left out where none ever was, as workspaces from before placement read.
    pub fn start(&self, plan: &BoardTaskPlan) {
        let selected = self.selected(plan);
        let chose = plan.runs_on.is_some() || self.0.pressed.get().places.contains_key(&plan.id);
        let worker = if selected != HOME {
            Some(Some(selected.as_str()))
        } else {
            chose.then_some(None)
        };
        let sent = self.0.room.start_plan(&plan.id, worker);
        let id = plan.id.clone();
        self.then(sent, move |plans, went| {
            if !went {
                plans
                    .0
                    .pressed
                    .update(|pressed| *pressed.turned_down.entry(id).or_default() += 1);
            }
        });
    }

    /// Holds its countdown: held from the press.
    pub fn hold(&self, plan: &BoardTaskPlan) {
        let request = self.request();
        let id = plan.id.clone();
        self.0.pressed.update(|pressed| {
            pressed.holding.insert(id.clone(), request);
        });
        let sent = self.0.room.hold_plan(&id);
        self.then(sent, move |plans, _| plans.settled(&id, request));
    }

    /// Stops a command a task's lead left running, which keeps a place the waiting plans wait for.
    pub fn stop_background(&self, thread_id: &str, id: &str) {
        self.0.scope.detach({
            let sent = self.0.room.stop_background(thread_id, id);
            async move {
                sent.await;
            }
        });
    }

    /// Keeps a task's parts as a new preset, by the name given; why it wasn't kept, where it wasn't.
    pub fn keep_preset(
        &self,
        name: &str,
        parts: &PresetParts,
        task_id: &str,
    ) -> impl Future<Output = Result<(), String>> + 'static {
        let kept = (self.0.workspace.calls()).call::<calls::SavePreset>(SavePresetPayload {
            command_id: command_id(),
            name: name.to_owned(),
            parts: Some(parts.clone()),
            task_id: Some(task_id.to_owned()),
            as_new: Some(true),
            ..SavePresetPayload::default()
        });
        let workspace = self.0.workspace.clone();
        async move {
            kept.await.map_err(|failed| failed.words())?;
            presets_again(&workspace);
            Ok(())
        }
    }

    /// Takes back a preset kept from a task's card.
    pub fn remove_preset(&self, id: &str) {
        let gone = (self.0.workspace.calls()).call::<calls::RemovePreset>(RemovePresetPayload {
            command_id: command_id(),
            id: id.to_owned(),
            ..RemovePresetPayload::default()
        });
        let workspace = self.0.workspace.clone();
        self.0.scope.detach(async move {
            if gone.await.is_ok() {
                presets_again(&workspace);
            }
        });
    }

    /// Never offers a task's parts to keep again.
    pub fn decline_preset(&self, task_id: &str) {
        let declined = (self.0.workspace.calls()).call::<calls::DeclinePresetOffer>(
            DeclinePresetOfferPayload {
                command_id: command_id(),
                task_id: task_id.to_owned(),
                ..DeclinePresetOfferPayload::default()
            },
        );
        self.0.scope.detach(async move {
            let _ = declined.await;
        });
    }

    /// Stops a task waiting for another: gone at once, and back with a line where it didn't go.
    pub fn stop_waiting(&self, task_id: &str, on: &str) {
        let pair = (task_id.to_owned(), on.to_owned());
        self.0.pressed.update(|pressed| {
            pressed.let_go.insert(pair.clone());
        });
        let sent = self.0.room.stop_waiting(task_id, on);
        self.then(sent, move |plans, _| {
            plans.0.pressed.update(|pressed| {
                pressed.let_go.remove(&pair);
            });
        });
    }

    pub fn reopen(&self, task_id: &str) {
        let sent = self.0.room.reopen_task(task_id);
        self.then(sent, |_, _| {});
    }

    /// Discards a task that never began: shown so at once, and as it was again where the runtime turns it down.
    pub fn discard(&self, task_id: &str) {
        let id = task_id.to_owned();
        self.0.pressed.update(|pressed| {
            pressed.discarding.insert(id.clone());
        });
        let sent = self.0.room.discard_task(task_id);
        self.then(sent, move |plans, went| {
            if !went {
                plans.0.pressed.update(|pressed| {
                    pressed.discarding.remove(&id);
                });
            }
        });
    }

    /// The worker chosen for it, where it is one: its lead's picker offers what its agents offer there.
    pub fn worker(&self, now: &PlanNow) -> Option<ProjectWorker> {
        if now.selected == HOME || now.selected == ANY {
            return None;
        }
        self.0
            .workers
            .data()?
            .iter()
            .find(|worker| worker.worker_id == now.selected)
            .cloned()
    }
}
