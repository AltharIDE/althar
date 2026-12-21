//! The models every agent offers, as the kit's pickers take them (the renderer's `shared/models/models.ts`, but its
//! choices, which are [`super::choice`]): one list, whichever agent runs each (ADR-015: the model is what counts, the
//! agent a way to it, said on hover). A model is known by its agent and its own id together, since two agents may name
//! theirs alike, and named as people know it. It carries its maker's mark, found from its name, or the agent's maker
//! where the name says nothing. An agent's own default isn't a model of its own: it shows as the model it stands for. An
//! agent whose models aren't known yet is one entry: its own default. Models the person switched off are left out, but
//! where they are switched on again. Each model has effort levels of its own, and some none. A model's default effort is
//! the person's, kept by the runtime, which starts every session on it there, or else the one it starts at by itself.
//! Pins are only how this window lists models, so they stay in its storage (`althar.models`); until the person pins one,
//! each agent's current model is pinned.
//!
//! Not ported: `useModelPrefs`' subscription (`Saved::listen` is what a view model listens to).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use althar_client::{Calls, Failed, command_id};
use althar_contract::{
    AgentModels, AgentModelsModel, AgentStatus, ProjectWorker, SignIn, SwitchAgentPayload, calls,
};
use althar_words::words;
use regex::Regex;

use super::choice::{Choice, choice_of, key_of};
use super::named::{
    is_agent_default, known_model_name, model_name as named_among_agents, stands_for,
};
use crate::shared::words::device;
use crate::state::Saved;

/// A mark: a model's maker, or an agent's own.
// kit: foundations/Brand once the kit is a dependency without GPUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Brand {
    Anthropic,
    OpenAI,
    Google,
    Meta,
    Mistral,
    DeepSeek,
    XAI,
    Alibaba,
    Moonshot,
    Zai,
    MiniMax,
    ClaudeCode,
    Codex,
    OpenCode,
    GitHubCopilot,
    Junie,
    Antigravity,
}

/// A model as the pickers list it.
// kit: primitives/ModelInfo once the kit is a dependency without GPUI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelInfo {
    /// The model's key (`key_of`).
    pub id: String,
    pub name: String,
    pub short: String,
    pub mark: Option<Brand>,
    /// The agent that runs it, by id.
    pub runtime: String,
    pub efforts: Vec<String>,
    pub note: Option<String>,
    /// How it is reached, on hover.
    pub via: Option<String>,
    /// Where it runs, only where the same model is offered twice.
    pub route: Option<String>,
}

/// An agent as the pickers list it.
// kit: composer/RuntimeInfo once the kit is a dependency without GPUI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuntimeInfo {
    pub id: String,
    pub name: String,
    /// How it signs in, where that isn't the normal state.
    pub how: Option<String>,
    pub brand: Option<Brand>,
}

/// A model's id without the provider an agent puts before it: `opencode-go/deepseek-v4.1-flash` is `deepseek-v4.1-flash`.
fn bare_model(id: &str) -> &str {
    id.split_once('/').map_or(id, |(_, bare)| bare)
}

/// The provider an agent puts before a model's id, as it writes it; none where it puts none.
fn provider_in(id: &str) -> Option<&str> {
    id.split_once('/').map(|(provider, _)| provider)
}

/// Whether two ids name the same model: the same id, or the same bare id with a provider on neither or only one side (an
/// agent may list it either way). Two different providers are two routes, not one model.
fn same_model(one: &str, other: &str) -> bool {
    if one == other {
        return true;
    }
    if bare_model(one) != bare_model(other) {
        return false;
    }
    match (provider_in(one), provider_in(other)) {
        (Some(one), Some(other)) => one.to_lowercase() == other.to_lowercase(),
        _ => true,
    }
}

/// Words a model's id doesn't say in lower case, for a name nothing else knows: DeepSeek, GPT, GLM.
fn said(word: &str) -> Option<&'static str> {
    Some(match word {
        "anthropic" => "Anthropic",
        "claude" => "Claude",
        "deepseek" => "DeepSeek",
        "gemini" => "Gemini",
        "glm" => "GLM",
        "gpt" => "GPT",
        "grok" => "Grok",
        "kimi" => "Kimi",
        "llama" => "Llama",
        "minimax" => "MiniMax",
        "mistral" => "Mistral",
        "moonshot" => "Moonshot",
        "openai" => "OpenAI",
        "qwen" => "Qwen",
        "xai" => "xAI",
        _ => return None,
    })
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// Whether a word is a number that may be half of a version: 0, or one or two digits with none leading.
fn is_version(word: &str) -> bool {
    word == "0"
        || (matches!(word.len(), 1 | 2)
            && word.bytes().all(|byte| byte.is_ascii_digit())
            && !word.starts_with('0'))
}

