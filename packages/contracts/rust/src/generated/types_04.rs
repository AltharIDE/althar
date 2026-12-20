// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, HeardAutomationView to MachineChats.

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

/// The contract's `HeardAutomationView`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardAutomationView {
    #[serde(rename = "allPaused")]
    pub all_paused: bool,
    pub definition: HeardAutomationDefinition,
    pub id: String,
    pub latest: Vec<AutomationRun>,
    pub name: String,
    #[serde(rename = "newPushes", default, skip_serializing_if = "Option::is_none")]
    pub new_pushes: Option<Flag<true>>,
    #[serde(rename = "nextAt")]
    pub next_at: Option<String>,
    #[serde(rename = "pauseReason")]
    pub pause_reason: Option<String>,
    #[serde(rename = "pausedBy")]
    pub paused_by: Option<HeardAutomationSummaryPausedBy>,
    #[serde(rename = "postsReviews")]
    pub posts_reviews: bool,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub prompt: String,
    #[serde(rename = "reviewRequested", default, skip_serializing_if = "Option::is_none")]
    pub review_requested: Option<Flag<true>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    pub runs: Vec<AutomationRun>,
    pub schedule: HeardSchedule,
    pub state: AutomationState,
    pub work: HeardAutomationSummaryWork,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// Part of `HeardBoardCall`, as the wire has it. Told apart by `kind`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardBoardCall by "kind", open Unknown {
        BoardCall(BoardCall) = "permission" | "stuck" | "question" | "checkout",
    }
}

tagged_union! {
    /// Part of `HeardConnectPlace`, as the wire has it. Told apart by `product`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardConnectPlace by "product", open Unknown {
        ConnectPlace(ConnectPlace) = "github" | "gitlab" | "bitbucket_cloud" | "bitbucket_dc" | "linear" | "jira_cloud" | "jira_dc" | "trello" | "clickup",
    }
}

tagged_union! {
    /// Part of `HeardConnectionSummary`, as the wire has it. Told apart by `product`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardConnectionSummary by "product", open Unknown {
        ConnectionSummary(ConnectionSummary) = "github" | "gitlab" | "bitbucket_cloud" | "bitbucket_dc" | "linear" | "jira_cloud" | "jira_dc" | "trello" | "clickup",
    }
}

tagged_union! {
    /// The contract's `HeardEvent`. Told apart by `_tag`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardEvent by "_tag", open Unknown {
        Changed(HeardEventChanged) = "Changed",
        Streaming(HeardEventStreaming) = "Streaming",
        SnapshotRequired(HeardEventSnapshotRequired) = "SnapshotRequired",
        Context(HeardEventContext) = "Context",
        Commands(HeardEventCommands) = "Commands",
        Background(HeardEventBackground) = "Background",
        Launches(HeardEventLaunches) = "Launches",
        Terminals(HeardEventTerminals) = "Terminals",
        PlanUsage(HeardEventPlanUsage) = "PlanUsage",
        CloudAccount(HeardEventCloudAccount) = "CloudAccount",
        Drafting(HeardEventDrafting) = "Drafting",
        Output(HeardEventOutput) = "Output",
        Presence(HeardEventPresence) = "Presence",
    }
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventBackground {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::BACKGROUND }>,
    pub background: Vec<BackgroundCommand>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventChanged {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CHANGED }>,
    #[serde(rename = "aggregateId")]
    pub aggregate_id: String,
    #[serde(rename = "aggregateType")]
    pub aggregate_type: String,
    pub checkpoint: FeedCheckpoint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<CommandId>,
    pub cursor: Cursor,
    pub log: FeedLog,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objects: Option<Vec<FeedObject>>,
    #[serde(rename = "projectId")]
    pub project_id: Option<String>,
    #[serde(rename = "renamedByAgent", default, skip_serializing_if = "Option::is_none")]
    pub renamed_by_agent: Option<bool>,
    #[serde(rename = "renamedTo", default, skip_serializing_if = "Option::is_none")]
    pub renamed_to: Option<String>,
    pub sequence: i64,
    #[serde(rename = "threadId")]
    pub thread_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventCloudAccount {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CLOUD_ACCOUNT }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventCommands {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::COMMANDS }>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventContext {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CONTEXT_2 }>,
    pub size: Float,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub used: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventDrafting {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::DRAFTING }>,
    pub drafts: Vec<Draft>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventLaunches {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::LAUNCHES }>,
    pub launches: Vec<Launch>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventOutput {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::OUTPUT }>,
    pub dropped: Float,
    #[serde(rename = "itemId")]
    pub item_id: String,
    pub text: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventPlanUsage {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::PLAN_USAGE }>,
    pub usage: PlanUsage,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventPresence {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::PRESENCE }>,
    #[serde(rename = "actorId")]
    pub actor_id: String,
    pub at: Option<PresencePlace>,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardEventSnapshotRequired {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::SNAPSHOT_REQUIRED }>,
    pub log: FeedLog,
    pub position: Option<FeedPosition>,
    pub why: HeardEventSnapshotRequiredWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `HeardEvent`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum HeardEventSnapshotRequiredWhy / Unknown {
        Moved = "moved",
        Elsewhere = "elsewhere",
        Mismatch = "mismatch",
        TooOld = "too_old",
        Unheld = "unheld",
    }
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardEventStreaming {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::STREAMING }>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "itemId")]
    pub item_id: String,
    pub kind: HeardEventStreamingKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
    pub sequence: i64,
    pub text: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `HeardEvent`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum HeardEventStreamingKind / Unknown {
        AgentMessage = "agent_message",
        AgentThought = "agent_thought",
    }
}

