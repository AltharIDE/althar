//! What an agent's settings say it offers (packages/runtime/src/agents/models/models.ts): a select in the `model` category,
//! and one in `thought_level` for the model the session is on, since each model has levels of its own, and some none. And
//! what an agent's accounts offer together, as one list.

use std::collections::HashMap;
use std::time::Duration;

use althar_agents::connection::{ConfigOption, Session};
use althar_agents::dates::{date_parse, iso};
use althar_agents::registry::Agent;
use althar_kit::clock::SharedClock;
use althar_wire::generated as wire;
use serde_json::Value;

use super::names::{Named, is_agent_default};
use crate::agents::installs::downloads::within;

/// How long putting an agent on each of its models in turn may take: Claude Code takes over a second a model.
const WALK_WITHIN: Duration = Duration::from_secs(40);
/// How long putting it back on the one it started on may.
const BACK_WITHIN: Duration = Duration::from_secs(5);

/// How hard a model can be asked to think.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effort {
    /// The agent's id for it.
    pub id: String,
    /// The agent's name for it.
    pub name: String,
}

/// A model an agent offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedModel {
    /// The agent's id for it.
    pub id: String,
    /// The agent's name for it.
    pub name: String,
    /// What the agent says of it.
    pub description: Option<String>,
    /// How hard it can be asked to think, in the agent's order; empty where it has no such choice, or it isn't known.
    pub efforts: Vec<Effort>,
    /// The effort a session on it starts at, the person's default aside; none where it isn't known.
    pub effort: Option<String>,
}

impl OfferedModel {
    /// It, as names and facts are found by.
    pub fn named(&self) -> Named<'_> {
        Named {
            id: &self.id,
            name: &self.name,
        }
    }
}

/// What an agent's settings say it offers, and what it is on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    /// Its models.
    pub models: Vec<OfferedModel>,
    /// The model it is on.
    pub model: Option<String>,
    /// The effort.
    pub effort: Option<String>,
    /// It takes images in a message, as it said when last asked or started; none until it has said.
    pub images: Option<bool>,
}

/// An agent's models, as the person's accounts have them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentModels {
    /// The agent.
    pub agent_id: String,
    /// Its models.
    pub models: Vec<OfferedModel>,
    /// The model it is on, as last seen: its own default, or what it was last set to.
    pub model: Option<String>,
    /// The effort, as last seen.
    pub effort: Option<String>,
    /// The person's default effort for each model they set one for: the model, then the effort.
    pub defaults: Vec<(String, String)>,
    /// The models the person switched off, by id (ADR-015).
    pub blocked: Vec<String>,
    /// The person turned the agent off as a whole: none of its models takes work, whatever `blocked` says.
    pub off: bool,
    /// Being asked now, for an agent not seen before.
    pub probing: bool,
    /// It takes images in a message; none until it has said.
    pub images: Option<bool>,
}

impl From<OfferedModel> for wire::AgentModelsModel {
    fn from(model: OfferedModel) -> Self {
        let effort = |Effort { id, name }| wire::AgentModelsModelEffort {
            id,
            name,
            ..Default::default()
        };
        Self {
            id: model.id,
            name: model.name,
            description: model.description,
            efforts: model.efforts.into_iter().map(effort).collect(),
            effort: model.effort,
            ..Self::default()
        }
    }
}

/// As the contract has them.
impl From<AgentModels> for wire::AgentModels {
    fn from(all: AgentModels) -> Self {
        let default = |(model, effort)| wire::AgentModelsDefault {
            model,
            effort,
            ..Default::default()
        };
        Self {
            agent_id: all.agent_id,
            models: all.models.into_iter().map(Into::into).collect(),
            model: all.model,
            effort: all.effort,
            defaults: all.defaults.into_iter().map(default).collect(),
            blocked: all.blocked,
            off: Some(all.off),
            probing: all.probing,
            images: all.images,
            ..Self::default()
        }
    }
}

/// Whether work may go to an agent's model, as the person left it: the agent isn't turned off, nor the model switched off
/// for it. A model left out is the agent's own default, which only the agent being off rules out. The one rule every
/// picker, plan, fallback and hand-on goes by, so each leaves out the same.
pub fn takes_work(offered: Option<&AgentModels>, model: Option<&str>) -> bool {
    let blocked = |one: &AgentModels| {
        model.is_some_and(|model| one.blocked.iter().any(|blocked| blocked == model))
    };
    offered.is_none_or(|one| !one.off && !blocked(one))
}

/// Whether a model asked for, by its id or by its id and its name (`gpt-6.2-sol GPT-6.2 Sol`), is the one of this id.
pub fn is_model(asked: &str, id: &str) -> bool {
    let named = |rest: &str| rest.is_empty() || rest.starts_with(' ');
    asked.strip_prefix(id).is_some_and(named)
}

