//! What is known about models beyond what their agents say (ADR-015; packages/runtime/src/agents/models/modelFacts.ts): how
//! each scores (Artificial Analysis's intelligence, coding and agentic indices), what it costs per use, and how much it holds,
//! from OpenRouter's public list of models. The coordinator weighs them when it picks a model for a step.
//!
//! Read from the profile's copy as the runtime starts, and fetched again in the background: nothing waits for it, and a fetch
//! that fails is logged and otherwise ignored. A model the list doesn't have goes without.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use althar_kit::background::startup;
use althar_kit::js;
use futures_util::StreamExt;
use serde_json::Value;

use super::names::{Named, known_model_name, tail_of};
use crate::agents::installs::downloads::{Downloads, within};
use crate::agents::{Base, off_thread};

/// How long the list may take to come.
const WITHIN: Duration = Duration::from_secs(20);

/// The most the list may weigh: it is a few megabytes, and one that never ends mustn't fill the memory.
const MOST: usize = 64 * 1024 * 1024;

/// What a model costs per use, in dollars per million tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    /// A token in.
    pub input: f64,
    /// A token out.
    pub output: f64,
    /// A token read from the provider's cache, where the list says.
    pub cache_read: Option<f64>,
}

/// What is known of one model.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelFact {
    /// Its id in the list: anthropic/claude-sonnet-5.5.
    pub slug: String,
    /// Its intelligence index.
    pub intelligence: Option<f64>,
    /// Its coding index.
    pub coding: Option<f64>,
    /// Its agentic index.
    pub agentic: Option<f64>,
    /// Where it is sold per use, for how much.
    pub price: Option<Price>,
    /// How many tokens it holds.
    pub context: Option<f64>,
}

/// The list's models by the last part of their id.
pub type Facts = HashMap<String, ModelFact>;

/// A number, or what JavaScript's `Number` reads in a text.
fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => match js::trim(text) {
            "" => Some(0.0),
            text => text.parse().ok().filter(|read: &f64| read.is_finite()),
        },
        _ => None,
    }
}

/// The list's models by the last part of their id (claude-sonnet-5.5), the plain ones only: no `:batch` or `:free` variants.
pub fn facts_in(body: &Value) -> Facts {
    let mut facts = Facts::new();
    for model in body["data"].as_array().into_iter().flatten() {
        let Some(slug) = model["id"].as_str().filter(|slug| !slug.contains(':')) else {
            continue;
        };
        let scores = &model["benchmarks"]["artificial_analysis"];
        let pricing = &model["pricing"];
        let price = |name: &str| number(pricing.get(name));
        let (input, output) = (price("prompt"), price("completion"));
        let fact = ModelFact {
            slug: slug.to_owned(),
            intelligence: number(scores.get("intelligence_index")),
            coding: number(scores.get("coding_index")),
            agentic: number(scores.get("agentic_index")),
            price: input
                .zip(output)
                .filter(|sold| *sold != (0.0, 0.0))
                .map(|(input, output)| Price {
                    input: input * 1e6,
                    output: output * 1e6,
                    cache_read: price("input_cache_read").map(|read| read * 1e6),
                }),
            context: number(model.get("context_length")),
        };
        // The maker's own listing wins over a reseller's of the same model, by having scores.
        let tail = tail_of(slug).to_lowercase();
        let wins = facts.get(&tail).is_none_or(|had: &ModelFact| {
            had.intelligence.is_none() && fact.intelligence.is_some()
        });
        if wins {
            facts.insert(tail, fact);
        }
    }
    facts
}

/// A name as the list writes ids: lowercase, words joined by dashes, without what is in brackets ("(New)").
fn slug_of(name: &str) -> String {
    let (mut bare, mut rest) = (String::new(), name);
    while let Some((before, after)) = rest.split_once('(') {
        bare.push_str(before);
        match after.split_once(')') {
            Some((_, after)) => rest = after,
            None => {
                bare.push('(');
                rest = after;
            }
        }
    }
    bare.push_str(rest);
    let words = bare.split(js::is_space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join("-").to_lowercase()
}

/// One of an agent's models in the list: by its id's last part (gpt-6-astra, opencode-go/glm-5.3), or by its name as people
/// know it (Claude Sonnet 5.5, claude-sonnet-5.5), a free copy as the model itself; none where the list has neither.
pub fn fact_for<'a>(facts: &'a Facts, agent: Named<'_>, model: Named<'_>) -> Option<&'a ModelFact> {
    let tail = tail_of(model.id).to_lowercase();
    let named = slug_of(&known_model_name(agent, model));
    // A free copy of a model ("MiMo-V2.6-Flash Free") scores as the model does.
    let paid = |name: &str| name.strip_suffix("-free").unwrap_or(name).to_owned();
    let (paid_tail, paid_name) = (paid(&tail), paid(&named));
    [tail, named, paid_tail, paid_name]
        .iter()
        .find_map(|candidate| facts.get(candidate))
}

