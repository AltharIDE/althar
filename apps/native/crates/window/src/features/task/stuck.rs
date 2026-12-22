//! What a step that needs the person offers (the renderer's `features/task/calls/StuckCall.tsx`, `LimitCall.tsx`): only
//! the ways on that fit what went wrong. The lead is told what to do only where its own work went wrong; where Althar, the
//! agent's service or its session failed, the step starts again on its agent, first (ADR-060). The pull request, which
//! Althar opens itself, is tried again or gone on without.

use althar_contract::{
    AccountStatusPaidBy, AgentModels, AgentStatus, HeldForLimit, HomeEventStepResultStep as Step,
    LimitCall, LimitChoice, SignIn, StuckStep, StuckStepWhy as Why,
};
use althar_words::args::{Stuck as StuckArgs, StuckLimit};
use althar_words::words;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::shared::models::agents::can_pick;
use crate::shared::models::catalog::{
    Catalog, Keeping, ModelInfo, StuckStep as Failing, catalog_of, default_pins, hand_on_choice,
    hand_on_models, info_of, via_of, without_model,
};
use crate::shared::models::model_names::ModelNames;
use crate::shared::words::clock;

/// A way on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Tell,
    Retry,
    Again,
    Abandon,
}

/// What puts it right elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    SignIn,
    Install,
    Connect,
    Coordinator,
    Hosts,
}

/// What a card offers, the way to take first, and what puts it right elsewhere, where something does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ways {
    pub ways: &'static [Way],
    pub primary: Way,
    pub fix: Option<Fix>,
}

impl Ways {
    pub fn offers(&self, way: Way) -> bool {
        self.ways.contains(&way)
    }

    const fn fixed(self, fix: Fix) -> Ways {
        Ways {
            fix: Some(fix),
            ..self
        }
    }
}

const fn ways(ways: &'static [Way], primary: Way) -> Ways {
    Ways {
        ways,
        primary,
        fix: None,
    }
}

/// The lead's work went wrong: told what to do instead, first.
const TELL_FIRST: Ways = ways(&[Way::Tell, Way::Retry, Way::Abandon], Way::Tell);
/// Althar, the service or the session failed, not the work: started again, first.
const AGAIN_FIRST: Ways = ways(&[Way::Again, Way::Retry, Way::Abandon], Way::Again);
/// What stops its agent on this computer, or Althar's own push: put right, then tried again.
const AGAIN_ONLY: Ways = ways(&[Way::Again, Way::Abandon], Way::Again);
/// The reviewer's own trouble: another reviewer, first.
const ANOTHER_FIRST: Ways = ways(&[Way::Retry, Way::Again, Way::Abandon], Way::Retry);
/// Long at it, it may simply carry on; or be told, handed on, or stopped.
const CARRY_ON: Ways = ways(
    &[Way::Again, Way::Tell, Way::Retry, Way::Abandon],
    Way::Again,
);

/// The ways on a stuck step's card offers.
pub fn ways_for(stuck: &StuckStep) -> Ways {
    if stuck.step == Step::Publish {
        return match stuck.why {
            Why::NotConnected => AGAIN_ONLY.fixed(Fix::Connect),
            // The host refused its sign-in: trying again before its connection changes can't help.
            Why::PushRefused => AGAIN_ONLY.fixed(Fix::Hosts),
            _ => AGAIN_ONLY,
        };
    }
    let review = stuck.step == Step::Review;
    let by = |lead: Ways, reviewer: Ways| if review { reviewer } else { lead };
    match stuck.why {
        Why::NoReport | Why::Stalled | Why::Looping | Why::Refused => by(TELL_FIRST, ANOTHER_FIRST),
        // Out of rounds with changes no review has seen: reviewed again, or accepted as it is.
        Why::RoundLimit => by(TELL_FIRST, AGAIN_FIRST),
        Why::UsageLimit => ANOTHER_FIRST,
        Why::OverBudget => by(CARRY_ON, ANOTHER_FIRST),
        Why::SignedOut | Why::SignInEnded => AGAIN_FIRST.fixed(Fix::SignIn),
        Why::NotInstalled => by(AGAIN_FIRST, ANOTHER_FIRST).fixed(Fix::Install),
        // The lead stopped to wait for the person's answer: they give it, and it starts again.
        Why::WaitingOnPerson => ways(&[Way::Tell], Way::Tell),
        // Something on this computer stops its agent, which no retry or other model helps (DEV-285).
        Why::LocalCause => AGAIN_ONLY.fixed(Fix::Coordinator),
        Why::SessionEnded
        | Why::FailedToStart
        | Why::Restarted
        | Why::NotConnected
        | Why::Transient
        | Why::PushRefused => AGAIN_FIRST,
    }
}

