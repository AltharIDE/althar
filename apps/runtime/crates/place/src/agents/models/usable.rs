//! The models the coordinator can give work to (ADR-015; packages/runtime/src/agents/models/usableModels.ts): every model of
//! every agent that is signed in and not out of usage, but the agents the person turned off and the models they switched off,
//! each once, however many agents offer it. An agent is only a route to a model: a step names the model, and Althar takes it
//! the best way, on a plan with room before one nearly out, and a plan before a key. Each way says how much room its plan
//! has, as last read, so the coordinator can pick with that in mind. An agent marked out is read again before it is left
//! out, as the person may have reset it since, and a fresh reading with room ends the out state.

use std::collections::HashMap;

use althar_agents::registry::PaidBy;
use althar_agents::sign_in::SignInStatus;
use althar_kit::js;
use althar_record::Lane;
use althar_rt_store::ActError;

use super::facts::{ModelFact, fact_for};
use super::maker::{maker_of, model_key};
use super::missed::{missed_by, missed_reports, missed_words};
use super::names::{is_agent_default, known_model_name};
use super::offered::{Effort, takes_work};
use crate::agents::accounts::limits::words::{Face, Now, room_words};
use crate::agents::accounts::limits::{
    Limits, NEARLY_OUT, Pick, Room, named, on_plan_provider, through,
};
use crate::agents::accounts::usage::PlanUsage;

/// One way to a model: the agent that runs it, its id for it there, whether a plan pays, and how hard it can think there.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// The agent.
    pub agent_id: String,
    /// Its name.
    pub agent_name: String,
    /// The model's id there.
    pub model: String,
    /// A plan pays for it.
    pub plan: bool,
    /// Its efforts there, in the agent's ids and names; empty where it has no such choice, or it isn't known.
    pub efforts: Vec<Effort>,
    /// The effort it starts at by itself, the person's default aside; none where it isn't known.
    pub effort: Option<String>,
    /// The person's default effort for it there.
    pub default_effort: Option<String>,
    /// How much room the plan it runs on has for it, its tightest window as last read; none where none is read, or it is a
    /// key.
    pub room: Option<Room>,
    /// Where the agent reaches it through a provider whose sign-in refused work lately (OpenCode Go): that provider, as the
    /// agent names it. The same model through another provider the person is signed in to is the way to take instead.
    pub refused_provider: Option<String>,
    /// How many steps it ended without its report this way in the last week, once reminded.
    pub missed: i64,
}

impl Route {
    fn is_nearly_out(&self) -> bool {
        let room = self.room.as_ref();
        room.is_some_and(|room| room.left_percent < NEARLY_OUT)
    }
}

/// A model work can be given to now.
#[derive(Clone, Debug, PartialEq)]
pub struct UsableModel {
    /// As people know it: Claude Sonnet 5.5, GPT-6 Astra.
    pub name: String,
    /// Who makes it, where known: Anthropic, OpenAI.
    pub maker: Option<String>,
    /// What is known of it.
    pub fact: Option<ModelFact>,
    /// The ways to it, the best first; never empty.
    pub routes: Vec<Route>,
}

