//! An agent downloaded, checked, kept and found (packages/runtime/tests/agents/installs/installVectors.test.ts), and what an
//! install leaves where it is let go of, stalls or is asked twice.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::registry::{Adapters, Agent, Registry};
use althar_agents::system::{Computer, System, Variables};
use althar_kit::clock::SteppedClock;
use althar_kit::machine::spawner::Lanes;
use althar_rt_place::agents::installs::downloads::{Answer, Downloads};
use althar_rt_place::agents::installs::install::InstallFailed;
use althar_rt_place::agents::installs::{DOWNLOAD_WITHIN, RELEASE_WITHIN};
use althar_rt_place::agents::installs::{InstallState, Installs, InstallsOptions, Progress};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::{iter, pending};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::support::{numbers, same, vectors};

const VECTORS: &str = include_str!("../vectors/installs.json");

/// The network a step has: each answer by what the address asked starts with, and what was asked of it.
#[derive(Default)]
struct Network {
    answers: Vec<Value>,
    asked: Mutex<Vec<String>>,
    /// Told as something is asked that is never answered.
    stalled: Notify,
}

impl Downloads for Network {
    fn get<'a>(
        &'a self,
        url: &'a str,
        _: &'a [(&'static str, &'static str)],
    ) -> BoxFuture<'a, Result<Answer, String>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(url.to_owned());
            let mut answers = self.answers.iter();
            let answer = answers.find(|each| url.starts_with(each["at"].as_str().unwrap()));
            let answer = answer.filter(|answer| answer["fails"] != "at once");
            let answer = answer.ok_or("offline")?;
            if answer["fails"] == "never" {
                self.stalled.notify_one();
                return std::future::pending().await;
            }
            let bytes = match (&answer["bytes"], &answer["text"]) {
                (Value::String(bytes), _) => STANDARD.decode(bytes).unwrap(),
                (_, Value::String(text)) => text.clone().into_bytes(),
                _ => answer["json"].to_string().into_bytes(),
            };
            let length = (answer["length"] == true).then_some(bytes.len() as u64);
            let pieces: Vec<Result<Vec<u8>, String>> = match answer["fails"].as_str() {
                Some("part-way") => vec![Err("reset".to_owned())],
                Some("midway") => vec![Ok(bytes[..100].to_vec())],
                _ => bytes.chunks(100).map(|piece| Ok(piece.to_vec())).collect(),
            };
            let body = iter(pieces).boxed();
            let body = if answer["fails"] == "midway" {
                self.stalled.notify_one();
                body.chain(pending()).boxed()
            } else {
                body
            };
            let status = answer["status"].as_u64().unwrap_or(200) as u16;
            Ok(Answer {
                status,
                length,
                body,
            })
        })
    }
}

fn network(answers: &Value) -> Arc<Network> {
    Arc::new(Network {
        answers: answers.as_array().cloned().unwrap_or_default(),
        ..Network::default()
    })
}

fn installs(case: &Value, root: &Path, network: &Arc<Network>, clock: &SteppedClock) -> Installs {
    let system = match case["platform"].as_str() {
        Some("win32") => System::Windows,
        _ => System::Linux,
    };
    let mut env = Variables::none();
    // The program that unpacks is found by it; none of an agent's is there.
    env.set("PATH", "/usr/bin:/bin");
    let computer = Computer {
        system,
        arch: case["arch"].as_str().unwrap_or("x64").to_owned(),
        musl: case["musl"] == true,
        env,
        ..Computer::here()
    };
    Installs::new(InstallsOptions {
        root: (case["noRoot"] != true).then(|| root.to_str().unwrap().to_owned()),
        computer: Arc::new(computer),
        dirs: Some(Vec::new()),
        on_device: None,
        downloads: network.clone(),
        spawner: Arc::new(Lanes::new()),
        clock: clock.shared(),
    })
}