/// The words of a model's id, with a version an id writes with dashes read as people write it: `claude-opus-5-5` has the
/// version 5.5, `claude-3-5-sonnet` 3.5. Only two short numbers make one; a date (`20250514`, `2025-01-31`) isn't.
fn words_of(id: &str) -> Vec<String> {
    let mut read: Vec<String> = Vec::new();
    for word in bare_model(id)
        .split(|c: char| matches!(c, '-' | '_' | ':') || c.is_whitespace())
        .filter(|word| !word.is_empty())
    {
        let after_number = read.last().is_some_and(|last| is_version(last));
        let in_a_date = read.len() > 1
            && read.get(read.len() - 2).is_some_and(|before| {
                before.len() == 4 && before.bytes().all(|b| b.is_ascii_digit())
            });
        if is_version(word) && after_number && !in_a_date {
            let last = read.len() - 1;
            read[last] = format!("{}.{word}", read[last]);
        } else {
            read.push(word.to_owned());
        }
    }
    read
}

/// A model's id as people read it, where nothing else names it: `opencode-go/deepseek-v4.1-flash` is "DeepSeek V4.1 Flash",
/// `claude-opus-5-5` "Claude Opus 5.5".
fn readable_model_name(id: &str) -> String {
    words_of(id)
        .iter()
        .map(|word| {
            said(&word.to_lowercase())
                .map(str::to_owned)
                .unwrap_or_else(|| capital(word))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Who made a model, from the words in its id and name.
fn makers() -> &'static [(Regex, Brand)] {
    static MAKERS: OnceLock<Vec<(Regex, Brand)>> = OnceLock::new();
    MAKERS.get_or_init(|| {
        [
            (r"claude|opus|sonnet|haiku|anthropic", Brand::Anthropic),
            (r"gpt|openai|codex|\bo[1-9]\b", Brand::OpenAI),
            (r"gemini|gemma|google", Brand::Google),
            (r"grok|\bx-?ai\b", Brand::XAI),
            (r"qwen|alibaba", Brand::Alibaba),
            (r"llama|\bmeta\b", Brand::Meta),
            (r"mistral|devstral|codestral|magistral", Brand::Mistral),
            (r"deepseek", Brand::DeepSeek),
            (r"kimi|moonshot", Brand::Moonshot),
            (r"glm|\bz-?ai\b|zhipu", Brand::Zai),
            (r"minimax", Brand::MiniMax),
        ]
        .into_iter()
        .map(|(pattern, brand)| (Regex::new(pattern).expect("a pattern that reads"), brand))
        .collect()
    })
}

/// The maker of an agent's own models, where it has one.
fn agent_maker(agent_id: &str) -> Option<Brand> {
    Some(match agent_id {
        "claude-code" => Brand::Anthropic,
        "codex" => Brand::OpenAI,
        "grok" => Brand::XAI,
        "kimi" => Brand::Moonshot,
        "mistral-vibe" => Brand::Mistral,
        "antigravity" => Brand::Google,
        _ => return None,
    })
}

/// An agent's own mark, for the list of agents.
fn agent_brand(agent_id: &str) -> Option<Brand> {
    Some(match agent_id {
        "claude-code" => Brand::ClaudeCode,
        "codex" => Brand::Codex,
        "copilot" => Brand::GitHubCopilot,
        "junie" => Brand::Junie,
        "antigravity" => Brand::Antigravity,
        _ => return None,
    })
}

/// The mark of whoever made a model, found from its words, or else its agent's maker.
pub fn maker_of(agent_id: &str, text: &str) -> Option<Brand> {
    let said = text.to_lowercase();
    makers()
        .iter()
        .find(|(pattern, _)| pattern.is_match(&said))
        .map(|(_, brand)| *brand)
        .or_else(|| agent_maker(agent_id))
}

/// The agent's own default, as a picker names it.
pub fn agent_default(agent_name: &str) -> String {
    super::named::agent_default_name(agent_name)
}

/// Effort levels the agents write as one word, said as the picker writes them: the agent's word, unless it runs two
/// together.
pub fn effort_word(name: &str) -> String {
    words()
        .app
        .conversation
        .models
        .efforts
        .get(&name.to_lowercase())
        .map_or_else(|| name.to_owned(), str::to_owned)
}

/// How a model is reached, said on hover: the agent that runs it, and its account where known.
pub fn via_of(agent_name: &str, account: Option<&str>) -> String {
    let models = &words().app.conversation.models;
    match account {
        None => models.via(agent_name),
        Some(account) => models.via_account(agent_name, account),
    }
}

/// A model's name in a list of every agent's models (see `@althar/contracts`' models).
pub fn name_of(agent_name: &str, model: &AgentModelsModel) -> super::named::Named {
    named_among_agents(agent_name, &model.id, &model.name)
}

/// The agents' models as one list.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// Every model of every agent, in the agents' order, keyed by `key_of`.
    pub models: Vec<ModelInfo>,
    pub runtimes: Vec<RuntimeInfo>,
    /// What each agent offers, and what it is on, by agent id.
    pub agents: BTreeMap<String, AgentModels>,
    /// The person's default effort for a model, by its key, as the agent names the effort.
    pub defaults: BTreeMap<String, String>,
}

/// What a catalog keeps of the agents' models (`catalogOf`'s options).
#[derive(Clone, Copy, Debug)]
pub struct Keeping {
    /// Keeps the models switched off, for where they are switched on again.
    pub with_blocked: bool,
    /// Keeps the agents turned off too, where models are only named.
    pub with_off: bool,
    /// For a picker, where the way to a model is chosen: a name two entries share gets a `route`.
    pub apart: bool,
}

impl Default for Keeping {
    fn default() -> Keeping {
        Keeping {
            with_blocked: false,
            with_off: false,
            apart: true,
        }
    }
}

/// A provider as OpenCode writes it (opencode-go) in people's words (OpenCode Go), the agent's own name where it starts it.
fn provider_words(provider: &str, agent_name: &str) -> String {
    let parts: Vec<&str> = provider
        .split(|c: char| matches!(c, '-' | '_') || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .collect();
    let joined = parts.concat().to_lowercase();
    let own: String = agent_name
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase();
    if joined.starts_with(&own) {
        let (mut used, mut at) = (0, 0);
        while at < own.len() && used < parts.len() {
            at += parts[used].len();
            used += 1;
        }
        let rest = parts[used..].iter().map(|word| capital(word));
        return std::iter::once(agent_name.to_owned())
            .chain(rest)
            .collect::<Vec<_>>()
            .join(" ");
    }
    parts
        .iter()
        .map(|word| capital(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The way to a model in people's words: the provider that names the agent (OpenCode Go), or else the agent itself.
fn route_of(agent_name: &str, provider: Option<&str>) -> String {
    match provider {
        Some(provider) if provider.to_lowercase().contains(&agent_name.to_lowercase()) => {
            provider_words(provider, agent_name)
        }
        _ => agent_name.to_owned(),
    }
}

struct Entry {
    info: ModelInfo,
    by: String,
    route: String,
}

/// The agents' models as one list, for the agents a picker offers, but those the person turned off as a whole, which no
/// picker offers (see [`Keeping`]).
pub fn catalog_of(known: &[AgentModels], agents: &[AgentStatus], keeping: Keeping) -> Catalog {
    let by_id: BTreeMap<String, AgentModels> = known
        .iter()
        .map(|offered| (offered.agent_id.clone(), offered.clone()))
        .collect();
    // Turned off as a whole, an agent is none of a picker's: its models, and itself.
    let offering: Vec<&AgentStatus> = agents
        .iter()
        .filter(|agent| {
            keeping.with_off || by_id.get(&agent.id).and_then(|one| one.off) != Some(true)
        })
        .collect();
    let mut entries: Vec<Entry> = Vec::new();
    for agent in &offering {
        let offered = by_id.get(&agent.id);
        let all: &[AgentModelsModel] = offered.map_or(&[], |offered| &offered.models);
        // Its own default goes where it stands for another of its models, which is listed instead.
        let models: Vec<&AgentModelsModel> = all
            .iter()
            .filter(|model| {
                !(is_agent_default(&model.name) && stands_for(all, Some(&model.id)).is_some())
                    && (keeping.with_blocked
                        || !offered.is_some_and(|offered| offered.blocked.contains(&model.id)))
            })
            .collect();
        // Every model switched off, it offers none: its own default would be one of them.
        if models.is_empty() && !all.is_empty() {
            continue;
        }
        if models.is_empty() {
            let name = agent_default(&agent.name);
            entries.push(Entry {
                info: ModelInfo {
                    id: key_of(&agent.id, None),
                    short: name.clone(),
                    name,
                    runtime: agent.id.clone(),
                    efforts: Vec::new(),
                    via: Some(via_of(&agent.name, None)),
                    mark: maker_of(&agent.id, ""),
                    ..ModelInfo::default()
                },
                by: agent.name.clone(),
                route: agent.name.clone(),
            });
            continue;
        }
        for model in models {
            let mark = maker_of(&agent.id, &format!("{} {}", model.id, model.name));
            let provider = name_of(&agent.name, model).provider;
            let name = known_model_name(&agent.id, &agent.name, &model.id, &model.name);
            // The way it goes: the agent, or its provider where that names the agent (OpenCode Go).
            let route = route_of(&agent.name, provider.as_deref());
            let named = provider
                .as_deref()
                .map(|provider| provider_words(provider, &agent.name));
            entries.push(Entry {
                info: ModelInfo {
                    id: key_of(&agent.id, Some(&model.id)),
                    short: name.clone(),
                    name,
                    runtime: agent.id.clone(),
                    via: Some(via_of(&route, None)),
                    efforts: model
                        .efforts
                        .iter()
                        .map(|effort| effort_word(&effort.name))
                        .collect(),
                    mark,
                    note: model.description.clone(),
                    route: None,
                },
                by: named.unwrap_or_else(|| agent.name.clone()),
                route,
            });
        }
    }
    // A name is plain; where two entries share it, each says where it runs: its route, or else its provider or agent.
    let same = |name: &str| {
        entries
            .iter()
            .filter(|entry| entry.info.name == name)
            .count()
            > 1
    };
    let route_clash = |entry: &Entry| {
        entries
            .iter()
            .filter(|other| other.info.name == entry.info.name && other.route == entry.route)
            .count()
            > 1
    };
    let models = entries
        .iter()
        .map(|entry| {
            if !keeping.apart || !same(&entry.info.name) {
                return entry.info.clone();
            }
            let route = if route_clash(entry) {
                &entry.by
            } else {
                &entry.route
            };
            ModelInfo {
                route: Some(route.clone()),
                via: Some(via_of(route, None)),
                ..entry.info.clone()
            }
        })
        .collect();
    let how = words().app.conversation.models.how(device().this);
    let runtimes = offering
        .iter()
        .map(|agent| RuntimeInfo {
            id: agent.id.clone(),
            name: agent.name.clone(),
            // Signed in is the normal state, so only the others are said.
            how: match agent.sign_in {
                SignIn::SignedIn => None,
                SignIn::Unknown => Some(how.unknown.clone()),
                SignIn::SignedOut => Some(how.signed_out.clone()),
            },
            brand: agent_brand(&agent.id),
        })
        .collect();
    let defaults = known
        .iter()
        .flat_map(|offered| {
            offered.defaults.iter().map(|chosen| {
                (
                    key_of(&offered.agent_id, Some(&chosen.model)),
                    chosen.effort.clone(),
                )
            })
        })
        .collect();
    Catalog {
        models,
        runtimes,
        agents: by_id,
        defaults,
    }
}

/// A model as a catalog offers it, by its id as it was stored: the same id exactly, else the same model with or without
/// the provider before it, where that is the only one.
fn offered_in<'a>(catalog: &'a Catalog, agent_id: &str, model: &str) -> Option<&'a ModelInfo> {
    let exact = key_of(agent_id, Some(model));
    if let Some(info) = catalog.models.iter().find(|info| info.id == exact) {
        return Some(info);
    }
    let mut same = catalog.models.iter().filter(|info| {
        let (agent, chosen) = choice_of(&info.id);
        agent == agent_id && chosen.is_some_and(|chosen| same_model(model, &chosen))
    });
    let one = same.next()?;
    same.next().is_none().then_some(one)
}

/// What a choice shows as: its model, or what the agent is on where it names none (its own default, as the model that
/// stands for), or the agent itself.
pub fn info_of(catalog: &Catalog, agent_id: &str, model: Option<&str>) -> ModelInfo {
    let offered = catalog.agents.get(agent_id);
    let asked = model.or_else(|| offered.and_then(|offered| offered.model.as_deref()));
    let model: Option<String> = match offered {
        None => asked.map(str::to_owned),
        Some(offered) => stands_for(&offered.models, asked).or_else(|| asked.map(str::to_owned)),
    };
    let agent_name = catalog
        .runtimes
        .iter()
        .find(|runtime| runtime.id == agent_id)
        .map_or(agent_id, |runtime| runtime.name.as_str());
    let found = match &model {
        None => {
            let key = key_of(agent_id, None);
            catalog.models.iter().find(|info| info.id == key)
        }
        Some(model) => offered_in(catalog, agent_id, model),
    };
    if let Some(found) = found {
        // The stored id's provider is the route this choice goes by, even where the listed name leaves it out.
        let provider = model.as_deref().and_then(provider_in);
        let via = via_of(&route_of(agent_name, provider), None);
        return if provider.is_none() || found.via.as_deref() == Some(&via) {
            found.clone()
        } else {
            ModelInfo {
                via: Some(via),
                ..found.clone()
            }
        };
    }
    // A model the agent no longer lists, or an agent this picker doesn't offer: its name as people read it, or the agent's own.
    let name = model
        .as_deref()
        .map_or_else(|| agent_name.to_owned(), readable_model_name);
    ModelInfo {
        id: key_of(agent_id, model.as_deref()),
        short: name.clone(),
        mark: maker_of(agent_id, &name),
        name,
        runtime: agent_id.to_owned(),
        efforts: Vec::new(),
        via: Some(via_of(
            &route_of(agent_name, model.as_deref().and_then(provider_in)),
            None,
        )),
        ..ModelInfo::default()
    }
}

/// A model's name as its agent gives it, for a line that already names the agent; None for the agent's own default.
pub fn model_name(catalog: &Catalog, agent_id: &str, model: Option<&str>) -> Option<String> {
    let model = model?;
    let offered: &[AgentModelsModel] = catalog
        .agents
        .get(agent_id)
        .map_or(&[], |agent| &agent.models);
    let exact = offered.iter().find(|candidate| candidate.id == model);
    let mut same = offered
        .iter()
        .filter(|candidate| same_model(model, &candidate.id));
    let only = match (same.next(), same.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    };
    match exact.or(only) {
        None => Some(readable_model_name(model)),
        Some(chosen) if is_agent_default(&chosen.name) => None,
        Some(chosen) => Some(name_of("", chosen).name),
    }
}

/// A model as its agent offers it, by its key: the agent's own default is the model it is on.
fn offered_of<'a>(
    catalog: &'a Catalog,
    key: &str,
) -> (Option<&'a AgentModels>, Option<&'a AgentModelsModel>) {
    let (agent_id, model) = choice_of(key);
    let agent = catalog.agents.get(&agent_id);
    let id = model.or_else(|| agent.and_then(|agent| agent.model.clone()));
    let found = agent.and_then(|agent| {
        agent
            .models
            .iter()
            .find(|offered| Some(&offered.id) == id.as_ref())
    });
    (agent, found)
}

/// Whether a model, by its key, offers an effort, by its id.
pub fn offers_effort(catalog: &Catalog, key: &str, effort: Option<&str>) -> bool {
    offered_of(catalog, key).1.is_some_and(|model| {
        model
            .efforts
            .iter()
            .any(|offered| Some(offered.id.as_str()) == effort)
    })
}

/// An effort's name, as the agent says it, from its id, among a model's, by its key.
pub fn effort_name(catalog: &Catalog, key: &str, effort: Option<&str>) -> Option<String> {
    let model = offered_of(catalog, key).1?;
    let named = model
        .efforts
        .iter()
        .find(|offered| Some(offered.id.as_str()) == effort)?;
    Some(effort_word(&named.name))
}

/// An effort's id, from the name the kit shows, among a model's, by its key.
pub fn effort_id(catalog: &Catalog, key: &str, name: &str) -> String {
    offered_of(catalog, key)
        .1
        .and_then(|model| {
            model
                .efforts
                .iter()
                .find(|offered| effort_word(&offered.name) == name)
        })
        .map_or_else(|| name.to_owned(), |offered| offered.id.clone())
}

/// The effort a session on a model starts at with none asked, in the words the picker shows: the person's default, or
/// else the model's own; None until that is known. One the model doesn't offer is passed over, as the runtime passes
/// over it. What its agent is on now is no part of it: that may be an effort asked of its latest session.
pub fn start_effort_of(catalog: &Catalog, info: &ModelInfo) -> Option<String> {
    effort_name(
        catalog,
        &info.id,
        catalog.defaults.get(&info.id).map(String::as_str),
    )
    .or_else(|| {
        let own = offered_of(catalog, &info.id)
            .1
            .and_then(|model| model.effort.clone());
        effort_name(catalog, &info.id, own.as_deref())
    })
}

/// A model's default effort, as a picker shows it: the one a session starts at; until that is known, what its agent is
/// on, for the model it is on.
pub fn default_effort_of(catalog: &Catalog, info: &ModelInfo) -> Option<String> {
    let (agent, model) = offered_of(catalog, &info.id);
    let on = match (model, agent) {
        (Some(model), Some(agent)) if Some(&model.id) == agent.model.as_ref() => {
            agent.effort.clone()
        }
        _ => None,
    };
    start_effort_of(catalog, info).or_else(|| effort_name(catalog, &info.id, on.as_deref()))
}

/// Until the person pins a model: each agent's current one.
pub fn default_pins(catalog: &Catalog) -> Vec<String> {
    catalog
        .runtimes
        .iter()
        .map(|runtime| info_of(catalog, &runtime.id, None).id)
        .collect()
}

/// The models of a catalog but one, by key: the one that failed a step isn't offered it again.
pub fn without_model(catalog: &Catalog, key: Option<&str>) -> Catalog {
    let Some(key) = key else {
        return catalog.clone();
    };
    Catalog {
        models: catalog
            .models
            .iter()
            .filter(|info| info.id != key)
            .cloned()
            .collect(),
        ..catalog.clone()
    }
}

/// The step a hand-on is for.
#[derive(Clone, Copy, Debug, Default)]
pub struct StuckStep<'a> {
    pub failed: Option<&'a ModelInfo>,
    pub avoid_agent: Option<&'a str>,
}

/// The models a stuck step is offered to at once: the best bet first, the first of those pinned, then of every other, that
/// another maker made than the one that failed and that isn't of the agent that couldn't start; then the other models
/// pinned, that agent's last.
pub fn hand_on_models(catalog: &Catalog, pins: &[String], step: StuckStep<'_>) -> Vec<ModelInfo> {
    let pinned: Vec<&ModelInfo> = pins
        .iter()
        .flat_map(|key| catalog.models.iter().filter(move |info| &info.id == key))
        .collect();
    let candidates: Vec<&ModelInfo> = pinned
        .iter()
        .copied()
        .chain(
            catalog
                .models
                .iter()
                .filter(|info| !pinned.iter().any(|one| one.id == info.id)),
        )
        .collect();
    let away = |info: &ModelInfo| Some(info.runtime.as_str()) == step.avoid_agent;
    let another = |info: &ModelInfo| matches!((step.failed.and_then(|failed| failed.mark), info.mark), (Some(failed), Some(mark)) if mark != failed);
    let best = candidates
        .iter()
        .find(|info| !away(info) && another(info))
        .or_else(|| candidates.iter().find(|info| !away(info)))
        .or_else(|| candidates.first());
    let Some(best) = best else {
        return Vec::new();
    };
    let rest: Vec<&ModelInfo> = pinned
        .iter()
        .copied()
        .filter(|info| info.id != best.id)
        .collect();
    std::iter::once((*best).clone())
        .chain(
            rest.iter()
                .filter(|info| !away(info))
                .map(|info| (*info).clone()),
        )
        .chain(
            rest.iter()
                .filter(|info| away(info))
                .map(|info| (*info).clone()),
        )
        .collect()
}

/// A stuck step handed to a model: on the step's effort where the same agent offers it, else the person's default for it.
pub fn hand_on_choice(
    catalog: &Catalog,
    key: &str,
    step_agent: Option<&str>,
    step_effort: Option<&str>,
) -> Choice {
    let (agent_id, model) = choice_of(key);
    let kept = (Some(agent_id.as_str()) == step_agent && offers_effort(catalog, key, step_effort))
        .then(|| step_effort.map(str::to_owned))
        .flatten();
    Choice {
        effort: kept.or_else(|| catalog.defaults.get(key).cloned()),
        agent_id,
        model,
    }
}

/// The person's pins, by key; None until they pin one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelPrefs {
    pub pins: Option<Vec<String>>,
}

