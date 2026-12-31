//! Held to what the TypeScript says of the same (`apps/runtime/compare/taskWordVectors.test.ts`).

use std::collections::HashMap;

use althar_kit::machine::at_once::at_once_for;
use althar_kit::machine::size::Size;
use althar_rt_store::live::LeftShown;
use serde_json::Value;

use super::*;
use crate::standing::line::Agent;
use crate::standing::line::on_workers::WorkerAtOnce;

fn vectors(kept: &str) -> Vec<Value> {
    serde_json::from_str(kept).unwrap()
}

#[test]
fn what_it_waits_for_of_the_checkout_is_said_as_the_typescript_says_it() {
    let all = vectors(include_str!("../../../../tests/vectors/checkoutWaits.json"));
    assert_eq!(all.len(), 27);
    for vector in all {
        let given = &vector["input"];
        let said = match given.get("ask") {
            Some(ask) => asked_words(&decoded(Some(ask)).unwrap()),
            None => held_words(&given["waits"]),
        };
        assert_eq!(vector["output"], said, "{}", vector["name"]);
    }
}

/// Who holds a place, as the TypeScript's `Holder` has it.
fn holder(of: &Value) -> Holder {
    let own = |key: &str| text_or_none(of, key).map(str::to_owned);
    Holder {
        agent: Agent {
            task_id: own("taskId").unwrap(),
            review: of.get("review") == Some(&Value::Bool(true)),
            helper: own("helper"),
        },
        thread_id: own("threadId"),
        reason: match text(of, "reason") {
            "turn" => Reason::Turn,
            "starting" => Reason::Starting,
            _ => Reason::Background,
        },
        worker_id: None,
    }
}

fn left(of: &Value) -> LeftShown {
    LeftShown {
        name: text_or_none(of, "name").map(str::to_owned),
        label: text(of, "label").to_owned(),
        ended: (!of["ended"].is_null()).then(|| (String::new(), None)),
        ..LeftShown::default()
    }
}

/// The worker it waits for, as the TypeScript's `WorkerLoad` has it.
fn for_worker(on: &Value, named: &HashMap<String, String>) -> ForWorker {
    let holds = on.get("holds").map(|held| held.as_str().map(str::to_owned));
    let of = |task: String| named.get(&task).unwrap_or(&task).clone();
    let running: Vec<String> = serde_json::from_value(on["running"].clone()).unwrap();
    ForWorker {
        name: "The big one".to_owned(),
        holds: (holds
            .clone()
            .filter(|held| held.as_deref() != Some("task_waits")))
        .map(|held| held.map(of)),
        load: Some(Load {
            running,
            at_once: WorkerAtOnce {
                count: on["atOnce"].as_i64().unwrap(),
                own: None,
                machine: at_once_for(Size {
                    cores: 1,
                    memory: 0,
                }),
            },
            is_side_by_side: on["sideBySide"] == Value::Bool(true),
            is_full: true,
            is_updating: on.get("updating").is_some(),
            holds,
        }),
    }
}

#[test]
fn what_it_waits_for_in_up_next_is_said_as_the_typescript_says_it() {
    let all = vectors(include_str!("../../../../tests/vectors/upNextWords.json"));
    assert_eq!(all.len(), 128);
    for vector in all {
        let given = &vector["input"];
        let list = |key: &str| given[key].as_array().unwrap().iter();
        let holders: Vec<Holder> = list("holders").map(holder).collect();
        let running: Vec<LeftShown> = list("left").map(left).collect();
        let named: HashMap<String, String> =
            serde_json::from_value(given["slugs"].clone()).unwrap();
        let automated: Vec<&str> = list("automated").filter_map(Value::as_str).collect();
        let is_automated = |task_id: &str| automated.contains(&task_id);
        let holders: Vec<&Holder> = holders.iter().collect();
        let others: Vec<&Holder> = (holders.iter().copied())
            .filter(|one| is_automated("task_waits") && is_automated(&one.agent.task_id))
            .collect();
        let who = |some: &[&Holder]| who_of(some, &named, |_| running.clone());
        let number = |key: &str| given[key].as_i64().unwrap();
        let waiting = UpNext {
            nth: given["nth"]
                .as_u64()
                .map(|nth| usize::try_from(nth).unwrap()),
            offline: given["offline"] == Value::Bool(true),
            at_once: number("atOnce"),
            configured: number("configured"),
            held: serde_json::from_value(given["held"].clone()).unwrap(),
            who: who(&holders),
            automations: who(&others),
            worker: given.get("worker").map(|on| for_worker(on, &named)),
        };
        assert_eq!(vector["output"], waiting.words(), "{}", vector["name"]);
    }
}
