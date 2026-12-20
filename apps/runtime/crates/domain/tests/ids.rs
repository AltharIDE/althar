//! Ids, held to what the TypeScript answers (vectors/ids.json, written by packages/domain/tests/values/ids.test.ts):
//! every kind with its prefix and brand, which text is an id of a kind, and the ids `newId` makes from the same bytes
//! at the same times; and to what its tests say of them.

use std::collections::HashSet;

use althar_domain::kinds::{Node, Task};
use althar_domain::*;
use serde_json::Value;

const VECTORS: &str = include_str!("vectors/ids.json");

fn cases() -> Vec<Value> {
    serde_json::from_str(VECTORS).expect("the vectors are JSON")
}

fn kind(key: &str) -> IdKind {
    IdKind::ALL
        .iter()
        .copied()
        .find(|kind| kind.key() == key)
        .unwrap_or_else(|| panic!("no kind Ids.{key} in the crate"))
}

fn bytes_of(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
fn has_every_kind_with_its_prefix_and_brand_in_order() {
    let cases = cases();
    let listed = cases.iter().find(|case| case["name"] == "Ids").unwrap();
    let kinds: Vec<(&str, &str, &str)> = IdKind::ALL
        .iter()
        .map(|kind| (kind.key(), kind.prefix(), kind.brand()))
        .collect();
    let expected: Vec<(&str, &str, &str)> = listed["output"]
        .as_array()
        .unwrap()
        .iter()
        .map(|kind| {
            (
                kind[0].as_str().unwrap(),
                kind[1].as_str().unwrap(),
                kind[2].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(kinds, expected);
}

#[test]
fn reads_an_id_of_a_kind_as_the_typescript_does() {
    let mut seen = 0;
    for case in cases() {
        let Some(name) = case["name"].as_str().filter(|name| name.starts_with("is ")) else {
            continue;
        };
        seen += 1;
        let text = case["input"]["text"].as_str().unwrap();
        let of = kind(case["input"]["kind"].as_str().unwrap());
        let is = case["output"].as_bool().unwrap();
        assert_eq!(of.matches(text), is, "{name}");
        assert_eq!(IdKind::of(text) == Some(of), is, "{name}");
        if of == IdKind::Task {
            assert_eq!(TaskId::parse(text).is_ok(), is, "{name}");
            let read = serde_json::from_value::<TaskId>(Value::from(text));
            assert_eq!(read.is_ok(), is, "{name}");
            if let Ok(id) = read {
                assert_eq!(id.to_string(), text, "{name}");
            }
        }
    }
    assert!(seen > 50);
}

/// Makes the vectors' ids with `random` for each run, and checks each against the TypeScript's.
fn makes_the_same_ids(random: impl Fn(&Value) -> Box<dyn Random>) {
    let mut runs: Vec<(String, IdGenerator<Box<dyn Random>>)> = Vec::new();
    let mut seen = 0;
    for case in cases() {
        let Some(name) = case["name"]
            .as_str()
            .filter(|name| name.starts_with("newId "))
        else {
            continue;
        };
        seen += 1;
        let input = &case["input"];
        let run = name.rsplit_once(' ').unwrap().0.to_owned();
        if runs.last().is_none_or(|(last, _)| *last != run) {
            runs.push((run, IdGenerator::new(random(input))));
        }
        let ids = &mut runs.last_mut().unwrap().1;
        let millis = input["millis"].as_i64().unwrap();
        let made = match input["kind"].as_str().unwrap() {
            "task" => ids.new_id::<Task>(millis).unwrap().to_string(),
            "run" => ids.new_id::<kinds::Run>(millis).unwrap().to_string(),
            "workspace" => ids.new_id::<kinds::Workspace>(millis).unwrap().to_string(),
            "nodeAttempt" => ids
                .new_id::<kinds::NodeAttempt>(millis)
                .unwrap()
                .to_string(),
            "folder" => ids.new_id::<kinds::Folder>(millis).unwrap().to_string(),
            "command" => ids.new_id::<kinds::Command>(millis).unwrap().to_string(),
            other => panic!("{name}: no kind {other} in this test"),
        };
        assert_eq!(made, case["output"].as_str().unwrap(), "{name}");
    }
    assert!(seen > 20);
}

#[test]
fn makes_the_ids_the_typescript_makes_of_the_same_bytes_at_the_same_times() {
    // Each id of the bytes the TypeScript drew for it, as they were drawn.
    let drawn: Vec<(String, Vec<u8>)> = cases()
        .iter()
        .filter(|case| case["name"].as_str().unwrap().starts_with("newId "))
        .map(|case| {
            let seed = case["input"]["seed"].to_string();
            (seed, bytes_of(case["input"]["random"].as_str().unwrap()))
        })
        .collect();
    makes_the_same_ids(|input| {
        let seed = input["seed"].to_string();
        let bytes: Vec<u8> = drawn
            .iter()
            .filter(|(of, _)| *of == seed)
            .flat_map(|(_, bytes)| bytes.iter().copied())
            .collect();
        Box::new(ReplayRandom::new(bytes))
    });
}

#[test]
fn draws_the_bytes_the_typescript_draws_from_the_same_seed() {
    makes_the_same_ids(|input| Box::new(SeededRandom::new(input["seed"].as_u64().unwrap())));
    for case in cases() {
        if !case["name"]
            .as_str()
            .unwrap()
            .starts_with("newId from the epoch ")
        {
            continue;
        }
        let step = case["input"]["step"].as_u64().unwrap();
        let mut random = SeededRandom::new(case["input"]["seed"].as_u64().unwrap());
        let mut bytes = [0; 16];
        for _ in 0..=step {
            random.fill(&mut bytes).unwrap();
        }
        assert_eq!(
            bytes.to_vec(),
            bytes_of(case["input"]["random"].as_str().unwrap())
        );
    }
}

#[test]
fn are_a_prefix_an_underscore_and_32_hex_digits() {
    let mut ids = IdGenerator::os();
    let task: TaskId = ids.new_id(1_790_627_663_123).unwrap();
    let run: RunId = ids.new_id(1_790_627_663_123).unwrap();
    assert!(IdKind::Task.matches(&task.to_string()));
    assert!(task.to_string().starts_with("task_0"));
    assert!(IdKind::Run.matches(&run.to_string()));
    assert_eq!(task.kind(), IdKind::Task);
}

#[test]
fn sort_in_the_order_they_were_made() {
    let mut ids = IdGenerator::os();
    let first: TaskId = ids.new_id(0).unwrap();
    let second: TaskId = ids.new_id(1).unwrap();
    let third: TaskId = ids.new_id(60_001).unwrap();
    let mut sorted = [third, first, second];
    sorted.sort();
    assert_eq!(sorted, [first, second, third]);
    let mut texts = [third.to_string(), first.to_string(), second.to_string()];
    texts.sort();
    assert_eq!(
        texts,
        [first.to_string(), second.to_string(), third.to_string()]
    );
}

#[test]
fn are_never_repeated() {
    let mut ids = IdGenerator::os();
    let made: HashSet<_> = (0..500)
        .map(|_| ids.new_id::<Node>(1_790_627_663_123).unwrap())
        .collect();
    assert_eq!(made.len(), 500);
}

#[test]
fn reject_another_kind_of_id_and_anything_malformed() {
    assert!(TaskId::parse("task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b").is_ok());
    assert!(TaskId::parse("run_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b").is_err());
    assert!(TaskId::parse("task_0192F0B3C4D57E8F9A0B1C2D3E4F5A6B").is_err());
    assert!(TaskId::parse("task_0192f0b3").is_err());
    assert!(TaskId::parse("task-0192f0b3c4d57e8f9a0b1c2d3e4f5a6b").is_err());
    assert!(RunId::parse("task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b").is_err());
    let refused = "run_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b"
        .parse::<TaskId>()
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "`run_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b` isn't a TaskId: `task_` and 32 lowercase hex digits"
    );
}

#[test]
fn have_one_prefix_per_kind() {
    let prefixes: HashSet<&str> = IdKind::ALL.iter().map(|kind| kind.prefix()).collect();
    assert_eq!(prefixes.len(), IdKind::ALL.len());
    for prefix in prefixes {
        assert!((2..=5).contains(&prefix.len()), "{prefix}");
        assert!(
            prefix.bytes().all(|byte| byte.is_ascii_lowercase()),
            "{prefix}"
        );
        assert_eq!(
            IdKind::from_prefix(prefix).map(IdKind::prefix),
            Some(prefix)
        );
    }
}

#[test]
fn are_written_and_read_as_their_text() {
    let text = "task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b";
    let id = TaskId::parse(text).unwrap();
    assert_eq!(serde_json::to_string(&id).unwrap(), format!("\"{text}\""));
    assert_eq!(
        serde_json::from_str::<TaskId>(&format!("\"{text}\"")).unwrap(),
        id
    );
    assert!(serde_json::from_str::<RunId>(&format!("\"{text}\"")).is_err());
    assert_eq!(format!("{id:?}"), format!("TaskId({text})"));
    assert_eq!(TaskId::from_bytes(id.bytes()), id);
    assert_eq!(
        WorkspaceId::from_bytes(id.bytes()).to_string(),
        "home_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b"
    );
    assert_eq!(id.bytes()[..2], [0x01, 0x92]);
}

#[test]
fn says_where_no_random_bytes_are_left() {
    let mut ids = IdGenerator::new(ReplayRandom::new([0; 20]));
    assert!(ids.new_id::<Task>(0).is_ok());
    assert!(ids.new_id::<Task>(0).is_err());
}
