//! What a plan's parts are as a preset and the preset its card names it by, held to what the TypeScript says of the same
//! plans (packages/runtime/tests/agents/models/presetVectors.test.ts).

use althar_record::json::Json;
use althar_rt_place::preset_parts::{of_plan, parts_json};
use althar_rt_read::presets::named;
use althar_wire::generated::PresetParts;
use serde_json::Value;

#[test]
fn a_plan_is_the_preset_the_typescript_names_it_by() {
    let kept = include_str!("vectors/planPresets.json");
    let mut kept: Vec<Value> = serde_json::from_str(kept).unwrap();
    let own = kept.pop().unwrap()["output"].take();
    let own: Vec<(String, PresetParts)> = serde_json::from_value(own).unwrap();
    assert!(kept.len() > 200 && own.len() > 3);
    for vector in kept {
        let (name, given, said) = (&vector["name"], &vector["input"], &vector["output"]);
        let parameters = given["parameters"].as_str().unwrap();
        let shelf = given["shelf"].as_str();
        let plan = Json::parse(parameters).unwrap();
        let parts = of_plan(&plan, shelf, given["brief"].as_str().unwrap());
        assert_eq!(said["parts"], parts_json(&parts).text(), "{name}");
        assert_eq!(said["name"], named(&own, parameters, shelf), "{name}");
    }
}
