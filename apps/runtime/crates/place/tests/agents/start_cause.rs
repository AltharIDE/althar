//! Why an agent couldn't start or carry on where the reason is on this computer (packages/runtime/tests/agents/installs/
//! localCauseVectors.test.ts).

use std::path::Path;
use std::sync::Arc;

use althar_rt_place::agents::accounts::Accounts;
use althar_rt_place::agents::installs::start_cause::{
    cause_gone, cause_known, diagnose, local_found_in,
};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::accounts::copilot;
use crate::support::{Ground, said, same, vectors};

const VECTORS: &str = include_str!("../vectors/start-cause.json");

/// Writes the agents' own logs, each in the folder it is in.
fn write_logs(input: &Value, at: &str) {
    for (folder, statements) in input["logs"].as_object().into_iter().flatten() {
        let folder = Path::new(at).join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let log = Connection::open(folder.join("logs_2.sqlite")).unwrap();
        log.execute_batch(input["log"].as_str().unwrap()).unwrap();
        for statement in statements.as_array().unwrap() {
            log.execute_batch(statement.as_str().unwrap()).unwrap();
        }
    }
}

#[tokio::test]
async fn says_why_as_the_typescript_does() {
    for (name, input, output) in vectors(VECTORS) {
        let ground = Ground::of(&input["ground"]).await;
        let at = ground.at();
        write_logs(&input, &at);
        let base = &ground.base;
        let placed = |words: &Value| words.as_str().map(|words| words.replace("$FOLDER", &at));
        let home = &base.computer.home;
        let mut each = Vec::new();
        for gone in input["gone"].as_array().into_iter().flatten() {
            let (key, path) = (gone[0].as_str().unwrap(), placed(&gone[1]));
            let gone = cause_gone(key, path.as_deref(), home);
            each.push(json!({ "known": cause_known(key), "gone": gone }));
        }
        let accounts = Accounts::new(base.clone(), Arc::new(copilot(&ground)));
        for asked in input["asked"].as_array().into_iter().flatten() {
            let agent_id = asked["agentId"].as_str().unwrap();
            let words = placed(&asked["said"]).unwrap();
            let found = if let Some(task) = input["task"].as_str() {
                diagnose(base, &accounts, task, agent_id, &words).await
            } else {
                let folder = placed(&asked["folder"]);
                let agent = base.agents.find(agent_id).unwrap();
                let folder = folder.as_deref().map(Path::new);
                local_found_in(&agent.project_folders, &words, folder, home)
            };
            each.push(json!(found));
        }
        same(&name, &said(&json!(each), &at), &output);
    }
}
