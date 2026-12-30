//! Where an agent says a task runs, as the person would say it (`whereaboutsOf`, packages/runtime/src/store/plans/
//! workerLookup.ts): the workspace, any free worker, or one of the workspace's workers by its name. No worker is enrolled
//! here yet (R5), so one that is named is refused as the TypeScript refuses it where there is none.

use althar_kit::js;
use althar_tools::failure::Failure;

/// Where a task runs, as its plan keeps it and as it is said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placing {
    /// Any worker with room (`auto`), or none for the workspace.
    pub runs_on: Option<String>,
    pub name: String,
}

const WORKSPACE: [&str; 11] = [
    "workspace",
    "the workspace",
    "this workspace",
    "home",
    "the home",
    "this home",
    "this mac",
    "this computer",
    "here",
    "local",
    "null",
];

const ANY: [&str; 6] = [
    "auto",
    "any",
    "any worker",
    "any free worker",
    "a free worker",
    "whichever is free",
];

impl Placing {
    /// The workspace.
    pub fn workspace() -> Self {
        Self {
            runs_on: None,
            name: "the workspace".to_owned(),
        }
    }

    /// Whichever worker is free.
    pub fn any() -> Self {
        Self {
            runs_on: Some("auto".to_owned()),
            name: "any free worker".to_owned(),
        }
    }

    /// Where `said` says; refused with why where it can't be.
    pub fn of(said: &str) -> Result<Self, Failure> {
        let wanted = js::trim(said).to_lowercase();
        let wanted: Vec<&str> = wanted
            .split(js::is_space)
            .filter(|word| !word.is_empty())
            .collect();
        let wanted = wanted.join(" ");
        if WORKSPACE.contains(&wanted.as_str()) {
            return Ok(Self::workspace());
        }
        if ANY.contains(&wanted.as_str()) {
            return Ok(Self::any());
        }
        Err(Failure::Refused(format!(
            "No worker is called {}: this workspace has no workers. Place it on the workspace, or add a worker in Settings › Computers.",
            js::trim(said)
        )))
    }
}
