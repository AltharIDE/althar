//! What the worktrees' part of the runtime does to real repositories.
#![cfg(unix)]

mod calls;
mod coordinator;
mod folder_calls;
mod readers;
mod reading;
mod removing;
mod stage;
mod work_kept;

use serde_json::Value;
use stage::run_case;

/// What `KEEPING_IGNORED` puts in a switch the TypeScript makes without it: work is lost there (`work_kept`).
const OURS: &str = "--no-overwrite-ignore";
/// The cases the TypeScript loses work in, which `work_kept` holds the Rust to another answer in.
const LOSES_WORK: [&str; 1] = ["a checkout with an ignored file in the way"];

/// Every case of packages/runtime/tests/workspace/worktrees/vectors kept in a file run on a repository made by the same steps: the git it
/// asks for, what it answers and what is on the disk after are the TypeScript's.
async fn does_as_the_typescript_does(cases: &str, at_least: usize) {
    let cases: Vec<Value> = serde_json::from_str(cases).expect("the vectors are JSON");
    assert!(cases.len() > at_least, "only {} cases", cases.len());
    let mut differ = Vec::new();
    for case in &cases {
        let name = case["name"].as_str().expect("a name");
        if LOSES_WORK.contains(&name) {
            continue;
        }
        let made = run_case(&case["input"], OURS).await;
        let kept = case["output"].as_array().expect("answers");
        assert_eq!(made.len(), kept.len(), "{name}");
        let calls = case["input"]["calls"].as_array().expect("calls").iter();
        let calls = calls.filter(|call| call[0] != "step");
        for ((call, made), kept) in calls.zip(&made).zip(kept) {
            if made != kept {
                differ.push(format!(
                    "{name}: {call}\n  TypeScript: {kept}\n  Rust:       {made}"
                ));
            }
        }
    }
    assert!(
        differ.is_empty(),
        "{} calls differ from the TypeScript:\n{}",
        differ.len(),
        differ[..differ.len().min(12)].join("\n")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_case_does_to_a_repository_what_the_typescript_does() {
    does_as_the_typescript_does(include_str!("../vectors/worktrees.json"), 50).await;
}

/// The coordinator's copies, and another task's change.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_case_does_beside_a_tasks_own_folder_what_the_typescript_does() {
    does_as_the_typescript_does(include_str!("../vectors/folders.json"), 25).await;
}
