//! A person's skills, step by step as the TypeScript's vectors do them (packages/runtime/tests/agents/tools/
//! skillVectors.test.ts), over a GitHub that answers what the vector says: what each step gave, what was asked, and what
//! the store then held. A folder's modes are a Mac's and Linux's.

#![cfg(unix)]

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use althar_skills::github::{Approval, GitHub, ReviewCard, SkillSource, UpdateCheck};
use althar_skills::runs::{Chosen, Layout, Run};
use althar_skills::skill::Files;
use althar_skills::store::{Listed, SkillStore};
use althar_skills::{SkillError, StoreFailed};
use althar_web::{Proxies, Web};
use serde_json::{Value, json};

/// The answers of the step under way, and what was asked of them.
#[derive(Default)]
struct Hub {
    answers: Mutex<Value>,
    asked: Mutex<Vec<String>>,
}

/// GitHub's API under `/api` and its raw host under `/raw`; where they are.
fn hub() -> (Arc<Hub>, String) {
    let hub = Arc::<Hub>::default();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let answers = hub.clone();
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            answered(&answers, stream);
        }
    });
    (hub, at)
}

fn answered(hub: &Hub, mut stream: TcpStream) {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        head.extend(byte);
    }
    let head = String::from_utf8(head).unwrap();
    let path = head.split(' ').nth(1).unwrap().to_owned();
    assert!(!head.to_lowercase().contains("authorization"));
    assert!(head.contains("x-github-api-version: 2022-11-28"));
    let answer = hub.answers.lock().unwrap()[&path].clone();
    hub.asked.lock().unwrap().push(path);
    let body = answer["body"].as_str().unwrap_or_default();
    let location = answer["location"].as_str().unwrap_or_default();
    let (status, length) = (answer["status"].as_u64().unwrap_or(500), body.len());
    let said = format!(
        "HTTP/1.1 {status} x\r\nlocation: {location}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
    );
    let _ = stream.write_all(said.as_bytes());
}

fn github(at: &str) -> GitHub {
    let web = Web::new(Proxies::none());
    GitHub::at(web, format!("{at}/api"), format!("{at}/raw"))
}

struct Stage {
    folder: PathBuf,
    store: SkillStore,
    github: GitHub,
    /// Each version reviewed, by where it is from.
    reviewed: HashMap<String, String>,
}

/// What a folder holds, every file with its mode.
fn tree_of(root: &Path, under: &str, found: &mut serde_json::Map<String, Value>) {
    for entry in std::fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = format!("{under}{}", entry.file_name().to_str().unwrap());
        let meta = entry.metadata().unwrap();
        let mode = format!("{:o}", meta.permissions().mode() & 0o7777);
        if meta.is_dir() {
            found.insert(path.clone(), json!({ "folder": true, "mode": mode }));
            tree_of(&entry.path(), &format!("{path}/"), found);
        } else {
            let text = std::fs::read_to_string(entry.path()).unwrap();
            found.insert(path, json!({ "text": text, "mode": mode }));
        }
    }
}

impl Stage {
    fn review(&mut self, card: &ReviewCard) {
        let from = &card.source;
        let from = format!("{} {} {}", from.repo, from.subpath, from.sha);
        self.reviewed.insert(from, card.tree_hash.clone());
    }

    fn installs(&self) -> PathBuf {
        self.store.root().join("installs.json")
    }

