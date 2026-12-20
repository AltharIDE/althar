// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types, AbandonTaskPayload to CancelAccountSignInPayload.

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

/// What `AbandonTask` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AbandonTaskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AbandonTaskPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AccessLine`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccessLine {
    pub count: Option<Float>,
    pub fact: Option<String>,
    pub need: AccessNeed,
    pub reason: Option<AccessReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<AccessLineRepository>>,
    pub state: AccessLineRepositoryState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessLine`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccessLineRepository {
    #[serde(rename = "accountPush", default, skip_serializing_if = "Option::is_none")]
    pub account_push: Option<bool>,
    pub path: String,
    pub reason: Option<AccessReason>,
    pub state: AccessLineRepositoryState,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AccessLine`, as the wire has it.
    pub enum AccessLineRepositoryState {
        Ok = "ok",
        No = "no",
        Unknown = "unknown",
    }
}

literals! {
    /// The contract's `AccessNeed`.
    pub enum AccessNeed {
        Server = "server",
        Site = "site",
        Key = "key",
        Account = "account",
        Reach = "reach",
        Push = "push",
        Changes = "changes",
        Checks = "checks",
        Issues = "issues",
        Read = "read",
        Comment = "comment",
        Move = "move",
    }
}

tagged_union! {
    /// The contract's `AccessReason`. Told apart by `kind`.
    pub enum AccessReason by "kind", closed {
        Refused(AccessReasonRefused) = "refused",
        Scope(AccessReasonScope) = "scope",
        Permission(AccessReasonPermission) = "permission",
        Role(AccessReasonRole) = "role",
        Unseen(AccessReasonUnseen) = "unseen",
        NoPush(AccessReasonNoPush) = "no_push",
        NotInstalled(AccessReasonNotInstalled) = "not_installed",
        Restricted(AccessReasonRestricted) = "restricted",
        Sso(AccessReasonSso) = "sso",
        NoCheckRuns(AccessReasonNoCheckRuns) = "no_check_runs",
        Unreadable(AccessReasonUnreadable) = "unreadable",
        Failed(AccessReasonFailed) = "failed",
    }
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonFailed {
    pub kind: Lit<{ lit::FAILED }>,
    pub message: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonNoCheckRuns {
    pub kind: Lit<{ lit::NO_CHECK_RUNS }>,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonNoPush {
    pub kind: Lit<{ lit::NO_PUSH }>,
    pub names: Vec<String>,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonNotInstalled {
    pub kind: Lit<{ lit::NOT_INSTALLED }>,
    pub owner: String,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonPermission {
    pub kind: Lit<{ lit::PERMISSION }>,
    pub permission: String,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonRefused {
    pub kind: Lit<{ lit::REFUSED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonRestricted {
    pub kind: Lit<{ lit::RESTRICTED }>,
    pub owner: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonRole {
    pub kind: Lit<{ lit::ROLE }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    pub role: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonScope {
    pub kind: Lit<{ lit::SCOPE }>,
    pub scope: String,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonSso {
    pub kind: Lit<{ lit::SSO }>,
    pub owner: String,
    pub url: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonUnreadable {
    pub kind: Lit<{ lit::UNREADABLE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccessReason`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccessReasonUnseen {
    pub kind: Lit<{ lit::UNSEEN }>,
    pub names: Vec<String>,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

tagged_union! {
    /// The contract's `AccountSignInState`. Told apart by `state`.
    pub enum AccountSignInState by "state", closed {
        Starting(AccountSignInStateStarting) = "starting",
        Browser(AccountSignInStateBrowser) = "browser",
        Device(AccountSignInStateDevice) = "device",
        Done(AccountSignInStateDone) = "done",
        Failed(AccountSignInStateFailed) = "failed",
    }
}

/// Part of `AccountSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccountSignInStateBrowser {
    pub link: Option<String>,
    pub paste: bool,
    pub refused: Option<String>,
    pub state: Lit<{ lit::BROWSER }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccountSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccountSignInStateDevice {
    pub code: String,
    #[serde(rename = "expiresAt")]
    pub expires_at: String,
    pub page: String,
    pub state: Lit<{ lit::DEVICE }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccountSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccountSignInStateDone {
    pub plan: Option<String>,
    pub state: Lit<{ lit::DONE }>,
    pub who: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccountSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccountSignInStateFailed {
    pub message: String,
    pub state: Lit<{ lit::FAILED }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccountSignInState`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccountSignInStateStarting {
    pub state: Lit<{ lit::STARTING }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AccountStatus`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountStatus {
    #[serde(rename = "adoptedFrom")]
    pub adopted_from: Option<String>,
    #[serde(rename = "endsAt", default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<String>,
    #[serde(rename = "endsSoon", default, skip_serializing_if = "Option::is_none")]
    pub ends_soon: Option<bool>,
    pub home: Option<String>,
    pub id: String,
    pub name: String,
    #[serde(rename = "outUntil")]
    pub out_until: Option<String>,
    #[serde(rename = "paidBy")]
    pub paid_by: AccountStatusPaidBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<AccountStatusProvider>>,
    #[serde(rename = "signIn")]
    pub sign_in: SignIn,
    #[serde(rename = "signInHost", default, skip_serializing_if = "Option::is_none")]
    pub sign_in_host: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AccountStatus`, as the wire has it.
    pub enum AccountStatusPaidBy {
        Plan = "plan",
        Key = "key",
        Unknown = "unknown",
    }
}

/// Part of `AccountStatus`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccountStatusProvider {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pays: Option<AccountStatusProviderPays>,
    #[serde(rename = "refusedAt")]
    pub refused_at: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AccountStatus`, as the wire has it.
    pub enum AccountStatusProviderPays {
        Plan = "plan",
        Key = "key",
    }
}

literals! {
    /// The contract's `AccountStrategy`.
    pub enum AccountStrategy {
        First = "first",
        MostRoom = "most_room",
        LeastRoom = "least_room",
        Random = "random",
        InOrder = "in_order",
    }
}

impl Validate for AccountStrategy {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AccountUsage`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountUsage {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "accountName")]
    pub account_name: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "agentName")]
    pub agent_name: String,
    pub fault: Option<AccountUsageFault>,
    #[serde(rename = "noReading")]
    pub no_reading: Option<String>,
    #[serde(rename = "observedAt")]
    pub observed_at: Option<String>,
    #[serde(rename = "paidBy")]
    pub paid_by: AccountStatusPaidBy,
    pub plan: Option<String>,
    #[serde(rename = "resetSince")]
    pub reset_since: bool,
    #[serde(rename = "resetWindows", default, skip_serializing_if = "Option::is_none")]
    pub reset_windows: Option<Vec<UsageWindow>>,
    pub source: Option<AccountUsageSource>,
    pub windows: Vec<UsageWindow>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccountUsage`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountUsageFault {
    pub kind: UsageFaultKind,
    pub message: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AccountUsage`, as the wire has it.
    pub enum AccountUsageSource {
        Acp = "acp",
        AcpExtension = "acp_extension",
        Agent = "agent",
        Endpoint = "endpoint",
    }
}

/// The contract's `AccountUse`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountUse {
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "accountName")]
    pub account_name: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "agentName")]
    pub agent_name: String,
    #[serde(rename = "byModel", default, skip_serializing_if = "Option::is_none")]
    pub by_model: Option<Vec<AccountUseByModelItem>>,
    pub estimated: bool,
    pub models: Vec<String>,
    #[serde(rename = "paidBy")]
    pub paid_by: AccountStatusProviderPays,
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub several: bool,
    pub spent: Option<Float>,
    pub tokens: Float,
    pub took: Option<Float>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AccountUse`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AccountUseByModelItem {
    pub model: String,
    pub tokens: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AcpCatalog`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AcpCatalog {
    pub connections: Vec<AcpSavedConnection>,
    pub items: Vec<AcpCatalogItem>,
    pub problem: Option<String>,
    pub refreshing: bool,
    pub revision: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AcpCatalogItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AcpCatalogItem {
    pub args: Vec<String>,
    pub command: Option<String>,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
    pub guide: Option<String>,
    pub id: String,
    pub mode: Option<String>,
    #[serde(rename = "modeOption", default, skip_serializing_if = "Option::is_none")]
    pub mode_option: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(rename = "readerMode")]
    pub reader_mode: Option<String>,
    pub source: AcpCatalogItemSource,
    pub version: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AcpCatalog`, as the wire has it.
    pub enum AcpCatalogItemSource {
        Registry = "registry",
        Profile = "profile",
    }
}

/// The contract's `AcpConnection`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AcpConnection {
    pub args: Vec<String>,
    pub command: String,
    #[serde(rename = "effortOption")]
    pub effort_option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<Map<String, Value>>,
    pub held: BTreeMap<String, String>,
    pub id: String,
    pub mode: Option<String>,
    #[serde(rename = "modeOption")]
    pub mode_option: String,
    #[serde(rename = "modelOption")]
    pub model_option: String,
    pub name: String,
    #[serde(rename = "readerMode")]
    pub reader_mode: Option<String>,
    #[serde(rename = "registryId")]
    pub registry_id: Option<String>,
    #[serde(rename = "registryVersion")]
    pub registry_version: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AcpConnection {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("args", || {
            let value = &self.args;
            check::max_items(value.len(), 100, "Expected a value with a length of at most 100")?;
            check::each(value, |item0| {
                check::max_length(item0, 4096, "Expected a value with a length of at most 4096")?;
                Ok(())
            })?;
            Ok(())
        })?;
        check::at("command", || {
            let value = &self.command;
            check::min_length(value, 1, "Expected a value with a length of at least 1")?;
            check::max_length(value, 1000, "Expected a value with a length of at most 1000")?;
            Ok(())
        })?;
        check::at("name", || {
            let value = &self.name;
            check::min_length(value, 1, "Expected a value with a length of at least 1")?;
            check::max_length(value, 160, "Expected a value with a length of at most 160")?;
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `AcpSavedConnection`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AcpSavedConnection {
    pub connection: AcpConnection,
    pub reason: Option<String>,
    pub state: AcpSavedConnectionState,
    pub version: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AcpSavedConnection`, as the wire has it.
    pub enum AcpSavedConnectionState {
        Unchecked = "unchecked",
        Checking = "checking",
        Ready = "ready",
        Failed = "failed",
    }
}

/// What `AddAccount` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AddAccountPayload {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<String>,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AddAccountPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AddParentRemote` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AddParentRemotePayload {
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

impl Validate for AddParentRemotePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AddRepositories` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AddRepositoriesPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub grant: String,
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AddRepositoriesPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AddServer` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AddServerPayload {
    pub agents: Vec<SyncedAgent>,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub server: NewServer,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AddServerPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AddWorker` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AddWorkerPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub name: String,
    #[serde(rename = "publicKey")]
    pub public_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AddWorkerPayload {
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
        check::at("publicKey", || {
            let value = &self.public_key;
            check::max_length(value, 512, "Expected a value with a length of at most 512")?;
            Ok(())
        })?;
        check::at("ssh", || {
            let value = &self.ssh;
            if let Some(item0) = value {
                check::max_length(item0, 255, "Expected a value with a length of at most 255")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `AfterMergeReview`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AfterMergeReview {
    pub findings: Float,
    pub state: AfterMergeReviewState,
    pub url: String,
    pub words: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AfterMergeReview`, as the wire has it.
    pub enum AfterMergeReviewState {
        Running = "running",
        Found = "found",
    }
}

literals! {
    /// The contract's `AfterMergeRule`.
    pub enum AfterMergeRule {
        Major = "major",
        All = "all",
        None = "none",
    }
}

impl Validate for AfterMergeRule {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AgentCommand`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentCommand {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub name: String,
    pub said: String,
    pub skill: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AgentCommands`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentCommands {
    pub commands: Vec<AgentCommand>,
    pub said: bool,
    pub started: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AgentModels`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentModels {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub blocked: Vec<String>,
    pub defaults: Vec<AgentModelsDefault>,
    pub effort: Option<String>,
    pub images: Option<bool>,
    pub model: Option<String>,
    pub models: Vec<AgentModelsModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<bool>,
    pub probing: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AgentModels`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentModelsDefault {
    pub effort: String,
    pub model: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AgentModels`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentModelsModel {
    pub description: Option<String>,
    pub effort: Option<String>,
    pub efforts: Vec<AgentModelsModelEffort>,
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AgentModels`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentModelsModelEffort {
    pub id: String,
    pub name: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AgentStatus`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentStatus {
    pub accounts: Vec<AccountStatus>,
    #[serde(rename = "addsAccounts")]
    pub adds_accounts: bool,
    pub download: Option<AgentStatusDownload>,
    pub guide: Option<String>,
    pub id: String,
    pub installed: bool,
    pub kept: bool,
    pub login: String,
    pub name: String,
    #[serde(rename = "noBuild", default, skip_serializing_if = "Option::is_none")]
    pub no_build: Option<bool>,
    pub problem: Option<String>,
    #[serde(rename = "signIn")]
    pub sign_in: SignIn,
    #[serde(rename = "signsOut", default, skip_serializing_if = "Option::is_none")]
    pub signs_out: Option<bool>,
    pub version: Option<String>,
    pub ways: Vec<AgentStatusWay>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AgentStatus`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentStatusDownload {
    pub installing: bool,
    pub pinned: Option<String>,
    pub size: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AgentStatus`, as the wire has it.
    pub enum AgentStatusWay {
        Browser = "browser",
        Device = "device",
    }
}

impl Validate for AgentStatusWay {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AgentTextItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentTextItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: AgentTextItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: AgentTextItemKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AgentTextItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentTextItemContent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<bool>,
    pub files: Vec<FileMention>,
    pub pictures: Vec<Picture>,
    pub text: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AgentTextItem`, as the wire has it.
    pub enum AgentTextItemKind {
        AgentMessage = "agent_message",
        AgentThought = "agent_thought",
    }
}

/// The contract's `AgentTools`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentTools {
    #[serde(rename = "checkedAt")]
    pub checked_at: Option<String>,
    pub enabled: bool,
    pub places: Vec<AgentToolsPlace>,
    #[serde(rename = "serverSync")]
    pub server_sync: SyncView,
    pub servers: Vec<ToolRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<Vec<SetupPart>>,
    #[serde(rename = "skillSync")]
    pub skill_sync: SyncView,
    pub skills: Vec<ToolRow>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AgentTools`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentToolsPlace {
    pub agent: SyncedAgent,
    pub file: String,
    pub folder: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AgentsAtOnce`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentsAtOnce {
    pub count: AtOnceCount,
    pub machine: AgentsAtOnceMachine,
    pub own: Option<AtOnceCount>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AgentsAtOnce`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentsAtOnceMachine {
    pub cores: i64,
    pub count: AtOnceCount,
    pub memory: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

untagged_union! {
    /// The contract's `AllowedBy`.
    pub enum AllowedBy {
        Kind(AllowedByKind),
        Pattern(AllowedByPattern),
    }
}

/// Part of `AllowedBy`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AllowedByKind {
    pub kind: RuleKind,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AllowedBy`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AllowedByPattern {
    pub r#match: AllowedByPatternMatch,
    pub pattern: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AllowedBy`, as the wire has it.
    pub enum AllowedByPatternMatch {
        Prefix = "prefix",
        Exact = "exact",
    }
}

impl Validate for AllowedByPatternMatch {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

literals! {
    /// The contract's `AlwaysScope`.
    pub enum AlwaysScope {
        Exact = "exact",
        Prefix = "prefix",
        Kind = "kind",
    }
}

impl Validate for AlwaysScope {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AnswerCheckout` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnswerCheckoutPayload {
    pub answer: CheckoutAnswer,
    #[serde(rename = "attentionId")]
    pub attention_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerCheckoutPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `Answer` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnswerPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always: Option<AlwaysScope>,
    #[serde(rename = "attentionId")]
    pub attention_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub decision: AnswerPayloadDecision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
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
    /// Part of `AnswerPayload`, as the wire has it.
    pub enum AnswerPayloadDecision {
        Allow = "allow",
        Reject = "reject",
    }
}

impl Validate for AnswerPayloadDecision {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AnswerQuestion` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AnswerQuestionPayload {
    pub answers: BTreeMap<String, FieldAnswer>,
    #[serde(rename = "attentionId")]
    pub attention_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerQuestionPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AnswerSettingChange` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AnswerSettingChangePayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId")]
    pub item_id: String,
    pub yes: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerSettingChangePayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AnswerStuck` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnswerStuckPayload {
    pub answer: AnswerStuckPayloadAnswer,
    #[serde(rename = "attentionId")]
    pub attention_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerStuckPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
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
    /// Part of `AnswerStuckPayload`, as the wire has it. Told apart by `kind`.
    pub enum AnswerStuckPayloadAnswer by "kind", closed {
        Tell(AnswerStuckPayloadAnswerTell) = "tell",
        Retry(AnswerStuckPayloadAnswerRetry) = "retry",
        Wait(AnswerStuckPayloadAnswerWait) = "wait",
        Abandon(AnswerStuckPayloadAnswerAbandon) = "abandon",
    }
}

impl Validate for AnswerStuckPayloadAnswer {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `AnswerStuckPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AnswerStuckPayloadAnswerAbandon {
    pub kind: Lit<{ lit::ABANDON }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerStuckPayloadAnswerAbandon {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `AnswerStuckPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AnswerStuckPayloadAnswerRetry {
    #[serde(rename = "accountId", default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub kind: Lit<{ lit::RETRY }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerStuckPayloadAnswerRetry {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `AnswerStuckPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AnswerStuckPayloadAnswerTell {
    pub kind: Lit<{ lit::TELL }>,
    pub note: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerStuckPayloadAnswerTell {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `AnswerStuckPayload`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AnswerStuckPayloadAnswerWait {
    pub kind: Lit<{ lit::WAIT }>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerStuckPayloadAnswerWait {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AnswerTaskAsk` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AnswerTaskAskPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "itemId")]
    pub item_id: String,
    pub yes: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AnswerTaskAskPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AnsweredFrom`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnsweredFrom {
    pub device: String,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    pub kind: AnsweredFromKind,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

open_literals! {
    /// Part of `AnsweredFrom`, as the wire has it. A newer workspace may send others: `Unknown` holds one.
    pub enum AnsweredFromKind / Unknown {
        Window = "window",
        PairedDevice = "paired_device",
        Socket = "socket",
        CommandLine = "command_line",
    }
}

/// The contract's `ApiErrorEncoded`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ApiError {
    #[serde(rename = "_tag")]
    pub tag: Lit<{ lit::API_ERROR }>,
    #[serde(rename = "clientVersion", default, skip_serializing_if = "Option::is_none")]
    pub client_version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<ErrorCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub message: String,
    pub reason: String,
    #[serde(rename = "runtimeVersion", default, skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AppSettings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(rename = "agentsAtOnce")]
    pub agents_at_once: AgentsAtOnce,
    #[serde(rename = "automationsPaused")]
    pub automations_paused: bool,
    #[serde(rename = "coAuthor")]
    pub co_author: AppSettingsCoAuthor,
    #[serde(rename = "folderWait")]
    pub folder_wait: FolderWait,
    #[serde(rename = "newProjects")]
    pub new_projects: NewProjectDefaults,
    #[serde(rename = "plansAndReviews")]
    pub plans_and_reviews: PlansAndReviews,
    #[serde(rename = "postTeamReviews")]
    pub post_team_reviews: bool,
    #[serde(rename = "reviewSeal")]
    pub review_seal: AppSettingsReviewSeal,
    #[serde(rename = "runOutside", default, skip_serializing_if = "Option::is_none")]
    pub run_outside: Option<AppSettingsRunOutside>,
    #[serde(rename = "sendMidTurn", default, skip_serializing_if = "Option::is_none")]
    pub send_mid_turn: Option<AppSettingsSendMidTurn>,
    #[serde(rename = "shipRoute", default, skip_serializing_if = "Option::is_none")]
    pub ship_route: Option<ShipRoute>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AppSettings`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AppSettingsCoAuthor {
    pub line: String,
    pub on: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AppSettings`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppSettingsReviewSeal {
    pub on: bool,
    pub style: SealStyle,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AppSettings`, as the wire has it.
    pub enum AppSettingsRunOutside {
        Ask = "ask",
        Safe = "safe",
        Full = "full",
    }
}

impl Validate for AppSettingsRunOutside {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

literals! {
    /// Part of `AppSettings`, as the wire has it.
    pub enum AppSettingsSendMidTurn {
        Queue = "queue",
        Steer = "steer",
    }
}

impl Validate for AppSettingsSendMidTurn {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `ApplyIssueChanges` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ApplyIssueChangesPayload {
    #[serde(rename = "changesId")]
    pub changes_id: String,
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ApplyIssueChangesPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `ApplyPreset` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ApplyPresetPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "planId")]
    pub plan_id: String,
    pub preset: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ApplyPresetPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `ApproveSkill` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ApproveSkillPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    pub id: String,
    pub r#ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace: Option<bool>,
    pub repo: String,
    pub sha: String,
    pub subpath: String,
    #[serde(rename = "treeHash")]
    pub tree_hash: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for ApproveSkillPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `ArrivalItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArrivalItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: ArrivalItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::ARRIVAL }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ArrivalItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArrivalItemContent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<ArrivalItemContentBot>,
    pub failed: Option<Float>,
    pub failing: Vec<String>,
    pub from: Option<String>,
    pub kind: ArrivalItemContentKind,
    pub line: Option<Float>,
    pub logs: Vec<CheckLogShown>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optional: Option<Vec<String>>,
    pub outsider: bool,
    pub passed: Option<Float>,
    pub path: Option<String>,
    pub source: Product,
    pub text: Option<String>,
    pub url: Option<String>,
    pub verdict: Option<ArrivalItemContentVerdict>,
    pub r#where: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ArrivalItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ArrivalItemContentBot {
    pub login: String,
    pub name: String,
    pub trusted: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `ArrivalItem`, as the wire has it.
    pub enum ArrivalItemContentKind {
        Comment = "comment",
        Review = "review",
        Checks = "checks",
        Merged = "merged",
        Closed = "closed",
        Ready = "ready",
    }
}

literals! {
    /// Part of `ArrivalItem`, as the wire has it.
    pub enum ArrivalItemContentVerdict {
        Approved = "approved",
        ChangesRequested = "changes_requested",
        Commented = "commented",
    }
}

/// The contract's `ArtifactChat`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ArtifactChat {
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ArtifactDrawing`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ArtifactDrawing {
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working: Option<bool>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ArtifactItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ArtifactItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: ArtifactItemContent,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::ARTIFACT }>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sequence: Float,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ArtifactItem`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ArtifactItemContent {
    #[serde(rename = "projectId")]
    pub project_id: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    pub version: Option<i64>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `ArtifactsHome`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArtifactsHome {
    pub folder: String,
    pub follow: bool,
    pub how: ArtifactsHow,
    pub repository: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `ArtifactsHow`.
    pub enum ArtifactsHow {
        Pr = "pr",
        Main = "main",
    }
}

impl Validate for ArtifactsHow {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `ArtifactsPlace`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ArtifactsPlace {
    pub guess: Option<ArtifactsPlaceGuess>,
    pub home: Option<ArtifactsHome>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `ArtifactsPlace`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArtifactsPlaceGuess {
    pub folder: String,
    pub follow: bool,
    pub how: ArtifactsHow,
    pub repository: String,
    #[serde(rename = "repositoryId")]
    pub repository_id: String,
    pub why: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AtOnceCount`.
pub type AtOnceCount = i64;

/// What `AttachPullRequest` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AttachPullRequestPayload {
    #[serde(rename = "commandId")]
    pub command_id: CommandId,
    #[serde(rename = "pullRequest")]
    pub pull_request: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<bool>,
    #[serde(rename = "taskId")]
    pub task_id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AttachPullRequestPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// What `AttachTerminal` takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AttachTerminalPayload {
    pub id: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AttachTerminalPayload {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AttachedFile`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttachedFile {
    pub bytes: Float,
    pub entries: Option<Float>,
    pub id: String,
    pub kind: AttachedFileKind,
    #[serde(rename = "mediaType")]
    pub media_type: Option<String>,
    pub name: String,
    pub path: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AttachedFile`, as the wire has it.
    pub enum AttachedFileKind {
        File = "file",
        Folder = "folder",
    }
}

/// The contract's `Attachment`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub kept: Float,
    pub kind: AttachmentKind,
    pub name: String,
    pub own: Float,
    pub source: String,
    pub started: bool,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `Attachment`, as the wire has it.
    pub enum AttachmentKind {
        Attached = "attached",
        Start = "start",
    }
}

/// The contract's `AttentionRequest`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttentionRequest {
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<AttentionRequestQuestion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached: Option<AttentionRequestReached>,
    pub reason: String,
    #[serde(rename = "setAside", default, skip_serializing_if = "Option::is_none")]
    pub set_aside: Option<bool>,
    pub stuck: Option<StuckStep>,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AttentionRequest`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AttentionRequestAlways {
    pub allow: Vec<AlwaysScope>,
    pub command: Option<String>,
    pub deny: Vec<AlwaysScope>,
    pub kind: Option<RuleKind>,
    pub prefix: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AttentionRequest`, as the wire has it.
    pub enum AttentionRequestKind {
        Permission = "permission",
        Stuck = "stuck",
        Question = "question",
        Checkout = "checkout",
    }
}

/// Part of `AttentionRequest`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AttentionRequestQuestion {
    #[serde(rename = "askedBy", default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<AttentionRequestQuestionAskedBy>,
    pub fields: Vec<QuestionField>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AttentionRequest`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AttentionRequestQuestionAskedBy {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `AttentionRequest`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AttentionRequestReached {
    pub at: String,
    pub device: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AutomationDefinition`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationDefinition {
    #[serde(rename = "allowEverything")]
    pub allow_everything: bool,
    pub late: AutomationLate,
    pub lead: AutomationStep,
    pub minutes: AutomationMinutes,
    pub name: String,
    pub prompt: String,
    pub schedule: Schedule,
    pub work: AutomationWork,
    pub zone: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AutomationDefinition {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        check::at("minutes", || {
            let value = &self.minutes;
            check::between(*value as f64, 5.0, 240.0, "Expected a value between 5 and 240")?;
            Ok(())
        })?;
        check::at("name", || {
            let value = &self.name;
            check::min_length(value, 1, "Expected a value with a length of at least 1")?;
            check::max_length(value, 60, "Expected a value with a length of at most 60")?;
            Ok(())
        })?;
        check::at("schedule", || {
            let value = &self.schedule;
            value.validate()?;
            Ok(())
        })?;
        Ok(())
    }
}

/// The contract's `AutomationEnd`.
pub type AutomationEnd = Option<AutomationEnd2>;

literals! {
    /// Part of `AutomationEnd`, as the wire has it.
    pub enum AutomationEnd2 {
        Draft = "draft",
        Ready = "ready",
    }
}

impl Validate for AutomationEnd2 {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AutomationItem`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationItem {
    #[serde(rename = "agentId")]
    pub agent_id: Option<String>,
    pub content: HeardAutomationCard,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub id: String,
    pub kind: Lit<{ lit::AUTOMATION }>,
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
    /// The contract's `AutomationLate`.
    pub enum AutomationLate {
        Once = "once",
        Skip = "skip",
    }
}

impl Validate for AutomationLate {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AutomationMinutes`.
pub type AutomationMinutes = i64;

/// The contract's `AutomationRun`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationRun {
    pub at: String,
    pub cause: AutomationRunCause,
    #[serde(rename = "dueAt")]
    pub due_at: String,
    pub id: String,
    pub reason: Option<String>,
    pub state: AutomationRunState,
    pub subject: Option<String>,
    pub task: Option<AutomationRunTask>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `AutomationRun`, as the wire has it.
    pub enum AutomationRunCause {
        Schedule = "schedule",
        Now = "now",
    }
}

literals! {
    /// Part of `AutomationRun`, as the wire has it.
    pub enum AutomationRunState {
        Starting = "starting",
        Running = "running",
        Made = "made",
        Nothing = "nothing",
        Failed = "failed",
        Missed = "missed",
        Skipped = "skipped",
    }
}

/// Part of `AutomationRun`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AutomationRunTask {
    pub id: String,
    #[serde(rename = "needsYou", default, skip_serializing_if = "Option::is_none")]
    pub needs_you: Option<bool>,
    #[serde(rename = "threadId")]
    pub thread_id: String,
    pub title: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `AutomationSnapshot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationSnapshot {
    pub automation: HeardAutomationView,
    pub cursor: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `AutomationState`.
    pub enum AutomationState {
        Proposed = "proposed",
        On = "on",
        Paused = "paused",
        Deleted = "deleted",
    }
}

/// The contract's `AutomationStep`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AutomationStep {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::wire::tri")]
    pub effort: Option<Option<String>>,
    pub model: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AutomationStep {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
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
    /// The contract's `AutomationWork`. Told apart by `kind`.
    pub enum AutomationWork by "kind", closed {
        Task(AutomationWorkTask) = "task",
        Review(AutomationWorkReview) = "review",
    }
}

impl Validate for AutomationWork {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `AutomationWork`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AutomationWorkReview {
    pub kind: Lit<{ lit::REVIEW }>,
    #[serde(rename = "newPushes", default, skip_serializing_if = "Option::is_none")]
    pub new_pushes: Option<Flag<true>>,
    #[serde(rename = "reviewRequested", default, skip_serializing_if = "Option::is_none")]
    pub review_requested: Option<Flag<true>>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AutomationWorkReview {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Part of `AutomationWork`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AutomationWorkTask {
    pub end: AutomationEnd,
    pub kind: Lit<{ lit::TASK }>,
    pub review: Option<AutomationStep>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Validate for AutomationWorkTask {
    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_object() {
            Ok(())
        } else {
            Err(Invalid::new("Expected object"))
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// The contract's `AutomationsSnapshot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AutomationsSnapshot {
    #[serde(rename = "allPaused")]
    pub all_paused: bool,
    pub automations: Vec<HeardAutomationSummary>,
    pub cursor: i64,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `BackgroundCommand`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BackgroundCommand {
    pub command: String,
    pub ended: Option<BackgroundCommandEnded>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    pub url: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `BackgroundCommand`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BackgroundCommandEnded {
    pub at: String,
    pub code: Option<Float>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// The contract's `BlockerStanding`.
    pub enum BlockerStanding {
        Planned = "planned",
        Working = "working",
        Stuck = "stuck",
        Review = "review",
        Merged = "merged",
        Abandoned = "abandoned",
    }
}

/// The contract's `BoardCall`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardCall {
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<AttentionRequestQuestion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached: Option<BoardCallReached>,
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

/// Part of `BoardCall`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BoardCallReached {
    pub at: String,
    pub device: String,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `BoardSnapshot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BoardSnapshot {
    pub calls: Vec<HeardBoardCall>,
    pub cursor: Cursor,
    #[serde(rename = "settledTotal")]
    pub settled_total: Float,
    pub tasks: Vec<BoardTask>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The contract's `BoardTask`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardTask {
    #[serde(rename = "afterMerge", default, skip_serializing_if = "Option::is_none")]
    pub after_merge: Option<AfterMergeReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<BoardTaskArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<FromAutomation>,
    pub branch: Option<String>,
    pub change: Option<ChangeSummary>,
    #[serde(rename = "changeCount", default, skip_serializing_if = "Option::is_none")]
    pub change_count: Option<i64>,
    #[serde(rename = "changeMarks", default, skip_serializing_if = "Option::is_none")]
    pub change_marks: Option<Vec<BoardTaskChangeMark>>,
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
    pub issues: Option<BoardTaskIssues>,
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

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BoardTaskArtifact {
    #[serde(rename = "canvasId")]
    pub canvas_id: Option<String>,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardTaskChangeMark {
    pub name: String,
    pub stands: BoardTaskChangeMarkStands,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

literals! {
    /// Part of `BoardTask`, as the wire has it.
    pub enum BoardTaskChangeMarkStands {
        Unshipped = "unshipped",
        Draft = "draft",
        Checking = "checking",
        Failing = "failing",
        Ready = "ready",
        Merged = "merged",
        Closed = "closed",
    }
}

/// Part of `BoardTask`, as the wire has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct BoardTaskChanged {
    pub add: Float,
    pub del: Float,
    pub files: Float,
    /// What a newer workspace sends that this client doesn't know, kept so it goes back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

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
