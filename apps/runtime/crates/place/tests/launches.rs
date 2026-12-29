//! What a run is started as, and what is read from what it prints, held to the TypeScript's
//! (packages/runtime/tests/workspace/launches/launchVectors.test.ts).

mod common;

use std::path::Path;

use althar_kit::js;
use althar_record::json::Json;
use althar_rt_place::launches::printed::{
    Printed, ending_line, exit_code_in, readable, serving_at, uncoloured,
};
use althar_rt_place::launches::run_process::{
    KeptFor, WORK, compose_of, ended_how, line_of, run_of, run_spec, work_of,
};
use althar_rules::system::{Machine, Platform};
use serde_json::{Value, json};

use common::support::{Vector, vectors};

const PLATFORMS: [Platform; 3] = [Platform::MacOs, Platform::Linux, Platform::Windows];

fn cases(begins: &str) -> Vec<(String, Value, Value)> {
    let read = |value: &Json| serde_json::from_str(&value.text()).unwrap();
    let all = vectors("launches.json").into_iter();
    let ours = all.filter(|one: &Vector| one.name.starts_with(begins));
    let ours: Vec<_> = ours
        .map(|one| (one.name.clone(), read(&one.input), read(&one.output)))
        .collect();
    assert!(!ours.is_empty(), "no case begins {begins}");
    ours
}

/// A text said by its parts, each as many times as it comes.
fn whole(parts: &Value) -> Vec<String> {
    let parts = parts.as_array().unwrap().iter();
    let part =
        |part: &Value| (part[0].as_str().unwrap()).repeat(part[1].as_u64().unwrap() as usize);
    parts.map(part).collect()
}

/// A long text by its length and its ends.
fn short(text: &str) -> Value {
    let length = js::length(text);
    if length <= 600 {
        return text.into();
    }
    json!({ "length": length, "start": js::slice_to(text, 41), "end": js::slice_last(text, 41) })
}

#[test]
fn reads_what_a_run_printed_as_the_typescript_does() {
    for (name, input, output) in cases("printed: ") {
        let mut kept = Printed::default();
        whole(&input).iter().for_each(|part| kept.add(part));
        let printed = kept.text();
        let codes = [Some(0), Some(1), Some(137), None];
        let said = [Some(0), Some(1), None];
        let read = json!({
            "uncoloured": short(&uncoloured(&printed)),
            "readable": short(&readable(&printed)),
            "servingAt": serving_at(&printed),
            "exitCodeIn": exit_code_in(&printed),
            "endingLine": codes.map(|code| ending_line(&printed, code, "")),
            "endingLineSaid": said.map(|code| ending_line("one\ntwo\n", code, &printed)),
        });
        assert_eq!(read, output, "{name}");
    }
}

#[test]
fn keeps_the_end_of_what_comes_a_little_at_a_time() {
    for (name, input, output) in cases("printed a little") {
        let mut kept = Printed::default();
        whole(&input).iter().for_each(|part| kept.add(part));
        assert_eq!(short(&kept.text()), output, "{name}");
    }
}

#[test]
fn starts_a_run_as_the_typescript_does() {
    let (_, input, output) = cases("whose work").remove(0);
    let works = input.as_array().unwrap().iter();
    let works =
        works.map(|one| work_of(one["projectId"].as_str().unwrap(), one["taskId"].as_str()));
    assert_eq!(json!(works.collect::<Vec<_>>()), output);

    let (_, input, output) = cases("stacks").remove(0);
    let folders = input.as_array().unwrap().iter();
    let named = folders.map(|one| compose_of(one.as_str().unwrap()).unwrap_or_default());
    assert_eq!(json!(named.collect::<Vec<_>>()), output);

    let (_, input, output) = cases("how a line is started").remove(0);
    let lines = input
        .as_array()
        .unwrap()
        .iter()
        .zip(output.as_array().unwrap());
    for ((line, said), platform) in lines.zip(PLATFORMS.iter().cycle()) {
        let line = line["line"].as_str().unwrap();
        let spec = run_spec(line, [(WORK, "run:prj_1".to_owned())], *platform);
        assert_eq!(json!(spec.command), said["command"]);
        assert_eq!(json!(spec.args), said["args"]);
        assert_eq!(json!(spec.inherit_env), said["inheritEnv"]);
        assert_eq!(json!(spec.verbatim), json!(said["verbatim"] == true));
        let env: serde_json::Map<String, Value> = (spec.env.iter())
            .map(|(name, value)| (name.to_owned(), value.into()))
            .collect();
        assert_eq!(Value::Object(env), said["env"]);
    }
}

