//! How a model is named where several agents' meet, who makes it, what the list knows of it, and which is the lighter
//! (packages/runtime/tests/agents/models/modelNameVectors.test.ts).

use std::path::PathBuf;

use althar_agents::registry::{Adapters, Registry};
use althar_agents::system::Computer;
use althar_rt_place::agents::models::facts::{fact_for, facts_in};
use althar_rt_place::agents::models::maker::{maker_of, model_key};
use althar_rt_place::agents::models::missed::missed_words;
use althar_rt_place::agents::models::moves::{Lighter, lighter_of, used_percent};
use althar_rt_place::agents::models::names::{
    Named, is_agent_default, known_model_name, model_name,
};
use serde_json::{Value, json};

use crate::models::fact_json;
use crate::support::{numbers, same, vectors};

const VECTORS: &str = include_str!("../vectors/model-names.json");

#[test]
fn models_are_named_as_the_typescript_names_them() {
    let cases = vectors(VECTORS);
    let list = cases.iter().find(|(name, ..)| name == "list: a list");
    let facts = facts_in(&list.unwrap().1);
    let packages = PathBuf::from("/nowhere");
    let registry = Registry::new(Computer::here(), Adapters::new("node", packages)).unwrap();
    for (name, input, output) in cases {
        let (kind, _) = name.split_once(':').unwrap_or((&name, ""));
        let mine = match kind {
            "list" => {
                let facts = facts_in(&input);
                let each = facts
                    .iter()
                    .map(|(tail, fact)| (tail.clone(), fact_json(fact)));
                Value::Object(each.collect())
            }
            "model" => {
                let id = input["agentId"].as_str().unwrap();
                let agent = registry.agents().iter().find(|agent| agent.id == id);
                let agent = agent.unwrap();
                let called = Named {
                    id,
                    name: &agent.name,
                };
                let model = Named {
                    id: input["id"].as_str().unwrap(),
                    name: input["name"].as_str().unwrap(),
                };
                let fact = fact_for(&facts, called, model);
                json!({
                    "name": model_name(&agent.name, model),
                    "known": known_model_name(called, model),
                    "default": is_agent_default(model.name),
                    "fact": fact.map(|fact| &fact.slug),
                    "key": model_key(fact, called, model),
                    "maker": maker_of(fact, Some(agent), Some(model)),
                    "said": maker_of(None, None, Some(model)),
                })
            }
            "used" => json!(used_percent(input.as_f64().unwrap())),
            "missed" => json!(missed_words(input.as_i64().unwrap())),
            _ => {
                let one = |one: &Value| (one["intelligence"].as_f64(), one["blocked"] == true);
                let all = input["models"].as_array().unwrap();
                let all: Vec<Lighter<'_>> = all
                    .iter()
                    .map(|model| Lighter {
                        id: model["id"].as_str().unwrap(),
                        intelligence: one(model).0,
                        blocked: one(model).1,
                    })
                    .collect();
                json!(lighter_of(input["current"].as_f64(), &all).map(|one| one.id))
            }
        };
        same(&name, &numbers(mine), &numbers(output));
    }
}
