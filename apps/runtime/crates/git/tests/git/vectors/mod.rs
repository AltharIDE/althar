//! The crate held to the TypeScript, case for case: each vector is what kit/git makes of an input
//! (packages/runtime/tests/kit/git/vectors), and what the Rust makes of the same must be the same. `commands.json` is each
//! command as the program itself is started and how the runner was asked for it, `answers.json` what is made of git's
//! answers and failures, and `parsers.json` what is read of a text or a link's files.

#[cfg(unix)]
mod calls;
mod parsers;
#[cfg(unix)]
mod stage;

use serde_json::Value;

/// Each case of a file whose input a function makes another output of than the TypeScript, told all at once.
fn held(cases: &[Value], made: impl Iterator<Item = Value>) {
    let mut differ = Vec::new();
    for (case, made) in cases.iter().zip(made) {
        if made != case["output"] {
            differ.push(format!(
                "{}\n  input:      {}\n  TypeScript: {}\n  Rust:       {made}",
                case["name"], case["input"], case["output"]
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} cases differ from the TypeScript:\n{}",
        differ.len(),
        cases.len(),
        differ
            .iter()
            .take(20)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// What the TypeScript does with a prune, which forgets worktrees of the person's too: done another way, and held where it is
/// (place/tests/worktrees/work_kept.rs).
const ANOTHER_WAY: [&str; 2] = ["restoreWorktree", "restoreDetachedWorktree"];

fn cases(file: &str) -> Vec<Value> {
    let mut cases: Vec<Value> = serde_json::from_str(file).expect("the vectors are JSON");
    cases.retain(|case| {
        let of = case["input"]["fn"].as_str();
        of.is_none_or(|of| !ANOTHER_WAY.contains(&of))
    });
    cases
}

#[cfg(unix)]
mod commands {
    use super::stage::{How, run_case};
    use super::{cases, held};

    #[tokio::test]
    async fn every_command_is_started_as_the_typescript_starts_it() {
        let cases = cases(include_str!("../../vectors/commands.json"));
        assert!(cases.len() > 150, "only {} cases", cases.len());
        let mut made = Vec::new();
        for case in &cases {
            made.push(run_case(&case["input"], How::Recorded).await);
        }
        held(&cases, made.into_iter());
    }

    #[tokio::test]
    async fn every_answer_of_gits_comes_to_what_the_typescript_makes_of_it() {
        let cases = cases(include_str!("../../vectors/answers.json"));
        assert!(cases.len() > 2_000, "only {} cases", cases.len());
        let mut made = Vec::new();
        for case in &cases {
            let mut told = run_case(&case["input"], How::HandedOver).await;
            // Which git ran, past the hooks turned off.
            let asked = told["asked"].as_array().expect("commands").iter();
            let args = asked.map(|asked| asked["args"].as_array().expect("arguments")[2..].into());
            let asked: Vec<serde_json::Value> = args.collect();
            let answer = told["answer"].take();
            made.push(serde_json::json!({ "asked": asked, "answer": answer }));
        }
        held(&cases, made.into_iter());
    }
}
