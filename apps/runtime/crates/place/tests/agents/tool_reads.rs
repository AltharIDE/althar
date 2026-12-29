//! The person's servers and skills as they are read, held to the TypeScript's (packages/runtime/tests/agents/tools/
//! toolReadsVectors.test.ts): what Settings shows of them, a server opened out, its tools counted by Althar's own check, and
//! the servers and skills a session is given or not.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

use althar_agents::connection::McpServer;
use althar_agents::registry::{Adapters, Registry};
use althar_rt_place::agents::installs::downloads::{Answer, Downloads};
use althar_rt_place::agents::installs::{Installs, InstallsOptions};
use althar_rt_place::agents::tools::{AgentTools, ToolsGiven};
use althar_web::{Proxies, Web};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::support::{Ground, refusal, said, same, vectors};

/// No download is made here.
struct Nowhere;

impl Downloads for Nowhere {
    fn get<'a>(
        &'a self,
        _: &'a str,
        _: &'a [(&'static str, &'static str)],
    ) -> BoxFuture<'a, Result<Answer, String>> {
        Box::pin(async { Err("offline".to_owned()) })
    }
}

/// The person's servers and skills over a case's folder: its `home`, Althar's `profile` in it and its `skills`.
pub fn tools(ground: &Ground) -> AgentTools {
    let computer = ground.base.computer.clone();
    let registry = Registry::new((*computer).clone(), Adapters::new("node", "/nowhere"));
    let installs = Installs::new(InstallsOptions {
        root: None,
        computer: computer.clone(),
        dirs: Some(Vec::new()),
        on_device: None,
        downloads: Arc::new(Nowhere),
        spawner: ground.base.spawner.clone(),
        clock: ground.clock.shared(),
    });
    let at = ground.at();
    let given = ToolsGiven {
        theirs: (*computer).clone(),
        folder: Path::new(&at).join("profile"),
        skills: Path::new(&at).join("skills"),
    };
    let web = Web::new(Proxies::default());
    AgentTools::begin(
        &ground.base,
        given,
        Arc::new(registry.unwrap()),
        installs,
        &web,
    )
}

fn server(server: &McpServer) -> Value {
    match server {
        McpServer::Stdio {
            name,
            command,
            args,
            env,
        } => json!({ "type": "stdio", "name": name, "command": command, "args": args, "env": env }),
        McpServer::Http { name, url, headers } => {
            json!({ "type": "http", "name": name, "url": url, "headers": headers })
        }
    }
}

async fn asked(tools: &AgentTools, ask: &Value) -> Value {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let role = |of: &Value| serde_json::from_value(of["role"].clone()).unwrap();
    let project = |of: &Value| text(&of["project"]).unwrap();
    if let Some(shown) = ask.get("shown") {
        return json!(tools.shown(text(shown).as_deref()).await.unwrap());
    }
    if let Some(of) = ask.get("servers") {
        let (http, own) = (of["http"] == true, of["own"] == true);
        let given = tools.servers_for(role(of), &project(of), http, own).await;
        return given.servers.iter().map(server).collect();
    }
    if let Some(of) = ask.get("held") {
        let held = tools.held_skills_for(role(of), &project(of)).await;
        let agent = held.agent.iter().map(|one| match &one.called {
            Some(called) => json!({ "name": one.name, "called": called }),
            None => json!({ "name": one.name }),
        });
        return json!({ "names": held.names, "agent": agent.collect::<Value>() });
    }
    let of = &ask["detail"];
    let (name, repository) = (text(&of["name"]).unwrap(), text(&of["repository"]));
    match tools.server_detail(&name, repository.as_deref()).await {
        Ok(detail) => json!(detail),
        Err(error) => json!({ "refused": refusal(&error) }),
    }
}

#[tokio::test]
async fn reads_the_persons_servers_and_skills_as_the_typescript_does() {
    for (name, input, output) in vectors(include_str!("../vectors/tool-reads.json")) {
        let ground = Ground::of(&input["ground"]).await;
        let tools = tools(&ground);
        let mut theirs: VecDeque<Value> = serde_json::from_value(output).unwrap();
        for ask in input["asks"].as_array().unwrap() {
            let mine = asked(&tools, ask).await;
            let mut came = theirs.pop_front().unwrap();
            // The TypeScript gives each to every role; the Rust to none, as who was kept from what isn't known.
            if name == "roles that can’t be read are every role’s" {
                match came.get_mut("servers") {
                    Some(servers) => {
                        for server in servers.as_array_mut().unwrap() {
                            server["roles"] = json!([]);
                        }
                    }
                    None => came = json!([]),
                }
            }
            same(&format!("{name}: {ask}"), &said(&mine, &ground.at()), &came);
        }
        ground.base.scope.close().await;
    }
}
