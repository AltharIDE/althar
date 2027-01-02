//! An automation's definition as the kit's card draws it (the renderer's `AutomationCardOf.tsx`): its schedule in the When
//! menu, its lead and reviewer in the window's model picker, what it ends in, and its limits in words. Each change the
//! person makes is the whole definition again, as ChangeAutomation takes it, so one on a schedule a newer workspace has,
//! which this window doesn't know, isn't changed here: it would send another in its place. Where it can't be changed, each
//! row says its value; where the coordinator changed it, what it was, struck through. One that runs as something happens is
//! a task each time, or, on what happens to a pull request, a review of that one: picking an event on the default branch or
//! an issue makes a review a task. What was set under one start (a time of the person's own, an event with its filters) is
//! there again when they come back to it, for as long as the card is open.

use std::rc::Rc;

use althar_contract::{
    AgentModels, AgentStatus, AutomationDefinition, AutomationStep, AutomationWork,
    HeardAutomationDefinition,
};
use althar_kit::css::El;
use althar_kit::primitives::SelectOption;
use althar_kit_coordinator::{
    AutomationCard, AutomationCardProps, AutomationChoice, AutomationChoiceAsks, AutomationFilter,
    AutomationLabel, AutomationLimit, AutomationMatch, AutomationOnly, AutomationReview,
    AutomationRole, AutomationStage, AutomationStart, AutomationTime,
};
use althar_words::words;
use gpui_kit::{AnyElement, IntoElement as _, SharedString};
use jiff::ZonedDateTime;

use super::schedule::{
    FILTER_MATCHES, FILTERS_MOST, Filter, LABEL_MATCHES, Left, When, field_name, known_definition,
    match_name, reads_as_pattern, when_starts,
};
use super::words::{
    changed_limit_words, ends_for, ends_value_of, ends_words, first_work, next_said, next_words,
    same_step, task, work_of, work_on,
};
use crate::shared::models::Choice;
use crate::shared::models::browser::Browsing;
use crate::shared::models::model_names::ModelNames;
use crate::shared::models::view::{OnChoice, model_choice};
use crate::state::Saved;

/// The whole definition, changed.
pub type OnDefinition = Rc<dyn Fn(AutomationDefinition)>;

