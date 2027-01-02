//! The Ships a launch finds under way, put right as it starts, held to the TypeScript's
//! (packages/runtime/tests/workflow/runs/strandedVectors.test.ts): which end, which go on, and what the record then holds.

#[path = "../../store/tests/support/mod.rs"]
mod support;

use althar_record::json::Json;
use althar_rt_store::Instance;
use althar_rt_workflow::runs::mend_stranded_ships;

use support::home::Home;
use support::{Vector, vectors};

fn instance() -> Instance {
    let id = |prefix: &str, n: u32| format!("{prefix}_{n:032x}");
    Instance {
        workspace_id: id("ws", 1),
        device_id: id("dev", 1),
        person_id: id("act", 1),
        system_id: id("act", 2),
        coordinator_id: id("act", 3),
    }
}

fn read(home: &Home, input: &Json) -> Json {
    home.said(&Json::Fields(home.rows(input.get("reads").unwrap())))
}

#[tokio::test]
async fn the_ships_nothing_would_carry_on_end_or_go_on_as_the_typescript_has_them() {
    for Vector {
        name,
        input,
        output,
    } in vectors("stranded.json")
    {
        let home = Home::of(&input);
        mend_stranded_ships(&home.ledger, &instance(), true).await;
        assert_eq!(read(&home, &input).pretty(), output.pretty(), "{name}");
        // Done once, a second launch finds nothing to end again.
        if output.text().contains("has ended") {
            mend_stranded_ships(&home.ledger, &instance(), true).await;
            assert_eq!(
                read(&home, &input).pretty(),
                output.pretty(),
                "{name}, again"
            );
        }
    }
}

#[tokio::test]
async fn with_no_agents_to_carry_it_on_only_one_at_its_publishing_goes_on() {
    for Vector {
        name,
        input,
        output,
    } in vectors("stranded.json")
    {
        // Its publishing is Althar's own step, which goes on with no agent.
        let mends = output.text().contains("has ended") || input.text().contains("publish");
        let home = Home::of(&input);
        let was = read(&home, &input).pretty();
        mend_stranded_ships(&home.ledger, &instance(), false).await;
        let now = read(&home, &input).pretty();
        assert_eq!(now, if mends { output.pretty() } else { was }, "{name}");
    }
}
