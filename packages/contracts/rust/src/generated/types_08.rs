// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, SnapshotFolderId to UserMessageItem.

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

/// The contract's `SnapshotFolderId`.
pub type SnapshotFolderId = String;

/// What `StageSkill` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StageSkillPayload {
    pub r#ref: String,
    pub repo: String,
    pub subpath: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StageSkillPayload {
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

/// What `StartAccountSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartAccountSignInPayload {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub way: AgentStatusWay,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StartAccountSignInPayload {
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

/// What `StartAccountSignIn` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartAccountSignInSuccess {
    #[serde(rename = "flowId")]
    pub flow_id: String,
    pub state: AccountSignInState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `StartAnyway` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StartAnywayPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StartAnywayPayload {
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

/// What `StartCloudSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StartCloudSignInPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StartCloudSignInPayload {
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

/// What `StartCloudSignIn` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartCloudSignInSuccess {
    #[serde(rename = "flowId")]
    pub flow_id: String,
    pub state: CloudSignInState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `StartPlan` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StartPlanPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "planId")]
    pub plan_id: String,
    #[serde(rename = "workerId", default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub worker_id: Option<Option<WorkerSelection>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StartPlanPayload {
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
            if let Some(value) = value {
                if let Some(item0) = value {
                    item0.validate()?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `StartSession` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StartSessionPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StartSessionPayload {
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

/// What `StartSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartSignInPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "connectionId", default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub product: Product,
    #[serde(rename = "webUrl", default, skip_serializing_if = "Option::is_none")]
    pub web_url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StartSignInPayload {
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

/// What `StartTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StartTaskPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<StartTaskPayloadArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<bool>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub end: Option<Option<TaskEnd>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<Vec<String>>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<String>>,
    pub steps: Vec<PlanStep>,
    #[serde(rename = "taskId", default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub title: String,
    #[serde(rename = "workerId", default, skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<WorkerSelection>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StartTaskPayload {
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

/// Part of `StartTaskPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StartTaskPayloadArtifact {
    #[serde(rename = "canvasId")]
    pub canvas_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StartTaskPayloadArtifact {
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

/// The contract's `Status`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Status {
    pub agents: Vec<AgentStatus>,
    #[serde(rename = "apiVersion")]
    pub api_version: Float,
    #[serde(rename = "appVersion")]
    pub app_version: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `Status` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StatusPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recheck: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StatusPayload {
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

/// The contract's `StepResultItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepResultItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: HomeEventStepResult,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::STEP_RESULT }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `StopBackground` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopBackgroundPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopBackgroundPayload {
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

/// What `StopHelper` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopHelperPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub helper: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopHelperPayload {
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

/// What `StopLaunch` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopLaunchPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopLaunchPayload {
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

/// What `StopListening` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopListeningPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopListeningPayload {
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

/// What `StopRunning` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopRunningPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopRunningPayload {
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

/// What `StopSavingCanvas` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopSavingCanvasPayload {
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopSavingCanvasPayload {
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

/// What `StopSession` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopSessionPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopSessionPayload {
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

/// What `StopTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopTaskPayload {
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

/// What `StopWaiting` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StopWaitingPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub on: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for StopWaitingPayload {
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
    /// The contract's `StorageSize`. Told apart by `state`.
    pub enum StorageSize by "state", closed {
        Done(StorageSizeDone) = "done",
        Missing(StorageSizeMissing) = "missing",
        Failed(StorageSizeFailed) = "failed",
    }
}

/// Part of `StorageSize`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StorageSizeDone {
    pub approximate: bool,
    pub bytes: Float,
    pub state: Lit<{ lit::DONE }>,
    pub unreadable: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `StorageSize`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StorageSizeFailed {
    pub state: Lit<{ lit::FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `StorageSize`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StorageSizeMissing {
    pub state: Lit<{ lit::MISSING }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `StuckStep`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StuckStep {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<StuckStepCause>,
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<LimitCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub open: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<bool>,
    pub round: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    pub step: HomeEventStepResultStep,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tried: Option<Vec<StuckStepTriedItem>>,
    pub why: StuckStepWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `StuckStep`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct StuckStepCause {
    #[serde(rename = "askedAt", default, skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `StuckStep`, as the wire has it.
    pub enum StuckStepTriedItem {
        CarriedOn = "carried_on",
        Restarted = "restarted",
        Redirected = "redirected",
        HandedOn = "handed_on",
    }
}

literals! {
    /// Part of `StuckStep`, as the wire has it.
    pub enum StuckStepWhy {
        NoReport = "no_report",
        SessionEnded = "session_ended",
        FailedToStart = "failed_to_start",
        Restarted = "restarted",
        RoundLimit = "round_limit",
        NotConnected = "not_connected",
        UsageLimit = "usage_limit",
        Stalled = "stalled",
        Looping = "looping",
        OverBudget = "over_budget",
        Refused = "refused",
        Transient = "transient",
        SignedOut = "signed_out",
        SignInEnded = "sign_in_ended",
        NotInstalled = "not_installed",
        WaitingOnPerson = "waiting_on_person",
        LocalCause = "local_cause",
        PushRefused = "push_refused",
    }
}

/// What `SwitchAgent` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SwitchAgentPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<LineComments>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<SentFiles>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<SentImages>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SwitchAgentPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("comments", || {
            let value = &self.comments;
            if let Some(item0) = value {
                check::max_items(item0.len(), 30, "Expected a value with a length of at most 30")?;
                check::each(item0, |item1| {
                    item1.validate()?;
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        check::at("files", || {
            let value = &self.files;
            if let Some(item0) = value {
                check::max_items(item0.len(), 10, "Expected a value with a length of at most 10")?;
            }
            Ok(())
        })?;
        check::at("images", || {
            let value = &self.images;
            if let Some(item0) = value {
                check::max_items(item0.len(), 10, "Expected a value with a length of at most 10")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

tagged_union! {
    /// The contract's `SyncSettle`. Told apart by `kind`.
    pub enum SyncSettle by "kind", closed {
        Unreadable(SyncSettleUnreadable) = "unreadable",
        Differs(SyncSettleDiffers) = "differs",
        Cant(SyncSettleCant) = "cant",
        SignIn(SyncSettleSignIn) = "signIn",
    }
}

/// Part of `SyncSettle`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncSettleCant {
    pub agent: SyncedAgent,
    pub kind: Lit<{ lit::CANT }>,
    pub name: String,
    pub why: SyncSettleCantWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SyncSettle`, as the wire has it.
    pub enum SyncSettleCantWhy {
        Sse = "sse",
        Secret = "secret",
        Headers = "headers",
        Reference = "reference",
    }
}

/// Part of `SyncSettle`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SyncSettleDiffers {
    pub kind: Lit<{ lit::DIFFERS }>,
    pub name: String,
    pub ways: Vec<SyncSettleDiffersWay>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SyncSettle`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncSettleDiffersWay {
    pub agent: SyncedAgent,
    pub runs: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SyncSettle`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SyncSettleSignIn {
    pub agents: Vec<SyncedAgent>,
    pub kind: Lit<{ lit::SIGN_IN }>,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SyncSettle`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncSettleUnreadable {
    pub agent: SyncedAgent,
    pub file: String,
    pub kind: Lit<{ lit::UNREADABLE }>,
    pub problem: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SyncSince`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncSince {
    pub at: String,
    pub from: SyncedAgent,
    pub id: String,
    pub kind: SyncSinceKind,
    pub name: String,
    pub to: Vec<SyncedAgent>,
    pub undone: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SyncSince`, as the wire has it.
    pub enum SyncSinceKind {
        Copied = "copied",
        TookOut = "tookOut",
    }
}

/// The contract's `SyncTarget`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncTarget {
    pub adds: Vec<String>,
    pub agent: SyncedAgent,
    pub out: Vec<String>,
    pub r#where: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SyncView`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SyncView {
    pub errors: Vec<String>,
    pub on: bool,
    pub settle: Vec<SyncSettle>,
    pub since: Vec<SyncSince>,
    pub targets: Vec<SyncTarget>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `SyncedAgent`.
    pub enum SyncedAgent {
        Claude = "claude",
        Codex = "codex",
        Opencode = "opencode",
    }
}

impl Validate for SyncedAgent {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `TablePage`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TablePage {
    pub bytes: Float,
    pub head: Vec<String>,
    pub next: Option<TablePlace>,
    pub path: String,
    pub rows: Vec<Vec<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TablePlace`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TablePlace {
    pub byte: i64,
    pub line: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for TablePlace {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("byte", || {
            let value = &self.byte;
            check::between(*value as f64, 0.0, 9007199254740991.0, "Expected a value between 0 and 9007199254740991")?;
            Ok(())
        })?;
        check::at("line", || {
            let value = &self.line;
            check::between(*value as f64, 1.0, 9007199254740991.0, "Expected a value between 1 and 9007199254740991")?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `TakeBack` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TakeBackPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId")]
    pub item_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for TakeBackPayload {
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
    /// The contract's `TallyKind`.
    pub enum TallyKind {
        DefaultBranch = "default-branch",
        ForcePush = "force-push",
        ManyBranches = "many-branches",
        DeleteBranch = "delete-branch",
        Deploy = "deploy",
        Outside = "outside",
        Unclear = "unclear",
        Command = "command",
        Credentials = "credentials",
        CodeHost = "code-host",
        Reader = "reader",
        Other = "other",
    }
}

literals! {
    /// The contract's `TaskAction`.
    pub enum TaskAction {
        Start = "start",
        Stop = "stop",
        Resume = "resume",
        LeaveOut = "leaveOut",
        Abandon = "abandon",
        Reopen = "reopen",
    }
}

/// The contract's `TaskAskItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskAskItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: TaskAskItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::TASK_ASK }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TaskAskItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskAskItemContent {
    pub r#move: TaskAskItemContentMove,
    pub said: Option<String>,
    pub slug: String,
    pub state: TaskAskItemContentState,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub why: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `TaskAskItem`, as the wire has it.
    pub enum TaskAskItemContentMove {
        Stop = "stop",
        StopTurn = "stop_turn",
        Hold = "hold",
        Restart = "restart",
        Done = "done",
        Keep = "keep",
        Discard = "discard",
        MergeHere = "merge_here",
        PushHere = "push_here",
        AsIs = "as_is",
        SkipReview = "skip_review",
        Again = "again",
        HandOn = "hand_on",
    }
}

literals! {
    /// Part of `TaskAskItem`, as the wire has it.
    pub enum TaskAskItemContentState {
        Open = "open",
        Done = "done",
        Declined = "declined",
        Moot = "moot",
    }
}

/// The contract's `TaskBlocker`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskBlocker {
    pub slug: String,
    pub stands: BlockerStanding,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TaskCard`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskCard {
    #[serde(rename = "afterMerge", default, skip_serializing_if = "Option::is_none")]
    pub after_merge: Option<AfterMergeReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<TaskCardArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<FromAutomation>,
    pub branch: Option<String>,
    pub change: Option<ChangeSummary>,
    #[serde(rename = "changeCount", default, skip_serializing_if = "Option::is_none")]
    pub change_count: Option<i64>,
    #[serde(rename = "changeMarks", default, skip_serializing_if = "Option::is_none")]
    pub change_marks: Option<Vec<TaskCardChangeMark>>,
    #[serde(rename = "checksBack", default, skip_serializing_if = "Option::is_none")]
    pub checks_back: Option<String>,
    #[serde(rename = "conflictUnchecked", default, skip_serializing_if = "Option::is_none")]
    pub conflict_unchecked: Option<String>,
    #[serde(rename = "conflictUnsent", default, skip_serializing_if = "Option::is_none")]
    pub conflict_unsent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discarded: Option<Flag<true>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier: Option<Vec<ChangeSummary>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errands: Option<Vec<String>>,
    #[serde(rename = "externalWait", default, skip_serializing_if = "Option::is_none")]
    pub external_wait: Option<HeldForExternal>,
    #[serde(rename = "followUp", default, skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<bool>,
    #[serde(rename = "fromIssues", default, skip_serializing_if = "Option::is_none")]
    pub from_issues: Option<Vec<CardIssue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed: Option<Handed>,
    #[serde(rename = "handedBack", default, skip_serializing_if = "Option::is_none")]
    pub handed_back: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<HeldForShip>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holdable: Option<bool>,
    #[serde(rename = "inLine", default, skip_serializing_if = "Option::is_none")]
    pub in_line: Option<bool>,
    pub issue: Option<CardIssue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<TaskCardIssues>,
    #[serde(rename = "keptAt", default, skip_serializing_if = "Option::is_none")]
    pub kept_at: Option<String>,
    pub kind: TaskKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest: Option<BoardTaskLatest>,
    pub lead: Option<String>,
    #[serde(rename = "leadEffort")]
    pub lead_effort: Option<String>,
    #[serde(rename = "leadModel")]
    pub lead_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mergeable: Option<Flag<true>>,
    #[serde(rename = "notInWorkspace", default, skip_serializing_if = "Option::is_none")]
    pub not_in_workspace: Option<String>,
    #[serde(rename = "notInWorkspaceAwaySince", default, skip_serializing_if = "Option::is_none")]
    pub not_in_workspace_away_since: Option<String>,
    #[serde(rename = "nothingBuilt", default, skip_serializing_if = "Option::is_none")]
    pub nothing_built: Option<bool>,
    pub phase: TaskPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<i64>,
    pub plan: Option<BoardTaskPlan>,
    #[serde(rename = "planWaits", default, skip_serializing_if = "Option::is_none")]
    pub plan_waits: Option<bool>,
    #[serde(rename = "presetOffer", default, skip_serializing_if = "Option::is_none")]
    pub preset_offer: Option<BoardTaskPresetOffer>,
    pub queued: Option<Queued>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnects: Option<HeldForConnection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reordered: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replied: Option<String>,
    #[serde(rename = "reviewOffer", default, skip_serializing_if = "Option::is_none")]
    pub review_offer: Option<PlanStep>,
    #[serde(rename = "reviewerChange", default, skip_serializing_if = "Option::is_none")]
    pub reviewer_change: Option<BoardTaskReviewerChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewing: Option<ReviewBrief>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scratch: Option<bool>,
    #[serde(rename = "settingUp", default, skip_serializing_if = "Option::is_none")]
    pub setting_up: Option<BoardTaskSettingUp>,
    #[serde(rename = "shipAt", default, skip_serializing_if = "Option::is_none")]
    pub ship_at: Option<BoardTaskShipAt>,
    pub slug: String,
    #[serde(rename = "startedAt")]
    pub started_at: Option<String>,
    #[serde(rename = "startedBy", default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<LinkedTask>,
    pub step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<TaskStopped>,
    pub summary: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toward: Option<String>,
    #[serde(rename = "turnWaits", default, skip_serializing_if = "Option::is_none")]
    pub turn_waits: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unplanned: Option<Flag<true>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsaid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unshipped: Option<Unshipped>,
    #[serde(rename = "waitedBy", default, skip_serializing_if = "Option::is_none")]
    pub waited_by: Option<Vec<LinkedTask>>,
    pub waits: Option<HeldForLimit>,
    #[serde(rename = "waitsFor", default, skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<Vec<TaskBlocker>>,
    #[serde(rename = "waitsForCheckout", default, skip_serializing_if = "Option::is_none")]
    pub waits_for_checkout: Option<CheckoutWait>,
    #[serde(rename = "workerId", default, skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TaskCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskCardArtifact {
    #[serde(rename = "canvasId")]
    pub canvas_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TaskCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskCardChangeMark {
    pub name: String,
    pub stands: BoardTaskChangeMarkStands,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TaskCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskCardIssues {
    pub changes: i64,
    pub drafts: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `TaskEnd`.
    pub enum TaskEnd {
        Draft = "draft",
        Ready = "ready",
        None = "none",
        Here = "here",
    }
}

impl Validate for TaskEnd {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `TaskFinding`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskFinding {
    pub at: Option<TaskFindingAt>,
    pub claim: String,
    pub commit: Option<String>,
    pub file: Option<String>,
    pub id: String,
    pub line: Option<Float>,
    pub reason: Option<String>,
    pub review: String,
    pub round: Float,
    pub severity: ReviewSeverity,
    pub state: TaskFindingState,
    pub title: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TaskFinding`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskFindingAt {
    pub changed: bool,
    pub line: Option<Float>,
    pub path: String,
    pub untouched: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `TaskFinding`, as the wire has it.
    pub enum TaskFindingState {
        Open = "open",
        Fixed = "fixed",
        SetAside = "set_aside",
    }
}

/// The contract's `TaskFindings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskFindings {
    pub findings: Vec<TaskFinding>,
    pub review: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TaskFolders`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskFolders {
    pub disk: Option<TaskFoldersDisk>,
    pub folders: Vec<FinishedFolder>,
    pub measuring: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TaskFolders`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskFoldersDisk {
    pub total: Float,
    pub used: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TaskIssue`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskIssue {
    pub container: Option<String>,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(rename = "partOf", default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<bool>,
    pub priority: Option<TaskIssuePriority>,
    pub product: Product,
    pub r#ref: String,
    pub status: IssueStatus,
    pub title: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TaskIssue`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskIssuePriority {
    pub level: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TaskItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: TaskCard,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::TASK }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `TaskKind`.
    pub enum TaskKind {
        Change = "change",
        Review = "review",
        Plain = "plain",
    }
}

/// The contract's `TaskLineComments`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskLineComments {
    pub comments: Vec<LineCommentNow>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TaskList`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskList {
    pub cursor: Cursor,
    pub tasks: Vec<TaskSummary>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TaskNamed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskNamed {
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `TaskPhase`.
    pub enum TaskPhase {
        Drafting = "drafting",
        Planned = "planned",
        Held = "held",
        Running = "running",
        Waiting = "waiting",
        Ready = "ready",
        Kept = "kept",
        Stopped = "stopped",
        Settled = "settled",
    }
}

untagged_union! {
    /// The contract's `TaskPlace`.
    pub enum TaskPlace {
        Text(Lit<{ lit::WORKSPACE }>),
        Text2(String),
    }
}

impl Validate for TaskPlace {
    fn validate(&self) -> Result<(), Invalid> {
        match self {
            TaskPlace::Text(_) => Ok(()),
            TaskPlace::Text2(value) => {
        check::pattern(value, &patterns::PATTERN_0)?;
        Ok(())
    }
        }
    }
}

/// The contract's `TaskRepositoryHere`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskRepositoryHere {
    pub branch: String,
    pub head: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<TaskRepositoryHereRemote>,
    pub repository: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TaskRepositoryHere`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskRepositoryHereRemote {
    pub ahead: Option<Float>,
    pub branch: String,
    pub name: String,
    #[serde(rename = "newPullRequest")]
    pub new_pull_request: Option<String>,
    pub pushed: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TaskRepositoryMerged`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskRepositoryMerged {
    pub ahead: Float,
    pub branch: String,
    pub name: String,
    pub remote: Option<String>,
    pub repository: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TaskStopped`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskStopped {
    pub at: Option<String>,
    pub by: Option<TaskStoppedBy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<TaskNamed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<TaskNamed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<SettingChangerKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `TaskStopped`, as the wire has it.
    pub enum TaskStoppedBy {
        Declined = "declined",
        Interrupted = "interrupted",
        Althar = "althar",
    }
}

/// The contract's `TaskSummary`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskSummary {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub branch: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub slug: String,
    pub state: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    pub waiting: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `TerminalChunk`. Told apart by `_tag`.
    pub enum TerminalChunk by "_tag", closed {
        Data(TerminalChunkData) = "Data",
        Exit(TerminalChunkExit) = "Exit",
    }
}

/// Part of `TerminalChunk`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TerminalChunkData {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DATA }>,
    pub data: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TerminalChunk`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TerminalChunkExit {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::EXIT }>,
    pub code: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ThreadGoal`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadGoal {
    pub detail: Option<String>,
    pub objective: String,
    pub progress: Option<String>,
    pub revision: i64,
    #[serde(rename = "roundLimit")]
    pub round_limit: i64,
    pub rounds: i64,
    #[serde(rename = "setBy", default, skip_serializing_if = "Option::is_none")]
    pub set_by: Option<ThreadGoalSetBy>,
    pub status: ThreadGoalStatus,
    pub waiting: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ThreadGoal`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ThreadGoalSetBy / Unknown {
        Person = "person",
        AnotherConnection = "anotherConnection",
    }
}

literals! {
    /// Part of `ThreadGoal`, as the wire has it.
    pub enum ThreadGoalStatus {
        Active = "active",
        Paused = "paused",
        Blocked = "blocked",
        Complete = "complete",
        Limited = "limited",
    }
}

tagged_union! {
    /// Part of `ThreadItem`, as the wire has it. Told apart by `kind`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum ThreadItem by "kind", open Unknown {
        SettingItem(SettingItem) = "setting",
        SmallChangeItem(SmallChangeItem) = "small_change",
        ModelMoveItem(ModelMoveItem) = "model_move",
        MergeLineItem(MergeLineItem) = "merge_line",
        UserMessageItem(UserMessageItem) = "user_message",
        AgentTextItem(AgentTextItem) = "agent_message" | "agent_thought",
        ToolCallItem(ToolCallItem) = "tool_call",
        PlanItem(PlanItem) = "plan",
        NoticeItem(NoticeItem) = "notice",
        StepResultItem(StepResultItem) = "step_result",
        TaskItem(TaskItem) = "task",
        ArrivalItem(ArrivalItem) = "arrival",
        QuestionItem(QuestionItem) = "question",
        RunItem(RunItem) = "run",
        IssueDraftItem(IssueDraftItem) = "issue_draft",
        SetupItem(SetupItem) = "setup",
        PushRequestItem(PushRequestItem) = "push_request",
        ReviewDraftItem(ReviewDraftItem) = "review_draft",
        IssueChangesItem(IssueChangesItem) = "issue_changes",
        AutomationItem(AutomationItem) = "automation",
        PicturesItem(PicturesItem) = "pictures",
        TaskAskItem(TaskAskItem) = "task_ask",
        CanvasItem(CanvasItem) = "canvas",
        ArtifactItem(ArtifactItem) = "artifact",
    }
}

/// The contract's `ThreadSnapshot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepting: Option<CoordinatorSnapshotAccepting>,
    pub attention: Vec<HeardAttentionRequest>,
    #[serde(rename = "conversationVersion", default, skip_serializing_if = "Option::is_none")]
    pub conversation_version: Option<i64>,
    pub cursor: Cursor,
    pub earlier: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gallery: Option<EvidenceGallery>,
    pub host: Option<CoordinatorSnapshotHost>,
    pub items: Vec<ThreadItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions: Option<FeedPositions>,
    pub project: ThreadSnapshotProject,
    pub reports: Vec<ThreadItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    pub session: Option<SessionSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<Vec<LinkedTask>>,
    pub task: ThreadSnapshotTask,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<Vec<TurnTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoable: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Vec<AccountUse>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotProject {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTask {
    pub actions: Vec<TaskAction>,
    #[serde(rename = "afterMerge", default, skip_serializing_if = "Option::is_none")]
    pub after_merge: Option<AfterMergeReview>,
    #[serde(rename = "allowEverything")]
    pub allow_everything: ThreadSnapshotTaskAllowEverything,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<ThreadSnapshotTaskArtifact>,
    #[serde(rename = "baseRef")]
    pub base_ref: Option<String>,
    pub branch: Option<String>,
    pub changes: Vec<ChangeSummary>,
    #[serde(rename = "checksBack", default, skip_serializing_if = "Option::is_none")]
    pub checks_back: Option<String>,
    pub commits: Float,
    #[serde(rename = "conflictUnchecked", default, skip_serializing_if = "Option::is_none")]
    pub conflict_unchecked: Option<String>,
    #[serde(rename = "conflictUnsent", default, skip_serializing_if = "Option::is_none")]
    pub conflict_unsent: Option<String>,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<TaskEnd>,
    #[serde(rename = "externalWait", default, skip_serializing_if = "Option::is_none")]
    pub external_wait: Option<HeldForExternal>,
    pub files: Vec<ChangedFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<ThreadSnapshotTaskFolder>,
    #[serde(rename = "followUp", default, skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<bool>,
    #[serde(rename = "fromIssues", default, skip_serializing_if = "Option::is_none")]
    pub from_issues: Option<Vec<TaskIssue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<ThreadGoal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<Vec<GraphRound>>,
    #[serde(rename = "handedBack", default, skip_serializing_if = "Option::is_none")]
    pub handed_back: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<HeldForShip>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helpers: Option<Vec<ThreadSnapshotTaskHelper>>,
    pub here: Vec<TaskRepositoryHere>,
    pub id: String,
    pub issue: Option<IssueSummary>,
    #[serde(rename = "issuePartOf", default, skip_serializing_if = "Option::is_none")]
    pub issue_part_of: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<TaskKind>,
    pub launches: Vec<Launch>,
    pub lead: Option<ThreadSnapshotTaskLead>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<ThreadSnapshotTaskLine>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<bool>,
    #[serde(rename = "madeChangeAt", default, skip_serializing_if = "Option::is_none")]
    pub made_change_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mergeable: Option<Flag<true>>,
    pub merged: Vec<TaskRepositoryMerged>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<ThreadSnapshotTaskMoving>,
    #[serde(rename = "notInWorkspace", default, skip_serializing_if = "Option::is_none")]
    pub not_in_workspace: Option<String>,
    #[serde(rename = "notInWorkspaceAwaySince", default, skip_serializing_if = "Option::is_none")]
    pub not_in_workspace_away_since: Option<String>,
    #[serde(rename = "nothingBuilt", default, skip_serializing_if = "Option::is_none")]
    pub nothing_built: Option<bool>,
    pub phase: Option<TaskPhase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placing: Option<ThreadSnapshotTaskPlacing>,
    #[serde(rename = "planId")]
    pub plan_id: Option<String>,
    pub queued: Option<Queued>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnects: Option<HeldForConnection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replied: Option<String>,
    pub request: Option<String>,
    #[serde(rename = "requestFiles", default, skip_serializing_if = "Option::is_none")]
    pub request_files: Option<Vec<AttachedFile>>,
    #[serde(rename = "requestPictures", default, skip_serializing_if = "Option::is_none")]
    pub request_pictures: Option<Vec<Picture>>,
    #[serde(rename = "resolveConflicts")]
    pub resolve_conflicts: ThreadSnapshotTaskResolveConflicts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ReviewBrief>,
    pub runnables: Vec<Runnable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scratch: Option<bool>,
    #[serde(rename = "settledAt")]
    pub settled_at: Option<String>,
    #[serde(rename = "shipRoute", default, skip_serializing_if = "Option::is_none")]
    pub ship_route: Option<ShipRouteOf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shipping: Option<ShipUnderWay>,
    #[serde(rename = "skipReview", default, skip_serializing_if = "Option::is_none")]
    pub skip_review: Option<bool>,
    pub slug: String,
    #[serde(rename = "startedAt")]
    pub started_at: Option<String>,
    pub state: String,
    pub step: Option<String>,
    #[serde(rename = "stepAt")]
    pub step_at: Option<String>,
    pub steps: Vec<PlanStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<TaskStopped>,
    pub title: String,
    #[serde(rename = "toChange", default, skip_serializing_if = "Option::is_none")]
    pub to_change: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toward: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unshipped: Option<Unshipped>,
    #[serde(rename = "waitedBy", default, skip_serializing_if = "Option::is_none")]
    pub waited_by: Option<Vec<LinkedTask>>,
    pub waits: Option<HeldForLimit>,
    #[serde(rename = "waitsFor", default, skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<Vec<TaskBlocker>>,
    #[serde(rename = "waitsForCheckout", default, skip_serializing_if = "Option::is_none")]
    pub waits_for_checkout: Option<CheckoutWait>,
    #[serde(rename = "workerId", default, skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<String>,
    pub worktree: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTaskAllowEverything {
    pub project: bool,
    pub task: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTaskArtifact {
    #[serde(rename = "canvasId")]
    pub canvas_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ThreadSnapshot`, as the wire has it.
    pub enum ThreadSnapshotTaskFolder {
        Removed = "removed",
        Returning = "returning",
    }
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTaskHelper {
    pub change: Option<String>,
    pub id: String,
    pub model: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTaskLead {
    pub account: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTaskLine {
    pub branch: String,
    pub helper: Option<String>,
    pub id: String,
    pub name: String,
    #[serde(rename = "stackedOn")]
    pub stacked_on: Option<String>,
    pub url: Option<String>,
    pub waiting: bool,
    #[serde(rename = "waitsFor")]
    pub waits_for: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadSnapshotTaskMoving {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<ThreadSnapshotTaskMovingSeen>,
    pub to: WorksIn,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTaskMovingSeen {
    pub branch: Option<String>,
    pub head: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTaskPlacing {
    pub to: String,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ThreadSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ThreadSnapshotTaskResolveConflicts {
    pub project: bool,
    pub task: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `TimeOfDay`.
pub type TimeOfDay = String;

/// The contract's `ToolCallItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolCallItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: ToolCallItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::TOOL_CALL }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ToolCallItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolCallItemContent {
    #[serde(rename = "allowedBy", default, skip_serializing_if = "Option::is_none")]
    pub allowed_by: Option<AllowedBy>,
    #[serde(rename = "answeredFrom", default, skip_serializing_if = "Option::is_none")]
    pub answered_from: Option<AnsweredFrom>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<bool>,
    pub command: Option<String>,
    pub declined: bool,
    #[serde(rename = "declinedBy", default, skip_serializing_if = "Option::is_none")]
    pub declined_by: Option<ToolCallItemContentDeclinedBy>,
    #[serde(rename = "declinedWhy", default, skip_serializing_if = "Option::is_none")]
    pub declined_why: Option<String>,
    pub exit: Option<Float>,
    pub files: Vec<FileMention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub locations: Vec<ToolLocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<ToolCallItemContentMcp>,
    pub output: Option<CommandOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub pictures: Vec<Picture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ToolCallItemContentServer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<ToolCallItemContentSkill>,
    pub status: String,
    #[serde(rename = "subAgent", default, skip_serializing_if = "Option::is_none")]
    pub sub_agent: Option<ToolCallItemContentSubAgent>,
    pub title: String,
    #[serde(rename = "toolKind")]
    pub tool_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<ToolCallItemContentWeb>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ToolCallItem`, as the wire has it.
    pub enum ToolCallItemContentDeclinedBy {
        Rules = "rules",
        Coordinator = "coordinator",
        Person = "person",
    }
}

/// Part of `ToolCallItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolCallItemContentMcp {
    pub acts: bool,
    pub did: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    pub server: String,
    pub tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ToolCallItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCallItemContentServer {
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub down: ToolCallItemContentServerDown,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ToolCallItem`, as the wire has it.
    pub enum ToolCallItemContentServerDown {
        NeedsAuth = "needs-auth",
        Failed = "failed",
    }
}

/// Part of `ToolCallItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolCallItemContentSkill {
    pub names: Vec<String>,
    pub reported: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ToolCallItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolCallItemContentSubAgent {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// Part of `ToolCallItem`, as the wire has it. Told apart by `action`.
    pub enum ToolCallItemContentWeb by "action", closed {
        Search(ToolCallItemContentWebSearch) = "search",
        Fetch(ToolCallItemContentWebFetch) = "fetch",
    }
}

/// Part of `ToolCallItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolCallItemContentWebFetch {
    pub action: Lit<{ lit::FETCH }>,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ToolCallItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolCallItemContentWebSearch {
    pub action: Lit<{ lit::SEARCH }>,
    pub query: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ToolFailure`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolFailure {
    pub agent: Option<SyncedAgent>,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loads: Option<bool>,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ToolFile`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolFile {
    pub agent: ToolFileAgent,
    pub lines: Vec<String>,
    pub runs: String,
    #[serde(rename = "signIn")]
    pub sign_in: ToolSignIn,
    pub state: ToolFileState,
    pub r#where: String,
    pub why: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ToolFile`, as the wire has it.
    pub enum ToolFileAgent {
        Claude = "claude",
        Codex = "codex",
        Opencode = "opencode",
        Repository = "repository",
    }
}

literals! {
    /// Part of `ToolFile`, as the wire has it.
    pub enum ToolFileState {
        Yours = "yours",
        Copied = "copied",
        Differs = "differs",
        Out = "out",
        Missing = "missing",
        Cant = "cant",
    }
}

literals! {
    /// The contract's `ToolHere`.
    pub enum ToolHere {
        In = "in",
        Added = "added",
        Missing = "missing",
        Out = "out",
        Differs = "differs",
        Cant = "cant",
    }
}

/// The contract's `ToolLocation`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolLocation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Float>,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ToolNeed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolNeed {
    pub installs: bool,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `ToolRole`.
    pub enum ToolRole {
        Lead = "lead",
        Reviewer = "reviewer",
        Coordinator = "coordinator",
    }
}

impl Validate for ToolRole {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `ToolRow`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolRow {
    pub about: String,
    pub failed: Option<ToolFailure>,
    pub from: Option<ToolRowFrom>,
    pub here: ToolRowHere,
    pub home: Option<String>,
    pub name: String,
    #[serde(rename = "offIn")]
    pub off_in: Vec<String>,
    pub repository: Option<String>,
    pub roles: Vec<ToolRole>,
    #[serde(rename = "signIn")]
    pub sign_in: ToolRowSignIn,
    pub sources: Vec<ToolSource>,
    pub way: ToolRowWay,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ToolRow`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ToolRowFrom {
    pub r#ref: String,
    pub repo: String,
    pub sha: String,
    pub subpath: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ToolRow`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolRowHere {
    pub claude: ToolHere,
    pub codex: ToolHere,
    pub opencode: ToolHere,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ToolRow`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolRowSignIn {
    pub claude: ToolSignIn,
    pub codex: ToolSignIn,
    pub opencode: ToolSignIn,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ToolRow`, as the wire has it.
    pub enum ToolRowWay {
        Command = "command",
        Address = "address",
    }
}

literals! {
    /// The contract's `ToolSignIn`.
    pub enum ToolSignIn {
        Yes = "yes",
        No = "no",
        None = "none",
        Unknown = "unknown",
    }
}

/// The contract's `ToolSource`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolSource {
    pub from: ToolSourceFrom,
    pub r#where: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ToolSource`, as the wire has it.
    pub enum ToolSourceFrom {
        Claude = "claude",
        Codex = "codex",
        Opencode = "opencode",
        Repository = "repository",
        Plugin = "plugin",
        Althar = "althar",
    }
}

/// The contract's `TrackerContainer`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TrackerContainer {
    pub id: String,
    pub key: Option<String>,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `TrustBot` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TrustBotPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub login: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for TrustBotPayload {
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

/// The contract's `TrustedBot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TrustedBot {
    pub login: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `TryAgain` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TryAgainPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for TryAgainPayload {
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

/// What `TunePreset` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TunePresetPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    pub tuning: PresetTuning,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for TunePresetPayload {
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

/// What `TurnOnAutomation` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TurnOnAutomationPayload {
    #[serde(rename = "automationId")]
    pub automation_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId", default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for TurnOnAutomationPayload {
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

/// The contract's `TurnTime`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TurnTime {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Vec<TurnTimeChange>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<Float>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<Float>,
    pub id: String,
    pub place: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready: Option<Float>,
    pub session: Float,
    pub starting: Option<TurnTimeStarting>,
    pub tools: Float,
    pub work: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `TurnTime`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct TurnTimeChange {
    pub commits: Float,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `TurnTime`, as the wire has it.
    pub enum TurnTimeStarting {
        Start = "start",
        Handover = "handover",
    }
}

/// What `UndoAutomationChange` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UndoAutomationChangePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId")]
    pub item_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UndoAutomationChangePayload {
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

/// What `UndoClearView` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UndoClearViewPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UndoClearViewPayload {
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

/// What `UndoSettingChange` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UndoSettingChangePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId")]
    pub item_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UndoSettingChangePayload {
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

/// What `UndoTheModelMove` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UndoTheModelMovePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId")]
    pub item_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UndoTheModelMovePayload {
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

/// What `UndoToolSync` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UndoToolSyncPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UndoToolSyncPayload {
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

/// What `UndoTurn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UndoTurnPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId")]
    pub item_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UndoTurnPayload {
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

/// The contract's `UndoTurnResult`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UndoTurnResult {
    pub messages: Vec<UndoTurnResultMessage>,
    pub prompt: String,
    pub restored: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `UndoTurnResult`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UndoTurnResultMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<SentLineComment>>,
    pub files: Vec<AttachedFile>,
    pub links: Vec<Unfurl>,
    pub pictures: Vec<Picture>,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `Unfurl`. Told apart by `kind`.
    pub enum Unfurl by "kind", closed {
        Issue(UnfurlIssue) = "issue",
        Change(UnfurlChange) = "change",
    }
}

/// Part of `Unfurl`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnfurlChange {
    pub key: String,
    pub kind: Lit<{ lit::CHANGE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pasted: Option<String>,
    pub product: Product,
    pub repository: String,
    pub state: UnfurlChangeState,
    pub title: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `Unfurl`, as the wire has it.
    pub enum UnfurlChangeState {
        Draft = "draft",
        Open = "open",
        Merged = "merged",
        Closed = "closed",
    }
}

/// Part of `Unfurl`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnfurlIssue {
    pub container: Option<String>,
    pub key: String,
    pub kind: Lit<{ lit::ISSUE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pasted: Option<String>,
    pub priority: Option<UnfurlIssuePriority>,
    pub product: Product,
    pub status: IssueStatus,
    pub title: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Unfurl`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UnfurlIssuePriority {
    pub level: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `UninstallSkill` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UninstallSkillPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UninstallSkillPayload {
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

/// What `UnlinkCloudProvider` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnlinkCloudProviderPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub provider: CloudProvider,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UnlinkCloudProviderPayload {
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

/// The contract's `Unshipped`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Unshipped {
    pub add: i64,
    pub commits: i64,
    pub del: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `UpdateWorker` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UpdateWorkerPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anyway: Option<bool>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "workerId")]
    pub worker_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for UpdateWorkerPayload {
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
            check::pattern(value, &patterns::PATTERN_0)?;
            Ok(())
        })?;
        Ok(())
    }
}

literals! {
    /// The contract's `UsageFaultKind`.
    pub enum UsageFaultKind {
        SignInAgain = "sign_in_again",
        Expired = "expired",
        SourceChanged = "source_changed",
        Unreachable = "unreachable",
        NoSource = "no_source",
        NoDataYet = "no_data_yet",
        CannotClassify = "cannot_classify",
    }
}

literals! {
    /// The contract's `UsageLimit`.
    pub enum UsageLimit {
        Move = "move",
        Wait = "wait",
        Ask = "ask",
    }
}

impl Validate for UsageLimit {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `UsageWindow`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub kind: UsageWindowKind,
    pub label: Option<String>,
    #[serde(rename = "resetsAt")]
    pub resets_at: Option<String>,
    #[serde(rename = "usedPercent")]
    pub used_percent: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `UsageWindowKind`.
    pub enum UsageWindowKind {
        FiveHour = "five_hour",
        Weekly = "weekly",
        Monthly = "monthly",
        Other = "other",
    }
}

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
