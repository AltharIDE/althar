//! Who does a task, changed from wherever it shows (the renderer's `features/team/Team.tsx`): the same plan the
//! coordinator's card changes, through the same commands, until it begins; after, until it is settled, its lead from its
//! next turn and its reviewer until its review round starts, from the next round during one, and once a review of it ran
//! to its end or it merged, for what ships next. A review that was skipped, or never planned, can be added at any time.
//!
//! kit: coordinator/TeamDialog, drawn by `view`, with a row's menu up next.

pub mod offer;
#[cfg(feature = "views")]
pub mod view;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::{
    AgentStatus, BoardTask, BoardTaskPlan, BoardTaskReviewerChange, PlanStep, PlanStepKey, TaskEnd,
    TaskKind, TaskPhase, calls,
};
use althar_words::words;
use serde_json::json;

use crate::features::project::card::step_label;
use crate::model::{Scope, State, Task};
use crate::shared::conversation::model::command;
use crate::shared::models::Choice;
use crate::shared::models::model_names::ModelNames;

/// A task's team was asked for, from its card or its row: the project's front opens it.
pub struct ChangesTeam {
    pub task_id: String,
}

/// What changing its team does where a task stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// A plan held or on its countdown, which can start now too.
    Starts,
    /// Started, its first step waiting for a free agent with nothing begun, which only changes.
    Waits,
    /// At work or after, which changes its lead from its next turn and its reviewer while its review allows.
    Begun,
}

/// What changing its team does; none where it can't change: a task settled or abandoned, or with no plan.
pub fn team_change_of(task: &BoardTask) -> Option<How> {
    task.plan.as_ref()?;
    match task.phase {
        TaskPhase::Planned | TaskPhase::Held => Some(How::Starts),
        _ if task.plan_waits == Some(true) && task.queued.is_some() => Some(How::Waits),
        TaskPhase::Drafting | TaskPhase::Settled => None,
        _ => Some(How::Begun),
    }
}

/// Whether nothing of its plan has begun: its row offers to abandon it, asking without the work it would lose.
pub fn yet_to_begin(task: &BoardTask) -> bool {
    team_change_of(task).is_some_and(|change| change != How::Begun)
}

/// Whether its plan can be held, as its card does: on its countdown, or started with its first step still waiting for a
/// free agent or, Local, its checkout, nothing of it begun.
pub fn can_hold(task: &BoardTask) -> bool {
    task.plan.is_some() && (task.phase == TaskPhase::Planned || task.holdable == Some(true))
}

fn small(plan: &BoardTaskPlan) -> bool {
    plan.preset.as_deref() == Some("Small change")
}

/// Whether its team changes with it held: a plan on its countdown, or a small change started with its first step still
/// waiting.
fn holds_for(task: &BoardTask) -> bool {
    task.plan.as_ref().is_some_and(|plan| {
        task.phase == TaskPhase::Planned || (small(plan) && task.holdable == Some(true))
    })
}

/// Whether its hold took: the task may have begun between the board's reading and the hold reaching the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    /// It needs none.
    None,
    Asked,
    Held,
    Lost,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    Save,
    Start,
}

/// What the person changed of a step: what someone else changed meanwhile stays.
#[derive(Clone, Debug, Default)]
struct Edit {
    choice: Option<Choice>,
    skipped: Option<bool>,
}

struct Editing {
    implement: Option<Edit>,
    review: Option<Edit>,
    end: Option<TaskEnd>,
    busy: Option<Busy>,
    hold: Hold,
    /// Saved, or to start, once the hold answered.
    waiting: Option<Going>,
    error: Option<String>,
    closed: bool,
    /// The steps the person changed, once saved.
    saved: Vec<PlanStep>,
}

impl Editing {
    fn edit(&mut self, key: PlanStepKey) -> &mut Edit {
        let edit = if key == PlanStepKey::Review {
            &mut self.review
        } else {
            &mut self.implement
        };
        edit.get_or_insert_with(Edit::default)
    }

    fn of(&self, key: PlanStepKey) -> Option<&Edit> {
        if key == PlanStepKey::Review {
            self.review.as_ref()
        } else {
            self.implement.as_ref()
        }
    }
}

