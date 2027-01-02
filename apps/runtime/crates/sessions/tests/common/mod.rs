//! What the crate's tests share: the vectors and the store each case has, as the layers below have them, the repositories a
//! vector makes by its steps, and a session's thread as a vector says it.
#![allow(dead_code, reason = "each test file uses its own part")]

#[path = "../../../place/tests/common/mod.rs"]
pub mod place;
pub mod repositories;
pub mod threads;

use althar_record::json::Json;
use althar_rt_sessions::briefs::news::{AgentModels, ModelNames};
use althar_rt_store::Instance;

pub use place::support;
use support::home::{Home, list, text};

pub fn instance() -> Instance {
    Instance {
        coordinator_id: "act_00000000000000000000000000000003".to_owned(),
        ..place::instance()
    }
}

/// A store with the rows of every case, and then a case's own, said for its folder.
pub fn home(base: &Json, input: &Json) -> Home {
    let home = Home::of(&Json::Fields(Vec::new()));
    for rows in [base.get("base"), home.placed(input).get("seed")] {
        for row in list(rows) {
            let ran = home.beside.execute_batch(text(row));
            ran.unwrap_or_else(|error| panic!("{}: {error}", row.text()));
        }
    }
    home
}

/// What the agents offer, as a vector lists it.
pub fn models(agents: &Json) -> ModelNames {
    let named = |one: &Json| {
        let field = |name: &str| one.text_of(name).unwrap().to_owned();
        (field("id"), field("name"))
    };
    let agent = |agent: &Json| {
        let (id, name) = named(agent);
        let models = list(agent.get("models")).iter().map(named).collect();
        AgentModels { id, name, models }
    };
    ModelNames(list(Some(agents)).iter().map(agent).collect())
}
