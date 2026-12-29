//! The person's servers and skills kept the same in each of their agents, held to the TypeScript's (packages/runtime/tests/
//! agents/tools/syncVectors.test.ts): a home, what is done in it step by step, and after each what it gave, the files it
//! changed, what Althar keeps, and what it would do next. The agents' own commands are played as the case tells them.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

use althar_agents::servers::{ServerStatus, SyncedAgent};
use althar_agents::system::{Computer, System, Variables};
use althar_rt_place::agents::tools::sync::{SyncRecord, Way};
use althar_rt_place::agents::tools::{Io, Runs, Said, health, servers, skill_sync, sync};
use althar_rt_store::ActError;
use futures_util::future::BoxFuture;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::support::{refusal, same, vectors};

/// The agents' commands as a case tells them: each asked for once, answered and its files left as it says.
struct Played {
    home: String,
    ran: Mutex<Vec<Value>>,
}

impl Runs for Played {
    fn run(&self, program: &'static str, args: Vec<String>) -> BoxFuture<'_, Said> {
        let line = [&[program.to_owned()], args.as_slice()].concat().join(" ");
        let mut ran = self.ran.lock().unwrap();
        let at = ran.iter().position(|one| one["line"] == line.as_str());
        let at = at.unwrap_or_else(|| panic!("asked {line}, of {ran:?}"));
        let one = ran.remove(at);
        for (path, text) in one["leaves"].as_object().unwrap() {
            if let Some(text) = text.as_str() {
                let file = Path::new(&self.home).join(path);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
        }
        let said = Said {
            code: one["code"].as_i64().unwrap(),
            output: one["output"].as_str().unwrap().to_owned(),
        };
        Box::pin(async move { said })
    }
}

/// Writes a file, links it, or takes it out.
pub fn put(home: &str, files: &Value) {
    for (path, holds) in files.as_object().into_iter().flatten() {
        let at = Path::new(home).join(path);
        let holds = holds.as_str();
        let to = holds.and_then(|holds| holds.strip_prefix("-> "));
        if (holds.is_none() || to.is_some()) && std::fs::symlink_metadata(&at).is_ok() {
            std::fs::remove_file(&at).unwrap();
        }
        let Some(holds) = holds else { continue };
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        match to {
            Some(to) => std::os::unix::fs::symlink(Path::new(home).join(to), at).unwrap(),
            None => std::fs::write(at, holds.replace("$HOME", home)).unwrap(),
        }
    }
}

/// Every file in a folder, by its path; a link as where it goes.
pub fn tree(home: &str) -> BTreeMap<String, String> {
    fn walk(home: &str, folder: &Path, tree: &mut BTreeMap<String, String>) {
        for entry in std::fs::read_dir(folder).unwrap().map(Result::unwrap) {
            let at = entry.path();
            let path = at.strip_prefix(home).unwrap().to_str().unwrap().to_owned();
            if at.is_symlink() {
                let to = std::fs::read_link(&at).unwrap();
                tree.insert(path, format!("-> {}", to.display()));
            } else if at.is_dir() {
                walk(home, &at, tree);
            } else {
                tree.insert(path, std::fs::read_to_string(&at).unwrap());
            }
        }
    }
    let mut all = BTreeMap::new();
    walk(home, Path::new(home), &mut all);
    all
}

const RECORDS: [&str; 3] = [
    "profile/mcp-sync.json",
    "profile/mcp-health.json",
    "profile/skill-sync.json",
];

/// A record as both keep it: without the lists and marks that say nothing, which each leaves out at other times.
fn plain(mut record: Value) -> Value {
    let none = json!({ "claude": [], "codex": [], "opencode": [] });
    let nothing = [
        ("errors", json!([])),
        ("looked", json!(false)),
        ("checkedAt", Value::Null),
        ("files", json!({})),
        ("others", json!({})),
        ("began", json!([])),
        ("replaced", json!([])),
        ("keptOut", none.clone()),
        ("seen", none),
        ("picks", json!({})),
        ("linked", json!([])),
        ("added", json!([])),
        ("since", json!([])),
        ("signedIn", json!([])),
    ];
    for (name, nothing) in nothing {
        if record.get(name) == Some(&nothing) {
            record.as_object_mut().unwrap().remove(name);
        }
    }
    record
}

fn records(after: &BTreeMap<String, String>) -> Value {
    let read = |path: &str| {
        let text = after.get(path)?;
        let value = serde_json::from_str(text).map(plain);
        Some((path.to_owned(), value.unwrap_or(json!(text))))
    };
    Value::Object(RECORDS.into_iter().filter_map(read).collect())
}

fn read<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

/// What an adding or a taking out gave: nothing, or its refusal.
fn refused(done: Result<(), ActError>) -> Value {
    let Err(error) = done else {
        return Value::Null;
    };
    // The TypeScript gives no code where what Althar keeps can't be read.
    if let ActError::Said { words, .. } = &error
        && words.starts_with("Althar can’t read what it keeps")
    {
        return json!({ "failed": words });
    }
    let mut said = json!({ "refused": refusal(&error) });
    if let ActError::Said { words, .. } = &error {
        said["message"] = json!(words);
    }
    said
}

async fn doing(io: &Io, home: &str, step: &Value) -> io::Result<Value> {
    let name = step["name"].as_str().unwrap_or_default();
    let agent = || read::<SyncedAgent>(&step["agent"]);
    let takes_back = step["takeBack"] == true;
    match step["do"].as_str().unwrap() {
        "on" => return Ok(json!(sync::turn_on(io).await?.errors)),
        "reconcile" => return Ok(json!(sync::reconcile(io).await?.errors)),
        "off" => return Ok(json!(sync::turn_off(io, takes_back).await?)),
        "keepOut" => sync::keep_out(io, agent(), name).await?,
        "putBack" => drop(sync::put_back(io, agent(), name).await?),
        "pick" => {
            let way: Way = read(&step["way"]);
            sync::pick_way(io, name, way).await?;
        }
        "undo" => {
            let since = SyncRecord::read(&io.folder)?.since;
            let line = since.get(step["line"].as_u64().unwrap() as usize);
            let id = line.map_or("no such line", |line| line.id.as_str());
            sync::undo_since(io, id).await?;
        }
        "signIn" => return Ok(json!(sync::sign_in(io, agent(), name).await?)),
        "check" => drop(health::check(io).await),
        "note" => {
            let status = match step["status"].as_str().unwrap() {
                "connected" => ServerStatus::Connected,
                "failed" => ServerStatus::Failed,
                "needs-auth" => ServerStatus::NeedsAuth,
                "pending" => ServerStatus::Pending,
                _ => ServerStatus::Disabled,
            };
            health::note(io, agent(), name, status, step["why"].as_str()).await;
        }
        "add" => {
            let agents: Vec<SyncedAgent> = read(&step["agents"]);
            return Ok(refused(
                servers::add(io, &read(&step["server"]), &agents).await,
            ));
        }
        "remove" => return Ok(refused(servers::remove(io, name).await)),
        "skillsOn" => skill_sync::turn_on(io)?,
        "skillsReconcile" => skill_sync::reconcile(io)?,
        "skillsOff" => skill_sync::turn_off(io, takes_back)?,
        "keepSkillOut" => skill_sync::keep_out(io, agent(), name)?,
        "putSkillBack" => skill_sync::put_back(io, agent(), name)?,
        "pickSkill" => skill_sync::pick(io, name, read(&step["way"]))?,
        "write" => put(home, &step["files"]),
        "later" | "env" => {}
        other => panic!("nothing does {other}"),
    }
    Ok(Value::Null)
}

/// How each stands in each agent, by its name.
fn by_name(mut plan: Value) -> Value {
    let here = plan["here"].take();
    let rows = here.as_array().unwrap().iter();
    let row = |row: &Value| (row[0].as_str().unwrap().to_owned(), row[1].clone());
    plan["here"] = Value::Object(rows.map(row).collect());
    plan
}

/// The person's computer, their home that folder.
pub fn computer(home: &str) -> Computer {
    Computer {
        system: System::Linux,
        home: home.to_owned(),
        env: Variables::default(),
        ..Computer::here()
    }
}

#[tokio::test]
async fn keeps_the_persons_servers_and_skills_the_same_as_the_typescript_does() {
    for (name, input, output) in vectors(include_str!("../vectors/tool-sync.json")) {
        let folder = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(folder.path()).unwrap();
        let home = home.to_str().unwrap();
        let named = |value: &Value| -> Value {
            serde_json::from_str(&value.to_string().replace("$HOME", home)).unwrap()
        };
        put(home, &input["files"]);
        let mut theirs = Arc::new(computer(home));
        let mut before = tree(home);
        let steps = input["steps"].as_array().unwrap().iter();
        for (step, came) in steps.zip(output.as_array().unwrap()) {
            let played = Arc::new(Played {
                home: home.to_owned(),
                ran: Mutex::new(read(&named(&step["ran"]))),
            });
            let io = Io {
                theirs: theirs.clone(),
                folder: Path::new(home).join("profile").into(),
                run: played.clone(),
                now: step["at"].as_str().unwrap().into(),
                health: Arc::default(),
                stopping: Arc::new(|| false),
            };
            let gives = doing(&io, home, &step["step"]).await;
            let gives = gives.unwrap_or_else(|error| json!({ "failed": error.to_string() }));
            let what = format!("{name}: {}", step["step"]);
            let left = played.ran.lock().unwrap().clone();
            assert!(left.is_empty(), "{what}: never asked {left:?}");
            let after = tree(home);
            let changed: Map<String, Value> = before
                .keys()
                .chain(after.keys())
                .filter(|path| before.get(*path) != after.get(*path))
                .filter(|path| !RECORDS.contains(&path.as_str()))
                .map(|path| (path.clone(), json!(after.get(path))))
                .collect();
            let (_, plan) = sync::state(&theirs, &io.folder);
            let (_, skills) = skill_sync::state(&theirs, &io.folder);
            let mine = json!({
                "gives": gives,
                "changed": changed,
                "records": records(&after),
                "servers": by_name(json!(plan)),
                "skills": by_name(json!(skills)),
            });
            let mut came = named(came);
            for (_, record) in came["records"].as_object_mut().unwrap() {
                *record = plain(record.take());
            }
            same(&what, &mine, &came);
            before = after;
            // From the next step on.
            if step["step"]["do"] == "env" {
                let env: BTreeMap<String, String> = read(&named(&step["step"]["env"]));
                theirs = Arc::new(Computer {
                    env: env.into_iter().collect(),
                    ..computer(home)
                });
            }
        }
    }
}