/// What a press of Save or Start sends, as it stood at the press.
#[derive(Clone)]
struct Going {
    task_id: String,
    plan_id: String,
    begun: bool,
    /// Every step, and those the person changed.
    steps: Vec<PlanStep>,
    changed: Vec<PlanStep>,
    end: Option<TaskEnd>,
    start: bool,
}

/// A step as the dialog shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct StepShown {
    pub step: PlanStep,
    pub label: &'static str,
    /// When a change of it takes effect, or why it was planned so.
    pub why: Option<String>,
}

/// The dialog as it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamShown {
    pub title: String,
    pub steps: Vec<StepShown>,
    /// How the work ends, where the person picks it: not where the repository's host isn't connected, nor once begun.
    pub end: Option<TaskEnd>,
    pub saves: bool,
    pub starts: bool,
    pub busy: Option<Busy>,
    pub error: Option<String>,
    /// Why its team can no longer change.
    pub settled: Option<&'static str>,
}

/// A task's team being changed: each step's agent and how the work ends, kept until the person saves. One on its
/// countdown is held as this opens, so it doesn't start with the team it had while the person changes it.
#[derive(Clone)]
pub struct ChangeTeam {
    inner: Rc<Inner>,
}

struct Inner {
    workspace: Rc<Workspace>,
    /// The task as it opened: what shows once it can no longer change.
    first: BoardTask,
    first_plan: BoardTaskPlan,
    /// Only the lead changes here: a small change's review, after its merge, is changed from its Review stop.
    lead_only: bool,
    editing: State<Editing>,
    holding: RefCell<Option<Task>>,
    /// Itself, while what the person saved waits for the hold: it goes whether or not the screen stays.
    saving: RefCell<Option<ChangeTeam>>,
}

impl ChangeTeam {
    /// The team of `task`; none where it has no plan to change.
    /// The same with `lead_only`: only its lead changes, its review read when it does by another choice, and not shown.
    pub fn open(
        workspace: &Rc<Workspace>,
        task: &BoardTask,
        lead_only: bool,
        scope: &Scope,
    ) -> Option<ChangeTeam> {
        let plan = task.plan.clone()?;
        let holds = holds_for(task);
        let team = ChangeTeam {
            inner: Rc::new(Inner {
                workspace: workspace.clone(),
                first: task.clone(),
                lead_only,
                editing: State::new(
                    Editing {
                        implement: None,
                        review: None,
                        end: None,
                        busy: None,
                        hold: if holds { Hold::Asked } else { Hold::None },
                        waiting: None,
                        error: None,
                        closed: false,
                        saved: Vec::new(),
                    },
                    scope,
                ),
                holding: RefCell::default(),
                saving: RefCell::default(),
                first_plan: plan.clone(),
            }),
        };
        if holds {
            team.hold(&plan.id);
        }
        Some(team)
    }

    /// Its countdown stops while its team is changed, and a small change's wait with it: held, it starts when the person
    /// says. Where the hold finds it begun already, its team changes as a running task's does.
    fn hold(&self, plan_id: &str) {
        let Ok(payload) = command::<calls::HoldPlan>(json!({ "planId": plan_id })) else {
            return;
        };
        let call = self
            .inner
            .workspace
            .calls()
            .clone()
            .call::<calls::HoldPlan>(payload);
        let team = Rc::downgrade(&self.inner);
        let holding = self.inner.editing.scope().spawn(async move {
            let went = call.await;
            let Some(inner) = team.upgrade() else { return };
            let team = ChangeTeam { inner };
            let _saving = team.inner.saving.borrow_mut().take();
            let waiting = team.inner.editing.update(|editing| {
                editing.hold = match &went {
                    Ok(false) => Hold::Lost,
                    Ok(true) => Hold::Held,
                    Err(_) => Hold::Failed,
                };
                if let Err(failed) = &went {
                    editing.error = Some(failed.words());
                    editing.busy = None;
                    editing.waiting = None;
                }
                editing.waiting.take()
            });
            if let Some(going) = waiting {
                team.go(going);
            }
        });
        *self.inner.holding.borrow_mut() = Some(holding);
    }

    pub fn task_id(&self) -> &str {
        &self.inner.first.task_id
    }

    /// Saved, or closed by the person: it is drawn no more.
    pub fn closed(&self) -> bool {
        self.inner.editing.read(|editing| editing.closed)
    }

