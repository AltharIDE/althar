//! An automation's definition as the kit's card draws it (the renderer's `AutomationCardOf.tsx`): its schedule in the When
//! menu, its lead and reviewer in the window's model picker, what it ends in, and its limits in words. Each change the
//! person makes is the whole definition again, as ChangeAutomation takes it, so one on a schedule a newer workspace has,
//! which this window doesn't know, isn't changed here: it would send another in its place. Where it can't be changed, each
//! row says its value; where the coordinator changed it, what it was, struck through. One that runs as something happens is
//! a task each time, or, on what happens to a pull request, a review of that one: picking an event on the default branch or
//! an issue makes a review a task, and Labelled asks for its label in place.

use std::rc::Rc;

use althar_contract::{
    AgentModels, AgentStatus, AutomationDefinition, AutomationStep, AutomationWork,
    HeardAutomationDefinition,
};
use althar_kit::css::El;
use althar_kit_coordinator::{
    AutomationCard, AutomationCardProps, AutomationChoice, AutomationChoiceAsks, AutomationReview,
    AutomationRole, AutomationStage, AutomationTime,
};
use althar_words::words;
use gpui_kit::{AnyElement, IntoElement as _, SharedString};
use jiff::ZonedDateTime;

use super::schedule::{When, known_definition, when_choices};
use super::words::{
    ends_for, ends_value_of, ends_words, limit_words, next_said, next_words, same_step, task,
    work_of, work_on,
};
use crate::shared::models::Choice;
use crate::shared::models::browser::Browsing;
use crate::shared::models::model_names::ModelNames;
use crate::shared::models::view::{OnChoice, model_choice};
use crate::state::Saved;

/// The whole definition, changed.
pub type OnDefinition = Rc<dyn Fn(AutomationDefinition)>;

/// The reviewer a run gets once one is added: another agent than its lead's, else its lead's, each on its own model.
pub fn reviewer_for(lead: &AutomationStep, agents: &[AgentStatus]) -> AutomationStep {
    AutomationStep {
        agent_id: agents
            .iter()
            .find(|agent| agent.id != lead.agent_id)
            .map_or_else(|| lead.agent_id.clone(), |agent| agent.id.clone()),
        model: None,
        effort: Some(None),
        extra: Default::default(),
    }
}

/// What the pickers offer, and the names they go by.
pub struct Offers<'a> {
    pub known: &'a [AgentModels],
    pub agents: &'a [AgentStatus],
    pub saved: &'a Saved,
    /// Every model, behind each picker: the screen draws it over itself.
    pub browsing: &'a Browsing,
}

/// An automation as its card shows it.
pub struct CardOf<'a> {
    pub id: SharedString,
    pub definition: &'a HeardAutomationDefinition,
    /// What the coordinator changed it from.
    pub was: Option<&'a HeardAutomationDefinition>,
    pub project: &'a str,
    /// When it runs next, as the runtime says.
    pub next_at: Option<&'a str>,
    /// Where the runtime hasn't said when it runs next, work it out from its schedule: for one not turned on yet.
    pub from_schedule: bool,
    pub offers: Offers<'a>,
    pub stage: AutomationStage,
    /// Changed, and still on: the change holds from its next run.
    pub holds: bool,
    /// A new one, being written.
    pub writing: bool,
    /// Asked to be made with no prompt: said under it.
    pub prompt_missing: bool,
    pub busy: bool,
    /// The whole definition, changed. Without it, or on a schedule this window doesn't know, nothing on the card can be.
    pub on_change: Option<OnDefinition>,
    /// Its prompt can be edited, with Edit and Done, or as it is written.
    pub edits_prompt: bool,
}

/// What each change is made from, and where it goes.
#[derive(Clone)]
struct Edit {
    known: Rc<AutomationDefinition>,
    change: OnDefinition,
}

