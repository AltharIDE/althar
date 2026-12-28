//! A case run in a folder of its own, as packages/runtime/tests/kit/git/vectors/gitStage.ts runs it: with a `git` first
//! on the PATH that writes down how it was started, or with git's answers handed over.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_git::environment::Environment;
use althar_git::said::{git_fields, git_summary};
use althar_git::{Git, GitFailed, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::{Clock, Sleep};
use althar_kit::machine::spawner::{Command, Ended, Lanes, Spawner, StartError, Started};
use base64::Engine as _;
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use super::calls::call;
use crate::support::{executable, folder_in, text, write};

/// Whether a case's git is a process that writes down how it was started, or its answers are handed over.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum How {
    Recorded,
    HandedOver,
}

const RECORDER: &str = include_str!("../../vectors/recorder.sh");

/// The variables a command is compared by.
const OURS: [&str; 6] = ["GIT_", "SSH_", "LC_", "GCM_", "LANG", "FLATPAK_ID"];

/// The environment of a case that says nothing of its own (`PERSONS`).
const PERSONS: [(&str, &str); 10] = [
    ("GCM_INTERACTIVE", "always"),
    ("GIT_ASKPASS", "/usr/bin/ask"),
    ("GIT_CONFIG_COUNT", "1"),
    ("GIT_CONFIG_KEY_0", "core.fsmonitor"),
    ("GIT_CONFIG_VALUE_0", "/usr/bin/watch"),
    ("GIT_SSH_COMMAND", "ssh -i key"),
    ("GIT_TERMINAL_PROMPT", "1"),
    ("LC_ALL", "hu_HU.UTF-8"),
    ("SSH_ASKPASS", "/usr/bin/ask"),
    ("SSH_ASKPASS_REQUIRE", "force"),
];

