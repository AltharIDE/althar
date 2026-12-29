//! What the coordinator is told to judge a request, what its answer decides, and how each kind of ask went, held to the
//! TypeScript's (packages/runtime/tests/policy/permissions/judgeVectors.test.ts).
#![cfg(unix)]

mod common;

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::policy::permissions::judge::{
    JudgeInput, Judges, NobodyJudges, Ruling, evidence_of, prompt_of, ruling_in,
};
use althar_rt_place::policy::tally::tally_of;

use common::support::home::{Home, PROJECT, STARTS, long_words, text};
use common::support::vectors;
use common::{json, permission_request, read_as, same};

fn input(judged: &Json) -> JudgeInput {
    let said = |name| read_as(judged.get(name).unwrap());
    JudgeInput {
        project_id: said("projectId"),
        thread_id: said("threadId"),
        task_id: read_as(judged.get("taskId").unwrap()),
        request: permission_request(judged.get("request").unwrap()),
        rules: read_as(judged.get("rules").unwrap()),
        folder: read_as(judged.get("folder").unwrap()),
    }
}

#[test]
fn the_coordinator_is_told_the_request_the_rules_and_the_task() {
    let read = vectors("judge.json");
    for case in read.iter().filter(|case| case.name.starts_with("prompt: ")) {
        let of = long_words(&case.input.text());
        let home = Home::of(&of);
        let judged = input(of.get("judged").unwrap());
        let mine = match evidence_of(&home.beside, &judged).unwrap() {
            None => fields! { "none" => true },
            Some(evidence) => fields! { "prompt" => prompt_of(&judged, &evidence).ok() },
        };
        assert_eq!(mine.text(), case.output.text(), "{}", case.name);
    }
}

#[test]
fn its_answer_is_read_or_the_person_is_asked() {
    let read = vectors("judge.json");
    for case in read.iter().filter(|case| case.name.starts_with("answer: ")) {
        let said = long_words(&case.input.text());
        let (decision, reason) = ruling_in(text(&said));
        let decision = match decision {
            Ruling::Allow => "allow",
            Ruling::Deny => "deny",
            Ruling::Ask => "ask",
        };
        let mine = fields! { "decision" => decision, "reason" => reason };
        assert_eq!(mine.text(), case.output.text(), "{}", case.name);
    }
    let too_long = format!(
        r#"{{"decision":"allow","reason":"a","more":"{}"}}"#,
        "x".repeat(8000)
    );
    assert_eq!(ruling_in(&too_long).0, Ruling::Ask);
}

#[tokio::test]
async fn with_nobody_to_judge_the_person_is_asked() {
    let read = vectors("judge.json");
    let judged = input(read[0].input.get("judged").unwrap());
    assert_eq!(NobodyJudges.judge(judged).await.decision, Ruling::Ask);
}

#[test]
fn each_kind_of_ask_is_counted_as_it_went() {
    for case in vectors("tally.json") {
        let home = Home::of(&case.input);
        let mine = json(&tally_of(&home.beside, PROJECT, STARTS).unwrap());
        same(&case.name, &mine, &case.output);
    }
}