    async fn does(&mut self, step: &Value) -> Result<Value, SkillError> {
        let text = |name: &str| step[name].as_str().unwrap_or_default().to_owned();
        let (store, github) = (self.store.clone(), self.github.clone());
        Ok(match step["do"].as_str().unwrap() {
            "find" => json!(github.find_skills(&text("repo"), &text("sha")).await?),
            "tree" => json!(github.resolve_tree(&text("repo"), &text("tree")).await?),
            "stage" => {
                let source = SkillSource {
                    repo: text("repo"),
                    subpath: text("subpath"),
                    r#ref: text("ref"),
                };
                let card = store.stage(&github, &source).await?;
                self.review(&card);
                json!(card)
            }
            "approve" => {
                let from = format!("{} {} {}", text("repo"), text("subpath"), text("sha"));
                let reviewed = self.reviewed.get(&from).cloned().unwrap_or_default();
                let hash = step["treeHash"].as_str().map(str::to_owned);
                json!(store.approve(Approval {
                    id: text("id"),
                    repo: text("repo"),
                    r#ref: text("ref"),
                    sha: text("sha"),
                    subpath: text("subpath"),
                    tree_hash: hash.unwrap_or(reviewed),
                    replace: step["replace"] == true,
                })?)
            }
            "updates" => {
                let mut said = Vec::new();
                for check in store.check_updates(&github).await? {
                    said.push(match check {
                        UpdateCheck::Current { id, sha } => {
                            json!({ "id": id, "state": "current", "sha": sha })
                        }
                        UpdateCheck::Available { id, card } => {
                            self.review(&card);
                            json!({ "id": id, "state": "available", "card": card })
                        }
                        UpdateCheck::Failed { id, error, .. } => {
                            json!({ "id": id, "state": "failed", "error": error })
                        }
                    });
                }
                said.into()
            }
            "back" => json!(store.roll_back(&text("id"))?),
            "active" => json!(store.set_active(&text("id"), step["active"] == true)?),
            "uninstall" => json!(store.uninstall(&text("id"))?),
            "listed" => {
                let listed = store.listed()?.into_iter().map(|one| match one {
                    Listed::Install(install) => json!(install),
                    Listed::Broken { id, .. } => json!({ "broken": id }),
                });
                listed.collect()
            }
            "project" => {
                let laid = store.project(&Run {
                    id: &text("run"),
                    agent: &text("agent"),
                    selected: &store.active()?,
                    capabilities: &[],
                    keep_out_of: &[PathBuf::from("/repo")],
                    layout: match step["layout"].as_str() {
                        Some("claude-plugin") => Layout::ClaudePlugin,
                        Some("agents") => Layout::Agents,
                        _ => Layout::Plain,
                    },
                })?;
                let mut tree = serde_json::Map::new();
                tree_of(&store.root().join("runs"), "", &mut tree);
                let at = laid.folder.to_str().unwrap();
                json!({
                    "directory": at.replace(self.folder.to_str().unwrap(), "$AT"),
                    "projected": laid.projected,
                    "omitted": laid.omitted,
                    "tree": tree,
                })
            }
            // Its answers say so already.
            "move" => Value::Null,
            "write" => {
                std::fs::write(self.installs(), text("installs")).unwrap();
                Value::Null
            }
            other => panic!("no step {other}"),
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_persons_skills_go_as_the_typescripts_do() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("vectors/store.json")).unwrap();
    for case in &cases {
        let (hub, at) = hub();
        let folder = tempfile::tempdir().unwrap();
        let folder_at = std::fs::canonicalize(folder.path()).unwrap();
        let mut stage = Stage {
            store: SkillStore::new(folder_at.join("skills")),
            github: github(&at),
            folder: folder_at,
            reviewed: HashMap::new(),
        };
        if let Some(installs) = case["input"]["installs"].as_str() {
            std::fs::create_dir_all(stage.store.root()).unwrap();
            std::fs::write(stage.installs(), installs).unwrap();
        }
        let steps = case["input"]["steps"].as_array().unwrap();
        for (step, said) in steps.iter().zip(case["output"].as_array().unwrap()) {
            *hub.answers.lock().unwrap() = step["answers"].clone();
            hub.asked.lock().unwrap().clear();
            let gave = stage.does(step).await.unwrap_or_else(|error| match error {
                SkillError::Refused(words) => json!({ "refused": words }),
                SkillError::Store(StoreFailed(_)) => json!({ "failed": true }),
            });
            let kept = std::fs::read_to_string(stage.installs()).ok();
            let asked = hub.asked.lock().unwrap().clone();
            let made = json!({ "gave": gave, "asked": asked, "installs": kept });
            let mut step = step.clone();
            step["answers"] = Value::Null;
            assert_eq!(made, *said, "{}: {step}", case["name"]);
        }
        // What was laid out read-only is removed whole.
        for run in ["r1", "r2"] {
            stage.store.release(run).unwrap();
            assert!(!stage.store.root().join("runs").join(run).exists());
        }
        let objects = stage.store.root().join("objects");
        for object in std::fs::read_dir(objects).into_iter().flatten() {
            let object = object.unwrap().path();
            let hash = object.file_name().unwrap().to_str().unwrap();
            assert!(stage.store.read(hash).is_ok());
            open(&object);
        }
    }
}

/// Opens a read-only tree up, for the test's folder to go.
fn open(folder: &Path) {
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    for entry in std::fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            open(&entry.path());
        }
    }
}

fn laid(store: &SkillStore, keep_out_of: &[PathBuf]) -> Result<PathBuf, StoreFailed> {
    let run = Run {
        id: "r1",
        agent: "pi",
        selected: &[],
        capabilities: &[],
        keep_out_of,
        layout: Layout::Plain,
    };
    store.project(&run).map(|laid| laid.folder)
}