#[test]
fn says_how_a_run_ended_as_the_typescript_does() {
    for ((name, input, output), platform) in cases("how it ended on").into_iter().zip(PLATFORMS) {
        let exits = input.as_array().unwrap().iter();
        let said =
            exits.map(|exit| ended_how(exit["code"].as_i64(), exit["signal"].as_str(), platform));
        assert_eq!(json!(said.collect::<Vec<_>>()), output, "{name}");
    }
}

#[test]
fn tells_how_a_repository_runs_as_the_typescript_does() {
    for (name, input, output) in cases("runs: ") {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        for (path, text) in input["files"].as_object().unwrap() {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text.as_str().unwrap()).unwrap();
        }
        let within = input["within"].as_str().map(|within| root.join(within));
        let within: &Path = within.as_deref().unwrap_or(root);
        let (within, root) = (within.to_str().unwrap(), root.to_str().unwrap());
        let on = |platform: Platform| {
            let machine = Machine {
                platform,
                ..Machine::local()
            };
            let kept = input["kept"].as_array().unwrap().iter();
            let runs = kept.map(|kept| {
                let kept = KeptFor {
                    command: kept["command"].as_str(),
                    setup: kept["setup"].as_str(),
                };
                let run = run_of(kept, within, root, &machine);
                run.map(|run| {
                    let line = line_of(&run);
                    json!({ "command": run.command, "setup": run.setup, "line": line })
                })
            });
            runs.collect::<Vec<_>>()
        };
        // A machine reads folders by its own paths: Windows' ways of running are held by the rules' vectors, on a disk of
        // its own.
        for (platform, said) in PLATFORMS.iter().zip(output.as_array().unwrap()) {
            if (*platform == Platform::Windows) == cfg!(windows) {
                assert_eq!(json!(on(*platform)), *said, "{name} on {platform:?}");
            }
        }
    }
}

/// The packages of the copy of the default branch go once its lockfile changes, and stay while it does.
#[cfg(unix)]
#[tokio::test]
async fn installs_a_copys_packages_again_once_its_lockfile_changes() {
    use althar_rt_place::launches::run_process::installed_as_locked;

    let held = tempfile::tempdir().unwrap();
    let copy = held.path().join("meridian");
    let place = |path: &str, says: &str| {
        let path = copy.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, says).unwrap();
    };
    place(".gitignore", "node_modules/\nout/\n");
    place("bun.lock", "{ \"electron\": \"44.5.0\" }\n");
    place("apps/desktop/package.json", "{}\n");
    let by_hand = |args: &[&str]| {
        let named = ["-c", "user.name=Test", "-c", "user.email=test@althar.test"];
        let mut git = std::process::Command::new("git");
        let ended = git
            .args(named.iter().chain(args))
            .current_dir(&copy)
            .status();
        assert!(ended.unwrap().success(), "git {args:?}");
    };
    let commit = |says: &str| {
        by_hand(&["add", "."]);
        by_hand(&["commit", "-q", "-m", says]);
    };
    by_hand(&["init", "-q", "-b", "main"]);
    commit("Start");
    let made = [
        "node_modules/electron/x",
        "apps/desktop/node_modules/a/x",
        "apps/desktop/out/x",
    ];
    let install = || made.iter().for_each(|path| place(path, "x"));
    let left = || made.iter().filter(|path| copy.join(path).exists()).count();
    let git = common::git();
    let locked = || async { installed_as_locked(&git, &copy).await.unwrap() };

    // Installed before Althar noted what from: they go.
    install();
    locked().await;
    assert_eq!(left(), 0);
    install();
    locked().await;
    locked().await;
    assert_eq!(left(), 3);
    place("bun.lock", "{ \"electron\": \"44.10.0\" }\n");
    commit("Electron 44.10");
    locked().await;
    assert_eq!(left(), 0);
    assert!(copy.join("bun.lock").exists());
}