/// Part of `HeardEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardEventTerminals {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::TERMINALS }>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub terminals: Vec<ShownTerminal>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// Part of `HeardHomeCall`, as the wire has it. Told apart by `kind`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardHomeCall by "kind", open Unknown {
        HomeCall(HomeCall) = "permission" | "stuck" | "question" | "checkout",
    }
}

tagged_union! {
    /// The contract's `HeardLiveLaneEvent`. Told apart by `_tag`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardLiveLaneEvent by "_tag", open Unknown {
        Streaming(HeardEventStreaming) = "Streaming",
        Context(HeardEventContext) = "Context",
        Commands(HeardLiveLaneEventCommands) = "Commands",
        Background(HeardEventBackground) = "Background",
        Launches(HeardEventLaunches) = "Launches",
        Terminals(HeardEventTerminals) = "Terminals",
        PlanUsage(HeardLiveLaneEventPlanUsage) = "PlanUsage",
        CloudAccount(HeardLiveLaneEventCloudAccount) = "CloudAccount",
        Drafting(HeardEventDrafting) = "Drafting",
        Output(HeardEventOutput) = "Output",
        Presence(HeardEventPresence) = "Presence",
    }
}

/// Part of `HeardLiveLaneEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardLiveLaneEventCloudAccount {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::CLOUD_ACCOUNT }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardLiveLaneEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardLiveLaneEventCommands {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::COMMANDS }>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardLiveLaneEvent`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardLiveLaneEventPlanUsage {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::PLAN_USAGE }>,
    pub usage: PlanUsage,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// Part of `HeardProductOption`, as the wire has it. Told apart by `product`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardProductOption by "product", open Unknown {
        ProductOption(ProductOption) = "github" | "gitlab" | "bitbucket_cloud" | "bitbucket_dc" | "linear" | "jira_cloud" | "jira_dc" | "trello" | "clickup",
    }
}

