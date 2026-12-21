// Written by apps/native/scripts/contract.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! Every call of the API, as a type naming what it takes and answers, and its rules as data.

#[allow(unused_imports)]
use serde_json::{Map, Value};

use crate::rpc::{Call, CallKind, CallRules, Lane, NoPayload, StreamCall};
#[allow(unused_imports)]
use crate::wire::{Flag, Float, Lit, Never};

/// The API's major version, which the schema was written for: a workspace of another refuses this client.
pub const API_VERSION: i64 = 2;

/// `AbandonTask`. A command; a socket may make it.
pub struct AbandonTask;
impl Call for AbandonTask {
    const RULES: CallRules = CallRules { tag: "AbandonTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AbandonTaskPayload;
    type Success = ();
}

/// `AddAccount`. A command; a socket may make it.
pub struct AddAccount;
impl Call for AddAccount {
    const RULES: CallRules = CallRules { tag: "AddAccount", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AddAccountPayload;
    type Success = super::AccountStatus;
}

/// `AddParentRemote`. A command; a socket may make it.
pub struct AddParentRemote;
impl Call for AddParentRemote {
    const RULES: CallRules = CallRules { tag: "AddParentRemote", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AddParentRemotePayload;
    type Success = ();
}

/// `AddRepositories`. A command; a socket may make it.
pub struct AddRepositories;
impl Call for AddRepositories {
    const RULES: CallRules = CallRules { tag: "AddRepositories", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AddRepositoriesPayload;
    type Success = ();
}

/// `AddServer`. A command; a socket may make it.
pub struct AddServer;
impl Call for AddServer {
    const RULES: CallRules = CallRules { tag: "AddServer", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AddServerPayload;
    type Success = ();
}

/// `AddWorker`. A command; a socket may make it; only the person's own clients may.
pub struct AddWorker;
impl Call for AddWorker {
    const RULES: CallRules = CallRules { tag: "AddWorker", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::AddWorkerPayload;
    type Success = super::WorkerGrant;
}

/// `Answer`. A command; a socket may not make it.
pub struct Answer;
impl Call for Answer {
    const RULES: CallRules = CallRules { tag: "Answer", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AnswerPayload;
    type Success = ();
}

/// `AnswerCheckout`. A command; a socket may not make it.
pub struct AnswerCheckout;
impl Call for AnswerCheckout {
    const RULES: CallRules = CallRules { tag: "AnswerCheckout", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AnswerCheckoutPayload;
    type Success = ();
}

/// `AnswerQuestion`. A command; a socket may not make it.
pub struct AnswerQuestion;
impl Call for AnswerQuestion {
    const RULES: CallRules = CallRules { tag: "AnswerQuestion", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AnswerQuestionPayload;
    type Success = ();
}

/// `AnswerSettingChange`. A command; a socket may not make it.
pub struct AnswerSettingChange;
impl Call for AnswerSettingChange {
    const RULES: CallRules = CallRules { tag: "AnswerSettingChange", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AnswerSettingChangePayload;
    type Success = ();
}

/// `AnswerStuck`. A command; a socket may not make it.
pub struct AnswerStuck;
impl Call for AnswerStuck {
    const RULES: CallRules = CallRules { tag: "AnswerStuck", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AnswerStuckPayload;
    type Success = ();
}

/// `AnswerTaskAsk`. A command; a socket may not make it.
pub struct AnswerTaskAsk;
impl Call for AnswerTaskAsk {
    const RULES: CallRules = CallRules { tag: "AnswerTaskAsk", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AnswerTaskAskPayload;
    type Success = ();
}

/// `ApplyIssueChanges`. A command; a socket may not make it.
pub struct ApplyIssueChanges;
impl Call for ApplyIssueChanges {
    const RULES: CallRules = CallRules { tag: "ApplyIssueChanges", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ApplyIssueChangesPayload;
    type Success = ();
}

/// `ApplyPreset`. A command; a socket may make it.
pub struct ApplyPreset;
impl Call for ApplyPreset {
    const RULES: CallRules = CallRules { tag: "ApplyPreset", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ApplyPresetPayload;
    type Success = String;
}

/// `ApproveSkill`. A command; a socket may make it.
pub struct ApproveSkill;
impl Call for ApproveSkill {
    const RULES: CallRules = CallRules { tag: "ApproveSkill", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ApproveSkillPayload;
    type Success = super::InstalledSkill;
}

/// `AttachPullRequest`. A command; a socket may not make it.
pub struct AttachPullRequest;
impl Call for AttachPullRequest {
    const RULES: CallRules = CallRules { tag: "AttachPullRequest", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AttachPullRequestPayload;
    type Success = super::Attachment;
}

/// `AttachTerminal`. A stream; a socket may make it.
pub struct AttachTerminal;
impl StreamCall for AttachTerminal {
    const RULES: CallRules = CallRules { tag: "AttachTerminal", kind: CallKind::Stream, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::AttachTerminalPayload;
    type Chunk = super::TerminalChunk;
}

/// `BeginApproval`. A call; a socket may make it.
pub struct BeginApproval;
impl Call for BeginApproval {
    const RULES: CallRules = CallRules { tag: "BeginApproval", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::BeginApprovalPayload;
    type Success = super::ApprovalChallenge;
}

/// `BringIn`. A command; a socket may not make it.
pub struct BringIn;
impl Call for BringIn {
    const RULES: CallRules = CallRules { tag: "BringIn", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::BringInPayload;
    type Success = super::BroughtIn;
}

/// `CancelAccountSignIn`. A command; a socket may make it.
pub struct CancelAccountSignIn;
impl Call for CancelAccountSignIn {
    const RULES: CallRules = CallRules { tag: "CancelAccountSignIn", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CancelAccountSignInPayload;
    type Success = ();
}

/// `CancelCloudDeletion`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct CancelCloudDeletion;
impl Call for CancelCloudDeletion {
    const RULES: CallRules = CallRules { tag: "CancelCloudDeletion", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::CancelCloudDeletionPayload;
    type Success = ();
}

/// `CancelCloudSignIn`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct CancelCloudSignIn;
impl Call for CancelCloudSignIn {
    const RULES: CallRules = CallRules { tag: "CancelCloudSignIn", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::CancelCloudSignInPayload;
    type Success = ();
}

/// `CancelSignIn`. A command; a socket may make it.
pub struct CancelSignIn;
impl Call for CancelSignIn {
    const RULES: CallRules = CallRules { tag: "CancelSignIn", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CancelSignInPayload;
    type Success = ();
}

/// `CancelWorkerUpdate`. A command; a socket may make it.
pub struct CancelWorkerUpdate;
impl Call for CancelWorkerUpdate {
    const RULES: CallRules = CallRules { tag: "CancelWorkerUpdate", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CancelWorkerUpdatePayload;
    type Success = ();
}

/// `ChangeAutomation`. A command; a socket may not make it.
pub struct ChangeAutomation;
impl Call for ChangeAutomation {
    const RULES: CallRules = CallRules { tag: "ChangeAutomation", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ChangeAutomationPayload;
    type Success = ();
}

/// `ChangeCloudProfile`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct ChangeCloudProfile;
impl Call for ChangeCloudProfile {
    const RULES: CallRules = CallRules { tag: "ChangeCloudProfile", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::ChangeCloudProfilePayload;
    type Success = super::CloudPerson;
}

/// `ChangeIssueDraft`. A command; a socket may make it.
pub struct ChangeIssueDraft;
impl Call for ChangeIssueDraft {
    const RULES: CallRules = CallRules { tag: "ChangeIssueDraft", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ChangeIssueDraftPayload;
    type Success = ();
}

/// `ChangePlan`. A command; a socket may make it.
pub struct ChangePlan;
impl Call for ChangePlan {
    const RULES: CallRules = CallRules { tag: "ChangePlan", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ChangePlanPayload;
    type Success = ();
}

/// `ChangeReviewDraft`. A command; a socket may make it.
pub struct ChangeReviewDraft;
impl Call for ChangeReviewDraft {
    const RULES: CallRules = CallRules { tag: "ChangeReviewDraft", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ChangeReviewDraftPayload;
    type Success = ();
}

/// `ChangeTeam`. A command; a socket may make it.
pub struct ChangeTeam;
impl Call for ChangeTeam {
    const RULES: CallRules = CallRules { tag: "ChangeTeam", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ChangeTeamPayload;
    type Success = ();
}

/// `CheckAcpConnection`. A command; a socket may make it.
pub struct CheckAcpConnection;
impl Call for CheckAcpConnection {
    const RULES: CallRules = CallRules { tag: "CheckAcpConnection", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CheckAcpConnectionPayload;
    type Success = Float;
}

/// `CheckConnection`. A call; a socket may make it.
pub struct CheckConnection;
impl Call for CheckConnection {
    const RULES: CallRules = CallRules { tag: "CheckConnection", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CheckConnectionPayload;
    type Success = super::ConnectionCheck;
}

/// `CheckServers`. A command; a socket may make it.
pub struct CheckServers;
impl Call for CheckServers {
    const RULES: CallRules = CallRules { tag: "CheckServers", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CheckServersPayload;
    type Success = ();
}

/// `CheckSetup`. A command; a socket may make it.
pub struct CheckSetup;
impl Call for CheckSetup {
    const RULES: CallRules = CallRules { tag: "CheckSetup", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CheckSetupPayload;
    type Success = ();
}

/// `CheckSkillUpdates`. A call; a socket may make it.
pub struct CheckSkillUpdates;
impl Call for CheckSkillUpdates {
    const RULES: CallRules = CallRules { tag: "CheckSkillUpdates", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = Vec<super::SkillUpdate>;
}

/// `CleanUpFolders`. A command; a socket may make it.
pub struct CleanUpFolders;
impl Call for CleanUpFolders {
    const RULES: CallRules = CallRules { tag: "CleanUpFolders", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CleanUpFoldersPayload;
    type Success = super::FoldersFreed;
}

/// `ClearBackground`. A command; a socket may make it.
pub struct ClearBackground;
impl Call for ClearBackground {
    const RULES: CallRules = CallRules { tag: "ClearBackground", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ClearBackgroundPayload;
    type Success = ();
}

/// `ClearLaunch`. A command; a socket may make it.
pub struct ClearLaunch;
impl Call for ClearLaunch {
    const RULES: CallRules = CallRules { tag: "ClearLaunch", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ClearLaunchPayload;
    type Success = ();
}

/// `ClearView`. A command; a socket may make it.
pub struct ClearView;
impl Call for ClearView {
    const RULES: CallRules = CallRules { tag: "ClearView", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ClearViewPayload;
    type Success = ();
}

/// `CloneRepository`. A command; a socket may make it.
pub struct CloneRepository;
impl Call for CloneRepository {
    const RULES: CallRules = CallRules { tag: "CloneRepository", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CloneRepositoryPayload;
    type Success = super::ClonedRepository;
}

/// `CloseLaunchPreviewSocket`. A call; a socket may make it.
pub struct CloseLaunchPreviewSocket;
impl Call for CloseLaunchPreviewSocket {
    const RULES: CallRules = CallRules { tag: "CloseLaunchPreviewSocket", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CloseLaunchPreviewSocketPayload;
    type Success = ();
}

/// `ClosePullRequest`. A command; a socket may not make it.
pub struct ClosePullRequest;
impl Call for ClosePullRequest {
    const RULES: CallRules = CallRules { tag: "ClosePullRequest", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ClosePullRequestPayload;
    type Success = super::ClosePullRequestSuccess;
}

/// `CloseTerminal`. A command; a socket may make it.
pub struct CloseTerminal;
impl Call for CloseTerminal {
    const RULES: CallRules = CallRules { tag: "CloseTerminal", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CloseTerminalPayload;
    type Success = ();
}

/// `CompactContext`. A command; a socket may make it.
pub struct CompactContext;
impl Call for CompactContext {
    const RULES: CallRules = CallRules { tag: "CompactContext", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CompactContextPayload;
    type Success = ();
}

/// `ConfirmApprover`. A command; a socket may make it; only the person's own clients may.
pub struct ConfirmApprover;
impl Call for ConfirmApprover {
    const RULES: CallRules = CallRules { tag: "ConfirmApprover", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::ConfirmApproverPayload;
    type Success = super::Approver;
}

/// `ConfirmCloudIdentity`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct ConfirmCloudIdentity;
impl Call for ConfirmCloudIdentity {
    const RULES: CallRules = CallRules { tag: "ConfirmCloudIdentity", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::ConfirmCloudIdentityPayload;
    type Success = super::ConfirmCloudIdentitySuccess;
}

/// `ConnectCli`. A command; a socket may make it.
pub struct ConnectCli;
impl Call for ConnectCli {
    const RULES: CallRules = CallRules { tag: "ConnectCli", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ConnectCliPayload;
    type Success = super::ConnectionSummary;
}

/// `ConnectToken`. A command; a socket may make it.
pub struct ConnectToken;
impl Call for ConnectToken {
    const RULES: CallRules = CallRules { tag: "ConnectToken", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ConnectTokenPayload;
    type Success = super::ConnectionSummary;
}

/// `CountTableRows`. A call; a socket may make it.
pub struct CountTableRows;
impl Call for CountTableRows {
    const RULES: CallRules = CallRules { tag: "CountTableRows", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CountTableRowsPayload;
    type Success = super::CountTableRowsSuccess;
}

/// `CreateApproverEnrollment`. A call; a socket may make it; only the person's own clients may.
pub struct CreateApproverEnrollment;
impl Call for CreateApproverEnrollment {
    const RULES: CallRules = CallRules { tag: "CreateApproverEnrollment", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::CreateApproverEnrollmentPayload;
    type Success = super::ApproverEnrollment;
}

/// `CreateBranch`. A command; a socket may make it.
pub struct CreateBranch;
impl Call for CreateBranch {
    const RULES: CallRules = CallRules { tag: "CreateBranch", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CreateBranchPayload;
    type Success = String;
}

/// `CreatePairingCode`. A call; a socket may make it; only the person's own clients may.
pub struct CreatePairingCode;
impl Call for CreatePairingCode {
    const RULES: CallRules = CallRules { tag: "CreatePairingCode", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::PairingCodeMade;
}

/// `CreateTask`. A command; a socket may make it.
pub struct CreateTask;
impl Call for CreateTask {
    const RULES: CallRules = CallRules { tag: "CreateTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::CreateTaskPayload;
    type Success = super::TaskSummary;
}

/// `CreateWorkerCode`. A call; a socket may make it; only the person's own clients may.
pub struct CreateWorkerCode;
impl Call for CreateWorkerCode {
    const RULES: CallRules = CallRules { tag: "CreateWorkerCode", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::CreateWorkerCodePayload;
    type Success = super::CreateWorkerCodeSuccess;
}

/// `DeclinePresetOffer`. A command; a socket may make it.
pub struct DeclinePresetOffer;
impl Call for DeclinePresetOffer {
    const RULES: CallRules = CallRules { tag: "DeclinePresetOffer", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DeclinePresetOfferPayload;
    type Success = ();
}

/// `DeclineReview`. A command; a socket may make it.
pub struct DeclineReview;
impl Call for DeclineReview {
    const RULES: CallRules = CallRules { tag: "DeclineReview", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DeclineReviewPayload;
    type Success = ();
}

/// `DeleteAutomation`. A command; a socket may not make it.
pub struct DeleteAutomation;
impl Call for DeleteAutomation {
    const RULES: CallRules = CallRules { tag: "DeleteAutomation", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DeleteAutomationPayload;
    type Success = ();
}

/// `DeleteCanvas`. A command; a socket may not make it.
pub struct DeleteCanvas;
impl Call for DeleteCanvas {
    const RULES: CallRules = CallRules { tag: "DeleteCanvas", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DeleteCanvasPayload;
    type Success = ();
}

/// `DiscardIssueChanges`. A command; a socket may not make it.
pub struct DiscardIssueChanges;
impl Call for DiscardIssueChanges {
    const RULES: CallRules = CallRules { tag: "DiscardIssueChanges", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DiscardIssueChangesPayload;
    type Success = ();
}

/// `DiscardIssueDraft`. A command; a socket may not make it.
pub struct DiscardIssueDraft;
impl Call for DiscardIssueDraft {
    const RULES: CallRules = CallRules { tag: "DiscardIssueDraft", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DiscardIssueDraftPayload;
    type Success = ();
}

/// `DiscardReviewDraft`. A command; a socket may make it.
pub struct DiscardReviewDraft;
impl Call for DiscardReviewDraft {
    const RULES: CallRules = CallRules { tag: "DiscardReviewDraft", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DiscardReviewDraftPayload;
    type Success = ();
}

/// `Disconnect`. A command; a socket may make it.
pub struct Disconnect;
impl Call for Disconnect {
    const RULES: CallRules = CallRules { tag: "Disconnect", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DisconnectPayload;
    type Success = ();
}

/// `DismissSignInEnding`. A command; a socket may make it.
pub struct DismissSignInEnding;
impl Call for DismissSignInEnding {
    const RULES: CallRules = CallRules { tag: "DismissSignInEnding", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DismissSignInEndingPayload;
    type Success = ();
}

/// `DropChange`. A command; a socket may not make it.
pub struct DropChange;
impl Call for DropChange {
    const RULES: CallRules = CallRules { tag: "DropChange", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DropChangePayload;
    type Success = ();
}

/// `DropMove`. A command; a socket may not make it.
pub struct DropMove;
impl Call for DropMove {
    const RULES: CallRules = CallRules { tag: "DropMove", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DropMovePayload;
    type Success = ();
}

/// `DropProjectNote`. A command; a socket may make it.
pub struct DropProjectNote;
impl Call for DropProjectNote {
    const RULES: CallRules = CallRules { tag: "DropProjectNote", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DropProjectNotePayload;
    type Success = ();
}

/// `DropRunnable`. A command; a socket may make it.
pub struct DropRunnable;
impl Call for DropRunnable {
    const RULES: CallRules = CallRules { tag: "DropRunnable", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::DropRunnablePayload;
    type Success = ();
}

/// `EditPreset`. A command; a socket may make it.
pub struct EditPreset;
impl Call for EditPreset {
    const RULES: CallRules = CallRules { tag: "EditPreset", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::EditPresetPayload;
    type Success = ();
}

/// `EditProjectNote`. A command; a socket may make it.
pub struct EditProjectNote;
impl Call for EditProjectNote {
    const RULES: CallRules = CallRules { tag: "EditProjectNote", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::EditProjectNotePayload;
    type Success = ();
}

/// `EndCloudPlace`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct EndCloudPlace;
impl Call for EndCloudPlace {
    const RULES: CallRules = CallRules { tag: "EndCloudPlace", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::EndCloudPlacePayload;
    type Success = ();
}

/// `EnrollApprover`. A command; a socket may make it.
pub struct EnrollApprover;
impl Call for EnrollApprover {
    const RULES: CallRules = CallRules { tag: "EnrollApprover", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::EnrollApproverPayload;
    type Success = super::Approver;
}

/// `FileIssueDraft`. A command; a socket may not make it.
pub struct FileIssueDraft;
impl Call for FileIssueDraft {
    const RULES: CallRules = CallRules { tag: "FileIssueDraft", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::FileIssueDraftPayload;
    type Success = ();
}

/// `FindAccounts`. A call; a socket may make it.
pub struct FindAccounts;
impl Call for FindAccounts {
    const RULES: CallRules = CallRules { tag: "FindAccounts", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::FindAccountsPayload;
    type Success = super::FindAccountsSuccess;
}

/// `FindCode`. A call; a socket may make it.
pub struct FindCode;
impl Call for FindCode {
    const RULES: CallRules = CallRules { tag: "FindCode", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::FindCodePayload;
    type Success = super::FindCodeSuccess;
}

/// `FindProjects`. A call; a socket may make it.
pub struct FindProjects;
impl Call for FindProjects {
    const RULES: CallRules = CallRules { tag: "FindProjects", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::FindProjectsPayload;
    type Success = Vec<String>;
}

/// `FindServer`. A call; a socket may make it.
pub struct FindServer;
impl Call for FindServer {
    const RULES: CallRules = CallRules { tag: "FindServer", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::FindServerPayload;
    type Success = super::FoundServer;
}

/// `FindSkills`. A call; a socket may make it.
pub struct FindSkills;
impl Call for FindSkills {
    const RULES: CallRules = CallRules { tag: "FindSkills", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::FindSkillsPayload;
    type Success = super::SkillsFound;
}

/// `FindWorkspaceFolders`. A call; a socket may make it.
pub struct FindWorkspaceFolders;
impl Call for FindWorkspaceFolders {
    const RULES: CallRules = CallRules { tag: "FindWorkspaceFolders", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::WorkspaceFolders;
}

/// `FixAfterMerge`. A command; a socket may not make it.
pub struct FixAfterMerge;
impl Call for FixAfterMerge {
    const RULES: CallRules = CallRules { tag: "FixAfterMerge", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::FixAfterMergePayload;
    type Success = ();
}

/// `FixWithCoordinator`. A command; a socket may not make it.
pub struct FixWithCoordinator;
impl Call for FixWithCoordinator {
    const RULES: CallRules = CallRules { tag: "FixWithCoordinator", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::FixWithCoordinatorPayload;
    type Success = ();
}

/// `ForgetConversation`. A command; a socket may not make it.
pub struct ForgetConversation;
impl Call for ForgetConversation {
    const RULES: CallRules = CallRules { tag: "ForgetConversation", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ForgetConversationPayload;
    type Success = ();
}

/// `GetAccountSignIn`. A call; a socket may make it.
pub struct GetAccountSignIn;
impl Call for GetAccountSignIn {
    const RULES: CallRules = CallRules { tag: "GetAccountSignIn", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetAccountSignInPayload;
    type Success = super::AccountSignInState;
}

/// `GetAgentCatalog`. A call; a socket may make it.
pub struct GetAgentCatalog;
impl Call for GetAgentCatalog {
    const RULES: CallRules = CallRules { tag: "GetAgentCatalog", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetAgentCatalogPayload;
    type Success = super::AcpCatalog;
}

/// `GetAgentTools`. A call; a socket may make it.
pub struct GetAgentTools;
impl Call for GetAgentTools {
    const RULES: CallRules = CallRules { tag: "GetAgentTools", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetAgentToolsPayload;
    type Success = super::AgentTools;
}

/// `GetArtifactsPlace`. A call; a socket may make it.
pub struct GetArtifactsPlace;
impl Call for GetArtifactsPlace {
    const RULES: CallRules = CallRules { tag: "GetArtifactsPlace", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetArtifactsPlacePayload;
    type Success = super::ArtifactsPlace;
}

/// `GetAutomation`. A call; a socket may make it.
pub struct GetAutomation;
impl Call for GetAutomation {
    const RULES: CallRules = CallRules { tag: "GetAutomation", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetAutomationPayload;
    type Success = super::AutomationSnapshot;
}

/// `GetAutomations`. A call; a socket may make it.
pub struct GetAutomations;
impl Call for GetAutomations {
    const RULES: CallRules = CallRules { tag: "GetAutomations", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetAutomationsPayload;
    type Success = super::AutomationsSnapshot;
}

/// `GetBoard`. A call; a socket may make it; in the background lane.
pub struct GetBoard;
impl Call for GetBoard {
    const RULES: CallRules = CallRules { tag: "GetBoard", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Background };
    type Payload = super::GetBoardPayload;
    type Success = super::BoardSnapshot;
}

/// `GetCanvas`. A call; a socket may make it.
pub struct GetCanvas;
impl Call for GetCanvas {
    const RULES: CallRules = CallRules { tag: "GetCanvas", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetCanvasPayload;
    type Success = super::CanvasDetail;
}

/// `GetCloudAccount`. A call; a socket may not make it; only a window on the workspace's own computer may.
pub struct GetCloudAccount;
impl Call for GetCloudAccount {
    const RULES: CallRules = CallRules { tag: "GetCloudAccount", kind: CallKind::Call, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::CloudAccount;
}

/// `GetCloudPlaces`. A call; a socket may not make it; only a window on the workspace's own computer may.
pub struct GetCloudPlaces;
impl Call for GetCloudPlaces {
    const RULES: CallRules = CallRules { tag: "GetCloudPlaces", kind: CallKind::Call, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = Vec<super::CloudPlace>;
}

/// `GetCloudSignIn`. A call; a socket may not make it; only a window on the workspace's own computer may.
pub struct GetCloudSignIn;
impl Call for GetCloudSignIn {
    const RULES: CallRules = CallRules { tag: "GetCloudSignIn", kind: CallKind::Call, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::GetCloudSignInPayload;
    type Success = super::CloudSignInState;
}

/// `GetCloudSignInWays`. A call; a socket may not make it; only a window on the workspace's own computer may.
pub struct GetCloudSignInWays;
impl Call for GetCloudSignInWays {
    const RULES: CallRules = CallRules { tag: "GetCloudSignInWays", kind: CallKind::Call, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::CloudSignInWays;
}

/// `GetCollections`. A call; a socket may make it; in the background lane.
pub struct GetCollections;
impl Call for GetCollections {
    const RULES: CallRules = CallRules { tag: "GetCollections", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Background };
    type Payload = super::GetCollectionsPayload;
    type Success = super::CollectionsRead;
}

/// `GetConnectGuide`. A call; a socket may make it.
pub struct GetConnectGuide;
impl Call for GetConnectGuide {
    const RULES: CallRules = CallRules { tag: "GetConnectGuide", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetConnectGuidePayload;
    type Success = super::ConnectGuide;
}

/// `GetConnectionInfo`. A call; a socket may make it.
pub struct GetConnectionInfo;
impl Call for GetConnectionInfo {
    const RULES: CallRules = CallRules { tag: "GetConnectionInfo", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::ConnectionInfo;
}

/// `GetCoordinator`. A call; a socket may make it; in the background lane.
pub struct GetCoordinator;
impl Call for GetCoordinator {
    const RULES: CallRules = CallRules { tag: "GetCoordinator", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Background };
    type Payload = super::GetCoordinatorPayload;
    type Success = super::CoordinatorSnapshot;
}

/// `GetFileDiff`. A call; a socket may make it.
pub struct GetFileDiff;
impl Call for GetFileDiff {
    const RULES: CallRules = CallRules { tag: "GetFileDiff", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetFileDiffPayload;
    type Success = super::FileDiff;
}

/// `GetHome`. A call; a socket may make it; in the background lane.
pub struct GetHome;
impl Call for GetHome {
    const RULES: CallRules = CallRules { tag: "GetHome", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Background };
    type Payload = super::GetHomePayload;
    type Success = super::HomeSnapshot;
}

/// `GetInstructions`. A call; a socket may make it.
pub struct GetInstructions;
impl Call for GetInstructions {
    const RULES: CallRules = CallRules { tag: "GetInstructions", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetInstructionsPayload;
    type Success = Vec<super::Instructions>;
}

/// `GetLineComments`. A call; a socket may make it.
pub struct GetLineComments;
impl Call for GetLineComments {
    const RULES: CallRules = CallRules { tag: "GetLineComments", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetLineCommentsPayload;
    type Success = super::TaskLineComments;
}

/// `GetLoad`. A call; a socket may make it.
pub struct GetLoad;
impl Call for GetLoad {
    const RULES: CallRules = CallRules { tag: "GetLoad", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::Load;
}

/// `GetMachine`. A call; a socket may make it.
pub struct GetMachine;
impl Call for GetMachine {
    const RULES: CallRules = CallRules { tag: "GetMachine", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::Machine;
}

/// `GetMissedReports`. A call; a socket may make it.
pub struct GetMissedReports;
impl Call for GetMissedReports {
    const RULES: CallRules = CallRules { tag: "GetMissedReports", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = Vec<super::MissedReports>;
}

/// `GetModelRooms`. A call; a socket may make it.
pub struct GetModelRooms;
impl Call for GetModelRooms {
    const RULES: CallRules = CallRules { tag: "GetModelRooms", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetModelRoomsPayload;
    type Success = Vec<super::ModelRoom>;
}

/// `GetModels`. A call; a socket may make it.
pub struct GetModels;
impl Call for GetModels {
    const RULES: CallRules = CallRules { tag: "GetModels", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = Vec<super::AgentModels>;
}

/// `GetOlderSettled`. A call; a socket may make it.
pub struct GetOlderSettled;
impl Call for GetOlderSettled {
    const RULES: CallRules = CallRules { tag: "GetOlderSettled", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetOlderSettledPayload;
    type Success = super::GetOlderSettledSuccess;
}

/// `GetOwnApprover`. A call; a socket may make it.
pub struct GetOwnApprover;
impl Call for GetOwnApprover {
    const RULES: CallRules = CallRules { tag: "GetOwnApprover", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::GetOwnApproverSuccess;
}

/// `GetOwnApproverEnrollment`. A call; a socket may make it.
pub struct GetOwnApproverEnrollment;
impl Call for GetOwnApproverEnrollment {
    const RULES: CallRules = CallRules { tag: "GetOwnApproverEnrollment", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::GetOwnApproverEnrollmentSuccess;
}

/// `GetPairingStatus`. A call; a socket may make it; only the person's own clients may.
pub struct GetPairingStatus;
impl Call for GetPairingStatus {
    const RULES: CallRules = CallRules { tag: "GetPairingStatus", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::GetPairingStatusPayload;
    type Success = super::PairingStatus;
}

/// `GetPhoneAccess`. A call; a socket may make it; only the person's own clients may.
pub struct GetPhoneAccess;
impl Call for GetPhoneAccess {
    const RULES: CallRules = CallRules { tag: "GetPhoneAccess", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::PhoneAccess;
}

/// `GetPins`. A call; a socket may make it.
pub struct GetPins;
impl Call for GetPins {
    const RULES: CallRules = CallRules { tag: "GetPins", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetPinsPayload;
    type Success = Vec<String>;
}

/// `GetPlaces`. A call; a socket may make it.
pub struct GetPlaces;
impl Call for GetPlaces {
    const RULES: CallRules = CallRules { tag: "GetPlaces", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::Places;
}

/// `GetPlanUsage`. A call; a socket may make it.
pub struct GetPlanUsage;
impl Call for GetPlanUsage {
    const RULES: CallRules = CallRules { tag: "GetPlanUsage", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetPlanUsagePayload;
    type Success = super::PlanUsage;
}

/// `GetProjectNotes`. A call; a socket may make it.
pub struct GetProjectNotes;
impl Call for GetProjectNotes {
    const RULES: CallRules = CallRules { tag: "GetProjectNotes", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetProjectNotesPayload;
    type Success = Vec<super::ProjectNote>;
}

/// `GetProjectPulse`. A call; a socket may make it.
pub struct GetProjectPulse;
impl Call for GetProjectPulse {
    const RULES: CallRules = CallRules { tag: "GetProjectPulse", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetProjectPulsePayload;
    type Success = super::ProjectPulse;
}

/// `GetProjectRules`. A call; a socket may make it.
pub struct GetProjectRules;
impl Call for GetProjectRules {
    const RULES: CallRules = CallRules { tag: "GetProjectRules", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetProjectRulesPayload;
    type Success = super::ProjectRulesView;
}

/// `GetProjectTracker`. A call; a socket may make it.
pub struct GetProjectTracker;
impl Call for GetProjectTracker {
    const RULES: CallRules = CallRules { tag: "GetProjectTracker", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetProjectTrackerPayload;
    type Success = Option<super::ProjectTracker>;
}

/// `GetRelayReach`. A call; a socket may make it; only the person's own clients may.
pub struct GetRelayReach;
impl Call for GetRelayReach {
    const RULES: CallRules = CallRules { tag: "GetRelayReach", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::RelayReach;
}

/// `GetRepositories`. A call; a socket may make it.
pub struct GetRepositories;
impl Call for GetRepositories {
    const RULES: CallRules = CallRules { tag: "GetRepositories", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetRepositoriesPayload;
    type Success = Vec<super::ProjectRepository>;
}

/// `GetRepositoryScripts`. A call; a socket may make it.
pub struct GetRepositoryScripts;
impl Call for GetRepositoryScripts {
    const RULES: CallRules = CallRules { tag: "GetRepositoryScripts", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetRepositoryScriptsPayload;
    type Success = Vec<super::RepositoryScript>;
}

/// `GetRunnableRefs`. A call; a socket may make it.
pub struct GetRunnableRefs;
impl Call for GetRunnableRefs {
    const RULES: CallRules = CallRules { tag: "GetRunnableRefs", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetRunnableRefsPayload;
    type Success = Vec<super::OfferedRefs>;
}

/// `GetSearchDocuments`. A call; a socket may make it.
pub struct GetSearchDocuments;
impl Call for GetSearchDocuments {
    const RULES: CallRules = CallRules { tag: "GetSearchDocuments", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetSearchDocumentsPayload;
    type Success = super::SearchDocuments;
}

/// `GetSearchFiles`. A call; a socket may make it.
pub struct GetSearchFiles;
impl Call for GetSearchFiles {
    const RULES: CallRules = CallRules { tag: "GetSearchFiles", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetSearchFilesPayload;
    type Success = super::GetSearchFilesSuccess;
}

/// `GetServerDetail`. A call; a socket may make it.
pub struct GetServerDetail;
impl Call for GetServerDetail {
    const RULES: CallRules = CallRules { tag: "GetServerDetail", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetServerDetailPayload;
    type Success = super::ServerDetail;
}

/// `GetSettingChanges`. A call; a socket may make it.
pub struct GetSettingChanges;
impl Call for GetSettingChanges {
    const RULES: CallRules = CallRules { tag: "GetSettingChanges", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetSettingChangesPayload;
    type Success = Vec<super::SettingChanged>;
}

/// `GetSettings`. A call; a socket may make it.
pub struct GetSettings;
impl Call for GetSettings {
    const RULES: CallRules = CallRules { tag: "GetSettings", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::AppSettings;
}

/// `GetSignIn`. A call; a socket may make it.
pub struct GetSignIn;
impl Call for GetSignIn {
    const RULES: CallRules = CallRules { tag: "GetSignIn", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetSignInPayload;
    type Success = super::SignInState;
}

/// `GetStorageSize`. A call; a socket may not make it; only a window on the workspace's own computer may.
pub struct GetStorageSize;
impl Call for GetStorageSize {
    const RULES: CallRules = CallRules { tag: "GetStorageSize", kind: CallKind::Call, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::GetStorageSizePayload;
    type Success = super::StorageSize;
}

/// `GetTaskFindings`. A call; a socket may make it.
pub struct GetTaskFindings;
impl Call for GetTaskFindings {
    const RULES: CallRules = CallRules { tag: "GetTaskFindings", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetTaskFindingsPayload;
    type Success = super::TaskFindings;
}

/// `GetTaskFolders`. A call; a socket may make it.
pub struct GetTaskFolders;
impl Call for GetTaskFolders {
    const RULES: CallRules = CallRules { tag: "GetTaskFolders", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::TaskFolders;
}

/// `GetThread`. A call; a socket may make it; in the background lane.
pub struct GetThread;
impl Call for GetThread {
    const RULES: CallRules = CallRules { tag: "GetThread", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Background };
    type Payload = super::GetThreadPayload;
    type Success = super::ThreadSnapshot;
}

/// `GetThreadItem`. A call; a socket may make it; in the background lane.
pub struct GetThreadItem;
impl Call for GetThreadItem {
    const RULES: CallRules = CallRules { tag: "GetThreadItem", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Background };
    type Payload = super::GetThreadItemPayload;
    type Success = Option<super::ThreadItem>;
}

/// `GetThreadItems`. A call; a socket may make it; in the background lane.
pub struct GetThreadItems;
impl Call for GetThreadItems {
    const RULES: CallRules = CallRules { tag: "GetThreadItems", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Background };
    type Payload = super::GetThreadItemsPayload;
    type Success = Vec<super::ThreadItem>;
}

/// `GetVocabulary`. A call; a socket may make it.
pub struct GetVocabulary;
impl Call for GetVocabulary {
    const RULES: CallRules = CallRules { tag: "GetVocabulary", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::GetVocabularyPayload;
    type Success = Vec<String>;
}

/// `GetWorkers`. A call; a socket may make it.
pub struct GetWorkers;
impl Call for GetWorkers {
    const RULES: CallRules = CallRules { tag: "GetWorkers", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::WorkspaceWorkers;
}

/// `GrantWorkspaceFolder`. A call; a socket may make it; only the person's own clients may.
pub struct GrantWorkspaceFolder;
impl Call for GrantWorkspaceFolder {
    const RULES: CallRules = CallRules { tag: "GrantWorkspaceFolder", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::GrantWorkspaceFolderPayload;
    type Success = super::GrantedFolder;
}

/// `HandOverHeld`. A command; a socket may not make it.
pub struct HandOverHeld;
impl Call for HandOverHeld {
    const RULES: CallRules = CallRules { tag: "HandOverHeld", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::HandOverHeldPayload;
    type Success = ();
}

/// `HoldDraft`. A command; a socket may make it.
pub struct HoldDraft;
impl Call for HoldDraft {
    const RULES: CallRules = CallRules { tag: "HoldDraft", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::HoldDraftPayload;
    type Success = ();
}

/// `HoldPlan`. A command; a socket may make it.
pub struct HoldPlan;
impl Call for HoldPlan {
    const RULES: CallRules = CallRules { tag: "HoldPlan", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::HoldPlanPayload;
    type Success = bool;
}

/// `InstallAgent`. A command; a socket may make it.
pub struct InstallAgent;
impl Call for InstallAgent {
    const RULES: CallRules = CallRules { tag: "InstallAgent", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::InstallAgentPayload;
    type Success = ();
}

/// `Interrupt`. A command; a socket may make it.
pub struct Interrupt;
impl Call for Interrupt {
    const RULES: CallRules = CallRules { tag: "Interrupt", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::InterruptPayload;
    type Success = ();
}

/// `IssueDevicePairing`. A command; a socket may make it; only the person's own clients may.
pub struct IssueDevicePairing;
impl Call for IssueDevicePairing {
    const RULES: CallRules = CallRules { tag: "IssueDevicePairing", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::IssueDevicePairingPayload;
    type Success = super::IssueDevicePairingSuccess;
}

/// `JoinChanges`. A command; a socket may not make it.
pub struct JoinChanges;
impl Call for JoinChanges {
    const RULES: CallRules = CallRules { tag: "JoinChanges", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::JoinChangesPayload;
    type Success = ();
}

/// `KeepRunnable`. A command; a socket may make it.
pub struct KeepRunnable;
impl Call for KeepRunnable {
    const RULES: CallRules = CallRules { tag: "KeepRunnable", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::KeepRunnablePayload;
    type Success = super::KeepRunnableSuccess;
}

/// `KeepTaskForLater`. A command; a socket may make it.
pub struct KeepTaskForLater;
impl Call for KeepTaskForLater {
    const RULES: CallRules = CallRules { tag: "KeepTaskForLater", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::KeepTaskForLaterPayload;
    type Success = ();
}

/// `KeepTheModel`. A command; a socket may make it.
pub struct KeepTheModel;
impl Call for KeepTheModel {
    const RULES: CallRules = CallRules { tag: "KeepTheModel", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::KeepTheModelPayload;
    type Success = ();
}

/// `LeaveAfterMerge`. A command; a socket may not make it.
pub struct LeaveAfterMerge;
impl Call for LeaveAfterMerge {
    const RULES: CallRules = CallRules { tag: "LeaveAfterMerge", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::LeaveAfterMergePayload;
    type Success = ();
}

/// `LeaveMergeLine`. A command; a socket may not make it.
pub struct LeaveMergeLine;
impl Call for LeaveMergeLine {
    const RULES: CallRules = CallRules { tag: "LeaveMergeLine", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::LeaveMergeLinePayload;
    type Success = ();
}

/// `LeaveOutCommits`. A command; a socket may not make it.
pub struct LeaveOutCommits;
impl Call for LeaveOutCommits {
    const RULES: CallRules = CallRules { tag: "LeaveOutCommits", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::LeaveOutCommitsPayload;
    type Success = ();
}

/// `LeaveOutRepository`. A command; a socket may make it.
pub struct LeaveOutRepository;
impl Call for LeaveOutRepository {
    const RULES: CallRules = CallRules { tag: "LeaveOutRepository", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::LeaveOutRepositoryPayload;
    type Success = ();
}

/// `LeftHome`. A command; a socket may make it.
pub struct LeftHome;
impl Call for LeftHome {
    const RULES: CallRules = CallRules { tag: "LeftHome", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::LeftHomePayload;
    type Success = ();
}

/// `LineOldestFirst`. A command; a socket may make it.
pub struct LineOldestFirst;
impl Call for LineOldestFirst {
    const RULES: CallRules = CallRules { tag: "LineOldestFirst", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::LineOldestFirstPayload;
    type Success = ();
}

/// `ListAgentCommands`. A call; a socket may make it.
pub struct ListAgentCommands;
impl Call for ListAgentCommands {
    const RULES: CallRules = CallRules { tag: "ListAgentCommands", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListAgentCommandsPayload;
    type Success = super::AgentCommands;
}

/// `ListApprovers`. A call; a socket may make it; only the person's own clients may.
pub struct ListApprovers;
impl Call for ListApprovers {
    const RULES: CallRules = CallRules { tag: "ListApprovers", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::ListApproversSuccess;
}

/// `ListArtifactsDrawing`. A call; a socket may make it.
pub struct ListArtifactsDrawing;
impl Call for ListArtifactsDrawing {
    const RULES: CallRules = CallRules { tag: "ListArtifactsDrawing", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListArtifactsDrawingPayload;
    type Success = Vec<super::ArtifactDrawing>;
}

/// `ListCanvases`. A call; a socket may make it.
pub struct ListCanvases;
impl Call for ListCanvases {
    const RULES: CallRules = CallRules { tag: "ListCanvases", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListCanvasesPayload;
    type Success = Vec<super::CanvasSummary>;
}

/// `ListClientDevices`. A call; a socket may make it; only the person's own clients may.
pub struct ListClientDevices;
impl Call for ListClientDevices {
    const RULES: CallRules = CallRules { tag: "ListClientDevices", kind: CallKind::Call, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::ListClientDevicesPayload;
    type Success = super::ClientPage;
}

/// `ListConnections`. A call; a socket may make it.
pub struct ListConnections;
impl Call for ListConnections {
    const RULES: CallRules = CallRules { tag: "ListConnections", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = ();
    type Success = super::ConnectionList;
}

/// `ListContainers`. A call; a socket may make it.
pub struct ListContainers;
impl Call for ListContainers {
    const RULES: CallRules = CallRules { tag: "ListContainers", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListContainersPayload;
    type Success = Vec<super::TrackerContainer>;
}

/// `ListEditors`. A call; a socket may not make it; only a window on the workspace's own computer may.
pub struct ListEditors;
impl Call for ListEditors {
    const RULES: CallRules = CallRules { tag: "ListEditors", kind: CallKind::Call, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = Vec<super::ListEditorsItem>;
}

/// `ListHostRepositories`. A call; a socket may make it.
pub struct ListHostRepositories;
impl Call for ListHostRepositories {
    const RULES: CallRules = CallRules { tag: "ListHostRepositories", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListHostRepositoriesPayload;
    type Success = Vec<super::HostRepository>;
}

/// `ListIssues`. A call; a socket may make it.
pub struct ListIssues;
impl Call for ListIssues {
    const RULES: CallRules = CallRules { tag: "ListIssues", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListIssuesPayload;
    type Success = super::IssueList;
}

/// `ListLaunches`. A call; a socket may make it.
pub struct ListLaunches;
impl Call for ListLaunches {
    const RULES: CallRules = CallRules { tag: "ListLaunches", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListLaunchesPayload;
    type Success = Vec<super::Launch>;
}

/// `ListPresets`. A call; a socket may make it.
pub struct ListPresets;
impl Call for ListPresets {
    const RULES: CallRules = CallRules { tag: "ListPresets", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListPresetsPayload;
    type Success = Vec<super::Preset>;
}

/// `ListProjectWorkers`. A call; a socket may make it.
pub struct ListProjectWorkers;
impl Call for ListProjectWorkers {
    const RULES: CallRules = CallRules { tag: "ListProjectWorkers", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListProjectWorkersPayload;
    type Success = Vec<super::ProjectWorker>;
}

/// `ListProjects`. A call; a socket may make it; in the background lane.
pub struct ListProjects;
impl Call for ListProjects {
    const RULES: CallRules = CallRules { tag: "ListProjects", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Background };
    type Payload = ();
    type Success = super::ProjectList;
}

/// `ListRepositoryFolders`. A call; a socket may make it.
pub struct ListRepositoryFolders;
impl Call for ListRepositoryFolders {
    const RULES: CallRules = CallRules { tag: "ListRepositoryFolders", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListRepositoryFoldersPayload;
    type Success = super::RepositoryFolders;
}

/// `ListRepositoryOwners`. A call; a socket may make it.
pub struct ListRepositoryOwners;
impl Call for ListRepositoryOwners {
    const RULES: CallRules = CallRules { tag: "ListRepositoryOwners", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListRepositoryOwnersPayload;
    type Success = Vec<super::RepositoryOwner>;
}

/// `ListSkills`. A call; a socket may make it.
pub struct ListSkills;
impl Call for ListSkills {
    const RULES: CallRules = CallRules { tag: "ListSkills", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Success = super::SkillList;
}

/// `ListTasks`. A call; a socket may make it.
pub struct ListTasks;
impl Call for ListTasks {
    const RULES: CallRules = CallRules { tag: "ListTasks", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListTasksPayload;
    type Success = super::TaskList;
}

/// `ListTerminals`. A call; a socket may make it.
pub struct ListTerminals;
impl Call for ListTerminals {
    const RULES: CallRules = CallRules { tag: "ListTerminals", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ListTerminalsPayload;
    type Success = Vec<super::ShownTerminal>;
}

/// `LookElsewhere`. A call; a socket may not make it.
pub struct LookElsewhere;
impl Call for LookElsewhere {
    const RULES: CallRules = CallRules { tag: "LookElsewhere", kind: CallKind::Call, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::LookElsewherePayload;
    type Success = super::Elsewhere;
}

/// `LookForConflicts`. A command; a socket may make it.
pub struct LookForConflicts;
impl Call for LookForConflicts {
    const RULES: CallRules = CallRules { tag: "LookForConflicts", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::LookForConflictsPayload;
    type Success = ();
}

/// `MakeAutomation`. A command; a socket may not make it.
pub struct MakeAutomation;
impl Call for MakeAutomation {
    const RULES: CallRules = CallRules { tag: "MakeAutomation", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MakeAutomationPayload;
    type Success = super::MakeAutomationSuccess;
}

/// `MakeItAFullTask`. A command; a socket may make it.
pub struct MakeItAFullTask;
impl Call for MakeItAFullTask {
    const RULES: CallRules = CallRules { tag: "MakeItAFullTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MakeItAFullTaskPayload;
    type Success = ();
}

/// `MakeRepository`. A call; a socket may make it.
pub struct MakeRepository;
impl Call for MakeRepository {
    const RULES: CallRules = CallRules { tag: "MakeRepository", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MakeRepositoryPayload;
    type Success = super::MadeRepository;
}

/// `MarkReady`. A command; a socket may not make it.
pub struct MarkReady;
impl Call for MarkReady {
    const RULES: CallRules = CallRules { tag: "MarkReady", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MarkReadyPayload;
    type Success = ();
}

/// `MarkTaskDone`. A command; a socket may make it.
pub struct MarkTaskDone;
impl Call for MarkTaskDone {
    const RULES: CallRules = CallRules { tag: "MarkTaskDone", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MarkTaskDonePayload;
    type Success = ();
}

/// `Merge`. A command; a socket may not make it.
pub struct Merge;
impl Call for Merge {
    const RULES: CallRules = CallRules { tag: "Merge", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MergePayload;
    type Success = ();
}

/// `MergeHere`. A command; a socket may not make it.
pub struct MergeHere;
impl Call for MergeHere {
    const RULES: CallRules = CallRules { tag: "MergeHere", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MergeHerePayload;
    type Success = ();
}

/// `MergeNote`. A command; a socket may not make it.
pub struct MergeNote;
impl Call for MergeNote {
    const RULES: CallRules = CallRules { tag: "MergeNote", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MergeNotePayload;
    type Success = super::MergeNoteSuccess;
}

/// `MergeWhenGreen`. A command; a socket may not make it.
pub struct MergeWhenGreen;
impl Call for MergeWhenGreen {
    const RULES: CallRules = CallRules { tag: "MergeWhenGreen", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MergeWhenGreenPayload;
    type Success = ();
}

/// `MoveInLine`. A command; a socket may make it.
pub struct MoveInLine;
impl Call for MoveInLine {
    const RULES: CallRules = CallRules { tag: "MoveInLine", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MoveInLinePayload;
    type Success = ();
}

/// `MoveTask`. A command; a socket may not make it.
pub struct MoveTask;
impl Call for MoveTask {
    const RULES: CallRules = CallRules { tag: "MoveTask", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MoveTaskPayload;
    type Success = super::MoveOutcome;
}

/// `MoveTaskTo`. A command; a socket may make it.
pub struct MoveTaskTo;
impl Call for MoveTaskTo {
    const RULES: CallRules = CallRules { tag: "MoveTaskTo", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::MoveTaskToPayload;
    type Success = super::PlaceOutcome;
}

/// `NewRelayKey`. A command; a socket may make it; only the person's own clients may.
pub struct NewRelayKey;
impl Call for NewRelayKey {
    const RULES: CallRules = CallRules { tag: "NewRelayKey", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::NewRelayKeyPayload;
    type Success = super::RelayReach;
}

/// `OpenChange`. A command; a socket may not make it.
pub struct OpenChange;
impl Call for OpenChange {
    const RULES: CallRules = CallRules { tag: "OpenChange", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::OpenChangePayload;
    type Success = ();
}

/// `OpenCode`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct OpenCode;
impl Call for OpenCode {
    const RULES: CallRules = CallRules { tag: "OpenCode", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::OpenCodePayload;
    type Success = bool;
}

/// `OpenInEditor`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct OpenInEditor;
impl Call for OpenInEditor {
    const RULES: CallRules = CallRules { tag: "OpenInEditor", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::OpenInEditorPayload;
    type Success = bool;
}

/// `OpenLaunchPreviewSocket`. A call; a socket may make it.
pub struct OpenLaunchPreviewSocket;
impl Call for OpenLaunchPreviewSocket {
    const RULES: CallRules = CallRules { tag: "OpenLaunchPreviewSocket", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::OpenLaunchPreviewSocketPayload;
    type Success = super::WorkerPreviewSocketId;
}

/// `OpenProject`. A command; a socket may make it.
pub struct OpenProject;
impl Call for OpenProject {
    const RULES: CallRules = CallRules { tag: "OpenProject", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::OpenProjectPayload;
    type Success = super::ProjectSummary;
}

/// `OpenTerminal`. A command; a socket may make it.
pub struct OpenTerminal;
impl Call for OpenTerminal {
    const RULES: CallRules = CallRules { tag: "OpenTerminal", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::OpenTerminalPayload;
    type Success = super::ShownTerminal;
}

/// `OrderAccounts`. A command; a socket may make it.
pub struct OrderAccounts;
impl Call for OrderAccounts {
    const RULES: CallRules = CallRules { tag: "OrderAccounts", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::OrderAccountsPayload;
    type Success = ();
}

/// `OrderRunnables`. A command; a socket may make it.
pub struct OrderRunnables;
impl Call for OrderRunnables {
    const RULES: CallRules = CallRules { tag: "OrderRunnables", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::OrderRunnablesPayload;
    type Success = ();
}

/// `PasteAccountSignInCode`. A command; a socket may make it.
pub struct PasteAccountSignInCode;
impl Call for PasteAccountSignInCode {
    const RULES: CallRules = CallRules { tag: "PasteAccountSignInCode", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PasteAccountSignInCodePayload;
    type Success = ();
}

/// `PauseAutomation`. A command; a socket may make it.
pub struct PauseAutomation;
impl Call for PauseAutomation {
    const RULES: CallRules = CallRules { tag: "PauseAutomation", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PauseAutomationPayload;
    type Success = ();
}

/// `PickToolWay`. A command; a socket may make it.
pub struct PickToolWay;
impl Call for PickToolWay {
    const RULES: CallRules = CallRules { tag: "PickToolWay", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PickToolWayPayload;
    type Success = ();
}

/// `PinTask`. A command; a socket may make it.
pub struct PinTask;
impl Call for PinTask {
    const RULES: CallRules = CallRules { tag: "PinTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PinTaskPayload;
    type Success = ();
}

/// `PlaceInTask`. A call; a socket may make it.
pub struct PlaceInTask;
impl Call for PlaceInTask {
    const RULES: CallRules = CallRules { tag: "PlaceInTask", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PlaceInTaskPayload;
    type Success = Option<super::EditorPlace>;
}

/// `PlaceOfCode`. A call; a socket may make it.
pub struct PlaceOfCode;
impl Call for PlaceOfCode {
    const RULES: CallRules = CallRules { tag: "PlaceOfCode", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PlaceOfCodePayload;
    type Success = Option<super::EditorPlace>;
}

/// `PlacePlan`. A command; a socket may make it.
pub struct PlacePlan;
impl Call for PlacePlan {
    const RULES: CallRules = CallRules { tag: "PlacePlan", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PlacePlanPayload;
    type Success = bool;
}

/// `PlaceRepository`. A call; a socket may make it.
pub struct PlaceRepository;
impl Call for PlaceRepository {
    const RULES: CallRules = CallRules { tag: "PlaceRepository", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PlaceRepositoryPayload;
    type Success = super::PlacedRepository;
}

/// `PostReviewDraft`. A command; a socket may not make it.
pub struct PostReviewDraft;
impl Call for PostReviewDraft {
    const RULES: CallRules = CallRules { tag: "PostReviewDraft", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PostReviewDraftPayload;
    type Success = ();
}

/// `PostScreenshots`. A command; a socket may not make it.
pub struct PostScreenshots;
impl Call for PostScreenshots {
    const RULES: CallRules = CallRules { tag: "PostScreenshots", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PostScreenshotsPayload;
    type Success = ();
}

/// `PreferIssueCards`. A command; a socket may not make it.
pub struct PreferIssueCards;
impl Call for PreferIssueCards {
    const RULES: CallRules = CallRules { tag: "PreferIssueCards", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PreferIssueCardsPayload;
    type Success = ();
}

/// `PrepareFolder`. A command; a socket may make it.
pub struct PrepareFolder;
impl Call for PrepareFolder {
    const RULES: CallRules = CallRules { tag: "PrepareFolder", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PrepareFolderPayload;
    type Success = super::PreparedFolder;
}

/// `PrepareWorkerSnapshot`. A call; a socket may make it.
pub struct PrepareWorkerSnapshot;
impl Call for PrepareWorkerSnapshot {
    const RULES: CallRules = CallRules { tag: "PrepareWorkerSnapshot", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PrepareWorkerSnapshotPayload;
    type Success = super::WorkerSnapshot;
}

/// `PublishRepository`. A command; a socket may make it.
pub struct PublishRepository;
impl Call for PublishRepository {
    const RULES: CallRules = CallRules { tag: "PublishRepository", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PublishRepositoryPayload;
    type Success = super::PublishedRepository;
}

/// `Push`. A command; a socket may not make it.
pub struct Push;
impl Call for Push {
    const RULES: CallRules = CallRules { tag: "Push", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PushPayload;
    type Success = ();
}

/// `PushBranch`. A command; a socket may not make it.
pub struct PushBranch;
impl Call for PushBranch {
    const RULES: CallRules = CallRules { tag: "PushBranch", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PushBranchPayload;
    type Success = ();
}

/// `PushFromWorker`. A command; a socket may not make it.
pub struct PushFromWorker;
impl Call for PushFromWorker {
    const RULES: CallRules = CallRules { tag: "PushFromWorker", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PushFromWorkerPayload;
    type Success = ();
}

/// `PushHere`. A command; a socket may not make it.
pub struct PushHere;
impl Call for PushHere {
    const RULES: CallRules = CallRules { tag: "PushHere", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::PushHerePayload;
    type Success = ();
}

/// `PutCloudEndingAside`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct PutCloudEndingAside;
impl Call for PutCloudEndingAside {
    const RULES: CallRules = CallRules { tag: "PutCloudEndingAside", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::PutCloudEndingAsidePayload;
    type Success = ();
}

/// `ReadBackgroundOutput`. A call; a socket may make it.
pub struct ReadBackgroundOutput;
impl Call for ReadBackgroundOutput {
    const RULES: CallRules = CallRules { tag: "ReadBackgroundOutput", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadBackgroundOutputPayload;
    type Success = super::OutputText;
}

/// `ReadCanvasPiece`. A call; a socket may make it.
pub struct ReadCanvasPiece;
impl Call for ReadCanvasPiece {
    const RULES: CallRules = CallRules { tag: "ReadCanvasPiece", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadCanvasPiecePayload;
    type Success = super::FilePiece;
}

/// `ReadCanvasText`. A call; a socket may make it.
pub struct ReadCanvasText;
impl Call for ReadCanvasText {
    const RULES: CallRules = CallRules { tag: "ReadCanvasText", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadCanvasTextPayload;
    type Success = super::CanvasText;
}

/// `ReadCode`. A call; a socket may make it.
pub struct ReadCode;
impl Call for ReadCode {
    const RULES: CallRules = CallRules { tag: "ReadCode", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadCodePayload;
    type Success = super::CodeText;
}

/// `ReadDocument`. A call; a socket may make it.
pub struct ReadDocument;
impl Call for ReadDocument {
    const RULES: CallRules = CallRules { tag: "ReadDocument", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadDocumentPayload;
    type Success = super::DocumentText;
}

/// `ReadFilePiece`. A call; a socket may make it.
pub struct ReadFilePiece;
impl Call for ReadFilePiece {
    const RULES: CallRules = CallRules { tag: "ReadFilePiece", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadFilePiecePayload;
    type Success = super::FilePiece;
}

/// `ReadFolder`. A call; a socket may make it.
pub struct ReadFolder;
impl Call for ReadFolder {
    const RULES: CallRules = CallRules { tag: "ReadFolder", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadFolderPayload;
    type Success = super::FolderReading;
}

/// `ReadHostReach`. A call; a socket may make it.
pub struct ReadHostReach;
impl Call for ReadHostReach {
    const RULES: CallRules = CallRules { tag: "ReadHostReach", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadHostReachPayload;
    type Success = super::HostReach;
}

/// `ReadLaunchOutput`. A call; a socket may make it.
pub struct ReadLaunchOutput;
impl Call for ReadLaunchOutput {
    const RULES: CallRules = CallRules { tag: "ReadLaunchOutput", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadLaunchOutputPayload;
    type Success = super::OutputText;
}

/// `ReadLaunchPreview`. A call; a socket may make it.
pub struct ReadLaunchPreview;
impl Call for ReadLaunchPreview {
    const RULES: CallRules = CallRules { tag: "ReadLaunchPreview", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadLaunchPreviewPayload;
    type Success = super::WorkerPreviewResponse;
}

/// `ReadLaunchPreviewSocket`. A stream; a socket may make it.
pub struct ReadLaunchPreviewSocket;
impl StreamCall for ReadLaunchPreviewSocket {
    const RULES: CallRules = CallRules { tag: "ReadLaunchPreviewSocket", kind: CallKind::Stream, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadLaunchPreviewSocketPayload;
    type Chunk = super::WorkerPreviewSocketData;
}

/// `ReadOutput`. A call; a socket may make it.
pub struct ReadOutput;
impl Call for ReadOutput {
    const RULES: CallRules = CallRules { tag: "ReadOutput", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadOutputPayload;
    type Success = super::OutputText;
}

/// `ReadPicture`. A call; a socket may make it.
pub struct ReadPicture;
impl Call for ReadPicture {
    const RULES: CallRules = CallRules { tag: "ReadPicture", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadPicturePayload;
    type Success = super::PictureBytes;
}

/// `ReadTable`. A call; a socket may make it.
pub struct ReadTable;
impl Call for ReadTable {
    const RULES: CallRules = CallRules { tag: "ReadTable", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadTablePayload;
    type Success = super::TablePage;
}

/// `ReadWorkerFile`. A call; a socket may make it.
pub struct ReadWorkerFile;
impl Call for ReadWorkerFile {
    const RULES: CallRules = CallRules { tag: "ReadWorkerFile", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadWorkerFilePayload;
    type Success = super::WorkerFile;
}

/// `ReadWorkerSnapshotChunk`. A call; a socket may make it.
pub struct ReadWorkerSnapshotChunk;
impl Call for ReadWorkerSnapshotChunk {
    const RULES: CallRules = CallRules { tag: "ReadWorkerSnapshotChunk", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReadWorkerSnapshotChunkPayload;
    type Success = super::WorkerSnapshotChunk;
}

/// `RefreshTask`. A command; a socket may make it.
pub struct RefreshTask;
impl Call for RefreshTask {
    const RULES: CallRules = CallRules { tag: "RefreshTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RefreshTaskPayload;
    type Success = ();
}

/// `RegisterClientDevice`. A command; a socket may not make it.
pub struct RegisterClientDevice;
impl Call for RegisterClientDevice {
    const RULES: CallRules = CallRules { tag: "RegisterClientDevice", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RegisterClientDevicePayload;
    type Success = super::RegisteredClient;
}

/// `ReleaseWorkerSnapshot`. A call; a socket may make it.
pub struct ReleaseWorkerSnapshot;
impl Call for ReleaseWorkerSnapshot {
    const RULES: CallRules = CallRules { tag: "ReleaseWorkerSnapshot", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReleaseWorkerSnapshotPayload;
    type Success = ();
}

/// `RemoveAccount`. A command; a socket may make it.
pub struct RemoveAccount;
impl Call for RemoveAccount {
    const RULES: CallRules = CallRules { tag: "RemoveAccount", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RemoveAccountPayload;
    type Success = ();
}

/// `RemoveAcpConnection`. A command; a socket may make it.
pub struct RemoveAcpConnection;
impl Call for RemoveAcpConnection {
    const RULES: CallRules = CallRules { tag: "RemoveAcpConnection", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RemoveAcpConnectionPayload;
    type Success = Float;
}

/// `RemoveCloudPasskey`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct RemoveCloudPasskey;
impl Call for RemoveCloudPasskey {
    const RULES: CallRules = CallRules { tag: "RemoveCloudPasskey", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::RemoveCloudPasskeyPayload;
    type Success = ();
}

/// `RemoveCloudPicture`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct RemoveCloudPicture;
impl Call for RemoveCloudPicture {
    const RULES: CallRules = CallRules { tag: "RemoveCloudPicture", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::RemoveCloudPicturePayload;
    type Success = super::CloudPerson;
}

/// `RemovePreset`. A command; a socket may make it.
pub struct RemovePreset;
impl Call for RemovePreset {
    const RULES: CallRules = CallRules { tag: "RemovePreset", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RemovePresetPayload;
    type Success = ();
}

/// `RemoveProject`. A command; a socket may make it.
pub struct RemoveProject;
impl Call for RemoveProject {
    const RULES: CallRules = CallRules { tag: "RemoveProject", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RemoveProjectPayload;
    type Success = ();
}

/// `RemoveServer`. A command; a socket may make it.
pub struct RemoveServer;
impl Call for RemoveServer {
    const RULES: CallRules = CallRules { tag: "RemoveServer", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RemoveServerPayload;
    type Success = ();
}

/// `RemoveTaskFolder`. A command; a socket may make it.
pub struct RemoveTaskFolder;
impl Call for RemoveTaskFolder {
    const RULES: CallRules = CallRules { tag: "RemoveTaskFolder", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RemoveTaskFolderPayload;
    type Success = super::FoldersFreed;
}

/// `RemoveWorker`. A command; a socket may make it; only the person's own clients may.
pub struct RemoveWorker;
impl Call for RemoveWorker {
    const RULES: CallRules = CallRules { tag: "RemoveWorker", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::RemoveWorkerPayload;
    type Success = ();
}

/// `RenameAccount`. A command; a socket may make it.
pub struct RenameAccount;
impl Call for RenameAccount {
    const RULES: CallRules = CallRules { tag: "RenameAccount", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RenameAccountPayload;
    type Success = ();
}

/// `RenameProject`. A command; a socket may make it.
pub struct RenameProject;
impl Call for RenameProject {
    const RULES: CallRules = CallRules { tag: "RenameProject", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RenameProjectPayload;
    type Success = ();
}

/// `RenameTask`. A command; a socket may make it.
pub struct RenameTask;
impl Call for RenameTask {
    const RULES: CallRules = CallRules { tag: "RenameTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RenameTaskPayload;
    type Success = ();
}

/// `ReopenTask`. A command; a socket may make it.
pub struct ReopenTask;
impl Call for ReopenTask {
    const RULES: CallRules = CallRules { tag: "ReopenTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReopenTaskPayload;
    type Success = ();
}

/// `ReplacePullRequest`. A command; a socket may not make it.
pub struct ReplacePullRequest;
impl Call for ReplacePullRequest {
    const RULES: CallRules = CallRules { tag: "ReplacePullRequest", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReplacePullRequestPayload;
    type Success = ();
}

/// `ReportUnreached`. A command; a socket may make it.
pub struct ReportUnreached;
impl Call for ReportUnreached {
    const RULES: CallRules = CallRules { tag: "ReportUnreached", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ReportUnreachedPayload;
    type Success = ();
}

/// `ResetPreset`. A command; a socket may make it.
pub struct ResetPreset;
impl Call for ResetPreset {
    const RULES: CallRules = CallRules { tag: "ResetPreset", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ResetPresetPayload;
    type Success = ();
}

/// `ResizeTerminal`. A call; a socket may make it.
pub struct ResizeTerminal;
impl Call for ResizeTerminal {
    const RULES: CallRules = CallRules { tag: "ResizeTerminal", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ResizeTerminalPayload;
    type Success = ();
}

/// `ResolveConflictsNow`. A command; a socket may not make it.
pub struct ResolveConflictsNow;
impl Call for ResolveConflictsNow {
    const RULES: CallRules = CallRules { tag: "ResolveConflictsNow", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ResolveConflictsNowPayload;
    type Success = ();
}

/// `ResumeTask`. A command; a socket may make it.
pub struct ResumeTask;
impl Call for ResumeTask {
    const RULES: CallRules = CallRules { tag: "ResumeTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ResumeTaskPayload;
    type Success = ();
}

/// `RevokeApprover`. A command; a socket may make it; only the person's own clients may.
pub struct RevokeApprover;
impl Call for RevokeApprover {
    const RULES: CallRules = CallRules { tag: "RevokeApprover", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::RevokeApproverPayload;
    type Success = ();
}

/// `RevokeClientDevice`. A command; a socket may not make it.
pub struct RevokeClientDevice;
impl Call for RevokeClientDevice {
    const RULES: CallRules = CallRules { tag: "RevokeClientDevice", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RevokeClientDevicePayload;
    type Success = ();
}

/// `RevokeConnectionDevice`. A command; a socket may make it; only the person's own clients may.
pub struct RevokeConnectionDevice;
impl Call for RevokeConnectionDevice {
    const RULES: CallRules = CallRules { tag: "RevokeConnectionDevice", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::RevokeConnectionDevicePayload;
    type Success = ();
}

/// `RevokeOwnApprover`. A command; a socket may make it.
pub struct RevokeOwnApprover;
impl Call for RevokeOwnApprover {
    const RULES: CallRules = CallRules { tag: "RevokeOwnApprover", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RevokeOwnApproverPayload;
    type Success = ();
}

/// `RollBackSkill`. A command; a socket may make it.
pub struct RollBackSkill;
impl Call for RollBackSkill {
    const RULES: CallRules = CallRules { tag: "RollBackSkill", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RollBackSkillPayload;
    type Success = super::InstalledSkill;
}

/// `RouteShip`. A command; a socket may not make it.
pub struct RouteShip;
impl Call for RouteShip {
    const RULES: CallRules = CallRules { tag: "RouteShip", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RouteShipPayload;
    type Success = ();
}

/// `RunAutomationNow`. A command; a socket may not make it.
pub struct RunAutomationNow;
impl Call for RunAutomationNow {
    const RULES: CallRules = CallRules { tag: "RunAutomationNow", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RunAutomationNowPayload;
    type Success = ();
}

/// `RunIt`. A command; a socket may not make it.
pub struct RunIt;
impl Call for RunIt {
    const RULES: CallRules = CallRules { tag: "RunIt", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RunItPayload;
    type Success = super::RunItSuccess;
}

/// `RunProject`. A command; a socket may make it.
pub struct RunProject;
impl Call for RunProject {
    const RULES: CallRules = CallRules { tag: "RunProject", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::RunProjectPayload;
    type Success = super::Launch;
}

/// `SaveAcpConnection`. A command; a socket may make it.
pub struct SaveAcpConnection;
impl Call for SaveAcpConnection {
    const RULES: CallRules = CallRules { tag: "SaveAcpConnection", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SaveAcpConnectionPayload;
    type Success = Float;
}

/// `SaveCanvas`. A command; a socket may not make it.
pub struct SaveCanvas;
impl Call for SaveCanvas {
    const RULES: CallRules = CallRules { tag: "SaveCanvas", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SaveCanvasPayload;
    type Success = ();
}

/// `SavePreset`. A command; a socket may make it.
pub struct SavePreset;
impl Call for SavePreset {
    const RULES: CallRules = CallRules { tag: "SavePreset", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SavePresetPayload;
    type Success = super::SavePresetSuccess;
}

/// `SayPresence`. A call; a socket may make it.
pub struct SayPresence;
impl Call for SayPresence {
    const RULES: CallRules = CallRules { tag: "SayPresence", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SayPresencePayload;
    type Success = ();
}

/// `ScheduleCloudDeletion`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct ScheduleCloudDeletion;
impl Call for ScheduleCloudDeletion {
    const RULES: CallRules = CallRules { tag: "ScheduleCloudDeletion", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::ScheduleCloudDeletionPayload;
    type Success = super::ScheduleCloudDeletionSuccess;
}

/// `SearchTasks`. A call; a socket may make it.
pub struct SearchTasks;
impl Call for SearchTasks {
    const RULES: CallRules = CallRules { tag: "SearchTasks", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SearchTasksPayload;
    type Success = super::FoundTasks;
}

/// `SeeCanvas`. A command; a socket may make it.
pub struct SeeCanvas;
impl Call for SeeCanvas {
    const RULES: CallRules = CallRules { tag: "SeeCanvas", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SeeCanvasPayload;
    type Success = ();
}

/// `SeeTask`. A command; a socket may make it.
pub struct SeeTask;
impl Call for SeeTask {
    const RULES: CallRules = CallRules { tag: "SeeTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SeeTaskPayload;
    type Success = ();
}

/// `Send`. A command; a socket may make it.
pub struct Send;
impl Call for Send {
    const RULES: CallRules = CallRules { tag: "Send", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SendPayload;
    type Success = ();
}

/// `SetAgent`. A command; a socket may make it.
pub struct SetAgent;
impl Call for SetAgent {
    const RULES: CallRules = CallRules { tag: "SetAgent", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetAgentPayload;
    type Success = ();
}

/// `SetAgentOff`. A command; a socket may make it.
pub struct SetAgentOff;
impl Call for SetAgentOff {
    const RULES: CallRules = CallRules { tag: "SetAgentOff", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetAgentOffPayload;
    type Success = ();
}

/// `SetAgentsAtOnce`. A command; a socket may make it.
pub struct SetAgentsAtOnce;
impl Call for SetAgentsAtOnce {
    const RULES: CallRules = CallRules { tag: "SetAgentsAtOnce", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetAgentsAtOncePayload;
    type Success = ();
}

/// `SetArtifactsHome`. A command; a socket may make it.
pub struct SetArtifactsHome;
impl Call for SetArtifactsHome {
    const RULES: CallRules = CallRules { tag: "SetArtifactsHome", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetArtifactsHomePayload;
    type Success = ();
}

/// `SetAutomationPostsReviews`. A command; a socket may not make it.
pub struct SetAutomationPostsReviews;
impl Call for SetAutomationPostsReviews {
    const RULES: CallRules = CallRules { tag: "SetAutomationPostsReviews", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetAutomationPostsReviewsPayload;
    type Success = ();
}

/// `SetAutomationsPaused`. A command; a socket may make it.
pub struct SetAutomationsPaused;
impl Call for SetAutomationsPaused {
    const RULES: CallRules = CallRules { tag: "SetAutomationsPaused", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetAutomationsPausedPayload;
    type Success = ();
}

/// `SetCloudPicture`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct SetCloudPicture;
impl Call for SetCloudPicture {
    const RULES: CallRules = CallRules { tag: "SetCloudPicture", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::SetCloudPicturePayload;
    type Success = super::CloudPerson;
}

/// `SetCoAuthor`. A command; a socket may make it.
pub struct SetCoAuthor;
impl Call for SetCoAuthor {
    const RULES: CallRules = CallRules { tag: "SetCoAuthor", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetCoAuthorPayload;
    type Success = ();
}

/// `SetDefaultEffort`. A command; a socket may make it.
pub struct SetDefaultEffort;
impl Call for SetDefaultEffort {
    const RULES: CallRules = CallRules { tag: "SetDefaultEffort", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetDefaultEffortPayload;
    type Success = ();
}

/// `SetEffort`. A command; a socket may make it.
pub struct SetEffort;
impl Call for SetEffort {
    const RULES: CallRules = CallRules { tag: "SetEffort", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetEffortPayload;
    type Success = ();
}

/// `SetFolderWait`. A command; a socket may make it.
pub struct SetFolderWait;
impl Call for SetFolderWait {
    const RULES: CallRules = CallRules { tag: "SetFolderWait", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetFolderWaitPayload;
    type Success = ();
}

/// `SetInstructions`. A command; a socket may not make it.
pub struct SetInstructions;
impl Call for SetInstructions {
    const RULES: CallRules = CallRules { tag: "SetInstructions", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetInstructionsPayload;
    type Success = ();
}

/// `SetModel`. A command; a socket may make it.
pub struct SetModel;
impl Call for SetModel {
    const RULES: CallRules = CallRules { tag: "SetModel", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetModelPayload;
    type Success = ();
}

/// `SetModelBlocked`. A command; a socket may make it.
pub struct SetModelBlocked;
impl Call for SetModelBlocked {
    const RULES: CallRules = CallRules { tag: "SetModelBlocked", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetModelBlockedPayload;
    type Success = ();
}

/// `SetNewProjectDefaults`. A command; a socket may make it.
pub struct SetNewProjectDefaults;
impl Call for SetNewProjectDefaults {
    const RULES: CallRules = CallRules { tag: "SetNewProjectDefaults", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetNewProjectDefaultsPayload;
    type Success = ();
}

/// `SetPhoneAccess`. A command; a socket may make it; only the person's own clients may.
pub struct SetPhoneAccess;
impl Call for SetPhoneAccess {
    const RULES: CallRules = CallRules { tag: "SetPhoneAccess", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::SetPhoneAccessPayload;
    type Success = super::PhoneAccess;
}

/// `SetPlansAndReviews`. A command; a socket may make it.
pub struct SetPlansAndReviews;
impl Call for SetPlansAndReviews {
    const RULES: CallRules = CallRules { tag: "SetPlansAndReviews", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetPlansAndReviewsPayload;
    type Success = ();
}

/// `SetPostTeamReviews`. A command; a socket may not make it.
pub struct SetPostTeamReviews;
impl Call for SetPostTeamReviews {
    const RULES: CallRules = CallRules { tag: "SetPostTeamReviews", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetPostTeamReviewsPayload;
    type Success = ();
}

/// `SetProjectAccounts`. A command; a socket may make it.
pub struct SetProjectAccounts;
impl Call for SetProjectAccounts {
    const RULES: CallRules = CallRules { tag: "SetProjectAccounts", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetProjectAccountsPayload;
    type Success = ();
}

/// `SetProjectInk`. A command; a socket may make it.
pub struct SetProjectInk;
impl Call for SetProjectInk {
    const RULES: CallRules = CallRules { tag: "SetProjectInk", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetProjectInkPayload;
    type Success = ();
}

/// `SetProjectRules`. A command; a socket may make it.
pub struct SetProjectRules;
impl Call for SetProjectRules {
    const RULES: CallRules = CallRules { tag: "SetProjectRules", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetProjectRulesPayload;
    type Success = super::ProjectRulesView;
}

/// `SetProjectTracker`. A command; a socket may make it.
pub struct SetProjectTracker;
impl Call for SetProjectTracker {
    const RULES: CallRules = CallRules { tag: "SetProjectTracker", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetProjectTrackerPayload;
    type Success = ();
}

/// `SetRelayReach`. A command; a socket may make it; only the person's own clients may.
pub struct SetRelayReach;
impl Call for SetRelayReach {
    const RULES: CallRules = CallRules { tag: "SetRelayReach", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::SetRelayReachPayload;
    type Success = super::RelayReach;
}

/// `SetRepository`. A command; a socket may make it.
pub struct SetRepository;
impl Call for SetRepository {
    const RULES: CallRules = CallRules { tag: "SetRepository", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetRepositoryPayload;
    type Success = ();
}

/// `SetReviewAfterMerge`. A command; a socket may not make it.
pub struct SetReviewAfterMerge;
impl Call for SetReviewAfterMerge {
    const RULES: CallRules = CallRules { tag: "SetReviewAfterMerge", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetReviewAfterMergePayload;
    type Success = ();
}

/// `SetReviewSeal`. A command; a socket may make it.
pub struct SetReviewSeal;
impl Call for SetReviewSeal {
    const RULES: CallRules = CallRules { tag: "SetReviewSeal", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetReviewSealPayload;
    type Success = ();
}

/// `SetReviewSealStyle`. A command; a socket may make it.
pub struct SetReviewSealStyle;
impl Call for SetReviewSealStyle {
    const RULES: CallRules = CallRules { tag: "SetReviewSealStyle", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetReviewSealStylePayload;
    type Success = ();
}

/// `SetRunOutside`. A command; a socket may make it.
pub struct SetRunOutside;
impl Call for SetRunOutside {
    const RULES: CallRules = CallRules { tag: "SetRunOutside", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetRunOutsidePayload;
    type Success = ();
}

/// `SetSendMidTurn`. A command; a socket may make it.
pub struct SetSendMidTurn;
impl Call for SetSendMidTurn {
    const RULES: CallRules = CallRules { tag: "SetSendMidTurn", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetSendMidTurnPayload;
    type Success = ();
}

/// `SetShipRoute`. A command; a socket may make it.
pub struct SetShipRoute;
impl Call for SetShipRoute {
    const RULES: CallRules = CallRules { tag: "SetShipRoute", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetShipRoutePayload;
    type Success = ();
}

/// `SetTaskAllowEverything`. A command; a socket may not make it.
pub struct SetTaskAllowEverything;
impl Call for SetTaskAllowEverything {
    const RULES: CallRules = CallRules { tag: "SetTaskAllowEverything", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetTaskAllowEverythingPayload;
    type Success = ();
}

/// `SetTaskIssuePart`. A command; a socket may not make it.
pub struct SetTaskIssuePart;
impl Call for SetTaskIssuePart {
    const RULES: CallRules = CallRules { tag: "SetTaskIssuePart", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetTaskIssuePartPayload;
    type Success = ();
}

/// `SetTaskResolveConflicts`. A command; a socket may not make it.
pub struct SetTaskResolveConflicts;
impl Call for SetTaskResolveConflicts {
    const RULES: CallRules = CallRules { tag: "SetTaskResolveConflicts", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetTaskResolveConflictsPayload;
    type Success = ();
}

/// `SetThreadGoal`. A command; a socket may make it.
pub struct SetThreadGoal;
impl Call for SetThreadGoal {
    const RULES: CallRules = CallRules { tag: "SetThreadGoal", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetThreadGoalPayload;
    type Success = Option<super::ThreadGoal>;
}

/// `SetToolInProject`. A command; a socket may make it.
pub struct SetToolInProject;
impl Call for SetToolInProject {
    const RULES: CallRules = CallRules { tag: "SetToolInProject", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetToolInProjectPayload;
    type Success = ();
}

/// `SetToolKeptOut`. A command; a socket may make it.
pub struct SetToolKeptOut;
impl Call for SetToolKeptOut {
    const RULES: CallRules = CallRules { tag: "SetToolKeptOut", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetToolKeptOutPayload;
    type Success = ();
}

/// `SetToolRoles`. A command; a socket may make it.
pub struct SetToolRoles;
impl Call for SetToolRoles {
    const RULES: CallRules = CallRules { tag: "SetToolRoles", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetToolRolesPayload;
    type Success = ();
}

/// `SetToolSync`. A command; a socket may make it.
pub struct SetToolSync;
impl Call for SetToolSync {
    const RULES: CallRules = CallRules { tag: "SetToolSync", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetToolSyncPayload;
    type Success = ();
}

/// `SetUsageLimit`. A command; a socket may make it.
pub struct SetUsageLimit;
impl Call for SetUsageLimit {
    const RULES: CallRules = CallRules { tag: "SetUsageLimit", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SetUsageLimitPayload;
    type Success = ();
}

/// `SetWorkerAgentsAtOnce`. A command; a socket may make it; only the person's own clients may.
pub struct SetWorkerAgentsAtOnce;
impl Call for SetWorkerAgentsAtOnce {
    const RULES: CallRules = CallRules { tag: "SetWorkerAgentsAtOnce", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::SetWorkerAgentsAtOncePayload;
    type Success = ();
}

/// `SetWorkerProjects`. A command; a socket may make it; only the person's own clients may.
pub struct SetWorkerProjects;
impl Call for SetWorkerProjects {
    const RULES: CallRules = CallRules { tag: "SetWorkerProjects", kind: CallKind::Command, socket: true, admin: true, here: false, lane: Lane::Immediate };
    type Payload = super::SetWorkerProjectsPayload;
    type Success = ();
}

/// `SettledWithOnePress`. A command; a socket may make it.
pub struct SettledWithOnePress;
impl Call for SettledWithOnePress {
    const RULES: CallRules = CallRules { tag: "SettledWithOnePress", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SettledWithOnePressPayload;
    type Success = ();
}

/// `ShapeTask`. A command; a socket may make it.
pub struct ShapeTask;
impl Call for ShapeTask {
    const RULES: CallRules = CallRules { tag: "ShapeTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ShapeTaskPayload;
    type Success = ();
}

/// `ShelveTask`. A command; a socket may make it.
pub struct ShelveTask;
impl Call for ShelveTask {
    const RULES: CallRules = CallRules { tag: "ShelveTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ShelveTaskPayload;
    type Success = ();
}

/// `Ship`. A command; a socket may not make it.
pub struct Ship;
impl Call for Ship {
    const RULES: CallRules = CallRules { tag: "Ship", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ShipPayload;
    type Success = ();
}

/// `ShowEarlier`. A command; a socket may make it.
pub struct ShowEarlier;
impl Call for ShowEarlier {
    const RULES: CallRules = CallRules { tag: "ShowEarlier", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::ShowEarlierPayload;
    type Success = ();
}

/// `SignInAccount`. A command; a socket may make it.
pub struct SignInAccount;
impl Call for SignInAccount {
    const RULES: CallRules = CallRules { tag: "SignInAccount", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SignInAccountPayload;
    type Success = super::SignInAccountSuccess;
}

/// `SignInToolServer`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct SignInToolServer;
impl Call for SignInToolServer {
    const RULES: CallRules = CallRules { tag: "SignInToolServer", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::SignInToolServerPayload;
    type Success = ();
}

/// `SignOutAccount`. A command; a socket may make it.
pub struct SignOutAccount;
impl Call for SignOutAccount {
    const RULES: CallRules = CallRules { tag: "SignOutAccount", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SignOutAccountPayload;
    type Success = ();
}

/// `SignOutOfCloud`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct SignOutOfCloud;
impl Call for SignOutOfCloud {
    const RULES: CallRules = CallRules { tag: "SignOutOfCloud", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::SignOutOfCloudPayload;
    type Success = ();
}

/// `SkipReview`. A command; a socket may not make it.
pub struct SkipReview;
impl Call for SkipReview {
    const RULES: CallRules = CallRules { tag: "SkipReview", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SkipReviewPayload;
    type Success = ();
}

/// `StageSkill`. A call; a socket may make it.
pub struct StageSkill;
impl Call for StageSkill {
    const RULES: CallRules = CallRules { tag: "StageSkill", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StageSkillPayload;
    type Success = super::SkillReviewCard;
}

/// `StartAccountSignIn`. A command; a socket may make it.
pub struct StartAccountSignIn;
impl Call for StartAccountSignIn {
    const RULES: CallRules = CallRules { tag: "StartAccountSignIn", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StartAccountSignInPayload;
    type Success = super::StartAccountSignInSuccess;
}

/// `StartAnyway`. A command; a socket may make it.
pub struct StartAnyway;
impl Call for StartAnyway {
    const RULES: CallRules = CallRules { tag: "StartAnyway", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StartAnywayPayload;
    type Success = bool;
}

/// `StartCloudSignIn`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct StartCloudSignIn;
impl Call for StartCloudSignIn {
    const RULES: CallRules = CallRules { tag: "StartCloudSignIn", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::StartCloudSignInPayload;
    type Success = super::StartCloudSignInSuccess;
}

/// `StartPlan`. A command; a socket may make it.
pub struct StartPlan;
impl Call for StartPlan {
    const RULES: CallRules = CallRules { tag: "StartPlan", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StartPlanPayload;
    type Success = ();
}

/// `StartSession`. A command; a socket may make it.
pub struct StartSession;
impl Call for StartSession {
    const RULES: CallRules = CallRules { tag: "StartSession", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StartSessionPayload;
    type Success = String;
}

/// `StartSignIn`. A command; a socket may make it.
pub struct StartSignIn;
impl Call for StartSignIn {
    const RULES: CallRules = CallRules { tag: "StartSignIn", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StartSignInPayload;
    type Success = super::SignInStart;
}

/// `StartTask`. A command; a socket may make it.
pub struct StartTask;
impl Call for StartTask {
    const RULES: CallRules = CallRules { tag: "StartTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StartTaskPayload;
    type Success = super::TaskSummary;
}

/// `Status`. A call; a socket may make it.
pub struct Status;
impl Call for Status {
    const RULES: CallRules = CallRules { tag: "Status", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StatusPayload;
    type Success = super::Status;
}

/// `StopBackground`. A command; a socket may make it.
pub struct StopBackground;
impl Call for StopBackground {
    const RULES: CallRules = CallRules { tag: "StopBackground", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopBackgroundPayload;
    type Success = ();
}

/// `StopHelper`. A command; a socket may make it.
pub struct StopHelper;
impl Call for StopHelper {
    const RULES: CallRules = CallRules { tag: "StopHelper", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopHelperPayload;
    type Success = ();
}

/// `StopLaunch`. A command; a socket may make it.
pub struct StopLaunch;
impl Call for StopLaunch {
    const RULES: CallRules = CallRules { tag: "StopLaunch", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopLaunchPayload;
    type Success = ();
}

/// `StopListening`. A command; a socket may make it.
pub struct StopListening;
impl Call for StopListening {
    const RULES: CallRules = CallRules { tag: "StopListening", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopListeningPayload;
    type Success = ();
}

/// `StopRunning`. A command; a socket may make it.
pub struct StopRunning;
impl Call for StopRunning {
    const RULES: CallRules = CallRules { tag: "StopRunning", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopRunningPayload;
    type Success = String;
}

/// `StopSavingCanvas`. A command; a socket may not make it.
pub struct StopSavingCanvas;
impl Call for StopSavingCanvas {
    const RULES: CallRules = CallRules { tag: "StopSavingCanvas", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopSavingCanvasPayload;
    type Success = ();
}

/// `StopSession`. A command; a socket may make it.
pub struct StopSession;
impl Call for StopSession {
    const RULES: CallRules = CallRules { tag: "StopSession", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopSessionPayload;
    type Success = ();
}

/// `StopTask`. A command; a socket may make it.
pub struct StopTask;
impl Call for StopTask {
    const RULES: CallRules = CallRules { tag: "StopTask", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopTaskPayload;
    type Success = ();
}

/// `StopWaiting`. A command; a socket may make it.
pub struct StopWaiting;
impl Call for StopWaiting {
    const RULES: CallRules = CallRules { tag: "StopWaiting", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::StopWaitingPayload;
    type Success = ();
}

/// `SwitchAgent`. A command; a socket may make it.
pub struct SwitchAgent;
impl Call for SwitchAgent {
    const RULES: CallRules = CallRules { tag: "SwitchAgent", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::SwitchAgentPayload;
    type Success = String;
}

/// `TakeBack`. A command; a socket may make it.
pub struct TakeBack;
impl Call for TakeBack {
    const RULES: CallRules = CallRules { tag: "TakeBack", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::TakeBackPayload;
    type Success = ();
}

/// `TrustBot`. A command; a socket may not make it.
pub struct TrustBot;
impl Call for TrustBot {
    const RULES: CallRules = CallRules { tag: "TrustBot", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::TrustBotPayload;
    type Success = ();
}

/// `TryAgain`. A command; a socket may make it.
pub struct TryAgain;
impl Call for TryAgain {
    const RULES: CallRules = CallRules { tag: "TryAgain", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::TryAgainPayload;
    type Success = ();
}

/// `TunePreset`. A command; a socket may make it.
pub struct TunePreset;
impl Call for TunePreset {
    const RULES: CallRules = CallRules { tag: "TunePreset", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::TunePresetPayload;
    type Success = ();
}

/// `TurnOnAutomation`. A command; a socket may not make it.
pub struct TurnOnAutomation;
impl Call for TurnOnAutomation {
    const RULES: CallRules = CallRules { tag: "TurnOnAutomation", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::TurnOnAutomationPayload;
    type Success = ();
}

/// `UndoAutomationChange`. A command; a socket may not make it.
pub struct UndoAutomationChange;
impl Call for UndoAutomationChange {
    const RULES: CallRules = CallRules { tag: "UndoAutomationChange", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::UndoAutomationChangePayload;
    type Success = ();
}

/// `UndoClearView`. A command; a socket may make it.
pub struct UndoClearView;
impl Call for UndoClearView {
    const RULES: CallRules = CallRules { tag: "UndoClearView", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::UndoClearViewPayload;
    type Success = ();
}

/// `UndoSettingChange`. A command; a socket may not make it.
pub struct UndoSettingChange;
impl Call for UndoSettingChange {
    const RULES: CallRules = CallRules { tag: "UndoSettingChange", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::UndoSettingChangePayload;
    type Success = ();
}

/// `UndoTheModelMove`. A command; a socket may make it.
pub struct UndoTheModelMove;
impl Call for UndoTheModelMove {
    const RULES: CallRules = CallRules { tag: "UndoTheModelMove", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::UndoTheModelMovePayload;
    type Success = ();
}

/// `UndoToolSync`. A command; a socket may make it.
pub struct UndoToolSync;
impl Call for UndoToolSync {
    const RULES: CallRules = CallRules { tag: "UndoToolSync", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::UndoToolSyncPayload;
    type Success = ();
}

/// `UndoTurn`. A command; a socket may not make it.
pub struct UndoTurn;
impl Call for UndoTurn {
    const RULES: CallRules = CallRules { tag: "UndoTurn", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::UndoTurnPayload;
    type Success = super::UndoTurnResult;
}

/// `UninstallSkill`. A command; a socket may make it.
pub struct UninstallSkill;
impl Call for UninstallSkill {
    const RULES: CallRules = CallRules { tag: "UninstallSkill", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::UninstallSkillPayload;
    type Success = ();
}

/// `UnlinkCloudProvider`. A command; a socket may not make it; only a window on the workspace's own computer may.
pub struct UnlinkCloudProvider;
impl Call for UnlinkCloudProvider {
    const RULES: CallRules = CallRules { tag: "UnlinkCloudProvider", kind: CallKind::Command, socket: false, admin: false, here: true, lane: Lane::Immediate };
    type Payload = super::UnlinkCloudProviderPayload;
    type Success = ();
}

/// `UpdateWorker`. A command; a socket may make it.
pub struct UpdateWorker;
impl Call for UpdateWorker {
    const RULES: CallRules = CallRules { tag: "UpdateWorker", kind: CallKind::Command, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::UpdateWorkerPayload;
    type Success = ();
}

/// `Watch`. A stream; a socket may make it.
pub struct Watch;
impl StreamCall for Watch {
    const RULES: CallRules = CallRules { tag: "Watch", kind: CallKind::Stream, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::WatchPayload;
    type Chunk = super::HeardEvent;
}

/// `WatchAttention`. A stream; a socket may make it.
pub struct WatchAttention;
impl StreamCall for WatchAttention {
    const RULES: CallRules = CallRules { tag: "WatchAttention", kind: CallKind::Stream, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = NoPayload;
    type Chunk = super::HeardAttention;
}

/// `WatchFrom`. A stream; a socket may make it.
pub struct WatchFrom;
impl StreamCall for WatchFrom {
    const RULES: CallRules = CallRules { tag: "WatchFrom", kind: CallKind::Stream, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::WatchFromPayload;
    type Chunk = super::HeardEvent;
}

/// `WatchLive`. A stream; a socket may make it.
pub struct WatchLive;
impl StreamCall for WatchLive {
    const RULES: CallRules = CallRules { tag: "WatchLive", kind: CallKind::Stream, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::WatchLivePayload;
    type Chunk = super::HeardLiveLaneEvent;
}

/// `WorkToward`. A command; a socket may not make it.
pub struct WorkToward;
impl Call for WorkToward {
    const RULES: CallRules = CallRules { tag: "WorkToward", kind: CallKind::Command, socket: false, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::WorkTowardPayload;
    type Success = Vec<String>;
}

/// `WriteLaunchPreviewSocket`. A call; a socket may make it.
pub struct WriteLaunchPreviewSocket;
impl Call for WriteLaunchPreviewSocket {
    const RULES: CallRules = CallRules { tag: "WriteLaunchPreviewSocket", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::WriteLaunchPreviewSocketPayload;
    type Success = ();
}

/// `WriteTerminal`. A call; a socket may make it.
pub struct WriteTerminal;
impl Call for WriteTerminal {
    const RULES: CallRules = CallRules { tag: "WriteTerminal", kind: CallKind::Call, socket: true, admin: false, here: false, lane: Lane::Immediate };
    type Payload = super::WriteTerminalPayload;
    type Success = ();
}

/// Every call's rules, in the order of their names.
pub static CALLS: [CallRules; 361] = [
    <AbandonTask as Call>::RULES,
    <AddAccount as Call>::RULES,
    <AddParentRemote as Call>::RULES,
    <AddRepositories as Call>::RULES,
    <AddServer as Call>::RULES,
    <AddWorker as Call>::RULES,
    <Answer as Call>::RULES,
    <AnswerCheckout as Call>::RULES,
    <AnswerQuestion as Call>::RULES,
    <AnswerSettingChange as Call>::RULES,
    <AnswerStuck as Call>::RULES,
    <AnswerTaskAsk as Call>::RULES,
    <ApplyIssueChanges as Call>::RULES,
    <ApplyPreset as Call>::RULES,
    <ApproveSkill as Call>::RULES,
    <AttachPullRequest as Call>::RULES,
    <AttachTerminal as StreamCall>::RULES,
    <BeginApproval as Call>::RULES,
    <BringIn as Call>::RULES,
    <CancelAccountSignIn as Call>::RULES,
    <CancelCloudDeletion as Call>::RULES,
    <CancelCloudSignIn as Call>::RULES,
    <CancelSignIn as Call>::RULES,
    <CancelWorkerUpdate as Call>::RULES,
    <ChangeAutomation as Call>::RULES,
    <ChangeCloudProfile as Call>::RULES,
    <ChangeIssueDraft as Call>::RULES,
    <ChangePlan as Call>::RULES,
    <ChangeReviewDraft as Call>::RULES,
    <ChangeTeam as Call>::RULES,
    <CheckAcpConnection as Call>::RULES,
    <CheckConnection as Call>::RULES,
    <CheckServers as Call>::RULES,
    <CheckSetup as Call>::RULES,
    <CheckSkillUpdates as Call>::RULES,
    <CleanUpFolders as Call>::RULES,
    <ClearBackground as Call>::RULES,
    <ClearLaunch as Call>::RULES,
    <ClearView as Call>::RULES,
    <CloneRepository as Call>::RULES,
    <CloseLaunchPreviewSocket as Call>::RULES,
    <ClosePullRequest as Call>::RULES,
    <CloseTerminal as Call>::RULES,
    <CompactContext as Call>::RULES,
    <ConfirmApprover as Call>::RULES,
    <ConfirmCloudIdentity as Call>::RULES,
    <ConnectCli as Call>::RULES,
    <ConnectToken as Call>::RULES,
    <CountTableRows as Call>::RULES,
    <CreateApproverEnrollment as Call>::RULES,
    <CreateBranch as Call>::RULES,
    <CreatePairingCode as Call>::RULES,
    <CreateTask as Call>::RULES,
    <CreateWorkerCode as Call>::RULES,
    <DeclinePresetOffer as Call>::RULES,
    <DeclineReview as Call>::RULES,
    <DeleteAutomation as Call>::RULES,
    <DeleteCanvas as Call>::RULES,
    <DiscardIssueChanges as Call>::RULES,
    <DiscardIssueDraft as Call>::RULES,
    <DiscardReviewDraft as Call>::RULES,
    <Disconnect as Call>::RULES,
    <DismissSignInEnding as Call>::RULES,
    <DropChange as Call>::RULES,
    <DropMove as Call>::RULES,
    <DropProjectNote as Call>::RULES,
    <DropRunnable as Call>::RULES,
    <EditPreset as Call>::RULES,
    <EditProjectNote as Call>::RULES,
    <EndCloudPlace as Call>::RULES,
    <EnrollApprover as Call>::RULES,
    <FileIssueDraft as Call>::RULES,
    <FindAccounts as Call>::RULES,
    <FindCode as Call>::RULES,
    <FindProjects as Call>::RULES,
    <FindServer as Call>::RULES,
    <FindSkills as Call>::RULES,
    <FindWorkspaceFolders as Call>::RULES,
    <FixAfterMerge as Call>::RULES,
    <FixWithCoordinator as Call>::RULES,
    <ForgetConversation as Call>::RULES,
    <GetAccountSignIn as Call>::RULES,
    <GetAgentCatalog as Call>::RULES,
    <GetAgentTools as Call>::RULES,
    <GetArtifactsPlace as Call>::RULES,
    <GetAutomation as Call>::RULES,
    <GetAutomations as Call>::RULES,
    <GetBoard as Call>::RULES,
    <GetCanvas as Call>::RULES,
    <GetCloudAccount as Call>::RULES,
    <GetCloudPlaces as Call>::RULES,
    <GetCloudSignIn as Call>::RULES,
    <GetCloudSignInWays as Call>::RULES,
    <GetCollections as Call>::RULES,
    <GetConnectGuide as Call>::RULES,
    <GetConnectionInfo as Call>::RULES,
    <GetCoordinator as Call>::RULES,
    <GetFileDiff as Call>::RULES,
    <GetHome as Call>::RULES,
    <GetInstructions as Call>::RULES,
    <GetLineComments as Call>::RULES,
    <GetLoad as Call>::RULES,
    <GetMachine as Call>::RULES,
    <GetMissedReports as Call>::RULES,
    <GetModelRooms as Call>::RULES,
    <GetModels as Call>::RULES,
    <GetOlderSettled as Call>::RULES,
    <GetOwnApprover as Call>::RULES,
    <GetOwnApproverEnrollment as Call>::RULES,
    <GetPairingStatus as Call>::RULES,
    <GetPhoneAccess as Call>::RULES,
    <GetPins as Call>::RULES,
    <GetPlaces as Call>::RULES,
    <GetPlanUsage as Call>::RULES,
    <GetProjectNotes as Call>::RULES,
    <GetProjectPulse as Call>::RULES,
    <GetProjectRules as Call>::RULES,
    <GetProjectTracker as Call>::RULES,
    <GetRelayReach as Call>::RULES,
    <GetRepositories as Call>::RULES,
    <GetRepositoryScripts as Call>::RULES,
    <GetRunnableRefs as Call>::RULES,
    <GetSearchDocuments as Call>::RULES,
    <GetSearchFiles as Call>::RULES,
    <GetServerDetail as Call>::RULES,
    <GetSettingChanges as Call>::RULES,
    <GetSettings as Call>::RULES,
    <GetSignIn as Call>::RULES,
    <GetStorageSize as Call>::RULES,
    <GetTaskFindings as Call>::RULES,
    <GetTaskFolders as Call>::RULES,
    <GetThread as Call>::RULES,
    <GetThreadItem as Call>::RULES,
    <GetThreadItems as Call>::RULES,
    <GetVocabulary as Call>::RULES,
    <GetWorkers as Call>::RULES,
    <GrantWorkspaceFolder as Call>::RULES,
    <HandOverHeld as Call>::RULES,
    <HoldDraft as Call>::RULES,
    <HoldPlan as Call>::RULES,
    <InstallAgent as Call>::RULES,
    <Interrupt as Call>::RULES,
    <IssueDevicePairing as Call>::RULES,
    <JoinChanges as Call>::RULES,
    <KeepRunnable as Call>::RULES,
    <KeepTaskForLater as Call>::RULES,
    <KeepTheModel as Call>::RULES,
    <LeaveAfterMerge as Call>::RULES,
    <LeaveMergeLine as Call>::RULES,
    <LeaveOutCommits as Call>::RULES,
    <LeaveOutRepository as Call>::RULES,
    <LeftHome as Call>::RULES,
    <LineOldestFirst as Call>::RULES,
    <ListAgentCommands as Call>::RULES,
    <ListApprovers as Call>::RULES,
    <ListArtifactsDrawing as Call>::RULES,
    <ListCanvases as Call>::RULES,
    <ListClientDevices as Call>::RULES,
    <ListConnections as Call>::RULES,
    <ListContainers as Call>::RULES,
    <ListEditors as Call>::RULES,
    <ListHostRepositories as Call>::RULES,
    <ListIssues as Call>::RULES,
    <ListLaunches as Call>::RULES,
    <ListPresets as Call>::RULES,
    <ListProjectWorkers as Call>::RULES,
    <ListProjects as Call>::RULES,
    <ListRepositoryFolders as Call>::RULES,
    <ListRepositoryOwners as Call>::RULES,
    <ListSkills as Call>::RULES,
    <ListTasks as Call>::RULES,
    <ListTerminals as Call>::RULES,
    <LookElsewhere as Call>::RULES,
    <LookForConflicts as Call>::RULES,
    <MakeAutomation as Call>::RULES,
    <MakeItAFullTask as Call>::RULES,
    <MakeRepository as Call>::RULES,
    <MarkReady as Call>::RULES,
    <MarkTaskDone as Call>::RULES,
    <Merge as Call>::RULES,
    <MergeHere as Call>::RULES,
    <MergeNote as Call>::RULES,
    <MergeWhenGreen as Call>::RULES,
    <MoveInLine as Call>::RULES,
    <MoveTask as Call>::RULES,
    <MoveTaskTo as Call>::RULES,
    <NewRelayKey as Call>::RULES,
    <OpenChange as Call>::RULES,
    <OpenCode as Call>::RULES,
    <OpenInEditor as Call>::RULES,
    <OpenLaunchPreviewSocket as Call>::RULES,
    <OpenProject as Call>::RULES,
    <OpenTerminal as Call>::RULES,
    <OrderAccounts as Call>::RULES,
    <OrderRunnables as Call>::RULES,
    <PasteAccountSignInCode as Call>::RULES,
    <PauseAutomation as Call>::RULES,
    <PickToolWay as Call>::RULES,
    <PinTask as Call>::RULES,
    <PlaceInTask as Call>::RULES,
    <PlaceOfCode as Call>::RULES,
    <PlacePlan as Call>::RULES,
    <PlaceRepository as Call>::RULES,
    <PostReviewDraft as Call>::RULES,
    <PostScreenshots as Call>::RULES,
    <PreferIssueCards as Call>::RULES,
    <PrepareFolder as Call>::RULES,
    <PrepareWorkerSnapshot as Call>::RULES,
    <PublishRepository as Call>::RULES,
    <Push as Call>::RULES,
    <PushBranch as Call>::RULES,
    <PushFromWorker as Call>::RULES,
    <PushHere as Call>::RULES,
    <PutCloudEndingAside as Call>::RULES,
    <ReadBackgroundOutput as Call>::RULES,
    <ReadCanvasPiece as Call>::RULES,
    <ReadCanvasText as Call>::RULES,
    <ReadCode as Call>::RULES,
    <ReadDocument as Call>::RULES,
    <ReadFilePiece as Call>::RULES,
    <ReadFolder as Call>::RULES,
    <ReadHostReach as Call>::RULES,
    <ReadLaunchOutput as Call>::RULES,
    <ReadLaunchPreview as Call>::RULES,
    <ReadLaunchPreviewSocket as StreamCall>::RULES,
    <ReadOutput as Call>::RULES,
    <ReadPicture as Call>::RULES,
    <ReadTable as Call>::RULES,
    <ReadWorkerFile as Call>::RULES,
    <ReadWorkerSnapshotChunk as Call>::RULES,
    <RefreshTask as Call>::RULES,
    <RegisterClientDevice as Call>::RULES,
    <ReleaseWorkerSnapshot as Call>::RULES,
    <RemoveAccount as Call>::RULES,
    <RemoveAcpConnection as Call>::RULES,
    <RemoveCloudPasskey as Call>::RULES,
    <RemoveCloudPicture as Call>::RULES,
    <RemovePreset as Call>::RULES,
    <RemoveProject as Call>::RULES,
    <RemoveServer as Call>::RULES,
    <RemoveTaskFolder as Call>::RULES,
    <RemoveWorker as Call>::RULES,
    <RenameAccount as Call>::RULES,
    <RenameProject as Call>::RULES,
    <RenameTask as Call>::RULES,
    <ReopenTask as Call>::RULES,
    <ReplacePullRequest as Call>::RULES,
    <ReportUnreached as Call>::RULES,
    <ResetPreset as Call>::RULES,
    <ResizeTerminal as Call>::RULES,
    <ResolveConflictsNow as Call>::RULES,
    <ResumeTask as Call>::RULES,
    <RevokeApprover as Call>::RULES,
    <RevokeClientDevice as Call>::RULES,
    <RevokeConnectionDevice as Call>::RULES,
    <RevokeOwnApprover as Call>::RULES,
    <RollBackSkill as Call>::RULES,
    <RouteShip as Call>::RULES,
    <RunAutomationNow as Call>::RULES,
    <RunIt as Call>::RULES,
    <RunProject as Call>::RULES,
    <SaveAcpConnection as Call>::RULES,
    <SaveCanvas as Call>::RULES,
    <SavePreset as Call>::RULES,
    <SayPresence as Call>::RULES,
    <ScheduleCloudDeletion as Call>::RULES,
    <SearchTasks as Call>::RULES,
    <SeeCanvas as Call>::RULES,
    <SeeTask as Call>::RULES,
    <Send as Call>::RULES,
    <SetAgent as Call>::RULES,
    <SetAgentOff as Call>::RULES,
    <SetAgentsAtOnce as Call>::RULES,
    <SetArtifactsHome as Call>::RULES,
    <SetAutomationPostsReviews as Call>::RULES,
    <SetAutomationsPaused as Call>::RULES,
    <SetCloudPicture as Call>::RULES,
    <SetCoAuthor as Call>::RULES,
    <SetDefaultEffort as Call>::RULES,
    <SetEffort as Call>::RULES,
    <SetFolderWait as Call>::RULES,
    <SetInstructions as Call>::RULES,
    <SetModel as Call>::RULES,
    <SetModelBlocked as Call>::RULES,
    <SetNewProjectDefaults as Call>::RULES,
    <SetPhoneAccess as Call>::RULES,
    <SetPlansAndReviews as Call>::RULES,
    <SetPostTeamReviews as Call>::RULES,
    <SetProjectAccounts as Call>::RULES,
    <SetProjectInk as Call>::RULES,
    <SetProjectRules as Call>::RULES,
    <SetProjectTracker as Call>::RULES,
    <SetRelayReach as Call>::RULES,
    <SetRepository as Call>::RULES,
    <SetReviewAfterMerge as Call>::RULES,
    <SetReviewSeal as Call>::RULES,
    <SetReviewSealStyle as Call>::RULES,
    <SetRunOutside as Call>::RULES,
    <SetSendMidTurn as Call>::RULES,
    <SetShipRoute as Call>::RULES,
    <SetTaskAllowEverything as Call>::RULES,
    <SetTaskIssuePart as Call>::RULES,
    <SetTaskResolveConflicts as Call>::RULES,
    <SetThreadGoal as Call>::RULES,
    <SetToolInProject as Call>::RULES,
    <SetToolKeptOut as Call>::RULES,
    <SetToolRoles as Call>::RULES,
    <SetToolSync as Call>::RULES,
    <SetUsageLimit as Call>::RULES,
    <SetWorkerAgentsAtOnce as Call>::RULES,
    <SetWorkerProjects as Call>::RULES,
    <SettledWithOnePress as Call>::RULES,
    <ShapeTask as Call>::RULES,
    <ShelveTask as Call>::RULES,
    <Ship as Call>::RULES,
    <ShowEarlier as Call>::RULES,
    <SignInAccount as Call>::RULES,
    <SignInToolServer as Call>::RULES,
    <SignOutAccount as Call>::RULES,
    <SignOutOfCloud as Call>::RULES,
    <SkipReview as Call>::RULES,
    <StageSkill as Call>::RULES,
    <StartAccountSignIn as Call>::RULES,
    <StartAnyway as Call>::RULES,
    <StartCloudSignIn as Call>::RULES,
    <StartPlan as Call>::RULES,
    <StartSession as Call>::RULES,
    <StartSignIn as Call>::RULES,
    <StartTask as Call>::RULES,
    <Status as Call>::RULES,
    <StopBackground as Call>::RULES,
    <StopHelper as Call>::RULES,
    <StopLaunch as Call>::RULES,
    <StopListening as Call>::RULES,
    <StopRunning as Call>::RULES,
    <StopSavingCanvas as Call>::RULES,
    <StopSession as Call>::RULES,
    <StopTask as Call>::RULES,
    <StopWaiting as Call>::RULES,
    <SwitchAgent as Call>::RULES,
    <TakeBack as Call>::RULES,
    <TrustBot as Call>::RULES,
    <TryAgain as Call>::RULES,
    <TunePreset as Call>::RULES,
    <TurnOnAutomation as Call>::RULES,
    <UndoAutomationChange as Call>::RULES,
    <UndoClearView as Call>::RULES,
    <UndoSettingChange as Call>::RULES,
    <UndoTheModelMove as Call>::RULES,
    <UndoToolSync as Call>::RULES,
    <UndoTurn as Call>::RULES,
    <UninstallSkill as Call>::RULES,
    <UnlinkCloudProvider as Call>::RULES,
    <UpdateWorker as Call>::RULES,
    <Watch as StreamCall>::RULES,
    <WatchAttention as StreamCall>::RULES,
    <WatchFrom as StreamCall>::RULES,
    <WatchLive as StreamCall>::RULES,
    <WorkToward as Call>::RULES,
    <WriteLaunchPreviewSocket as Call>::RULES,
    <WriteTerminal as Call>::RULES,
];
