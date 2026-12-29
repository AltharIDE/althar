//! The person's agents asked, through their own commands, what they load.

use std::sync::Arc;
use std::time::Duration;

use althar_agents::registry::LaunchSpec;
use althar_agents::system::Computer;
use althar_kit::background::{Background, Scope};
use althar_kit::js;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::answers::{claude_answers, codex_answers, codex_listed};
use super::{ClaudeHeard, CodexHeard};
use crate::agents::off_thread;
use crate::agents::tools::command::Commands;
use crate::agents::tools::talking::Talking;

/// What one of the agents' own commands is started with and asked, and when it has said enough.
pub struct Asking {
    /// The command, by its program's name.
    pub program: &'static str,
    pub args: Vec<String>,
    /// The lines it is written, given the empty folder it starts in.
    pub lines: fn(&str) -> Vec<Value>,
    /// Whether what it printed is enough.
    pub done: fn(&str) -> bool,
    /// What its environment has beside what sync's commands are run in.
    pub env: &'static [(&'static str, &'static str)],
}

/// Starts one of the person's agents' commands, where its sessions find it, in an empty folder, writes it its lines, and
/// gives back what it printed once that is enough, or at the end of its time; none where it isn't on this computer.
pub trait Converses: Send + Sync + 'static {
    fn converse(&self, asking: Asking) -> BoxFuture<'_, Option<String>>;
}

/// The lines Claude Code is asked: what it loads as it starts, and its settings. No turn, so no model call.
fn claude_lines(_: &str) -> Vec<Value> {
    let asked = |id: &str, subtype: &str| {
        json!({
            "type": "control_request",
            "request_id": id,
            "request": { "subtype": subtype },
        })
    };
    vec![
        asked("althar-initialize", "initialize"),
        asked("althar-settings", "get_settings"),
    ]
}

/// Claude Code in print mode reading its requests as JSON: with no server of the person's started (`--strict-mcp-config`),
/// and none of their hooks run (`disableAllHooks`, which would otherwise run SessionStart's as it starts).
const CLAUDE_ARGS: [&str; 9] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--strict-mcp-config",
    "--settings",
    r#"{"disableAllHooks":true}"#,
];

/// Nothing sent that isn't needed.
const CLAUDE_ENV: &[(&str, &str)] = &[
    ("DISABLE_TELEMETRY", "1"),
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
];

pub(super) async fn claude(talks: &dyn Converses) -> Option<ClaudeHeard> {
    let asking = Asking {
        program: "claude",
        args: CLAUDE_ARGS.map(str::to_owned).into(),
        lines: claude_lines,
        // Once both answers have come whole, each on a line of its own: never on a request's id alone, which may come in
        // a piece.
        done: |printed| claude_answers(printed).is_some(),
        env: CLAUDE_ENV,
    };
    claude_answers(&talks.converse(asking).await?)
}

fn codex_lines(cwd: &str) -> Vec<Value> {
    let client = json!({ "name": "althar", "version": "1" });
    vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": client } }),
        json!({ "jsonrpc": "2.0", "method": "initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "skills/list", "params": { "cwds": [cwd] } }),
    ]
}

pub(super) async fn codex(talks: &dyn Converses, theirs: &Computer) -> Option<CodexHeard> {
    let asking = Asking {
        program: "codex",
        args: vec!["app-server".to_owned()],
        lines: codex_lines,
        done: codex_listed,
        env: &[],
    };
    codex_answers(&talks.converse(asking).await?, theirs)
}

/// The most a command a setup check talks to may print, in characters.
const PRINTED_AT_MOST: usize = 4 * 1024 * 1024;

/// How long it is given to answer.
const CONVERSE_FOR: Duration = Duration::from_secs(30);

/// The agents' commands as they are on this computer: where their sessions find them, out on the device too, in the
/// environment sync runs them in.
pub struct Talks {
    pub commands: Arc<Commands>,
    pub background: Background,
    pub scope: Arc<Scope>,
    /// Where the empty folder each starts in is made: Althar's own, which the device sees at its own path.
    pub under: Arc<std::path::Path>,
}

impl Converses for Talks {
    fn converse(&self, asking: Asking) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move {
            let under = self.under.clone();
            let made = off_thread(move || {
                std::fs::create_dir_all(&under)?;
                tempfile::Builder::new()
                    .prefix("setup-check-")
                    .tempdir_in(&under)
            });
            let folder = made.await.ok()?;
            let at = folder.path().to_string_lossy().into_owned();
            let mut env = self.commands.env();
            for (name, value) in asking.env {
                env.set(*name, *value);
            }
            let found = self.commands.sessions_copy(asking.program);
            let command = found
                .as_ref()
                .map_or(asking.program, |found| &found.command);
            let mut launch = LaunchSpec::new(command, asking.args);
            // A copy out on the device (a Flatpak's host) is run there, in the same folder, with what this put together.
            launch.on_device = found.and_then(|found| Some((found.out?)(&launch)));
            let runs = (&self.background, &self.scope);
            let started = Talking::start(runs, launch, env, folder.path()).await;
            let mut talking = started.ok()?;
            let lines = (asking.lines)(&at).into_iter();
            let lines = lines.map(|line| althar_agents::json::stringify(&line) + "\n");
            let mut said: Vec<u8> = Vec::new();
            let talked = async {
                talking.write(&lines.collect::<String>()).await;
                // Its input stays open: Claude Code in print mode stops reading at its end, before it has answered.
                let mut read = 0;
                while talking.hear(&mut said).await {
                    let whole = said.get(read..).is_some_and(|more| more.contains(&b'\n'));
                    read = said.len();
                    // Each answer is a line: with no more of them, it has said nothing new.
                    if !whole && read <= PRINTED_AT_MOST {
                        continue;
                    }
                    let text = String::from_utf8_lossy(&said);
                    if js::length(&text) > PRINTED_AT_MOST || (asking.done)(&text) {
                        break;
                    }
                }
            };
            // Out of time, what it said until then is what it said.
            drop(tokio::time::timeout(CONVERSE_FOR, talked).await);
            talking.stop(folder);
            Some(String::from_utf8_lossy(&said).into_owned())
        })
    }
}
