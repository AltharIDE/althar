// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, WorkspaceFoldersPlace to WriteTerminalPayload.

#[allow(unused_imports)]
use std::collections::BTreeMap;

#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use serde_json::{Map, Value};

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use super::patterns;
#[allow(unused_imports)]
use crate::validate::{Invalid, Validate, check};
#[allow(unused_imports)]
use crate::wire::{Flag, Float, Lit, Never};

/// Part of `WorkspaceFolders`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceFoldersPlace {
    pub grant: String,
    pub r#where: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkspaceId`.
pub type WorkspaceId = String;

/// The contract's `WorkspaceRepository`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceRepository {
    pub branch: Option<String>,
    pub grant: String,
    pub name: String,
    pub r#where: String,
    pub worked: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkspaceWorker`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceWorker {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<Vec<RepositoryAccess>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<WorkspaceWorkerActivity>,
    #[serde(rename = "anyProject", default, skip_serializing_if = "Option::is_none")]
    pub any_project: Option<bool>,
    #[serde(rename = "atOnce", default, skip_serializing_if = "Option::is_none")]
    pub at_once: Option<AgentsAtOnce>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<WorkspaceWorkerBehind>,
    pub busy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<WorkerCapacity>,
    pub connected: bool,
    #[serde(rename = "inUse", default, skip_serializing_if = "Option::is_none")]
    pub in_use: Option<Flag<true>>,
    #[serde(rename = "joinedWith", default, skip_serializing_if = "Option::is_none")]
    pub joined_with: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub projects: Vec<WorkspaceWorkerProject>,
    pub providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readiness: Option<WorkerReadiness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<WorkspaceWorkerSeen>,
    #[serde(rename = "signedIn", default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<String>,
    #[serde(rename = "takesNamedRelease", default, skip_serializing_if = "Option::is_none")]
    pub takes_named_release: Option<bool>,
    pub task: Option<WorkspaceWorkerTask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<WorkspaceWorkerTask>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<WorkerUpdate>,
    #[serde(rename = "updatesOnRequest", default, skip_serializing_if = "Option::is_none")]
    pub updates_on_request: Option<bool>,
    #[serde(rename = "workerId")]
    pub worker_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `WorkspaceWorker`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum WorkspaceWorkerActivity / Unknown {
        Idle = "idle",
        Working = "working",
        Updating = "updating",
    }
}

open_literals! {
    /// Part of `WorkspaceWorker`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum WorkspaceWorkerBehind / Unknown {
        Worker = "worker",
        Workspace = "workspace",
    }
}

/// Part of `WorkspaceWorker`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceWorkerProject {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkspaceWorker`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceWorkerSeen {
    #[serde(rename = "connectedAt")]
    pub connected_at: String,
    #[serde(rename = "leftAt", default, skip_serializing_if = "Option::is_none")]
    pub left_at: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkspaceWorker`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceWorkerTask {
    pub project: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkspaceWorkers`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceWorkers {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addresses: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adds: Option<bool>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    pub workers: Vec<WorkspaceWorker>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `WriteLaunchPreviewSocket` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WriteLaunchPreviewSocketPayload {
    pub data: WorkerPreviewSocketData,
    pub socket: WorkerPreviewSocketId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for WriteLaunchPreviewSocketPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("data", || {
            let value = &self.data;
            check::max_length(value, 43692, "Expected a value with a length of at most 43692")?;
            Ok(())
        })?;
        check::at("socket", || {
            let value = &self.socket;
            check::pattern(value, &patterns::PATTERN_1)?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `WriteTerminal` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WriteTerminalPayload {
    pub data: String,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for WriteTerminalPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("data", || {
            let value = &self.data;
            check::max_length(value, 1000000, "Expected a value with a length of at most 1000000")?;
            Ok(())
        })?;
        Ok(())
    }
}
