// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, SyncSinceKind to WorkspaceFolders.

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