/// The models usable now, by maker, the highest scoring first in each.
pub async fn usable_models(
    limits: &Limits,
    plan_usage: &PlanUsage,
    project_id: Option<&str>,
) -> Result<Vec<UsableModel>, ActError> {
    let parts = limits.parts();
    let base = limits.base();
    let catalog = parts.models.catalog().await?;
    let facts = parts.facts.all();
    let now = base.clock().now_millis();
    let missed = base.reads.run(Lane::Interactive, move |connection| {
        missed_reports(connection, now)
    });
    let missed = missed.await.unwrap_or_default();
    let mut found: Vec<(String, UsableModel)> = Vec::new();
    // Per account, the providers within its agent that refused work lately, by id: read once for all its models.
    let mut refusing: HashMap<String, HashMap<String, String>> = HashMap::new();
    for agent in base.agents.all() {
        // Turned off as a whole, it is no way to any model: not asked whether it is signed in or has room either.
        let offered = catalog.iter().find(|one| one.agent_id == agent.id);
        let Some(offered) = offered.filter(|one| !one.off) else {
            continue;
        };
        if !limits.is_installed(&agent).await
            || parts.sign_ins.of(&agent.id, false).await == SignInStatus::SignedOut
        {
            continue;
        }
        // A healthy sibling keeps the agent usable, but must not hide an account reset since it ran out. Only marked accounts
        // are asked again; healthy ones keep their last reading.
        let accounts = parts.accounts.of(&agent.id).await.unwrap_or_default();
        let marks = limits.marks(&accounts).await.unwrap_or_default();
        let marked = accounts
            .iter()
            .zip(marks)
            .filter(|(_, marks)| marks.out.is_some());
        let marked: Vec<_> = marked.map(|(account, _)| account.id.clone()).collect();
        if !marked.is_empty()
            && let Err(error) = plan_usage.refresh(&marked, false).await
        {
            tracing::debug!(%error, agent = agent.id, "couldn't read its usage again");
        }
        if matches!(limits.out(&agent.id, project_id).await, Ok(Some(_))) {
            continue;
        }
        for model in &offered.models {
            if is_agent_default(&model.name) || !takes_work(Some(offered), Some(&model.id)) {
                continue;
            }
            let name = known_model_name(named(&agent), model.named());
            // A model's own window (Opus's weekly) counts beside the plan's, by its id or its name.
            let called = format!("{} {name}", model.id);
            // The account work on it would start on, of those the project allows: none signed in, and the agent is no way to
            // it there.
            let starts = limits.pick(Pick {
                agent_id: &agent.id,
                model: Some(&called),
                project_id,
                ..Pick::default()
            });
            let Ok(starts) = starts.await else {
                continue;
            };
            let check = parts.sign_ins.account(&starts, false).await;
            if check.status == SignInStatus::SignedOut {
                continue;
            }
            // An agent with a sign-in for each provider it reaches (OpenCode): this model may go through one that refused it
            // lately.
            let through = through(&agent, &model.id);
            // A plan pays where that account is on one, not just any signed in, or where the model goes through a provider
            // that is one (OpenCode Go).
            let plan = check.paid_by == Some(PaidBy::Plan) || on_plan_provider(&agent, through);
            let room = if plan {
                limits.room(&starts.id, Some(&called)).await?
            } else {
                None
            };
            if through.is_some() && !refusing.contains_key(&starts.id) {
                let rows = limits.providers(&starts, &check).await.into_iter();
                let rows = rows.filter(|row| row.refused_at.is_some());
                let rows = rows.map(|row| (row.id, row.name)).collect();
                refusing.insert(starts.id.clone(), rows);
            }
            let refused = refusing.get(&starts.id);
            let refused = through.and_then(|through| refused?.get(through).cloned());
            let fact = fact_for(&facts, named(&agent), model.named());
            let key = model_key(fact, named(&agent), model.named());
            let default = offered
                .defaults
                .iter()
                .find(|(chosen, _)| *chosen == model.id);
            let route = Route {
                agent_id: agent.id.clone(),
                agent_name: agent.name.clone(),
                model: model.id.clone(),
                plan,
                efforts: model.efforts.clone(),
                effort: model.effort.clone(),
                default_effort: default.map(|(_, effort)| effort.clone()),
                room,
                refused_provider: refused,
                missed: missed_by(&missed, &agent.id, Some(&model.id)),
            };
            match found.iter_mut().find(|(one, _)| *one == key) {
                Some((_, model)) => model.routes.push(route),
                None => found.push((
                    key,
                    UsableModel {
                        name,
                        maker: maker_of(fact, Some(&agent), Some(model.named())),
                        fact: fact.cloned(),
                        routes: vec![route],
                    },
                )),
            }
        }
    }
    let mut usable: Vec<_> = found.into_iter().map(|(_, model)| model).collect();
    for model in &mut usable {
        best_first(&mut model.routes);
    }
    // Those of no known maker after every maker's.
    usable.sort_by(|a, b| {
        let maker = |one: &UsableModel| one.maker.clone().unwrap_or_default();
        (a.maker.is_none().cmp(&b.maker.is_none()))
            .then_with(|| js::by_language(&maker(a), &maker(b)))
            .then_with(|| intelligence(b).total_cmp(&intelligence(a)))
            .then_with(|| js::by_language(&a.name, &b.name))
    });
    Ok(usable)
}