/// The disk of a case that says nothing of its own (`REPOSITORY`).
fn repository() -> [(&'static str, String); 3] {
    [
        ("repo/.git/HEAD", "ref: refs/heads/main\n".to_owned()),
        ("repo/.git/index", "its index".to_owned()),
        ("repo/.git/refs/heads/main", format!("{}\n", "a".repeat(40))),
    ]
}

/// Keeps how each command was asked for, and runs it, or answers it as the case says.
struct Stand {
    /// The runner, where processes run.
    lanes: Option<Lanes>,
    said: Value,
    asked: Mutex<Vec<Value>>,
    /// The answers that never come, held so nothing takes them for ended.
    waiting: Mutex<Vec<oneshot::Sender<Ended>>>,
    /// The command asked for last never answers.
    hanging: Arc<AtomicBool>,
}

impl Stand {
    /// The answer of the case's for a command, the `at`th.
    fn answer(&self, command: &Command, at: usize) -> Value {
        let last = command.args.last().and_then(|last| last.to_str());
        let said = match &self.said {
            Value::Array(said) => said.get(at),
            said => said.get(last.unwrap_or_default()),
        };
        said.cloned().unwrap_or_default()
    }
}

fn string(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

impl Spawner for Stand {
    fn start(&self, command: Command) -> Started {
        let args = command.args.iter().map(|arg| arg.to_str().expect("text"));
        let at = {
            let mut asked = self.asked.lock().expect("asked");
            if command.command == "git" {
                asked.push(json!({
                    "args": args.collect::<Vec<_>>(),
                    "max": command.max,
                    "first": command.first,
                    "network": command.network,
                    "base64": command.base64,
                    "detached": command.detached,
                }));
            }
            asked.len().saturating_sub(1)
        };
        if let Some(lanes) = &self.lanes {
            return lanes.start(command);
        }
        let said = self.answer(&command, at);
        let (tell, ended) = oneshot::channel();
        let hangs = said["hangs"] == true;
        self.hanging.store(hangs, Ordering::SeqCst);
        if hangs {
            self.waiting.lock().expect("waiting").push(tell);
            return Started::new(ended, || {});
        }
        let (over, signal) = (said["over"] == true, said["signal"].as_str());
        let error = said.get("unstarted").map(|why| StartError {
            message: string(&why["message"]),
            code: why["code"].as_str().map(str::to_owned),
        });
        let ends = !over && signal.is_none() && error.is_none();
        let _ = tell.send(Ended {
            code: ends.then(|| said["code"].as_i64().unwrap_or(0)),
            signal: match signal {
                _ if over => Some("SIGTERM".to_owned()),
                signal => signal.map(|signal| format!("SIG{signal}")),
            },
            error,
            stdout: string(&said["out"]),
            stderr: string(&said["err"]),
            over,
        });
        Started::new(ended, || {})
    }
}

/// A clock on which no time goes by, but where git never answers, whose time is then up at once; it keeps how long each
/// command could take.
struct Timed {
    within: Mutex<Vec<u128>>,
    hanging: Arc<AtomicBool>,
}

impl Clock for Timed {
    fn now_millis(&self) -> i64 {
        1_000_000
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        let mut within = self.within.lock().expect("within");
        within.push(duration.as_millis());
        let hanging = self.hanging.clone();
        Box::pin(async move {
            if !hanging.swap(false, Ordering::SeqCst) {
                std::future::pending::<()>().await;
            }
        })
    }
}

/// A failure as a client and the log are told it.
pub fn failure(failed: &GitFailed, home: &Path) -> Value {
    let system = |value: Value| match value {
        Value::String(word) if word == "linux" || word == "macos" => json!("<system>"),
        value => value,
    };
    let mut fields = Map::new();
    fields.insert("args".into(), json!(failed.args));
    fields.insert("cwd".into(), json!(failed.cwd));
    fields.insert("stderr".into(), json!(failed.stderr));
    let told = [
        ("reason", json!(failed.reason)),
        ("code", json!(failed.code)),
        ("signal", json!(failed.signal)),
        ("timedOut", json!(failed.timed_out.map(|_| true))),
        (
            "timeout",
            json!(failed.timed_out.map(|within| within.as_millis())),
        ),
        (
            "missing",
            system(json!(
                failed.missing.map(althar_git::failure::System::as_str)
            )),
        ),
        ("gone", json!(failed.gone.then_some(true))),
    ];
    let told = told.into_iter().filter(|(_, value)| !value.is_null());
    fields.extend(told.map(|(name, value)| (name.to_owned(), value)));
    let logged = git_fields(failed)
        .into_iter()
        .map(|(name, value)| (name.to_owned(), Value::String(value)));
    let mut code = serde_json::to_value(failed.error_code()).expect("a code");
    if let Some(on) = code.get_mut("on") {
        *on = system(on.take());
    }
    json!({
        "failed": fields,
        "message": git_summary(failed, home.to_str()),
        "logged": logged.collect::<Map<_, _>>(),
        "code": code,
    })
}

/// What the recorder wrote down of each command, in the order they started.
fn recorded(stage: &Path) -> Vec<Value> {
    let ran = |at: usize| {
        let at = stage.join("ran").join(at.to_string());
        let read = |name: &str| fs::read_to_string(at.join(name)).expect("written down");
        let args = at.is_dir().then(|| read("args"))?;
        let mut args = args.strip_suffix('\0').expect("each ended").split('\0');
        let program = args.next().expect("a program");
        let args: Vec<&str> = args.collect();
        let env = read("env");
        let ours = |line: &&str| OURS.iter().any(|name| line.starts_with(name));
        let mut env: Vec<&str> = env.lines().filter(ours).collect();
        env.sort_unstable();
        let mut told = json!({ "program": program, "args": args, "env": env });
        if program != "ssh" {
            told["cwd"] = json!(read("cwd").trim_end());
            told["input"] = json!(read("input"));
        }
        Some(told)
    };
    (1..).map_while(ran).collect()
}

/// Sets the case's folder up: its files, its git and what that answers.
fn laid_out(root: &Path, case: &Value, said: &Value) {
    let stage = root.join("stage");
    for name in ["stage/ran", "stage/said", "home", "tmp", "repo"] {
        fs::create_dir_all(root.join(name)).expect("a folder");
    }
    for (path, text) in repository() {
        write(&root.join(path), text);
    }
    for (path, said) in case["files"].as_object().into_iter().flatten() {
        write(&root.join(path), string(said).replace("<root>", text(root)));
    }
    if case["noGit"] != true {
        for program in ["git", "ssh"] {
            executable(&stage.join("bin").join(program), RECORDER);
        }
    }
    let answers: Vec<(String, &Value)> = match said {
        Value::Array(said) => {
            let numbered = said.iter().enumerate();
            numbered
                .map(|(at, said)| ((at + 1).to_string(), said))
                .collect()
        }
        said => {
            write(&stage.join("said").join("by-last"), "");
            let named = said.as_object().expect("answers by name").iter();
            let plain = |name: &String| {
                name.chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect()
            };
            named.map(|(name, said)| (plain(name), said)).collect()
        }
    };
    for (name, said) in answers {
        let at = stage.join("said").join(name);
        let out = match said["bytes"].as_str() {
            Some(bytes) => base64::engine::general_purpose::STANDARD
                .decode(bytes)
                .expect("base64"),
            None => string(&said["out"]).into_bytes(),
        };
        write(&at.join("out"), out);
        write(&at.join("err"), string(&said["err"]));
        if let Some(code) = said["code"].as_i64() {
            write(&at.join("code"), code.to_string());
        }
        if let Some(signal) = said["signal"].as_str() {
            write(&at.join("signal"), signal);
        }
    }
}

/// Althar's environment in the case.
fn environment_of(root: &Path, case: &Value) -> Environment {
    let stage = root.join("stage");
    let path = if case["noGit"] == true {
        text(&root.join("nowhere")).to_owned()
    } else {
        format!("{}:/usr/bin:/bin", text(&stage.join("bin")))
    };
    let own: Vec<(String, String)> = match case["env"].as_object() {
        Some(env) => env
            .iter()
            .map(|(name, value)| (name.clone(), string(value)))
            .collect(),
        None => PERSONS
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .to_vec(),
    };
    let about = [
        ("ALTHAR_STAGE", text(&stage).to_owned()),
        ("HOME", text(&root.join("home")).to_owned()),
        ("TMPDIR", text(&root.join("tmp")).to_owned()),
        ("PATH", path),
    ];
    let about = about.map(|(name, value)| (name.to_owned(), value));
    Environment::of(own.into_iter().chain(about))
}

/// Text with the case's folder written `<root>`, and the copy of an index's folder `<index>`.
fn plain(text: &str, root: &str) -> String {
    let text = text.replace(root, "<root>");
    let mut parts = text.split("<root>/tmp/althar-index-");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |said, part| {
        let rest = part.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
        said + "<index>" + rest
    })
}

/// Runs a case, and what came of it, as the TypeScript's `runCase` tells it.
pub async fn run_case(case: &Value, how: How) -> Value {
    // Never in a long folder of the computer's own, as macOS' is, which could look like a secret in what is logged.
    let root = folder_in(Path::new("/tmp"));
    let root_text = text(&root).to_owned();
    let in_place = |value: &Value| -> Value {
        let text = value.to_string().replace("<root>", &root_text);
        serde_json::from_str(&text).expect("JSON still")
    };
    let said = match case.get("said") {
        Some(said) => in_place(said),
        None => json!([]),
    };
    let by_name = said.is_object();
    laid_out(&root, case, &said);

    let hanging = Arc::new(AtomicBool::new(false));
    let stand = Arc::new(Stand {
        lanes: (how == How::Recorded).then(Lanes::new),
        said,
        asked: Mutex::default(),
        waiting: Mutex::default(),
        hanging: hanging.clone(),
    });
    let clock = Arc::new(Timed {
        within: Mutex::default(),
        hanging,
    });
    let git = Git::new(Parts {
        spawner: stand.clone(),
        clock: clock.clone(),
        opened: AfterOpen::immediate(),
        environment: environment_of(&root, case),
    });
    let args = in_place(case.get("args").unwrap_or(&Value::Null));
    let function = case["fn"].as_str().expect("a function");
    let answer = match call(&git, function, &args).await {
        Ok(value) => json!({ "ok": value }),
        Err(failed) => failure(&failed, &root.join("home")),
    };
    let left = fs::read_dir(root.join("tmp")).expect("a folder").count();
    assert_eq!(left, 0, "{function} leaves a copy of an index behind");

    let mut asked = std::mem::take(&mut *stand.asked.lock().expect("asked"));
    let mut told = json!({ "within": *clock.within.lock().expect("within"), "answer": answer });
    let sorted = |list: &mut Vec<Value>| {
        if by_name {
            list.sort_by_key(|one| one["args"].to_string());
        }
    };
    sorted(&mut asked);
    told["asked"] = Value::Array(asked);
    if how == How::Recorded {
        let mut ran = recorded(&root.join("stage"));
        sorted(&mut ran);
        told["ran"] = Value::Array(ran);
    }
    let told = plain(&told.to_string(), &root_text);
    serde_json::from_str(&told).expect("JSON still")
}
