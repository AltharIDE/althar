//! `chrome/LoadMeter/load.ts`: what a readout of this computer's load is given, and how a meter draws it in steps. Its
//! types, words and steps are the shared kit's (`althar_kit::primitives::load`), since Settings' Computers reads them
//! too; what is the meter's own here is the workspace's workers, as its peek lists them.

use serde::Deserialize;

pub use althar_kit::primitives::{
    AgentsWhy, LoadAgents, LoadGlance, LoadPoint, LoadRow, LoadSwap, STEPS, fewer_of, fewer_words,
    held_back_words, held_steps, percent, strained,
};

/// Where one of the workspace's workers stands: at work, on as many tasks as its own number lets, free for the next,
/// not ready for one (its own check found its agents' sandbox, or every agent signed in there, can't start), out of
/// memory or disk space, not connected, or updating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkerState {
    Working,
    Free,
    Unready,
    Full,
    Offline,
    Updating,
}

/// How busy a worker is against its own number: the workspace's tasks at work there, and how many it takes at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerAgents {
    pub running: u32,
    pub at_once: u32,
}

/// One of the workspace's workers, as the peek lists it under the workspace's own readings.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadWorker {
    pub id: String,
    /// As the person knows it: Linux worker 3f9a2c.
    pub name: String,
    pub state: WorkerState,
    /// How busy it is against its own number, where it says.
    #[serde(default)]
    pub agents: Option<WorkerAgents>,
    /// Its CPU in use, 0 to 1, where it reports it.
    #[serde(default)]
    pub cpu: Option<f32>,
    /// Its memory in use, 0 to 1, where it reports it.
    #[serde(default)]
    pub memory: Option<f32>,
    /// Offline: since when, in words (12m ago).
    #[serde(default)]
    pub away: Option<String>,
    /// Not ready: why, in words (Claude Code couldn’t start).
    #[serde(default)]
    pub why: Option<String>,
    /// An update waits to start there, once its tasks are done: it takes no new task meanwhile.
    #[serde(default)]
    pub update_next: Option<bool>,
}