/// How a model scores, one without a score after every one that has it.
pub(super) fn intelligence(model: &UsableModel) -> f64 {
    let known = model.fact.as_ref().and_then(|fact| fact.intelligence);
    known.unwrap_or(-1.0)
}

/// The ways to a model, the best first: a provider that refused its sign-in last, then a plan with room before one nearly
/// out, a plan before a key; else in the agents' order.
pub fn best_first(routes: &mut [Route]) {
    routes.sort_by_key(|one| {
        (
            one.refused_provider.is_some(),
            !one.plan,
            one.is_nearly_out(),
        )
    });
}

fn score(value: Option<f64>) -> String {
    value.map_or_else(|| "unknown".to_owned(), |value| value.to_string())
}

/// Dollars and cents, as JavaScript's `toFixed(2)` writes them: half a cent goes up.
fn dollars(amount: f64) -> String {
    let eighths = amount * 8.0;
    // Only an odd eighth lies exactly between two cents in binary; anything else rounds the same everywhere.
    if eighths.fract() == 0.0 && eighths % 2.0 == 1.0 {
        return format!("{:.2}", amount + 0.001);
    }
    format!("{amount:.2}")
}

/// A model's efforts the way it goes, as the coordinator reads them: the ids a step's effort takes, the one it starts at by
/// itself, and the person's default where they set one it offers.
fn effort_words(route: Option<&Route>) -> String {
    let Some(route) = route.filter(|route| !route.efforts.is_empty()) else {
        return "no effort to set".to_owned();
    };
    let default = route.default_effort.as_ref();
    let preferred = default.filter(|id| route.efforts.iter().any(|level| level.id == **id));
    let starts = [
        route.effort.as_ref().map(|own| format!("its own: {own}")),
        preferred.map(|preferred| format!("the person's default: {preferred}")),
    ];
    let starts: Vec<_> = starts.into_iter().flatten().collect();
    let ids: Vec<_> = route
        .efforts
        .iter()
        .map(|level| level.id.as_str())
        .collect();
    let starts = if starts.is_empty() {
        String::new()
    } else {
        format!(" ({})", starts.join("; "))
    };
    format!("effort {}{starts}", ids.join(", "))
}

/// What names a model, as the coordinator plans.
pub const COORDINATORS_USE: &str = "propose_plan's lead and review and start_task's lead";

