//! What no vector holds of the person's servers and skills kept the same in each agent: where the Rust takes more care of
//! what is theirs than the TypeScript does (docs/plans/native/runtime.md), and what a stop or a file's mode leaves.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::servers::SyncedAgent;
use althar_rt_place::agents::tools::skill_sync::{self, SkillHere, SkillRecord};
use althar_rt_place::agents::tools::sync::{self, SyncRecord};
use althar_rt_place::agents::tools::{Io, Runs, Said, repositories, servers};
use althar_rt_store::ActError;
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
    says: Mutex<Option<&'static str>>,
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
        let says = self.says.lock().unwrap();
        let said = Said {
            code: fails.into(),
            output: says.map_or(format!("{program} couldn't write"), str::to_owned),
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
        says: Mutex::default(),
    });
    let io = Io {
        theirs: Arc::new(computer(&at)),
        folder: Path::new(&at).join("profile").into(),
        run: agents.clone(),
        now: "2026-11-07T10:00:00.000Z".into(),
        health: Arc::default(),
        stopping: Arc::new(|| false),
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
        let added = SyncRecord::read(&self.io.folder).unwrap().added.into_iter();
        added.map(|one| (one.agent, one.spec.name)).collect()
    }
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
    let since = SyncRecord::read(&home.io.folder).unwrap().since;
    home.fails(&["remove"]);
    sync::undo_since(&home.io, &since[0].id).await.unwrap();
    let record = SyncRecord::read(&home.io.folder).unwrap();
    let said = [
        "Claude Code: claude couldn't write",
        "Codex: codex couldn't write",
    ];
    assert_eq!(record.errors, said);
    assert!(record.since[0].undone);
}

fn words(done: Result<(), ActError>) -> String {
    match done {
        Err(ActError::Said { words, .. }) => words,
        done => panic!("{done:?}"),
    }
}

