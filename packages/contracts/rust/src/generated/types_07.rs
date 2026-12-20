// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, SessionSummary to SyncSince.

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

/// The contract's `SessionSummary`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SessionSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepting: Option<CoordinatorSnapshotAccepting>,
    pub account: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "agentName")]
    pub agent_name: String,
    pub background: Vec<BackgroundCommand>,
    pub context: Option<ContextUse>,
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handover: Option<bool>,
    pub held: bool,
    pub id: String,
    pub model: Option<String>,
    pub models: Vec<String>,
    #[serde(rename = "nextLead", default, skip_serializing_if = "Option::is_none")]
    pub next_lead: Option<DraftStep>,
    #[serde(rename = "standsIn", default, skip_serializing_if = "Option::is_none")]
    pub stands_in: Option<SessionSummaryStandsIn>,
    pub state: String,
    #[serde(rename = "turnEndedAt")]
    pub turn_ended_at: Option<String>,
    #[serde(rename = "turnRunning")]
    pub turn_running: bool,
    #[serde(rename = "turnStartedAt")]
    pub turn_started_at: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SessionSummary`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SessionSummaryStandsIn {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub effort: Option<String>,
    pub model: Option<String>,
    pub until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<SessionSummaryStandsInWhy>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SessionSummary`, as the wire has it.
    pub enum SessionSummaryStandsInWhy {
        Limit = "limit",
        Low = "low",
        Stall = "stall",
    }
}

/// What `SetAgentOff` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetAgentOffPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub off: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetAgentOffPayload {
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

/// What `SetAgent` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetAgentPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetAgentPayload {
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

/// What `SetAgentsAtOnce` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetAgentsAtOncePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub count: Option<AtOnceCount>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetAgentsAtOncePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("count", || {
            let value = &self.count;
            if let Some(item0) = value {
                check::between(*item0 as f64, 1.0, 16.0, "Expected a value between 1 and 16")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `SetArtifactsHome` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetArtifactsHomePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub home: Option<SetArtifactsHomePayloadHome>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetArtifactsHomePayload {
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

/// Part of `SetArtifactsHomePayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetArtifactsHomePayloadHome {
    pub folder: String,
    pub follow: bool,
    pub how: ArtifactsHow,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetArtifactsHomePayloadHome {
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

/// What `SetAutomationPostsReviews` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetAutomationPostsReviewsPayload {
    #[serde(rename = "automationId")]
    pub automation_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub on: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetAutomationPostsReviewsPayload {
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

/// What `SetAutomationsPaused` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetAutomationsPausedPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub paused: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetAutomationsPausedPayload {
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

/// What `SetCloudPicture` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetCloudPicturePayload {
    #[serde(rename = "bodyBase64")]
    pub body_base64: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "mediaType")]
    pub media_type: SetCloudPicturePayloadMediaType,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetCloudPicturePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("bodyBase64", || {
            let value = &self.body_base64;
            check::max_length(value, 6990508, "Expected a value with a length of at most 6990508")?;
            Ok(())
        })?;
        Ok(())
    }
}

literals! {
    /// Part of `SetCloudPicturePayload`, as the wire has it.
    pub enum SetCloudPicturePayloadMediaType {
        ImagePng = "image/png",
        ImageJpeg = "image/jpeg",
        ImageWebp = "image/webp",
    }
}