/// The model an agent's own default stands for, by the name its line gives it ("Opus 5.5"); the id given where it isn't the
/// default, and none where the default names none of the agent's models.
pub fn stands_for<'a>(models: &'a [OfferedModel], id: Option<&'a str>) -> Option<&'a str> {
    let default = models.iter().find(|one| Some(one.id.as_str()) == id);
    let Some(default) = default.filter(|one| is_agent_default(&one.name)) else {
        return id;
    };
    let named = |one: &&OfferedModel| {
        !is_agent_default(&one.name) && Some(&one.name) == default.description.as_ref()
    };
    models.iter().find(named).map(|one| one.id.as_str())
}

/// One of a session's options, as far as models go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    id: String,
    category: Option<String>,
    current: Option<String>,
    /// Each value, its name and what is said of it.
    choices: Vec<(String, String, Option<String>)>,
}

impl Setting {
    /// The name of one of its values.
    pub fn name_of(&self, value: &str) -> Option<&str> {
        let one = self.choices.iter().find(|(one, ..)| one == value);
        one.map(|(_, name, _)| name.as_str())
    }
}

impl From<&ConfigOption> for Setting {
    fn from(option: &ConfigOption) -> Self {
        let choice = |one: &althar_agents::connection::Choice| {
            (one.value.clone(), one.name.clone(), one.description.clone())
        };
        Self {
            id: option.id.clone(),
            category: option.category.clone(),
            current: option.current_value.as_text().map(str::to_owned),
            choices: option.choices.iter().map(choice).collect(),
        }
    }
}

/// The settings of a session's options.
pub fn settings_of(options: &[ConfigOption]) -> Vec<Setting> {
    options.iter().map(Setting::from).collect()
}

/// The settings a session kept (`provider_sessions.config`); none where what is there isn't any.
pub fn settings_in(config: &str) -> Vec<Setting> {
    let parsed: Value = serde_json::from_str(config).unwrap_or_default();
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let one = |option: &Value| {
        // Settings kept before names were, by their values alone.
        let choices = match option["choices"].as_array() {
            Some(choices) => choices
                .iter()
                .filter_map(|choice| {
                    let value = text(&choice["value"])?;
                    let name = text(&choice["name"]).unwrap_or_else(|| value.clone());
                    Some((value, name, text(&choice["description"])))
                })
                .collect(),
            None => option["values"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|value| Some((text(value)?, text(value)?, None)))
                .collect(),
        };
        Some(Setting {
            id: text(&option["id"])?,
            category: text(&option["category"]),
            current: text(&option["currentValue"]),
            choices,
        })
    };
    let options = parsed["options"].as_array();
    options.into_iter().flatten().filter_map(one).collect()
}

/// Whether a session's agent said it takes images, as its settings kept what it said of itself; none for one from before
/// that was kept.
pub fn images_in(config: &str) -> Option<bool> {
    let parsed: Value = serde_json::from_str(config).ok()?;
    parsed["agent"]["images"].as_bool()
}

fn model_setting<'a>(agent: &Agent, settings: &'a [Setting]) -> Option<&'a Setting> {
    let of_id = settings.iter().find(|one| one.id == agent.options.model);
    let of_kind = || {
        let is = |one: &&Setting| one.category.as_deref() == Some("model");
        settings.iter().find(is)
    };
    of_id.or_else(of_kind)
}

fn effort_setting<'a>(agent: &Agent, settings: &'a [Setting]) -> Option<&'a Setting> {
    match &agent.options.effort {
        Some(id) => settings.iter().find(|one| one.id == *id),
        None => {
            let is = |one: &&Setting| one.category.as_deref() == Some("thought_level");
            settings.iter().find(is)
        }
    }
}

/// The efforts of the model a session is on, and the one it starts at: the model's own, where the agent names it.
fn efforts_on(agent: &Agent, settings: &[Setting]) -> (Vec<Effort>, Option<String>) {
    let setting = effort_setting(agent, settings);
    let efforts: Vec<_> = setting
        .into_iter()
        .flat_map(|setting| &setting.choices)
        .map(|(id, name, _)| Effort {
            id: id.clone(),
            name: name.clone(),
        })
        .collect();
    let own = agent.options.own_effort.as_ref();
    let own = own.filter(|own| efforts.iter().any(|level| level.id == **own));
    let current = || setting.and_then(|setting| setting.current.clone());
    let effort = own.cloned().or_else(current);
    (efforts, effort)
}

