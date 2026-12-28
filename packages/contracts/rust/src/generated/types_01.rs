// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, BoardTaskIssues to ConnectGuide.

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

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BoardTaskIssues {
    pub changes: i64,
    pub drafts: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardTaskLatest {
    pub at: String,
    pub by: BoardTaskLatestBy,
    pub said: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `BoardTask`, as the wire has it.
    pub enum BoardTaskLatestBy {
        Person = "person",
        Lead = "lead",
    }
}

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BoardTaskPlan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branches: Option<Vec<String>>,
    #[serde(rename = "defaultBranch", default, skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
    pub end: Option<TaskEnd>,
    pub id: String,
    #[serde(rename = "localTaken", default, skip_serializing_if = "Option::is_none")]
    pub local_taken: Option<OtherTask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    pub reason: Option<String>,
    #[serde(rename = "repositoryId", default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<String>,
    #[serde(rename = "reviewAfterMerge", default, skip_serializing_if = "Option::is_none")]
    pub review_after_merge: Option<bool>,
    #[serde(rename = "reviewerNote", default, skip_serializing_if = "Option::is_none")]
    pub reviewer_note: Option<String>,
    #[serde(rename = "runsOn", default, skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<String>,
    #[serde(rename = "runsOnChosenAt", default, skip_serializing_if = "Option::is_none")]
    pub runs_on_chosen_at: Option<Float>,
    #[serde(rename = "startsAfter", default, skip_serializing_if = "Option::is_none")]
    pub starts_after: Option<Float>,
    #[serde(rename = "startsAt")]
    pub starts_at: Option<String>,
    pub steps: Vec<PlanStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toward: Option<String>,
    #[serde(rename = "workerRequirements", default, skip_serializing_if = "Option::is_none")]
    pub worker_requirements: Option<WorkerPlanRequirements>,
    #[serde(rename = "worksIn", default, skip_serializing_if = "Option::is_none")]
    pub works_in: Option<WorksIn>,
    #[serde(rename = "worksInWhy", default, skip_serializing_if = "Option::is_none")]
    pub works_in_why: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardTaskPresetOffer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<BoardTaskPresetOfferKept>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<BoardTaskPresetOfferNear>,
    pub parts: PresetParts,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BoardTaskPresetOfferKept {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BoardTaskPresetOfferNear {
    pub differs: String,
    pub preset: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `BoardTask`, as the wire has it.
    pub enum BoardTaskReviewerChange {
        Now = "now",
        NextRound = "next_round",
        NextShip = "next_ship",
    }
}

literals! {
    /// Part of `BoardTask`, as the wire has it.
    pub enum BoardTaskSettingUp {
        Install = "install",
        Kept = "kept",
    }
}

literals! {
    /// Part of `BoardTask`, as the wire has it.
    pub enum BoardTaskShipAt {
        Ready = "ready",
        Merge = "merge",
    }
}

/// What `BringIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BringInPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub conversations: Vec<String>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub setups: Vec<String>,
    pub steps: Vec<PlanStep>,
    pub worktrees: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for BringInPayload {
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

/// The contract's `BroughtIn`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BroughtIn {
    pub asides: Vec<String>,
    pub failed: Vec<BroughtInFailedItem>,
    pub histories: Float,
    pub setups: Float,
    pub tasks: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `BroughtIn`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BroughtInFailedItem {
    pub key: String,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `CancelAccountSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CancelAccountSignInPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "flowId")]
    pub flow_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CancelAccountSignInPayload {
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

/// What `CancelCloudDeletion` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CancelCloudDeletionPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CancelCloudDeletionPayload {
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

/// What `CancelCloudSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CancelCloudSignInPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "flowId")]
    pub flow_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CancelCloudSignInPayload {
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

/// What `CancelSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CancelSignInPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "flowId")]
    pub flow_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CancelSignInPayload {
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

/// What `CancelWorkerUpdate` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CancelWorkerUpdatePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "workerId")]
    pub worker_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CancelWorkerUpdatePayload {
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

tagged_union! {
    /// The contract's `CanvasAnchor`. Told apart by `kind`.
    pub enum CanvasAnchor by "kind", closed {
        Whole(CanvasAnchorWhole) = "whole",
        Passage(CanvasAnchorPassage) = "passage",
        Area(CanvasAnchorArea) = "area",
        Element(CanvasAnchorElement) = "element",
    }
}

impl Validate for CanvasAnchor {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `CanvasAnchor`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CanvasAnchorArea {
    pub height: Float,
    pub kind: Lit<{ lit::AREA }>,
    pub width: Float,
    pub x: Float,
    pub y: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CanvasAnchorArea {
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

/// Part of `CanvasAnchor`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CanvasAnchorElement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
    pub kind: Lit<{ lit::ELEMENT }>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    pub selector: String,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CanvasAnchorElement {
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

/// Part of `CanvasAnchor`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CanvasAnchorPassage {
    pub heading: Option<String>,
    pub kind: Lit<{ lit::PASSAGE }>,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CanvasAnchorPassage {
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

/// Part of `CanvasAnchor`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CanvasAnchorWhole {
    pub kind: Lit<{ lit::WHOLE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CanvasAnchorWhole {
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

/// The contract's `CanvasBy`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasBy {
    pub role: CanvasByRole,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    #[serde(rename = "taskTitle")]
    pub task_title: Option<String>,
    #[serde(rename = "threadId", default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `CanvasBy`, as the wire has it.
    pub enum CanvasByRole {
        Lead = "lead",
        Coordinator = "coordinator",
        Chat = "chat",
    }
}

/// The contract's `CanvasCommentFacts`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasCommentFacts {
    pub anchor: CanvasAnchor,
    pub at: String,
    pub body: String,
    pub id: String,
    pub resolved: Option<CanvasCommentFactsResolved>,
    pub version: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CanvasCommentFacts`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CanvasCommentFactsResolved {
    pub at: String,
    #[serde(rename = "byVersion")]
    pub by_version: Option<Float>,
    pub note: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CanvasDetail`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasDetail {
    pub comments: Vec<CanvasCommentFacts>,
    pub summary: CanvasSummary,
    pub versions: Vec<CanvasVersionFacts>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CanvasItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: CanvasItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::CANVAS }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CanvasItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasItemContent {
    pub action: CanvasItemContentAction,
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    #[serde(rename = "canvasKind")]
    pub canvas_kind: CanvasKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    pub name: String,
    pub note: Option<String>,
    pub open: bool,
    pub title: String,
    pub version: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `CanvasItem`, as the wire has it.
    pub enum CanvasItemContentAction {
        Published = "published",
        Opened = "opened",
    }
}

literals! {
    /// The contract's `CanvasKind`.
    pub enum CanvasKind {
        Markdown = "markdown",
        Mermaid = "mermaid",
        Svg = "svg",
        Picture = "picture",
        Html = "html",
        Boards = "boards",
    }
}

/// The contract's `CanvasSaved`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasSaved {
    pub commit: Option<String>,
    pub follow: bool,
    pub how: ArtifactsHow,
    pub path: String,
    pub problem: Option<String>,
    #[serde(rename = "pullRequest")]
    pub pull_request: Option<CanvasSavedPullRequest>,
    pub repository: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    pub state: CanvasSavedState,
    pub version: Option<Float>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CanvasSaved`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CanvasSavedPullRequest {
    pub number: Float,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `CanvasSaved`, as the wire has it.
    pub enum CanvasSavedState {
        Saving = "saving",
        Saved = "saved",
        Failed = "failed",
    }
}

/// The contract's `CanvasSummary`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasSummary {
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<ArtifactChat>,
    pub group: Option<String>,
    pub id: String,
    pub latest: CanvasVersionFacts,
    pub name: String,
    #[serde(rename = "openComments")]
    pub open_comments: Float,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<CanvasSaved>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<Float>,
    pub versions: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CanvasText`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CanvasText {
    pub bytes: Float,
    pub path: String,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CanvasVersionFacts`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CanvasVersionFacts {
    pub at: String,
    pub base: Option<Float>,
    pub by: CanvasBy,
    pub bytes: Float,
    pub entry: String,
    #[serde(rename = "entrySha256")]
    pub entry_sha256: String,
    pub files: Float,
    pub kind: CanvasKind,
    pub manifest: String,
    pub note: Option<String>,
    pub number: Float,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CardIssue`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardIssue {
    #[serde(rename = "connectionId", default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub key: String,
    pub product: Product,
    pub title: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CardObject`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CardObject {
    pub at: Cursor,
    pub calls: Vec<HeardBoardCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<CardObjectHere>,
    pub id: String,
    pub kind: Lit<{ lit::CARD }>,
    #[serde(rename = "onHome")]
    pub on_home: bool,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub settled: bool,
    pub task: Option<BoardTask>,
    #[serde(rename = "turnsAt")]
    pub turns_at: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CardObject`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CardObjectHere {
    #[serde(rename = "deviceId")]
    pub device_id: String,
    #[serde(rename = "localTaken")]
    pub local_taken: Option<CardObjectHereLocalTaken>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CardObject`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CardObjectHereLocalTaken {
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ChangeAutomation` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeAutomationPayload {
    #[serde(rename = "automationId")]
    pub automation_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub definition: AutomationDefinition,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ChangeAutomationPayload {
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

/// What `ChangeCloudProfile` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeCloudProfilePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ChangeCloudProfilePayload {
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

/// What `ChangeIssueDraft` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeIssueDraftPayload {
    pub body: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "draftId")]
    pub draft_id: String,
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub priority: Option<Option<IssuePriority>>,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ChangeIssueDraftPayload {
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

/// What `ChangePlan` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangePlanPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub end: Option<Option<TaskEnd>>,
    #[serde(rename = "planId")]
    pub plan_id: String,
    pub steps: Vec<PlanStep>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub toward: Option<Option<String>>,
    #[serde(rename = "worksIn", default, skip_serializing_if = "Option::is_none")]
    pub works_in: Option<WorksIn>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ChangePlanPayload {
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

/// What `ChangeReviewDraft` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeReviewDraftPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<ChangeReviewDraftPayloadComment>>,
    #[serde(rename = "draftId")]
    pub draft_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<ReviewVerdict>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ChangeReviewDraftPayload {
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

/// Part of `ChangeReviewDraftPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeReviewDraftPayloadComment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ChangeReviewDraftPayloadComment {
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

/// The contract's `ChangeSummary`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeSummary {
    pub additions: Option<Float>,
    #[serde(rename = "canBypassQueue", default, skip_serializing_if = "Option::is_none")]
    pub can_bypass_queue: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<ChangeSummaryChange>,
    #[serde(rename = "changedFiles")]
    pub changed_files: Option<Float>,
    pub checks: Option<ChecksSummary>,
    #[serde(rename = "checksWent", default, skip_serializing_if = "Option::is_none")]
    pub checks_went: Option<ChangeSummaryChecksWent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<bool>,
    pub deletions: Option<Float>,
    pub diverged: Option<ChangeSummaryDiverged>,
    pub draft: bool,
    pub head: Option<String>,
    pub listening: bool,
    #[serde(rename = "localHead")]
    pub local_head: Option<String>,
    #[serde(rename = "maintainerEdit", default, skip_serializing_if = "Option::is_none")]
    pub maintainer_edit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<Vec<MergeNeed>>,
    pub noun: String,
    pub number: Float,
    pub prefix: String,
    pub product: Product,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pushing: Option<ChangeSummaryPushing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<bool>,
    pub repository: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshots: Option<ScreenshotsOnChange>,
    pub short: String,
    pub slug: Option<String>,
    pub state: ChangeSummaryState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub title: String,
    pub unpushed: Float,
    pub url: String,
    #[serde(rename = "whenGreen", default, skip_serializing_if = "Option::is_none")]
    pub when_green: Option<ChangeSummaryWhenGreen>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ChangeSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeSummaryChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below: Option<String>,
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "waitsFor", default, skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ChangeSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeSummaryChecksWent {
    pub fixes: Float,
    pub pushes: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ChangeSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeSummaryDiverged {
    pub kind: ChangeSummaryDivergedKind,
    pub local: Float,
    #[serde(rename = "onPullRequest")]
    pub on_pull_request: Option<Float>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ChangeSummary`, as the wire has it.
    pub enum ChangeSummaryDivergedKind {
        Rewritten = "rewritten",
        Moved = "moved",
    }
}

/// Part of `ChangeSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeSummaryPushing {
    pub held: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ChangeSummary`, as the wire has it.
    pub enum ChangeSummaryState {
        Open = "open",
        Merged = "merged",
        Closed = "closed",
    }
}

/// Part of `ChangeSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeSummaryWhenGreen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub state: ChangeSummaryWhenGreenState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ChangeSummary`, as the wire has it.
    pub enum ChangeSummaryWhenGreenState {
        Waiting = "waiting",
        SentBack = "sent_back",
    }
}

literals! {
    /// The contract's `ChangeTarget`.
    pub enum ChangeTarget {
        Upstream = "upstream",
        Fork = "fork",
        UpstreamBranch = "upstream_branch",
    }
}

impl Validate for ChangeTarget {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `ChangeTeam` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeTeamPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub steps: Vec<PlanStep>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ChangeTeamPayload {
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

/// The contract's `ChangedFile`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub add: Float,
    pub binary: bool,
    pub del: Float,
    pub from: Option<String>,
    pub path: String,
    pub status: ChangedFileStatus,
    pub uncommitted: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ChangedFile`, as the wire has it.
    pub enum ChangedFileStatus {
        Added = "added",
        Modified = "modified",
        Deleted = "deleted",
        Renamed = "renamed",
    }
}

/// What `CheckAcpConnection` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckAcpConnectionPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CheckAcpConnectionPayload {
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

/// What `CheckConnection` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckConnectionPayload {
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CheckConnectionPayload {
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

/// The contract's `CheckLogShown`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckLogShown {
    pub log: Option<String>,
    pub missing: Option<String>,
    pub name: String,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `CheckServers` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckServersPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CheckServersPayload {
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

/// What `CheckSetup` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckSetupPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CheckSetupPayload {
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
    /// The contract's `CheckoutAnswer`.
    pub enum CheckoutAnswer {
        Wait = "wait",
        Worktree = "worktree",
        Switch = "switch",
        FromBranch = "from_branch",
    }
}

impl Validate for CheckoutAnswer {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `CheckoutAsk`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckoutAsk {
    pub base: String,
    pub branch: Option<String>,
    pub files: Vec<String>,
    pub holdup: CheckoutAskHoldup,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midway: Option<CheckoutMidway>,
    pub repository: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untracked: Option<CheckoutAskUntracked>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `CheckoutAsk`, as the wire has it.
    pub enum CheckoutAskHoldup {
        Changes = "changes",
        Branch = "branch",
    }
}

/// Part of `CheckoutAsk`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckoutAskUntracked {
    pub count: i64,
    pub folders: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// The contract's `CheckoutMidway`. A newer workspace may send others: `Unknown` holds one.
    pub enum CheckoutMidway / Unknown {
        Merge = "merge",
        Rebase = "rebase",
        CherryPick = "cherry-pick",
        Revert = "revert",
        Am = "am",
    }
}

tagged_union! {
    /// The contract's `CheckoutWait`. Told apart by `why`.
    pub enum CheckoutWait by "why", closed {
        Taken(CheckoutWaitTaken) = "taken",
        Changes(CheckoutWaitChanges) = "changes",
    }
}

/// Part of `CheckoutWait`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckoutWaitChanges {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midway: Option<CheckoutMidway>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrites: Option<Vec<String>>,
    pub repository: String,
    pub why: Lit<{ lit::CHANGES }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CheckoutWait`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckoutWaitTaken {
    pub by: OtherTask,
    pub why: Lit<{ lit::TAKEN }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ChecksSummary`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChecksSummary {
    pub failed: Float,
    pub failing: Vec<String>,
    pub list: Vec<ChecksSummaryListItem>,
    pub outcome: ChecksSummaryOutcome,
    pub passed: Float,
    pub running: Float,
    pub total: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ChecksSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChecksSummaryListItem {
    pub name: String,
    pub state: ChecksSummaryListItemState,
    pub summary: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ChecksSummary`, as the wire has it.
    pub enum ChecksSummaryListItemState {
        Queued = "queued",
        Running = "running",
        Passed = "passed",
        Failed = "failed",
        Skipped = "skipped",
        Cancelled = "cancelled",
        Neutral = "neutral",
    }
}

literals! {
    /// Part of `ChecksSummary`, as the wire has it.
    pub enum ChecksSummaryOutcome {
        None = "none",
        Running = "running",
        Passed = "passed",
        Failed = "failed",
    }
}

/// What `CleanUpFolders` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CleanUpFoldersPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CleanUpFoldersPayload {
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

/// What `ClearBackground` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ClearBackgroundPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ClearBackgroundPayload {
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

/// What `ClearLaunch` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ClearLaunchPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ClearLaunchPayload {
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

/// What `ClearView` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ClearViewPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ClearViewPayload {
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

/// The contract's `CliSignIn`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CliSignIn {
    pub account: String,
    pub product: Product,
    pub scopes: Option<Vec<String>>,
    pub tool: CliSignInTool,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `CliSignIn`, as the wire has it.
    pub enum CliSignInTool {
        Gh = "gh",
        Glab = "glab",
    }
}

/// The contract's `ClientDeviceId`.
pub type ClientDeviceId = String;

/// The contract's `ClientIdentity`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClientIdentity {
    #[serde(rename = "actorId")]
    pub actor_id: PersonId,
    #[serde(rename = "deviceId")]
    pub device_id: ClientDeviceId,
    pub role: ClientRole,
    #[serde(rename = "workspaceId")]
    pub workspace_id: WorkspaceId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ClientName`.
pub type ClientName = String;

/// The contract's `ClientPage`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ClientPage {
    pub clients: Vec<RegisteredClient>,
    pub next: Option<ClientDeviceId>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ClientPublicKey`.
pub type ClientPublicKey = String;

literals! {
    /// The contract's `ClientRole`.
    pub enum ClientRole {
        Window = "window",
        PairedDevice = "paired_device",
        Socket = "socket",
        Internal = "internal",
    }
}

/// What `CloneRepository` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CloneRepositoryPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub from: CloneRepositoryPayloadFrom,
    pub grant: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CloneRepositoryPayload {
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

untagged_union! {
    /// Part of `CloneRepositoryPayload`, as the wire has it.
    pub enum CloneRepositoryPayloadFrom {
        ConnectionId(CloneRepositoryPayloadFromConnectionId),
        Url(CloneRepositoryPayloadFromUrl),
    }
}

impl Validate for CloneRepositoryPayloadFrom {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `CloneRepositoryPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloneRepositoryPayloadFromConnectionId {
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    pub path: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CloneRepositoryPayloadFromConnectionId {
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

/// Part of `CloneRepositoryPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloneRepositoryPayloadFromUrl {
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CloneRepositoryPayloadFromUrl {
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

/// The contract's `ClonedRepository`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ClonedRepository {
    pub grant: String,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `CloseLaunchPreviewSocket` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloseLaunchPreviewSocketPayload {
    pub socket: WorkerPreviewSocketId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CloseLaunchPreviewSocketPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("socket", || {
            let value = &self.socket;
            check::pattern(value, &patterns::PATTERN_1)?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `ClosePullRequest` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ClosePullRequestPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "deleteBranch")]
    pub delete_branch: bool,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ClosePullRequestPayload {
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

/// What `ClosePullRequest` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ClosePullRequestSuccess {
    pub branch: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `CloseTerminal` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloseTerminalPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CloseTerminalPayload {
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

/// The contract's `CloudAccount`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudAccount {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<CloudEnded>,
    pub person: Option<CloudPerson>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CloudEnded`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CloudEnded {
    pub aside: bool,
    pub at: String,
    pub person: CloudPerson,
    pub why: CloudEndedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `CloudEnded`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum CloudEndedWhy / Unknown {
        Elsewhere = "elsewhere",
        RanOut = "ran_out",
    }
}

/// The contract's `CloudPasskey`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudPasskey {
    #[serde(rename = "addedAt")]
    pub added_at: String,
    pub id: String,
    #[serde(rename = "lastUsedAt", default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<String>,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CloudPerson`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudPerson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletion: Option<CloudPersonDeletion>,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CloudPerson`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudPersonDeletion {
    #[serde(rename = "dueAt")]
    pub due_at: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CloudPlace`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CloudPlace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    pub here: bool,
    pub id: String,
    #[serde(rename = "lastSeenAt")]
    pub last_seen_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<CloudSignInMethod>,
    #[serde(rename = "signedInAt")]
    pub signed_in_at: String,
    pub via: CloudPlaceVia,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `CloudPlace`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum CloudPlaceVia / Unknown {
        App = "app",
        Browser = "browser",
    }
}

literals! {
    /// The contract's `CloudProvider`.
    pub enum CloudProvider {
        Github = "github",
        Google = "google",
        Apple = "apple",
    }
}

impl Validate for CloudProvider {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

open_literals! {
    /// The contract's `CloudSignInMethod`. A newer workspace may send others: `Unknown` holds one.
    pub enum CloudSignInMethod / Unknown {
        Passkey = "passkey",
        EmailCode = "email_code",
        Github = "github",
        Google = "google",
        Apple = "apple",
    }
}

tagged_union! {
    /// The contract's `CloudSignInState`. Told apart by `state`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum CloudSignInState by "state", open Unknown {
        Starting(CloudSignInStateStarting) = "starting",
        Code(CloudSignInStateCode) = "code",
        Done(CloudSignInStateDone) = "done",
        Expired(CloudSignInStateExpired) = "expired",
        Stopped(CloudSignInStateStopped) = "stopped",
        Failed(CloudSignInStateFailed) = "failed",
    }
}

/// Part of `CloudSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudSignInStateCode {
    pub code: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: String,
    pub link: String,
    pub page: String,
    pub state: Lit<{ lit::CODE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CloudSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudSignInStateDone {
    pub person: CloudPerson,
    pub state: Lit<{ lit::DONE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CloudSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudSignInStateExpired {
    pub state: Lit<{ lit::EXPIRED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CloudSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudSignInStateFailed {
    pub message: String,
    pub state: Lit<{ lit::FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CloudSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudSignInStateStarting {
    pub state: Lit<{ lit::STARTING }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CloudSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudSignInStateStopped {
    pub state: Lit<{ lit::STOPPED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CloudSignInWays`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CloudSignInWays {
    #[serde(rename = "addPasskey")]
    pub add_passkey: String,
    pub email: Option<String>,
    pub passkeys: Vec<CloudPasskey>,
    pub providers: Vec<CloudSignInWaysProvider>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CloudSignInWays`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CloudSignInWaysProvider {
    #[serde(rename = "linkedAt")]
    pub linked_at: String,
    pub provider: CloudSignInWaysProviderProvider,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `CloudSignInWays`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum CloudSignInWaysProviderProvider / Unknown {
        Github = "github",
        Google = "google",
        Apple = "apple",
    }
}

/// The contract's `CodeFile`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodeFile {
    #[serde(rename = "byName")]
    pub by_name: bool,
    pub bytes: Float,
    pub changed: Option<CodeFileChanged>,
    pub content: CodeFileContent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<i64>,
    pub kind: Lit<{ lit::FILE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    pub lines: Float,
    pub name: String,
    pub path: String,
    pub since: Option<CodeFileSince>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CodeFile`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CodeFileChanged {
    pub add: Float,
    pub del: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `CodeFile`, as the wire has it.
    pub enum CodeFileContent {
        Text = "text",
        Binary = "binary",
        Large = "large",
    }
}

/// Part of `CodeFile`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CodeFileSince {
    pub commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub now: Option<Option<CodeFileSinceNow>>,
    pub said: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CodeFile`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CodeFileSinceNow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<i64>,
    pub line: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `CodeFound`. Told apart by `kind`.
    pub enum CodeFound by "kind", closed {
        CodeFile(CodeFile) = "file",
        Missing(CodeFoundMissing) = "missing",
        Several(CodeFoundSeveral) = "several",
    }
}

/// Part of `CodeFound`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CodeFoundMissing {
    pub kind: Lit<{ lit::MISSING }>,
    pub name: String,
    pub near: Vec<String>,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CodeFound`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CodeFoundSeveral {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<i64>,
    pub kind: Lit<{ lit::SEVERAL }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    pub name: String,
    pub paths: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CodePlace`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodePlace {
    pub kind: CodePlaceKind,
    pub repositories: Vec<CodePlaceRepository>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `CodePlace`, as the wire has it.
    pub enum CodePlaceKind {
        Task = "task",
        Default = "default",
    }
}

/// Part of `CodePlace`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CodePlaceRepository {
    pub branch: String,
    pub name: String,
    pub slug: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CodeText`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CodeText {
    pub cut: bool,
    pub from: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<CodeTextImage>,
    pub path: String,
    pub text: String,
    pub total: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `CodeText`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CodeTextImage {
    pub data: String,
    pub r#type: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

untagged_union! {
    /// The contract's `CollectionAsk`.
    pub enum CollectionAsk {
        Plain(CollectionAskPlain),
        Before(CollectionAskBefore),
        Since(CollectionAskSince),
    }
}

impl Validate for CollectionAsk {
    fn validate(&self) -> Result<(), Invalid> {
        match self {
            CollectionAsk::Plain(value) => {
        value.validate()?;
        Ok(())
    }
            CollectionAsk::Before(value) => {
        value.validate()?;
        Ok(())
    }
            CollectionAsk::Since(value) => {
        value.validate()?;
        Ok(())
    }
        }
    }
}

/// Part of `CollectionAsk`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CollectionAskBefore {
    pub before: CollectionPlace,
    pub key: CollectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Never>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CollectionAskBefore {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("before", || {
            let value = &self.before;
            check::max_items(value.len(), 4, "Expected a value with a length of at most 4")?;
            Ok(())
        })?;
        check::at("limit", || {
            let value = &self.limit;
            if let Some(item0) = value {
                check::between(*item0 as f64, 1.0, 200.0, "Expected a value between 1 and 200")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// Part of `CollectionAsk`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CollectionAskPlain {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Never>,
    pub key: CollectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Never>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CollectionAskPlain {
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
                check::between(*item0 as f64, 1.0, 200.0, "Expected a value between 1 and 200")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// Part of `CollectionAsk`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CollectionAskSince {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Never>,
    pub key: CollectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    pub since: CollectionSince,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CollectionAskSince {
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
                check::between(*item0 as f64, 1.0, 200.0, "Expected a value between 1 and 200")?;
            }
            Ok(())
        })?;
        check::at("since", || {
            let value = &self.since;
            value.validate()?;
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `CollectionChanges`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionChanges {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CHANGES_2 }>,
    pub log: Option<FeedLog>,
    pub members: Vec<FeedObject>,
    pub version: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `CollectionKey`. Told apart by `of`.
    pub enum CollectionKey by "of", closed {
        Items(CollectionKeyItems) = "items",
        Open(CollectionKeyOpen) = "open",
        Settled(CollectionKeySettled) = "settled",
        Projects(CollectionKeyProjects) = "projects",
    }
}

impl Validate for CollectionKey {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `CollectionKey`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionKeyItems {
    pub of: Lit<{ lit::ITEMS }>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CollectionKeyItems {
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

/// Part of `CollectionKey`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionKeyOpen {
    pub of: Lit<{ lit::OPEN }>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CollectionKeyOpen {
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

/// Part of `CollectionKey`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionKeyProjects {
    pub of: Lit<{ lit::PROJECTS }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CollectionKeyProjects {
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

/// Part of `CollectionKey`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionKeySettled {
    pub of: Lit<{ lit::SETTLED }>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CollectionKeySettled {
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

/// The contract's `CollectionNotFound`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionNotFound {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NOT_FOUND }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CollectionPlace`.
pub type CollectionPlace = Vec<CollectionPlaceItem>;

untagged_union! {
    /// Part of `CollectionPlace`, as the wire has it.
    pub enum CollectionPlaceItem {
        Text(String),
        Number(f64),
    }
}

impl Validate for CollectionPlaceItem {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `CollectionRange`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionRange {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::RANGE }>,
    pub from: Option<CollectionPlace>,
    pub log: Option<FeedLog>,
    pub members: Vec<FeedObject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restarted: Option<CollectionRangeRestarted>,
    pub version: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `CollectionRange`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum CollectionRangeRestarted / Unknown {
        Far = "far",
        Version = "version",
        Unfilled = "unfilled",
        Ahead = "ahead",
        Whole = "whole",
    }
}

tagged_union! {
    /// The contract's `CollectionRead`. Told apart by `_tag`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum CollectionRead by "_tag", open Unknown {
        CollectionRange(CollectionRange) = "Range",
        CollectionChanges(CollectionChanges) = "Changes",
        CollectionNotFound(CollectionNotFound) = "NotFound",
    }
}

/// The contract's `CollectionSince`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionSince {
    pub cursor: Cursor,
    pub version: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CollectionSince {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("cursor", || {
            let value = &self.cursor;
            check::between(*value as f64, 0.0, 9007199254740991.0, "Expected a value between 0 and 9007199254740991")?;
            Ok(())
        })?;
        check::at("version", || {
            let value = &self.version;
            if let Some(item0) = value {
                check::between(*item0 as f64, -9007199254740991.0, 9007199254740991.0, "Expected an integer")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `CollectionsRead`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CollectionsRead {
    pub collections: Vec<CollectionRead>,
    pub cursor: Cursor,
    pub positions: FeedPositions,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CommandId`.
pub type CommandId = String;

/// The contract's `CommandOutput`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CommandOutput {
    pub bytes: Float,
    pub dropped: Float,
    pub error: Option<String>,
    pub kept: bool,
    pub lines: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `CommandRule`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandRule {
    pub decision: CommandRuleDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#match: Option<AllowedByPatternMatch>,
    pub pattern: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CommandRule {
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
    /// Part of `CommandRule`, as the wire has it.
    pub enum CommandRuleDecision {
        Ask = "ask",
        Never = "never",
        Allow = "allow",
    }
}

impl Validate for CommandRuleDecision {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `CompactContext` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CompactContextPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for CompactContextPayload {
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

/// What `ConfirmApprover` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConfirmApproverPayload {
    #[serde(rename = "approverId")]
    pub approver_id: ApproverId,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ConfirmApproverPayload {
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

/// What `ConfirmCloudIdentity` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConfirmCloudIdentityPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ConfirmCloudIdentityPayload {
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

/// What `ConfirmCloudIdentity` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ConfirmCloudIdentitySuccess {
    pub page: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ConnectCli` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectCliPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "connectionId", default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub product: Product,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ConnectCliPayload {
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

/// The contract's `ConnectGuide`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectGuide {
    pub clis: Vec<CliSignIn>,
    pub email: Option<ConnectGuideEmail>,
    pub places: Vec<ConnectPlace>,
    pub service: Service,
    #[serde(rename = "tokenPages")]
    pub token_pages: Vec<ConnectGuideTokenPage>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
