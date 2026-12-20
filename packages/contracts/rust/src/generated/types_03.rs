// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, ErrorCodeReviewDraftIncomplete to HeardAutomationSummaryWork.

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

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeReviewDraftIncomplete {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::REVIEW_DRAFT_INCOMPLETE }>,
    pub missing: ErrorCodeReviewDraftIncompleteMissing,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeReviewDraftIncompleteMissing / Unknown {
        Verdict = "verdict",
        Summary = "summary",
        Comment = "comment",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeReviewRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::REVIEW_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    pub why: ErrorCodeReviewRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeReviewRefusedWhy / Unknown {
        LinkUnconnected = "link_unconnected",
        NotAPullRequest = "not_a_pull_request",
        OtherRepository = "other_repository",
        NoNumber = "no_number",
        RepositoryUnconnected = "repository_unconnected",
        Several = "several",
        NotThere = "not_there",
        HostSaid = "host_said",
        Unsupported = "unsupported",
        Closed = "closed",
        Unfetched = "unfetched",
        HeadMoved = "head_moved",
        NoAgent = "no_agent",
        Settled = "settled",
        NothingToRun = "nothing_to_run",
        CopyElsewhere = "copy_elsewhere",
        NothingRuns = "nothing_runs",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeRuleOnAnotherList {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::RULE_ON_ANOTHER_LIST }>,
    pub exact: bool,
    pub list: ErrorCodeRuleOnAnotherListList,
    pub pattern: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeRuleOnAnotherListList / Unknown {
        Ask = "ask",
        Never = "never",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeRulesChanged {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::RULES_CHANGED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeScreenshotsRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::SCREENSHOTS_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noun: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    pub why: ErrorCodeScreenshotsRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeScreenshotsRefusedWhy / Unknown {
        Unkept = "unkept",
        AllLeftOut = "all_left_out",
        None = "none",
        NoPictures = "no_pictures",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeServerRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::SERVER_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub why: ErrorCodeServerRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeServerRefusedWhy / Unknown {
        NotRead = "not_read",
        NotInRepository = "not_in_repository",
        NotHad = "not_had",
        Unchanged = "unchanged",
        NoAgent = "no_agent",
        BadName = "bad_name",
        Althar = "althar",
        Nowhere = "nowhere",
        Both = "both",
        Scheme = "scheme",
        Arguments = "arguments",
        Variables = "variables",
        Headers = "headers",
        BadVariable = "bad_variable",
        BadHeader = "bad_header",
        Taken = "taken",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeSessionRunning {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::SESSION_RUNNING }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeShipRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::SHIP_REFUSED }>,
    pub why: ErrorCodeShipRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeShipRefusedWhy / Unknown {
        Held = "held",
        Working = "working",
        Nothing = "nothing",
        NotShipping = "not_shipping",
        Merging = "merging",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeSignOutFailed {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::SIGN_OUT_FAILED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    pub staying: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeSkillRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::SKILL_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub why: ErrorCodeSkillRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeSkillRefusedWhy / Unknown {
        Off = "off",
        NotGithub = "not_github",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeSnapshotRequired {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::SNAPSHOT_REQUIRED }>,
    pub why: ErrorCodeSnapshotRequiredWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeSnapshotRequiredWhy / Unknown {
        Unconfirmed = "unconfirmed",
        Moved = "moved",
        Elsewhere = "elsewhere",
        Mismatch = "mismatch",
        TooOld = "too_old",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeTableRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::TABLE_REFUSED }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    pub why: ErrorCodeTableRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeTableRefusedWhy / Unknown {
        NotTable = "not_table",
        Outside = "outside",
        TooLarge = "too_large",
        Broken = "broken",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeTaskRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::TASK_REFUSED }>,
    pub why: ErrorCodeTaskRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeTaskRefusedWhy / Unknown {
        Merged = "merged",
        BranchGone = "branch_gone",
        Abandoned = "abandoned",
        NoTitle = "no_title",
        TitleTooLong = "title_too_long",
        FolderInUse = "folder_in_use",
        FolderInWay = "folder_in_way",
        NoLead = "no_lead",
        PullOpen = "pull_open",
        NoBoard = "no_board",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeTurnInProgress {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::TURN_IN_PROGRESS }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeUndoRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::UNDO_REFUSED }>,
    pub files: Vec<String>,
    pub why: ErrorCodeUndoRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeUndoRefusedWhy / Unknown {
        StopFirst = "stop_first",
        NotUndoable = "not_undoable",
        Busy = "busy",
        SharedFolder = "shared_folder",
        Unread = "unread",
        NoCheckpoint = "no_checkpoint",
        IncompleteCheckpoint = "incomplete_checkpoint",
        FoldersMoved = "folders_moved",
        EditedBetween = "edited_between",
        Changed = "changed",
        Outside = "outside",
        FolderChanged = "folder_changed",
        FileChanged = "file_changed",
        Unchecked = "unchecked",
        BranchChanged = "branch_changed",
        Edited = "edited",
        Staged = "staged",
        Link = "link",
        Unrestored = "unrestored",
        InterruptedBranch = "interrupted_branch",
        InterruptedFiles = "interrupted_files",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeUnknownAgent {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::UNKNOWN_AGENT }>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeWorkerRefused {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::WORKER_REFUSED }>,
    pub why: ErrorCodeWorkerRefusedWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeWorkerRefusedWhy / Unknown {
        NotRemoved = "not_removed",
        NotUpdated = "not_updated",
        NotAdded = "not_added",
        NotChanged = "not_changed",
        FileUnread = "file_unread",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorCodeWorkersOff {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::WORKERS_OFF }>,
    pub why: ErrorCodeWorkersOffWhy,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `ErrorCode`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum ErrorCodeWorkersOffWhy / Unknown {
        None = "none",
        Certificates = "certificates",
        Operator = "operator",
    }
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeWorkspaceKeeps {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::WORKSPACE_KEEPS }>,
    pub call: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ErrorCode`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ErrorCodeWorkspaceLacks {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::WORKSPACE_LACKS }>,
    pub call: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `Evidence`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<bool>,
    pub caption: String,
    pub command: Option<String>,
    pub dropped: Float,
    pub exit: Option<Float>,
    pub kind: EvidenceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<bool>,
    pub picture: Option<Picture>,
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `EvidenceGallery`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct EvidenceGallery {
    pub revision: Float,
    pub shots: Vec<EvidenceGalleryShot>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Evidence`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct EvidenceGalleryShot {
    pub caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier: Option<bool>,
    pub id: String,
    pub key: String,
    #[serde(rename = "needsRefresh", default, skip_serializing_if = "Option::is_none")]
    pub needs_refresh: Option<bool>,
    pub picture: Picture,
    #[serde(rename = "reportedAt", default, skip_serializing_if = "Option::is_none")]
    pub reported_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<Float>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `Evidence`, as the wire has it.
    pub enum EvidenceKind {
        Screenshot = "screenshot",
        Recording = "recording",
        Command = "command",
        TestRun = "test_run",
        Response = "response",
        Log = "log",
        Note = "note",
    }
}

/// The contract's `FeedCheckpoint`.
pub type FeedCheckpoint = String;

/// The contract's `FeedLog`.
pub type FeedLog = String;

tagged_union! {
    /// Part of `FeedObject`, as the wire has it. Told apart by `kind`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum FeedObject by "kind", open Unknown {
        CardObject(CardObject) = "card",
        ItemObject(ItemObject) = "item",
        ProjectObject(ProjectObject) = "project",
        GoneObject(GoneObject) = "gone",
    }
}

/// The contract's `FeedPosition`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FeedPosition {
    pub checkpoint: Option<FeedCheckpoint>,
    pub log: FeedLog,
    pub sequence: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FeedPosition {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("sequence", || {
            let value = &self.sequence;
            check::between(*value as f64, 0.0, 9007199254740991.0, "Expected a value between 0 and 9007199254740991")?;
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `FeedPositions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FeedPositions {
    pub logs: Vec<FeedPosition>,
    #[serde(rename = "workspaceId")]
    pub workspace_id: WorkspaceId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FeedPositions {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("logs", || {
            let value = &self.logs;
            check::each(value, |item0| {
                item0.validate()?;
                Ok(())
            })?;
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `FieldAnswer`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FieldAnswer {
    pub values: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FieldAnswer {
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

/// The contract's `FileDiff`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileDiff {
    pub file: ChangedFile,
    pub lines: Vec<DiffLine>,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `FileIssueDraft` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FileIssueDraftPayload {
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

impl Validate for FileIssueDraftPayload {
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

/// The contract's `FileMention`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileMention {
    pub bytes: Option<Float>,
    pub how: FileMentionHow,
    #[serde(rename = "mediaType")]
    pub media_type: Option<String>,
    pub path: String,
    pub title: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `FileMention`, as the wire has it.
    pub enum FileMentionHow {
        Wrote = "wrote",
        Linked = "linked",
    }
}

/// The contract's `FilePiece`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FilePiece {
    #[serde(rename = "bodyBase64")]
    pub body_base64: String,
    pub bytes: i64,
    pub version: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `FileSide`.
    pub enum FileSide {
        Before = "before",
        Sent = "sent",
    }
}

impl Validate for FileSide {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `FindAccounts` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FindAccountsPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FindAccountsPayload {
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

/// What `FindAccounts` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FindAccountsSuccess {
    pub found: Vec<FoundAccount>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `FindCode` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FindCodePayload {
    pub messages: Vec<FindCodePayloadMessage>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FindCodePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("messages", || {
            let value = &self.messages;
            check::max_items(value.len(), 200, "Expected a value with a length of at most 200")?;
            check::each(value, |item0| {
                item0.validate()?;
                Ok(())
            })?;
            Ok(())
        })?;
        Ok(())
    }
}

/// Part of `FindCodePayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FindCodePayloadMessage {
    #[serde(rename = "itemId", default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    pub names: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FindCodePayloadMessage {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("names", || {
            let value = &self.names;
            check::max_items(value.len(), 100, "Expected a value with a length of at most 100")?;
            check::each(value, |item0| {
                check::max_length(item0, 300, "Expected a value with a length of at most 300")?;
                Ok(())
            })?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `FindCode` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FindCodeSuccess {
    pub messages: Vec<FindCodeSuccessMessage>,
    pub place: CodePlace,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `FindCodeSuccess`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FindCodeSuccessMessage {
    pub found: Vec<CodeFound>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `FindProjects` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FindProjectsPayload {
    pub named: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FindProjectsPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("named", || {
            let value = &self.named;
            check::max_length(value, 300, "Expected a value with a length of at most 300")?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `FindServer` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FindServerPayload {
    pub service: Service,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FindServerPayload {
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

/// What `FindSkills` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FindSkillsPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    pub source: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FindSkillsPayload {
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

/// The contract's `FinderQuery`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FinderQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<FinderQueryKind>>,
    #[serde(rename = "matchAny", default, skip_serializing_if = "Option::is_none")]
    pub match_any: Option<bool>,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FinderQuery {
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
            if let Some(item0) = value {
                check::max_items(item0.len(), 6, "Expected a value with a length of at most 6")?;
            }
            Ok(())
        })?;
        check::at("text", || {
            let value = &self.text;
            check::max_length(value, 500, "Expected a value with a length of at most 500")?;
            Ok(())
        })?;
        Ok(())
    }
}

literals! {
    /// Part of `FinderQuery`, as the wire has it.
    pub enum FinderQueryKind {
        Task = "task",
        Pull = "pull",
        Issue = "issue",
        Conversation = "conversation",
        Said = "said",
        Note = "note",
    }
}

impl Validate for FinderQueryKind {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `Finding`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub claim: String,
    pub file: Option<String>,
    pub line: Option<Float>,
    pub severity: ReviewSeverity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `FinishedFolder`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FinishedFolder {
    pub bytes: Option<Float>,
    pub held: Option<FolderHeld>,
    pub kind: FolderKind,
    pub project: String,
    #[serde(rename = "settledAt")]
    pub settled_at: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `FixAfterMerge` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FixAfterMergePayload {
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

impl Validate for FixAfterMergePayload {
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

/// What `FixWithCoordinator` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FixWithCoordinatorPayload {
    #[serde(rename = "attentionId")]
    pub attention_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FixWithCoordinatorPayload {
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

/// The contract's `FolderHeld`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FolderHeld {
    pub count: Option<i64>,
    pub why: FolderHold,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for FolderHeld {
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
                check::between(*item0 as f64, -9007199254740991.0, 9007199254740991.0, "Expected an integer")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

literals! {
    /// The contract's `FolderHold`.
    pub enum FolderHold {
        Uncommitted = "uncommitted",
        Unpushed = "unpushed",
        Running = "running",
        Opened = "opened",
        Unreadable = "unreadable",
    }
}

impl Validate for FolderHold {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

literals! {
    /// The contract's `FolderKind`.
    pub enum FolderKind {
        Merged = "merged",
        Done = "done",
        Abandoned = "abandoned",
        Review = "review",
    }
}

/// The contract's `FolderReading`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FolderReading {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<bool>,
    pub kind: FolderReadingKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub project: Option<FolderReadingProject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<FolderReadingRemoved>,
    pub repositories: Vec<FoundRepository>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `FolderReading`, as the wire has it.
    pub enum FolderReadingKind {
        Repository = "repository",
        Inside = "inside",
        Folder = "folder",
    }
}

/// Part of `FolderReading`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FolderReadingProject {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `FolderReading`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FolderReadingRemoved {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `FolderWait`.
    pub enum FolderWait {
        Smart = "smart",
        Day = "day",
        Week = "week",
        Month = "month",
        Never = "never",
    }
}

impl Validate for FolderWait {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `FoldersFreed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FoldersFreed {
    pub failed: i64,
    pub freed: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ForgetConversation` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ForgetConversationPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ForgetConversationPayload {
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

/// The contract's `FoundAccount`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FoundAccount {
    pub grant: String,
    pub name: String,
    pub path: String,
    pub tool: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `FoundPart`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FoundPart {
    pub hit: bool,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `FoundPattern`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FoundPattern {
    pub from: String,
    pub pattern: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `FoundRepository`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FoundRepository {
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commits: Option<bool>,
    pub folder: Option<String>,
    pub name: String,
    pub path: String,
    pub remote: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `FoundServer`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FoundServer {
    pub product: Option<Product>,
    pub reason: Option<FoundServerReason>,
    #[serde(rename = "tokenPage")]
    pub token_page: Option<String>,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `FoundServer`, as the wire has it.
    pub enum FoundServerReason {
        Invalid = "invalid",
        Unreachable = "unreachable",
        Other = "other",
    }
}

/// The contract's `FoundTask`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FoundTask {
    #[serde(rename = "changedAt")]
    pub changed_at: String,
    pub matched: Option<Vec<FoundPart>>,
    pub phase: TaskPhase,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "pullRequest")]
    pub pull_request: Option<String>,
    pub slug: String,
    pub state: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `FoundTasks`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FoundTasks {
    pub tasks: Vec<FoundTask>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `FromAutomation`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct FromAutomation {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `GalleryUpdate`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GalleryUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalidate: Option<Vec<String>>,
    pub mode: GalleryUpdateMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove: Option<Vec<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `GalleryUpdate`, as the wire has it.
    pub enum GalleryUpdateMode {
        Patch = "patch",
        Replace = "replace",
    }
}

/// What `GetAccountSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetAccountSignInPayload {
    #[serde(rename = "flowId")]
    pub flow_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetAccountSignInPayload {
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

/// What `GetAgentCatalog` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetAgentCatalogPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetAgentCatalogPayload {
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

/// What `GetAgentTools` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetAgentToolsPayload {
    #[serde(rename = "projectId")]
    pub project_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetAgentToolsPayload {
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

/// What `GetArtifactsPlace` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetArtifactsPlacePayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetArtifactsPlacePayload {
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

/// What `GetAutomation` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetAutomationPayload {
    #[serde(rename = "automationId")]
    pub automation_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetAutomationPayload {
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

/// What `GetAutomations` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetAutomationsPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetAutomationsPayload {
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

/// What `GetBoard` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetBoardPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<bool>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetBoardPayload {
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

/// What `GetCanvas` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetCanvasPayload {
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetCanvasPayload {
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

/// What `GetCloudSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetCloudSignInPayload {
    #[serde(rename = "flowId")]
    pub flow_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetCloudSignInPayload {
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

/// What `GetCollections` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetCollectionsPayload {
    pub collections: Vec<CollectionAsk>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetCollectionsPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("collections", || {
            let value = &self.collections;
            check::min_items(value.len(), 1, "Expected a value with a length of at least 1")?;
            check::max_items(value.len(), 32, "Expected a value with a length of at most 32")?;
            check::each(value, |item0| {
                item0.validate()?;
                Ok(())
            })?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `GetConnectGuide` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GetConnectGuidePayload {
    pub service: Service,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetConnectGuidePayload {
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

/// What `GetCoordinator` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetCoordinatorPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetCoordinatorPayload {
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
            if let Some(item0) = value {
                check::between(*item0 as f64, -9007199254740991.0, 9007199254740991.0, "Expected an integer")?;
            }
            Ok(())
        })?;
        check::at("limit", || {
            let value = &self.limit;
            if let Some(item0) = value {
                check::between(*item0 as f64, 0.0, 500.0, "Expected a value between 0 and 500")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `GetFileDiff` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetFileDiffPayload {
    pub path: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untouched: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetFileDiffPayload {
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

/// What `GetHome` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetHomePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetHomePayload {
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

/// What `GetInstructions` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetInstructionsPayload {
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetInstructionsPayload {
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

/// What `GetLineComments` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetLineCommentsPayload {
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetLineCommentsPayload {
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

/// What `GetModelRooms` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetModelRoomsPayload {
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetModelRoomsPayload {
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

/// What `GetOlderSettled` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetOlderSettledPayload {
    pub before: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetOlderSettledPayload {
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

/// What `GetOlderSettled` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetOlderSettledSuccess {
    pub tasks: Vec<BoardTask>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `GetPairingStatus` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetPairingStatusPayload {
    #[serde(rename = "tokenHash")]
    pub token_hash: PairingTokenHash,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetPairingStatusPayload {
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

/// What `GetPins` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetPinsPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetPinsPayload {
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

/// What `GetPlanUsage` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetPlanUsagePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetPlanUsagePayload {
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

/// What `GetProjectNotes` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetProjectNotesPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetProjectNotesPayload {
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

/// What `GetProjectPulse` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetProjectPulsePayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetProjectPulsePayload {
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

/// What `GetProjectRules` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetProjectRulesPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetProjectRulesPayload {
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

/// What `GetProjectTracker` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetProjectTrackerPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetProjectTrackerPayload {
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

/// What `GetRepositories` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetRepositoriesPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetRepositoriesPayload {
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

/// What `GetRepositoryScripts` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetRepositoryScriptsPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetRepositoryScriptsPayload {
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

/// What `GetRunnableRefs` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetRunnableRefsPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetRunnableRefsPayload {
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

/// What `GetSearchDocuments` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetSearchDocumentsPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<FinderQuery>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetSearchDocumentsPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("search", || {
            let value = &self.search;
            if let Some(item0) = value {
                item0.validate()?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `GetSearchFiles` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetSearchFilesPayload {
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetSearchFilesPayload {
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

/// What `GetSearchFiles` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetSearchFilesSuccess {
    pub files: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `GetServerDetail` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetServerDetailPayload {
    pub name: String,
    pub repository: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetServerDetailPayload {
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

/// What `GetSettingChanges` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetSettingChangesPayload {
    #[serde(rename = "projectId")]
    pub project_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetSettingChangesPayload {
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

/// What `GetSignIn` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetSignInPayload {
    #[serde(rename = "flowId")]
    pub flow_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetSignInPayload {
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

/// What `GetStorageSize` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GetStorageSizePayload {
    pub place: PlaceId,
    pub refresh: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetStorageSizePayload {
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

/// What `GetTaskFindings` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetTaskFindingsPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetTaskFindingsPayload {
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

/// What `GetThreadItem` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetThreadItemPayload {
    #[serde(rename = "itemId")]
    pub item_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetThreadItemPayload {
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

/// What `GetThreadItems` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetThreadItemsPayload {
    #[serde(rename = "itemIds")]
    pub item_ids: Vec<String>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetThreadItemsPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("itemIds", || {
            let value = &self.item_ids;
            check::max_items(value.len(), 500, "Expected a value with a length of at most 500")?;
            Ok(())
        })?;
        Ok(())
    }
}

/// What `GetThread` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetThreadPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetThreadPayload {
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
            if let Some(item0) = value {
                check::between(*item0 as f64, -9007199254740991.0, 9007199254740991.0, "Expected an integer")?;
            }
            Ok(())
        })?;
        check::at("limit", || {
            let value = &self.limit;
            if let Some(item0) = value {
                check::between(*item0 as f64, 0.0, 500.0, "Expected a value between 0 and 500")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// What `GetVocabulary` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GetVocabularyPayload {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GetVocabularyPayload {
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
    /// The contract's `GoalControl`. Told apart by `action`.
    pub enum GoalControl by "action", closed {
        Set(GoalControlSet) = "set",
        Edit(GoalControlEdit) = "edit",
        Pause(GoalControlPause) = "pause",
        Resume(GoalControlResume) = "resume",
        Clear(GoalControlClear) = "clear",
    }
}

impl Validate for GoalControl {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `GoalControl`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GoalControlClear {
    pub action: Lit<{ lit::CLEAR }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GoalControlClear {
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

/// Part of `GoalControl`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GoalControlEdit {
    pub action: Lit<{ lit::EDIT }>,
    pub objective: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GoalControlEdit {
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

/// Part of `GoalControl`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GoalControlPause {
    pub action: Lit<{ lit::PAUSE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GoalControlPause {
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

/// Part of `GoalControl`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GoalControlResume {
    pub action: Lit<{ lit::RESUME }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GoalControlResume {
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

/// Part of `GoalControl`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GoalControlSet {
    pub action: Lit<{ lit::SET }>,
    pub objective: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GoalControlSet {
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

/// The contract's `GoneObject`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoneObject {
    pub at: Cursor,
    pub id: String,
    pub kind: Lit<{ lit::GONE }>,
    pub of: GoneObjectOf,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `GoneObject`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum GoneObjectOf / Unknown {
        Card = "card",
        Item = "item",
        Project = "project",
    }
}

/// What `GrantWorkspaceFolder` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GrantWorkspaceFolderPayload {
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for GrantWorkspaceFolderPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("path", || {
            let value = &self.path;
            check::max_length(value, 4096, "Expected a value with a length of at most 4096")?;
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `GrantedFolder`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GrantedFolder {
    pub grant: String,
    pub r#where: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `GraphRound`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GraphRound {
    #[serde(rename = "changedAt")]
    pub changed_at: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "endedAt")]
    pub ended_at: Option<String>,
    #[serde(rename = "followUp")]
    pub follow_up: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helpers: Option<Vec<GraphRoundHelper>>,
    pub id: String,
    pub said: Option<GraphRoundSaid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ships: Option<bool>,
    pub steps: Vec<GraphStep>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `GraphRound`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphRoundHelper {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "endedAt")]
    pub ended_at: Option<String>,
    pub id: String,
    pub model: Option<String>,
    pub name: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    pub state: GraphRoundHelperState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `GraphRound`, as the wire has it.
    pub enum GraphRoundHelperState {
        Working = "working",
        Done = "done",
        Stopped = "stopped",
        Failed = "failed",
    }
}

/// Part of `GraphRound`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct GraphRoundSaid {
    #[serde(rename = "itemId")]
    pub item_id: String,
    pub relayed: bool,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `GraphStep`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphStep {
    pub added: bool,
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    #[serde(rename = "endedAt")]
    pub ended_at: Option<String>,
    pub hold: Option<GraphStepHold>,
    pub id: String,
    pub iteration: i64,
    pub key: HomeEventStepResultStep,
    pub model: Option<String>,
    #[serde(rename = "startedAt")]
    pub started_at: Option<String>,
    pub state: GraphStepState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `GraphStep`, as the wire has it.
    pub enum GraphStepHold {
        UsageLimit = "usage_limit",
        AgentUnavailable = "agent_unavailable",
        MachineBusy = "machine_busy",
    }
}

literals! {
    /// The contract's `GraphStepState`.
    pub enum GraphStepState {
        Done = "done",
        Running = "running",
        Waiting = "waiting",
        Held = "held",
        Failed = "failed",
        Cancelled = "cancelled",
        Next = "next",
    }
}

/// What `HandOverHeld` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HandOverHeldPayload {
    #[serde(rename = "accountId", default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for HandOverHeldPayload {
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

/// The contract's `Handed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Handed {
    pub files: Vec<HandedFile>,
    pub pictures: Vec<Picture>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Handed`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HandedFile {
    pub add: Option<Float>,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `HeardAttention`. Told apart by `_tag`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardAttention by "_tag", open Unknown {
        Nudge(HeardAttentionNudge) = "Nudge",
        Waiting(HeardAttentionWaiting) = "Waiting",
        Working(HeardAttentionWorking) = "Working",
    }
}

/// Part of `HeardAttention`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardAttentionNudge {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::NUDGE }>,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<HeardAttentionNudgeCopy>,
    pub key: String,
    pub kind: HeardAttentionNudgeKind,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardAttention`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardAttentionNudgeCopy {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<BTreeMap<String, String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `HeardAttention`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum HeardAttentionNudgeKind / Unknown {
        Call = "call",
        Stopped = "stopped",
        Ready = "ready",
    }
}

tagged_union! {
    /// Part of `HeardAttention`, as the wire has it. Told apart by `kind`. A newer workspace may send others: `Unknown` holds it whole.
    pub enum HeardAttentionRequest by "kind", open Unknown {
        AttentionRequest(AttentionRequest) = "permission" | "stuck" | "question" | "checkout",
    }
}

/// Part of `HeardAttention`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardAttentionWaiting {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::WAITING }>,
    pub count: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardAttention`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct HeardAttentionWorking {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::WORKING }>,
    pub working: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `HeardAutomationCard`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardAutomationCard {
    pub ask: Option<HeardAutomationCardAsk>,
    #[serde(rename = "automationId")]
    pub automation_id: String,
    pub definition: HeardAutomationDefinition,
    #[serde(rename = "nextAt")]
    pub next_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    pub state: AutomationState,
    pub was: Option<HeardAutomationDefinition>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `HeardAutomationCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardAutomationCardAsk {
    pub done: bool,
    pub what: HeardAutomationCardAskWhat,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `HeardAutomationCard`, as the wire has it.
    pub enum HeardAutomationCardAskWhat {
        Resume = "resume",
        Run = "run",
    }
}

/// The contract's `HeardAutomationDefinition`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardAutomationDefinition {
    #[serde(rename = "allowEverything")]
    pub allow_everything: bool,
    pub late: AutomationLate,
    pub lead: AutomationStep,
    pub minutes: AutomationMinutes,
    pub name: String,
    pub prompt: String,
    pub schedule: HeardSchedule,
    pub work: AutomationWork,
    pub zone: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `HeardAutomationSummary`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardAutomationSummary {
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
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub prompt: String,
    #[serde(rename = "reviewRequested", default, skip_serializing_if = "Option::is_none")]
    pub review_requested: Option<Flag<true>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    pub schedule: HeardSchedule,
    pub state: AutomationState,
    pub work: HeardAutomationSummaryWork,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `HeardAutomationSummary`, as the wire has it.
    pub enum HeardAutomationSummaryPausedBy {
        Person = "person",
        Itself = "itself",
    }
}

literals! {
    /// Part of `HeardAutomationSummary`, as the wire has it.
    pub enum HeardAutomationSummaryWork {
        Task = "task",
        Review = "review",
    }
}