impl Edit {
    fn make(&self, change: impl FnOnce(&mut AutomationDefinition)) {
        let mut next = (*self.known).clone();
        change(&mut next);
        (self.change)(next);
    }

    /// On another schedule: a review its new one can't be becomes a task.
    fn on(&self, when: &When) {
        let Some(schedule) = when.schedule() else {
            return;
        };
        self.make(|next| {
            next.work = work_on(when, &next.work);
            next.schedule = schedule;
        });
    }
}

fn choice_of(step: &AutomationStep) -> Choice {
    Choice {
        agent_id: step.agent_id.clone(),
        model: step.model.clone(),
        effort: step.effort.clone().flatten(),
    }
}

fn step_of(choice: Choice) -> AutomationStep {
    AutomationStep {
        agent_id: choice.agent_id,
        model: choice.model,
        effort: Some(choice.effort),
        extra: Default::default(),
    }
}

fn reviewer_of(work: &AutomationWork) -> Option<&AutomationStep> {
    match work {
        AutomationWork::Task(task) => task.review.as_ref(),
        AutomationWork::Review(_) => None,
    }
}

fn with_reviewer(next: &mut AutomationDefinition, reviewer: Option<AutomationStep>) {
    if let AutomationWork::Task(on) = &next.work {
        next.work = task(reviewer, on.end);
    }
}

/// The picker of one step, or, where it can't be changed, its model by name.
struct Picker {
    id: SharedString,
    known: Vec<AgentModels>,
    agents: Vec<AgentStatus>,
    saved: Saved,
    browsing: Browsing,
    edit: Option<Edit>,
}

impl Picker {
    fn draw(
        &self,
        part: &str,
        owner: &str,
        step: &AutomationStep,
        put: fn(&mut AutomationDefinition, AutomationStep),
    ) -> AnyElement {
        let Some(edit) = self.edit.clone() else {
            let names = ModelNames::new(Some(&self.known), Some(&self.agents));
            return El::new()
                .tag("span")
                .text(name_of(&names, step))
                .into_any_element();
        };
        let value = choice_of(step);
        let chosen: OnChoice =
            Rc::new(move |choice, _, _| edit.make(|next| put(next, step_of(choice))));
        let picker = model_choice(
            SharedString::from(format!("{}-{part}", self.id)),
            owner,
            &self.known,
            &self.agents,
            &value,
            &self.saved,
            chosen.clone(),
        );
        (self.browsing)
            .offer(picker, &self.known, &self.agents, &value, chosen)
            .in_a_row(None)
            .into_any_element()
    }
}