/// Where the list is, and the profile's copy of it, read as the runtime starts and written after each fetch.
#[derive(Clone, Debug)]
pub struct FactsFrom {
    /// OpenRouter's models.
    pub url: String,
    /// The copy.
    pub cache: Option<String>,
}

/// What is known of the models. Cloning it shares it.
#[derive(Clone, Default)]
pub struct ModelFacts(Arc<RwLock<Arc<Facts>>>);

#[derive(Debug, thiserror::Error)]
enum NoList {
    #[error("the list of models can't be reached")]
    NoReply,
    #[error("the list of models answered {0}")]
    Status(u16),
    #[error("the list of models isn't one")]
    NotAList,
    #[error("the list of models had none")]
    Empty,
    #[error("the list of models couldn't be kept")]
    Kept(#[from] std::io::Error),
}

impl ModelFacts {
    /// None known.
    pub fn new() -> Self {
        Self::default()
    }

    /// These.
    pub fn of(facts: Facts) -> Self {
        Self(Arc::new(RwLock::new(Arc::new(facts))))
    }

    /// The copy from last time, until the list comes, which is fetched now, once the first screen is up.
    pub async fn reading(base: &Base, web: Arc<dyn Downloads>, from: FactsFrom) -> Self {
        let own = Self::new();
        if let Some(cache) = from.cache.clone() {
            // None yet, or unreadable: the fetch makes one.
            let kept = off_thread(move || {
                let kept = std::fs::read(cache).ok()?;
                Some(facts_in(&serde_json::from_slice(&kept).ok()?))
            });
            let kept = kept.await;
            if let Some(facts) = kept {
                own.know(facts);
            }
        }
        let (facts, asked) = (own.clone(), base.clone());
        let fetching = async move {
            let fetch = facts.fetch(&asked, web.as_ref(), &from);
            if let Err(error) = startup(asked.clock(), "model-facts-fetch", fetch).await {
                tracing::warn!(%error, "Could not read the list of models; going on without it");
            }
        };
        let gate = base.after_open.clone();
        (base.background).after_open("ModelFacts.fetch", &base.scope, gate, fetching);
        own
    }

    fn know(&self, facts: Facts) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(facts);
    }

    async fn fetch(
        &self,
        base: &Base,
        web: &dyn Downloads,
        from: &FactsFrom,
    ) -> Result<(), NoList> {
        let asking = async {
            let mut answer = web.get(&from.url, &[]).await.map_err(|_| NoList::NoReply)?;
            if !answer.is_ok() {
                return Err(NoList::Status(answer.status));
            }
            let mut body = Vec::new();
            while let Some(more) = answer.body.next().await {
                body.extend_from_slice(&more.map_err(|_| NoList::NoReply)?);
                if body.len() > MOST {
                    return Err(NoList::NotAList);
                }
            }
            Ok(body)
        };
        let body = within(base.clock(), WITHIN, asking)
            .await
            .ok_or(NoList::NoReply)??;
        let list: Value = serde_json::from_slice(&body).map_err(|_| NoList::NotAList)?;
        let fresh = facts_in(&list);
        if fresh.is_empty() {
            return Err(NoList::Empty);
        }
        self.know(fresh);
        if let Some(cache) = from.cache.clone() {
            let keep = move || {
                let cache = std::path::PathBuf::from(cache);
                if let Some(folder) = cache.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                std::fs::write(&cache, body)
            };
            off_thread(keep).await?;
        }
        Ok(())
    }

    /// The list as it is now, for a look at several of its models.
    pub fn all(&self) -> Arc<Facts> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}