tagged_union! {
    /// The contract's `HeardSchedule`. Told apart by `every`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardSchedule by "every", open Unknown {
        Week(HeardScheduleWeek) = "week",
        Hour(HeardScheduleHour) = "hour",
        PullRequestOpened(HeardSchedulePullRequestOpened) = "pullRequestOpened",
        ReviewRequested(HeardScheduleReviewRequested) = "reviewRequested",
        PullRequestPushed(HeardSchedulePullRequestPushed) = "pullRequestPushed",
        ChecksFailed(HeardScheduleChecksFailed) = "checksFailed",
        PullRequestConflicted(HeardSchedulePullRequestConflicted) = "pullRequestConflicted",
        PullRequestApproved(HeardSchedulePullRequestApproved) = "pullRequestApproved",
        ChangesRequested(HeardScheduleChangesRequested) = "changesRequested",
        PullRequestCommented(HeardSchedulePullRequestCommented) = "pullRequestCommented",
        Mentioned(HeardScheduleMentioned) = "mentioned",
        PullRequestMerged(HeardSchedulePullRequestMerged) = "pullRequestMerged",
        PullRequestClosed(HeardSchedulePullRequestClosed) = "pullRequestClosed",
        BranchPushed(HeardScheduleBranchPushed) = "branchPushed",
        BranchChecksFailed(HeardScheduleBranchChecksFailed) = "branchChecksFailed",
        IssueOpened(HeardScheduleIssueOpened) = "issueOpened",
        IssueAssigned(HeardScheduleIssueAssigned) = "issueAssigned",
        IssueLabeled(HeardScheduleIssueLabeled) = "issueLabeled",
    }
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleBranchChecksFailed {
    pub every: Lit<{ lit::BRANCH_CHECKS_FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleBranchPushed {
    pub every: Lit<{ lit::BRANCH_PUSHED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleChangesRequested {
    pub every: Lit<{ lit::CHANGES_REQUESTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleChecksFailed {
    pub every: Lit<{ lit::CHECKS_FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleHour {
    pub every: Lit<{ lit::HOUR }>,
    pub minute: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleIssueAssigned {
    pub every: Lit<{ lit::ISSUE_ASSIGNED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleIssueLabeled {
    pub every: Lit<{ lit::ISSUE_LABELED }>,
    pub label: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleIssueOpened {
    pub every: Lit<{ lit::ISSUE_OPENED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleMentioned {
    pub every: Lit<{ lit::MENTIONED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardSchedulePullRequestApproved {
    pub every: Lit<{ lit::PULL_REQUEST_APPROVED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardSchedulePullRequestClosed {
    pub every: Lit<{ lit::PULL_REQUEST_CLOSED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardSchedulePullRequestCommented {
    pub every: Lit<{ lit::PULL_REQUEST_COMMENTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardSchedulePullRequestConflicted {
    pub every: Lit<{ lit::PULL_REQUEST_CONFLICTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardSchedulePullRequestMerged {
    pub every: Lit<{ lit::PULL_REQUEST_MERGED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardSchedulePullRequestOpened {
    pub every: Lit<{ lit::PULL_REQUEST_OPENED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardSchedulePullRequestPushed {
    pub every: Lit<{ lit::PULL_REQUEST_PUSHED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleReviewRequested {
    pub every: Lit<{ lit::REVIEW_REQUESTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardSchedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardScheduleWeek {
    pub at: TimeOfDay,
    pub days: Vec<Weekday>,
    pub every: Lit<{ lit::WEEK }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for HeardScheduleWeek {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("days", || {
            let value = &self.days;
            check::min_items(value.len(), 1, "Expected a value with a length of at least 1")?;
            check::each(value, |item0| {
                check::one_of(*item0, &[1, 2, 3, 4, 5, 6, 7], "Expected 1 | 2 | 3 | 4 | 5 | 6 | 7")?;
                Ok(())
            })?;
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `HeldForConnection`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeldForConnection {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub failure: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<String>,
    pub next: Option<String>,
    pub offline: bool,
    pub service: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `HeldForExternal`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeldForExternal {
    pub deadline: String,
    pub error: Option<String>,
    #[serde(rename = "lastCheck")]
    pub last_check: Option<String>,
    #[serde(rename = "nextCheck")]
    pub next_check: String,
    pub reason: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `HeldForLimit`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeldForLimit {
    #[serde(rename = "accountId", default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<LimitChoice>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Float>,
    pub until: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<HeldForLimitWhy>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `HeldForLimit`, as the wire has it.
    pub enum HeldForLimitWhy {
        Waits = "waits",
        NothingFree = "nothing_free",
        Asked = "asked",
    }
}

/// The contract's `HeldForShip`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeldForShip {
    pub commits: Float,
    pub since: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `HoldDraft` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HoldDraftPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub key: String,
    #[serde(rename = "taskId", default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for HoldDraftPayload {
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

/// What `HoldPlan` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HoldPlanPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "planId")]
    pub plan_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for HoldPlanPayload {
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

/// The contract's `Holder`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Holder {
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub kept: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<HolderReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<HolderRole>,
    pub running: Vec<BackgroundCommand>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: Option<String>,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `Holder`, as the wire has it.
    pub enum HolderReason {
        Starting = "starting",
        Turn = "turn",
        Background = "background",
    }
}

literals! {
    /// Part of `Holder`, as the wire has it.
    pub enum HolderRole {
        Lead = "lead",
        Reviewer = "reviewer",
        Helper = "helper",
    }
}

/// The contract's `HomeCall`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeCall {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always: Option<AttentionRequestAlways>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout: Option<CheckoutAsk>,
    pub command: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<bool>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub irreversible: Option<Irreversible>,
    pub kind: AttentionRequestKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<AttentionRequestQuestion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached: Option<HomeCallReached>,
    pub reason: String,
    #[serde(rename = "setAside", default, skip_serializing_if = "Option::is_none")]
    pub set_aside: Option<bool>,
    pub stuck: Option<StuckStep>,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    #[serde(rename = "taskSlug")]
    pub task_slug: Option<String>,
    #[serde(rename = "taskTitle")]
    pub task_title: Option<String>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HomeCall`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HomeCallReached {
    pub at: String,
    pub device: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// Part of `HomeEvent`, as the wire has it. Told apart by `kind`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HomeEvent by "kind", open Unknown {
        Step(HomeEventStep) = "step",
        Dealt(HomeEventDealt) = "dealt",
        Answered(HomeEventAnswered) = "answered",
    }
}

/// Part of `HomeEventAnswered`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HomeEventAnswered {
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<HomeEventAnsweredBy>,
    pub count: Float,
    pub id: String,
    pub kind: Lit<{ lit::ANSWERED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `HomeEventAnsweredBy`, as the wire has it.
    pub enum HomeEventAnsweredBy {
        Rules = "rules",
        Coordinator = "coordinator",
    }
}

/// Part of `HomeEventDealt`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeEventDealt {
    pub about: HomeEventDealtAbout,
    pub at: String,
    pub description: Option<String>,
    pub id: String,
    pub kind: Lit<{ lit::DEALT }>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub task: HomeEventStepTask,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `HomeEventDealtAbout`, as the wire has it.
    pub enum HomeEventDealtAbout {
        Limit = "limit",
        Stall = "stall",
    }
}

/// Part of `HomeEventStep`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeEventStep {
    pub at: String,
    pub id: String,
    pub kind: Lit<{ lit::STEP }>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub result: HomeEventStepResult,
    pub task: HomeEventStepTask,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HomeEventStepResult`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeEventStepResult {
    #[serde(rename = "afterMerge", default, skip_serializing_if = "Option::is_none")]
    pub after_merge: Option<HomeEventStepResultAfterMerge>,
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub built: Option<String>,
    pub change: Option<ChangeSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descriptions: Option<BTreeMap<String, String>>,
    pub evidence: Vec<Evidence>,
    pub findings: Vec<Finding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gallery: Option<GalleryUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<Vec<ReviewInstructions>>,
    #[serde(rename = "keptViews", default, skip_serializing_if = "Option::is_none")]
    pub kept_views: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub round: Float,
    pub step: HomeEventStepResultStep,
    pub summary: String,
    pub unverified: Option<Vec<String>>,
    pub verdict: Option<HomeEventStepResultVerdict>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HomeEventStepResultAfterMerge`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HomeEventStepResultAfterMerge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<bool>,
    pub url: String,
    pub words: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `HomeEventStepResultStep`, as the wire has it.
    pub enum HomeEventStepResultStep {
        Implement = "implement",
        Review = "review",
        Settle = "settle",
        Publish = "publish",
    }
}

literals! {
    /// Part of `HomeEventStepResultVerdict`, as the wire has it.
    pub enum HomeEventStepResultVerdict {
        Pass = "pass",
        ChangesRequested = "changes_requested",
    }
}

/// Part of `HomeEventStepTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HomeEventStepTask {
    pub id: String,
    pub slug: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `HomeSnapshot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HomeSnapshot {
    pub calls: Vec<HeardHomeCall>,
    pub cursor: Cursor,
    pub events: Vec<HomeEvent>,
    pub looked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions: Option<FeedPositions>,
    pub projects: Vec<ProjectSummary>,
    pub since: String,
    pub tasks: Vec<HomeTask>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `HomeTask`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeTask {
    #[serde(rename = "afterMerge", default, skip_serializing_if = "Option::is_none")]
    pub after_merge: Option<AfterMergeReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<HomeTaskArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<FromAutomation>,
    pub branch: Option<String>,
    pub change: Option<ChangeSummary>,
    #[serde(rename = "changeCount", default, skip_serializing_if = "Option::is_none")]
    pub change_count: Option<i64>,
    #[serde(rename = "changeMarks", default, skip_serializing_if = "Option::is_none")]
    pub change_marks: Option<Vec<HomeTaskChangeMark>>,
    pub changed: Option<BoardTaskChanged>,
    #[serde(rename = "checksBack", default, skip_serializing_if = "Option::is_none")]
    pub checks_back: Option<String>,
    #[serde(rename = "conflictUnchecked", default, skip_serializing_if = "Option::is_none")]
    pub conflict_unchecked: Option<String>,
    #[serde(rename = "conflictUnsent", default, skip_serializing_if = "Option::is_none")]
    pub conflict_unsent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<bool>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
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
    pub here: Vec<TaskRepositoryHere>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holdable: Option<bool>,
    #[serde(rename = "inLine", default, skip_serializing_if = "Option::is_none")]
    pub in_line: Option<bool>,
    pub issue: Option<CardIssue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<HomeTaskIssues>,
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
    #[serde(rename = "projectId")]
    pub project_id: String,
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
    #[serde(rename = "settledAt")]
    pub settled_at: Option<String>,
    #[serde(rename = "shipAt", default, skip_serializing_if = "Option::is_none")]
    pub ship_at: Option<BoardTaskShipAt>,
    pub slug: String,
    #[serde(rename = "startedAt")]
    pub started_at: Option<String>,
    #[serde(rename = "startedBy", default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<LinkedTask>,
    pub state: String,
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

/// Part of `HomeTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HomeTaskArtifact {
    #[serde(rename = "canvasId")]
    pub canvas_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HomeTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeTaskChangeMark {
    pub name: String,
    pub stands: BoardTaskChangeMarkStands,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HomeTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HomeTaskIssues {
    pub changes: i64,
    pub drafts: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `HostReach`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HostReach {
    pub limited: Option<HostReachLimited>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HostReach`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostReachLimited {
    pub by: HostReachLimitedBy,
    pub owner: Option<String>,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `HostReach`, as the wire has it.
    pub enum HostReachLimitedBy {
        Token = "token",
        App = "app",
    }
}

/// The contract's `HostRepository`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HostRepository {
    pub archived: bool,
    pub description: Option<String>,
    pub path: Vec<String>,
    pub private: bool,
    #[serde(rename = "pushedAt")]
    pub pushed_at: Option<String>,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `InstallAgent` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct InstallAgentPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for InstallAgentPayload {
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

/// The contract's `InstalledSkill`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstalledSkill {
    pub active: bool,
    #[serde(rename = "canRollBack")]
    pub can_roll_back: bool,
    pub description: Option<String>,
    pub id: String,
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub r#ref: Option<String>,
    pub repo: Option<String>,
    pub review: InstalledSkillReview,
    pub sha: Option<String>,
    pub source: SkillSource,
    pub subpath: Option<String>,
    #[serde(rename = "treeHash")]
    pub tree_hash: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `InstalledSkill`, as the wire has it.
    pub enum InstalledSkillReview {
        NotReviewed = "not-reviewed",
        Reviewed = "reviewed",
    }
}

/// The contract's `Instructions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Instructions {
    pub body: String,
    #[serde(rename = "changedAt")]
    pub changed_at: Option<String>,
    pub scope: InstructionsScope,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// The contract's `InstructionsScope`. A newer workspace may send others: `Unknown` holds one.
    pub enum InstructionsScope / Unknown {
        Everywhere = "everywhere",
        Project = "project",
    }
}

/// What `Interrupt` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct InterruptPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for InterruptPayload {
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

/// The contract's `Irreversible`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Irreversible {
    pub done: String,
    pub kind: IrreversibleKind,
    pub stays: String,
    pub through: IrreversibleThrough,
    pub verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `IrreversibleKind`.
    pub enum IrreversibleKind {
        History = "history",
        Publish = "publish",
        Speak = "speak",
        Secrets = "secrets",
    }
}

untagged_union! {
    /// The contract's `IrreversibleThrough`.
    pub enum IrreversibleThrough {
        Server(IrreversibleThroughServer),
        Command(IrreversibleThroughCommand),
    }
}

/// Part of `Irreversible`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct IrreversibleThroughCommand {
    pub command: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Irreversible`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct IrreversibleThroughServer {
    pub server: String,
    pub tool: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `IssueChangeLine`. Told apart by `field`.
    pub enum IssueChangeLine by "field", closed {
        Status(IssueChangeLineStatus) = "status" | "close" | "priority" | "assignee" | "project" | "milestone" | "cycle" | "parent" | "estimate" | "type" | "components" | "due" | "title" | "description" | "comment" | "link",
        Labels(IssueChangeLineLabels) = "labels" | "assignees",
    }
}

/// Part of `IssueChangeLine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueChangeLineLabels {
    pub add: Vec<String>,
    pub field: IssueChangeLineLabelsField,
    pub remove: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `IssueChangeLine`, as the wire has it.
    pub enum IssueChangeLineLabelsField {
        Labels = "labels",
        Assignees = "assignees",
    }
}

/// Part of `IssueChangeLine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueChangeLineStatus {
    pub field: IssueChangeLineStatusField,
    pub to: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `IssueChangeLine`, as the wire has it.
    pub enum IssueChangeLineStatusField {
        Status = "status",
        Close = "close",
        Priority = "priority",
        Assignee = "assignee",
        Project = "project",
        Milestone = "milestone",
        Cycle = "cycle",
        Parent = "parent",
        Estimate = "estimate",
        Type = "type",
        Components = "components",
        Due = "due",
        Title = "title",
        Description = "description",
        Comment = "comment",
        Link = "link",
    }
}

literals! {
    /// The contract's `IssueChangeState`.
    pub enum IssueChangeState {
        Pending = "pending",
        Applying = "applying",
        Applied = "applied",
        Failed = "failed",
        Discarded = "discarded",
    }
}

/// The contract's `IssueChangesCard`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueChangesCard {
    #[serde(rename = "changesId")]
    pub changes_id: String,
    pub direct: bool,
    pub error: Option<String>,
    pub issues: Vec<IssueChangesCardIssue>,
    pub note: Option<String>,
    #[serde(rename = "noteUrl", default, skip_serializing_if = "Option::is_none")]
    pub note_url: Option<String>,
    pub state: IssueChangeState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `IssueChangesCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueChangesCardIssue {
    pub applied: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub became: Option<String>,
    pub changes: Vec<IssueChangeLine>,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub key: String,
    pub product: Product,
    pub title: String,
    pub tracker: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `IssueChangesItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueChangesItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: IssueChangesCard,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::ISSUE_CHANGES }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `IssueDevicePairing` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct IssueDevicePairingPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "tokenHash")]
    pub token_hash: PairingTokenHash,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for IssueDevicePairingPayload {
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

/// What `IssueDevicePairing` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct IssueDevicePairingSuccess {
    #[serde(rename = "expiresAt")]
    pub expires_at: i64,
    #[serde(rename = "homeId")]
    pub home_id: WorkspaceId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `IssueDraftCard`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueDraftCard {
    pub body: String,
    pub container: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct: Option<bool>,
    #[serde(rename = "draftId")]
    pub draft_id: String,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<IssueChangeLine>>,
    pub issue: Option<IssueDraftCardIssue>,
    pub labels: Vec<String>,
    #[serde(rename = "leftOff", default, skip_serializing_if = "Option::is_none")]
    pub left_off: Option<Vec<String>>,
    pub priority: Option<IssuePriority>,
    pub product: Product,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    pub state: IssueDraftState,
    pub title: String,
    pub tracker: String,
    #[serde(rename = "waitingUntil", default, skip_serializing_if = "Option::is_none")]
    pub waiting_until: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `IssueDraftCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct IssueDraftCardIssue {
    pub key: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `IssueDraftItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueDraftItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: IssueDraftCard,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::ISSUE_DRAFT }>,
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
    /// The contract's `IssueDraftState`.
    pub enum IssueDraftState {
        Pending = "pending",
        Waiting = "waiting",
        Filing = "filing",
        Filed = "filed",
        Failed = "failed",
        Uncertain = "uncertain",
        Discarded = "discarded",
    }
}

/// The contract's `IssueList`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct IssueList {
    pub issues: Vec<IssueSummary>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `IssuePriority`.
    pub enum IssuePriority {
        Urgent = "urgent",
        High = "high",
        Medium = "medium",
        Low = "low",
        None = "none",
    }
}

impl Validate for IssuePriority {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `IssueStatus`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueStatus {
    pub category: IssueStatusCategory,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `IssueStatus`, as the wire has it.
    pub enum IssueStatusCategory {
        Triage = "triage",
        Backlog = "backlog",
        Todo = "todo",
        Started = "started",
        Done = "done",
        Cancelled = "cancelled",
    }
}

/// The contract's `IssueSummary`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IssueSummary {
    pub container: Option<String>,
    pub key: String,
    pub priority: Option<IssueSummaryPriority>,
    pub product: Product,
    pub r#ref: String,
    pub status: IssueStatus,
    pub title: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `IssueSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct IssueSummaryPriority {
    pub level: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ItemObject`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ItemObject {
    pub at: Cursor,
    pub id: String,
    pub item: Option<ThreadItem>,
    pub kind: Lit<{ lit::ITEM }>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `JoinChanges` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct JoinChangesPayload {
    pub change: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for JoinChangesPayload {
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

/// What `KeepRunnable` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct KeepRunnablePayload {
    pub command: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: Option<String>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for KeepRunnablePayload {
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

/// What `KeepRunnable` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct KeepRunnableSuccess {
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `KeepTaskForLater` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct KeepTaskForLaterPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for KeepTaskForLaterPayload {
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

/// What `KeepTheModel` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct KeepTheModelPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId")]
    pub item_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for KeepTheModelPayload {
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

/// The contract's `KeptSetup`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeptSetup {
    pub by: KeptSetupBy,
    pub commands: Vec<String>,
    pub copy: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teardown: Option<Vec<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `KeptSetup`, as the wire has it.
    pub enum KeptSetupBy {
        Agent = "agent",
        Person = "person",
    }
}

/// The contract's `KindTally`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KindTally {
    pub allowed: Float,
    pub asked: Float,
    pub kind: TallyKind,
    pub refused: Float,
    #[serde(rename = "workedAround")]
    pub worked_around: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `Launch`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Launch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub command: String,
    pub ended: Option<LaunchEnded>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "runnableId")]
    pub runnable_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    pub url: Option<String>,
    pub r#where: String,
    #[serde(rename = "workerId", default, skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Launch`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LaunchEnded {
    pub at: String,
    pub code: Option<Float>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `LeaveAfterMerge` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct LeaveAfterMergePayload {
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

impl Validate for LeaveAfterMergePayload {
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
