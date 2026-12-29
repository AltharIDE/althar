// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, UserMessageItem to WriteTerminalPayload.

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

/// The contract's `UserMessageItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UserMessageItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: UndoTurnResultMessage,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub input: Option<UserMessageItemInput>,
    pub kind: Lit<{ lit::USER_MESSAGE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `UserMessageItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserMessageItemInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claimed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<bool>,
    pub interrupting: bool,
    pub state: UserMessageItemInputState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsent: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `UserMessageItem`, as the wire has it.
    pub enum UserMessageItemInputState {
        Queued = "queued",
        Delivered = "delivered",
        Superseded = "superseded",
        Withdrawn = "withdrawn",
    }
}

/// What `WatchFrom` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WatchFromPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deltas: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objects: Option<ObjectsWanted>,
    pub positions: FeedPositions,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for WatchFromPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("objects", || {
            let value = &self.objects;
            if let Some(item0) = value {
                item0.validate()?;
            }
            Ok(())
        })?;
        check::at("positions", || {
            let value = &self.positions;
            value.validate()?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `WatchLive` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WatchLivePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deltas: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for WatchLivePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `Watch` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WatchPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deltas: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objects: Option<ObjectsWanted>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for WatchPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("objects", || {
            let value = &self.objects;
            if let Some(item0) = value {
                item0.validate()?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `Weekday`.
pub type Weekday = i64;

/// What `WorkToward` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkTowardPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub toward: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for WorkTowardPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `WorkerCapacity`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkerCapacity {
    pub architecture: WorkerCapacityArchitecture,
    #[serde(rename = "cpuCores")]
    pub cpu_cores: i64,
    #[serde(rename = "cpuPercent", default, skip_serializing_if = "Option::is_none")]
    pub cpu_percent: Option<i64>,
    #[serde(rename = "freeDiskMib")]
    pub free_disk_mib: i64,
    #[serde(rename = "freeMemoryMib")]
    pub free_memory_mib: i64,
    pub platform: WorkerCapacityPlatform,
    #[serde(rename = "totalMemoryMib", default, skip_serializing_if = "Option::is_none")]
    pub total_memory_mib: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `WorkerCapacity`, as the wire has it.
    pub enum WorkerCapacityArchitecture {
        X64 = "x64",
        Arm64 = "arm64",
    }
}

literals! {
    /// Part of `WorkerCapacity`, as the wire has it.
    pub enum WorkerCapacityPlatform {
        Linux = "linux",
        Macos = "macos",
        Windows = "windows",
    }
}

/// The contract's `WorkerFile`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerFile {
    #[serde(rename = "bodyBase64")]
    pub body_base64: String,
    pub sha256: String,
    pub size: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkerGrant`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerGrant {
    pub addresses: Vec<String>,
    pub authority: String,
    pub certificate: String,
    pub port: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<RelayWorkerName>>,
    #[serde(rename = "serverName")]
    pub server_name: String,
    #[serde(rename = "workerId")]
    pub worker_id: String,
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkerPlanRequirements`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerPlanRequirements {
    #[serde(rename = "readOnly")]
    pub read_only: bool,
    #[serde(rename = "repositoryCount")]
    pub repository_count: i64,
    #[serde(rename = "workspaceOnly")]
    pub workspace_only: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkerPreviewResponse`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerPreviewResponse {
    #[serde(rename = "bodyBase64")]
    pub body_base64: String,
    #[serde(rename = "contentType")]
    pub content_type: String,
    pub location: Option<String>,
    pub status: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkerPreviewSocketData`.
pub type WorkerPreviewSocketData = String;

/// The contract's `WorkerPreviewSocketId`.
pub type WorkerPreviewSocketId = String;

/// The contract's `WorkerReadiness`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkerReadiness {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<WorkerReadinessAgent>>,
    pub models: Vec<WorkerReadinessModel>,
    pub sandbox: WorkerReadinessSandbox,
    pub tools: Vec<WorkerReadinessTool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerReadiness`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerReadinessAgent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(rename = "providerId")]
    pub provider_id: String,
    pub starts: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerReadiness`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerReadinessModel {
    pub models: Vec<WorkerReadinessModelModel>,
    #[serde(rename = "providerId")]
    pub provider_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerReadiness`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerReadinessModelModel {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

untagged_union! {
    /// Part of `WorkerReadiness`, as the wire has it.
    pub enum WorkerReadinessSandbox {
        Plain(WorkerReadinessSandboxPlain),
        Problem(WorkerReadinessSandboxProblem),
    }
}

/// Part of `WorkerReadiness`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerReadinessSandboxPlain {
    pub starts: Flag<true>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerReadiness`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerReadinessSandboxProblem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    pub problem: String,
    pub starts: Flag<false>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerReadiness`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerReadinessTool {
    pub name: String,
    pub version: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

untagged_union! {
    /// The contract's `WorkerSelection`.
    pub enum WorkerSelection {
        Text(Lit<{ lit::AUTO }>),
        Text2(String),
    }
}

impl Validate for WorkerSelection {
    fn validate(&self) -> Result<(), Invalid> {
        match self {
            WorkerSelection::Text(_) => Ok(()),
            WorkerSelection::Text2(value) => {
        check::pattern(value, &patterns::PATTERN_0)?;
        Ok(())
    }
        }
    }
}

/// The contract's `WorkerSnapshot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkerSnapshot {
    pub id: WorkerSnapshotId,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub repositories: Vec<WorkerSnapshotRepository>,
    pub source: WorkerSnapshotSource,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkerSnapshotChunk`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerSnapshotChunk {
    #[serde(rename = "bodyBase64")]
    pub body_base64: String,
    pub done: bool,
    #[serde(rename = "nextOffset")]
    pub next_offset: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkerSnapshotId`.
pub type WorkerSnapshotId = String;

/// The contract's `WorkerSnapshotRepository`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerSnapshotRepository {
    pub bytes: i64,
    #[serde(rename = "folderId")]
    pub folder_id: SnapshotFolderId,
    pub head: String,
    pub index: String,
    pub name: String,
    pub sha256: String,
    pub tree: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `WorkerSnapshot`, as the wire has it.
    pub enum WorkerSnapshotSource {
        Worker = "worker",
        HomeCopy = "home_copy",
    }
}

impl Validate for WorkerSnapshotSource {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

tagged_union! {
    /// The contract's `WorkerUpdate`. Told apart by `state`.
    pub enum WorkerUpdate by "state", closed {
        Asked(WorkerUpdateAsked) = "asked",
        Started(WorkerUpdateStarted) = "started",
        Waiting(WorkerUpdateWaiting) = "waiting",
        Done(WorkerUpdateDone) = "done",
        Current(WorkerUpdateCurrent) = "current",
        Failed(WorkerUpdateFailed) = "failed",
    }
}

/// Part of `WorkerUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerUpdateAsked {
    pub state: Lit<{ lit::ASKED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerUpdateCurrent {
    pub state: Lit<{ lit::CURRENT }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerUpdateDone {
    pub state: Lit<{ lit::DONE }>,
    pub version: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerUpdateFailed {
    pub message: String,
    pub state: Lit<{ lit::FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `WorkerUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerUpdateStarted {
    pub state: Lit<{ lit::STARTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `WorkerUpdateWait`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkerUpdateWait {
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub title: String,
    pub why: WorkerUpdateWaitWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `WorkerUpdate`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum WorkerUpdateWaitWhy / Unknown {
        Work = "work",
        Commands = "commands",
        Unsent = "unsent",
    }
}

/// Part of `WorkerUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkerUpdateWaiting {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#for: Option<Vec<WorkerUpdateWait>>,
    pub state: Lit<{ lit::WAITING_2 }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `WorksIn`.
    pub enum WorksIn {
        Worktree = "worktree",
        Checkout = "checkout",
    }
}

impl Validate for WorksIn {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `WorkspaceFolders`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WorkspaceFolders {
    #[serde(rename = "lookedIn")]
    pub looked_in: Vec<String>,
    pub place: WorkspaceFoldersPlace,
    pub repositories: Vec<WorkspaceRepository>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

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
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub seen: Option<Option<WorkspaceWorkerSeen>>,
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
