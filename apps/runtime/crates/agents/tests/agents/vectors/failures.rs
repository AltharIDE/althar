//! Why an agent failed, as the TypeScript reads it (`provider-adapters/tests/vectors/failureVectors.test.ts`).

#[cfg(unix)]
use althar_agents::failures::LocalCauseKind;
use althar_agents::failures::{
    self, Classified, LocalCause, Now, Severity, StartFailure, Told, classify, closing_error_line,
    closing_failure_of, first_error_line, local_cause_of, start_failure_of, structured_failure,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::{cases, held, text};

/// The time a case is read at, in the zone the TypeScript ran in.
fn now(input: &Value) -> Now {
    let at: Timestamp = text(input, "now").parse().expect("a time");
    Now {
        at: at.as_millisecond(),
        here: TimeZone::get("Europe/Budapest").expect("the zone"),
    }
}

fn classed(classified: &Classified) -> Value {
    let mut said = Map::new();
    said.insert("failure".to_owned(), json!(classified.failure));
    said.insert("message".to_owned(), json!(classified.message));
    if let Some(at) = &classified.resets_at {
        said.insert("resetsAt".to_owned(), json!(at));
    }
    Value::Object(said)
}

fn local(cause: Option<LocalCause>) -> Value {
    json!(cause)
}

fn made(input: &Value) -> Value {
    match text(input, "what") {
        "reset" => json!(failures::reset_time(text(input, "text"), &now(input))),
        "text" => {
            let said = text(input, "text");
            let start = |auth_required, started| -> Option<StartFailure> {
                let told = Told {
                    auth_required,
                    started,
                };
                start_failure_of(said, told)
            };
            let carried =
                json!({ "code": -32603, "message": "Internal error", "data": { "details": said } });
            json!({
                "thrown": classed(&classify(&json!(said), &now(input))),
                "carried": classed(&classify(&carried, &now(input))),
                "start": start(false, false),
                "signIn": start(true, false),
                "started": start(false, true),
                "first": first_error_line(said),
                "closing": closing_error_line(said),
                "closed": closing_failure_of(said),
                "local": local(local_cause_of(said)),
            })
        }
        "error" => json!({
            "classed": classed(&classify(&input["error"], &now(input))),
            "raw": failures::raw_of(&input["error"]),
        }),
        "report" => match structured_failure(&input["meta"], &now(input)) {
            None => Value::Null,
            Some(report) => {
                let severity = match report.severity {
                    Severity::Warning => "warning",
                    Severity::Error => "error",
                };
                let mut said =
                    json!({ "severity": severity, "classified": classed(&report.classified) });
                if report.connection_lost {
                    said["connectionLost"] = json!(true);
                }
                said
            }
        },
        other => panic!("no way to make {other}"),
    }
}

/// The cases that ask what stands in a checkout, or not.
fn of(strays: bool) -> Vec<Value> {
    cases(include_str!("../../vectors/failures.json"))
        .into_iter()
        .filter(|case| matches!(text(&case["input"], "what"), "stray" | "folders") == strays)
        .collect()
}

#[test]
fn a_failure_is_what_the_typescript_reads_it_as() {
    let cases = of(false);
    held(&cases, cases.iter().map(|case| made(&case["input"])));
}

#[cfg(unix)]
#[test]
fn what_is_in_the_way_in_a_checkout_is_found() {
    use std::fs;
    use std::path::Path;

    use althar_agents::failures::{in_repository, still_there, stray_in};

    use crate::support::{agents, real};

    let agents = agents();
    let folders = |id: &str| -> Vec<String> {
        let agent = agents.iter().find(|agent| agent.id == id);
        agent.map_or_else(Vec::new, |agent| agent.project_folders.clone())
    };
    let home = Path::new("/no/home");
    let made = |input: &Value| {
        if text(input, "what") == "folders" {
            let named = agents.iter().filter(|a| !a.project_folders.is_empty());
            let named = named.map(|agent| (agent.id.clone(), json!(agent.project_folders)));
            return Value::Object(named.collect());
        }
        let root = tempfile::tempdir().expect("a folder");
        let root = real(root.path());
        for (name, held) in input["files"].as_object().expect("files") {
            let path = root.join(name);
            fs::create_dir_all(path.parent().expect("a folder")).expect("made");
            fs::write(path, held.as_str().expect("text")).expect("written");
        }
        let folder = root.join(text(input, "folder"));
        let named = input["named"].as_str();
        let path = root.join(named.unwrap_or("one/packages"));
        let said = path.to_str().expect("text");
        let strays: Vec<Option<String>> = ["codex", "claude-code", "opencode", "other"]
            .into_iter()
            .map(|id| stray_in(&folders(id), Some(&folder), named.map(|_| said), home))
            .map(|found| {
                let found = found?;
                let within = found.strip_prefix(&root).expect("within");
                Some(format!("<root>/{}", within.display()))
            })
            .collect();
        let still = [
            LocalCauseKind::NotAFolder,
            LocalCauseKind::IsAFolder,
            LocalCauseKind::Config,
        ]
        .map(|kind| {
            let cause = LocalCause {
                kind,
                said: String::new(),
                path: Some(said.to_owned()),
            };
            still_there(&cause, home)
        });
        json!({ "strays": strays, "within": in_repository(&folder, &path), "still": still })
    };
    let cases = of(true);
    held(&cases, cases.iter().map(|case| made(&case["input"])));
}
