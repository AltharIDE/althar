//! What is read of other tools' work, held to the TypeScript's
//! (packages/runtime/tests/workspace/elsewhere/elsewhereVectors.test.ts): each case's files are written and its databases
//! made in a folder of its own, `<run>` in what they say and in what is read.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use althar_agents::system::{System, Variables};
use althar_domain::OtherTool;
use althar_kit::files::real_path;
use althar_kit::machine::spawner::Lanes;
use althar_rt_place::elsewhere::conversations::{
    Agent, Conversation, Message, Role, claude_folder, claude_sessions, codex_threads, title_from,
    transcript_of,
};
use althar_rt_place::elsewhere::open::{
    Kept, Process, locked_inodes, names_in, open_among, processes_of, tool_of,
};
use althar_rt_place::elsewhere::places::{Made, Places, Roots, made_by};
use althar_rt_place::elsewhere::setups::{setups_in, toml_key, with_places, yaml_script};
use althar_rt_place::elsewhere::stores::{Recorded, read_stores};
use rusqlite::Connection;
use ruzstd::encoding::{CompressionLevel, compress_to_vec};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

use common::support::vectors;

/// The cases of a kind, each with what it is given and what the TypeScript made of it.
fn cases(kind: &str) -> Vec<(String, Value, Value)> {
    let read = |text: String| -> Value { serde_json::from_str(&text).unwrap() };
    let all = vectors("elsewhere.json").into_iter();
    let all = all.map(|one| (one.name, read(one.input.text()), read(one.output.text())));
    let ours: Vec<_> = all.filter(|(_, input, _)| input["kind"] == kind).collect();
    assert!(!ours.is_empty(), "no case of {kind}");
    ours
}

fn of<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap()
}

/// A folder made as a case gives it.
struct Folder {
    root: PathBuf,
    _kept: TempDir,
}

impl Folder {
    fn of(given: &Value) -> Self {
        let kept = tempfile::tempdir().unwrap();
        let folder = Self {
            root: real_path(kept.path()).unwrap(),
            _kept: kept,
        };
        for (name, said) in entries(given, "files") {
            fs::write(folder.at(name), folder.here(said.as_str().unwrap())).unwrap();
        }
        for (name, said) in entries(given, "zst") {
            let said = folder.here(said.as_str().unwrap());
            let packed = compress_to_vec(said.as_bytes(), CompressionLevel::Fastest);
            fs::write(folder.at(name), packed).unwrap();
        }
        for (name, statements) in entries(given, "databases") {
            let database = Connection::open(folder.at(name)).unwrap();
            for statement in statements.as_array().unwrap() {
                let statement = folder.here(statement.as_str().unwrap());
                database.execute_batch(&statement).unwrap();
            }
        }
        folder
    }

    fn root(&self) -> &str {
        self.root.to_str().unwrap()
    }

    fn here(&self, said: &str) -> String {
        said.replace("<run>", self.root())
    }

    fn at(&self, name: &str) -> PathBuf {
        let path = (self.root).join(name.replace("<run->", &claude_folder(self.root())));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }

    fn places(&self) -> Places {
        Places::of(
            &self.root.join("home"),
            &Variables::default(),
            System::Linux,
        )
    }

    /// What was read, the folder's own path said as `<run>`.
    fn said(&self, read: &Value) -> Value {
        let said = read.to_string();
        let said = said.replace(&claude_folder(self.root()), "<run->");
        serde_json::from_str(&said.replace(self.root(), "<run>")).unwrap()
    }
}

fn entries<'a>(given: &'a Value, name: &str) -> impl Iterator<Item = (&'a String, &'a Value)> {
    given[name].as_object().into_iter().flatten()
}

fn conversations(mut found: Vec<Conversation>) -> Value {
    found.sort_by(|a, b| a.id.cmp(&b.id));
    let one = |one: Conversation| {
        json!({
            "agent": one.agent.as_str(),
            "id": one.id,
            "file": one.file,
            "cwd": one.cwd,
            "title": one.title,
            "startedAt": one.started_at,
            "lastAt": one.last_at,
            "prompts": one.prompts,
        })
    };
    found.into_iter().map(one).collect()
}