    /// The steps the person changed, once saved: where the task is shown, its team reads them at once.
    pub fn saved(&self) -> Vec<PlanStep> {
        self.inner.editing.read(|editing| editing.saved.clone())
    }

    pub fn close(&self) {
        self.inner.editing.update(|editing| editing.closed = true);
    }

    /// Puts an agent on a step, back on it where it was skipped.
    pub fn choose(&self, key: PlanStepKey, choice: Choice) {
        self.inner.editing.update(|editing| {
            *editing.edit(key) = Edit {
                choice: Some(choice),
                skipped: Some(false),
            };
        });
    }

    /// Takes the review off, or adds it.
    pub fn skip(&self, skipped: bool) {
        self.inner
            .editing
            .update(|editing| editing.edit(PlanStepKey::Review).skipped = Some(skipped));
    }

    pub fn end(&self, end: TaskEnd) {
        self.inner.editing.update(|editing| editing.end = Some(end));
    }

    /// The task as it is now, where its team can still change; else as it opened.
    fn now<'a>(&'a self, task: Option<&'a BoardTask>) -> (&'a BoardTask, &'a BoardTaskPlan) {
        let now = task.unwrap_or(&self.inner.first);
        (now, now.plan.as_ref().unwrap_or(&self.inner.first_plan))
    }

    /// What saving does now; none where its team can no longer change.
    fn how(&self, task: Option<&BoardTask>) -> Option<How> {
        let read = team_change_of(task?)?;
        let hold = self.inner.editing.read(|editing| editing.hold);
        if hold == Hold::Lost {
            return Some(How::Begun);
        }
        // What this holds, or is holding, is a held plan, though the board still reads it as at work: a small change
        // waiting for a place, which the board calls begun. Found begun by the hold, it only changes.
        let held = read == How::Waits
            || (read == How::Begun && task.is_some_and(|task| task.holdable == Some(true)));
        Some(if self.held_here() && held {
            How::Starts
        } else {
            read
        })
    }

    fn held_here(&self) -> bool {
        holds_for(&self.inner.first)
            && self.inner.editing.read(|editing| editing.hold) != Hold::Lost
    }

    /// It changes as a running task's does, until it is merged or settled.
    fn begun(&self, task: Option<&BoardTask>) -> bool {
        self.how(task) == Some(How::Begun)
            || (team_change_of(&self.inner.first) == Some(How::Begun) && !self.held_here())
    }

    fn lead_only(&self, plan: &BoardTaskPlan) -> bool {
        self.inner.lead_only || (small(plan) && plan.review_after_merge == Some(true))
    }

    /// Its steps with what the person changed laid on them. A plan made with no review has no review step: a change that
    /// can still have one has it here, off, for the person to add.
    fn steps(&self, task: Option<&BoardTask>, agents: &[AgentStatus]) -> Vec<PlanStep> {
        let (now, plan) = self.now(task);
        let mut steps = plan.steps.clone();
        let lead = steps
            .iter()
            .find(|step| step.key == PlanStepKey::Implement)
            .map(|step| step.agent_id.clone());
        let addable = self.begun(task)
            && !self.lead_only(plan)
            && now.kind == TaskKind::Change
            && now.reviewing.is_none()
            && !steps.iter().any(|step| step.key == PlanStepKey::Review);
        if let Some(lead) = lead.filter(|_| addable) {
            steps.push(PlanStep {
                key: PlanStepKey::Review,
                agent_id: agents
                    .iter()
                    .map(|one| &one.id)
                    .find(|id| **id != lead)
                    .unwrap_or(&lead)
                    .clone(),
                model: None,
                effort: None,
                skipped: true,
                extra: Default::default(),
            });
        }
        self.inner.editing.read(|editing| {
            for step in &mut steps {
                let Some(edit) = editing.of(step.key) else {
                    continue;
                };
                if let Some(choice) = &edit.choice {
                    step.agent_id = choice.agent_id.clone();
                    step.model = choice.model.clone();
                    step.effort = Some(choice.effort.clone());
                }
                if let Some(skipped) = edit.skipped {
                    step.skipped = skipped;
                }
            }
        });
        steps
    }

    /// The dialog, for the task as its board reads it now: none once its team can't change, when it says so rather than
    /// going with what the person picked.
    pub fn shown(&self, task: Option<&BoardTask>, agents: &[AgentStatus]) -> TeamShown {
        let task = task.filter(|task| team_change_of(task).is_some());
        let text = &words().app.task.team;
        let (now, plan) = self.now(task);
        let (how, begun, lead_only) = (self.how(task), self.begun(task), self.lead_only(plan));
        let merged = now
            .change
            .as_ref()
            .is_some_and(|change| change.state.as_str() == "merged");
        let open = now
            .change
            .as_ref()
            .is_some_and(|change| change.state.as_str() == "open");
        // Its review was skipped or never planned: adding one now reads the change as it stands.
        let unreviewed = plan
            .steps
            .iter()
            .find(|step| step.key == PlanStepKey::Review)
            .is_none_or(|step| step.skipped);
        let reviews = now.reviewing.is_some();
        let why = |step: &PlanStep| -> Option<String> {
            let lead = step.key == PlanStepKey::Implement;
            if !begun {
                return plan.reason.clone().filter(|_| lead);
            }
            if lead {
                Some(text.next_turn.to_owned())
            } else if now.reviewer_change == Some(BoardTaskReviewerChange::NextRound) {
                Some(text.next_round.to_owned())
            } else if now.reviewer_change == Some(BoardTaskReviewerChange::NextShip) || merged {
                Some(text.next_ship.to_owned())
            } else {
                (!step.skipped && unreviewed && open).then(|| text.reads_now.to_owned())
            }
        };
        let steps = self
            .steps(task, agents)
            .into_iter()
            // A review its task has, or a change that can still have one; a plain task or a review shows only what it has.
            .filter(|step| {
                step.key != PlanStepKey::Review
                    || (!lead_only
                        && (!begun
                            || (!reviews && (!step.skipped || now.kind == TaskKind::Change))))
            })
            .map(|step| StepShown {
                label: step_label(step.key, reviews),
                why: why(&step),
                step,
            })
            .collect();
        let gone = how.is_none();
        self.inner.editing.read(|editing| {
            let said = gone && editing.busy.is_none();
            TeamShown {
                title: now.title.clone(),
                steps,
                end: plan
                    .end
                    .filter(|_| !begun)
                    .map(|end| editing.end.unwrap_or(end)),
                saves: !said,
                starts: how == Some(How::Starts) || editing.busy == Some(Busy::Start),
                busy: editing.busy,
                error: editing.error.clone().filter(|_| !said),
                settled: said.then_some(if begun { text.settled } else { text.begun }),
            }
        })
    }

    /// Saves it, and starts it too where the person says so. Once a press, until it answers.
    pub fn save(&self, start: bool, task: Option<&BoardTask>, agents: &[AgentStatus]) {
        if self.inner.editing.read(|editing| editing.busy.is_some()) {
            return;
        }
        let task = task.filter(|task| team_change_of(task).is_some());
        let (now, plan) = self.now(task);
        let steps = self.steps(task, agents);
        let going = Going {
            task_id: now.task_id.clone(),
            plan_id: plan.id.clone(),
            begun: self.begun(task),
            // A live session may have moved since this opened: only the steps the person touched are a new choice.
            changed: self.inner.editing.read(|editing| {
                steps
                    .iter()
                    .filter(|step| editing.of(step.key).is_some())
                    .cloned()
                    .collect()
            }),
            steps,
            end: self.inner.editing.read(|editing| editing.end).or(plan.end),
            start,
        };
        // Its hold must answer before a start can run.
        let waits = self.inner.editing.update(|editing| {
            editing.busy = Some(if start { Busy::Start } else { Busy::Save });
            editing.error = None;
            let waits = editing.hold == Hold::Asked;
            editing.waiting = waits.then(|| going.clone());
            waits
        });
        if waits {
            *self.inner.saving.borrow_mut() = Some(self.clone());
        } else {
            self.go(going);
        }
    }

    fn go(&self, going: Going) {
        let hold = self.inner.editing.read(|editing| editing.hold);
        let changed = going.changed.clone();
        let api = self.inner.workspace.calls().clone();
        let team = self.clone();
        // It goes whether or not the screen stays.
        self.inner.editing.scope().detach(async move {
            let went = async {
                if going.begun || hold == Hold::Lost {
                    if !going.changed.is_empty() {
                        api.call::<calls::ChangeTeam>(command::<calls::ChangeTeam>(
                            json!({ "taskId": going.task_id, "steps": going.changed }),
                        )?)
                        .await?;
                    }
                    return Ok(());
                }
                api.call::<calls::ChangePlan>(command::<calls::ChangePlan>(
                    json!({ "planId": going.plan_id, "steps": going.steps, "end": going.end }),
                )?)
                .await?;
                if going.start {
                    api.call::<calls::StartPlan>(command::<calls::StartPlan>(
                        json!({ "planId": going.plan_id }),
                    )?)
                    .await?;
                }
                Ok::<(), althar_client::Failed>(())
            }
            .await;
            team.inner.editing.update(|editing| match went {
                Ok(()) => {
                    editing.closed = true;
                    editing.saved = changed;
                }
                Err(failed) => {
                    editing.error = Some(failed.words());
                    editing.busy = None;
                }
            });
        });
    }
}

