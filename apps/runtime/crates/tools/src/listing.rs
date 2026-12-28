//! What a session is listed: the tools of its role it may call, each as its agent reads it.

use serde::Serialize;
use serde_json::value::RawValue;

use crate::catalog::{Catalog, Role, Tool};
use crate::guards::{Situation, refusal};

/// A tool as `tools/list` has it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed<'a> {
    /// Its name.
    pub name: &'a str,
    /// What it does, in words for the agent.
    pub description: String,
    /// Its input, as JSON Schema.
    pub input_schema: &'a RawValue,
}

/// The answer to `tools/list`.
#[derive(Serialize)]
pub struct Listing<'a> {
    /// The tools, in the order they are served.
    pub tools: Vec<Listed<'a>>,
}

/// The tools a session of `role` may call now, in the order they are served.
pub fn offered<'a>(
    catalog: &'a Catalog,
    role: Role,
    has_task: bool,
    at: &Situation,
) -> impl Iterator<Item = &'a Tool> {
    catalog
        .of(role)
        .filter(move |tool| refusal(tool, role, has_task, at).is_none())
}

impl<'a> Listing<'a> {
    /// These tools, as they are listed on this computer.
    pub fn of(tools: impl Iterator<Item = &'a Tool>) -> Self {
        let listed = |tool: &'a Tool| Listed {
            name: &tool.name,
            description: tool.description(),
            input_schema: tool.input_schema(),
        };
        Self {
            tools: tools.map(listed).collect(),
        }
    }
}
