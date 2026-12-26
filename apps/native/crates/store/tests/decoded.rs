//! The store's wire held to the contract's schemas: tests/vectors/decoded.json is objects and reads as a newer
//! workspace may send them, each beside what the schemas decode it as (apps/native/scripts/storeVectors.ts says how
//! they are made). The store must read each as the TypeScript store is given it: only each struct's own fields, an
//! item of a kind it doesn't know as null, a call of one left out, what is gone of a kind it doesn't know as `unknown`,
//! a restart for a reason it doesn't know as `unknown`.

use althar_store::wire::{CollectionRead, FeedObject, HeardEvent};
use serde_json::{Value, json};

fn read_value(read: CollectionRead) -> Value {
    let members =
        |members: Vec<FeedObject>| members.iter().map(FeedObject::to_json).collect::<Vec<_>>();
    match read {
        CollectionRead::Range {
            members: list,
            from,
            version,
            log,
            restarted,
        } => {
            let mut value = json!({ "_tag": "Range", "members": members(list), "from": from, "version": version, "log": log });
            if let Some(restarted) = restarted {
                value["restarted"] = json!(restarted);
            }
            value
        }
        CollectionRead::Changes {
            members: list,
            version,
            log,
        } => json!({ "_tag": "Changes", "members": members(list), "version": version, "log": log }),
        CollectionRead::NotFound => json!({ "_tag": "NotFound" }),
        CollectionRead::Unknown => json!({ "_tag": "Unknown" }),
    }
}

/// An event as the store reads it, and what the schemas decode, of the fields it reads: of a change, all but what a
/// rename says; of an event other than a change or a restart, nothing.
fn event_values(event: HeardEvent, decoded: &Value) -> (Value, Value) {
    let mut expected = decoded.clone();
    let read = match event {
        HeardEvent::Changed(changed) => {
            if let Some(fields) = expected.as_object_mut() {
                fields.remove("renamedTo");
                fields.remove("renamedByAgent");
            }
            let mut value = json!({
                "_tag": "Changed", "cursor": changed.cursor, "log": changed.log, "sequence": changed.sequence,
                "checkpoint": changed.checkpoint, "aggregateType": changed.aggregate_type,
                "aggregateId": changed.aggregate_id, "projectId": changed.project_id, "threadId": changed.thread_id,
            });
            if let Some(objects) = changed.objects {
                value["objects"] = objects.iter().map(FeedObject::to_json).collect();
            }
            if let Some(command) = changed.command {
                value["command"] = json!(command);
            }
            value
        }
        HeardEvent::SnapshotRequired(restart) => json!({
            "_tag": "SnapshotRequired", "log": restart.log, "why": restart.why, "position": restart.position,
        }),
        HeardEvent::Other => {
            if !matches!(
                decoded["_tag"].as_str(),
                Some("Changed" | "SnapshotRequired")
            ) {
                expected = json!({ "_tag": "Other" });
            }
            json!({ "_tag": "Other" })
        }
    };
    (read, expected)
}

#[test]
fn reads_what_a_newer_workspace_sends_as_the_contracts_schemas_decode_it() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/decoded.json");
    let vectors: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("decoded.json")).expect("JSON");
    assert!(vectors.len() > 100, "{} vectors", vectors.len());
    let mut differ = Vec::new();
    for (at, vector) in vectors.iter().enumerate() {
        let sent = vector["sent"].clone();
        let mut expected = vector["decoded"].clone();
        let read = match vector["of"].as_str() {
            Some("object") => FeedObject::from_json(sent)
                .map(|object| object.map_or(Value::Null, |object| object.to_json())),
            Some("event") => serde_json::from_value::<HeardEvent>(sent)
                .map(|event| {
                    let (read, of_it) = event_values(event, &expected);
                    expected = of_it;
                    read
                })
                .map_err(|error| error.to_string()),
            _ => serde_json::from_value::<CollectionRead>(sent)
                .map(read_value)
                .map_err(|error| error.to_string()),
        };
        match read {
            Ok(read) if read == expected => {}
            Ok(read) => differ.push(format!(
                "{at}: read as {read}\n  the schemas decode {expected}"
            )),
            Err(why) => differ.push(format!("{at}: not read: {why}")),
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} read otherwise than the schemas decode them:\n{}",
        differ.len(),
        vectors.len(),
        differ.join("\n")
    );
}

/// What `apps/native/crates/app`'s connection took out itself before the store read it, read by the store alone.
#[test]
fn an_item_of_a_kind_it_doesnt_know_is_null_and_a_call_of_one_left_out() {
    let item = |kind: &str| json!({ "kind": "item", "id": "i", "threadId": "t", "at": 1, "item": { "kind": kind, "sequence": 1 } });
    let read = serde_json::from_value::<CollectionRead>(json!({
        "_tag": "Range", "from": null, "version": 1, "log": "l",
        "members": [item("a_kind_from_later"), item("user_message")]
    }))
    .map(read_value)
    .expect("read");
    assert_eq!(read["members"][0]["item"], Value::Null);
    assert_eq!(read["members"][1]["item"]["kind"], "user_message");

    let card = FeedObject::from_json(json!({
        "kind": "card", "id": "c", "projectId": "p", "at": 1, "task": null, "onHome": true, "settled": false,
        "turnsAt": null, "calls": [{ "kind": "question", "id": "q" }, { "kind": "a_call_from_later", "id": "r" }]
    }))
    .expect("card")
    .expect("a kind it knows")
    .to_json();
    let kinds: Vec<&Value> = card["calls"]
        .as_array()
        .expect("calls")
        .iter()
        .map(|call| &call["kind"])
        .collect();
    assert_eq!(kinds, [&json!("question")]);
}
