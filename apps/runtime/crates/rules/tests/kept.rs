//! The rules held to the TypeScript's own tests of them: every call the tests under packages/runtime/tests/policy make of
//! a rule, kept with all it answered (packages/runtime/tests/support/heldRules.ts, with `ALTHAR_WRITE_VECTORS=1`), asked
//! again here.

mod support;

use support::{Asking, Case, World};

/// Asks a file's calls in order, each on the disk said last before it.
fn hold(vectors: &str, least: usize) {
    let cases: Vec<Case> = serde_json::from_str(vectors).expect("the vectors are JSON");
    let [machine, cases @ ..] = cases.as_slice() else {
        panic!("the vectors say what computer they were made on first");
    };
    let mut asking = Asking {
        computer: serde_json::from_str(machine.input.get()).expect("a computer"),
        world: World::default(),
        contexts: machine.output.as_array().expect("the contexts").clone(),
    };
    let mut failures = Vec::new();
    let mut calls = 0;
    for Case {
        name,
        input,
        output,
    } in cases
    {
        let asked = name.split(' ').next().unwrap_or(name);
        if asked == "disk" {
            asking.world = serde_json::from_str(input.get()).expect("a world");
            continue;
        }
        calls += 1;
        let (answer, unasked) = asking.answer(asked, input);
        if answer != *output || !unasked.is_empty() {
            failures.push(format!(
                "{name}\n  input:      {input}\n  TypeScript: {output}\n  Rust:       {answer}\n  looked up:  {unasked:?}"
            ));
        }
    }
    assert!(calls >= least, "the vectors hold every call: only {calls}");
    assert!(
        failures.is_empty(),
        "{} of {calls} calls differ from the TypeScript:\n{}",
        failures.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

macro_rules! kept {
    ($($test:ident: $file:literal, $least:literal;)*) => {
        $(#[test]
        fn $test() {
            hold(include_str!(concat!("vectors/", $file, ".json")), $least);
        })*
    };
}

kept! {
    artifact_chat_folder: "artifactChatFolder", 10;
    automation_words: "automationWords", 5;
    command_rules: "commandRules", 10;
    mcp_acts: "mcpActs", 30;
    misread_commands: "misreadCommands", 200;
    push_guard: "pushGuard", 5;
    reader_and_shell_edges: "readerAndShellEdges", 200;
    reader_edges: "readerEdges", 10;
    reads_web: "readsWeb", 20;
    rules: "rules", 1000;
    rules_readings: "rulesReadings", 50;
    shell_parsing_edges: "shellParsingEdges", 10;
    sandbox_boundary: "sandboxBoundary", 20;
    sandbox_reach: "sandboxReach", 100;
    trusted_reader: "trustedReader", 100;
}