fn agent(step: &Value) -> Agent {
    let registry = Registry::new(Computer::here(), Adapters::new("node", "/nowhere"));
    let registry = registry.unwrap();
    let mut agents = registry.agents().iter();
    let agent = agents.find(|agent| step["agent"] == agent.id.as_str());
    let mut entry = agent.unwrap().entry().clone();
    entry.cli = serde_json::from_value(step["cli"].clone()).unwrap();
    registry.agent(entry)
}

fn put(folder: &Path, files: &Value) {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    for (path, held) in files.as_object().into_iter().flatten() {
        let (at, held) = (folder.join(path), held.as_str().unwrap());
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        if let Some(target) = held.strip_prefix("-> ") {
            symlink(target, at).unwrap();
        } else {
            std::fs::write(&at, held).unwrap();
            std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
}

/// What is kept, by path: what a link points at, what a file holds and whether it can be run.
fn held_in(root: &Path, at: &str, held: &mut BTreeMap<String, String>) {
    use std::os::unix::fs::PermissionsExt as _;
    for entry in std::fs::read_dir(root.join(at)).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        let path = Path::new(at).join(name).to_str().unwrap().to_owned();
        let found = entry.metadata().unwrap();
        let is = if found.is_symlink() {
            format!("-> {}", entry.path().read_link().unwrap().display())
        } else if found.is_dir() {
            held_in(root, &path, held);
            "/".to_owned()
        } else {
            let run = found.permissions().mode() & 0o111 != 0;
            let words = std::fs::read_to_string(entry.path()).unwrap();
            format!("{}{words}", if run { "x " } else { "" })
        };
        held.insert(path, is);
    }
}

fn state_json(state: InstallState) -> Value {
    let located = state.located.map(|located| {
        json!({ "command": located.command, "whose": serde_json::to_value(located.whose).unwrap() })
    });
    json!({
        "located": located,
        "downloadable": state.downloadable,
        "size": state.size,
        "pinned": state.pinned,
        "installing": state.installing,
        "noBuild": state.no_build,
    })
}

fn done_json(done: Result<bool, InstallFailed>) -> Value {
    match done {
        Ok(done) => json!(done),
        Err(failed) => json!({ "failed": failed.summary, "of": failed.agent_id }),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_is_downloaded_as_the_typescript_does() {
    for (name, case, output) in vectors(VECTORS) {
        let folder = tempfile::tempdir().unwrap();
        let at = std::fs::canonicalize(folder.path()).unwrap();
        let root = at.join("agents");
        std::fs::create_dir(&root).unwrap();
        put(&at, &case["files"]);
        for (n, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let network = network(&step["network"]);
            let installs = installs(&case, &root, &network, &SteppedClock::default());
            let agent = agent(step);
            let heard = Arc::new(Mutex::new(Value::Null));
            let hears = heard.clone();
            let progress: Progress = Arc::new(move |received, total| {
                *hears.lock().unwrap() = json!([received, total]);
            });
            let gave = match step["do"].as_str().unwrap() {
                "state" => state_json(installs.state(&agent)),
                "keptAt" => json!(installs.kept_at(&agent)),
                "adopt" => done_json(installs.adopt(&agent, &at.join("bundled")).await),
                _ => done_json(
                    installs
                        .install(&agent, Some(progress))
                        .await
                        .map(|()| true),
                ),
            };
            let mut held = BTreeMap::new();
            held_in(&root, "", &mut held);
            let mine = json!({
                "gave": gave,
                "asked": *network.asked.lock().unwrap(),
                "heard": *heard.lock().unwrap(),
                "kept": held,
            });
            let mine = mine.to_string().replace(at.to_str().unwrap(), "$FOLDER");
            let mine: Value = serde_json::from_str(&mine).unwrap();
            let name = format!("{name}, step {n}");
            same(&name, &numbers(mine), &numbers(output[n].clone()));
        }
    }
}

/// The step a case of the vectors has at `n`, its answer for the address that starts with `at` failing as said.
fn step_failing(case: &str, n: usize, at: &str, fails: &str) -> Value {
    let cases = vectors(VECTORS);
    let (_, case, _) = cases.into_iter().find(|(name, ..)| name == case).unwrap();
    let mut step = case["steps"][n].clone();
    let answers = step["network"].as_array_mut().unwrap();
    let mut answers = answers.iter_mut();
    let answer = answers.find(|answer| answer["at"].as_str().unwrap().starts_with(at));
    answer.unwrap()["fails"] = json!(fails);
    step
}

const LATEST: &str = "the latest release, its program a level or two down";

fn names_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_download_ends_in_its_time_and_leaves_the_copy_before_it() {
    let stages = [
        ("https://api", "never", RELEASE_WITHIN),
        ("https://api", "midway", RELEASE_WITHIN),
        ("https://github.example", "never", DOWNLOAD_WITHIN),
        ("https://github.example", "midway", DOWNLOAD_WITHIN),
    ];
    for (at, fails, bound) in stages {
        let step = step_failing(LATEST, 0, at, fails);
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("opencode");
        put(
            &home,
            &json!({ "v2.0.0/opencode": "the one before", "current": "-> v2.0.0" }),
        );
        let (network, clock) = (network(&step["network"]), SteppedClock::default());
        let installs = installs(&json!({}), folder.path(), &network, &clock);
        let agent = agent(&step);
        let while_it_waits = async {
            network.stalled.notified().await;
            assert!(installs.state(&agent).installing);
            let twice = installs.install(&agent, None).await.unwrap_err();
            assert_eq!(twice.summary, "OpenCode is already downloading.");
            clock.advance(bound).await;
        };
        let (done, ()) = tokio::join!(installs.install(&agent, None), while_it_waits);
        assert!(done.unwrap_err().summary.contains("took too long"));
        assert!(!installs.state(&agent).installing);
        assert_eq!(names_in(&home), ["current", "v2.0.0"]);
        let held = std::fs::read_to_string(home.join("current/opencode")).unwrap();
        assert_eq!(held, "the one before");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_let_go_of_leaves_nothing_and_another_may_start() {
    let step = step_failing(LATEST, 0, "https://github.example", "midway");
    let folder = tempfile::tempdir().unwrap();
    // What one cut short by a crash left goes with it.
    let left = json!({ "opencode/.download-1/unpacked/a": "", "opencode/.adopt-2/b": "" });
    put(folder.path(), &left);
    let network = network(&step["network"]);
    let installs = installs(
        &json!({}),
        folder.path(),
        &network,
        &SteppedClock::default(),
    );
    let agent = agent(&step);
    tokio::select! {
        done = installs.install(&agent, None) => panic!("it ended: {done:?}"),
        () = network.stalled.notified() => {}
    }
    // It is cleaned off the thread that let it go.
    tokio::time::timeout(Duration::from_secs(20), async {
        while installs.state(&agent).installing {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(names_in(&folder.path().join("opencode")), [""; 0]);
}

/// `..` would be the folder every agent is kept in, emptied before a version is put there.
#[tokio::test(flavor = "multi_thread")]
async fn a_tag_that_names_no_folder_of_its_own_is_no_version() {
    for tag in ["..", ".", ".hidden", "current", "Current", "a/b", "v1 "] {
        let mut step = step_failing(LATEST, 0, "https://github.example", "no");
        step["network"][0]["json"]["tag_name"] = json!(tag);
        let folder = tempfile::tempdir().unwrap();
        put(folder.path(), &json!({ "codex/1/codex": "another agent" }));
        let network = network(&step["network"]);
        let installs = installs(
            &json!({}),
            folder.path(),
            &network,
            &SteppedClock::default(),
        );
        let failed = installs.install(&agent(&step), None).await.unwrap_err();
        assert!(failed.summary.contains("has no download"), "{tag}");
        assert!(folder.path().join("codex/1/codex").exists());
    }
}
