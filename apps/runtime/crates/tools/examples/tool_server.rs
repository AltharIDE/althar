//! The tool server with the made-up tools of its tests (tests/support/made.rs), for real clients to be held to hear the
//! same of it as of the TypeScript's (packages/runtime/tests/agents/tools/toolClients.test.ts). It says its port, then
//! does what each line of its input asks, one JSON object a line, and answers each with a line; it ends with its input.

#[path = "../tests/support/made.rs"]
mod made;

use std::collections::HashMap;
use std::error::Error;
use std::io::Write;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_tools::catalog::Role;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let (background, scope) = (Background::new(SystemClock::shared()), Scope::new());
    let made = made::server(&background, &scope).await;
    let say = |said: Value| {
        let mut out = std::io::stdout().lock();
        writeln!(out, "{said}").and_then(|()| out.flush())
    };
    say(json!({ "port": made.server.port() }))?;
    let mut sessions = HashMap::new();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let asked: Value = serde_json::from_str(&line)?;
        let text = |key: &str| asked[key].as_str().unwrap_or_default().to_owned();
        say(match asked["do"].as_str() {
            Some("grant") => {
                let role = match asked["role"].as_str() {
                    Some("coordinator") => Role::Coordinator,
                    Some("lead") => Role::Lead,
                    _ => Role::Reviewer,
                };
                let access = made::session(role, &text("thread"));
                let one = made.server.grant(access, None)?;
                let said = json!({ "url": one.url(), "authorization": one.authorization() });
                sessions.insert(one.authorization(), one);
                said
            }
            Some("end") => json!({ "ended": sessions.remove(&text("authorization")).is_some() }),
            Some("go") => {
                made.waits.go(&text("name")).cancel();
                json!({})
            }
            _ => match made.waits.log.lock() {
                Ok(log) => json!({ "log": *log }),
                Err(_) => json!({ "log": null }),
            },
        })?;
    }
    scope.close().await;
    Ok(())
}