impl CardOf<'_> {
    pub fn draw(self) -> AutomationCard {
        let definition = self.definition;
        let (when, work) = (When::from(&definition.schedule), &definition.work);
        let now = ZonedDateTime::now();
        let names = ModelNames::new(Some(self.offers.known), Some(self.offers.agents));
        let edit = known_definition(definition)
            .zip(self.on_change.clone())
            .map(|(known, change)| Edit {
                known: Rc::new(known),
                change,
            });
        let was = self.was;
        let next = match self.next_at {
            Some(at) => Some(next_said(at, &now)),
            None if self.from_schedule => when.next(&now).map(|at| next_words(&at, &now)),
            None => None,
        };
        let review = match work {
            AutomationWork::Review(_) => None,
            AutomationWork::Task(on) => Some(AutomationReview {
                on: on.review.is_some(),
                was: was
                    .filter(|was| {
                        matches!(was.work, AutomationWork::Task(_))
                            && !same_step(reviewer_of(&was.work), on.review.as_ref())
                    })
                    .map(|was| match reviewer_of(&was.work) {
                        None => words().app.projects.automation_card.no_reviewer.into(),
                        Some(step) => name_of(&names, step),
                    }),
            }),
        };
        let props = AutomationCardProps {
            name: definition.name.clone().into(),
            project: self.project.to_owned().into(),
            prompt: definition.prompt.clone().into(),
            stage: self.stage,
            holds: self.holds,
            writing: self.writing,
            prompt_missing: self.prompt_missing,
            when: when_choices(&when)
                .into_iter()
                .map(|one| AutomationChoice {
                    value: one.value.into(),
                    label: one.label.into(),
                    group: one.group.map(Into::into),
                    asks: one.asks.then_some(AutomationChoiceAsks::Label),
                    ..AutomationChoice::default()
                })
                .collect(),
            when_value: when.value().into(),
            next: next.map(Into::into),
            when_was: was
                .map(|was| When::from(&was.schedule))
                .filter(|was| !was.same(&when))
                .map(|was| was.words().into()),
            time: edit.as_ref().map(|_| {
                let (days, at) = when.time();
                AutomationTime {
                    days,
                    at: at.into(),
                }
            }),
            label: Some(when.label().to_owned().into()),
            lead_was: was
                .filter(|was| !same_step(Some(&was.lead), Some(&definition.lead)))
                .map(|was| name_of(&names, &was.lead)),
            review,
            ends: ends_for(&when)
                .into_iter()
                .map(|(value, label)| AutomationChoice {
                    value: value.into(),
                    label: label.into(),
                    ..AutomationChoice::default()
                })
                .collect(),
            ends_value: ends_value_of(work).into(),
            ends_was: was
                .filter(|was| ends_value_of(&was.work) != ends_value_of(work))
                .map(|was| ends_words(&was.work, &When::from(&was.schedule)).into()),
            busy: self.busy,
        };
        let picker = Picker {
            id: self.id.clone(),
            known: self.offers.known.to_vec(),
            agents: self.offers.agents.to_vec(),
            saved: self.offers.saved.clone(),
            browsing: self.offers.browsing.clone(),
            edit: edit.clone(),
        };
        let (lead, reviewer) = (definition.lead.clone(), reviewer_of(work).cloned());
        let mut card = AutomationCard::new(self.id.clone(), props, move |pick, _, _| {
            match (pick.role, &reviewer) {
                (AutomationRole::Review, Some(step)) => {
                    picker.draw("reviewer", &pick.owner, step, |next, step| {
                        with_reviewer(next, Some(step))
                    })
                }
                _ => picker.draw("lead", &pick.owner, &lead, |next, step| next.lead = step),
            }
        })
        .limits(
            limit_words(definition)
                .into_iter()
                .map(|(name, said)| (name.into(), El::new().text(said).into_any_element())),
        );
        let Some(edit) = edit else {
            return card;
        };
        if matches!(work, AutomationWork::Task(_)) {
            let (adds, skips) = (edit.clone(), edit.clone());
            let reviewer = reviewer_for(&definition.lead, self.offers.agents);
            card = card
                .on_add_reviewer(move |_, _| {
                    adds.make(|next| with_reviewer(next, Some(reviewer.clone())));
                })
                .on_skip_reviewer(move |_, _| skips.make(|next| with_reviewer(next, None)));
        }
        if self.edits_prompt {
            let edit = edit.clone();
            card = card.on_prompt_change(move |prompt, _, _| {
                edit.make(|next| next.prompt = prompt.to_string());
            });
        }
        let (picks, times, labels, ends) = (edit.clone(), edit.clone(), edit.clone(), edit);
        card.on_when_change(move |value, _, _| picks.on(&When::chosen(&value, &when)))
            .on_time_change(move |time, _, _| times.on(&When::weekly(&time.days, &time.at)))
            .on_label_change(move |_, label, _, _| labels.on(&When::labelled(&label)))
            .on_ends_change(move |value, _, _| {
                ends.make(|next| next.work = work_of(&value, &next.work));
            })
    }
}

fn name_of(names: &ModelNames, step: &AutomationStep) -> SharedString {
    names
        .model(Some(&step.agent_id), step.model.as_deref(), None)
        .name
        .into()
}