#[test]
fn a_runs_copy_is_never_in_a_repository_nor_removed_through_a_link() {
    let folder = tempfile::tempdir().unwrap();
    let at = std::fs::canonicalize(folder.path()).unwrap();
    let theirs = at.join("theirs");
    std::fs::create_dir(&theirs).unwrap();
    std::fs::write(theirs.join("kept"), "theirs").unwrap();
    std::os::unix::fs::symlink(&at, folder.path().join("again")).unwrap();
    let store = SkillStore::new(at.join("repo/skills"));
    // Said by another way to the same place, one still not there among them.
    for repository in [
        "repo",
        "again/repo",
        "x/../repo",
        "repo/skills/runs/r1/pi/in",
    ] {
        assert!(
            laid(&store, &[at.join(repository)]).is_err(),
            "{repository}"
        );
    }
    assert!(laid(&store, std::slice::from_ref(&theirs)).is_ok());
    // Where its copy was, a link to a folder of the person's.
    store.release("r1").unwrap();
    std::fs::create_dir_all(store.root().join("runs/r1")).unwrap();
    std::os::unix::fs::symlink(&theirs, store.root().join("runs/r1/pi")).unwrap();
    laid(&store, &[]).unwrap();
    assert_eq!(
        std::fs::read_to_string(theirs.join("kept")).unwrap(),
        "theirs"
    );
    store.release("r1").unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn github_is_followed_to_where_a_repository_went_and_nowhere_else() {
    let (hub, at) = hub();
    let sha = "a".repeat(40);
    *hub.answers.lock().unwrap() = json!({
        "/api/repos/was/here/commits/main": { "status": 301, "location": "/api/repositories/5/commits/main" },
        "/api/repositories/5/commits/main": { "status": 200, "body": sha },
        "/api/repos/off/away/commits/main": { "status": 302, "location": "https://elsewhere.test/x" },
        "/api/repos/round/about/commits/main": { "status": 302, "location": "/api/repos/round/about/commits/main" },
    });
    let github = github(&at);
    assert_eq!(github.resolve_ref("was/here", "main").await, Ok(sha));
    for lost in ["off/away", "round/about"] {
        let refused = github.resolve_ref(lost, "main").await.unwrap_err();
        let why = "Althar couldn't reach it (fetch failed)";
        assert_eq!(
            refused.to_string(),
            format!("GitHub /repos/{lost}/commits/main: {why}")
        );
    }
}

/// A skill of one file, kept in the store.
fn kept(store: &SkillStore, says: &str) -> String {
    let mut files = Files::default();
    files.set("SKILL.md", says.into());
    store.put(&files).unwrap()
}

/// Its stored file changed by hand.
fn damage(store: &SkillStore, hash: &str) {
    let object = store.root().join("objects").join(hash);
    open(&object);
    std::fs::remove_file(object.join("SKILL.md")).unwrap();
    std::fs::write(object.join("SKILL.md"), "another").unwrap();
}

#[test]
fn a_damaged_skill_costs_a_run_no_other_and_is_put_right_by_adding_it_again() {
    let folder = tempfile::tempdir().unwrap();
    let store = SkillStore::new(folder.path().join("skills"));
    let (notes, mail) = (kept(&store, "notes"), kept(&store, "mail"));
    damage(&store, &notes);
    let chosen = |id: &str, hash: &str| Chosen {
        id: id.to_owned(),
        tree_hash: hash.to_owned(),
        needs: Vec::new(),
    };
    let selected = [chosen("notes", &notes), chosen("mail", &mail)];
    let run = Run {
        id: "r1",
        agent: "pi",
        selected: &selected,
        capabilities: &[],
        keep_out_of: &[],
        layout: Layout::Plain,
    };
    let laid = store.project(&run).unwrap();
    assert_eq!(laid.projected, ["mail"]);
    assert_eq!(laid.damaged.len(), 1);
    assert_eq!(laid.damaged[0].id, "notes");
    assert!(!laid.folder.join("notes").exists());

    assert_eq!(kept(&store, "notes"), notes);
    let laid = store.project(&run).unwrap();
    assert_eq!(laid.projected, ["notes", "mail"]);
    assert!(laid.damaged.is_empty());
    // Nothing of the damaged one is left beside it.
    let objects = std::fs::read_dir(store.root().join("objects")).unwrap();
    assert_eq!(objects.count(), 2);
    store.release("r1").unwrap();
    for hash in [notes, mail] {
        open(&store.root().join("objects").join(hash));
    }
}

#[test]
fn the_copies_of_runs_that_are_over_go_and_those_laid_out_now_stay() {
    let folder = tempfile::tempdir().unwrap();
    let before = SkillStore::new(folder.path().join("skills"));
    before.sweep().unwrap();
    laid(&before, &[]).unwrap();
    // Althar started again, a run of its own begun before it looks.
    let now = SkillStore::new(before.root());
    let run = Run {
        id: "r2",
        agent: "pi",
        selected: &[],
        capabilities: &[],
        keep_out_of: &[],
        layout: Layout::Plain,
    };
    let folder = now.project(&run).unwrap().folder;
    now.sweep().unwrap();
    assert!(!now.root().join("runs/r1").exists());
    assert!(folder.exists());
    now.release("r2").unwrap();
}