impl Validate for SetCloudPicturePayloadMediaType {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `SetCoAuthor` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetCoAuthorPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub on: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetCoAuthorPayload {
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

/// What `SetDefaultEffort` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetDefaultEffortPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub effort: String,
    pub model: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetDefaultEffortPayload {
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

/// What `SetEffort` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetEffortPayload {
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub effort: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetEffortPayload {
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

/// What `SetFolderWait` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetFolderWaitPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub wait: FolderWait,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetFolderWaitPayload {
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

/// What `SetInstructions` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetInstructionsPayload {
    pub body: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetInstructionsPayload {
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

/// What `SetModelBlocked` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetModelBlockedPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub blocked: bool,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub model: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetModelBlockedPayload {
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

/// What `SetModel` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetModelPayload {
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub model: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetModelPayload {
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

/// What `SetNewProjectDefaults` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetNewProjectDefaultsPayload {
    #[serde(rename = "accountStrategy", default, skip_serializing_if = "Option::is_none")]
    pub account_strategy: Option<AccountStrategy>,
    #[serde(rename = "afterMergeReview", default, skip_serializing_if = "Option::is_none")]
    pub after_merge_review: Option<AfterMergeRule>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<TaskEnd>,
    #[serde(rename = "moveIssues", default, skip_serializing_if = "Option::is_none")]
    pub move_issues: Option<bool>,
    #[serde(rename = "postScreenshots", default, skip_serializing_if = "Option::is_none")]
    pub post_screenshots: Option<bool>,
    #[serde(rename = "pushCommits", default, skip_serializing_if = "Option::is_none")]
    pub push_commits: Option<bool>,
    #[serde(rename = "resolveConflicts", default, skip_serializing_if = "Option::is_none")]
    pub resolve_conflicts: Option<bool>,
    #[serde(rename = "rotateAccounts", default, skip_serializing_if = "Option::is_none")]
    pub rotate_accounts: Option<bool>,
    #[serde(rename = "usageLimit", default, skip_serializing_if = "Option::is_none")]
    pub usage_limit: Option<UsageLimit>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetNewProjectDefaultsPayload {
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

/// What `SetPhoneAccess` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetPhoneAccessPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub on: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetPhoneAccessPayload {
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

/// What `SetPlansAndReviews` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetPlansAndReviewsPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub countdown: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds: Option<i64>,
    #[serde(rename = "roundsOut", default, skip_serializing_if = "Option::is_none")]
    pub rounds_out: Option<PlansAndReviewsRoundsOut>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetPlansAndReviewsPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("countdown", || {
            let value = &self.countdown;
            if let Some(item0) = value {
                check::one_of(*item0, &[0, 10, 25, 60], "Expected 0 | 10 | 25 | 60")?;
            }
            Ok(())
        })?;
        check::at("rounds", || {
            let value = &self.rounds;
            if let Some(item0) = value {
                check::one_of(*item0, &[1, 2, 3, 5], "Expected 1 | 2 | 3 | 5")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `SetPostTeamReviews` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetPostTeamReviewsPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub on: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetPostTeamReviewsPayload {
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

/// What `SetProjectAccounts` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetProjectAccountsPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub only: Option<BTreeMap<String, Vec<String>>>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub rotate: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetProjectAccountsPayload {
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

/// What `SetProjectInk` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetProjectInkPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub ink: ProjectInk,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetProjectInkPayload {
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

/// What `SetProjectRules` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetProjectRulesPayload {
    #[serde(rename = "accountStrategy", default, skip_serializing_if = "Option::is_none")]
    pub account_strategy: Option<AccountStrategy>,
    #[serde(rename = "afterMergeReview", default, skip_serializing_if = "Option::is_none")]
    pub after_merge_review: Option<AfterMergeRule>,
    #[serde(rename = "allowEverything", default, skip_serializing_if = "Option::is_none")]
    pub allow_everything: Option<bool>,
    #[serde(rename = "alwaysAllow", default, skip_serializing_if = "Option::is_none")]
    pub always_allow: Option<Vec<RuleKind>>,
    #[serde(rename = "alwaysAsk", default, skip_serializing_if = "Option::is_none")]
    pub always_ask: Option<Vec<RuleKind>>,
    #[serde(rename = "branchPattern", default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub branch_pattern: Option<Option<String>>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<CommandRule>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub end: Option<Option<TaskEnd>>,
    #[serde(rename = "expectedRevision", default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<Float>,
    #[serde(rename = "leadsReachWeb", default, skip_serializing_if = "Option::is_none")]
    pub leads_reach_web: Option<bool>,
    #[serde(rename = "linkIssues", default, skip_serializing_if = "Option::is_none")]
    pub link_issues: Option<bool>,
    #[serde(rename = "moveIssues", default, skip_serializing_if = "Option::is_none")]
    pub move_issues: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub never: Option<Vec<RuleKind>>,
    #[serde(rename = "onlyAccounts", default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub only_accounts: Option<Option<BTreeMap<String, Vec<String>>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<ProjectRulesViewPermissions>,
    #[serde(rename = "postScreenshots", default, skip_serializing_if = "Option::is_none")]
    pub post_screenshots: Option<bool>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "pushCommits", default, skip_serializing_if = "Option::is_none")]
    pub push_commits: Option<bool>,
    #[serde(rename = "repositoryFiles", default, skip_serializing_if = "Option::is_none")]
    pub repository_files: Option<RepositoryFilesSetting>,
    #[serde(rename = "resolveConflicts", default, skip_serializing_if = "Option::is_none")]
    pub resolve_conflicts: Option<bool>,
    #[serde(rename = "rotateAccounts", default, skip_serializing_if = "Option::is_none")]
    pub rotate_accounts: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<SetProjectRulesPayloadSandbox>,
    #[serde(rename = "titlePattern", default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub title_pattern: Option<Option<String>>,
    #[serde(rename = "trustedBots", default, skip_serializing_if = "Option::is_none")]
    pub trusted_bots: Option<Vec<String>>,
    #[serde(rename = "usageLimit", default, skip_serializing_if = "Option::is_none")]
    pub usage_limit: Option<UsageLimit>,
    #[serde(rename = "worksIn", default, skip_serializing_if = "Option::is_none")]
    pub works_in: Option<WorksIn>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetProjectRulesPayload {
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

/// Part of `SetProjectRulesPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetProjectRulesPayloadSandbox {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<SandboxEdits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosts: Option<SandboxEdits>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetProjectRulesPayloadSandbox {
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

/// What `SetProjectTracker` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetProjectTrackerPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub tracker: Option<ProjectTracker>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetProjectTrackerPayload {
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

/// What `SetRelayReach` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetRelayReachPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub on: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetRelayReachPayload {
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

/// What `SetRepository` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetRepositoryPayload {
    #[serde(rename = "changeTarget", default, skip_serializing_if = "Option::is_none")]
    pub change_target: Option<ChangeTarget>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "notNow", default, skip_serializing_if = "Option::is_none")]
    pub not_now: Option<bool>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RepositoryRole>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub setup: Option<Option<RepositorySetup>>,
    #[serde(rename = "workToward", default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub work_toward: Option<Option<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetRepositoryPayload {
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

/// What `SetReviewAfterMerge` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetReviewAfterMergePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub review: Option<SmallChangeItemContentAfterMergeTask>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetReviewAfterMergePayload {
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

/// What `SetReviewSeal` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetReviewSealPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub on: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetReviewSealPayload {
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

/// What `SetReviewSealStyle` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetReviewSealStylePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub style: SealStyle,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetReviewSealStylePayload {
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

/// What `SetRunOutside` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetRunOutsidePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub to: AppSettingsRunOutside,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetRunOutsidePayload {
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

/// What `SetSendMidTurn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetSendMidTurnPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub to: AppSettingsSendMidTurn,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetSendMidTurnPayload {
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

/// What `SetShipRoute` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetShipRoutePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub route: Option<ShipRoute>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetShipRoutePayload {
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

/// What `SetTaskAllowEverything` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetTaskAllowEverythingPayload {
    #[serde(rename = "allowEverything")]
    pub allow_everything: bool,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetTaskAllowEverythingPayload {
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

/// What `SetTaskIssuePart` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetTaskIssuePartPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    #[serde(rename = "partOf")]
    pub part_of: bool,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetTaskIssuePartPayload {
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

/// What `SetTaskResolveConflicts` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetTaskResolveConflictsPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "resolveConflicts")]
    pub resolve_conflicts: Option<bool>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetTaskResolveConflictsPayload {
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

/// What `SetThreadGoal` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetThreadGoalPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub control: GoalControl,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<SetThreadGoalPayloadLead>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetThreadGoalPayload {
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

/// Part of `SetThreadGoalPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetThreadGoalPayloadLead {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetThreadGoalPayloadLead {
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

/// What `SetToolInProject` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetToolInProjectPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub kind: PickToolWayPayloadKind,
    pub name: String,
    pub on: bool,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetToolInProjectPayload {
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

/// What `SetToolKeptOut` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetToolKeptOutPayload {
    pub agent: SyncedAgent,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub kind: PickToolWayPayloadKind,
    pub name: String,
    pub out: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetToolKeptOutPayload {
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

/// What `SetToolRoles` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetToolRolesPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub kind: PickToolWayPayloadKind,
    pub name: String,
    #[serde(rename = "projectId")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub repository: Option<Option<String>>,
    pub roles: Vec<ToolRole>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetToolRolesPayload {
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

/// What `SetToolSync` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetToolSyncPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub kind: PickToolWayPayloadKind,
    pub on: bool,
    #[serde(rename = "takeBack")]
    pub take_back: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetToolSyncPayload {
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

/// What `SetUsageLimit` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetUsageLimitPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub policy: UsageLimit,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetUsageLimitPayload {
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

/// What `SetWorkerAgentsAtOnce` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetWorkerAgentsAtOncePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub count: Option<AtOnceCount>,
    #[serde(rename = "workerId")]
    pub worker_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetWorkerAgentsAtOncePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("count", || {
            let value = &self.count;
            if let Some(item0) = value {
                check::between(*item0 as f64, 1.0, 16.0, "Expected a value between 1 and 16")?;
            }
            Ok(())
        })?;
        check::at("workerId", || {
            let value = &self.worker_id;
            check::pattern(value, &patterns::PATTERN_0)?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `SetWorkerProjects` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetWorkerProjectsPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "projectIds")]
    pub project_ids: Vec<String>,
    #[serde(rename = "workerId")]
    pub worker_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SetWorkerProjectsPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("projectIds", || {
            let value = &self.project_ids;
            check::max_items(value.len(), 256, "Expected a value with a length of at most 256")?;
            Ok(())
        })?;
        check::at("workerId", || {
            let value = &self.worker_id;
            check::pattern(value, &patterns::PATTERN_0)?;
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `SettingChangeCard`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingChangeCard {
    pub by: SettingChanger,
    #[serde(rename = "changeId")]
    pub change_id: Option<String>,
    pub loosens: bool,
    pub moves: Vec<SettingMove>,
    pub project: Option<String>,
    pub said: Option<String>,
    pub section: String,
    pub state: SettingChangeCardState,
    pub title: String,
    pub why: Option<String>,
    pub words: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SettingChangeCard`, as the wire has it.
    pub enum SettingChangeCardState {
        Asked = "asked",
        Done = "done",
        Undone = "undone",
        Declined = "declined",
        Moot = "moot",
    }
}

/// The contract's `SettingChanged`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingChanged {
    pub at: String,
    pub by: SettingChanger,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Vec<String>>,
    pub key: String,
    pub label: String,
    pub section: String,
    #[serde(rename = "threadId")]
    pub thread_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SettingChanger`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingChanger {
    pub kind: SettingChangerKind,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    pub title: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SettingChanger`, as the wire has it.
    pub enum SettingChangerKind {
        Person = "person",
        Coordinator = "coordinator",
        Lead = "lead",
    }
}

/// The contract's `SettingItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: SettingChangeCard,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::SETTING }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SettingMove`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SettingMove {
    pub after: String,
    pub before: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Vec<String>>,
    pub key: String,
    pub label: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SettledWithOnePress` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettledWithOnePressPayload {
    pub action: OnePressAction,
    #[serde(rename = "attentionId", default, skip_serializing_if = "Option::is_none")]
    pub attention_id: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId", default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SettledWithOnePressPayload {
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

/// The contract's `SetupItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetupItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: SetupItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::SETUP }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SetupItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetupItemContent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloned: Option<Vec<String>>,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied: Option<Vec<String>>,
    pub ended: Option<SetupItemContentEnded>,
    pub kept: bool,
    pub repository: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SetupItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SetupItemContentEnded {
    pub at: String,
    pub code: Option<Float>,
    pub last: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Vec<String>>,
    pub stopped: bool,
    #[serde(rename = "timedOut")]
    pub timed_out: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SetupPart`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetupPart {
    pub agent: SyncedAgent,
    pub by: Option<SyncedAgent>,
    pub kind: SetupPartKind,
    pub loads: bool,
    pub name: String,
    pub r#where: String,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `SetupPart`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum SetupPartKind / Unknown {
        Settings = "settings",
        Hook = "hook",
        Agent = "agent",
        Command = "command",
        OutputStyle = "output-style",
        Skill = "skill",
        Plugin = "plugin",
        Config = "config",
    }
}

/// What `ShapeTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ShapeTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub preset: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ShapeTaskPayload {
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

/// What `ShelveTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ShelveTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub shelf: Option<Lit<{ lit::SCRATCH }>>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ShelveTaskPayload {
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
    /// The contract's `ShipFar`.
    pub enum ShipFar {
        Push = "push",
        Ready = "ready",
        Merge = "merge",
    }
}

impl Validate for ShipFar {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `Ship` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ShipPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<ShipRoute>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ShipPayload {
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

/// The contract's `ShipRoute`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShipRoute {
    pub far: ShipFar,
    pub review: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ShipRoute {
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

/// The contract's `ShipRouteOf`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShipRouteOf {
    pub bent: Option<Lit<{ lit::APPROVAL }>>,
    pub reviewable: bool,
    pub route: ShipRoute,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `ShipStop`.
    pub enum ShipStop {
        Review = "review",
        Push = "push",
        Ready = "ready",
        Merge = "merge",
    }
}

/// The contract's `ShipUnderWay`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShipUnderWay {
    pub at: ShipStop,
    pub route: ShipRoute,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<Vec<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ShowEarlier` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ShowEarlierPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub open: bool,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ShowEarlierPayload {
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

/// The contract's `ShownPicture`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ShownPicture {
    pub caption: String,
    pub picture: Picture,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ShownTerminal`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ShownTerminal {
    pub busy: bool,
    pub exited: Option<ShownTerminalExited>,
    pub folder: String,
    pub id: String,
    #[serde(rename = "launchId")]
    pub launch_id: Option<String>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    pub title: String,
    pub r#where: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ShownTerminal`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ShownTerminalExited {
    pub code: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `SignIn`.
    pub enum SignIn {
        SignedIn = "signed_in",
        SignedOut = "signed_out",
        Unknown = "unknown",
    }
}

/// What `SignInAccount` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SignInAccountPayload {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SignInAccountPayload {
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

/// What `SignInAccount` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SignInAccountSuccess {
    pub line: String,
    pub opened: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SignInEnding`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignInEnding {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "accountName")]
    pub account_name: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "agentName")]
    pub agent_name: String,
    #[serde(rename = "endsAt")]
    pub ends_at: String,
    pub several: bool,
    pub stage: SignInEndingStage,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SignIn`, as the wire has it.
    pub enum SignInEndingStage {
        Soon = "soon",
        Last = "last",
        Ended = "ended",
    }
}

impl Validate for SignInEndingStage {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

tagged_union! {
    /// The contract's `SignInStart`. Told apart by `kind`.
    pub enum SignInStart by "kind", closed {
        Device(SignInStartDevice) = "device",
        Browser(SignInStartBrowser) = "browser",
    }
}

/// Part of `SignIn`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SignInStartBrowser {
    #[serde(rename = "flowId")]
    pub flow_id: String,
    pub kind: Lit<{ lit::BROWSER }>,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SignIn`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SignInStartDevice {
    #[serde(rename = "expiresAt")]
    pub expires_at: String,
    #[serde(rename = "flowId")]
    pub flow_id: String,
    pub kind: Lit<{ lit::DEVICE }>,
    #[serde(rename = "userCode")]
    pub user_code: String,
    #[serde(rename = "verificationUri")]
    pub verification_uri: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `SignInState`. Told apart by `state`.
    pub enum SignInState by "state", closed {
        Waiting(SignInStateWaiting) = "waiting",
        Done(SignInStateDone) = "done",
        Ended(SignInStateEnded) = "ended",
    }
}

/// Part of `SignIn`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SignInStateDone {
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    pub state: Lit<{ lit::DONE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SignIn`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignInStateEnded {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<String>,
    pub message: String,
    pub reason: SignInStateEndedReason,
    pub state: Lit<{ lit::ENDED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SignIn`, as the wire has it.
    pub enum SignInStateEndedReason {
        Denied = "denied",
        Expired = "expired",
        Failed = "failed",
    }
}

/// Part of `SignIn`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SignInStateWaiting {
    pub state: Lit<{ lit::WAITING_2 }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SignInToolServer` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignInToolServerPayload {
    pub agent: SyncedAgent,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SignInToolServerPayload {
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

/// What `SignOutAccount` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SignOutAccountPayload {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SignOutAccountPayload {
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

/// What `SignOutOfCloud` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SignOutOfCloudPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SignOutOfCloudPayload {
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

/// The contract's `SkillFinding`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillFinding {
    pub code: String,
    pub level: SkillFindingLevel,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SkillFinding`, as the wire has it.
    pub enum SkillFindingLevel {
        Reject = "reject",
        Flag = "flag",
    }
}

/// The contract's `SkillList`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkillList {
    pub enabled: bool,
    pub skills: Vec<InstalledSkill>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SkillReviewCard`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkillReviewCard {
    pub changes: Vec<SkillReviewCardChange>,
    pub description: Option<String>,
    pub files: Vec<SkillReviewCardFile>,
    pub findings: Vec<SkillFinding>,
    pub id: String,
    pub installable: bool,
    pub installed: Option<SkillReviewCardInstalled>,
    pub instructions: String,
    pub license: Option<String>,
    pub name: Option<String>,
    pub source: SkillReviewCardSource,
    #[serde(rename = "treeHash")]
    pub tree_hash: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SkillReviewCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillReviewCardChange {
    pub change: SkillReviewCardChangeChange,
    pub lines: Vec<SkillReviewCardChangeLine>,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SkillReviewCard`, as the wire has it.
    pub enum SkillReviewCardChangeChange {
        Added = "added",
        Removed = "removed",
        Changed = "changed",
    }
}

/// Part of `SkillReviewCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillReviewCardChangeLine {
    pub kind: SkillReviewCardChangeLineKind,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SkillReviewCard`, as the wire has it.
    pub enum SkillReviewCardChangeLineKind {
        Same = "same",
        Added = "added",
        Removed = "removed",
    }
}

/// Part of `SkillReviewCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkillReviewCardFile {
    pub bytes: i64,
    pub executable: bool,
    pub path: String,
    pub sha256: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SkillReviewCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillReviewCardInstalled {
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub review: InstalledSkillReview,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    pub source: SkillSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(rename = "treeHash")]
    pub tree_hash: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SkillReviewCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkillReviewCardSource {
    pub kind: Lit<{ lit::GITHUB }>,
    pub r#ref: String,
    pub repo: String,
    pub sha: String,
    pub subpath: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `SkillSource`.
    pub enum SkillSource {
        Github = "github",
        Local = "local",
    }
}

tagged_union! {
    /// The contract's `SkillUpdate`. Told apart by `state`.
    pub enum SkillUpdate by "state", closed {
        Current(SkillUpdateCurrent) = "current",
        Available(SkillUpdateAvailable) = "available",
        Failed(SkillUpdateFailed) = "failed",
    }
}

/// Part of `SkillUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkillUpdateAvailable {
    pub card: SkillReviewCard,
    pub id: String,
    pub state: Lit<{ lit::AVAILABLE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SkillUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkillUpdateCurrent {
    pub id: String,
    pub sha: String,
    pub state: Lit<{ lit::CURRENT }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SkillUpdate`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkillUpdateFailed {
    pub error: String,
    pub id: String,
    pub state: Lit<{ lit::FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SkillsFound`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkillsFound {
    pub paths: Vec<String>,
    pub r#ref: String,
    pub repo: String,
    pub sha: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SkipReview` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SkipReviewPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for SkipReviewPayload {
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

/// The contract's `SmallChangeItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SmallChangeItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: SmallChangeItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::SMALL_CHANGE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SmallChangeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SmallChangeItemContent {
    #[serde(rename = "afterMerge", default, skip_serializing_if = "Option::is_none")]
    pub after_merge: Option<SmallChangeItemContentAfterMerge>,
    pub change: Option<ChangeSummary>,
    #[serde(rename = "fullTask", default, skip_serializing_if = "Option::is_none")]
    pub full_task: Option<SmallChangeItemContentFullTask>,
    pub lead: AutomationStep,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<SmallChangeItemContentFullTask>,
    #[serde(rename = "reviewAfter", default, skip_serializing_if = "Option::is_none")]
    pub review_after: Option<SmallChangeItemContentReviewAfter>,
    #[serde(rename = "reviewAfterMerge", default, skip_serializing_if = "Option::is_none")]
    pub review_after_merge: Option<bool>,
    #[serde(rename = "reviewBefore", default, skip_serializing_if = "Option::is_none")]
    pub review_before: Option<SmallChangeItemContentReviewBefore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<SmallChangeItemContentReviewer>,
    pub skips: Vec<String>,
    pub slug: String,
    pub steps: Vec<SmallChangeStep>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SmallChangeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmallChangeItemContentAfterMerge {
    pub holds: AfterMergeRule,
    pub project: AfterMergeRule,
    pub task: Option<SmallChangeItemContentAfterMergeTask>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SmallChangeItem`, as the wire has it.
    pub enum SmallChangeItemContentAfterMergeTask {
        Review = "review",
        None = "none",
    }
}

impl Validate for SmallChangeItemContentAfterMergeTask {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `SmallChangeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SmallChangeItemContentFullTask {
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

/// Part of `SmallChangeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmallChangeItemContentReviewAfter {
    pub at: Option<String>,
    pub findings: Float,
    pub item: Option<String>,
    pub state: SmallChangeItemContentReviewAfterState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SmallChangeItem`, as the wire has it.
    pub enum SmallChangeItemContentReviewAfterState {
        Running = "running",
        Clear = "clear",
        Quiet = "quiet",
        Found = "found",
        Fixing = "fixing",
        Left = "left",
        Stopped = "stopped",
    }
}

/// Part of `SmallChangeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmallChangeItemContentReviewBefore {
    pub at: Option<String>,
    pub findings: Float,
    pub state: SmallChangeItemContentReviewBeforeState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SmallChangeItem`, as the wire has it.
    pub enum SmallChangeItemContentReviewBeforeState {
        Running = "running",
        Clear = "clear",
        Found = "found",
        Stopped = "stopped",
    }
}

/// Part of `SmallChangeItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SmallChangeItemContentReviewer {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SmallChangeStep`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmallChangeStep {
    pub at: Option<String>,
    pub done: bool,
    pub key: SmallChangeStepKey,
    pub what: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `SmallChangeStep`, as the wire has it.
    pub enum SmallChangeStepKey {
        Started = "started",
        Changed = "changed",
        Checks = "checks",
        Merged = "merged",
        Review = "review",
    }
}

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
