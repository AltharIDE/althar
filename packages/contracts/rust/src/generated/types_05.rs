// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, LeaveMergeLinePayload to PostReviewDraftPayload.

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

/// What `LeaveMergeLine` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LeaveMergeLinePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    pub press: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for LeaveMergeLinePayload {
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

/// What `LeaveOutCommits` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LeaveOutCommitsPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for LeaveOutCommitsPayload {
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

/// What `LeaveOutRepository` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LeaveOutRepositoryPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for LeaveOutRepositoryPayload {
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

/// What `LeftHome` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LeftHomePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for LeftHomePayload {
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

/// The contract's `LimitCall`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LimitCall {
    #[serde(rename = "accountId")]
    pub account_id: Option<String>,
    pub choices: Vec<LimitChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Float>,
    #[serde(rename = "resetsAt")]
    pub resets_at: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `LimitChoice`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LimitChoice {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `LineComment`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineComment {
    pub code: Vec<QuotedLine>,
    pub end: i64,
    pub note: String,
    pub path: String,
    pub side: LineCommentSide,
    pub start: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for LineComment {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("code", || {
            let value = &self.code;
            check::min_items(value.len(), 1, "Expected a value with a length of at least 1")?;
            check::max_items(value.len(), 80, "Expected a value with a length of at most 80")?;
            check::each(value, |item0| {
                item0.validate()?;
                Ok(())
            })?;
            Ok(())
        })?;
        check::at("end", || {
            let value = &self.end;
            check::between(*value as f64, 1.0, 9007199254740991.0, "Expected a value between 1 and 9007199254740991")?;
            Ok(())
        })?;
        check::at("note", || {
            let value = &self.note;
            check::max_length(value, 8000, "Expected a value with a length of at most 8000")?;
            Ok(())
        })?;
        check::at("path", || {
            let value = &self.path;
            check::min_length(value, 1, "Expected a value with a length of at least 1")?;
            check::max_length(value, 1000, "Expected a value with a length of at most 1000")?;
            Ok(())
        })?;
        check::at("start", || {
            let value = &self.start;
            check::between(*value as f64, 1.0, 9007199254740991.0, "Expected a value between 1 and 9007199254740991")?;
            Ok(())
        })?;
        check::at("under", || {
            let value = &self.under;
            if let Some(item0) = value {
                check::between(*item0 as f64, 0.0, 9007199254740991.0, "Expected a value between 0 and 9007199254740991")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `LineCommentNow`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineCommentNow {
    pub addressed: bool,
    pub at: Option<LineCommentNowAt>,
    pub code: Vec<QuotedLine>,
    pub end: i64,
    pub id: String,
    #[serde(rename = "itemId")]
    pub item_id: String,
    pub note: String,
    pub path: String,
    #[serde(rename = "sentAt")]
    pub sent_at: String,
    pub side: LineCommentSide,
    pub start: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `LineComment`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LineCommentNowAt {
    pub line: Float,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `LineComment`, as the wire has it.
    pub enum LineCommentSide {
        New = "new",
        Old = "old",
    }
}

impl Validate for LineCommentSide {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `LineComments`.
pub type LineComments = Vec<LineComment>;

/// What `LineOldestFirst` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LineOldestFirstPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for LineOldestFirstPayload {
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

/// The contract's `LinkedTask`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LinkedTask {
    pub slug: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ListAgentCommands` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListAgentCommandsPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListAgentCommandsPayload {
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

/// What `ListApprovers` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListApproversSuccess {
    pub approvers: Vec<Approver>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ListArtifactsDrawing` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListArtifactsDrawingPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListArtifactsDrawingPayload {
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

/// What `ListCanvases` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListCanvasesPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListCanvasesPayload {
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

/// What `ListClientDevices` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListClientDevicesPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<ClientDeviceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListClientDevicesPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("limit", || {
            let value = &self.limit;
            if let Some(item0) = value {
                check::between(*item0 as f64, 1.0, 100.0, "Expected a value between 1 and 100")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `ListContainers` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListContainersPayload {
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListContainersPayload {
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

/// Part of `ListEditorsItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListEditorsItem {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ListHostRepositories` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListHostRepositoriesPayload {
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListHostRepositoriesPayload {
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

/// What `ListIssues` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListIssuesPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListIssuesPayload {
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

/// What `ListLaunches` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListLaunchesPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListLaunchesPayload {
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

/// What `ListPresets` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListPresetsPayload {
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListPresetsPayload {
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

/// What `ListProjectWorkers` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListProjectWorkersPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListProjectWorkersPayload {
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

/// What `ListRepositoryFolders` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListRepositoryFoldersPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListRepositoryFoldersPayload {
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

/// What `ListRepositoryOwners` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListRepositoryOwnersPayload {
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListRepositoryOwnersPayload {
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

/// What `ListTasks` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListTasksPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListTasksPayload {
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

/// What `ListTerminals` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ListTerminalsPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ListTerminalsPayload {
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

/// The contract's `Load`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Load {
    pub althar: Option<LoadOwn>,
    pub cpu: Float,
    pub history: Vec<LoadPoint>,
    #[serde(rename = "memoryTotal")]
    pub memory_total: Float,
    #[serde(rename = "memoryUsed")]
    pub memory_used: Float,
    pub pressure: Option<MemoryPressure>,
    pub shares: Option<Vec<LoadShare>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap: Option<LoadSwap>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `LoadOwn`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LoadOwn {
    pub cpu: Float,
    pub memory: Float,
    pub processes: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `LoadPoint`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LoadPoint {
    pub cpu: Float,
    pub work: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `LoadShare`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadShare {
    pub agent: Option<LoadShareAgent>,
    pub cpu: Float,
    pub kind: LoadShareKind,
    pub memory: Float,
    pub processes: i64,
    pub project: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    #[serde(rename = "threadId")]
    pub thread_id: Option<String>,
    pub title: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Load`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LoadShareAgent {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `Load`, as the wire has it.
    pub enum LoadShareKind {
        Task = "task",
        Coordinator = "coordinator",
        Run = "run",
    }
}

/// Part of `Load`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LoadSwap {
    pub total: Float,
    pub used: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `LookElsewhere` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LookElsewherePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<String>,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for LookElsewherePayload {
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

/// What `LookForConflicts` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LookForConflictsPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for LookForConflictsPayload {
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

/// The contract's `Machine`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Machine {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chats: Option<MachineChats>,
    pub cores: i64,
    pub disk: Option<MachineDisk>,
    pub git: Option<String>,
    pub memory: Float,
    pub system: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Machine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MachineChats {
    pub computer: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Machine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MachineDisk {
    pub free: Float,
    pub size: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `MadeRepository`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MadeRepository {
    pub grant: String,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `MakeAutomation` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MakeAutomationPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub definition: AutomationDefinition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MakeAutomationPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("definition", || {
            let value = &self.definition;
            value.validate()?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `MakeAutomation` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MakeAutomationSuccess {
    #[serde(rename = "automationId")]
    pub automation_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `MakeItAFullTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MakeItAFullTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MakeItAFullTaskPayload {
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

/// What `MakeRepository` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MakeRepositoryPayload {
    pub grant: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MakeRepositoryPayload {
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

/// What `MarkReady` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MarkReadyPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MarkReadyPayload {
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

/// What `MarkTaskDone` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MarkTaskDonePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MarkTaskDonePayload {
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

literals! {
    /// The contract's `MemoryPressure`.
    pub enum MemoryPressure {
        Normal = "normal",
        Warning = "warning",
        Critical = "critical",
    }
}

/// What `MergeHere` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergeHerePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub heads: Vec<MergeHerePayloadHead>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MergeHerePayload {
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

/// Part of `MergeHerePayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergeHerePayloadHead {
    pub head: String,
    pub repository: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MergeHerePayloadHead {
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

/// The contract's `MergeLineItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergeLineItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: MergeLineItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::MERGE_LINE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `MergeLineItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergeLineItemContent {
    pub branch: Option<String>,
    pub key: String,
    pub rows: Vec<MergeLineItemContentRow>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `MergeLineItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeLineItemContentRow {
    pub number: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub state: MergeLineState,
    pub title: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `MergeLineState`.
    pub enum MergeLineState {
        Waiting = "waiting",
        Checks = "checks",
        Queued = "queued",
        Merging = "merging",
        Merged = "merged",
        SentBack = "sent_back",
        Conflict = "conflict",
    }
}

/// The contract's `MergeNeed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeNeed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<MergeNeedApart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub have: Option<Float>,
    pub kind: MergeNeedKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<Float>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    pub state: MergeNeedState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<Vec<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `MergeNeed`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergeNeedApart {
    pub failed: Vec<String>,
    pub passed: Float,
    pub running: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `MergeNeed`, as the wire has it.
    pub enum MergeNeedKind {
        Checks = "checks",
        Approvals = "approvals",
        CodeOwners = "code_owners",
        ChangesRequested = "changes_requested",
        Conversations = "conversations",
        UpToDate = "up_to_date",
        Conflicts = "conflicts",
        Draft = "draft",
        Pushed = "pushed",
        Signatures = "signatures",
        LinearHistory = "linear_history",
        MergeQueue = "merge_queue",
        Other = "other",
    }
}

literals! {
    /// Part of `MergeNeed`, as the wire has it.
    pub enum MergeNeedState {
        Met = "met",
        Unmet = "unmet",
        Waiting = "waiting",
        Unknown = "unknown",
    }
}

/// What `MergeNote` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergeNotePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MergeNotePayload {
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

/// What `MergeNote` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergeNoteSuccess {
    pub note: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `Merge` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergePayload {
    #[serde(rename = "bypassQueue", default, skip_serializing_if = "Option::is_none")]
    pub bypass_queue: Option<bool>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub head: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<MergePayloadHow>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MergePayload {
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

literals! {
    /// Part of `MergePayload`, as the wire has it.
    pub enum MergePayloadHow {
        Review = "review",
        Now = "now",
    }
}

impl Validate for MergePayloadHow {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `MergeWhenGreen` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MergeWhenGreenPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub head: String,
    pub press: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MergeWhenGreenPayload {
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

/// The contract's `MissedReports`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MissedReports {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub count: Float,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ModelMoveItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ModelMoveItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: ModelMoveItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::MODEL_MOVE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ModelMoveItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ModelMoveItemContent {
    pub from: ModelMoveItemContentFrom,
    pub kept: bool,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub to: ModelMoveItemContentTo,
    pub why: ModelMoveItemContentWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ModelMoveItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ModelMoveItemContentFrom {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ModelMoveItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ModelMoveItemContentTo {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ModelMoveItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ModelMoveItemContentWhy {
    pub percent: Float,
    pub plan: String,
    #[serde(rename = "resetsAt")]
    pub resets_at: Option<String>,
    pub window: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ModelRoom`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelRoom {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "accountName")]
    pub account_name: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub kind: UsageWindowKind,
    pub label: Option<String>,
    #[serde(rename = "leftPercent")]
    pub left_percent: Float,
    pub model: String,
    #[serde(rename = "outUntil", default, skip_serializing_if = "Option::is_none")]
    pub out_until: Option<String>,
    #[serde(rename = "resetsAt")]
    pub resets_at: Option<String>,
    pub several: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `MoveInLine` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MoveInLinePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub to: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MoveInLinePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("to", || {
            let value = &self.to;
            check::between(*value as f64, 0.0, 9007199254740991.0, "Expected a value between 0 and 9007199254740991")?;
            Ok(())
        })?;
        Ok(())
    }
}

tagged_union! {
    /// The contract's `MoveOutcome`. Told apart by `kind`.
    pub enum MoveOutcome by "kind", closed {
        Moved(MoveOutcomeMoved) = "moved",
        Waits(MoveOutcomeWaits) = "waits",
        Asks(MoveOutcomeAsks) = "asks",
    }
}

/// Part of `MoveOutcome`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveOutcomeAsks {
    pub ask: CheckoutAsk,
    pub kind: Lit<{ lit::ASKS }>,
    pub seen: MoveOutcomeAsksSeen,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `MoveOutcome`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MoveOutcomeAsksSeen {
    pub branch: Option<String>,
    pub head: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `MoveOutcome`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MoveOutcomeMoved {
    pub kind: Lit<{ lit::MOVED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `MoveOutcome`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MoveOutcomeWaits {
    pub kind: Lit<{ lit::WAITS }>,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `MoveTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveTaskPayload {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub change: Option<Option<String>>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<MoveTaskPayloadConsent>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub to: WorksIn,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MoveTaskPayload {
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

/// Part of `MoveTaskPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MoveTaskPayloadConsent {
    pub branch: Option<String>,
    pub head: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MoveTaskPayloadConsent {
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

/// What `MoveTaskTo` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveTaskToPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "fromLastTurn", default, skip_serializing_if = "Option::is_none")]
    pub from_last_turn: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<MoveTaskToPayloadLead>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub to: TaskPlace,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MoveTaskToPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("to", || {
            let value = &self.to;
            value.validate()?;
            Ok(())
        })?;
        Ok(())
    }
}

/// Part of `MoveTaskToPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MoveTaskToPayloadLead {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for MoveTaskToPayloadLead {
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

/// The contract's `NewProjectDefaults`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewProjectDefaults {
    #[serde(rename = "accountStrategy")]
    pub account_strategy: AccountStrategy,
    #[serde(rename = "afterMergeReview")]
    pub after_merge_review: AfterMergeRule,
    pub end: TaskEnd,
    #[serde(rename = "moveIssues")]
    pub move_issues: bool,
    #[serde(rename = "postScreenshots")]
    pub post_screenshots: bool,
    #[serde(rename = "pushCommits")]
    pub push_commits: bool,
    #[serde(rename = "resolveConflicts")]
    pub resolve_conflicts: bool,
    #[serde(rename = "rotateAccounts")]
    pub rotate_accounts: bool,
    #[serde(rename = "usageLimit")]
    pub usage_limit: UsageLimit,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `NewProjectId`.
pub type NewProjectId = String;

/// What `NewRelayKey` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NewRelayKeyPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for NewRelayKeyPayload {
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

/// The contract's `NewServer`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NewServer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for NewServer {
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

/// The contract's `NoticeItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoticeItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: NoticeItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::NOTICE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoticeItemContent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction: Option<NoticeItemContentCompaction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<NoticeItemContentCopy>,
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<NoticeItemContentErrand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<NoticeItemContentLink>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logs: Option<Vec<CheckLogShown>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<NoticeItemContentOffer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<NoticeItemContentRole>,
    pub severity: NoticeItemContentSeverity,
    pub source: NoticeItemContentSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<NoticeItemContentStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<LinkedTask>,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoticeItemContentCompaction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub status: NoticeItemContentCompactionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `NoticeItem`, as the wire has it.
    pub enum NoticeItemContentCompactionStatus {
        InProgress = "in_progress",
        Completed = "completed",
        Failed = "failed",
        Cancelled = "cancelled",
    }
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NoticeItemContentCopy {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<BTreeMap<String, String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NoticeItemContentErrand {
    pub id: String,
    pub merges: Vec<NoticeItemContentErrandMerge>,
    pub quiet: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NoticeItemContentErrandMerge {
    pub label: String,
    pub once: String,
    pub task: Option<String>,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NoticeItemContentLink {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Float>,
    pub label: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// Part of `NoticeItem`, as the wire has it. Told apart by `kind`.
    pub enum NoticeItemContentOffer by "kind", closed {
        Review(NoticeItemContentOfferReview) = "review",
        BringIn(NoticeItemContentOfferBringIn) = "bring_in",
    }
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NoticeItemContentOfferBringIn {
    pub conversations: Vec<String>,
    pub kind: Lit<{ lit::BRING_IN }>,
    pub missed: Vec<NoticeItemContentOfferBringInMissedItem>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub setups: Vec<String>,
    pub worktrees: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NoticeItemContentOfferBringInMissedItem {
    pub name: String,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct NoticeItemContentOfferReview {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub kind: Lit<{ lit::REVIEW }>,
    pub model: Option<String>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `NoticeItem`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum NoticeItemContentRole / Unknown {
        Aside = "aside",
        Relayed = "relayed",
        Folder = "folder",
        Compacted = "compacted",
        Interrupted = "interrupted",
        Brought = "brought",
    }
}

literals! {
    /// Part of `NoticeItem`, as the wire has it.
    pub enum NoticeItemContentSeverity {
        Info = "info",
        Warning = "warning",
        Error = "error",
    }
}

literals! {
    /// Part of `NoticeItem`, as the wire has it.
    pub enum NoticeItemContentSource {
        Agent = "agent",
        Runtime = "runtime",
    }
}

/// Part of `NoticeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoticeItemContentStep {
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<NoticeItemContentStepBy>,
    pub kind: NoticeItemContentStepKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    pub toward: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `NoticeItem`, as the wire has it.
    pub enum NoticeItemContentStepBy {
        Lead = "lead",
        Coordinator = "coordinator",
        Git = "git",
        Person = "person",
    }
}

open_literals! {
    /// Part of `NoticeItem`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum NoticeItemContentStepKind / Unknown {
        NewChange = "new_change",
        Shipped = "shipped",
        Merged = "merged",
        Joined = "joined",
        Dropped = "dropped",
        Helper = "helper",
    }
}

/// The contract's `ObjectsWanted`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ObjectsWanted {
    pub kinds: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threads: Option<Vec<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ObjectsWanted {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("kinds", || {
            let value = &self.kinds;
            check::max_items(value.len(), 16, "Expected a value with a length of at most 16")?;
            Ok(())
        })?;
        check::at("threads", || {
            let value = &self.threads;
            if let Some(item0) = value {
                check::max_items(item0.len(), 200, "Expected a value with a length of at most 200")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `OfferedPullRequest`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OfferedPullRequest {
    pub author: Option<String>,
    pub branch: String,
    pub draft: bool,
    pub fork: bool,
    pub name: String,
    pub number: Float,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `OfferedRefs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OfferedRefs {
    pub branches: Vec<String>,
    pub more: bool,
    pub note: Option<String>,
    #[serde(rename = "pullRequests")]
    pub pull_requests: Vec<OfferedPullRequest>,
    pub repository: String,
    pub unconnected: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `OnePressAction`.
    pub enum OnePressAction {
        Merge = "merge",
        Push = "push",
        Done = "done",
        Keep = "keep",
        Resolve = "resolve",
        CarryOn = "carry_on",
        Allow = "allow",
        Reject = "reject",
    }
}

impl Validate for OnePressAction {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `OpenChange` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OpenChangePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OpenChangePayload {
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

/// What `OpenCode` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OpenCodePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub editor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    pub path: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OpenCodePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("line", || {
            let value = &self.line;
            if let Some(item0) = value {
                check::between(*item0 as f64, 1.0, 9007199254740991.0, "Expected a value between 1 and 9007199254740991")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `OpenInEditor` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OpenInEditorPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub editor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Float>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OpenInEditorPayload {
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

/// What `OpenLaunchPreviewSocket` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OpenLaunchPreviewSocketPayload {
    pub id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OpenLaunchPreviewSocketPayload {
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

/// What `OpenProject` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OpenProjectPayload {
    #[serde(rename = "bringBack", default, skip_serializing_if = "Option::is_none")]
    pub bring_back: Option<bool>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub grant: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<ProjectInk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<NewProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<OpenProjectPayloadRepository>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OpenProjectPayload {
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

/// Part of `OpenProjectPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OpenProjectPayloadRepository {
    pub grant: String,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OpenProjectPayloadRepository {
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

/// What `OpenTerminal` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OpenTerminalPayload {
    pub cols: i64,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    #[serde(rename = "launchId", default, skip_serializing_if = "Option::is_none")]
    pub launch_id: Option<String>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub rows: i64,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OpenTerminalPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("cols", || {
            let value = &self.cols;
            check::between(*value as f64, 2.0, 2000.0, "Expected a value between 2 and 2000")?;
            Ok(())
        })?;
        check::at("rows", || {
            let value = &self.rows;
            check::between(*value as f64, 2.0, 2000.0, "Expected a value between 2 and 2000")?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `OrderAccounts` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OrderAccountsPayload {
    #[serde(rename = "accountIds")]
    pub account_ids: Vec<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OrderAccountsPayload {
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

/// What `OrderRunnables` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OrderRunnablesPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub ids: Vec<String>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for OrderRunnablesPayload {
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

/// The contract's `OtherTask`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OtherTask {
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `OtherTool`.
    pub enum OtherTool {
        Conductor = "conductor",
        Orca = "orca",
        TThreeCode = "t_three_code",
        Paradev = "paradev",
        Cursor = "cursor",
        Codex = "codex",
        ClaudeCode = "claude_code",
        Hand = "hand",
    }
}

/// The contract's `OutputText`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OutputText {
    pub dropped: Float,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `PairingCodeMade`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PairingCodeMade {
    pub code: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: i64,
    pub left: i64,
    pub link: String,
    #[serde(rename = "tokenHash")]
    pub token_hash: PairingTokenHash,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `PairingStatus`. Told apart by `state`.
    pub enum PairingStatus by "state", closed {
        Waiting(PairingStatusWaiting) = "waiting",
        Expired(PairingStatusExpired) = "expired",
        Paired(PairingStatusPaired) = "paired",
    }
}

/// Part of `PairingStatus`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PairingStatusExpired {
    pub state: Lit<{ lit::EXPIRED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `PairingStatus`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairingStatusPaired {
    pub device: RegisteredClient,
    pub state: Lit<{ lit::PAIRED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `PairingStatus`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PairingStatusWaiting {
    #[serde(rename = "expiresAt")]
    pub expires_at: i64,
    pub state: Lit<{ lit::WAITING_2 }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `PairingTokenHash`.
pub type PairingTokenHash = String;

/// What `PasteAccountSignInCode` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PasteAccountSignInCodePayload {
    pub code: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "flowId")]
    pub flow_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PasteAccountSignInCodePayload {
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

/// What `PauseAutomation` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PauseAutomationPayload {
    #[serde(rename = "automationId")]
    pub automation_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PauseAutomationPayload {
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

/// The contract's `PersonId`.
pub type PersonId = String;

/// The contract's `PhoneAccess`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PhoneAccess {
    pub on: bool,
    pub origin: Option<String>,
    pub switchable: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `PickToolWay` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickToolWayPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub kind: PickToolWayPayloadKind,
    pub name: String,
    pub way: PickToolWayPayloadWay,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PickToolWayPayload {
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

literals! {
    /// Part of `PickToolWayPayload`, as the wire has it.
    pub enum PickToolWayPayloadKind {
        Server = "server",
        Skill = "skill",
    }
}

impl Validate for PickToolWayPayloadKind {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

literals! {
    /// Part of `PickToolWayPayload`, as the wire has it.
    pub enum PickToolWayPayloadWay {
        Claude = "claude",
        Codex = "codex",
        Opencode = "opencode",
        Apart = "apart",
    }
}

impl Validate for PickToolWayPayloadWay {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `Picture`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Picture {
    pub bytes: Float,
    pub digest: Option<String>,
    pub height: Option<Float>,
    #[serde(rename = "mediaType")]
    pub media_type: String,
    pub name: Option<String>,
    pub unkept: Option<PictureUnkept>,
    pub width: Option<Float>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `PictureBytes`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PictureBytes {
    #[serde(rename = "bodyBase64")]
    pub body_base64: String,
    #[serde(rename = "mediaType")]
    pub media_type: PictureBytesMediaType,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `Picture`, as the wire has it.
    pub enum PictureBytesMediaType {
        ImagePng = "image/png",
        ImageJpeg = "image/jpeg",
        ImageGif = "image/gif",
        ImageWebp = "image/webp",
    }
}

literals! {
    /// Part of `Picture`, as the wire has it.
    pub enum PictureUnkept {
        TooLarge = "too_large",
        Unsupported = "unsupported",
        Unkept = "unkept",
    }
}

/// The contract's `PicturesItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PicturesItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: PicturesItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::PICTURES }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Picture`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PicturesItemContent {
    pub pictures: Vec<ShownPicture>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `PinTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PinTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub pinned: bool,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PinTaskPayload {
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

literals! {
    /// The contract's `PlaceId`.
    pub enum PlaceId {
        Profile = "profile",
        Logs = "logs",
        Worktrees = "worktrees",
    }
}

impl Validate for PlaceId {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `PlaceInTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlaceInTaskPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PlaceInTaskPayload {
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

/// What `PlaceOfCode` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlaceOfCodePayload {
    pub path: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PlaceOfCodePayload {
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

tagged_union! {
    /// The contract's `PlaceOutcome`. Told apart by `kind`.
    pub enum PlaceOutcome by "kind", closed {
        Placed(PlaceOutcomePlaced) = "placed",
        Waits(PlaceOutcomeWaits) = "waits",
        Same(PlaceOutcomeSame) = "same",
    }
}

/// Part of `PlaceOutcome`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlaceOutcomePlaced {
    pub kind: Lit<{ lit::PLACED }>,
    pub said: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `PlaceOutcome`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlaceOutcomeSame {
    pub kind: Lit<{ lit::SAME }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `PlaceOutcome`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlaceOutcomeWaits {
    pub kind: Lit<{ lit::WAITS }>,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `PlacePlan` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlacePlanPayload {
    #[serde(rename = "chosenAt", default, skip_serializing_if = "Option::is_none")]
    pub chosen_at: Option<Float>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "planId")]
    pub plan_id: String,
    #[serde(rename = "workerId")]
    pub worker_id: Option<WorkerSelection>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PlacePlanPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("workerId", || {
            let value = &self.worker_id;
            if let Some(item0) = value {
                item0.validate()?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `PlaceRepository` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlaceRepositoryPayload {
    pub grant: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PlaceRepositoryPayload {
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

/// The contract's `PlacedRepository`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlacedRepository {
    pub name: String,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `Places`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Places {
    #[serde(rename = "atOnce")]
    pub at_once: i64,
    pub busy: i64,
    pub configured: i64,
    #[serde(rename = "onWorkers", default, skip_serializing_if = "Option::is_none")]
    pub on_workers: Option<i64>,
    pub waiting: i64,
    pub why: Option<PlacesWhy>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `PlacesWhy`.
    pub enum PlacesWhy {
        Memory = "memory",
        Cpu = "cpu",
    }
}

/// The contract's `PlanItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlanItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: PlanItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::PLAN }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `PlanItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlanItemContent {
    pub entries: Vec<PlanItemContentEntry>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `PlanItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlanItemContentEntry {
    pub content: String,
    pub status: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `PlanStep`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanStep {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub effort: Option<Option<String>>,
    pub key: PlanStepKey,
    pub model: Option<String>,
    pub skipped: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PlanStep {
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

literals! {
    /// Part of `PlanStep`, as the wire has it.
    pub enum PlanStepKey {
        Implement = "implement",
        Review = "review",
    }
}

impl Validate for PlanStepKey {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `PlanUsage`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PlanUsage {
    pub accounts: Vec<AccountUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endings: Option<Vec<SignInEnding>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `PlansAndReviews`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlansAndReviews {
    pub countdown: i64,
    pub rounds: i64,
    #[serde(rename = "roundsOut")]
    pub rounds_out: PlansAndReviewsRoundsOut,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `PlansAndReviews`, as the wire has it.
    pub enum PlansAndReviewsRoundsOut {
        Settled = "settled",
        Ask = "ask",
    }
}

impl Validate for PlansAndReviewsRoundsOut {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `PostReviewDraft` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PostReviewDraftPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "draftId")]
    pub draft_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for PostReviewDraftPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("revision", || {
            let value = &self.revision;
            if let Some(item0) = value {
                check::between(*item0 as f64, -9007199254740991.0, 9007199254740991.0, "Expected an integer")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}
