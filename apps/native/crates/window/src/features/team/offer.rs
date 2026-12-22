//! A review a lead or the coordinator offered a task as its work turned real with none (the renderer's
//! `features/team/ReviewOfferOf.tsx`): Add puts that reviewer on, through the same change its team's dialog makes, and
//! where the work is up its review starts; No thanks turns it down for good. Nothing is added unasked. While the offer
//! stands, as the task's card has it, its line has its buttons; once answered, what came of it, from the press, held until
//! the card says so, and back with its buttons, saying why, where it didn't go through.

use std::collections::HashMap;
use std::rc::Rc;

use althar_client::{Failed, Workspace};
use althar_contract::rpc::Call;
use althar_contract::{BoardTask, PlanStep, PlanStepKey, calls};
use serde_json::json;

use crate::data::boards::task_of;
use crate::model::{Scope, State};
use crate::shared::conversation::model::command;

/// Who reviews it, by agent and model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewer {
    pub agent_id: String,
    pub model: Option<String>,
}

impl Reviewer {
    fn of(step: &PlanStep) -> Reviewer {
        Reviewer {
            agent_id: step.agent_id.clone(),
            model: step.model.clone(),
        }
    }
}

/// How an offer stands in the thread.
#[derive(Clone, Debug, PartialEq)]
pub enum OfferStands {
    /// Not answered: who would review it, and why the last answer didn't go through.
    Open {
        step: PlanStep,
        error: Option<String>,
    },
    /// Answered: who reviews it, or nobody.
    Answered(Option<Reviewer>),
}

#[derive(Clone, Default)]
struct Pressed {
    /// The offer as it stood when it was answered, and who then reviews it.
    answered: Option<(PlanStep, Option<Reviewer>)>,
    error: Option<String>,
}

/// The reviews one thread's lines offer, each by its item.
pub struct ReviewOffers {
    workspace: Rc<Workspace>,
    scope: Scope,
    pressed: State<HashMap<String, Pressed>>,
}

impl ReviewOffers {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> ReviewOffers {
        ReviewOffers {
            workspace,
            pressed: State::new(HashMap::new(), scope),
            scope: scope.clone(),
        }
    }

    /// The task as the store has its card.
    pub fn task(&self, task_id: &str) -> Option<BoardTask> {
        let synced = self.workspace.synced();
        let cards = synced
            .store()
            .screens()
            .cards_by_id(&[task_id.to_owned()])
            .read(&synced.snapshot());
        cards.first()?.as_ref().and_then(task_of)
    }

    /// How the offer `id` made for `task` stands; none where the task has no plan to put a reviewer on.
    pub fn stands(&self, id: &str, task: &BoardTask) -> Option<OfferStands> {
        let plan = task.plan.as_ref()?;
        let Some(standing) = &task.review_offer else {
            // Answered, or no longer the task's to take: who reviews it now, where someone does.
            let review = plan
                .steps
                .iter()
                .find(|step| step.key == PlanStepKey::Review && !step.skipped);
            return Some(OfferStands::Answered(review.map(Reviewer::of)));
        };
        let pressed = self.pressed.read(|all| all.get(id).cloned());
        let Pressed { answered, error } = pressed.unwrap_or_default();
        Some(match answered.filter(|(offer, _)| offer == standing) {
            Some((_, who)) => OfferStands::Answered(who),
            None => OfferStands::Open {
                step: standing.clone(),
                error,
            },
        })
    }

    /// Puts the reviewer offered on the task.
    pub fn add(&self, id: &str, task_id: &str, step: &PlanStep) {
        let asked = command::<calls::ChangeTeam>(json!({ "taskId": task_id, "steps": [step] }));
        self.answer::<calls::ChangeTeam>(id, step, Some(Reviewer::of(step)), asked);
    }

    /// Turns the offer down, for good.
    pub fn decline(&self, id: &str, task_id: &str, step: &PlanStep) {
        let asked = command::<calls::DeclineReview>(json!({ "taskId": task_id }));
        self.answer::<calls::DeclineReview>(id, step, None, asked);
    }

    fn answer<C: Call + 'static>(
        &self,
        id: &str,
        step: &PlanStep,
        who: Option<Reviewer>,
        asked: Result<C::Payload, Failed>,
    ) where
        C::Payload: 'static,
        C::Success: 'static,
    {
        let pressed = Pressed {
            answered: Some((step.clone(), who)),
            error: None,
        };
        self.pressed
            .update(|all| all.insert(id.to_owned(), pressed));
        let (calls, state, id) = (
            self.workspace.calls().clone(),
            self.pressed.clone(),
            id.to_owned(),
        );
        self.scope.detach(async move {
            let went = async { calls.call::<C>(asked?).await }.await;
            if let Err(failed) = went {
                let back = Pressed {
                    answered: None,
                    error: Some(failed.words()),
                };
                state.update(|all| all.insert(id, back));
            }
        });
    }
}