const STORED: &str = "althar.models";

impl ModelPrefs {
    /// What storage holds; anything that isn't theirs is left out, and what can't be read keeps nothing.
    pub fn read(saved: &Saved) -> ModelPrefs {
        let parsed: Option<serde_json::Value> = saved
            .get(STORED)
            .and_then(|raw| serde_json::from_str(&raw).ok());
        let pins = parsed
            .as_ref()
            .and_then(|parsed| parsed.get("pins"))
            .and_then(|pins| pins.as_array())
            .and_then(|pins| {
                pins.iter()
                    .map(|pin| pin.as_str().map(str::to_owned))
                    .collect::<Option<Vec<String>>>()
            });
        ModelPrefs { pins }
    }
}

/// Pins a model, or unpins it; the first pin starts from the pins shown until then.
pub fn toggle_pin(saved: &Saved, key: &str, shown: &[String]) {
    let pins = ModelPrefs::read(saved)
        .pins
        .unwrap_or_else(|| shown.to_vec());
    let pins: Vec<String> = if pins.iter().any(|pin| pin == key) {
        pins.into_iter().filter(|pin| pin != key).collect()
    } else {
        pins.into_iter().chain([key.to_owned()]).collect()
    };
    saved.set_json(STORED, &serde_json::json!({ "pins": pins }));
}

