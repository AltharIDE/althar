//! The models a preset's plan takes (packages/runtime/src/agents/models/presetModels.ts): the agent's own id for a model the
//! preset names, and a reviewer where it needs one. The plan's own reviewer stays, whoever named it, whatever its maker;
//! Althar picks one only where the plan has none, or its own can't review: its agent turned off with no other way to its
//! model, or it is the lead's own model. What it picks is one it can start now (signed in, its provider not refusing the
//! sign-in, its agent on), a plan's before one paid per use, another maker's before the lead's, then with room, then the
//! strongest. A swap says why, for the plan's card.

use althar_kit::js;

use crate::agents::accounts::limits::NEARLY_OUT;
use crate::agents::models::names::tail_of;
use crate::agents::models::usable::{Route, UsableModel, intelligence};

/// An agent and a model there, as a step names them; no model is the agent's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPick {
    /// The agent.
    pub agent_id: String,
    /// The model.
    pub model: Option<String>,
}

/// A reviewer, and a line for under its row on the card where the person should know something: where it isn't the one the
/// plan had, that one and why; where it is, but can't start now, what it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerPick {
    /// Who.
    pub pick: ModelPick,
    /// The line.
    pub note: Option<String>,
}

impl From<ModelPick> for ReviewerPick {
    fn from(pick: ModelPick) -> Self {
        Self { pick, note: None }
    }
}

/// What a preset's plan needs of the models Althar can use now.
#[derive(Clone, Copy, Debug, Default)]
pub struct PresetModels<'a> {
    usable: &'a [UsableModel],
    off: &'a [String],
}

/// A model's words without what ids and names write differently: `claude-opus-5-5`, `Claude Opus 5.5` and
/// `anthropic/claude-opus-5.5` are one.
fn squash(words: &str) -> String {
    let words = words.to_lowercase();
    words
        .chars()
        .filter(|one| one.is_ascii_lowercase() || one.is_ascii_digit())
        .collect()
}

/// Whether a model goes by these words: its id on any agent, its name as people know it, or its id in the scores' list.
fn goes_by(model: &UsableModel, words: &str) -> bool {
    let wanted = squash(tail_of(words));
    !wanted.is_empty()
        && (squash(&model.name) == wanted
            || (model.fact.as_ref()).is_some_and(|fact| squash(tail_of(&fact.slug)) == wanted)
            || (model.routes.iter()).any(|route| squash(tail_of(&route.model)) == wanted))
}

/// A way work can start on now. Usable models are signed in already, on agents that are on; a provider that refused its
/// sign-in lately (OpenCode Zen) would stop the step until the person signs in again, so it is no way Althar takes by
/// itself.
fn startable(model: &UsableModel) -> Option<&Route> {
    model
        .routes
        .iter()
        .find(|route| route.refused_provider.is_none())
}

fn pick_of(route: &Route) -> ModelPick {
    ModelPick {
        agent_id: route.agent_id.clone(),
        model: Some(route.model.clone()),
    }
}

impl<'a> PresetModels<'a> {
    /// Those of the models usable now. `off`: the agents the person turned off as a whole. None of their models is usable,
    /// so a preset that names one takes the same model another way where one has it, and a plan's reviewer on one is kept
    /// only that way.
    pub fn new(usable: &'a [UsableModel], off: &'a [String]) -> Self {
        Self { usable, off }
    }