/// Part of when it runs is half written on its card, and what is told of it.
pub type OnUnfinished = Rc<dyn Fn(bool)>;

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
    /// What each change is marked against, struck through: what the person last approved, or what the coordinator changed it
    /// from.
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
    /// The prompt last given it, where that didn't go through.
    pub prompt_unsent: Option<String>,
    pub busy: bool,
    /// The whole definition, changed. Without it, or on a schedule this window doesn't know, nothing on the card can be.
    pub on_change: Option<OnDefinition>,
    /// Its prompt can be edited, with Edit and Done, or as it is written.
    pub edits_prompt: bool,
    /// It was asked to run while when it runs was half written: each part says what it lacks.
    pub when_asked: bool,
    pub on_unfinished: Option<OnUnfinished>,
    pub left: Left,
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
        self.on_with(when, &self.known.work);
    }

    /// On another schedule, doing `work` where its new one can.
    fn on_with(&self, when: &When, work: &AutomationWork) {
        let Some(schedule) = when.schedule() else {
            return;
        };
        self.make(|next| {
            next.work = work_on(when, work);
            next.schedule = schedule;
        });
    }

    /// On another start: where it was left, or its first choice.
    fn start(&self, start: &str, now: &When, left: &Left) {
        let work = &self.known.work;
        let was = left.borrow().get(start).cloned();
        left.borrow_mut()
            .insert(now.start(), (now.clone(), work.clone()));
        let Some((when, did)) = was else {
            return self.on(&When::first_of(start));
        };
        // A review only became a task because this start can't have one: back where it can, it is a review again.
        let review = matches!(did, AutomationWork::Review(_)) && *work == first_work();
        self.on_with(&when, if review { &did } else { work });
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
        (step, hard): (&AutomationStep, bool),
        put: fn(&mut AutomationDefinition, AutomationStep),
    ) -> AnyElement {
        let Some(edit) = self.edit.clone() else {
            let names = ModelNames::new(Some(&self.known), Some(&self.agents));
            return El::new()
                .tag("span")
                .text(said_of(&names, step, hard))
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
        let reviewer_now = reviewer_of(work);
        let reviewer_was = was.and_then(|was| reviewer_of(&was.work));
        // How hard each thinks is said where a change moved it.
        let lead_hard = was.is_some_and(|was| effort_moved(&definition.lead, Some(&was.lead)));
        let review_hard =
            was.is_some() && reviewer_now.is_some_and(|now| effort_moved(now, reviewer_was));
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
                    .filter(|_| !same_step(reviewer_was, reviewer_now))
                    .map(|_| match reviewer_was {
                        None => words().app.projects.automation_card.no_reviewer.into(),
                        Some(step) => said_of(&names, step, review_hard),
                    }),
            }),
        };
        let props = AutomationCardProps {
            name: definition.name.clone().into(),
            name_was: was
                .filter(|was| was.name != definition.name)
                .map(|was| was.name.clone().into()),
            project: self.project.to_owned().into(),
            prompt: definition.prompt.clone().into(),
            prompt_was: was
                .filter(|was| was.prompt != definition.prompt)
                .map(|was| was.prompt.clone().into()),
            stage: self.stage,
            holds: self.holds,
            writing: self.writing,
            prompt_missing: self.prompt_missing,
            prompt_unsent: self.prompt_unsent.clone().map(Into::into),
            // In the conversation, where it isn't always drawn.
            memory: (self.stage == AutomationStage::Proposed)
                .then(|| format!("automation:{}", self.id).into()),
            when: when_starts(&when)
                .into_iter()
                .map(|start| AutomationStart {
                    value: start.value.into(),
                    label: start.label.into(),
                    choices: (start.choices.into_iter())
                        .map(|one| AutomationChoice {
                            value: one.value.into(),
                            label: one.label.into(),
                            asks: one.asks.then_some(AutomationChoiceAsks::Label),
                            ..AutomationChoice::default()
                        })
                        .collect(),
                    timed: start.timed,
                })
                .collect(),
            when_value: when.value().into(),
            when_words: when.words().into(),
            when_asked: self.when_asked,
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
            label: (edit.as_ref().and(when.label())).map(|label| AutomationLabel {
                compare: label.compare.into(),
                value: label.value.clone().into(),
            }),
            label_matches: LABEL_MATCHES.map(match_of).to_vec(),
            only: (edit.as_ref())
                .filter(|_| when.comes_in())
                .map(|_| only_of(&when)),
            lead_was: was
                .filter(|was| !same_step(Some(&was.lead), Some(&definition.lead)))
                .map(|was| said_of(&names, &was.lead, lead_hard)),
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
                (AutomationRole::Review, Some(step)) => picker.draw(
                    "reviewer",
                    &pick.owner,
                    (step, review_hard),
                    |next, step| with_reviewer(next, Some(step)),
                ),
                _ => picker.draw("lead", &pick.owner, (&lead, lead_hard), |next, step| {
                    next.lead = step;
                }),
            }
        })
        .limits(
            changed_limit_words(definition, was.unwrap_or(definition))
                .into_iter()
                .map(|(name, said, was)| AutomationLimit {
                    name: name.into(),
                    said: said.into(),
                    was: was.map(Into::into),
                }),
        );
        if let Some(tell) = self.on_unfinished {
            card = card.on_unfinished(move |now, _, _| tell(now));
        }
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
        let (picks, times, labels, ends) = (edit.clone(), edit.clone(), edit.clone(), edit.clone());
        let (starts, only, left) = (edit.clone(), edit, self.left);
        let (from, narrows, now) = (when.clone(), when.clone(), when.clone());
        card.wrong(wrong_of)
            .on_start_change(move |start, _, _| starts.start(&start, &from, &left))
            .on_only_change(move |filters, _, _| {
                let filters: Vec<Filter> = (filters.iter())
                    .filter_map(|one| Filter::read(&one.field, &one.compare, &one.value))
                    .collect();
                only.on(&narrows.clone().narrowed(&filters));
            })
            .on_when_change(move |value, _, _| picks.on(&When::chosen(&value, &when)))
            .on_time_change(move |time, _, _| times.on(&When::weekly(&time.days, &time.at)))
            .on_label_change(move |label, _, _| {
                let labelled = When::labelled(&label.compare, &label.value);
                labels.on(&labelled.narrowed(now.only()));
            })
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

/// Whether how hard one thinks isn't what it was.
fn effort_moved(now: &AutomationStep, was: Option<&AutomationStep>) -> bool {
    let effort = |step: &AutomationStep| step.effort.clone().flatten();
    effort(now) != was.and_then(effort)
}

/// Who does a run's work, and how hard it thinks where a change moved that (`hard`).
fn said_of(names: &ModelNames, step: &AutomationStep, hard: bool) -> SharedString {
    let name = name_of(names, step);
    if !hard {
        return name;
    }
    let t = &words().app.projects.automation_card;
    let Some(effort) = step.effort.clone().flatten() else {
        return t.own_effort(&name).into();
    };
    let named = names.effort(Some(&step.agent_id), step.model.as_deref(), Some(&effort));
    t.at_effort(&name, &named.unwrap_or(effort)).into()
}

fn match_of(compare: &'static str) -> AutomationMatch {
    let t = &words().app.projects.automation_words;
    AutomationMatch {
        value: compare.into(),
        label: match_name(compare).into(),
        pattern: (compare == "matches").then(|| t.pattern.into()),
    }
}

/// What narrows the event it runs on, and what one can be.
fn only_of(when: &When) -> AutomationOnly {
    AutomationOnly {
        filters: (when.only().iter())
            .map(|filter| AutomationFilter {
                field: filter.field.into(),
                compare: filter.compare.into(),
                value: filter.value.clone().into(),
            })
            .collect(),
        fields: (when.fields().iter())
            .map(|field| SelectOption {
                value: (*field).into(),
                label: field_name(field).into(),
                disabled: false,
            })
            .collect(),
        matches: FILTER_MATCHES.map(match_of).to_vec(),
        most: FILTERS_MOST,
    }
}

/// Why what a filter or a label is compared with won't do: a pattern that doesn't read as one.
fn wrong_of(compared: &AutomationLabel) -> Option<SharedString> {
    let wrong = compared.compare == "matches" && !reads_as_pattern(compared.value.trim());
    wrong.then(|| words().app.projects.automation_words.bad_pattern.into())
}
