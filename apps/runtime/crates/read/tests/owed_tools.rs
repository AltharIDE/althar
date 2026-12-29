//! `apps/runtime/owedTools.json` names the tools agents are listed that this runtime doesn't do yet, by area, each with
//! what it waits for. It only shrinks: a tool done leaves it (`ALTHAR_OWED=update cargo test -p althar-rt-read --test
//! owed_tools` takes it out), and nothing puts one in but a person, for a tool the TypeScript gains before it is done here.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use althar_git::environment::Environment;
use althar_git::{Git, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::SystemClock;
use althar_kit::machine::size::Size;
use althar_kit::machine::spawner::Lanes;
use althar_record::{Options, Store};
use althar_rt_read::tools::handlers;
use althar_rt_read::{Queries, Reading};
use althar_rt_store::{Artifacts, Config, Instance, Reads};
use althar_tools::catalog::Catalog;
use althar_tools::registry::{Mismatch, Registry};
use serde_json::{Value, json};

fn ledger() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../owedTools.json")
}

fn names(one: &Value) -> Vec<&str> {
    let tools = one["tools"].as_array().unwrap();
    tools.iter().map(|tool| tool.as_str().unwrap()).collect()
}

/// Every handler there is, over a store with nothing in it: none is called.
fn done() -> althar_tools::registry::Handlers<()> {
    let home = tempfile::tempdir().unwrap();
    let store = Store::open(Options::file(home.path().join("althar.sqlite"))).unwrap();
    let instance = Instance {
        workspace_id: String::new(),
        device_id: String::new(),
        person_id: String::new(),
        system_id: String::new(),
        coordinator_id: String::new(),
    };
    let config = Config {
        worktree_root: home.path().to_owned(),
        artifacts: Artifacts::new(home.path().to_owned()),
        app_version: String::new(),
        machine: Size::here(),
    };
    let reading = Reading::new(instance, config, SystemClock::shared());
    let git = Git::new(Parts {
        spawner: Arc::new(Lanes::new()),
        clock: SystemClock::shared(),
        opened: AfterOpen::immediate(),
        environment: Environment::of_this_process(),
    });
    handlers(&Queries::new(reading, Reads::new(store), git))
}

#[test]
fn the_ledger_names_what_has_no_handler() {
    let text = std::fs::read_to_string(ledger()).unwrap();
    let kept: Value = serde_json::from_str(&text).unwrap();
    let areas = kept["owed"].as_array().unwrap();
    let all: Vec<&str> = areas.iter().flat_map(names).collect();
    let owed: BTreeSet<String> = all.iter().map(|&tool| tool.to_owned()).collect();
    assert_eq!(owed.len(), all.len(), "a tool is owed once");
    let Err(wrong) = Registry::new(Catalog::althar().unwrap(), done(), &owed) else {
        return;
    };
    assert!(
        wrong.unsaid.is_empty(),
        "Agents are listed tools this runtime neither does nor owes. Do them, or write them in apps/runtime/owedTools.json: {:?}",
        wrong.unsaid
    );
    let paid = Mismatch {
        paid: wrong.paid.clone(),
        ..Mismatch::default()
    };
    assert_eq!(wrong, paid);
    assert!(
        std::env::var("ALTHAR_OWED").is_ok_and(|asked| asked == "update"),
        "apps/runtime/owedTools.json names tools done now: ALTHAR_OWED=update takes them out: {:?}",
        wrong.paid
    );
    let left: Vec<Value> = (areas.iter())
        .map(|area| {
            let mut tools = names(area);
            tools.retain(|tool| !wrong.paid.iter().any(|paid| paid == tool));
            json!({ "area": area["area"], "needs": area["needs"], "tools": tools })
        })
        .filter(|area| !names(area).is_empty())
        .collect();
    let written = json!({ "about": kept["about"], "owed": left });
    let written = serde_json::to_string_pretty(&written).unwrap();
    std::fs::write(ledger(), format!("{written}\n")).unwrap();
}