    /// The usable model a pick is: by its agent's own id for it, else by its name, either way written as the list writes
    /// it.
    fn model_of(&self, pick: &ModelPick) -> Option<&'a UsableModel> {
        let model = pick.model.as_deref()?;
        let on = |route: &Route| route.agent_id == pick.agent_id;
        let mut usable = self.usable.iter();
        let own = usable.find(|one| {
            one.routes
                .iter()
                .any(|route| on(route) && route.model == model)
        });
        let named = |one: &&UsableModel| one.routes.iter().any(on) && goes_by(one, model);
        own.or_else(|| self.usable.iter().find(named))
    }

    /// The same model another way than the agent turned off, only one that can start now: none where every other way is
    /// refused.
    fn elsewhere(&self, model: Option<&str>) -> Option<&'a Route> {
        startable(
            self.usable
                .iter()
                .find(|one| goes_by(one, model.unwrap_or_default()))?,
        )
    }

    fn is_off(&self, pick: &ModelPick) -> bool {
        self.off.contains(&pick.agent_id)
    }

    /// A model the preset names, as its agent lists it: `claude-opus-5-5` is the `claude-opus-5` Claude Code offers. Itself
    /// where it isn't listed.
    pub fn named(&self, pick: &ModelPick) -> ModelPick {
        let route = if self.is_off(pick) {
            self.elsewhere(pick.model.as_deref())
        } else {
            let model = self.model_of(pick);
            model.and_then(|one| {
                one.routes
                    .iter()
                    .find(|route| route.agent_id == pick.agent_id)
            })
        };
        route.map_or_else(|| pick.clone(), pick_of)
    }

    /// A model as people know it (Claude Opus 5.5), from what the agents offer; none where none of them offers it.
    pub fn name_of(&self, pick: &ModelPick) -> Option<&'a str> {
        self.model_of(pick).map(|model| model.name.as_str())
    }

    /// The plan's own reviewer as a person knows it, where it doesn't stay.
    fn planned_name(&self, planned: &ModelPick) -> String {
        if let Some(name) = self.name_of(planned) {
            return name.to_owned();
        }
        let Some(model) = planned.model.as_deref() else {
            return format!("{}’s own model", planned.agent_id);
        };
        let known = self.usable.iter().find(|one| goes_by(one, model));
        known.map_or(tail_of(model), |one| &one.name).to_owned()
    }

    /// A reviewer for a lead: the plan's own, same maker or not, unless it is the lead's own model or on an agent the person
    /// turned off with no other way to its model; else one Althar can start now. None where no model but the lead's can be
    /// used.
    pub fn reviewer_for(
        &self,
        lead: &ModelPick,
        planned: Option<&ModelPick>,
    ) -> Option<ReviewerPick> {
        let own = self.model_of(lead);
        let is_own = |model: Option<&UsableModel>| {
            own.zip(model)
                .is_some_and(|(own, model)| std::ptr::eq(own, model))
        };
        let is_lead = |pick: &ModelPick| pick == lead || is_own(self.model_of(pick));
        // Why the plan's own doesn't stay, where it doesn't, for the card.
        let mut instead = None;
        if let Some(planned) = planned {
            if self.is_off(planned) {
                // Its agent turned off: the same model another way, else another reviewer, said so.
                let route = self.elsewhere(planned.model.as_deref()).map(pick_of);
                if let Some(pick) = route.filter(|pick| !is_lead(pick)) {
                    return Some(pick.into());
                }
                let name = self.planned_name(planned);
                instead = Some(format!("Instead of {name}: its agent is off"));
            } else if is_lead(planned) {
                let name = self.planned_name(planned);
                instead = Some(format!("Instead of {name}, which leads it too"));
            } else {
                // Whoever named it, whatever its maker: it stays, as its agent lists it, even where it can't start now (its
                // provider refused the sign-in, or it isn't listed), as the choice is the person's or a lead's. One whose
                // way was refused lately says so on the card, so they can sign in or pick another before it starts.
                let kept = self.model_of(planned);
                let route = kept.and_then(|kept| {
                    let own = kept
                        .routes
                        .iter()
                        .find(|one| one.agent_id == planned.agent_id);
                    own.or_else(|| kept.routes.first())
                });
                let Some(route) = route else {
                    return Some(planned.clone().into());
                };
                let needs = route.refused_provider.as_ref();
                return Some(ReviewerPick {
                    pick: pick_of(route),
                    note: needs.map(|provider| {
                        format!("Needs {provider} signed in again before it can review")
                    }),
                });
            }
        }
        // Althar picks: only a model with a way it can start now, on that way.
        let ways = self.usable.iter().filter(|model| !is_own(Some(model)));
        let mut ways: Vec<_> = ways
            .filter_map(|model| Some((model, startable(model)?)))
            .collect();
        let maker = own.and_then(|own| own.maker.as_ref());
        let apart = |model: &UsableModel| maker.is_none() || model.maker.as_ref() != maker;
        let low = |route: &Route| {
            (route.room.as_ref()).is_some_and(|room| room.left_percent < NEARLY_OUT)
        };
        // A plan's before one paid per use: never spending the person's money where a plan pays.
        let key =
            |(model, route): &(&UsableModel, &Route)| (!route.plan, !apart(model), low(route));
        ways.sort_by(|a, b| {
            key(a)
                .cmp(&key(b))
                .then_with(|| intelligence(b.0).total_cmp(&intelligence(a.0)))
                .then_with(|| js::by_language(&a.0.name, &b.0.name))
        });
        let (_, best) = ways.first()?;
        Some(ReviewerPick {
            pick: pick_of(best),
            note: instead,
        })
    }
}
