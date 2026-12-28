//! An account's plan usage, read as `usageLive.test.ts` asks: from an agent's own channel, from OpenCode's listing and
//! its limits, or from a provider's address.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::registry::{Adapters, Registry};
use althar_agents::system::{Computer, Variables};
use althar_agents::usage::{
    Asking, UsageAccount, UsageReader, read_agent_usage, read_opencode_credentials,
    read_opencode_go_usage,
};
use althar_agents::web::{Proxies, Web};
use althar_kit::background::Background;
use althar_kit::machine::spawner::{Lanes, Spawner};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(
    tag = "what",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Asked {
    Channel {
        agent: String,
        #[serde(default)]
        home: Variables,
        within: u64,
    },
    Credentials {
        agent: String,
        #[serde(default)]
        home: Variables,
    },
    Limits {
        #[serde(default)]
        home: Variables,
    },
    Endpoint {
        source: String,
        agent: String,
        provider: String,
        home: PathBuf,
        /// How many times it is read.
        times: usize,
    },
}

pub async fn answered(asked: Value, background: &Background, processes: &Processes) -> Value {
    let folder = std::env::temp_dir();
    let registry = Registry::new(Computer::here(), Adapters::new("node", &folder));
    let registry = registry.expect("the registry");
    let agent = |id: &str| registry.get(id).expect("an agent").clone();
    let spawner = Arc::new(Lanes::new()) as Arc<dyn Spawner>;
    match Asked::deserialize(asked).expect("what is asked") {
        Asked::Channel {
            agent: id,
            home,
            within,
        } => {
            let within = Duration::from_millis(within);
            let asking = Asking { home, within };
            json!(read_agent_usage(&agent(&id), processes, &asking).await)
        }
        Asked::Credentials { agent: id, home } => {
            json!(read_opencode_credentials(&agent(&id), &home, &*spawner).await)
        }
        Asked::Limits { home } => {
            let now = || background.clock().now_millis();
            json!(read_opencode_go_usage(&agent("opencode"), &home, &*spawner, now).await)
        }
        Asked::Endpoint {
            source,
            agent,
            provider,
            home,
            times,
        } => {
            let web = Web::new(Proxies::of(&Variables::of_this_process()));
            let reader = UsageReader::new(background, &web, Arc::clone(&spawner));
            let account = UsageAccount {
                agent,
                provider,
                home: home.to_string_lossy().into_owned(),
                named: true,
                agent_version: None,
            };
            let mut reads = Vec::new();
            for _ in 0..times {
                reads.push(json!(reader.read(&source, &account, false).await));
            }
            Value::Array(reads)
        }
    }
}
