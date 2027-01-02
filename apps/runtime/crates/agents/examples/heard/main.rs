//! Plays one case of `packages/provider-adapters/tests/vectors/heardCases.ts` with this client, against the agent it
//! names as a process, and prints what it heard; or checks the agent as one of the person's own, and prints how that
//! went; or answers another question of theirs (`usage`, `sign_in`, `native`). For the TypeScript to hold against its own client
//! (`heardLive.test.ts` and the others there).

use std::io::Read as _;
use std::path::{Path, PathBuf};

use althar_agents::connection::{Connector, Transport, qualify};
use althar_agents::json::{parse, stringify};
use althar_agents::processes::Processes;
use althar_agents::registry::{AcpConnection, Adapters, LaunchSpec, Registry};
use althar_agents::system::{Computer, Variables};
use althar_kit::background::Background;
use althar_kit::clock::SystemClock;
use serde::Deserialize;
use serde_json::{Value, json};

#[path = "../../tests/agents/driven.rs"]
mod driven;
mod native;
mod sign_in;
mod usage;

#[derive(Deserialize)]
struct Asked {
    command: String,
    args: Vec<String>,
    #[serde(default)]
    env: Variables,
    cwd: PathBuf,
    #[serde(default)]
    case: Option<driven::Case>,
    #[serde(default)]
    check: Option<AcpConnection>,
}

async fn answered(asked: Asked, processes: &Processes) -> Value {
    let spec = LaunchSpec {
        env: asked.env,
        ..LaunchSpec::new(&asked.command, asked.args)
    };
    let transport = |cwd: &Path, expected_version| Transport::Process {
        spec: Box::new(spec),
        cwd: cwd.to_owned(),
        expected_version,
        capture: None,
        stderr: None,
    };
    if let Some(case) = asked.case {
        let connector = Connector::new(processes);
        let version = case.expected_version.clone();
        let heard = driven::heard(case, &connector, transport(&asked.cwd, version)).await;
        connector.close().await;
        return heard;
    }
    let connection = asked.check.expect("a case or a check");
    let registry = Registry::new(Computer::here(), Adapters::new("node", &asked.cwd));
    let agent = registry.expect("the registry").connected(&connection);
    let transport = |cwd: &Path| transport(cwd, None);
    let root = std::env::temp_dir();
    match qualify(processes, &agent, transport, &root, None).await {
        Ok(version) => json!({ "version": version }),
        Err(refused) => json!({ "refused": refused.to_string() }),
    }
}

#[tokio::main]
async fn main() {
    let mut said = String::new();
    std::io::stdin().read_to_string(&mut said).expect("a case");
    let mut asked = parse(&said).expect("JSON");
    let background = Background::new(SystemClock::shared());
    let processes = Processes::new(&background, Variables::of_this_process());
    let mut of = |what: &str| asked.get_mut(what).map(Value::take);
    let answer = match (of("usage"), of("signIn"), of("native")) {
        (Some(asked), _, _) => usage::answered(asked, &background, &processes).await,
        (_, Some(asked), _) => sign_in::answered(asked, &processes).await,
        (_, _, Some(asked)) => native::answered(asked, &processes).await,
        _ => {
            let asked = Asked::deserialize(asked).expect("a case or a check");
            answered(asked, &processes).await
        }
    };
    println!("{}", stringify(&answer));
}
