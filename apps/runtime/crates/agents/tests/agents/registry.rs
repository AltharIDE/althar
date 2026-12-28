//! The registry as data: each entry read and written back is the data, on every system, so nothing in it is passed over;
//! and what must hold of every agent.

use althar_agents::registry::REFUSAL_META;
use althar_agents::system::{Place, Variables};
use serde_json::Value;

use crate::support::{computer, packages, registry};

fn data() -> Value {
    serde_json::from_str(include_str!("../../src/registry/registry.json")).expect("JSON")
}

#[test]
fn every_entry_is_read_whole() {
    let packages = packages();
    let data = data();
    for place in Place::ALL {
        let registry = registry(
            computer(place, Variables::none(), "/home"),
            packages.path(),
            false,
        );
        let said = data["agents"].as_array().expect("agents");
        assert_eq!(registry.agents().len(), said.len());
        for (agent, said) in registry.agents().iter().zip(said) {
            let mut said = said.as_object().expect("an entry").clone();
            if let Some(on) = said.shift_remove("on") {
                let here = on[place.name()].as_object().expect("a place's own");
                said.extend(here.clone());
            }
            let read = serde_json::to_value(&**agent).expect("an entry");
            assert_eq!(read, Value::Object(said), "{} on {place:?}", agent.id);
        }
        assert_eq!(
            serde_json::to_value(registry.catalog()).expect("the catalog"),
            data["catalog"]
        );
        assert_eq!(
            serde_json::to_value(registry.secrets()).expect("the places"),
            data["secrets"]
        );
    }
    assert_eq!(data["refusalMeta"], REFUSAL_META);
}

#[test]
fn an_entry_is_asked_never_an_id() {
    // What the TypeScript's lint `althar/no-agent-ids` holds the runtime to: no code of the crate's names an agent by id.
    let ids: Vec<String> = data()["agents"]
        .as_array()
        .expect("agents")
        .iter()
        .map(|agent| format!("\"{}\"", agent["id"].as_str().expect("an id")))
        .collect();
    let mut folders = vec![std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src"
    ))];
    while let Some(folder) = folders.pop() {
        for file in std::fs::read_dir(folder).expect("the sources") {
            let path = file.expect("a file").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ending| ending == "rs") {
                let text = std::fs::read_to_string(&path).expect("a source");
                let named = text
                    .lines()
                    .filter(|line| line.contains(".id") || line.contains("id =="))
                    .find(|line| ids.iter().any(|id| line.contains(id)));
                assert_eq!(named, None, "{}", path.display());
            }
        }
    }
}
