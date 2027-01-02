//! What setups run and say, what a checkout has installed, and the files a kept run names, held to the TypeScript's
//! (packages/runtime/tests/workspace/launches/setupVectors.test.ts).

use althar_record::json::Json;
use althar_rt_place::launches::files_named::files_named;
use althar_rt_place::projects::setup::Recorded;
use althar_rt_place::setups::told::{Told, told_of};
use althar_rt_place::setups::words::{
    How, last_lines_of, line_of, shell_for, shown_of, torn_words,
};
use althar_rules::reach::installed_in;
use althar_rules::system::{Machine, Platform};
use serde_json::{Value, json};

use crate::common::support::vectors;

const PLATFORMS: [Platform; 3] = [Platform::MacOs, Platform::Linux, Platform::Windows];

fn cases(begins: &str) -> Vec<(String, Value, Value)> {
    let read = |value: &Json| serde_json::from_str(&value.text()).unwrap();
    let all = vectors("setups.json").into_iter();
    let ours = all.filter(|one| one.name.starts_with(begins));
    let ours: Vec<_> = ours
        .map(|one| (one.name.clone(), read(&one.input), read(&one.output)))
        .collect();
    assert!(!ours.is_empty(), "no case begins {begins}");
    ours
}

/// Each of a case's inputs with what the TypeScript made of it.
fn each(name: &str) -> Vec<(Value, Value)> {
    let (_, input, output) = cases(name).remove(0);
    let (Value::Array(input), Value::Array(output)) = (input, output) else {
        panic!("{name} isn’t a list")
    };
    assert_eq!(input.len(), output.len());
    input.into_iter().zip(output).collect()
}

fn texts(value: &Value) -> Vec<String> {
    let all = value.as_array().unwrap().iter();
    all.map(|one| one.as_str().unwrap().to_owned()).collect()
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

#[test]
fn runs_the_lines_the_typescript_does() {
    for (commands, said) in each("commands as one line") {
        let commands = texts(&commands);
        assert_eq!(json!(PLATFORMS.map(|on| line_of(&commands, on))), said);
    }
    for (setup, said) in each("what is shown") {
        let recorded = Recorded {
            copy: texts(&setup["copy"]),
            commands: texts(&setup["commands"]),
            teardown: None,
            at: String::new(),
            task_id: None,
        };
        assert_eq!(json!(shown_of(&recorded)), said);
    }
    for (shell, said) in each("the shell") {
        for (platform, said) in PLATFORMS.iter().zip(said.as_array().unwrap()) {
            let spec = shell_for("echo \"a b\"\nmake", *platform, shell.as_str());
            assert_eq!(json!(spec.command), said["command"], "{shell}");
            assert_eq!(json!(spec.args), said["args"], "{shell}");
            assert_eq!(json!(spec.verbatim), json!(said["verbatim"] == true));
        }
    }
}

#[test]
fn keeps_the_end_of_what_one_printed_as_the_typescript_does() {
    for (printed, said) in each("last lines") {
        assert_eq!(json!(last_lines_of(printed.as_str().unwrap())), said);
    }
}

#[test]
fn says_how_a_teardown_went_as_the_typescript_does() {
    for (ran, said) in each("torn") {
        let how = How {
            code: ran["code"].as_i64(),
            timed_out: ran["timedOut"] == true,
            started: ran["started"] == true,
        };
        let ours = [None, Some("the worker")].map(|on| torn_words("The shop", how, on));
        assert_eq!(json!(ours), said);
    }
}

#[test]
fn tells_the_lead_what_the_typescript_does() {
    for (one, said) in each("told") {
        let set_up = &one["setUp"];
        let told = Told {
            name: text(&one["name"]).unwrap(),
            command: text(&set_up["command"]),
            code: set_up["code"].as_i64(),
            timed_out: set_up["timedOut"] == true,
            last: text(&set_up["last"]),
            missing: set_up.get("missing").map(texts).unwrap_or_default(),
            recorded: one["recorded"] == true,
            by_person: one["byPerson"] == true,
            checkout: text(&one["checkout"]),
            worker: text(&one["worker"]),
        };
        let beside = Told {
            name: "api".to_owned(),
            checkout: None,
            ..told.clone()
        };
        let ours = [
            told_of(std::slice::from_ref(&told)),
            told_of(&[told, beside]),
        ];
        assert_eq!(json!(ours), said);
    }
}

#[test]
fn finds_what_is_installed_where_the_typescript_does() {
    for (name, input, output) in cases("installed: ") {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        for (path, text) in input["files"].as_object().unwrap() {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text.as_str().unwrap()).unwrap();
        }
        let within = input["within"].as_str().map(|within| root.join(within));
        let within = within.as_deref().unwrap_or(root);
        let (within, root) = (within.to_str().unwrap(), root.to_str().unwrap());
        let found = installed_in(within, root, &Machine::local());
        let found =
            found.map(|found| json!({ "lockfile": found.lockfile, "folders": found.folders }));
        assert_eq!(json!(found), output, "{name}");
    }
}

#[test]
fn names_the_files_a_kept_run_needs_as_the_typescript_does() {
    for (asked, said) in each("files named") {
        let named = files_named(asked[0].as_str().unwrap(), asked[1].as_str());
        let named = named.map(|named| json!({ "files": named.files, "outside": named.outside }));
        assert_eq!(json!(named), said, "{asked}");
    }
}
