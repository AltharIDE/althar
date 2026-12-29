// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, ConnectGuideEmail to ErrorCodeOutwardUncertain.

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

/// Part of `ConnectGuide`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConnectGuideEmail {
    pub address: String,
    pub project: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ConnectGuide`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectGuideTokenPage {
    pub product: Product,
    pub url: String,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ConnectPlace`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectPlace {
    pub product: Product,
    pub project: String,
    pub remote: Option<String>,
    pub repositories: Vec<String>,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ConnectToken` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectTokenPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "connectionId", default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub product: Product,
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(rename = "webUrl", default, skip_serializing_if = "Option::is_none")]
    pub web_url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ConnectTokenPayload {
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

/// The contract's `ConnectionCheck`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConnectionCheck {
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: Option<String>,
    pub lines: Vec<AccessLine>,
    pub renews: bool,
    pub settings: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ConnectionInfo`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectionInfo {
    #[serde(rename = "apiVersion")]
    pub api_version: i64,
    #[serde(rename = "appVersion")]
    pub app_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has: Option<Vec<String>>,
    #[serde(rename = "hostDeviceId")]
    pub host_device_id: ClientDeviceId,
    pub identity: ClientIdentity,
    pub positions: FeedPositions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projections: Option<BTreeMap<String, i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<RelayNames>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ConnectionList`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConnectionList {
    pub connections: Vec<HeardConnectionSummary>,
    pub cursor: Cursor,
    pub places: Vec<HeardConnectPlace>,
    pub products: Vec<HeardProductOption>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ConnectionSummary`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectionSummary {
    pub account: ConnectionSummaryAccount,
    pub auth: ConnectionSummaryAuth,
    pub id: String,
    pub name: String,
    pub product: Product,
    pub state: ConnectionSummaryState,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<ConnectionSummaryWorkspace>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ConnectionSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConnectionSummaryAccount {
    pub login: String,
    pub name: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ConnectionSummary`, as the wire has it.
    pub enum ConnectionSummaryAuth {
        DeviceFlow = "device_flow",
        Pkce = "pkce",
        Token = "token",
    }
}

literals! {
    /// Part of `ConnectionSummary`, as the wire has it.
    pub enum ConnectionSummaryState {
        Ready = "ready",
        ReauthRequired = "reauth_required",
    }
}

/// Part of `ConnectionSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConnectionSummaryWorkspace {
    pub key: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ContextUse`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ContextUse {
    pub size: Float,
    pub used: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `ConversationAgent`.
    pub enum ConversationAgent {
        ClaudeCode = "claude_code",
        Codex = "codex",
    }
}

/// The contract's `ConversationView`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConversationView {
    pub clearable: bool,
    pub cleared: bool,
    #[serde(rename = "earlierOpen")]
    pub earlier_open: bool,
    pub forgettable: bool,
    pub from: Option<i64>,
    pub version: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CoordinatorSnapshot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CoordinatorSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepting: Option<CoordinatorSnapshotAccepting>,
    pub cursor: Cursor,
    pub earlier: bool,
    pub host: Option<CoordinatorSnapshotHost>,
    pub items: Vec<ThreadItem>,
    pub launches: Vec<Launch>,
    pub project: CoordinatorSnapshotProject,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    pub runnables: Vec<Runnable>,
    pub session: Option<SessionSummary>,
    pub suggested: Option<CoordinatorSnapshotSuggested>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<Vec<TurnTime>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Vec<AccountUse>>,
    pub view: ConversationView,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `CoordinatorSnapshot`, as the wire has it.
    pub enum CoordinatorSnapshotAccepting {
        Now = "now",
        Queued = "queued",
    }
}

/// Part of `CoordinatorSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoordinatorSnapshotHost {
    pub connected: bool,
    pub name: String,
    pub product: Product,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CoordinatorSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CoordinatorSnapshotProject {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CoordinatorSnapshot`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CoordinatorSnapshotSuggested {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "agentName")]
    pub agent_name: String,
    pub available: bool,
    pub effort: Option<String>,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `CountTableRows` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CountTableRowsPayload {
    pub path: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CountTableRowsPayload {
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

/// What `CountTableRows` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CountTableRowsSuccess {
    pub rows: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `CreateApproverEnrollment` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CreateApproverEnrollmentPayload {
    #[serde(rename = "deviceId")]
    pub device_id: ClientDeviceId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CreateApproverEnrollmentPayload {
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

/// What `CreateBranch` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CreateBranchPayload {
    pub branch: String,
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

impl Validate for CreateBranchPayload {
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

/// What `CreateTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CreateTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<Vec<String>>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<String>>,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CreateTaskPayload {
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

/// What `CreateWorkerCode` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CreateWorkerCodePayload {
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CreateWorkerCodePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("name", || {
            let value = &self.name;
            check::max_length(value, 80, "Expected a value with a length of at most 80")?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `CreateWorkerCode` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CreateWorkerCodeSuccess {
    pub code: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `Cursor`.
pub type Cursor = i64;

/// What `DeclinePresetOffer` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DeclinePresetOfferPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DeclinePresetOfferPayload {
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

/// What `DeclineReview` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DeclineReviewPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DeclineReviewPayload {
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

/// What `DeleteAutomation` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DeleteAutomationPayload {
    #[serde(rename = "automationId")]
    pub automation_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DeleteAutomationPayload {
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

/// What `DeleteCanvas` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DeleteCanvasPayload {
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DeleteCanvasPayload {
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
    /// The contract's `DiffLine`. Told apart by `kind`.
    pub enum DiffLine by "kind", closed {
        Hunk(DiffLineHunk) = "hunk",
        Context(DiffLineContext) = "context",
        Added(DiffLineAdded) = "added",
        Removed(DiffLineRemoved) = "removed",
    }
}

/// Part of `DiffLine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DiffLineAdded {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<Vec<String>>,
    pub kind: Lit<{ lit::ADDED }>,
    pub new: Float,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `DiffLine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DiffLineContext {
    pub kind: Lit<{ lit::CONTEXT }>,
    pub new: Float,
    pub old: Float,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `DiffLine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DiffLineHunk {
    pub kind: Lit<{ lit::HUNK }>,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `DiffLine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DiffLineRemoved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<Vec<String>>,
    pub kind: Lit<{ lit::REMOVED }>,
    pub old: Float,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `DiscardIssueChanges` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DiscardIssueChangesPayload {
    #[serde(rename = "changesId")]
    pub changes_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DiscardIssueChangesPayload {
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

/// What `DiscardIssueDraft` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DiscardIssueDraftPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "draftId")]
    pub draft_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DiscardIssueDraftPayload {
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

/// What `DiscardReviewDraft` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DiscardReviewDraftPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "draftId")]
    pub draft_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DiscardReviewDraftPayload {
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

/// What `Disconnect` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DisconnectPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DisconnectPayload {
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

/// What `DismissSignInEnding` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DismissSignInEndingPayload {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "endsAt")]
    pub ends_at: String,
    pub stage: SignInEndingStage,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DismissSignInEndingPayload {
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
    /// The contract's `Disposition`.
    pub enum Disposition {
        AfterCurrent = "after_current",
        InterruptAndContinue = "interrupt_and_continue",
    }
}

impl Validate for Disposition {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `DocumentText`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DocumentText {
    pub body: String,
    pub bytes: Float,
    pub lines: Float,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `Draft`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Draft {
    pub brief: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discarded: Option<bool>,
    pub held: bool,
    pub key: String,
    pub lead: Option<DraftStep>,
    #[serde(rename = "noReview")]
    pub no_review: bool,
    pub planned: bool,
    pub planning: bool,
    pub preset: Option<String>,
    pub review: Option<DraftStep>,
    pub slug: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unplanned: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `DraftStep`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DraftStep {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub effort: Option<String>,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `DropChange` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DropChangePayload {
    pub change: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DropChangePayload {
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

/// What `DropMove` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DropMovePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DropMovePayload {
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

/// What `DropProjectNote` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DropProjectNotePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "noteId")]
    pub note_id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DropProjectNotePayload {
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

/// What `DropRunnable` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct DropRunnablePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for DropRunnablePayload {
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

/// What `EditPreset` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditPresetPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    pub name: String,
    pub parts: PresetParts,
    #[serde(rename = "projectOnly", default, skip_serializing_if = "Option::is_none")]
    pub project_only: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for EditPresetPayload {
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

/// What `EditProjectNote` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct EditProjectNotePayload {
    pub body: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "noteId")]
    pub note_id: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for EditProjectNotePayload {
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

/// The contract's `EditorPlace`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct EditorPlace {
    pub file: Option<String>,
    pub folder: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `Elsewhere`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Elsewhere {
    pub conversations: Vec<ElsewhereConversation>,
    pub setups: Vec<ElsewhereSetup>,
    pub worktrees: Vec<ElsewhereWorktree>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ElsewhereConversation`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElsewhereConversation {
    pub agent: ConversationAgent,
    pub key: String,
    #[serde(rename = "lastAt")]
    pub last_at: Option<String>,
    pub prompts: Option<Float>,
    #[serde(rename = "startedAt")]
    pub started_at: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    pub title: String,
    pub worktree: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ElsewhereSetup`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElsewhereSetup {
    pub commands: Vec<String>,
    pub copy: Vec<String>,
    pub current: bool,
    pub file: String,
    pub key: String,
    pub repository: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    pub tool: OtherTool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ElsewhereWorktree`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElsewhereWorktree {
    pub ahead: Option<Float>,
    pub archived: bool,
    pub branch: Option<String>,
    pub conversations: Vec<String>,
    pub key: String,
    #[serde(rename = "lastAt")]
    pub last_at: Option<String>,
    pub name: String,
    pub path: String,
    #[serde(rename = "pullRequest")]
    pub pull_request: Option<ElsewhereWorktreePullRequest>,
    pub repository: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    pub tool: OtherTool,
    pub uncommitted: Float,
    pub unpushed: Option<Float>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Elsewhere`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ElsewhereWorktreePullRequest {
    pub number: Float,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `EndCloudPlace` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct EndCloudPlacePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "placeId")]
    pub place_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for EndCloudPlacePayload {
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

/// What `EnrollApprover` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnrollApproverPayload {
    pub attestation: Vec<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "enrollmentId")]
    pub enrollment_id: ApproverEnrollmentId,
    pub platform: ApproverPlatform,
    #[serde(rename = "publicKey")]
    pub public_key: ApprovalPublicKey,
    pub signature: ApprovalSignature,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock: Option<EnrollApproverPayloadUnlock>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for EnrollApproverPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("attestation", || {
            let value = &self.attestation;
            check::min_items(value.len(), 1, "Expected a value with a length of at least 1")?;
            check::max_items(value.len(), 10, "Expected a value with a length of at most 10")?;
            check::each(value, |item0| {
                check::min_length(item0, 1, "Expected a value with a length of at least 1")?;
                check::max_length(item0, 65536, "Expected a value with a length of at most 65536")?;
                Ok(())
            })?;
            Ok(())
        })?;
        check::at("publicKey", || {
            let value = &self.public_key;
            check::min_length(value, 1, "Expected a value with a length of at least 1")?;
            check::max_length(value, 256, "Expected a value with a length of at most 256")?;
            Ok(())
        })?;
        check::at("signature", || {
            let value = &self.signature;
            check::min_length(value, 1, "Expected a value with a length of at least 1")?;
            check::max_length(value, 128, "Expected a value with a length of at most 128")?;
            Ok(())
        })?;
        Ok(())
    }
}

literals! {
    /// Part of `EnrollApproverPayload`, as the wire has it.
    pub enum EnrollApproverPayloadUnlock {
        Biometric = "biometric",
        Passcode = "passcode",
    }
}

impl Validate for EnrollApproverPayloadUnlock {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

tagged_union! {
    /// The contract's `ErrorCode`. Told apart by `_tag`. A newer workspace may send others, or a known one this client can't read: `Unknown` holds it whole.
    pub enum ErrorCode by "_tag", lenient Unknown {
        ApiVersionMismatch(ErrorCodeApiVersionMismatch) = "ApiVersionMismatch",
        WorkspaceLacks(ErrorCodeWorkspaceLacks) = "WorkspaceLacks",
        WorkspaceKeeps(ErrorCodeWorkspaceKeeps) = "WorkspaceKeeps",
        PersonRequired(ErrorCodePersonRequired) = "PersonRequired",
        Forbidden(ErrorCodeForbidden) = "Forbidden",
        NotFound(ErrorCodeNotFound) = "NotFound",
        TaskRefused(ErrorCodeTaskRefused) = "TaskRefused",
        ShipRefused(ErrorCodeShipRefused) = "ShipRefused",
        CantMerge(ErrorCodeCantMerge) = "CantMerge",
        NotInWorkspace(ErrorCodeNotInWorkspace) = "NotInWorkspace",
        NoChangeToOpen(ErrorCodeNoChangeToOpen) = "NoChangeToOpen",
        ChangedSinceSeen(ErrorCodeChangedSinceSeen) = "ChangedSinceSeen",
        DraftChanged(ErrorCodeDraftChanged) = "DraftChanged",
        NoRoom(ErrorCodeNoRoom) = "NoRoom",
        SessionRunning(ErrorCodeSessionRunning) = "SessionRunning",
        NoSession(ErrorCodeNoSession) = "NoSession",
        RetryRefused(ErrorCodeRetryRefused) = "RetryRefused",
        NothingToClear(ErrorCodeNothingToClear) = "NothingToClear",
        AlreadyDelivered(ErrorCodeAlreadyDelivered) = "AlreadyDelivered",
        AttentionClosed(ErrorCodeAttentionClosed) = "AttentionClosed",
        QuestionUnanswered(ErrorCodeQuestionUnanswered) = "QuestionUnanswered",
        AlwaysNotOffered(ErrorCodeAlwaysNotOffered) = "AlwaysNotOffered",
        NothingToWaitFor(ErrorCodeNothingToWaitFor) = "NothingToWaitFor",
        NotHeld(ErrorCodeNotHeld) = "NotHeld",
        RulesChanged(ErrorCodeRulesChanged) = "RulesChanged",
        NotARepository(ErrorCodeNotARepository) = "NotARepository",
        FolderRefused(ErrorCodeFolderRefused) = "FolderRefused",
        CloneRefused(ErrorCodeCloneRefused) = "CloneRefused",
        PublishRefused(ErrorCodePublishRefused) = "PublishRefused",
        RepositoryRefused(ErrorCodeRepositoryRefused) = "RepositoryRefused",
        RepositoriesNeeded(ErrorCodeRepositoriesNeeded) = "RepositoriesNeeded",
        BranchNotFound(ErrorCodeBranchNotFound) = "BranchNotFound",
        ProjectRefused(ErrorCodeProjectRefused) = "ProjectRefused",
        UnknownAgent(ErrorCodeUnknownAgent) = "UnknownAgent",
        DocumentRefused(ErrorCodeDocumentRefused) = "DocumentRefused",
        TableRefused(ErrorCodeTableRefused) = "TableRefused",
        ImageRefused(ErrorCodeImageRefused) = "ImageRefused",
        FileRefused(ErrorCodeFileRefused) = "FileRefused",
        NoteRefused(ErrorCodeNoteRefused) = "NoteRefused",
        NotConnected(ErrorCodeNotConnected) = "NotConnected",
        NotAnIssue(ErrorCodeNotAnIssue) = "NotAnIssue",
        CliSignedOut(ErrorCodeCliSignedOut) = "CliSignedOut",
        CliUnanswered(ErrorCodeCliUnanswered) = "CliUnanswered",
        CliElsewhere(ErrorCodeCliElsewhere) = "CliElsewhere",
        OtherAccount(ErrorCodeOtherAccount) = "OtherAccount",
        ConnectorFailed(ErrorCodeConnectorFailed) = "ConnectorFailed",
        PushRefused(ErrorCodePushRefused) = "PushRefused",
        GitFailed(ErrorCodeGitFailed) = "GitFailed",
        GitMissing(ErrorCodeGitMissing) = "GitMissing",
        SignOutFailed(ErrorCodeSignOutFailed) = "SignOutFailed",
        AccountRefused(ErrorCodeAccountRefused) = "AccountRefused",
        OutwardUncertain(ErrorCodeOutwardUncertain) = "OutwardUncertain",
        DraftClosed(ErrorCodeDraftClosed) = "DraftClosed",
        DraftUntitled(ErrorCodeDraftUntitled) = "DraftUntitled",
        ChangesClosed(ErrorCodeChangesClosed) = "ChangesClosed",
        ReviewDraftClosed(ErrorCodeReviewDraftClosed) = "ReviewDraftClosed",
        ReviewDraftIncomplete(ErrorCodeReviewDraftIncomplete) = "ReviewDraftIncomplete",
        RuleOnAnotherList(ErrorCodeRuleOnAnotherList) = "RuleOnAnotherList",
        CommandIdReused(ErrorCodeCommandIdReused) = "CommandIdReused",
        OptionUnavailable(ErrorCodeOptionUnavailable) = "OptionUnavailable",
        TurnInProgress(ErrorCodeTurnInProgress) = "TurnInProgress",
        CoordinatorUnavailable(ErrorCodeCoordinatorUnavailable) = "CoordinatorUnavailable",
        DatabaseInUse(ErrorCodeDatabaseInUse) = "DatabaseInUse",
        DiskFull(ErrorCodeDiskFull) = "DiskFull",
        SnapshotRequired(ErrorCodeSnapshotRequired) = "SnapshotRequired",
        RequestFailed(ErrorCodeRequestFailed) = "RequestFailed",
        ConnectionClosed(ErrorCodeConnectionClosed) = "ConnectionClosed",
        CommandRefused(ErrorCodeCommandRefused) = "CommandRefused",
        DeviceRefused(ErrorCodeDeviceRefused) = "DeviceRefused",
        ConnectionRefused(ErrorCodeConnectionRefused) = "ConnectionRefused",
        PhonesRefused(ErrorCodePhonesRefused) = "PhonesRefused",
        RelayRefused(ErrorCodeRelayRefused) = "RelayRefused",
        PairingRefused(ErrorCodePairingRefused) = "PairingRefused",
        ApprovalRefused(ErrorCodeApprovalRefused) = "ApprovalRefused",
        ApprovalRequired(ErrorCodeApprovalRequired) = "ApprovalRequired",
        ApprovalExpired(ErrorCodeApprovalExpired) = "ApprovalExpired",
        ApprovalStale(ErrorCodeApprovalStale) = "ApprovalStale",
        ApprovalNotEnrolled(ErrorCodeApprovalNotEnrolled) = "ApprovalNotEnrolled",
        ApproverRefused(ErrorCodeApproverRefused) = "ApproverRefused",
        OpenElsewhere(ErrorCodeOpenElsewhere) = "OpenElsewhere",
        WorkersOff(ErrorCodeWorkersOff) = "WorkersOff",
        WorkerRefused(ErrorCodeWorkerRefused) = "WorkerRefused",
        FolderSnapshotRefused(ErrorCodeFolderSnapshotRefused) = "FolderSnapshotRefused",
        AgentConnectionRefused(ErrorCodeAgentConnectionRefused) = "AgentConnectionRefused",
        GoalRefused(ErrorCodeGoalRefused) = "GoalRefused",
        CloudRefused(ErrorCodeCloudRefused) = "CloudRefused",
        InstructionsRefused(ErrorCodeInstructionsRefused) = "InstructionsRefused",
        PresetRefused(ErrorCodePresetRefused) = "PresetRefused",
        ChangeRefused(ErrorCodeChangeRefused) = "ChangeRefused",
        MergeReviewRefused(ErrorCodeMergeReviewRefused) = "MergeReviewRefused",
        SkillRefused(ErrorCodeSkillRefused) = "SkillRefused",
        ServerRefused(ErrorCodeServerRefused) = "ServerRefused",
        UndoRefused(ErrorCodeUndoRefused) = "UndoRefused",
        BranchRefused(ErrorCodeBranchRefused) = "BranchRefused",
        ScreenshotsRefused(ErrorCodeScreenshotsRefused) = "ScreenshotsRefused",
        AttachRefused(ErrorCodeAttachRefused) = "AttachRefused",
        ReviewRefused(ErrorCodeReviewRefused) = "ReviewRefused",
        LaunchRefused(ErrorCodeLaunchRefused) = "LaunchRefused",
        PlacementRefused(ErrorCodePlacementRefused) = "PlacementRefused",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeAccountRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::ACCOUNT_REFUSED }>,
    pub why: ErrorCodeAccountRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeAccountRefusedWhy / Unknown {
        NoRoom = "no_room",
        NotAFolder = "not_a_folder",
        Usual = "usual",
        Taken = "taken",
        NoName = "no_name",
        One = "one",
        NoTerminal = "no_terminal",
        Host = "host",
        NoSignOut = "no_sign_out",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeAgentConnectionRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::AGENT_CONNECTION_REFUSED }>,
    pub why: ErrorCodeAgentConnectionRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeAgentConnectionRefusedWhy / Unknown {
        Active = "active",
        Unsaved = "unsaved",
        Unsupported = "unsupported",
        Invalid = "invalid",
        Shell = "shell",
        Modes = "modes",
        Checking = "checking",
        NotSaved = "not_saved",
        Blocked = "blocked",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeAlreadyDelivered {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::ALREADY_DELIVERED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeAlwaysNotOffered {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::ALWAYS_NOT_OFFERED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeApiVersionMismatch {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::API_VERSION_MISMATCH }>,
    #[serde(rename = "clientVersion", default, skip_serializing_if = "Option::is_none")]
    pub client_version: Option<i64>,
    #[serde(rename = "runtimeVersion")]
    pub runtime_version: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeApprovalExpired {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::APPROVAL_EXPIRED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeApprovalNotEnrolled {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::APPROVAL_NOT_ENROLLED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeApprovalRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::APPROVAL_REFUSED }>,
    pub why: ErrorCodeApprovalRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeApprovalRefusedWhy / Unknown {
        Unverified = "unverified",
        Unavailable = "unavailable",
        KeyRefused = "key_refused",
        Mismatch = "mismatch",
        NotNeeded = "not_needed",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeApprovalRequired {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::APPROVAL_REQUIRED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeApprovalStale {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::APPROVAL_STALE }>,
    pub revision: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeApproverRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::APPROVER_REFUSED }>,
    pub why: ErrorCodeApproverRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeApproverRefusedWhy / Unknown {
        Enrollment = "enrollment",
        OtherDevice = "other_device",
        Device = "device",
        Proof = "proof",
        KeyTaken = "key_taken",
        Attestation = "attestation",
        AttestationUnavailable = "attestation_unavailable",
        NotFound = "not_found",
        Revoked = "revoked",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeAttachRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::ATTACH_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pushes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    pub why: ErrorCodeAttachRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeAttachRefusedWhy / Unknown {
        TaskClosed = "task_closed",
        LinkUnconnected = "link_unconnected",
        NotAPullRequest = "not_a_pull_request",
        OtherRepository = "other_repository",
        NoNumber = "no_number",
        RepositoryUnconnected = "repository_unconnected",
        Several = "several",
        NotThere = "not_there",
        HostSaid = "host_said",
        Closed = "closed",
        Unplaced = "unplaced",
        ForkGone = "fork_gone",
        EditsDisabled = "edits_disabled",
        CantPush = "cant_push",
        Elsewhere = "elsewhere",
        Followed = "followed",
        SentTo = "sent_to",
        Unfetched = "unfetched",
        BranchTaken = "branch_taken",
        LeadWorking = "lead_working",
        Uncommitted = "uncommitted",
        Conflicts = "conflicts",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeAttentionClosed {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::ATTENTION_CLOSED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeBranchNotFound {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::BRANCH_NOT_FOUND }>,
    pub branch: String,
    pub repository: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeBranchRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::BRANCH_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#where: Option<String>,
    pub why: ErrorCodeBranchRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeBranchRefusedWhy / Unknown {
        NoClone = "no_clone",
        BadName = "bad_name",
        NotConnected = "not_connected",
        Unreachable = "unreachable",
        BranchesUnread = "branches_unread",
        Unread = "unread",
        NotTaken = "not_taken",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeCantMerge {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CANT_MERGE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    pub detail: String,
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    pub why: ErrorCodeCantMergeWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeCantMergeWhy / Unknown {
        PullRequest = "pull_request",
        Settled = "settled",
        Changed = "changed",
        Conflicts = "conflicts",
        Resolving = "resolving",
        Busy = "busy",
        Submodule = "submodule",
        Unreadable = "unreadable",
        Untracked = "untracked",
        Moved = "moved",
        Missing = "missing",
        Nothing = "nothing",
        Astray = "astray",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeChangeRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CHANGE_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub why: ErrorCodeChangeRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeChangeRefusedWhy / Unknown {
        QueueHeld = "queue_held",
        TaskGone = "task_gone",
        MergeLine = "merge_line",
        Unnamed = "unnamed",
        NoWorktree = "no_worktree",
        NoRepository = "no_repository",
        NameTaken = "name_taken",
        NothingBelow = "nothing_below",
        NothingWaited = "nothing_waited",
        StacksAndWaits = "stacks_and_waits",
        BranchTaken = "branch_taken",
        WorkerRepositories = "worker_repositories",
        ReviewStays = "review_stays",
        ReviewFromPullRequest = "review_from_pull_request",
        NoReviewerModel = "no_reviewer_model",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeChangedSinceSeen {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CHANGED_SINCE_SEEN }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<ErrorCodeChangedSinceSeenWhat>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeChangedSinceSeenWhat / Unknown {
        Branch = "branch",
        Folder = "folder",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeChangesClosed {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CHANGES_CLOSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ErrorCodeChangesClosedState>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeChangesClosedState / Unknown {
        Applied = "applied",
        Discarded = "discarded",
        Applying = "applying",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeCliElsewhere {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CLI_ELSEWHERE }>,
    pub address: String,
    pub tool: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeCliSignedOut {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CLI_SIGNED_OUT }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeCliUnanswered {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CLI_UNANSWERED }>,
    pub tool: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeCloneRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CLONE_REFUSED }>,
    pub host: String,
    pub remote: String,
    pub why: ErrorCodeCloneRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeCloneRefusedWhy / Unknown {
        Sso = "sso",
        NotFound = "not_found",
        Unreachable = "unreachable",
        Failed = "failed",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeCloudRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CLOUD_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    pub why: ErrorCodeCloudRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeCloudRefusedWhy / Unknown {
        Unreachable = "unreachable",
        SignedOut = "signed_out",
        NameMalformed = "name_malformed",
        HandleMalformed = "handle_malformed",
        HandleTaken = "handle_taken",
        PictureUnreadable = "picture_unreadable",
        PictureTooLarge = "picture_too_large",
        Confirm = "confirm",
        SignInAgain = "sign_in_again",
        SoleOwner = "sole_owner",
        Gone = "gone",
        AnotherAccount = "another_account",
        Refused = "refused",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeCommandIdReused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::COMMAND_ID_REUSED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeCommandRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::COMMAND_REFUSED }>,
    pub why: ErrorCodeCommandRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeCommandRefusedWhy / Unknown {
        OutcomeUnknown = "outcome_unknown",
        Unrecorded = "unrecorded",
        BadId = "bad_id",
        Unencodable = "unencodable",
        IdReused = "id_reused",
        TooMany = "too_many",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeConnectionClosed {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CONNECTION_CLOSED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeConnectionRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CONNECTION_REFUSED }>,
    pub why: ErrorCodeConnectionRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeConnectionRefusedWhy / Unknown {
        Refused = "refused",
        NoSocket = "no_socket",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeConnectorFailed {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CONNECTOR_FAILED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    pub service: String,
    pub why: ErrorCodeConnectorFailedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeConnectorFailedWhy / Unknown {
        Unauthorized = "unauthorized",
        Forbidden = "forbidden",
        NotFound = "not_found",
        RateLimited = "rate_limited",
        Unreachable = "unreachable",
        Rejected = "rejected",
        InvalidResponse = "invalid_response",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeCoordinatorUnavailable {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::COORDINATOR_UNAVAILABLE }>,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeDatabaseInUse {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DATABASE_IN_USE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeDeviceRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DEVICE_REFUSED }>,
    pub why: ErrorCodeDeviceRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeDeviceRefusedWhy / Unknown {
        Unauthenticated = "unauthenticated",
        ConnectionUnauthenticated = "connection_unauthenticated",
        Revoked = "revoked",
        KeyTaken = "key_taken",
        TooMany = "too_many",
        NotFound = "not_found",
        NotAConnection = "not_a_connection",
        Unreadable = "unreadable",
        BadRequest = "bad_request",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeDiskFull {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DISK_FULL }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeDocumentRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DOCUMENT_REFUSED }>,
    pub why: ErrorCodeDocumentRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeDocumentRefusedWhy / Unknown {
        NotMarkdown = "not_markdown",
        Outside = "outside",
        TooLarge = "too_large",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeDraftChanged {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DRAFT_CHANGED }>,
    pub what: ErrorCodeDraftChangedWhat,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeDraftChangedWhat / Unknown {
        Review = "review",
        Issue = "issue",
        Automation = "automation",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeDraftClosed {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DRAFT_CLOSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ErrorCodeDraftClosedState>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeDraftClosedState / Unknown {
        Filed = "filed",
        Discarded = "discarded",
        Filing = "filing",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeDraftUntitled {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DRAFT_UNTITLED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeFileRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::FILE_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub why: ErrorCodeFileRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeFileRefusedWhy / Unknown {
        TooLarge = "too_large",
        TooManyFiles = "too_many_files",
        TooMany = "too_many",
        TooMuch = "too_much",
        Unreadable = "unreadable",
        Missing = "missing",
        Nowhere = "nowhere",
        Gone = "gone",
        InWay = "in_way",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeFolderRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::FOLDER_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<Float>,
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#in: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    pub why: ErrorCodeFolderRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeFolderRefusedWhy / Unknown {
        Unreadable = "unreadable",
        TooWide = "too_wide",
        TooMany = "too_many",
        BrokenRepository = "broken_repository",
        RepositoriesInside = "repositories_inside",
        Taken = "taken",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeFolderSnapshotRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::FOLDER_SNAPSHOT_REFUSED }>,
    pub why: ErrorCodeFolderSnapshotRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeFolderSnapshotRefusedWhy / Unknown {
        Downloading = "downloading",
        Unavailable = "unavailable",
        Unstaged = "unstaged",
        Moved = "moved",
        Unverified = "unverified",
        Behind = "behind",
        WorkerSaid = "worker_said",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeForbidden {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::FORBIDDEN }>,
    pub why: ErrorCodeForbiddenWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeForbiddenWhy / Unknown {
        Admin = "admin",
        Goals = "goals",
        Network = "network",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeGitFailed {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::GIT_FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeGitMissing {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::GIT_MISSING }>,
    pub on: ErrorCodeGitMissingOn,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeGitMissingOn / Unknown {
        Macos = "macos",
        Windows = "windows",
        Linux = "linux",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeGoalRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::GOAL_REFUSED }>,
    pub why: ErrorCodeGoalRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeGoalRefusedWhy / Unknown {
        NotTask = "not_task",
        Length = "length",
        Closed = "closed",
        Attachments = "attachments",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeImageRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::IMAGE_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub why: ErrorCodeImageRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeImageRefusedWhy / Unknown {
        Unsupported = "unsupported",
        TooLarge = "too_large",
        TooMany = "too_many",
        Missing = "missing",
        Unkept = "unkept",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeInstructionsRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::INSTRUCTIONS_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<i64>,
    pub why: ErrorCodeInstructionsRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeInstructionsRefusedWhy / Unknown {
        Long = "long",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeLaunchRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::LAUNCH_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runnable: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<bool>,
    pub why: ErrorCodeLaunchRefusedWhy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeLaunchRefusedWhy / Unknown {
        NoRepositoryNamed = "no_repository_named",
        BranchInWorktree = "branch_in_worktree",
        Aside = "aside",
        ProjectNotHere = "project_not_here",
        TaskNotHere = "task_not_here",
        RunnableGone = "runnable_gone",
        RepositoryNotHere = "repository_not_here",
        TaskRepositoryNotHere = "task_repository_not_here",
        NoWayToRun = "no_way_to_run",
        WorkerOld = "worker_old",
        WorkerRefused = "worker_refused",
        WorkerTaken = "worker_taken",
        WorkerSaid = "worker_said",
        ProjectRemoved = "project_removed",
        OtherRepository = "other_repository",
        Unfetched = "unfetched",
        NoneToKeep = "none_to_keep",
        WhichRepository = "which_repository",
        NoneToRunIn = "none_to_run_in",
        WhichRepositoryIn = "which_repository_in",
        PreviewStopped = "preview_stopped",
        PreviewUnreached = "preview_unreached",
        WorkerNoTask = "worker_no_task",
        NoWorktreeForWorker = "no_worktree_for_worker",
        WorkerNoTerminals = "worker_no_terminals",
        ProjectOffComputer = "project_off_computer",
        TaskOffComputer = "task_off_computer",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeMergeReviewRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::MERGE_REVIEW_REFUSED }>,
    pub why: ErrorCodeMergeReviewRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeMergeReviewRefusedWhy / Unknown {
        NoneWaiting = "none_waiting",
        NoLead = "no_lead",
        TaskGone = "task_gone",
        NoReviewer = "no_reviewer",
        SavedWaiting = "saved_waiting",
        Merged = "merged",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeNoChangeToOpen {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NO_CHANGE_TO_OPEN }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<String>>,
    pub why: ErrorCodeNoChangeToOpenWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeNoChangeToOpenWhy / Unknown {
        Working = "working",
        Settled = "settled",
        Opened = "opened",
        Nothing = "nothing",
        Uncommitted = "uncommitted",
        Conflicts = "conflicts",
        Elsewhere = "elsewhere",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNoRoom {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NO_ROOM }>,
    pub free: Float,
    pub needed: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNoSession {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NO_SESSION }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNotARepository {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOT_A_REPOSITORY }>,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNotAnIssue {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOT_AN_ISSUE }>,
    pub what: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNotConnected {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOT_CONNECTED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNotFound {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOT_FOUND }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<ErrorCodeNotFoundWhat>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeNotFoundWhat / Unknown {
        Project = "project",
        Task = "task",
        Worktree = "worktree",
        Message = "message",
        Plan = "plan",
        Automation = "automation",
        Call = "call",
        Agent = "agent",
        Folder = "folder",
        Account = "account",
        Repository = "repository",
        Output = "output",
        Document = "document",
        File = "file",
        Note = "note",
        Preset = "preset",
        Helper = "helper",
        Change = "change",
        Remote = "remote",
        OfferedModel = "offered_model",
        Worker = "worker",
        ProjectHere = "project_here",
        WorkerFile = "worker_file",
        TaskFile = "task_file",
        Terminal = "terminal",
        Picture = "picture",
        Snapshot = "snapshot",
        Preview = "preview",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNotHeld {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOT_HELD }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeNotInWorkspace {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOT_IN_WORKSPACE }>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    pub why: ErrorCodeNotInWorkspaceWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeNotInWorkspaceWhy / Unknown {
        Unsent = "unsent",
        Kept = "kept",
        Old = "old",
        SignIn = "sign_in",
        Push = "push",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeNoteRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOTE_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<i64>,
    pub why: ErrorCodeNoteRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeNoteRefusedWhy / Unknown {
        Empty = "empty",
        Long = "long",
        Full = "full",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNothingToClear {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOTHING_TO_CLEAR }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeNothingToWaitFor {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOTHING_TO_WAIT_FOR }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeOpenElsewhere {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::OPEN_ELSEWHERE }>,
    pub agent: ErrorCodeOpenElsewhereAgent,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeOpenElsewhereAgent / Unknown {
        ClaudeCode = "claude_code",
        Codex = "codex",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeOptionUnavailable {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::OPTION_UNAVAILABLE }>,
    pub value: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeOtherAccount {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::OTHER_ACCOUNT }>,
    pub expected: String,
    pub login: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeOutwardUncertain {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::OUTWARD_UNCERTAIN }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