#[tokio::test]
async fn a_server_removed_stays_out_of_an_agent_whose_file_cant_be_read() {
    let home = home(&json!({ OPENCODE: r#"{"mcp":{"a":{"type":"local","command":["a"]}}}"# }));
    sync::turn_on(&home.io).await.unwrap();
    let written = tree(&home.at)[CLAUDE].clone();
    put(&home.at, &json!({ CLAUDE: "{ half" }));
    let said = words(servers::remove(&home.io, "a").await);
    assert!(
        said.contains("Claude Code") && said.contains("its settings can’t be read"),
        "{said}"
    );
    // Once it can be read, it isn't copied back from there.
    put(&home.at, &json!({ CLAUDE: written }));
    sync::reconcile(&home.io).await.unwrap();
    let after = tree(&home.at);
    assert_eq!(home.json(OPENCODE)["mcp"], json!({}));
    assert!(!after[CODEX].contains("mcp_servers"), "{}", after[CODEX]);
    // Removed again, it goes there too, and is forgotten.
    servers::remove(&home.io, "a").await.unwrap();
    assert_eq!(home.json(CLAUDE)["mcpServers"], json!({}));
    let record = SyncRecord::read(&home.io.folder).unwrap();
    assert!(
        SyncedAgent::ALL
            .iter()
            .all(|agent| record.kept_out[*agent].is_empty())
    );
}

#[tokio::test]
async fn stopping_begins_no_other_write_and_the_rest_is_done_the_next_time() {
    let servers =
        r#"{"mcp":{"a":{"type":"local","command":["a"]},"b":{"type":"local","command":["b"]}}}"#;
    let mut home = home(&json!({ OPENCODE: servers }));
    let begun = Arc::new(AtomicUsize::new(0));
    let asked = begun.clone();
    home.io.stopping = Arc::new(move || asked.fetch_add(1, Ordering::Relaxed) >= 1);
    sync::turn_on(&home.io).await.unwrap();
    assert_eq!(home.added().len(), 1);
    home.io.stopping = Arc::new(|| false);
    sync::reconcile(&home.io).await.unwrap();
    assert_eq!(home.added().len(), 4);
    // The same as they are taken back: what is left stays Althar's, and is said.
    begun.store(0, Ordering::Relaxed);
    let asked = begun.clone();
    home.io.stopping = Arc::new(move || asked.fetch_add(1, Ordering::Relaxed) >= 1);
    let errors = sync::turn_off(&home.io, true).await.unwrap();
    assert!(errors[0].starts_with("Althar was stopping"), "{errors:?}");
    assert_eq!(home.added().len(), 3);
    home.io.stopping = Arc::new(|| false);
    assert_eq!(sync::turn_off(&home.io, true).await.unwrap(), [""; 0]);
    assert!(home.added().is_empty());
}

#[tokio::test]
async fn a_name_a_command_would_take_for_an_option_is_never_passed_to_it() {
    let files = json!({ OPENCODE: r#"{"mcp":{"--scope":{"type":"local","command":["a"]}}}"# });
    let home = home(&files);
    // The commands played here would fail on it.
    let errors = sync::turn_on(&home.io).await.unwrap().errors;
    assert_eq!(
        errors,
        [
            "Claude Code: its `claude` command takes no server whose name begins with a hyphen, as --scope does.",
            "Codex: its `codex` command takes no server whose name begins with a hyphen, as --scope does.",
        ]
    );
    let line = sync::sign_in(&home.io, SyncedAgent::Claude, "--scope").await;
    assert_eq!(line.unwrap(), None);
}

#[tokio::test]
async fn what_a_failing_command_says_is_kept_without_what_it_was_given() {
    let entry = json!({ "type": "local", "command": ["a"], "environment": { "KEY": "made-up-for-a-test" } });
    let files = json!({ OPENCODE: json!({ "mcp": { "a": entry } }).to_string() });
    let home = home(&files);
    home.fails(&["add"]);
    *home.agents.says.lock().unwrap() = Some("no: KEY=made-up-for-a-test");
    let errors = sync::turn_on(&home.io).await.unwrap().errors;
    assert_eq!(errors, ["Claude Code: no: KEY=••••", "Codex: no: KEY=••••"]);
}

#[tokio::test]
async fn the_copies_of_the_persons_files_are_theirs_alone() {
    use std::os::unix::fs::PermissionsExt as _;
    let files = json!({
        CLAUDE: r#"{"mcpServers":{"a":{"command":"a"}}}"#,
        CODEX: "model = \"o3\"\n",
        OPENCODE: r#"{"mcp":{"b":{"type":"local","command":["b"]}}}"#,
    });
    let home = home(&files);
    sync::turn_on(&home.io).await.unwrap();
    let copies = std::fs::read_dir(home.io.folder.join("backups")).unwrap();
    let copies: Vec<_> = copies.map(|copy| copy.unwrap().path()).collect();
    assert_eq!(copies.len(), 3);
    let theirs = Path::new(&home.at).join(OPENCODE);
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert!(copies.iter().all(|copy| mode(copy) == 0o600));
    // Their own files keep the mode they had.
    assert_ne!(mode(&theirs), 0o600);
}

#[test]
fn a_link_of_the_persons_to_what_is_away_is_left() {
    let home = home(&json!({
        ".agents/skills/notes/SKILL.md": "one\n",
        ".claude/skills/notes": "-> disk/notes",
    }));
    skill_sync::turn_on(&home.io).unwrap();
    let link = || tree(&home.at)[".claude/skills/notes"].clone();
    assert_eq!(link(), format!("-> {}/disk/notes", home.at));
    let (record, plan) = skill_sync::state(&home.io.theirs, &home.io.folder);
    assert!(
        !record
            .linked
            .iter()
            .any(|one| one.agent == SyncedAgent::Claude)
    );
    assert_eq!(plan.here[0].1[SyncedAgent::Claude], SkillHere::In);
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
