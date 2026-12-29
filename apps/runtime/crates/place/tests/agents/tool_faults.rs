//! Where the TypeScript would lose something of the person's and the Rust doesn't: a server of their own written over, a
//! file that can't be read as it is, a link of theirs pointed elsewhere. Held to no vector, as the two differ here on
//! purpose (docs/plans/native/runtime.md).

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::servers::SyncedAgent;
use althar_rt_place::agents::tools::skill_sync::{self, SkillRecord};
use althar_rt_place::agents::tools::sync::{self, SyncRecord, Way};
use althar_rt_place::agents::tools::{Io, Runs, Said, repositories, servers};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::tool_sync::{computer, put, tree};

const CLAUDE: &str = ".claude.json";
const CODEX: &str = ".codex/config.toml";
const OPENCODE: &str = ".config/opencode/opencode.json";

/// Claude Code's and Codex's commands over their own files, as far as these tests write; those in `fails` don't write, and say so.
struct Agents {
    home: String,
    fails: Mutex<Vec<&'static str>>,
}

impl Agents {
    fn claude(&self, args: &[String]) {
        let file = Path::new(&self.home).join(CLAUDE);
        let text = std::fs::read_to_string(&file).unwrap_or("{}".to_owned());
        let mut config: Value = serde_json::from_str(&text).unwrap();
        let servers = &mut config["mcpServers"];
        if args[1] == "remove" {
            servers.as_object_mut().unwrap().remove(&args[4]);
        } else {
            servers[&args[4]] = serde_json::from_str(&args[5]).unwrap();
        }
        std::fs::write(file, config.to_string()).unwrap();
    }

    fn codex(&self, args: &[String]) {
        let file = Path::new(&self.home).join(CODEX);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let table = format!("[mcp_servers.{}]\n", args[2]);
        // Each table is its head and its command.
        let mut lines = text.split_inclusive('\n');
        let mut left = String::new();
        while let Some(line) = lines.next() {
            if line == table {
                lines.next();
            } else {
                left.push_str(line);
            }
        }
        if args[1] == "add" {
            let command = args.last().unwrap();
            left.push_str(&format!("{table}command = \"{command}\"\n"));
        }
        std::fs::write(file, left).unwrap();
    }
}