/// The models as the coordinator reads them, at a time that says whether a reset is today: by maker, each with its scores,
/// how it is paid for, and its efforts. `used` says what names one, as `COORDINATORS_USE`, or for a task's lead making its
/// task a change.
pub fn describe_models(usable: &[UsableModel], now: i64, face: &Face, used: &str) -> String {
    if usable.is_empty() {
        return "No model can be used now: no agent is signed in, every one is out of usage, or the person turned them all off.".to_owned();
    }
    let mut lines = vec![
        format!(
            "The models you can give work to now, by who makes them. Name one as it is written here, for {used}, and, where you set one, an effort it lists. Without an effort, a step starts at the person's default for its model, or else at the model's own. The scores are Artificial Analysis's indices, higher is better: intelligence, coding, agentic."
        ),
        format!(
            "Where a plan's usage is read, each says how much of its tightest limit is left and until when. A step on a plan with under {NEARLY_OUT}% left goes elsewhere or waits, as the project's rule for usage limits says, so give work to one with room where you can."
        ),
    ];
    if usable
        .iter()
        .any(|model| model.routes.iter().any(|route| route.missed > 0))
    {
        lines.push("Where a model ended steps without their report this week, even once reminded, it says how many: Althar handed each to another model, or it needed the person. Give work to another where one fits as well.".to_owned());
    }
    let mut maker: Option<&Option<String>> = None;
    for model in usable {
        if maker != Some(&model.maker) {
            maker = Some(&model.maker);
            lines.push(String::new());
            lines.push(model.maker.as_deref().unwrap_or("Others").to_owned());
        }
        let fact = model.fact.as_ref();
        let scores = fact.map_or_else(
            || "no scores known".to_owned(),
            |fact| {
                let [intelligence, coding, agentic] =
                    [fact.intelligence, fact.coding, fact.agentic].map(score);
                format!("intelligence {intelligence}, coding {coding}, agentic {agentic}")
            },
        );
        let best = model.routes.first();
        let paid = match best.filter(|best| best.plan) {
            Some(best) => match &best.room {
                None => "on a plan".to_owned(),
                Some(room) => {
                    let nearly = if best.is_nearly_out() {
                        "nearly out, "
                    } else {
                        ""
                    };
                    format!(
                        "on a plan, {nearly}{}",
                        room_words(room, Now { at: now, face })
                    )
                }
            },
            None => match fact.and_then(|fact| fact.price) {
                None => "per use".to_owned(),
                Some(price) => {
                    let [into, out] = [price.input, price.output].map(dollars);
                    format!("per use, ${into} in and ${out} out per million tokens")
                }
            },
        };
        // Only through a provider that refused its sign-in: the person has to sign in to it again before work on this goes
        // through.
        let sign_in = best.and_then(|best| best.refused_provider.as_ref());
        let sign_in = sign_in.map_or_else(String::new, |provider| {
            format!("; needs {provider} signed in again first")
        });
        // A way to it that keeps ending steps without their report is one to give work to only where nothing else does.
        let missing = model
            .routes
            .iter()
            .filter(|route| route.missed > 0)
            .map(|route| {
                let by = if model.routes.len() > 1 {
                    format!("through {}, ", route.agent_name)
                } else {
                    String::new()
                };
                format!("; {by}{}", missed_words(route.missed))
            });
        let missing: String = missing.collect();
        let efforts = effort_words(best);
        lines.push(format!(
            "- {}: {scores}; {paid}; {efforts}{sign_in}{missing}",
            model.name
        ));
    }
    lines.join("\n")
}

/// The way to the model a plan names: as list_models writes it, or by an agent's own id for it; on the agent named, where
/// it is one of the ways. None where no usable model goes by that name.
pub fn route_to<'a>(
    usable: &'a [UsableModel],
    asked: &str,
    agent_id: Option<&str>,
) -> Option<&'a Route> {
    let wanted = js::trim(asked).to_lowercase();
    let on = |route: &Route| agent_id.is_none_or(|agent| route.agent_id == agent);
    let model = usable.iter().find(|one| {
        one.name.to_lowercase() == wanted
            || one
                .fact
                .as_ref()
                .is_some_and(|fact| fact.slug.to_lowercase() == wanted)
            || (one.routes.iter()).any(|route| route.model.to_lowercase() == wanted && on(route))
    })?;
    let named = model
        .routes
        .iter()
        .find(|route| Some(route.agent_id.as_str()) == agent_id);
    named.or_else(|| model.routes.first())
}

#[cfg(test)]
mod tests {
    use super::dollars;

    #[test]
    fn half_a_cent_goes_up_as_javascript_has_it() {
        let written = [0.125, 0.375, 2.625, 1.005, 0.075, 3.0, 15.0].map(dollars);
        assert_eq!(
            written,
            ["0.13", "0.38", "2.63", "1.00", "0.07", "3.00", "15.00"]
        );
    }
}
