//! What every call of the workspace's API decides for a member of an organization, held to the TypeScript
//! (packages/runtime/tests/policy/permissions/callAccess.test.ts, with `ALTHAR_WRITE_VECTORS=1`).

use std::convert::Infallible;

use althar_access::{Actor, Index, Refusal, decode_list};
use althar_rules::call_access::{ActsOn, CallAccess, CallDecision, Located, Locator, decide_call};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
struct Case {
    name: String,
    input: Value,
    output: Value,
}

/// What a call is asked with.
#[derive(Debug, Deserialize)]
struct Ask {
    payload: Value,
    now: f64,
    #[serde(default)]
    context: Context,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Context {
    task_owner: Option<String>,
    repositories: Option<Vec<String>>,
}

fn text(value: &Value) -> String {
    value.as_str().expect("text").to_owned()
}

fn actor(value: &Value) -> Actor {
    let id = text(&value["id"]);
    match value["kind"].as_str() {
        Some("person") => Actor::Person(id),
        _ => Actor::ServiceAccount(id),
    }
}

/// What a call needs, as the TypeScript's table writes it.
fn written(access: CallAccess) -> Value {
    match access {
        CallAccess::Open => json!({"kind": "open"}),
        CallAccess::Visible => json!({"kind": "visible"}),
        CallAccess::Personal => json!({"kind": "personal"}),
        CallAccess::Organization(permission) => {
            json!({"kind": "organization", "permission": permission.name()})
        }
        CallAccess::Project(permission, from) => {
            json!({"kind": "project", "permission": permission.name(), "from": from})
        }
    }
}

/// The project a call names, on a store with nothing in it.
fn project(from: Locator, payload: &Value) -> Result<Option<String>, Infallible> {
    Ok(match from.located(payload) {
        Located::Project(id) => Some(id.to_owned()),
        Located::Row { .. } | Located::Nowhere => None,
    })
}

const LOCATORS: [Locator; 16] = [
    Locator::Project,
    Locator::Task,
    Locator::Thread,
    Locator::Plan,
    Locator::Item,
    Locator::Attention,
    Locator::IssueDraft,
    Locator::ReviewDraft,
    Locator::IssueChanges,
    Locator::Automation,
    Locator::Canvas,
    Locator::Terminal,
    Locator::Launch,
    Locator::PreviewSocket,
    Locator::WorkerSnapshot,
    Locator::Picture,
];

struct Asked {
    index: Index,
    actors: Vec<Actor>,
    asks: Vec<Ask>,
}

impl Asked {
    fn of(input: &Value) -> Self {
        Self {
            index: Index::new(decode_list(&input["list"], "list").expect("a list")),
            actors: input["actors"]
                .as_array()
                .expect("actors")
                .iter()
                .map(actor)
                .collect(),
            asks: serde_json::from_value(input["asks"].clone()).expect("what is asked"),
        }
    }

    fn decide(&self, actor: &Actor, call: &str, ask: &Ask) -> CallDecision {
        let acts_on = ActsOn {
            task_owner: ask.context.task_owner.clone(),
            repositories: ask.context.repositories.clone(),
        };
        let found = |from| project(from, &ask.payload);
        let Ok(decided) = decide_call(&self.index, actor, call, acts_on, ask.now, found);
        decided
    }
}

fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("vectors/callAccess.json")).expect("the vectors are JSON")
}

#[test]
fn decides_every_call_as_the_typescript_does() {
    let cases = cases();
    let [first, cases @ .., last] = cases.as_slice() else {
        panic!("the vectors say what was asked first, and each way it was decided last");
    };
    let ways = last.output.as_array().expect("each way calls decide");
    let asked = Asked::of(&first.input);
    let mut calls = 0;
    let mut locators = 0;
    for Case {
        name,
        input,
        output,
    } in cases
    {
        if let Some(named) = name.strip_prefix("locator ") {
            let locator = LOCATORS
                .into_iter()
                .find(|each| json!(each) == json!(named));
            let locator = locator.unwrap_or_else(|| panic!("{named} is no locator"));
            assert_eq!(
                json!({"field": locator.field(), "table": locator.table()}),
                *output
            );
            locators += 1;
            continue;
        }
        let access = CallAccess::of(name).unwrap_or_else(|| panic!("{name} isn't known"));
        assert_eq!(written(access), *input, "{name}");
        let decided = |actor: &Actor, ask: &Ask| match asked.decide(actor, name, ask) {
            CallDecision::Allowed => json!("allowed"),
            CallDecision::AllowedOnly(projects) => json!(projects),
            CallDecision::Refused(why) => json!(why),
        };
        let decisions: Vec<Vec<Value>> = asked
            .actors
            .iter()
            .map(|actor| asked.asks.iter().map(|ask| decided(actor, ask)).collect())
            .collect();
        let way = output
            .as_u64()
            .and_then(|at| ways.get(usize::try_from(at).ok()?));
        assert_eq!(Some(&json!(decisions)), way, "{name}");
        calls += 1;
    }
    assert!(calls >= 361, "every call is held: only {calls}");
    assert_eq!(locators, LOCATORS.len());
}

#[test]
fn refuses_a_call_it_doesnt_know() {
    let asked = Asked::of(&cases()[0].input);
    let owner = &asked.actors[1];
    let refused = CallDecision::Refused(Refusal::NotPermitted);
    for call in ["", "toString", "constructor", "status", "Status "] {
        assert_eq!(CallAccess::of(call), None);
        assert_eq!(asked.decide(owner, call, &asked.asks[0]), refused);
    }
}

#[test]
fn writes_a_decision_as_the_typescript_does() {
    let only = CallDecision::AllowedOnly(vec!["proj_1".to_owned()]);
    assert_eq!(json!(CallDecision::Allowed), json!({"allowed": true}));
    assert_eq!(json!(only), json!({"allowed": true, "only": ["proj_1"]}));
    let refused = CallDecision::Refused(Refusal::ListExpired);
    assert_eq!(
        json!(refused),
        json!({"allowed": false, "reason": "list_expired"})
    );
}