impl Runs for Agents {
    fn run(&self, program: &'static str, args: Vec<String>) -> BoxFuture<'_, Said> {
        let line = format!("{program} {}", args.join(" "));
        let fails = self.fails.lock().unwrap();
        let fails = fails.iter().any(|fails| line.contains(fails));
        if !fails && program == "claude" {
            self.claude(&args);
        } else if !fails {
            self.codex(&args);
        }
        let said = Said {
            code: fails.into(),
            output: format!("{program} couldn't write"),
        };
        Box::pin(async move { said })
    }
}

/// A home, its agents' commands, and sync over both.
struct Home {
    _folder: tempfile::TempDir,
    at: String,
    agents: Arc<Agents>,
    io: Io,
}

fn home(files: &Value) -> Home {
    let folder = tempfile::tempdir().unwrap();
    let at = std::fs::canonicalize(folder.path()).unwrap();
    let at = at.to_str().unwrap().to_owned();
    put(&at, files);
    let agents = Arc::new(Agents {
        home: at.clone(),
        fails: Mutex::default(),
    });
    let io = Io {
        theirs: Arc::new(computer(&at)),
        folder: Path::new(&at).join("profile").into(),
        run: agents.clone(),
        now: "2026-11-07T10:00:00.000Z".into(),
        health: Arc::default(),
    };
    Home {
        _folder: folder,
        at,
        agents,
        io,
    }
}

impl Home {
    fn fails(&self, lines: &[&'static str]) {
        *self.agents.fails.lock().unwrap() = lines.to_vec();
    }

    fn json(&self, path: &str) -> Value {
        serde_json::from_str(&tree(&self.at)[path]).unwrap()
    }

    fn added(&self) -> Vec<(SyncedAgent, String)> {
        let added = SyncRecord::read(&self.io.folder).added.into_iter();
        added.map(|one| (one.agent, one.spec.name)).collect()
    }
}

/// One server set up in two ways, Claude Code's with a field Althar doesn't know.
fn two_ways() -> Value {
    let claude = json!({ "mcpServers": { "twice": theirs() } });
    let opencode = json!({ "mcp": { "twice": { "type": "local", "command": ["two"] } } });
    json!({ CLAUDE: claude.to_string(), OPENCODE: opencode.to_string() })
}

fn theirs() -> Value {
    json!({ "type": "stdio", "command": "one", "timeout": 7 })
}

#[tokio::test]
async fn a_server_written_over_is_given_back_as_it_was() {
    let home = home(&two_ways());
    sync::turn_on(&home.io).await.unwrap();
    sync::pick_way(&home.io, "twice", Way::OpenCode)
        .await
        .unwrap();
    let picked = home.json(CLAUDE);
    assert_eq!(picked["mcpServers"]["twice"]["command"], "two");
    assert_eq!(sync::turn_off(&home.io, true).await.unwrap(), [""; 0]);
    assert_eq!(home.json(CLAUDE)["mcpServers"]["twice"], theirs());
}

#[tokio::test]
async fn a_server_that_couldnt_be_written_over_is_put_back() {
    let home = home(&two_ways());
    sync::turn_on(&home.io).await.unwrap();
    home.fails(&[r#""two""#]);
    let picked = sync::pick_way(&home.io, "twice", Way::OpenCode).await;
    let errors = picked.unwrap().errors;
    assert_eq!(errors, ["Claude Code: claude couldn't write"]);
    assert_eq!(home.json(CLAUDE)["mcpServers"]["twice"], theirs());
    assert_eq!(home.added(), [(SyncedAgent::Codex, "twice".to_owned())]);
}

#[tokio::test]
async fn what_althar_wrote_in_a_file_that_cant_be_read_stays_its_own() {
    let files = json!({ OPENCODE: r#"{"mcp":{"a":{"type":"local","command":["a"]}}}"# });
    let home = home(&files);
    sync::turn_on(&home.io).await.unwrap();
    let written = tree(&home.at)[CLAUDE].clone();
    put(&home.at, &json!({ CLAUDE: "{ half" }));
    let errors = sync::turn_off(&home.io, true).await.unwrap();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("Claude Code: ~/.claude.json: "));
    let claudes = (SyncedAgent::Claude, "a".to_owned());
    assert!(home.added().contains(&claudes));
    // The same where it is kept out, or the server is removed from every agent.
    sync::keep_out(&home.io, SyncedAgent::Claude, "a")
        .await
        .unwrap();
    assert!(home.added().contains(&claudes));
    drop(servers::remove(&home.io, "a").await);
    assert!(home.added().contains(&claudes));
    // Once it can be, it is taken out.
    put(&home.at, &json!({ CLAUDE: written }));
    sync::turn_off(&home.io, true).await.unwrap();
    assert_eq!(home.json(CLAUDE)["mcpServers"], json!({}));
    assert!(!home.added().contains(&claudes));
}

#[tokio::test]
async fn undoing_a_copy_says_what_each_agent_couldnt() {
    let home = home(&json!({ OPENCODE: "{}" }));
    sync::turn_on(&home.io).await.unwrap();
    let files = json!({ OPENCODE: r#"{"mcp":{"a":{"type":"local","command":["a"]}}}"# });
    put(&home.at, &files);
    sync::reconcile(&home.io).await.unwrap();
    let since = SyncRecord::read(&home.io.folder).since;
    home.fails(&["remove"]);
    sync::undo_since(&home.io, &since[0].id).await.unwrap();
    let record = SyncRecord::read(&home.io.folder);
    let said = [
        "Claude Code: claude couldn't write",
        "Codex: codex couldn't write",
    ];
    assert_eq!(record.errors, said);
    assert!(record.since[0].undone);
}

#[tokio::test]
async fn a_sign_in_never_runs_what_a_server_is_called() {
    let home = home(&json!({}));
    let line = sync::sign_in(&home.io, SyncedAgent::Codex, "a; touch b").await;
    assert_eq!(line.unwrap().unwrap(), "codex mcp login 'a; touch b'");
}

#[test]
fn a_link_of_the_persons_pointed_elsewhere_is_pointed_back() {
    let files = json!({
        "kept/notes/SKILL.md": "one\n",
        ".claude/skills/notes": "-> kept/notes",
        ".agents/skills/notes/SKILL.md": "two\n",
    });
    let home = home(&files);
    skill_sync::turn_on(&home.io).unwrap();
    skill_sync::pick(&home.io, "notes", Way::Codex).unwrap();
    let link = |home: &Home| tree(&home.at)[".claude/skills/notes"].clone();
    assert_eq!(link(&home), format!("-> {}/.agents/skills/notes", home.at));
    let record = SkillRecord::read(&home.io.folder);
    assert_eq!(record.linked.len(), 1);
    skill_sync::turn_off(&home.io, true).unwrap();
    assert_eq!(link(&home), format!("-> {}/kept/notes", home.at));
}

#[tokio::test]
async fn a_pipe_where_a_file_would_be_is_never_waited_on() {
    let home = home(&json!({ "repo/README.md": "", ".claude/skills/notes/README.md": "" }));
    for path in ["repo/.mcp.json", ".claude/skills/notes/SKILL.md"] {
        let made = std::process::Command::new("mkfifo")
            .arg(Path::new(&home.at).join(path))
            .status();
        assert!(made.unwrap().success());
    }
    let theirs = home.io.theirs.clone();
    let read = tokio::task::spawn_blocking(move || {
        let found = repositories::servers(&[format!("{}/repo", theirs.home)]);
        (
            found.len(),
            skill_sync::plan(&theirs, &SkillRecord::default())
                .links
                .len(),
        )
    });
    let read = tokio::time::timeout(Duration::from_secs(10), read).await;
    assert_eq!(read.expect("waited on a pipe").unwrap().0, 0);
}
