//! The rules held to the TypeScript's on a corpus of commands no person would write, each asked every question the runtime
//! asks (packages/runtime/tests/policy/rules/ruleVectors.test.ts, with `ALTHAR_WRITE_VECTORS=1`).

#[path = "support/disk.rs"]
mod disk;

use std::sync::Arc;

use althar_rules::always::{AlwaysDecision, AlwaysScope, always_of, always_rule_of, tally_kind_of};
use althar_rules::context::RuleContext;
use althar_rules::decide::{decide, decide_inside};
use althar_rules::effort::Effort;
use althar_rules::git_runs::git_runs_of;
use althar_rules::irreversible::{irreversible_of, lasting_kept};
use althar_rules::reader::{ReaderOptions, decide_reader};
use althar_rules::request::PermissionRequest;
use althar_rules::shell;
use althar_rules::system::{Machine, Platform};
use disk::MadeDisk;
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};

/// One vector. Its input stays as written, since the first path a request names is the one a reason says.
#[derive(Debug, Deserialize)]
struct Case {
    name: String,
    input: Box<RawValue>,
    output: Value,
}

/// What every command is asked in: the contexts, the readers and the disk.
#[derive(Debug, Deserialize)]
struct Asked {
    contexts: Vec<RuleContext>,
    readers: Vec<ReaderOptions>,
    disk: MadeDisk,
}

/// The computer the corpus is asked on.
fn machine(disk: MadeDisk) -> Machine {
    Machine {
        platform: Platform::Linux,
        home: "/home/ada".to_owned(),
        cwd: "/repo/packages/runtime".to_owned(),
        drives: Vec::new(),
        temp: "/tmp".to_owned(),
        disk: Arc::new(disk),
    }
}

fn running(command: &str) -> PermissionRequest {
    let request =
        json!({"title": command, "kind": "execute", "paths": [], "rawInput": {"command": command}});
    serde_json::from_str(&request.to_string()).expect("a request")
}

/// The same answer, `=` where it says the command itself.
fn written(answer: Value, command: &str) -> Value {
    match answer {
        Value::String(said) if said == command => json!("="),
        Value::Array(each) => each.into_iter().map(|one| written(one, command)).collect(),
        Value::Object(fields) => fields
            .into_iter()
            .map(|(name, one)| (name, written(one, command)))
            .collect(),
        other => other,
    }
}

/// Every question about a request, in the order the TypeScript asks them.
fn answers_to(request: &PermissionRequest, asked: &Asked, machine: &Machine) -> Vec<Value> {
    let [plain, allowed, ..] = asked.contexts.as_slice() else {
        panic!("the corpus is asked in contexts");
    };
    let mut answers: Vec<Value> = Vec::new();
    answers.extend(
        asked
            .contexts
            .iter()
            .map(|one| json!(decide(request, one, machine))),
    );
    answers.extend(
        asked
            .readers
            .iter()
            .map(|one| json!(decide_reader(request, one, machine))),
    );
    answers.extend([
        json!(decide_inside(request, Some(allowed), machine)),
        json!(always_of(request, plain, machine)),
        json!(tally_kind_of(request, plain, machine)),
        json!(lasting_kept(request, allowed, machine)),
        json!(irreversible_of(request, allowed, machine)),
    ]);
    answers
}

const QUESTIONS: [&str; 18] = [
    "decide: plain",
    "decide: allowed",
    "decide: coordinator",
    "decide: windows",
    "decide: mac",
    "decideReader: plain",
    "decideReader: trusted",
    "decideReader: contained",
    "decideReader: offline",
    "decideInside",
    "alwaysOf",
    "tallyKindOf",
    "lastingKept",
    "irreversibleOf",
    "gitRunsOf",
    "shortCommand",
    "programOf",
    "readsWeb",
];