#[test]
fn knows_the_places_each_tool_keeps_its_work_in() {
    for (name, input, output) in cases("places") {
        let places = Places::of(
            Path::new("/home/me"),
            &of(&input["env"]),
            of::<System>(&input["system"]),
        );
        let read = json!({
            "home": places.home,
            "claude": places.claude,
            "codex": places.codex,
            "t3": places.t3,
            "paradev": places.paradev,
            "orca": places.orca,
            "conductor": places.conductor,
            "cursor": places.cursor,
        });
        assert_eq!(read, output, "{name}");
    }
}

#[test]
fn tells_which_tool_made_a_worktree_by_where_it_is() {
    let places = Places::of(Path::new("/home/me"), &Variables::default(), System::Linux);
    for (name, input, output) in cases("made") {
        let roots = Roots {
            orca: of(&input["roots"]["orca"]),
            t3: of(&input["roots"]["t3"]),
            paradev: of(&input["roots"]["paradev"]),
        };
        let made = Made {
            path: text(&input, "path"),
            repository: Path::new(text(&input, "repository")),
            codex_marked: of(&input["codexMarked"]),
        };
        assert_eq!(json!(made_by(made, &places, &roots)), output, "{name}");
    }
}

#[test]
fn reads_setups_as_each_tools_own_code_does() {
    for (name, input, output) in cases("yaml") {
        let read = yaml_script(text(&input, "body"), text(&input, "key"));
        assert_eq!(json!(read), output, "{name}");
    }
    for (name, input, output) in cases("toml") {
        let read = toml_key(
            text(&input, "body"),
            text(&input, "table"),
            text(&input, "key"),
        );
        let read = read.map_or(Value::Null, |read| {
            serde_json::from_str(&read.text()).unwrap()
        });
        assert_eq!(read, output, "{name}");
    }
    for (name, input, output) in cases("placed") {
        let tool: OtherTool = of(&input["tool"]);
        let (root, branch) = (text(&input, "root"), text(&input, "branch"));
        let read = with_places(tool, text(&input, "command"), root, branch);
        assert_eq!(json!(read), output, "{name}");
    }
    for (name, input, output) in cases("setups") {
        let folder = Folder::of(&input);
        let one = |one: althar_rt_place::elsewhere::setups::FoundSetup| {
            json!({
                "tool": one.tool,
                "file": one.file,
                "commands": one.commands,
                "copy": one.copy,
            })
        };
        let read = setups_in(&folder.root, "main").into_iter().map(one);
        assert_eq!(folder.said(&read.collect()), output, "{name}");
    }
}

#[test]
fn reads_each_tools_store_from_a_copy() {
    for (name, input, output) in cases("stores") {
        let folder = Folder::of(&input);
        // Two folders whose names differ in case alone are one on a disk that ignores it, as a Mac's: not what it was given.
        let config = folder.root.join("home/.config");
        let gives = |name: &str| input.to_string().contains(&format!("/.config/{name}/"));
        if gives("orca") && gives("Orca") && is_one(&config.join("orca"), &config.join("Orca")) {
            continue;
        }
        let stores = read_stores(&folder.places());
        let one = |one: Recorded| {
            let pull = one.pull_request;
            json!({
                "tool": one.tool,
                "path": one.path,
                "name": one.name,
                "asked": one.asked,
                "pullRequest": pull.map(|pull| json!({ "number": pull.number, "url": pull.url })),
                "archived": one.archived,
                "createdAt": one.created_at,
            })
        };
        let worktrees: Value = stores.worktrees.into_iter().map(one).collect();
        let roots = stores.roots;
        let read = json!({
            "worktrees": worktrees,
            "roots": { "orca": roots.orca, "t3": roots.t3, "paradev": roots.paradev },
        });
        assert_eq!(folder.said(&read), output, "{name}");
    }
}

fn is_one(folder: &Path, other: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let file = |path: &Path| {
        fs::metadata(path)
            .ok()
            .map(|there| (there.dev(), there.ino()))
    };
    file(folder).is_some() && file(folder) == file(other)
}

