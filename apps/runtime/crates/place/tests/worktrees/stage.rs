//! A case run in a folder of its own, as packages/runtime/tests/workspace/worktrees/vectors/worktreeStage.ts runs it.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use althar_git::environment::Environment;
use althar_git::{Git, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::SystemClock;
use althar_kit::machine::spawner::{self, Ended, Lanes, Spawner, Started};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;
use tokio::sync::oneshot;

use crate::calls::Functions;

/// Git's own settings for each run: no one's config, and one time for every commit, so a commit's id is always the same.
const ENVIRONMENT: [(&str, &str); 8] = [
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_AUTHOR_NAME", "Test"),
    ("GIT_AUTHOR_EMAIL", "test@althar.test"),
    ("GIT_AUTHOR_DATE", "1760000000 +0200"),
    ("GIT_COMMITTER_NAME", "Test"),
    ("GIT_COMMITTER_EMAIL", "test@althar.test"),
    ("GIT_COMMITTER_DATE", "1760000000 +0200"),
];

fn environment() -> Environment {
    let own = std::env::vars().filter(|(name, _)| !name.starts_with("GIT_"));
    Environment::of(own.chain(ENVIRONMENT.map(|(name, value)| (name.to_owned(), value.to_owned()))))
}

/// A folder that goes with it, by its real path.
pub struct Stage {
    _held: TempDir,
    pub root: PathBuf,
}

impl Stage {
    pub fn new() -> Self {
        let held = tempfile::Builder::new()
            .prefix("althar-place-")
            .tempdir_in("/tmp")
            .expect("a folder");
        let root = fs::canonicalize(held.path()).expect("its real path");
        Self { _held: held, root }
    }
}

/// How a git the person runs ended.
fn attempt(cwd: &Path, args: &[&str]) -> Option<String> {
    let ended = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(environment().variables())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .expect("git starts");
    let said = String::from_utf8_lossy(&ended.stdout).trim().to_owned();
    ended.status.success().then_some(said)
}

/// Git as the person runs it: what it said.
pub fn git(cwd: &Path, args: &[&str]) -> String {
    attempt(cwd, args).unwrap_or_else(|| panic!("git {args:?} failed in {}", cwd.display()))
}

pub fn write(path: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("its folders");
    fs::write(path, text).expect("written");
}

/// Keeps what git is asked, and runs it.
#[derive(Default)]
pub struct Recording {
    lanes: Lanes,
    asked: Mutex<Vec<Vec<String>>>,
}

impl Spawner for Recording {
    fn start(&self, command: spawner::Command) -> Started {
        let args = command
            .args
            .iter()
            .map(|arg| arg.to_str().expect("text").to_owned());
        self.asked.lock().expect("asked").push(args.collect());
        self.lanes.start(command)
    }
}

impl Recording {
    /// What git was asked since this was last asked, past the hooks turned off: each command once, in the order the vectors
    /// have them.
    fn taken(&self) -> Value {
        let asked = std::mem::take(&mut *self.asked.lock().expect("asked"));
        let args = asked.into_iter().map(|args| {
            let kept = args.into_iter().skip(2);
            Value::from(kept.collect::<Vec<_>>())
        });
        let mut all: Vec<Value> = args.collect();
        all.sort_by_key(|args| args.to_string().encode_utf16().collect::<Vec<_>>());
        all.dedup();
        all.into()
    }
}

/// Althar's git as a runtime of its own has it, and what it is asked.
pub fn althar() -> (Git, Arc<Recording>) {
    let recording = Arc::new(Recording::default());
    let git = Git::new(Parts {
        spawner: recording.clone(),
        clock: Arc::new(SystemClock),
        opened: AfterOpen::immediate(),
        environment: environment(),
    });
    (git, recording)
}

/// How a git that ran ended.
pub fn ended(code: i64, stdout: &str, stderr: &str) -> Ended {
    Ended {
        code: Some(code),
        signal: None,
        error: None,
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        over: false,
    }
}

/// What a git asked of [`answering`]'s git is answered with, and what happens as the first is asked.
struct Answering {
    lanes: Lanes,
    of: fn(&[&str]) -> bool,
    says: Mutex<Vec<Ended>>,
    first: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Spawner for Answering {
    fn start(&self, command: spawner::Command) -> Started {
        let args: Vec<&str> = command.args.iter().filter_map(|arg| arg.to_str()).collect();
        let mut says = self.says.lock().expect("says");
        if !(self.of)(&args) || says.is_empty() {
            return self.lanes.start(command);
        }
        if let Some(first) = self.first.lock().expect("first").take() {
            first();
        }
        let (tell, ended) = oneshot::channel();
        let _ = tell.send(says.remove(0));
        Started::new(ended, || {})
    }
}

/// Althar's git, where a command `of` these is answered with the next of `says`, none run.
pub fn answering(
    of: fn(&[&str]) -> bool,
    says: Vec<Ended>,
    first: impl FnOnce() + Send + 'static,
) -> Git {
    Git::new(Parts {
        spawner: Arc::new(Answering {
            lanes: Lanes::new(),
            of,
            says: Mutex::new(says),
            first: Mutex::new(Some(Box::new(first))),
        }),
        clock: Arc::new(SystemClock),
        opened: AfterOpen::immediate(),
        environment: environment(),
    })
}

fn take(step: &[Value], names: &mut BTreeMap<String, String>) {
    let text = |at: usize| step[at].as_str().expect("text");
    let path = |at: usize| Path::new(text(at));
    let rest = || (3..=step.len()).map(|at| text(at - 1)).collect::<Vec<_>>();
    match text(0) {
        "git" => {
            git(path(1), &rest());
        }
        "git fails" => assert_eq!(attempt(path(1), &rest()), None, "{step:?}"),
        "keep" => {
            names.insert(text(1).to_owned(), git(path(2), &["rev-parse", text(3)]));
        }
        "write" => write(path(1), text(2)),
        "bytes" => write(path(1), STANDARD.decode(text(2)).expect("base64")),
        "lines" => {
            let line = |at: u64| match step[3][at.to_string()].as_str() {
                Some(instead) => instead.to_owned(),
                None => format!("line {at}\n"),
            };
            let count = step[2].as_u64().expect("a count");
            write(path(1), (1..=count).map(line).collect::<String>());
        }
        "link" => {
            fs::create_dir_all(path(1).parent().expect("a folder")).expect("its folders");
            symlink(text(2), path(1)).expect("a link");
        }
        "folder" => fs::create_dir_all(path(1)).expect("a folder"),
        "gone" if path(1).is_dir() => fs::remove_dir_all(path(1)).expect("gone"),
        "gone" => fs::remove_file(path(1)).expect("gone"),
        "runs" => fs::set_permissions(path(1), fs::Permissions::from_mode(0o755)).expect("runs"),
        "move" => fs::rename(path(1), path(2)).expect("moved"),
        other => panic!("no step is named {other}"),
    }
}

/// What a file holds, the case's own folder in it as `<root>`.
fn placed(held: &[u8], root: &str) -> Vec<u8> {
    let mut placed = Vec::with_capacity(held.len());
    let mut rest = held;
    while let Some((first, after)) = rest.split_first() {
        if let Some(past) = rest.strip_prefix(root.as_bytes()) {
            placed.extend(b"<root>");
            rest = past;
        } else {
            placed.push(*first);
            rest = after;
        }
    }
    placed
}

/// Every file under a folder but git's own, with its mode and what it holds.
fn files_under((folder, root): (&Path, &str), at: &str, found: &mut Vec<String>) {
    for entry in fs::read_dir(folder.join(at)).expect("a folder") {
        let name = entry.expect("a file").file_name();
        let name = name.to_str().expect("text");
        let inside = if at.is_empty() {
            name.to_owned()
        } else {
            format!("{at}/{name}")
        };
        let path = folder.join(&inside);
        let kind = fs::symlink_metadata(&path).expect("there");
        // A bare copy's own settings are said as git reads them (`look`).
        if name == ".git" || inside == "config" && folder.join("HEAD").exists() {
            continue;
        }
        if kind.is_dir() {
            files_under((folder, root), &inside, found);
        } else if kind.is_symlink() {
            let target = fs::read_link(&path).expect("a link");
            found.push(format!("link {inside} {}", target.display()));
        } else {
            let runs = kind.permissions().mode() & 0o111 != 0;
            let held = fs::read(&path).expect("read");
            let held = hex(&placed(&held, root), 12);
            found.push(format!(
                "{} {inside} {held}",
                if runs { "runs" } else { "file" }
            ));
        }
    }
}

fn hex(bytes: &[u8], length: usize) -> String {
    let digest = Sha256::digest(bytes);
    let all: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    all[..length].to_owned()
}

/// What is on the disk in a folder.
pub fn look(folder: &Path, root: &str) -> Value {
    if !folder.exists() {
        return Value::Null;
    }
    let says = |args: &[&str]| {
        attempt(folder, args).map(|said| said.split('\n').map(str::to_owned).collect::<Vec<_>>())
    };
    let mut files = Vec::new();
    files_under((folder, root), "", &mut files);
    files.sort_by_key(|file| file.encode_utf16().collect::<Vec<_>>());
    // By name: which git writes first differs by its version. Not what macOS adds of its disks.
    let settings = says(&["config", "--local", "--list"]).map(|mut all| {
        all.retain(|one| {
            !one.starts_with("core.ignorecase=") && !one.starts_with("core.precomposeunicode=")
        });
        all.sort();
        all
    });
    json!({
        "worktrees": says(&["worktree", "list", "--porcelain"]),
        "refs": says(&["for-each-ref", "--format=%(refname) %(objectname)"]),
        "config": settings,
        "status": says(&["status", "--porcelain=v2", "--branch", "--untracked-files=all", "--ignored=matching"]),
        "files": files,
    })
}

/// A value said whole in one text, its fields in the order of their names, whichever language reads it.
fn flat(value: &Value) -> String {
    match value {
        Value::Array(all) => format!("[{}]", all.iter().map(flat).collect::<Vec<_>>().join(",")),
        Value::Object(fields) => {
            let sorted: BTreeMap<&String, &Value> = fields.iter().collect();
            let said = sorted
                .iter()
                .map(|(key, one)| format!("{key}:{}", flat(one)));
            format!("{{{}}}", said.collect::<Vec<_>>().join(","))
        }
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A long text or list by its start, its end and a digest of the whole.
fn shortened(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            let units: Vec<u16> = text.encode_utf16().collect();
            if units.len() <= 400 {
                return value.clone();
            }
            json!({
                "start": String::from_utf16_lossy(&units[..40]),
                "end": String::from_utf16_lossy(&units[units.len() - 40..]),
                "length": units.len(),
                "digest": hex(text.as_bytes(), 16),
            })
        }
        Value::Array(all) if all.len() > 100 => json!({
            "start": all[..5].iter().map(shortened).collect::<Vec<_>>(),
            "end": all[all.len() - 5..].iter().map(shortened).collect::<Vec<_>>(),
            "length": all.len(),
            "digest": hex(flat(value).as_bytes(), 16),
        }),
        Value::Array(all) => all.iter().map(shortened).collect(),
        Value::Object(fields) => {
            let fields = fields
                .iter()
                .map(|(key, one)| (key.clone(), shortened(one)));
            Value::Object(fields.collect::<Map<_, _>>())
        }
        other => other.clone(),
    }
}

/// Runs a case in a folder of its own: for each call the git it asked for, and what it answered.
pub async fn run_case(case: &Value) -> Vec<Value> {
    let stage = Stage::new();
    let root = stage.root.to_str().expect("text").to_owned();
    let mut names = BTreeMap::new();
    let in_place = |value: &Value, names: &BTreeMap<String, String>| -> Vec<Value> {
        let mut text = value.to_string().replace("<root>", &root);
        for (name, commit) in names {
            text = text.replace(&format!("<{name}>"), commit);
        }
        serde_json::from_str(&text).expect("JSON")
    };
    for step in case["steps"].as_array().expect("steps") {
        let step = in_place(step, &names);
        take(&step, &mut names);
    }
    let (git, recording) = althar();
    let functions = Functions::new(git);
    let mut told = Vec::new();
    for call in case["calls"].as_array().expect("calls") {
        let call = in_place(call, &names);
        let (name, args) = call.split_first().expect("a function");
        let name = name.as_str().expect("its name");
        match name {
            "step" => take(args, &mut names),
            "look" => {
                let folder = Path::new(args[0].as_str().expect("a path"));
                told.push(look(folder, &root));
            }
            _ => {
                let answered = functions.call(name, args).await;
                let git = recording.taken();
                told.push(match answered {
                    Ok(answer) => json!({ "git": git, "answer": answer }),
                    Err(failed) => json!({ "git": git, "failed": failed }),
                });
            }
        }
    }
    let told = told.iter().map(|one| {
        let text = one.to_string().replace(&root, "<root>");
        shortened(&serde_json::from_str(&text).expect("JSON"))
    });
    told.collect()
}
