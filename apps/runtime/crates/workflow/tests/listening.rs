//! What a look at a pull request judges by itself, held to the TypeScript's
//! (packages/runtime/tests/workflow/changes/listeningVectors.test.ts).

use std::collections::HashSet;

use althar_connectors::model::{Check, CodeHost, Hosting, Product};
use althar_connectors::testing::{FakeService, FakeServiceOptions};
use althar_rt_workflow::changes::checks::after_others;
use althar_rt_workflow::changes::others::{Agent, agent_of, asked_in, fixes_code};
use serde_json::{Value, json};

fn text(of: &Value) -> &str {
    of.as_str().unwrap()
}

fn hosting(input: &Value) -> &'static Hosting {
    let product: Product = serde_json::from_value(input["product"].clone()).unwrap();
    FakeService::new(FakeServiceOptions::of(product)).hosting()
}

fn said(agent: &Agent) -> Value {
    json!({ "login": agent.login, "name": agent.name })
}

fn asked(input: &Value) -> Value {
    let bot = |bot: &Value| Agent {
        login: text(&bot["login"]).to_owned(),
        name: text(&bot["name"]).to_owned(),
    };
    let bots: Vec<Agent> = input["bots"].as_array().unwrap().iter().map(bot).collect();
    let asked = asked_in(hosting(input), text(&input["body"]), &bots);
    asked.as_ref().map_or(Value::Null, said)
}

fn agent(input: &Value) -> Value {
    let agent = agent_of(text(&input["login"]), input["name"].as_str());
    let pushers = input["pushers"].as_array().unwrap().iter();
    let pushers: Vec<Agent> = pushers.map(|login| agent_of(text(login), None)).collect();
    let mut says = said(&agent);
    says["fixes"] = json!(fixes_code(hosting(input), &agent, &pushers));
    says
}

fn behind(input: &Value) -> Value {
    let all: Vec<Check> = serde_json::from_value(input["all"].clone()).unwrap();
    let troubled: HashSet<String> = serde_json::from_value(input["troubled"].clone()).unwrap();
    let counted = usize::try_from(input["counted"].as_u64().unwrap()).unwrap();
    let counted: Vec<&Check> = all[all.len() - counted..].iter().collect();
    let behind = after_others(&counted, &all, &troubled);
    behind.iter().map(|check| check.name.as_str()).collect()
}

#[test]
fn a_look_judges_as_the_typescript_does() {
    let all: Vec<Value> = serde_json::from_str(include_str!("vectors/listening.json")).unwrap();
    assert!(all.len() > 150);
    for one in &all {
        let (name, input, output) = (text(&one["name"]), &one["input"], &one["output"]);
        let mine = match name.split(':').next().unwrap() {
            "asked" => asked(input),
            "agent" => agent(input),
            "behind" => behind(input),
            kind => panic!("nothing says {kind}"),
        };
        assert_eq!(&mine, output, "{name}");
    }
}