#[test]
fn reads_a_store_once_whichever_way_its_folder_is_named() {
    let kept = json!({ "worktreeMeta": { "r::/trees/a": { "displayName": "A" } } }).to_string();
    let at = "home/.config/orca/profiles/local-default/orca-data.json";
    let folder = Folder::of(&json!({ "files": { at: kept } }));
    let config = folder.root.join("home/.config");
    if !config.join("Orca").exists() {
        std::os::unix::fs::symlink(config.join("orca"), config.join("Orca")).unwrap();
    }
    assert_eq!(read_stores(&folder.places()).worktrees.len(), 1);
}

#[test]
fn lists_conversations_and_reads_one_whole() {
    for (name, input, output) in cases("folder") {
        assert_eq!(claude_folder(text(&input, "cwd")), output, "{name}");
    }
    for (name, input, output) in cases("title") {
        assert_eq!(title_from(text(&input, "words")), output, "{name}");
    }
    for (name, input, output) in cases("claude") {
        let folder = Folder::of(&input);
        let found = claude_sessions(&folder.places(), &[folder.here("<run>/app")]);
        assert_eq!(folder.said(&conversations(found)), output, "{name}");
    }
    for (name, input, output) in cases("codex") {
        let folder = Folder::of(&input);
        let found = codex_threads(&folder.places(), &[folder.here("<run>/app")]);
        let mut read = folder.said(&conversations(found));
        // When a rollout's file was last written is this run's own, so its case leaves it out.
        for (one, theirs) in
            (read.as_array_mut().unwrap().iter_mut()).zip(output.as_array().unwrap())
        {
            if theirs.get("lastAt").is_none() {
                one.as_object_mut().unwrap().remove("lastAt");
            }
        }
        assert_eq!(read, output, "{name}");
    }
    for (name, input, output) in cases("said") {
        let folder = Folder::of(&input);
        let packed = input.get("zst").is_some();
        let file = if packed { "a.jsonl.zst" } else { "a.jsonl" };
        let agent = match text(&input, "agent") {
            "codex" => Agent::Codex,
            _ => Agent::ClaudeCode,
        };
        let one = |one: Message| {
            let role = match one.role {
                Role::Person => "person",
                Role::Agent => "agent",
            };
            json!({ "role": role, "text": one.text, "at": one.at })
        };
        let read = transcript_of(agent, &folder.root.join(file)).unwrap();
        let read: Value = read.into_iter().map(one).collect();
        assert_eq!(read, output, "{name}");
    }
}

#[test]
fn knows_a_tools_process_and_what_it_has_open() {
    for (name, input, output) in cases("listed") {
        let one = |one: Process| json!({ "pid": one.pid, "args": one.args });
        let read = processes_of(text(&input, "listing")).into_iter().map(one);
        assert_eq!(read.collect::<Value>(), output, "{name}");
    }
    for (name, input, output) in cases("process") {
        let read = tool_of(text(&input, "args")).map(Agent::as_str);
        assert_eq!(json!(read), output, "{name}");
    }
    for (name, input, output) in cases("names") {
        let process = Process {
            pid: 1,
            args: text(&input, "args").to_owned(),
        };
        let agent = Agent::from_word(text(&input, "agent")).unwrap();
        let read = names_in(&process, agent, text(&input, "id"));
        assert_eq!(json!(read), output, "{name}");
    }
    for (name, input, output) in cases("locks") {
        let read: Vec<u64> = locked_inodes(text(&input, "locks")).into_iter().collect();
        assert_eq!(json!(read), output, "{name}");
    }
}

#[tokio::test]
async fn takes_what_a_tool_left_only_where_its_process_is_there() {
    let spawner = Lanes::new();
    for (name, input, output) in cases("open") {
        let folder = Folder::of(&input);
        let processes = input["processes"].as_array().map(|all| {
            let one = |one: &Value| Process {
                pid: of(&one["pid"]),
                args: text(one, "args").to_owned(),
            };
            all.iter().map(one).collect()
        });
        let kept = [Kept {
            agent: Agent::from_word(text(&input, "agent")).unwrap(),
            id: text(&input, "id").to_owned(),
        }];
        let (places, system) = (folder.places(), of::<System>(&input["system"]));
        let read = open_among(&spawner, &kept, &places, system, processes).await;
        assert_eq!(json!(read.map(Agent::as_str)), output, "{name}");
    }
}
