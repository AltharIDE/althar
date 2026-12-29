//! The person's agents' own commands, as sync writes through them and the checks ask them (packages/runtime/tests/agents/
//! tools/{agentCommandEnv,setupConverse,checkServers}.test.ts): each a shell script here, first on the PATH.

use std::path::Path;
use std::time::Duration;

use althar_agents::servers::SyncedAgent;
use althar_agents::servers::keepers::HeardStatus;
use althar_rt_place::agents::tools::health;
use althar_rt_place::agents::tools::setup;
use althar_rt_place::agents::tools::sync::SyncRecord;
use serde_json::{Value, json};

use crate::support::Ground;
use crate::tool_reads::tools;
use crate::tool_sync::tree;

/// Codex's `mcp add NAME -- COMMAND`, which writes where its environment says, and its lists.
const CODEX: &str = r#"#!/bin/sh
echo "codex $*" >> "$HOME/asked"
case "$*" in
  'mcp list --json') echo '[]'; exit 0 ;;
  'app-server')
    pwd >> "$HOME/asked-in"
    read -r one; read -r two; read -r three
    echo '{"id":1,"result":{}}'
    echo '{"id":2,"result":{"data":[]}}'
    read -r end; exit 0 ;;
esac
[ "$3" = broken ] && { echo "Error: couldn't write" >&2; exit 1; }
mkdir -p "$CODEX_HOME"
printf '[mcp_servers.%s]\ncommand = "%s"\n' "$3" "$5" >> "$CODEX_HOME/config.toml"
"#;

const CLAUDE: &str = r#"#!/bin/sh
echo "claude $1 $2" >> "$HOME/asked"
if [ "$1" = -p ]; then
  read -r one; read -r two
  echo '{"type":"control_response","response":{"subtype":"success","request_id":"althar-initialize","response":{"agents":[{"name":"'"$DISABLE_TELEMETRY"'"}]}}}'
  echo '{"type":"control_response","response":{"subtype":"success","request_id":"althar-settings","response":{"errors":[]}}}'
  read -r end; exit 0
fi
sleep 0.2
echo 'linear: https://mcp.linear.app/mcp (HTTP) - ⚠ Needs authentication'
"#;

async fn ground() -> Ground {
    let servers = json!({ "a": { "command": "a" }, "broken": { "command": "b" } });
    let claude = json!({ "mcpServers": servers }).to_string();
    let files = json!({
        "home/.claude.json": claude,
        "bin/codex": CODEX,
        "bin/claude": CLAUDE,
    });
    Ground::of(&json!({ "files": files, "env": { "CODEX_HOME": "$FOLDER/home/elsewhere" } })).await
}

fn asked(ground: &Ground) -> Vec<String> {
    let asked = std::fs::read_to_string(format!("{}/home/asked", ground.at()));
    let mut asked: Vec<String> = asked
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    asked.sort();
    asked
}

#[tokio::test]
async fn sync_writes_through_them_where_it_read() {
    let ground = ground().await;
    let tools = tools(&ground);
    tools.sync_servers(true, false).await.unwrap();
    let home = tree(&format!("{}/home", ground.at()));
    let written = &home["elsewhere/config.toml"];
    assert_eq!(written, "[mcp_servers.a]\ncommand = \"a\"\n");
    assert!(!home.contains_key(".codex/config.toml"));
    let record = SyncRecord::read(&Path::new(&ground.at()).join("profile")).unwrap();
    assert_eq!(record.errors, ["Codex: Error: couldn't write"]);
}

#[tokio::test]
async fn one_that_isnt_here_is_said() {
    let claude = json!({ "mcpServers": { "a": { "command": "a" } } }).to_string();
    let files = json!({ "home/.claude.json": claude });
    let env = json!({ "PATH": "$FOLDER/bin" });
    let ground = Ground::of(&json!({ "files": files, "env": env })).await;
    let tools = tools(&ground);
    tools.sync_servers(true, false).await.unwrap();
    let shown = tools.shown(None).await.unwrap();
    let said = "Codex: Its `codex` command isn’t on this computer, so Codex wasn’t changed.";
    assert_eq!(shown.server_sync.errors, [said]);
}

#[tokio::test]
async fn a_check_of_the_servers_asks_each_once_and_two_at_once_share_it() {
    let ground = ground().await;
    let tools = tools(&ground);
    tokio::join!(tools.check_servers(), tools.check_servers());
    assert_eq!(asked(&ground), ["claude mcp list", "codex mcp list --json"]);
    let kept = health::read(&Path::new(&ground.at()).join("profile"));
    assert!(kept.checked_at.is_some());
    let linear = kept.of("linear", SyncedAgent::Claude).unwrap();
    assert_eq!(linear.heard.status, HeardStatus::NeedsAuth);
}

#[tokio::test]
async fn a_check_of_the_setup_asks_in_an_empty_folder_of_its_own_at_most_every_few_minutes() {
    let ground = ground().await;
    let tools = tools(&ground);
    let profile = Path::new(&ground.at()).join("profile");
    let both = ["claude -p --input-format", "codex app-server"];
    // While Settings stays closed neither is started.
    assert_eq!(asked(&ground), [""; 0]);
    tools.check_setup().await;
    assert_eq!(asked(&ground), both);
    let kept = setup::read(&profile);
    // With what the check sets in its environment, on what sync's commands run in.
    let claude: Value = json!(kept.claude_said);
    assert_eq!(claude["agents"], json!(["1"]));
    assert!(kept.codex_said.is_some());
    let ran_in = std::fs::read_to_string(format!("{}/home/asked-in", ground.at())).unwrap();
    assert!(ran_in.starts_with(&format!("{}/setup-check-", profile.display())));
    ground.clock.advance(Duration::from_secs(60)).await;
    tokio::join!(tools.check_setup(), tools.check_setup());
    assert_eq!(asked(&ground).len(), 2);
    ground.clock.advance(Duration::from_secs(300)).await;
    tools.check_setup().await;
    assert_eq!(asked(&ground).len(), 4);
    ground.base.scope.close().await;
    // The folder goes with the command.
    let left = std::fs::read_dir(&profile).unwrap();
    let left = left.map(|entry| entry.unwrap().file_name());
    assert!(left.eq(["setup-health.json"]));
}
