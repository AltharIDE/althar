//! Plays one case of `packages/provider-adapters/tests/vectors/heardCases.ts` with this client, against the agent it
//! names as a process, and prints what it heard: for the TypeScript to hold against what its own client hears
//! (`heardLive.test.ts` there).

use std::io::Read as _;
use std::path::PathBuf;

use althar_agents::connection::{Connector, Transport};
use althar_agents::json::{parse, stringify};
use althar_agents::processes::Processes;
use althar_agents::registry::LaunchSpec;
use althar_agents::system::Variables;
use althar_kit::background::Background;
use althar_kit::clock::SystemClock;
use serde::Deserialize;

#[path = "../tests/agents/driven.rs"]
mod driven;

#[derive(Deserialize)]
struct Asked {
    command: String,
    args: Vec<String>,
    cwd: PathBuf,
    case: driven::Case,
}

#[tokio::main]
async fn main() {
    let mut said = String::new();
    std::io::stdin().read_to_string(&mut said).expect("a case");
    let asked = Asked::deserialize(parse(&said).expect("JSON")).expect("a case");
    let background = Background::new(SystemClock::shared());
    let processes = Processes::new(&background, Variables::of_this_process());
    let connector = Connector::new(&processes);
    let transport = Transport::Process {
        spec: Box::new(LaunchSpec {
            command: asked.command,
            args: asked.args,
            ..LaunchSpec::default()
        }),
        cwd: asked.cwd,
        expected_version: asked.case.expected_version.clone(),
        capture: None,
        stderr: None,
    };
    let heard = driven::heard(asked.case, &connector, transport).await;
    connector.close().await;
    println!("{}", stringify(&heard));
}
