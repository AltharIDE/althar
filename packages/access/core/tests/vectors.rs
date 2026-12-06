//! The rules answer as the TypeScript they replaced did: every case in `vectors.json` is a request the old rules
//! answered, with their answer. A list a case asks of is indexed once, and the case asks of it by its handle.

use althar_access::ops::Engine;
use serde_json::{Map, Value, json};

/// Alike as JSON: keys in any order, arrays in theirs, and a number by its value however it was kept.
fn alike(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| alike(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| alike(a, b)))
        }
        _ => a == b,
    }
}

#[test]
fn the_rules_answer_as_the_typescript_did() {
    let vectors: Value = serde_json::from_str(include_str!("vectors.json")).unwrap();
    let mut engine = Engine::default();
    let handles: Vec<Value> = vectors["lists"]
        .as_array()
        .unwrap()
        .iter()
        .map(|list| {
            let request = json!({ "op": "index", "list": list });
            engine.call(request.to_string().as_bytes()).unwrap()["handle"].clone()
        })
        .collect();

    let cases = vectors["cases"].as_array().unwrap();
    assert!(cases.len() > 500, "the cases are all here");
    let mut wrong = Vec::new();
    for (at, case) in cases.iter().enumerate() {
        let mut request: Map<String, Value> = case["args"].as_object().unwrap().clone();
        request.insert("op".into(), case["op"].clone());
        if let Some(list) = case.get("list").and_then(Value::as_u64) {
            request.insert("handle".into(), handles[list as usize].clone());
        }
        let answer = engine.call(Value::Object(request).to_string().as_bytes());
        let expected = &case["answer"];
        let right = match &answer {
            Ok(answer) => *expected != json!({ "error": true }) && alike(answer, expected),
            Err(_) => *expected == json!({ "error": true }),
        };
        if !right {
            wrong.push(format!(
                "case {at} ({}): expected {expected}, got {answer:?}",
                case["op"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} cases differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong[..wrong.len().min(10)].join("\n")
    );
}
