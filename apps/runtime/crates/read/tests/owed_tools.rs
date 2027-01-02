//! `apps/runtime/owedTools.json` names the tools agents are listed that this runtime doesn't do yet, by area, each with
//! what it waits for. It only shrinks: a tool done leaves it (`ALTHAR_OWED=update cargo test -p althar-rt-read --test
//! owed_tools` takes out those done in this crate), and nothing puts one in but a person, for a tool the TypeScript gains before it is done here.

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
use althar_rt_read::tools::{Named, handlers};
use althar_rt_read::{Queries, Reading};
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_store::{ActError, Artifacts, Config, Instance, Reads};
use althar_tools::catalog::Catalog;
use althar_tools::failure::{Fault, Says};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

fn ledger() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../owedTools.json")
}

fn names(one: &Value) -> Vec<&str> {
    let tools = one["tools"].as_array().unwrap();
    tools.iter().map(|tool| tool.as_str().unwrap()).collect()
}

/// No agents.
struct Nobody;

impl Named for Nobody {
    fn agent(&self, id: &str) -> String {
        id.to_owned()
    }

    fn models(&self) -> BoxFuture<'_, Result<ModelNames, ActError>> {
        Box::pin(async { Ok(ModelNames::default()) })
    }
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
        worktree_root: home.path().to_owned().into(),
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
    let says = Says(|_| Fault::default());
    let named: Arc<dyn Named> = Arc::new(Nobody);
    handlers(&Queries::new(reading, Reads::new(store), git), says, &named)
}

/// A tool done above this crate leaves the ledger by hand: the runtime isn't made of handlers and debts that don't match
/// (`Registry::new`, as crates/runtime/src/tools.rs serves them), so nothing starts with one owed and done, or neither.
#[test]
fn the_ledger_names_nothing_read_here() {
    let text = std::fs::read_to_string(ledger()).unwrap();
    let kept: Value = serde_json::from_str(&text).unwrap();
    let areas = kept["owed"].as_array().unwrap();
    let all: Vec<&str> = areas.iter().flat_map(names).collect();
    let owed: BTreeSet<&str> = all.iter().copied().collect();
    assert_eq!(owed.len(), all.len(), "a tool is owed once");
    let catalog = Catalog::althar().unwrap();
    let unknown = owed.iter().filter(|key| catalog.tool(key).is_none());
    assert_eq!(unknown.count(), 0, "a tool owed is one agents are listed");
    let done = done();
    let paid: BTreeSet<&str> = done.keys().filter(|key| owed.contains(key)).collect();
    if paid.is_empty() {
        return;
    }
    assert!(
        std::env::var("ALTHAR_OWED").is_ok_and(|asked| asked == "update"),
        "apps/runtime/owedTools.json names tools done now: ALTHAR_OWED=update takes them out: {paid:?}"
    );
    let left: Vec<Value> = (areas.iter())
        .map(|area| {
            let mut tools = names(area);
            tools.retain(|tool| !paid.contains(tool));
            json!({ "area": area["area"], "needs": area["needs"], "tools": tools })
        })
        .filter(|area| !names(area).is_empty())
        .collect();
    let written = json!({ "about": kept["about"], "owed": left });
    let written = serde_json::to_string_pretty(&written).unwrap();
    std::fs::write(ledger(), format!("{written}\n")).unwrap();
}