/// What starts an agent on a thread as chosen; without a model or effort, the agent's own.
pub fn start_of(thread_id: &str, choice: &Choice) -> SwitchAgentPayload {
    SwitchAgentPayload {
        thread_id: thread_id.to_owned(),
        agent_id: choice.agent_id.clone(),
        model: choice.model.clone(),
        effort: choice.effort.clone(),
        command_id: command_id(),
        ..SwitchAgentPayload::default()
    }
}

/// Puts a running thread on what the person chose: its model and effort, or another agent taking over with them. `holding`
/// is what the thread is with, or going to with a switch already asked for: the same agent again keeps its session and
/// moves it to the model and effort picked, never starting it afresh, even where another agent waits to take its next
/// turn. Each pick names its agent, so the runtime never sets one agent's model on another taking the thread over
/// meanwhile.
pub async fn move_to(
    calls: &Calls,
    thread_id: &str,
    current: &Choice,
    next: &Choice,
    holding: Option<&Choice>,
) -> Result<(), Failed> {
    let holding = holding.unwrap_or(current);
    let agent_id = &next.agent_id;
    if *agent_id != current.agent_id && *agent_id != holding.agent_id {
        calls
            .call::<calls::SwitchAgent>(start_of(thread_id, next))
            .await?;
        return Ok(());
    }
    // Back from another agent waiting to take over: what is picked now takes its place, all of it, and where it leaves the
    // model or effort to the agent, as the agent holds it, so the runtime still hears it is back.
    let back = *agent_id != current.agent_id;
    let model = next
        .model
        .clone()
        .or_else(|| back.then(|| holding.model.clone()).flatten());
    let effort = next
        .effort
        .clone()
        .or_else(|| back.then(|| holding.effort.clone()).flatten());
    // An agent that tells neither is picked back as itself.
    if back && model.is_none() && effort.is_none() {
        calls
            .call::<calls::SetAgent>(althar_contract::SetAgentPayload {
                thread_id: thread_id.to_owned(),
                agent_id: agent_id.clone(),
                command_id: command_id(),
                ..Default::default()
            })
            .await?;
    }
    if let Some(model) = model.filter(|model| back || Some(model) != current.model.as_ref()) {
        calls
            .call::<calls::SetModel>(althar_contract::SetModelPayload {
                thread_id: thread_id.to_owned(),
                agent_id: Some(agent_id.clone()),
                model,
                command_id: command_id(),
                ..Default::default()
            })
            .await?;
    }
    if let Some(effort) = effort.filter(|effort| back || Some(effort) != current.effort.as_ref()) {
        calls
            .call::<calls::SetEffort>(althar_contract::SetEffortPayload {
                thread_id: thread_id.to_owned(),
                agent_id: Some(agent_id.clone()),
                effort,
                command_id: command_id(),
                ..Default::default()
            })
            .await?;
    }
    Ok(())
}