/// What the Rust answers otherwise than the TypeScript, of some cases.
fn failures_of(cases: &[Case], asked: &Asked, machine: &Machine, kept: &[Value]) -> Vec<String> {
    let mut failures = Vec::new();
    for Case {
        name,
        input,
        output,
    } in cases
    {
        let (command, answers) = if name.starts_with('c') {
            let command: String = serde_json::from_str(input.get()).expect("a command");
            let mut answers = answers_to(&running(&command), asked, machine);
            answers.extend([
                json!(git_runs_of(&command, &asked.contexts[0], machine)),
                json!(shell::short_command(&command)),
                json!(shell::program_of(&command)),
                json!(shell::reads_web(&command)),
            ]);
            (command, answers)
        } else {
            let request: PermissionRequest = serde_json::from_str(input.get()).expect("a request");
            let answers = answers_to(&request, asked, machine);
            (request.title, answers)
        };
        let command = command.trim_matches(althar_kit::js::is_space);
        let places = output.as_array().expect("each answer's place");
        assert_eq!(places.len(), answers.len(), "{name}");
        for ((place, answer), question) in places.iter().zip(answers).zip(QUESTIONS) {
            let place = place.as_u64().and_then(|at| usize::try_from(at).ok());
            let typescript = place.and_then(|at| kept.get(at)).expect("an answer");
            let rust = written(answer, command);
            if rust != *typescript {
                failures.push(format!(
                    "{name} {question}\n  input:      {input}\n  TypeScript: {typescript}\n  Rust:       {rust}"
                ));
            }
        }
    }
    failures
}

fn hold(vectors: &str, least: usize) {
    let cases: Vec<Case> = serde_json::from_str(vectors).expect("the vectors are JSON");
    let [first, cases @ .., last] = cases.as_slice() else {
        panic!("the vectors say what they were asked in first, and the answers last");
    };
    let asked: Asked = serde_json::from_str(first.input.get()).expect("what they are asked in");
    let machine = machine(asked.disk.clone());
    let kept = last.output.as_array().expect("the answers");
    assert!(
        cases.len() >= least,
        "the vectors hold {} cases",
        cases.len()
    );
    // Each question is its own, so the cases go out to a few threads.
    let failures: Vec<String> = std::thread::scope(|scope| {
        let parts: Vec<_> = cases
            .chunks(cases.len().div_ceil(4))
            .map(|part| scope.spawn(|| failures_of(part, &asked, &machine, kept)))
            .collect();
        parts
            .into_iter()
            .flat_map(|part| part.join().expect("no question panics"))
            .collect()
    });
    assert!(
        failures.is_empty(),
        "{} answers of {} cases differ from the TypeScript's:\n{}",
        failures.len(),
        cases.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn answers_a_corpus_of_commands_as_the_typescript_does() {
    hold(include_str!("vectors/corpus.json"), 3_000);
}

#[test]
fn reads_each_command_as_the_typescript_does() {
    let cases: Vec<Case> =
        serde_json::from_str(include_str!("vectors/parsed.json")).expect("the vectors are JSON");
    let asked: Vec<Case> =
        serde_json::from_str(include_str!("vectors/corpus.json")).expect("the vectors are JSON");
    let asked: Asked = serde_json::from_str(asked[0].input.get()).expect("what they are asked in");
    let machine = machine(asked.disk);
    assert!(cases.len() >= 300);
    for case in cases {
        let command: String = serde_json::from_str(case.input.get()).expect("a command");
        let effort = Effort::default();
        let always = always_of(&running(&command), &asked.contexts[0], &machine);
        let rules = [AlwaysDecision::Allow, AlwaysDecision::Never]
            .map(|decision| AlwaysScope::ALL.map(|scope| always_rule_of(&always, decision, scope)));
        let answer = json!([
            shell::parse(&command, &effort),
            shell::split(&command, &effort),
            rules
        ]);
        assert_eq!(answer, case.output, "{command}");
    }
}

/// A longer corpus than is kept, from `ALTHAR_FUZZ`, a file `ruleVectors.test.ts`'s `keep` wrote.
#[test]
#[ignore = "needs a file made for it"]
fn answers_a_longer_corpus() {
    let file = std::env::var("ALTHAR_FUZZ").expect("ALTHAR_FUZZ names a file");
    hold(&std::fs::read_to_string(file).expect("the file reads"), 1);
}
