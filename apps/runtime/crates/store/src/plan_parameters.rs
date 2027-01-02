//! What a task's plan holds, as far as it is read by its fields (packages/runtime/src/store/plans/parameters.ts): its
//! steps and who does them, and what happens when the work is done. What more a plan keeps is left where it is kept.

use serde::Deserialize;

/// Which step of a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StepKey {
    Implement,
    Review,
}

/// A step of a plan: who does it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub key: StepKey,
    pub agent_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub model: Option<String>,
    /// How hard its agent thinks; the agent's own default without one.
    #[serde(default)]
    pub effort: Option<String>,
    pub skipped: bool,
}

/// What a task does when its steps are done; none where nothing reaches the repository's host: it ends ready on its branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskEnd {
    /// It opens a draft pull request.
    Draft,
    /// It opens a pull request for review.
    Ready,
    /// It pushes its branch only.
    None,
}

/// What a plan holds.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanParameters {
    pub steps: Vec<PlanStep>,
    /// Why its lead was chosen.
    #[serde(deserialize_with = "Option::deserialize")]
    pub reason: Option<String>,
    #[serde(default)]
    pub end: Option<TaskEnd>,
    /// Nothing of it leaves this computer when it is done, whatever the project's host.
    #[serde(default)]
    pub here: bool,
    /// An aside the person started (docs/decisions/tasks.md, "Asides"): the coordinator hears nothing of it.
    #[serde(default)]
    pub aside: bool,
}