/// A step's name, as its card says it.
pub fn step_word(step: Step) -> &'static str {
    let steps = &words().app.task.stuck.step;
    match step {
        Step::Implement => steps.implement,
        Step::Review => steps.review,
        Step::Settle => steps.settle,
        Step::Publish => steps.publish,
    }
}

/// A stuck step as its card's sentences read it.
pub fn said_of(stuck: &StuckStep) -> StuckArgs<'_> {
    StuckArgs {
        why: stuck.why.as_str(),
        detail: stuck.detail.as_deref(),
        service: stuck.service.as_deref(),
        round: stuck.round.get(),
        open: stuck.open.get(),
        limit: stuck.limit.as_ref().map(|limit| StuckLimit {
            left: limit.left.map(|left| left.get()),
        }),
        queued: stuck.queued,
        into: stuck.into.as_deref(),
    }
}

/// The models a stuck step can be handed to: those offered at once, the best bet first, among every one it could go to. The
/// one that failed is left out where the failure was its own or its provider's (signed out, out of usage, its service
/// failing); where the agent couldn't start, its models stay, last.
pub struct HandOn {
    pub models: Vec<ModelInfo>,
    pub count: usize,
    /// The model left out, by its key: the one that failed it.
    pub without: Option<String>,
    catalog: Catalog,
}

impl HandOn {
    pub fn of(
        stuck: &StuckStep,
        known: &[AgentModels],
        agents: &[AgentStatus],
        pins: Option<Vec<String>>,
    ) -> Option<HandOn> {
        if stuck.step == Step::Publish {
            return None;
        }
        let pickable: Vec<AgentStatus> = agents
            .iter()
            .filter(|agent| can_pick(agent))
            .cloned()
            .collect();
        let catalog = catalog_of(known, &pickable, Keeping::default());
        let failed = stuck
            .agent_id
            .as_deref()
            .map(|agent| info_of(&catalog, agent, stuck.model.as_deref()));
        let without = failed
            .as_ref()
            .filter(|_| matches!(stuck.why, Why::SignedOut | Why::UsageLimit | Why::Transient));
        let left = without_model(&catalog, without.map(|failed| failed.id.as_str()));
        if left.models.is_empty() {
            return None;
        }
        let pins = pins.unwrap_or_else(|| default_pins(&left));
        let models = hand_on_models(
            &left,
            &pins,
            Failing {
                failed: failed.as_ref(),
                avoid_agent: stuck
                    .agent_id
                    .as_deref()
                    .filter(|_| stuck.why == Why::FailedToStart),
            },
        );
        Some(HandOn {
            models,
            count: left.models.len(),
            without: without.map(|failed| failed.id.clone()),
            catalog: left,
        })
    }

    /// The answer that hands the step to the model picked: on the step's effort where the agent it goes to offers it, else
    /// the person's default for the model.
    pub fn answer(&self, key: &str, stuck: &StuckStep) -> Value {
        let choice = hand_on_choice(
            &self.catalog,
            key,
            stuck.agent_id.as_deref(),
            stuck.effort.as_deref(),
        );
        let mut answer = json!({ "kind": "retry", "agentId": choice.agent_id });
        if let Some(model) = choice.model {
            answer["model"] = json!(model);
        }
        if let Some(effort) = choice.effort {
            answer["effort"] = json!(effort);
        }
        answer
    }
}