/// The worker a pick is for: the agents it has and has signed in, and the models each offers there, as its check found.
pub type PickOn = ProjectWorker;

/// Whether the worker has checked this agent and can start it now (`workerAgentUnfit` finding nothing wrong).
fn worker_starts(worker: &ProjectWorker, agent_id: &str) -> bool {
    use althar_contract::WorkerReadinessSandbox;
    if worker.offline.is_some() {
        return false;
    }
    let Some(readiness) = &worker.readiness else {
        return false;
    };
    if !matches!(readiness.sandbox, WorkerReadinessSandbox::Plain(_)) {
        return false;
    }
    if !worker.providers.iter().any(|provider| provider == agent_id) {
        return false;
    }
    if let Some(signed_in) = &worker.signed_in
        && !signed_in.iter().any(|provider| provider == agent_id)
    {
        return false;
    }
    readiness
        .agents
        .iter()
        .flatten()
        .find(|agent| agent.provider_id == agent_id)
        .is_some_and(|agent| agent.starts)
}

/// What a worker offers (ADR-103), from what its own check said: of the workspace's agents, those it has, signed in there
/// where it says, each with the models it offers there, in its order, with what the workspace knows of the same model (its
/// efforts, its description) where it knows it. An agent whose models the worker hasn't said offers only its own default,
/// which is what a run there starts on: never the home's list, which the worker may not have.
pub fn on_worker(
    known: &[AgentModels],
    agents: &[AgentStatus],
    worker: &ProjectWorker,
) -> (Vec<AgentModels>, Vec<AgentStatus>) {
    let offering: Vec<AgentStatus> = agents
        .iter()
        .filter(|agent| worker_starts(worker, &agent.id))
        .cloned()
        .collect();
    let there = |agent_id: &str| -> Vec<althar_contract::WorkerReadinessModelModel> {
        worker
            .readiness
            .as_ref()
            .and_then(|readiness| {
                readiness
                    .models
                    .iter()
                    .find(|entry| entry.provider_id == agent_id)
            })
            .map(|entry| entry.models.clone())
            .unwrap_or_default()
    };
    let known = offering
        .iter()
        .map(|agent| {
            let home = known.iter().find(|offered| offered.agent_id == agent.id);
            let said = there(&agent.id);
            let models: Vec<AgentModelsModel> = said
                .iter()
                .map(|model| {
                    home.and_then(|home| home.models.iter().find(|one| one.id == model.id))
                        .cloned()
                        .unwrap_or_else(|| AgentModelsModel {
                            id: model.id.clone(),
                            name: model.name.clone(),
                            ..AgentModelsModel::default()
                        })
                })
                .collect();
            let on = home
                .and_then(|home| home.model.clone())
                .filter(|model| said.iter().any(|one| &one.id == model))
                .or_else(|| said.first().map(|one| one.id.clone()));
            let effort = match (&on, home) {
                (Some(on), Some(home)) if Some(on) == home.model.as_ref() => home.effort.clone(),
                _ => None,
            };
            AgentModels {
                agent_id: agent.id.clone(),
                models,
                model: on,
                effort,
                defaults: home.map(|home| home.defaults.clone()).unwrap_or_default(),
                blocked: home.map(|home| home.blocked.clone()).unwrap_or_default(),
                // Turned off on the home, it is off on every worker too: the picker leaves it out (`catalog_of`).
                off: home.and_then(|home| home.off).filter(|off| *off),
                probing: false,
                images: home.and_then(|home| home.images),
                extra: Default::default(),
            }
        })
        .collect();
    (known, offering)
}