/// An agent's models, from its session's settings: the efforts of the one it is on, and what it is on.
pub fn models_of(agent: &Agent, settings: &[Setting], images: Option<bool>) -> Offered {
    let setting = model_setting(agent, settings);
    let on = setting.and_then(|setting| setting.current.clone());
    let (efforts, _) = efforts_on(agent, settings);
    let models = setting.into_iter().flat_map(|setting| &setting.choices);
    let models = models.map(|(id, name, description)| OfferedModel {
        id: id.clone(),
        name: name.clone(),
        description: description.clone(),
        efforts: match on.as_deref() == Some(id) {
            true => efforts.clone(),
            false => Vec::new(),
        },
        // What it starts at isn't known here: the session was set as it started.
        effort: None,
    });
    Offered {
        models: models.collect(),
        effort: effort_setting(agent, settings).and_then(|setting| setting.current.clone()),
        model: on,
        images,
    }
}

/// What an agent's accounts offer, as one list: every model any of them offers, in the first's order, then each next one's
/// own; a model's efforts from the first that knows them. What it is on comes from the first, and whether it takes images
/// from the first that said. None where none has said.
pub fn merge_offers(offers: Vec<Offered>) -> Option<Offered> {
    let images = offers.iter().find_map(|offer| offer.images);
    let mut offers = offers.into_iter();
    let first = offers.next()?;
    let mut models: Vec<OfferedModel> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for model in first
        .models
        .into_iter()
        .chain(offers.flat_map(|offer| offer.models))
    {
        match at.get(&model.id).map(|at| &mut models[*at]) {
            None => {
                at.insert(model.id.clone(), models.len());
                models.push(model);
            }
            Some(known) if known.efforts.is_empty() && !model.efforts.is_empty() => *known = model,
            Some(_) => {}
        }
    }
    Some(Offered {
        models,
        model: first.model,
        effort: first.effort,
        images,
    })
}

/// A session, as one look at an agent's saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// Its id.
    pub id: String,
    /// When it started.
    pub started_at: String,
    /// It has said its settings.
    pub said: bool,
    /// It is still starting.
    pub starting: bool,
}

/// Of one read of an agent's sessions since `from`, those that have said their settings and aren't read yet, by where they
/// are in it, and where the next read starts: from the first still starting, or a minute before the latest that said, so
/// the reads stay small. One still starting in this read is never passed, whenever it says its settings after.
pub fn reads_of(seen: &[Seen], from: &str, read: &HashMap<String, String>) -> (Vec<usize>, String) {
    let said = || seen.iter().enumerate().filter(|(_, row)| row.said);
    let unread = said().filter(|(_, row)| !read.contains_key(&row.id));
    let unread: Vec<_> = unread.map(|(at, _)| at).collect();
    let latest = said()
        .filter_map(|(_, row)| date_parse(&row.started_at))
        .max();
    let Some(latest) = latest.filter(|_| !unread.is_empty()) else {
        return (unread, from.to_owned());
    };
    let margin = iso(latest - 60_000).unwrap_or_default();
    let starting = seen.iter().filter(|row| row.starting);
    let pending = starting.map(|row| row.started_at.as_str()).min();
    let next = pending.map_or(margin.as_str(), |pending| pending.min(&margin));
    (unread, next.max(from).to_owned())
}

/// Every model's efforts, and the one each starts at, from a session that hasn't been set to anything yet: put on each
/// model in turn, then back on the one it started on, in case the agent keeps what it was last put on. A model it can't be
/// put on, or isn't put on in time, keeps what is known of it.
pub async fn walk(agent: &Agent, session: &Session, images: bool, clock: &SharedClock) -> Offered {
    let first = settings_of(&session.options());
    let mut offered = models_of(agent, &first, Some(images));
    let option = agent.options.model.as_str();
    let on = offered.model.clone();
    let read = |model: &mut OfferedModel, settings: &[Setting]| {
        (model.efforts, model.effort) = efforts_on(agent, settings);
    };
    let models = &mut offered.models;
    let walking = async {
        for model in models.iter_mut() {
            // The model it is on has said already.
            if Some(&model.id) == on.as_ref() {
                read(model, &first);
                continue;
            }
            // Claude Code checks each model with Anthropic as it is put on it, which fails now and then, and says to try
            // again.
            let mut set = session.set_option(option, &model.id).await;
            if set.is_err() {
                set = session.set_option(option, &model.id).await;
            }
            if let Ok(options) = set {
                read(model, &settings_of(&options));
            }
        }
    };
    let _ = within(clock, WALK_WITHIN, walking).await;
    // Where the walk was cut short before it came to it.
    if let Some(on) = &on {
        if let Some(model) = models.iter_mut().find(|model| model.id == *on) {
            read(model, &first);
        }
        let _ = within(clock, BACK_WITHIN, session.set_option(option, on)).await;
    }
    offered
}
