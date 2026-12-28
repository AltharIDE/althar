//! What the worktrees' part of the runtime does to real repositories.
#![cfg(unix)]

mod calls;
mod coordinator;
mod folder_calls;
mod local_calls;
mod mending;
mod readers;
mod reading;
mod record_calls;
mod removing;
mod stage;
mod stays;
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
    held(cases, at_least, |_| false).await;
}

/// What makes room in the repository for a worktree put back: a prune there, and here the one record in the way (`restored`).
fn makes_room(args: &Value) -> bool {
    args[0] == "worktree" && args[1] != "add" && args[1] != "repair"
}

/// As a worktree goes for its task to work Local: removed by force there, and here once nothing in it would go with it
/// (`local::letting_go`).
fn lets_go(args: &Value) -> bool {
    let looks = args[0] == "status" && args[3] == "--no-renames";
    makes_room(args) || looks || (args[0] == "rev-list" && args[4] == "--glob=refs/*")
}

/// Failed as the TypeScript's did, with less asked: of what is asked at once, the first to fail leaves unasked what hadn't
/// started, where the TypeScript starts them all first.
fn failed_sooner(ours: &Value, theirs: &Value) -> bool {
    let (Some(asked), Some(all)) = (ours["git"].as_array(), theirs["git"].as_array()) else {
        return false;
    };
    let same = ours.get("failed").is_some() && ours.get("failed") == theirs.get("failed");
    same && !asked.is_empty() && asked.iter().all(|args| all.contains(args))
}

async fn held(cases: &str, at_least: usize, aside: fn(&Value) -> bool) {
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
            let but = |told: &Value| {
                let mut told = told.clone();
                if let Some(git) = told["git"].as_array_mut() {
                    git.retain(|args| !aside(args));
                }
                told
            };
            let (ours, theirs) = (but(made), but(kept));
            if ours != theirs && !failed_sooner(&ours, &theirs) {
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

/// A task's folders and the record at once: links repaired, folders brought back, a quick task's branch, bases found again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_case_keeps_in_the_record_what_the_typescript_does() {
    held(include_str!("../vectors/records.json"), 30, makes_room).await;
}

/// Where a task works: its worktree made, the person's checkout taken, given back, and moved to and from.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_case_places_a_task_as_the_typescript_does() {
    held(include_str!("../vectors/local.json"), 40, lets_go).await;
}
