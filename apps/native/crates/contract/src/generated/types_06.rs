// Written by apps/native/scripts/contract.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, PublishedRepository to Service.

#[allow(unused_imports)]
use std::collections::BTreeMap;

#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use serde_json::{Map, Value};

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::wire::{Flag, Float, Lit, Never};

/// The contract's `PublishedRepository`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PublishedRepository {
    pub branch: String,
    pub remote: String,
    #[serde(rename = "webUrl")]
    pub web_url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `PushBranch` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PushBranchPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub heads: Vec<PushBranchPayloadHead>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `PushBranchPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PushBranchPayloadHead {
    pub head: String,
    pub repository: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `PushCommit`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PushCommit {
    pub sha: String,
    pub subject: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `PushFromWorker` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PushFromWorkerPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `PushHere` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PushHerePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `Push` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PushPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub head: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `PushRequestItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PushRequestItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: PushRequestItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::PUSH_REQUEST }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `PushRequestItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PushRequestItemContent {
    pub blocked: Option<PushRequestItemContentBlocked>,
    pub commits: Vec<PushCommit>,
    pub count: Float,
    pub head: String,
    pub moved: bool,
    pub product: Product,
    #[serde(rename = "settledAt")]
    pub settled_at: Option<String>,
    pub state: PushRequestItemContentState,
    pub url: String,
    pub r#where: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `PushRequestItem`, as the wire has it.
    pub enum PushRequestItemContentBlocked {
        Rewritten = "rewritten",
        Behind = "behind",
        Unknown = "unknown",
    }
}

literals! {
    /// Part of `PushRequestItem`, as the wire has it.
    pub enum PushRequestItemContentState {
        Open = "open",
        Pushed = "pushed",
        Replaced = "replaced",
        Closed = "closed",
    }
}

/// What `PutCloudEndingAside` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct PutCloudEndingAsidePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `QuestionChoice`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct QuestionChoice {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub value: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `QuestionField`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionField {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    pub id: String,
    pub multiple: bool,
    pub options: Vec<QuestionChoice>,
    pub question: String,
    pub required: bool,
    pub r#type: QuestionFieldType,
    #[serde(rename = "wordsField", default, skip_serializing_if = "Option::is_none")]
    pub words_field: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `QuestionField`, as the wire has it.
    pub enum QuestionFieldType {
        Choice = "choice",
        Text = "text",
        Number = "number",
        Boolean = "boolean",
    }
}

/// The contract's `QuestionItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: QuestionItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::QUESTION }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `QuestionItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionItemContent {
    #[serde(rename = "answeredFrom", default, skip_serializing_if = "Option::is_none")]
    pub answered_from: Option<AnsweredFrom>,
    pub answers: Option<BTreeMap<String, FieldAnswer>>,
    #[serde(rename = "attentionId")]
    pub attention_id: String,
    pub fields: Vec<QuestionField>,
    pub message: String,
    pub state: QuestionItemContentState,
    #[serde(rename = "toolCallId")]
    pub tool_call_id: Option<String>,
    pub withdrawn: Option<QuestionItemContentWithdrawn>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `QuestionItem`, as the wire has it.
    pub enum QuestionItemContentState {
        Open = "open",
        Answered = "answered",
        Withdrawn = "withdrawn",
    }
}

literals! {
    /// Part of `QuestionItem`, as the wire has it.
    pub enum QuestionItemContentWithdrawn {
        Turn = "turn",
        Task = "task",
    }
}

/// The contract's `Queued`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Queued {
    #[serde(rename = "atOnce")]
    pub at_once: i64,
    pub busy: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<PlacesWhy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holders: Option<Vec<Holder>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `QuotedLine`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuotedLine {
    pub kind: QuotedLineKind,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `QuotedLine`, as the wire has it.
    pub enum QuotedLineKind {
        Context = "context",
        Added = "added",
        Removed = "removed",
    }
}

/// What `ReadBackgroundOutput` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadBackgroundOutputPayload {
    pub id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadCanvasPiece` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadCanvasPiecePayload {
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    pub length: i64,
    pub number: i64,
    pub offset: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadCanvasText` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadCanvasTextPayload {
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    pub version: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadCode` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadCodePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    pub path: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadDocument` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadDocumentPayload {
    pub path: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadFilePiece` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadFilePiecePayload {
    pub length: i64,
    pub offset: i64,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<FileSide>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadFolder` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadFolderPayload {
    pub grant: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadHostReach` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadHostReachPayload {
    #[serde(rename = "connectionId")]
    pub connection_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadLaunchOutput` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadLaunchOutputPayload {
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadLaunchPreview` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadLaunchPreviewPayload {
    pub id: String,
    pub method: ReadLaunchPreviewPayloadMethod,
    pub path: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ReadLaunchPreviewPayload`, as the wire has it.
    pub enum ReadLaunchPreviewPayloadMethod {
        Get = "GET",
        Head = "HEAD",
    }
}

/// What `ReadLaunchPreviewSocket` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadLaunchPreviewSocketPayload {
    pub socket: WorkerPreviewSocketId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadOutput` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadOutputPayload {
    #[serde(rename = "itemId")]
    pub item_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadPicture` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadPicturePayload {
    pub digest: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadTable` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadTablePayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<TablePlace>,
    pub path: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadWorkerFile` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadWorkerFilePayload {
    #[serde(rename = "folderId", default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<SnapshotFolderId>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "relativePath")]
    pub relative_path: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReadWorkerSnapshotChunk` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReadWorkerSnapshotChunkPayload {
    #[serde(rename = "folderId")]
    pub folder_id: SnapshotFolderId,
    pub id: WorkerSnapshotId,
    pub offset: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RefreshTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RefreshTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RegisterClientDevice` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegisterClientDevicePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub name: ClientName,
    #[serde(rename = "publicKey")]
    pub public_key: ClientPublicKey,
    pub role: RegisteredClientRole,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RegisteredClient`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegisteredClient {
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "deviceId")]
    pub device_id: ClientDeviceId,
    pub name: ClientName,
    #[serde(rename = "publicKey")]
    pub public_key: ClientPublicKey,
    pub revision: i64,
    #[serde(rename = "revokedAt")]
    pub revoked_at: Option<String>,
    pub role: RegisteredClientRole,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `RegisteredClient`, as the wire has it.
    pub enum RegisteredClientRole {
        PairedDevice = "paired_device",
        Socket = "socket",
    }
}

/// The contract's `RelayHomeName`.
pub type RelayHomeName = String;

/// The contract's `RelayMissed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RelayMissed {
    pub at: i64,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RelayNames`.
pub type RelayNames = Vec<RelayHomeName>;

/// The contract's `RelayReach`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelayReach {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missed: Option<RelayMissed>,
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub state: RelayReachState,
    pub switchable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<RelayStoppedWhy>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// The contract's `RelayReachState`. A newer workspace may send others: `Unknown` holds one.
    pub enum RelayReachState / Unknown {
        Off = "off",
        Connecting = "connecting",
        On = "on",
        SignedOut = "signed_out",
        Copied = "copied",
        Stopped = "stopped",
    }
}

open_literals! {
    /// The contract's `RelayStoppedWhy`. A newer workspace may send others: `Unknown` holds one.
    pub enum RelayStoppedWhy / Unknown {
        Lapsed = "lapsed",
        Removed = "removed",
    }
}

/// The contract's `RelayWorkerName`.
pub type RelayWorkerName = String;

/// What `ReleaseWorkerSnapshot` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReleaseWorkerSnapshotPayload {
    pub id: WorkerSnapshotId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemoveAccount` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoveAccountPayload {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anyway: Option<bool>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemoveAcpConnection` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoveAcpConnectionPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemoveCloudPasskey` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoveCloudPasskeyPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "passkeyId")]
    pub passkey_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemoveCloudPicture` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoveCloudPicturePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemovePreset` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemovePresetPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemoveProject` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoveProjectPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemoveServer` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoveServerPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemoveTaskFolder` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoveTaskFolderPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub seen: Option<FolderHeld>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RemoveWorker` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RemoveWorkerPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "workerId")]
    pub worker_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RenameAccount` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RenameAccountPayload {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RenameProject` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RenameProjectPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub name: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RenameTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RenameTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReopenTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReopenTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReplacePullRequest` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReplacePullRequestPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub head: String,
    pub replaces: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ReportUnreached` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReportUnreachedPayload {
    pub at: i64,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RepositoryAccess`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RepositoryAccess {
    pub fetches: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub repository: String,
    #[serde(rename = "signIn", default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<Vec<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RepositoryConventions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RepositoryConventions {
    pub branch: Option<FoundPattern>,
    pub repository: String,
    pub template: Option<String>,
    pub title: Option<FoundPattern>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RepositoryFilesSetting`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RepositoryFilesSetting {
    #[serde(rename = "pushProtected")]
    pub push_protected: bool,
    #[serde(rename = "writeOpenSpec")]
    pub write_open_spec: bool,
    #[serde(rename = "writeSkills")]
    pub write_skills: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RepositoryFolders`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RepositoryFolders {
    pub folders: Vec<String>,
    pub truncated: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RepositoryHost`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RepositoryHost {
    pub account: Option<RepositoryHostAccount>,
    pub instance: Option<String>,
    pub name: String,
    pub path: String,
    pub product: Option<Product>,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `RepositoryHost`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepositoryHostAccount {
    pub login: String,
    pub state: ConnectionSummaryState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RepositoryOwner`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepositoryOwner {
    pub id: String,
    pub kind: RepositoryOwnerKind,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `RepositoryOwner`, as the wire has it.
    pub enum RepositoryOwnerKind {
        User = "user",
        Organization = "organization",
        Group = "group",
        Workspace = "workspace",
        Project = "project",
    }
}

literals! {
    /// The contract's `RepositoryRole`.
    pub enum RepositoryRole {
        Service = "service",
        Frontend = "frontend",
        Infrastructure = "infrastructure",
        Library = "library",
        Docs = "docs",
        Other = "other",
    }
}

/// The contract's `RepositoryScript`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RepositoryScript {
    pub body: String,
    pub command: String,
    pub name: String,
    pub package: String,
    pub repository: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RepositorySetup`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RepositorySetup {
    pub commands: Vec<String>,
    pub copy: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teardown: Option<Vec<String>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ResetPreset` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ResetPresetPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ResizeTerminal` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ResizeTerminalPayload {
    pub cols: i64,
    pub id: String,
    pub rows: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ResolveConflictsNow` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ResolveConflictsNowPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ResumeTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ResumeTaskPayload {
    #[serde(rename = "agentId", default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub effort: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub model: Option<Option<String>>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ReviewBrief`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewBrief {
    pub additions: Option<i64>,
    pub author: String,
    pub blocking: i64,
    pub deletions: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drafted: Option<bool>,
    pub findings: i64,
    pub number: i64,
    pub outside: bool,
    pub posted: Option<ReviewBriefPosted>,
    pub product: Product,
    pub repository: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<ReviewBriefTrust>,
    pub url: String,
    pub verdict: Option<ReviewVerdict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ReviewBrief`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReviewBriefPosted {
    pub at: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ReviewBrief`, as the wire has it.
    pub enum ReviewBriefTrust {
        Safe = "safe",
        Full = "full",
    }
}

/// The contract's `ReviewComment`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewComment {
    pub body: String,
    pub id: String,
    pub kept: bool,
    pub line: i64,
    pub path: String,
    pub severity: ReviewSeverity,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ReviewDraftCard`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewDraftCard {
    pub account: Option<String>,
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<ReviewDraftCardAutomation>,
    pub comments: Vec<ReviewComment>,
    #[serde(rename = "draftId")]
    pub draft_id: String,
    pub drafter: Option<String>,
    pub error: Option<String>,
    pub fork: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<Vec<ReviewInstructions>>,
    pub number: i64,
    pub outside: bool,
    pub product: Product,
    pub repository: String,
    pub review: Option<ReviewDraftCardReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
    pub state: ReviewDraftState,
    pub suggested: ReviewVerdict,
    pub summary: String,
    pub title: String,
    pub url: String,
    pub verdict: Option<ReviewVerdict>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ReviewDraftCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReviewDraftCardAutomation {
    pub id: String,
    pub name: String,
    #[serde(rename = "postsReviews")]
    pub posts_reviews: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ReviewDraftCard`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReviewDraftCardReview {
    pub at: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ReviewDraftItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewDraftItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: ReviewDraftCard,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::REVIEW_DRAFT }>,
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
    /// The contract's `ReviewDraftState`.
    pub enum ReviewDraftState {
        Pending = "pending",
        Posting = "posting",
        Posted = "posted",
        Failed = "failed",
        Uncertain = "uncertain",
        Discarded = "discarded",
    }
}

/// The contract's `ReviewInstructions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ReviewInstructions {
    pub branch: String,
    pub cut: bool,
    pub path: String,
    pub repository: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `ReviewSeverity`.
    pub enum ReviewSeverity {
        Blocking = "blocking",
        Major = "major",
        Minor = "minor",
        Nit = "nit",
    }
}

literals! {
    /// The contract's `ReviewVerdict`.
    pub enum ReviewVerdict {
        Approve = "approve",
        Changes = "changes",
        Comment = "comment",
    }
}

/// What `RevokeClientDevice` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RevokeClientDevicePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "deviceId")]
    pub device_id: ClientDeviceId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RevokeConnectionDevice` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RevokeConnectionDevicePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "deviceId")]
    pub device_id: ClientDeviceId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RollBackSkill` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RollBackSkillPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `RouteShip` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteShipPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub route: ShipRoute,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `RuleKind`.
    pub enum RuleKind {
        DefaultBranch = "default-branch",
        ForcePush = "force-push",
        ManyBranches = "many-branches",
        DeleteBranch = "delete-branch",
        Deploy = "deploy",
        Outside = "outside",
        Speak = "speak",
    }
}

/// What `RunAutomationNow` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RunAutomationNowPayload {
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

/// What `RunIt` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RunItPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub how: Option<ReviewBriefTrust>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// What `RunIt` answers. Told apart by `kind`.
    pub enum RunItSuccess by "kind", closed {
        Ran(RunItSuccessRan) = "ran",
        Asks(RunItSuccessAsks) = "asks",
    }
}

/// Part of `RunItSuccess`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RunItSuccessAsks {
    pub kind: Lit<{ lit::ASKS }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `RunItSuccess`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunItSuccessRan {
    pub kind: Lit<{ lit::RAN }>,
    pub said: String,
    pub trust: ReviewBriefTrust,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `RunItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RunItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: RunItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::RUN }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `RunItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RunItemContent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub command: String,
    pub ended: Option<RunItemContentEnded>,
    #[serde(rename = "launchId")]
    pub launch_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<RunItemContentRef>,
    #[serde(rename = "runnableId", default, skip_serializing_if = "Option::is_none")]
    pub runnable_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    pub url: Option<String>,
    pub r#where: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `RunItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RunItemContentEnded {
    pub at: String,
    pub code: Option<Float>,
    pub last: Option<String>,
    pub stopped: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `RunItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunItemContentRef {
    pub kind: RunItemContentRefKind,
    pub which: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `RunItem`, as the wire has it.
    pub enum RunItemContentRefKind {
        Branch = "branch",
        PullRequest = "pull_request",
    }
}

/// What `RunProject` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RunProjectPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "pullRequest", default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(rename = "runnableId", default, skip_serializing_if = "Option::is_none")]
    pub runnable_id: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    #[serde(rename = "threadId")]
    pub thread_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `Runnable`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Runnable {
    pub command: String,
    pub from: RunnableFrom,
    pub id: String,
    pub name: Option<String>,
    pub own: bool,
    pub repository: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `Runnable`, as the wire has it.
    pub enum RunnableFrom {
        Repository = "repository",
        Person = "person",
        Coordinator = "coordinator",
        Agent = "agent",
    }
}

/// The contract's `SandboxEdits`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SandboxEdits {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SandboxReachView`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SandboxReachView {
    pub commands: Vec<String>,
    pub edits: SandboxReachViewEdits,
    pub hosts: Vec<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SandboxReachView`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SandboxReachViewEdits {
    pub commands: SandboxEdits,
    pub hosts: SandboxEdits,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SaveAcpConnection` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SaveAcpConnectionPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub connection: AcpConnection,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SaveCanvas` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveCanvasPayload {
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub follow: bool,
    pub how: ArtifactsHow,
    #[serde(rename = "makeHome", default, skip_serializing_if = "Option::is_none")]
    pub make_home: Option<bool>,
    pub path: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SavePreset` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SavePresetPayload {
    #[serde(rename = "asNew", default, skip_serializing_if = "Option::is_none")]
    pub as_new: Option<bool>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<PresetParts>,
    #[serde(rename = "projectOnly", default, skip_serializing_if = "Option::is_none")]
    pub project_only: Option<bool>,
    #[serde(rename = "taskId", default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SavePreset` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SavePresetSuccess {
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SayPresence` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SayPresencePayload {
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(rename = "threadId", default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `Schedule`. Told apart by `every`.
    pub enum Schedule by "every", closed {
        Week(HeardScheduleWeek) = "week",
        Hour(ScheduleHour) = "hour",
        PullRequestOpened(SchedulePullRequestOpened) = "pullRequestOpened",
        ReviewRequested(ScheduleReviewRequested) = "reviewRequested",
        PullRequestPushed(SchedulePullRequestPushed) = "pullRequestPushed",
        ChecksFailed(ScheduleChecksFailed) = "checksFailed",
        PullRequestConflicted(SchedulePullRequestConflicted) = "pullRequestConflicted",
        PullRequestApproved(SchedulePullRequestApproved) = "pullRequestApproved",
        ChangesRequested(ScheduleChangesRequested) = "changesRequested",
        PullRequestCommented(SchedulePullRequestCommented) = "pullRequestCommented",
        Mentioned(ScheduleMentioned) = "mentioned",
        PullRequestMerged(SchedulePullRequestMerged) = "pullRequestMerged",
        PullRequestClosed(SchedulePullRequestClosed) = "pullRequestClosed",
        BranchPushed(ScheduleBranchPushed) = "branchPushed",
        BranchChecksFailed(ScheduleBranchChecksFailed) = "branchChecksFailed",
        IssueOpened(ScheduleIssueOpened) = "issueOpened",
        IssueAssigned(ScheduleIssueAssigned) = "issueAssigned",
        IssueLabeled(ScheduleIssueLabeled) = "issueLabeled",
    }
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleBranchChecksFailed {
    pub every: Lit<{ lit::BRANCH_CHECKS_FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleBranchPushed {
    pub every: Lit<{ lit::BRANCH_PUSHED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleChangesRequested {
    pub every: Lit<{ lit::CHANGES_REQUESTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleChecksFailed {
    pub every: Lit<{ lit::CHECKS_FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ScheduleCloudDeletion` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleCloudDeletionPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `ScheduleCloudDeletion` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleCloudDeletionSuccess {
    #[serde(rename = "dueAt")]
    pub due_at: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleHour {
    pub every: Lit<{ lit::HOUR }>,
    pub minute: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleIssueAssigned {
    pub every: Lit<{ lit::ISSUE_ASSIGNED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleIssueLabeled {
    pub every: Lit<{ lit::ISSUE_LABELED }>,
    pub label: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleIssueOpened {
    pub every: Lit<{ lit::ISSUE_OPENED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleMentioned {
    pub every: Lit<{ lit::MENTIONED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SchedulePullRequestApproved {
    pub every: Lit<{ lit::PULL_REQUEST_APPROVED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SchedulePullRequestClosed {
    pub every: Lit<{ lit::PULL_REQUEST_CLOSED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SchedulePullRequestCommented {
    pub every: Lit<{ lit::PULL_REQUEST_COMMENTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SchedulePullRequestConflicted {
    pub every: Lit<{ lit::PULL_REQUEST_CONFLICTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SchedulePullRequestMerged {
    pub every: Lit<{ lit::PULL_REQUEST_MERGED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SchedulePullRequestOpened {
    pub every: Lit<{ lit::PULL_REQUEST_OPENED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SchedulePullRequestPushed {
    pub every: Lit<{ lit::PULL_REQUEST_PUSHED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `Schedule`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleReviewRequested {
    pub every: Lit<{ lit::REVIEW_REQUESTED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ScreenshotsOnChange`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScreenshotsOnChange {
    pub changed: Float,
    #[serde(rename = "commentUrl")]
    pub comment_url: Option<String>,
    pub failed: Option<String>,
    #[serde(rename = "leftOut")]
    pub left_out: Vec<String>,
    pub standing: ScreenshotsOnChangeStanding,
    pub synced: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ScreenshotsOnChange`, as the wire has it.
    pub enum ScreenshotsOnChangeStanding {
        Unposted = "unposted",
        Posted = "posted",
        Changed = "changed",
    }
}

literals! {
    /// The contract's `SealStyle`.
    pub enum SealStyle {
        Ring = "ring",
        Wax = "wax",
        Colophon = "colophon",
    }
}

/// The contract's `SearchDocument`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchDocument {
    pub body: String,
    #[serde(rename = "changedAt")]
    pub changed_at: String,
    pub id: String,
    #[serde(rename = "itemId")]
    pub item_id: Option<String>,
    pub kind: FinderQueryKind,
    #[serde(rename = "projectId")]
    pub project_id: String,
    pub r#ref: String,
    pub state: String,
    #[serde(rename = "taskId")]
    pub task_id: Option<String>,
    #[serde(rename = "threadId")]
    pub thread_id: Option<String>,
    pub title: String,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SearchDocuments`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SearchDocuments {
    pub documents: Vec<SearchDocument>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexing: Option<bool>,
    pub next: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SearchTasks` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SearchTasksPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(rename = "projectId", default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SeeCanvas` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SeeCanvasPayload {
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub version: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `SeeTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SeeTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What `Send` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SendPayload {
    pub body: String,
    #[serde(rename = "canvasComments", default, skip_serializing_if = "Option::is_none")]
    pub canvas_comments: Option<Vec<SentCanvasComment>>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<LineComments>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictated: Option<bool>,
    pub disposition: Disposition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<SentFiles>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<SentImages>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SentCanvasComment`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SentCanvasComment {
    pub anchor: CanvasAnchor,
    pub body: String,
    #[serde(rename = "canvasId")]
    pub canvas_id: String,
    pub version: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

untagged_union! {
    /// The contract's `SentFile`.
    pub enum SentFile {
        Grant(SentFileGrant),
        Kept(SentFileKept),
    }
}

/// Part of `SentFile`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SentFileGrant {
    pub grant: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SentFile`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SentFileKept {
    pub kept: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SentFiles`.
pub type SentFiles = Vec<SentFile>;

untagged_union! {
    /// The contract's `SentImage`.
    pub enum SentImage {
        Data(SentImageData),
        Digest(SentImageDigest),
    }
}

/// Part of `SentImage`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SentImageData {
    pub data: String,
    pub name: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `SentImage`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct SentImageDigest {
    pub digest: String,
    pub name: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `SentImages`.
pub type SentImages = Vec<SentImage>;

/// The contract's `SentLineComment`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SentLineComment {
    pub code: Vec<QuotedLine>,
    pub end: i64,
    pub id: String,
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

/// The contract's `ServerDetail`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ServerDetail {
    pub files: Vec<ToolFile>,
    pub name: String,
    pub runs: String,
    pub tools: Option<i64>,
    #[serde(rename = "toolsWhy")]
    pub tools_why: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `Service`.
    pub enum Service {
        Github = "github",
        Gitlab = "gitlab",
        Bitbucket = "bitbucket",
        Linear = "linear",
        Jira = "jira",
        Trello = "trello",
        Clickup = "clickup",
    }
}