/// Whose limit it is: the agent, with the account where it has several, as the thread says it.
pub fn limited_of(agents: &[AgentStatus], agent_name: &str, account_id: Option<&str>) -> String {
    agents
        .iter()
        .filter(|agent| agent.accounts.len() > 1)
        .flat_map(|agent| &agent.accounts)
        .find(|account| Some(account.id.as_str()) == account_id)
        .map_or_else(
            || agent_name.to_owned(),
            |account| words().app.task.limit.account(agent_name, &account.name),
        )
}

/// An account that could take a limited step over, as it stands now.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitOption {
    pub id: String,
    pub model: ModelInfo,
    /// How it is reached, and what is in the way: out of usage until a time, or paid per use.
    pub note: String,
    /// Out of usage: until when.
    pub back: Option<Timestamp>,
    pub choice: LimitChoice,
}

/// The accounts that could take the step over, as they stand now: those signed in.
pub fn limit_options(
    choices: &[LimitChoice],
    agents: &[AgentStatus],
    names: &ModelNames,
    now: Timestamp,
) -> Vec<LimitOption> {
    let text = &words().app.task.limit;
    choices
        .iter()
        .filter_map(|choice| {
            let agent = agents.iter().find(|agent| agent.id == choice.agent_id)?;
            let account = agent
                .accounts
                .iter()
                .find(|account| account.id == choice.account_id)?;
            if account.sign_in == SignIn::SignedOut {
                return None;
            }
            let named = (agent.accounts.len() > 1).then_some(account.name.as_str());
            let model = names.model(Some(&choice.agent_id), choice.model.as_deref(), named);
            let out = account.out_until.as_deref().and_then(|until| {
                let at: Timestamp = until.parse().ok()?;
                (at > now).then_some((until, at))
            });
            let way = model
                .via
                .clone()
                .unwrap_or_else(|| via_of(&agent.name, named));
            let more = match out {
                Some((until, _)) => Some(text.out(&clock(until, now))),
                None => {
                    (account.paid_by == AccountStatusPaidBy::Key).then(|| text.per_use.to_owned())
                }
            };
            Some(LimitOption {
                id: format!("{}:{}", choice.agent_id, choice.account_id),
                model,
                note: std::iter::once(way)
                    .chain(more)
                    .collect::<Vec<_>>()
                    .join(" · "),
                back: out.map(|(_, at)| at),
                choice: choice.clone(),
            })
        })
        .collect()
}

/// Who could take over a held step: those its hold kept, or, where it kept none, every account of every agent but the one
/// out, on its own model.
pub fn held_limit(waits: &HeldForLimit, agents: &[AgentStatus]) -> LimitCall {
    let choices = waits.choices.clone().unwrap_or_else(|| {
        agents
            .iter()
            .flat_map(|agent| agent.accounts.iter().map(move |account| (agent, account)))
            .filter(|(agent, account)| match &waits.account_id {
                Some(out) => &account.id != out,
                None => agent.id != waits.agent_id,
            })
            .map(|(agent, account)| LimitChoice {
                agent_id: agent.id.clone(),
                account_id: account.id.clone(),
                ..LimitChoice::default()
            })
            .collect()
    });
    LimitCall {
        account_id: waits.account_id.clone(),
        choices,
        left: waits.left,
        resets_at: Some(waits.until.clone()),
        ..LimitCall::default()
    }
}

/// The answer that hands a limited step to the account picked.
pub fn handed_to(choice: &LimitChoice) -> Value {
    let mut answer = json!({
        "kind": "retry", "agentId": choice.agent_id, "accountId": choice.account_id,
    });
    if let Some(model) = &choice.model {
        answer["model"] = json!(model);
    }
    answer
}
