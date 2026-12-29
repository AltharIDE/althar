//! What turns used, summed as the TypeScript sums it (`apps/runtime/compare/threadVectors.test.ts`).

use althar_rt_place::agents::models::facts::Price;
use serde_json::{Value, json};

use super::took::{
    SessionSpend, TurnSpan, WeekReading, at_list_prices, bounding, spent_of, took_of,
};
use crate::cards::whole;
use crate::json::{is_true, text_or_none};

fn number(said: &Value, key: &str) -> f64 {
    said[key].as_f64().unwrap()
}

fn list<T>(said: &Value, read: impl Fn(&Value) -> T) -> Vec<T> {
    said.as_array().unwrap().iter().map(read).collect()
}

#[test]
fn a_share_and_a_price_are_the_typescripts() {
    let kept = include_str!("../../../tests/vectors/spending.json");
    let vectors: Vec<Value> = serde_json::from_str(kept).unwrap();
    assert!(vectors.len() > 100);
    for vector in vectors {
        let (name, given, said) = (&vector["name"], &vector["input"], &vector["output"]);
        let mut ours = if let Some(readings) = given.get("readings") {
            let readings = list(readings, |one| WeekReading {
                at: number(one, "at"),
                used_percent: number(one, "usedPercent"),
                resets_at: text_or_none(one, "resetsAt").map(str::to_owned),
            });
            let turns = list(&given["turns"], |one| TurnSpan {
                from: number(one, "from"),
                to: number(one, "to"),
                tokens: number(one, "tokens"),
                ours: is_true(one, "ours"),
            });
            let bounding = bounding(&readings, number(given, "from"), number(given, "to"));
            json!({ "took": took_of(&readings, &turns), "bounding": bounding.len() })
        } else if let Some(sessions) = given.get("sessions") {
            let sessions = list(sessions, |one| match one["said"].as_f64() {
                Some(said) => SessionSpend::Said(said),
                None => SessionSpend::Turns(list(&one["turns"], Value::as_f64)),
            });
            let (spent, estimated) = spent_of(&sessions);
            json!({ "spent": spent, "estimated": estimated })
        } else {
            let price = &given["price"];
            let price = (!price.is_null()).then(|| Price {
                input: number(price, "input"),
                output: number(price, "output"),
                cache_read: price.get("cacheRead").and_then(Value::as_f64),
            });
            at_list_prices(text_or_none(given, "usage"), price).into()
        };
        whole(&mut ours);
        assert_eq!(*said, ours, "{name}: {given}");
    }
}