/// A task's team, opened from wherever its card or row is ([`ChangeTeam`] by the task's id): at once, reading while the
/// board reads, and why where the board no longer has the task to change. It becomes the team once it has the task, and
/// stays once it has.
pub struct TeamOf {
    task_id: String,
    team: RefCell<Option<ChangeTeam>>,
}

/// What a task's team shows as.
pub enum TeamStands {
    Team(ChangeTeam),
    /// Not the team yet: the task's title, where it is known, and what is said in its place.
    Not {
        title: String,
        said: &'static str,
    },
    /// The board couldn't be read, and why.
    Unread(String),
}

impl TeamOf {
    pub fn new(task_id: &str) -> TeamOf {
        TeamOf {
            task_id: task_id.to_owned(),
            team: RefCell::default(),
        }
    }

    pub fn task_id(&self) -> &str {
        &self.task_id
    }

    /// Saved, or closed by the person.
    pub fn closed(&self) -> bool {
        self.team.borrow().as_ref().is_some_and(ChangeTeam::closed)
    }

    /// As its board reads the task now: `tasks` is none until it is read, and `error` why it can't be.
    pub fn stands(
        &self,
        workspace: &Rc<Workspace>,
        tasks: Option<&[BoardTask]>,
        error: Option<String>,
        scope: &Scope,
    ) -> TeamStands {
        let found = tasks.and_then(|all| all.iter().find(|one| one.task_id == self.task_id));
        let mut team = self.team.borrow_mut();
        if team.is_none() {
            *team = found
                .filter(|task| team_change_of(task).is_some())
                .and_then(|task| ChangeTeam::open(workspace, task, false, scope));
        }
        if let Some(team) = team.as_ref() {
            return TeamStands::Team(team.clone());
        }
        let t = &words().app.task.team;
        match (tasks, error) {
            (None, Some(error)) => TeamStands::Unread(error),
            (None, None) => TeamStands::Not {
                title: String::new(),
                said: t.reading,
            },
            (Some(_), _) => TeamStands::Not {
                title: found.map(|task| task.title.clone()).unwrap_or_default(),
                said: match found.map(|task| task.phase) {
                    Some(TaskPhase::Settled) => t.settled,
                    _ => t.begun,
                },
            },
        }
    }
}

/// A plan's team in a line, at the head of a row's menu: Opus 5.5 · High, GPT-6.1 Sol reviews.
pub fn team_line(plan: &BoardTaskPlan, names: &ModelNames) -> Option<String> {
    let t = &words().app.task.team;
    let step = |key| plan.steps.iter().find(|step| step.key == key);
    let named = |step: &PlanStep| {
        names
            .model(Some(&step.agent_id), step.model.as_deref(), None)
            .name
    };
    let lead = step(PlanStepKey::Implement)?;
    let effort = lead.effort.as_ref().and_then(Option::as_deref);
    let effort = names.effort(Some(&lead.agent_id), lead.model.as_deref(), effort);
    let lead = match effort {
        Some(effort) => format!("{} · {effort}", named(lead)),
        None => named(lead),
    };
    let review = step(PlanStepKey::Review).map(|review| {
        if review.skipped {
            t.no_review.to_owned()
        } else {
            t.reviews(&named(review))
        }
    });
    Some(t.team(&lead, review.as_deref()))
}
