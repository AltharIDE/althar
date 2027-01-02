// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The workspace's side of the API: a trait for each area of it (`packages/contracts/src/api/<area>.ts`, answered in
//! `packages/runtime/src/api/<area>.ts`), with a method for each of the area's calls, and `route`, which gives a call to
//! its method, its payload read and checked first. A workspace answers the API by implementing every area's trait
//! (`Api`): a call it leaves out, one that isn't the API's, or one it answers twice doesn't compile.
//!
//! `Cx` is what the server says of the call: who makes it, and how it's served. A call's answer may borrow the handler
//! and `Cx` while it's made; a stream outlives its method, so holds what it needs itself (`'static`). A method's future
//! should do nothing until it's polled: the server makes it as the payload is read, and drops it unpolled where the call's
//! rules refuse the call.

use std::future::Future;
use std::sync::Arc;

use futures_core::Stream;
use serde_json::Value;

#[allow(unused_imports)]
use super::*;
use crate::rpc::{Call, StreamCall};
use crate::server::{Answered, Routed, answer, decode, stream};
#[allow(unused_imports)]
use crate::wire::{Flag, Float, Lit, Never};

/// The `accounts` area's calls, as a workspace answers them.
pub trait AccountsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AddAccount`. A command; a socket may make it.
    fn add_account(&self, cx: &Cx, payload: AddAccountPayload) -> impl Future<Output = Answered<AccountStatus>> + Send;

    /// `CancelAccountSignIn`. A command; a socket may make it.
    fn cancel_account_sign_in(&self, cx: &Cx, payload: CancelAccountSignInPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `DismissSignInEnding`. A command; a socket may make it.
    fn dismiss_sign_in_ending(&self, cx: &Cx, payload: DismissSignInEndingPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `FindAccounts`. A call; a socket may make it.
    fn find_accounts(&self, cx: &Cx, payload: FindAccountsPayload) -> impl Future<Output = Answered<FindAccountsSuccess>> + Send;

    /// `GetAccountSignIn`. A call; a socket may make it.
    fn get_account_sign_in(&self, cx: &Cx, payload: GetAccountSignInPayload) -> impl Future<Output = Answered<AccountSignInState>> + Send;

    /// `GetPlanUsage`. A call; a socket may make it.
    fn get_plan_usage(&self, cx: &Cx, payload: GetPlanUsagePayload) -> impl Future<Output = Answered<PlanUsage>> + Send;

    /// `OrderAccounts`. A command; a socket may make it.
    fn order_accounts(&self, cx: &Cx, payload: OrderAccountsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `PasteAccountSignInCode`. A command; a socket may make it.
    fn paste_account_sign_in_code(&self, cx: &Cx, payload: PasteAccountSignInCodePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RemoveAccount`. A command; a socket may make it.
    fn remove_account(&self, cx: &Cx, payload: RemoveAccountPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RenameAccount`. A command; a socket may make it.
    fn rename_account(&self, cx: &Cx, payload: RenameAccountPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetProjectAccounts`. A command; a socket may make it.
    fn set_project_accounts(&self, cx: &Cx, payload: SetProjectAccountsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetUsageLimit`. A command; a socket may make it.
    fn set_usage_limit(&self, cx: &Cx, payload: SetUsageLimitPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SignInAccount`. A command; a socket may make it.
    fn sign_in_account(&self, cx: &Cx, payload: SignInAccountPayload) -> impl Future<Output = Answered<SignInAccountSuccess>> + Send;

    /// `SignOutAccount`. A command; a socket may make it.
    fn sign_out_account(&self, cx: &Cx, payload: SignOutAccountPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StartAccountSignIn`. A command; a socket may make it.
    fn start_account_sign_in(&self, cx: &Cx, payload: StartAccountSignInPayload) -> impl Future<Output = Answered<StartAccountSignInSuccess>> + Send;
}

/// The `approvals` area's calls, as a workspace answers them.
pub trait ApprovalsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `BeginApproval`. A call; a socket may make it.
    fn begin_approval(&self, cx: &Cx, payload: BeginApprovalPayload) -> impl Future<Output = Answered<ApprovalChallenge>> + Send;

    /// `ConfirmApprover`. A command; a socket may make it; only the person's own clients may.
    fn confirm_approver(&self, cx: &Cx, payload: ConfirmApproverPayload) -> impl Future<Output = Answered<Approver>> + Send;

    /// `CreateApproverEnrollment`. A call; a socket may make it; only the person's own clients may.
    fn create_approver_enrollment(&self, cx: &Cx, payload: CreateApproverEnrollmentPayload) -> impl Future<Output = Answered<ApproverEnrollment>> + Send;

    /// `EnrollApprover`. A command; a socket may make it.
    fn enroll_approver(&self, cx: &Cx, payload: EnrollApproverPayload) -> impl Future<Output = Answered<Approver>> + Send;

    /// `GetOwnApprover`. A call; a socket may make it.
    fn get_own_approver(&self, cx: &Cx) -> impl Future<Output = Answered<GetOwnApproverSuccess>> + Send;

    /// `GetOwnApproverEnrollment`. A call; a socket may make it.
    fn get_own_approver_enrollment(&self, cx: &Cx) -> impl Future<Output = Answered<GetOwnApproverEnrollmentSuccess>> + Send;

    /// `ListApprovers`. A call; a socket may make it; only the person's own clients may.
    fn list_approvers(&self, cx: &Cx) -> impl Future<Output = Answered<ListApproversSuccess>> + Send;

    /// `RevokeApprover`. A command; a socket may make it; only the person's own clients may.
    fn revoke_approver(&self, cx: &Cx, payload: RevokeApproverPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RevokeOwnApprover`. A command; a socket may make it.
    fn revoke_own_approver(&self, cx: &Cx, payload: RevokeOwnApproverPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `attention` area's calls, as a workspace answers them.
pub trait AttentionCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `WatchAttention`. A stream; a socket may make it.
    fn watch_attention(&self, cx: &Cx) -> impl Stream<Item = Answered<Vec<HeardAttention>>> + Send + 'static + use<Self, Cx>;
}

/// The `automations` area's calls, as a workspace answers them.
pub trait AutomationsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `ChangeAutomation`. A command; a socket may not make it.
    fn change_automation(&self, cx: &Cx, payload: ChangeAutomationPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `DeleteAutomation`. A command; a socket may not make it.
    fn delete_automation(&self, cx: &Cx, payload: DeleteAutomationPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `GetAutomation`. A call; a socket may make it.
    fn get_automation(&self, cx: &Cx, payload: GetAutomationPayload) -> impl Future<Output = Answered<AutomationSnapshot>> + Send;

    /// `GetAutomations`. A call; a socket may make it.
    fn get_automations(&self, cx: &Cx, payload: GetAutomationsPayload) -> impl Future<Output = Answered<AutomationsSnapshot>> + Send;

    /// `MakeAutomation`. A command; a socket may not make it.
    fn make_automation(&self, cx: &Cx, payload: MakeAutomationPayload) -> impl Future<Output = Answered<MakeAutomationSuccess>> + Send;

    /// `PauseAutomation`. A command; a socket may make it.
    fn pause_automation(&self, cx: &Cx, payload: PauseAutomationPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RunAutomationNow`. A command; a socket may not make it.
    fn run_automation_now(&self, cx: &Cx, payload: RunAutomationNowPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetAutomationPostsReviews`. A command; a socket may not make it.
    fn set_automation_posts_reviews(&self, cx: &Cx, payload: SetAutomationPostsReviewsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetAutomationsPaused`. A command; a socket may make it.
    fn set_automations_paused(&self, cx: &Cx, payload: SetAutomationsPausedPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `TurnOnAutomation`. A command; a socket may not make it.
    fn turn_on_automation(&self, cx: &Cx, payload: TurnOnAutomationPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `UndoAutomationChange`. A command; a socket may not make it.
    fn undo_automation_change(&self, cx: &Cx, payload: UndoAutomationChangePayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `canvases` area's calls, as a workspace answers them.
pub trait CanvasesCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `DeleteCanvas`. A command; a socket may not make it.
    fn delete_canvas(&self, cx: &Cx, payload: DeleteCanvasPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `GetArtifactsPlace`. A call; a socket may make it.
    fn get_artifacts_place(&self, cx: &Cx, payload: GetArtifactsPlacePayload) -> impl Future<Output = Answered<ArtifactsPlace>> + Send;

    /// `GetCanvas`. A call; a socket may make it.
    fn get_canvas(&self, cx: &Cx, payload: GetCanvasPayload) -> impl Future<Output = Answered<CanvasDetail>> + Send;

    /// `ListArtifactsDrawing`. A call; a socket may make it.
    fn list_artifacts_drawing(&self, cx: &Cx, payload: ListArtifactsDrawingPayload) -> impl Future<Output = Answered<Vec<ArtifactDrawing>>> + Send;

    /// `ListCanvases`. A call; a socket may make it.
    fn list_canvases(&self, cx: &Cx, payload: ListCanvasesPayload) -> impl Future<Output = Answered<Vec<CanvasSummary>>> + Send;

    /// `ListRepositoryFolders`. A call; a socket may make it.
    fn list_repository_folders(&self, cx: &Cx, payload: ListRepositoryFoldersPayload) -> impl Future<Output = Answered<RepositoryFolders>> + Send;

    /// `ReadCanvasText`. A call; a socket may make it.
    fn read_canvas_text(&self, cx: &Cx, payload: ReadCanvasTextPayload) -> impl Future<Output = Answered<CanvasText>> + Send;

    /// `SaveCanvas`. A command; a socket may not make it.
    fn save_canvas(&self, cx: &Cx, payload: SaveCanvasPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SeeCanvas`. A command; a socket may make it.
    fn see_canvas(&self, cx: &Cx, payload: SeeCanvasPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetArtifactsHome`. A command; a socket may make it.
    fn set_artifacts_home(&self, cx: &Cx, payload: SetArtifactsHomePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StopSavingCanvas`. A command; a socket may not make it.
    fn stop_saving_canvas(&self, cx: &Cx, payload: StopSavingCanvasPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `changes` area's calls, as a workspace answers them.
pub trait ChangesCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AttachPullRequest`. A command; a socket may not make it.
    fn attach_pull_request(&self, cx: &Cx, payload: AttachPullRequestPayload) -> impl Future<Output = Answered<Attachment>> + Send;

    /// `ClosePullRequest`. A command; a socket may not make it.
    fn close_pull_request(&self, cx: &Cx, payload: ClosePullRequestPayload) -> impl Future<Output = Answered<ClosePullRequestSuccess>> + Send;

    /// `DropChange`. A command; a socket may not make it.
    fn drop_change(&self, cx: &Cx, payload: DropChangePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `JoinChanges`. A command; a socket may not make it.
    fn join_changes(&self, cx: &Cx, payload: JoinChangesPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `LeaveMergeLine`. A command; a socket may not make it.
    fn leave_merge_line(&self, cx: &Cx, payload: LeaveMergeLinePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `LeaveOutCommits`. A command; a socket may not make it.
    fn leave_out_commits(&self, cx: &Cx, payload: LeaveOutCommitsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `LookForConflicts`. A command; a socket may make it.
    fn look_for_conflicts(&self, cx: &Cx, payload: LookForConflictsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `MarkReady`. A command; a socket may not make it.
    fn mark_ready(&self, cx: &Cx, payload: MarkReadyPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `Merge`. A command; a socket may not make it.
    fn merge(&self, cx: &Cx, payload: MergePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `MergeHere`. A command; a socket may not make it.
    fn merge_here(&self, cx: &Cx, payload: MergeHerePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `MergeNote`. A command; a socket may not make it.
    fn merge_note(&self, cx: &Cx, payload: MergeNotePayload) -> impl Future<Output = Answered<MergeNoteSuccess>> + Send;

    /// `MergeWhenGreen`. A command; a socket may not make it.
    fn merge_when_green(&self, cx: &Cx, payload: MergeWhenGreenPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `OpenChange`. A command; a socket may not make it.
    fn open_change(&self, cx: &Cx, payload: OpenChangePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `PostScreenshots`. A command; a socket may not make it.
    fn post_screenshots(&self, cx: &Cx, payload: PostScreenshotsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `Push`. A command; a socket may not make it.
    fn push(&self, cx: &Cx, payload: PushPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `PushBranch`. A command; a socket may not make it.
    fn push_branch(&self, cx: &Cx, payload: PushBranchPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `PushFromWorker`. A command; a socket may not make it.
    fn push_from_worker(&self, cx: &Cx, payload: PushFromWorkerPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `PushHere`. A command; a socket may not make it.
    fn push_here(&self, cx: &Cx, payload: PushHerePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RefreshTask`. A command; a socket may make it.
    fn refresh_task(&self, cx: &Cx, payload: RefreshTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ReplacePullRequest`. A command; a socket may not make it.
    fn replace_pull_request(&self, cx: &Cx, payload: ReplacePullRequestPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ResolveConflictsNow`. A command; a socket may not make it.
    fn resolve_conflicts_now(&self, cx: &Cx, payload: ResolveConflictsNowPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RouteShip`. A command; a socket may not make it.
    fn route_ship(&self, cx: &Cx, payload: RouteShipPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetTaskResolveConflicts`. A command; a socket may not make it.
    fn set_task_resolve_conflicts(&self, cx: &Cx, payload: SetTaskResolveConflictsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `Ship`. A command; a socket may not make it.
    fn ship(&self, cx: &Cx, payload: ShipPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StopListening`. A command; a socket may make it.
    fn stop_listening(&self, cx: &Cx, payload: StopListeningPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `cloud` area's calls, as a workspace answers them.
pub trait CloudCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `CancelCloudDeletion`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn cancel_cloud_deletion(&self, cx: &Cx, payload: CancelCloudDeletionPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CancelCloudSignIn`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn cancel_cloud_sign_in(&self, cx: &Cx, payload: CancelCloudSignInPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ChangeCloudProfile`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn change_cloud_profile(&self, cx: &Cx, payload: ChangeCloudProfilePayload) -> impl Future<Output = Answered<CloudPerson>> + Send;

    /// `ConfirmCloudIdentity`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn confirm_cloud_identity(&self, cx: &Cx, payload: ConfirmCloudIdentityPayload) -> impl Future<Output = Answered<ConfirmCloudIdentitySuccess>> + Send;

    /// `EndCloudPlace`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn end_cloud_place(&self, cx: &Cx, payload: EndCloudPlacePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `GetCloudAccount`. A call; a socket may not make it; only a window on the workspace's own computer may.
    fn get_cloud_account(&self, cx: &Cx) -> impl Future<Output = Answered<CloudAccount>> + Send;

    /// `GetCloudPlaces`. A call; a socket may not make it; only a window on the workspace's own computer may.
    fn get_cloud_places(&self, cx: &Cx) -> impl Future<Output = Answered<Vec<CloudPlace>>> + Send;

    /// `GetCloudSignIn`. A call; a socket may not make it; only a window on the workspace's own computer may.
    fn get_cloud_sign_in(&self, cx: &Cx, payload: GetCloudSignInPayload) -> impl Future<Output = Answered<CloudSignInState>> + Send;

    /// `GetCloudSignInWays`. A call; a socket may not make it; only a window on the workspace's own computer may.
    fn get_cloud_sign_in_ways(&self, cx: &Cx) -> impl Future<Output = Answered<CloudSignInWays>> + Send;

    /// `PutCloudEndingAside`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn put_cloud_ending_aside(&self, cx: &Cx, payload: PutCloudEndingAsidePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RemoveCloudPasskey`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn remove_cloud_passkey(&self, cx: &Cx, payload: RemoveCloudPasskeyPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RemoveCloudPicture`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn remove_cloud_picture(&self, cx: &Cx, payload: RemoveCloudPicturePayload) -> impl Future<Output = Answered<CloudPerson>> + Send;

    /// `ScheduleCloudDeletion`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn schedule_cloud_deletion(&self, cx: &Cx, payload: ScheduleCloudDeletionPayload) -> impl Future<Output = Answered<ScheduleCloudDeletionSuccess>> + Send;

    /// `SetCloudPicture`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn set_cloud_picture(&self, cx: &Cx, payload: SetCloudPicturePayload) -> impl Future<Output = Answered<CloudPerson>> + Send;

    /// `SignOutOfCloud`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn sign_out_of_cloud(&self, cx: &Cx, payload: SignOutOfCloudPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StartCloudSignIn`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn start_cloud_sign_in(&self, cx: &Cx, payload: StartCloudSignInPayload) -> impl Future<Output = Answered<StartCloudSignInSuccess>> + Send;

    /// `UnlinkCloudProvider`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn unlink_cloud_provider(&self, cx: &Cx, payload: UnlinkCloudProviderPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `collections` area's calls, as a workspace answers them.
pub trait CollectionsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `GetCollections`. A call; a socket may make it; in the background lane.
    fn get_collections(&self, cx: &Cx, payload: GetCollectionsPayload) -> impl Future<Output = Answered<CollectionsRead>> + Send;
}

/// The `connections` area's calls, as a workspace answers them.
pub trait ConnectionsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `CancelSignIn`. A command; a socket may make it.
    fn cancel_sign_in(&self, cx: &Cx, payload: CancelSignInPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CheckConnection`. A call; a socket may make it.
    fn check_connection(&self, cx: &Cx, payload: CheckConnectionPayload) -> impl Future<Output = Answered<ConnectionCheck>> + Send;

    /// `ConnectCli`. A command; a socket may make it.
    fn connect_cli(&self, cx: &Cx, payload: ConnectCliPayload) -> impl Future<Output = Answered<ConnectionSummary>> + Send;

    /// `ConnectToken`. A command; a socket may make it.
    fn connect_token(&self, cx: &Cx, payload: ConnectTokenPayload) -> impl Future<Output = Answered<ConnectionSummary>> + Send;

    /// `Disconnect`. A command; a socket may make it.
    fn disconnect(&self, cx: &Cx, payload: DisconnectPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `FindServer`. A call; a socket may make it.
    fn find_server(&self, cx: &Cx, payload: FindServerPayload) -> impl Future<Output = Answered<FoundServer>> + Send;

    /// `GetConnectGuide`. A call; a socket may make it.
    fn get_connect_guide(&self, cx: &Cx, payload: GetConnectGuidePayload) -> impl Future<Output = Answered<ConnectGuide>> + Send;

    /// `GetSignIn`. A call; a socket may make it.
    fn get_sign_in(&self, cx: &Cx, payload: GetSignInPayload) -> impl Future<Output = Answered<SignInState>> + Send;

    /// `ListConnections`. A call; a socket may make it.
    fn list_connections(&self, cx: &Cx, payload: ()) -> impl Future<Output = Answered<ConnectionList>> + Send;

    /// `StartSignIn`. A command; a socket may make it.
    fn start_sign_in(&self, cx: &Cx, payload: StartSignInPayload) -> impl Future<Output = Answered<SignInStart>> + Send;
}

/// The `coordinator` area's calls, as a workspace answers them.
pub trait CoordinatorCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AnswerTaskAsk`. A command; a socket may not make it.
    fn answer_task_ask(&self, cx: &Cx, payload: AnswerTaskAskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ChangeTeam`. A command; a socket may make it.
    fn change_team(&self, cx: &Cx, payload: ChangeTeamPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ForgetConversation`. A command; a socket may not make it.
    fn forget_conversation(&self, cx: &Cx, payload: ForgetConversationPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `GetCoordinator`. A call; a socket may make it; in the background lane.
    fn get_coordinator(&self, cx: &Cx, payload: GetCoordinatorPayload) -> impl Future<Output = Answered<CoordinatorSnapshot>> + Send;

    /// `StopHelper`. A command; a socket may make it.
    fn stop_helper(&self, cx: &Cx, payload: StopHelperPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StopWaiting`. A command; a socket may make it.
    fn stop_waiting(&self, cx: &Cx, payload: StopWaitingPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `WorkToward`. A command; a socket may not make it.
    fn work_toward(&self, cx: &Cx, payload: WorkTowardPayload) -> impl Future<Output = Answered<Vec<String>>> + Send;
}

/// The `devices` area's calls, as a workspace answers them.
pub trait DevicesCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `CreatePairingCode`. A call; a socket may make it; only the person's own clients may.
    fn create_pairing_code(&self, cx: &Cx) -> impl Future<Output = Answered<PairingCodeMade>> + Send;

    /// `GetConnectionInfo`. A call; a socket may make it.
    fn get_connection_info(&self, cx: &Cx) -> impl Future<Output = Answered<ConnectionInfo>> + Send;

    /// `GetPairingStatus`. A call; a socket may make it; only the person's own clients may.
    fn get_pairing_status(&self, cx: &Cx, payload: GetPairingStatusPayload) -> impl Future<Output = Answered<PairingStatus>> + Send;

    /// `GetPhoneAccess`. A call; a socket may make it; only the person's own clients may.
    fn get_phone_access(&self, cx: &Cx) -> impl Future<Output = Answered<PhoneAccess>> + Send;

    /// `GetRelayReach`. A call; a socket may make it; only the person's own clients may.
    fn get_relay_reach(&self, cx: &Cx) -> impl Future<Output = Answered<RelayReach>> + Send;

    /// `IssueDevicePairing`. A command; a socket may make it; only the person's own clients may.
    fn issue_device_pairing(&self, cx: &Cx, payload: IssueDevicePairingPayload) -> impl Future<Output = Answered<IssueDevicePairingSuccess>> + Send;

    /// `ListClientDevices`. A call; a socket may make it; only the person's own clients may.
    fn list_client_devices(&self, cx: &Cx, payload: ListClientDevicesPayload) -> impl Future<Output = Answered<ClientPage>> + Send;

    /// `NewRelayKey`. A command; a socket may make it; only the person's own clients may.
    fn new_relay_key(&self, cx: &Cx, payload: NewRelayKeyPayload) -> impl Future<Output = Answered<RelayReach>> + Send;

    /// `RegisterClientDevice`. A command; a socket may not make it.
    fn register_client_device(&self, cx: &Cx, payload: RegisterClientDevicePayload) -> impl Future<Output = Answered<RegisteredClient>> + Send;

    /// `ReportUnreached`. A command; a socket may make it.
    fn report_unreached(&self, cx: &Cx, payload: ReportUnreachedPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RevokeClientDevice`. A command; a socket may not make it.
    fn revoke_client_device(&self, cx: &Cx, payload: RevokeClientDevicePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RevokeConnectionDevice`. A command; a socket may make it; only the person's own clients may.
    fn revoke_connection_device(&self, cx: &Cx, payload: RevokeConnectionDevicePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetPhoneAccess`. A command; a socket may make it; only the person's own clients may.
    fn set_phone_access(&self, cx: &Cx, payload: SetPhoneAccessPayload) -> impl Future<Output = Answered<PhoneAccess>> + Send;

    /// `SetRelayReach`. A command; a socket may make it; only the person's own clients may.
    fn set_relay_reach(&self, cx: &Cx, payload: SetRelayReachPayload) -> impl Future<Output = Answered<RelayReach>> + Send;
}

/// The `folders` area's calls, as a workspace answers them.
pub trait FoldersCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `CleanUpFolders`. A command; a socket may make it.
    fn clean_up_folders(&self, cx: &Cx, payload: CleanUpFoldersPayload) -> impl Future<Output = Answered<FoldersFreed>> + Send;

    /// `GetStorageSize`. A call; a socket may not make it; only a window on the workspace's own computer may.
    fn get_storage_size(&self, cx: &Cx, payload: GetStorageSizePayload) -> impl Future<Output = Answered<StorageSize>> + Send;

    /// `GetTaskFolders`. A call; a socket may make it.
    fn get_task_folders(&self, cx: &Cx) -> impl Future<Output = Answered<TaskFolders>> + Send;

    /// `RemoveTaskFolder`. A command; a socket may make it.
    fn remove_task_folder(&self, cx: &Cx, payload: RemoveTaskFolderPayload) -> impl Future<Output = Answered<FoldersFreed>> + Send;

    /// `SetFolderWait`. A command; a socket may make it.
    fn set_folder_wait(&self, cx: &Cx, payload: SetFolderWaitPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `launches` area's calls, as a workspace answers them.
pub trait LaunchesCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AttachTerminal`. A stream; a socket may make it.
    fn attach_terminal(&self, cx: &Cx, payload: AttachTerminalPayload) -> impl Stream<Item = Answered<Vec<TerminalChunk>>> + Send + 'static + use<Self, Cx>;

    /// `ClearBackground`. A command; a socket may make it.
    fn clear_background(&self, cx: &Cx, payload: ClearBackgroundPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ClearLaunch`. A command; a socket may make it.
    fn clear_launch(&self, cx: &Cx, payload: ClearLaunchPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CloseTerminal`. A command; a socket may make it.
    fn close_terminal(&self, cx: &Cx, payload: CloseTerminalPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `DropRunnable`. A command; a socket may make it.
    fn drop_runnable(&self, cx: &Cx, payload: DropRunnablePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `GetRepositoryScripts`. A call; a socket may make it.
    fn get_repository_scripts(&self, cx: &Cx, payload: GetRepositoryScriptsPayload) -> impl Future<Output = Answered<Vec<RepositoryScript>>> + Send;

    /// `GetRunnableRefs`. A call; a socket may make it.
    fn get_runnable_refs(&self, cx: &Cx, payload: GetRunnableRefsPayload) -> impl Future<Output = Answered<Vec<OfferedRefs>>> + Send;

    /// `KeepRunnable`. A command; a socket may make it.
    fn keep_runnable(&self, cx: &Cx, payload: KeepRunnablePayload) -> impl Future<Output = Answered<KeepRunnableSuccess>> + Send;

    /// `ListEditors`. A call; a socket may not make it; only a window on the workspace's own computer may.
    fn list_editors(&self, cx: &Cx) -> impl Future<Output = Answered<Vec<ListEditorsItem>>> + Send;

    /// `ListLaunches`. A call; a socket may make it.
    fn list_launches(&self, cx: &Cx, payload: ListLaunchesPayload) -> impl Future<Output = Answered<Vec<Launch>>> + Send;

    /// `ListTerminals`. A call; a socket may make it.
    fn list_terminals(&self, cx: &Cx, payload: ListTerminalsPayload) -> impl Future<Output = Answered<Vec<ShownTerminal>>> + Send;

    /// `OpenCode`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn open_code(&self, cx: &Cx, payload: OpenCodePayload) -> impl Future<Output = Answered<bool>> + Send;

    /// `OpenInEditor`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn open_in_editor(&self, cx: &Cx, payload: OpenInEditorPayload) -> impl Future<Output = Answered<bool>> + Send;

    /// `OpenTerminal`. A command; a socket may make it.
    fn open_terminal(&self, cx: &Cx, payload: OpenTerminalPayload) -> impl Future<Output = Answered<ShownTerminal>> + Send;

    /// `OrderRunnables`. A command; a socket may make it.
    fn order_runnables(&self, cx: &Cx, payload: OrderRunnablesPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `PlaceInTask`. A call; a socket may make it.
    fn place_in_task(&self, cx: &Cx, payload: PlaceInTaskPayload) -> impl Future<Output = Answered<Option<EditorPlace>>> + Send;

    /// `PlaceOfCode`. A call; a socket may make it.
    fn place_of_code(&self, cx: &Cx, payload: PlaceOfCodePayload) -> impl Future<Output = Answered<Option<EditorPlace>>> + Send;

    /// `ReadBackgroundOutput`. A call; a socket may make it.
    fn read_background_output(&self, cx: &Cx, payload: ReadBackgroundOutputPayload) -> impl Future<Output = Answered<OutputText>> + Send;

    /// `ReadLaunchOutput`. A call; a socket may make it.
    fn read_launch_output(&self, cx: &Cx, payload: ReadLaunchOutputPayload) -> impl Future<Output = Answered<OutputText>> + Send;

    /// `ResizeTerminal`. A call; a socket may make it.
    fn resize_terminal(&self, cx: &Cx, payload: ResizeTerminalPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RunProject`. A command; a socket may make it.
    fn run_project(&self, cx: &Cx, payload: RunProjectPayload) -> impl Future<Output = Answered<Launch>> + Send;

    /// `StopBackground`. A command; a socket may make it.
    fn stop_background(&self, cx: &Cx, payload: StopBackgroundPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StopLaunch`. A command; a socket may make it.
    fn stop_launch(&self, cx: &Cx, payload: StopLaunchPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `WriteTerminal`. A call; a socket may make it.
    fn write_terminal(&self, cx: &Cx, payload: WriteTerminalPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `models` area's calls, as a workspace answers them.
pub trait ModelsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `CheckAcpConnection`. A command; a socket may make it.
    fn check_acp_connection(&self, cx: &Cx, payload: CheckAcpConnectionPayload) -> impl Future<Output = Answered<Float>> + Send;

    /// `GetAgentCatalog`. A call; a socket may make it.
    fn get_agent_catalog(&self, cx: &Cx, payload: GetAgentCatalogPayload) -> impl Future<Output = Answered<AcpCatalog>> + Send;

    /// `GetModelRooms`. A call; a socket may make it.
    fn get_model_rooms(&self, cx: &Cx, payload: GetModelRoomsPayload) -> impl Future<Output = Answered<Vec<ModelRoom>>> + Send;

    /// `GetModels`. A call; a socket may make it.
    fn get_models(&self, cx: &Cx) -> impl Future<Output = Answered<Vec<AgentModels>>> + Send;

    /// `InstallAgent`. A command; a socket may make it.
    fn install_agent(&self, cx: &Cx, payload: InstallAgentPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `KeepTheModel`. A command; a socket may make it.
    fn keep_the_model(&self, cx: &Cx, payload: KeepTheModelPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RemoveAcpConnection`. A command; a socket may make it.
    fn remove_acp_connection(&self, cx: &Cx, payload: RemoveAcpConnectionPayload) -> impl Future<Output = Answered<Float>> + Send;

    /// `SaveAcpConnection`. A command; a socket may make it.
    fn save_acp_connection(&self, cx: &Cx, payload: SaveAcpConnectionPayload) -> impl Future<Output = Answered<Float>> + Send;

    /// `SetAgent`. A command; a socket may make it.
    fn set_agent(&self, cx: &Cx, payload: SetAgentPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetAgentOff`. A command; a socket may make it.
    fn set_agent_off(&self, cx: &Cx, payload: SetAgentOffPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetDefaultEffort`. A command; a socket may make it.
    fn set_default_effort(&self, cx: &Cx, payload: SetDefaultEffortPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetEffort`. A command; a socket may make it.
    fn set_effort(&self, cx: &Cx, payload: SetEffortPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetModel`. A command; a socket may make it.
    fn set_model(&self, cx: &Cx, payload: SetModelPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetModelBlocked`. A command; a socket may make it.
    fn set_model_blocked(&self, cx: &Cx, payload: SetModelBlockedPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SwitchAgent`. A command; a socket may make it.
    fn switch_agent(&self, cx: &Cx, payload: SwitchAgentPayload) -> impl Future<Output = Answered<String>> + Send;

    /// `UndoTheModelMove`. A command; a socket may make it.
    fn undo_the_model_move(&self, cx: &Cx, payload: UndoTheModelMovePayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `plans` area's calls, as a workspace answers them.
pub trait PlansCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `ApplyIssueChanges`. A command; a socket may not make it.
    fn apply_issue_changes(&self, cx: &Cx, payload: ApplyIssueChangesPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ChangeIssueDraft`. A command; a socket may make it.
    fn change_issue_draft(&self, cx: &Cx, payload: ChangeIssueDraftPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ChangePlan`. A command; a socket may make it.
    fn change_plan(&self, cx: &Cx, payload: ChangePlanPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `DiscardIssueChanges`. A command; a socket may not make it.
    fn discard_issue_changes(&self, cx: &Cx, payload: DiscardIssueChangesPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `DiscardIssueDraft`. A command; a socket may not make it.
    fn discard_issue_draft(&self, cx: &Cx, payload: DiscardIssueDraftPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `FileIssueDraft`. A command; a socket may not make it.
    fn file_issue_draft(&self, cx: &Cx, payload: FileIssueDraftPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `HoldDraft`. A command; a socket may make it.
    fn hold_draft(&self, cx: &Cx, payload: HoldDraftPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `HoldPlan`. A command; a socket may make it.
    fn hold_plan(&self, cx: &Cx, payload: HoldPlanPayload) -> impl Future<Output = Answered<bool>> + Send;

    /// `ListIssues`. A call; a socket may make it.
    fn list_issues(&self, cx: &Cx, payload: ListIssuesPayload) -> impl Future<Output = Answered<IssueList>> + Send;

    /// `PlacePlan`. A command; a socket may make it.
    fn place_plan(&self, cx: &Cx, payload: PlacePlanPayload) -> impl Future<Output = Answered<bool>> + Send;

    /// `PreferIssueCards`. A command; a socket may not make it.
    fn prefer_issue_cards(&self, cx: &Cx, payload: PreferIssueCardsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetTaskIssuePart`. A command; a socket may not make it.
    fn set_task_issue_part(&self, cx: &Cx, payload: SetTaskIssuePartPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StartPlan`. A command; a socket may make it.
    fn start_plan(&self, cx: &Cx, payload: StartPlanPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StartTask`. A command; a socket may make it.
    fn start_task(&self, cx: &Cx, payload: StartTaskPayload) -> impl Future<Output = Answered<TaskSummary>> + Send;
}

/// The `projects` area's calls, as a workspace answers them.
pub trait ProjectsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AddParentRemote`. A command; a socket may make it.
    fn add_parent_remote(&self, cx: &Cx, payload: AddParentRemotePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `AddRepositories`. A command; a socket may make it.
    fn add_repositories(&self, cx: &Cx, payload: AddRepositoriesPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `BringIn`. A command; a socket may not make it.
    fn bring_in(&self, cx: &Cx, payload: BringInPayload) -> impl Future<Output = Answered<BroughtIn>> + Send;

    /// `CloneRepository`. A command; a socket may make it.
    fn clone_repository(&self, cx: &Cx, payload: CloneRepositoryPayload) -> impl Future<Output = Answered<ClonedRepository>> + Send;

    /// `CreateBranch`. A command; a socket may make it.
    fn create_branch(&self, cx: &Cx, payload: CreateBranchPayload) -> impl Future<Output = Answered<String>> + Send;

    /// `DropProjectNote`. A command; a socket may make it.
    fn drop_project_note(&self, cx: &Cx, payload: DropProjectNotePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `EditProjectNote`. A command; a socket may make it.
    fn edit_project_note(&self, cx: &Cx, payload: EditProjectNotePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `FindProjects`. A call; a socket may make it.
    fn find_projects(&self, cx: &Cx, payload: FindProjectsPayload) -> impl Future<Output = Answered<Vec<String>>> + Send;

    /// `FindWorkspaceFolders`. A call; a socket may make it.
    fn find_workspace_folders(&self, cx: &Cx) -> impl Future<Output = Answered<WorkspaceFolders>> + Send;

    /// `GetProjectNotes`. A call; a socket may make it.
    fn get_project_notes(&self, cx: &Cx, payload: GetProjectNotesPayload) -> impl Future<Output = Answered<Vec<ProjectNote>>> + Send;

    /// `GetProjectPulse`. A call; a socket may make it.
    fn get_project_pulse(&self, cx: &Cx, payload: GetProjectPulsePayload) -> impl Future<Output = Answered<ProjectPulse>> + Send;

    /// `GetProjectRules`. A call; a socket may make it.
    fn get_project_rules(&self, cx: &Cx, payload: GetProjectRulesPayload) -> impl Future<Output = Answered<ProjectRulesView>> + Send;

    /// `GetProjectTracker`. A call; a socket may make it.
    fn get_project_tracker(&self, cx: &Cx, payload: GetProjectTrackerPayload) -> impl Future<Output = Answered<Option<ProjectTracker>>> + Send;

    /// `GetRepositories`. A call; a socket may make it.
    fn get_repositories(&self, cx: &Cx, payload: GetRepositoriesPayload) -> impl Future<Output = Answered<Vec<ProjectRepository>>> + Send;

    /// `GetVocabulary`. A call; a socket may make it.
    fn get_vocabulary(&self, cx: &Cx, payload: GetVocabularyPayload) -> impl Future<Output = Answered<Vec<String>>> + Send;

    /// `GrantWorkspaceFolder`. A call; a socket may make it; only the person's own clients may.
    fn grant_workspace_folder(&self, cx: &Cx, payload: GrantWorkspaceFolderPayload) -> impl Future<Output = Answered<GrantedFolder>> + Send;

    /// `LeaveOutRepository`. A command; a socket may make it.
    fn leave_out_repository(&self, cx: &Cx, payload: LeaveOutRepositoryPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ListContainers`. A call; a socket may make it.
    fn list_containers(&self, cx: &Cx, payload: ListContainersPayload) -> impl Future<Output = Answered<Vec<TrackerContainer>>> + Send;

    /// `ListHostRepositories`. A call; a socket may make it.
    fn list_host_repositories(&self, cx: &Cx, payload: ListHostRepositoriesPayload) -> impl Future<Output = Answered<Vec<HostRepository>>> + Send;

    /// `ListProjects`. A call; a socket may make it; in the background lane.
    fn list_projects(&self, cx: &Cx, payload: ()) -> impl Future<Output = Answered<ProjectList>> + Send;

    /// `ListRepositoryOwners`. A call; a socket may make it.
    fn list_repository_owners(&self, cx: &Cx, payload: ListRepositoryOwnersPayload) -> impl Future<Output = Answered<Vec<RepositoryOwner>>> + Send;

    /// `LookElsewhere`. A call; a socket may not make it.
    fn look_elsewhere(&self, cx: &Cx, payload: LookElsewherePayload) -> impl Future<Output = Answered<Elsewhere>> + Send;

    /// `MakeRepository`. A call; a socket may make it.
    fn make_repository(&self, cx: &Cx, payload: MakeRepositoryPayload) -> impl Future<Output = Answered<MadeRepository>> + Send;

    /// `OpenProject`. A command; a socket may make it.
    fn open_project(&self, cx: &Cx, payload: OpenProjectPayload) -> impl Future<Output = Answered<ProjectSummary>> + Send;

    /// `PlaceRepository`. A call; a socket may make it.
    fn place_repository(&self, cx: &Cx, payload: PlaceRepositoryPayload) -> impl Future<Output = Answered<PlacedRepository>> + Send;

    /// `PrepareFolder`. A command; a socket may make it.
    fn prepare_folder(&self, cx: &Cx, payload: PrepareFolderPayload) -> impl Future<Output = Answered<PreparedFolder>> + Send;

    /// `PublishRepository`. A command; a socket may make it.
    fn publish_repository(&self, cx: &Cx, payload: PublishRepositoryPayload) -> impl Future<Output = Answered<PublishedRepository>> + Send;

    /// `ReadFolder`. A call; a socket may make it.
    fn read_folder(&self, cx: &Cx, payload: ReadFolderPayload) -> impl Future<Output = Answered<FolderReading>> + Send;

    /// `ReadHostReach`. A call; a socket may make it.
    fn read_host_reach(&self, cx: &Cx, payload: ReadHostReachPayload) -> impl Future<Output = Answered<HostReach>> + Send;

    /// `RemoveProject`. A command; a socket may make it.
    fn remove_project(&self, cx: &Cx, payload: RemoveProjectPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RenameProject`. A command; a socket may make it.
    fn rename_project(&self, cx: &Cx, payload: RenameProjectPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetProjectInk`. A command; a socket may make it.
    fn set_project_ink(&self, cx: &Cx, payload: SetProjectInkPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetProjectRules`. A command; a socket may make it.
    fn set_project_rules(&self, cx: &Cx, payload: SetProjectRulesPayload) -> impl Future<Output = Answered<ProjectRulesView>> + Send;

    /// `SetProjectTracker`. A command; a socket may make it.
    fn set_project_tracker(&self, cx: &Cx, payload: SetProjectTrackerPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetRepository`. A command; a socket may make it.
    fn set_repository(&self, cx: &Cx, payload: SetRepositoryPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `reviews` area's calls, as a workspace answers them.
pub trait ReviewsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `ChangeReviewDraft`. A command; a socket may make it.
    fn change_review_draft(&self, cx: &Cx, payload: ChangeReviewDraftPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `DeclineReview`. A command; a socket may make it.
    fn decline_review(&self, cx: &Cx, payload: DeclineReviewPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `DiscardReviewDraft`. A command; a socket may make it.
    fn discard_review_draft(&self, cx: &Cx, payload: DiscardReviewDraftPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `FixAfterMerge`. A command; a socket may not make it.
    fn fix_after_merge(&self, cx: &Cx, payload: FixAfterMergePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `LeaveAfterMerge`. A command; a socket may not make it.
    fn leave_after_merge(&self, cx: &Cx, payload: LeaveAfterMergePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `PostReviewDraft`. A command; a socket may not make it.
    fn post_review_draft(&self, cx: &Cx, payload: PostReviewDraftPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RunIt`. A command; a socket may not make it.
    fn run_it(&self, cx: &Cx, payload: RunItPayload) -> impl Future<Output = Answered<RunItSuccess>> + Send;

    /// `SetReviewAfterMerge`. A command; a socket may not make it.
    fn set_review_after_merge(&self, cx: &Cx, payload: SetReviewAfterMergePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SkipReview`. A command; a socket may not make it.
    fn skip_review(&self, cx: &Cx, payload: SkipReviewPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StopRunning`. A command; a socket may make it.
    fn stop_running(&self, cx: &Cx, payload: StopRunningPayload) -> impl Future<Output = Answered<String>> + Send;

    /// `TrustBot`. A command; a socket may not make it.
    fn trust_bot(&self, cx: &Cx, payload: TrustBotPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `search` area's calls, as a workspace answers them.
pub trait SearchCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `FindCode`. A call; a socket may make it.
    fn find_code(&self, cx: &Cx, payload: FindCodePayload) -> impl Future<Output = Answered<FindCodeSuccess>> + Send;

    /// `GetFileDiff`. A call; a socket may make it.
    fn get_file_diff(&self, cx: &Cx, payload: GetFileDiffPayload) -> impl Future<Output = Answered<FileDiff>> + Send;

    /// `GetLineComments`. A call; a socket may make it.
    fn get_line_comments(&self, cx: &Cx, payload: GetLineCommentsPayload) -> impl Future<Output = Answered<TaskLineComments>> + Send;

    /// `GetSearchDocuments`. A call; a socket may make it.
    fn get_search_documents(&self, cx: &Cx, payload: GetSearchDocumentsPayload) -> impl Future<Output = Answered<SearchDocuments>> + Send;

    /// `GetSearchFiles`. A call; a socket may make it.
    fn get_search_files(&self, cx: &Cx, payload: GetSearchFilesPayload) -> impl Future<Output = Answered<GetSearchFilesSuccess>> + Send;

    /// `GetTaskFindings`. A call; a socket may make it.
    fn get_task_findings(&self, cx: &Cx, payload: GetTaskFindingsPayload) -> impl Future<Output = Answered<TaskFindings>> + Send;

    /// `ReadCode`. A call; a socket may make it.
    fn read_code(&self, cx: &Cx, payload: ReadCodePayload) -> impl Future<Output = Answered<CodeText>> + Send;

    /// `SearchTasks`. A call; a socket may make it.
    fn search_tasks(&self, cx: &Cx, payload: SearchTasksPayload) -> impl Future<Output = Answered<FoundTasks>> + Send;
}

/// The `sessions` area's calls, as a workspace answers them.
pub trait SessionsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `Answer`. A command; a socket may not make it.
    fn answer(&self, cx: &Cx, payload: AnswerPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `AnswerCheckout`. A command; a socket may not make it.
    fn answer_checkout(&self, cx: &Cx, payload: AnswerCheckoutPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `AnswerQuestion`. A command; a socket may not make it.
    fn answer_question(&self, cx: &Cx, payload: AnswerQuestionPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `AnswerStuck`. A command; a socket may not make it.
    fn answer_stuck(&self, cx: &Cx, payload: AnswerStuckPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CompactContext`. A command; a socket may make it.
    fn compact_context(&self, cx: &Cx, payload: CompactContextPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `FixWithCoordinator`. A command; a socket may not make it.
    fn fix_with_coordinator(&self, cx: &Cx, payload: FixWithCoordinatorPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `HandOverHeld`. A command; a socket may not make it.
    fn hand_over_held(&self, cx: &Cx, payload: HandOverHeldPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `Interrupt`. A command; a socket may make it.
    fn interrupt(&self, cx: &Cx, payload: InterruptPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ListAgentCommands`. A call; a socket may make it.
    fn list_agent_commands(&self, cx: &Cx, payload: ListAgentCommandsPayload) -> impl Future<Output = Answered<AgentCommands>> + Send;

    /// `StartSession`. A command; a socket may make it.
    fn start_session(&self, cx: &Cx, payload: StartSessionPayload) -> impl Future<Output = Answered<String>> + Send;

    /// `StopSession`. A command; a socket may make it.
    fn stop_session(&self, cx: &Cx, payload: StopSessionPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `TryAgain`. A command; a socket may make it.
    fn try_again(&self, cx: &Cx, payload: TryAgainPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `UndoTurn`. A command; a socket may not make it.
    fn undo_turn(&self, cx: &Cx, payload: UndoTurnPayload) -> impl Future<Output = Answered<UndoTurnResult>> + Send;
}

/// The `settings` area's calls, as a workspace answers them.
pub trait SettingsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AnswerSettingChange`. A command; a socket may not make it.
    fn answer_setting_change(&self, cx: &Cx, payload: AnswerSettingChangePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ApplyPreset`. A command; a socket may make it.
    fn apply_preset(&self, cx: &Cx, payload: ApplyPresetPayload) -> impl Future<Output = Answered<String>> + Send;

    /// `DeclinePresetOffer`. A command; a socket may make it.
    fn decline_preset_offer(&self, cx: &Cx, payload: DeclinePresetOfferPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `EditPreset`. A command; a socket may make it.
    fn edit_preset(&self, cx: &Cx, payload: EditPresetPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `GetInstructions`. A call; a socket may make it.
    fn get_instructions(&self, cx: &Cx, payload: GetInstructionsPayload) -> impl Future<Output = Answered<Vec<Instructions>>> + Send;

    /// `GetSettingChanges`. A call; a socket may make it.
    fn get_setting_changes(&self, cx: &Cx, payload: GetSettingChangesPayload) -> impl Future<Output = Answered<Vec<SettingChanged>>> + Send;

    /// `GetSettings`. A call; a socket may make it.
    fn get_settings(&self, cx: &Cx) -> impl Future<Output = Answered<AppSettings>> + Send;

    /// `ListPresets`. A call; a socket may make it.
    fn list_presets(&self, cx: &Cx, payload: ListPresetsPayload) -> impl Future<Output = Answered<Vec<Preset>>> + Send;

    /// `RemovePreset`. A command; a socket may make it.
    fn remove_preset(&self, cx: &Cx, payload: RemovePresetPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ResetPreset`. A command; a socket may make it.
    fn reset_preset(&self, cx: &Cx, payload: ResetPresetPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SavePreset`. A command; a socket may make it.
    fn save_preset(&self, cx: &Cx, payload: SavePresetPayload) -> impl Future<Output = Answered<SavePresetSuccess>> + Send;

    /// `SetAgentsAtOnce`. A command; a socket may make it.
    fn set_agents_at_once(&self, cx: &Cx, payload: SetAgentsAtOncePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetCoAuthor`. A command; a socket may make it.
    fn set_co_author(&self, cx: &Cx, payload: SetCoAuthorPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetInstructions`. A command; a socket may not make it.
    fn set_instructions(&self, cx: &Cx, payload: SetInstructionsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetNewProjectDefaults`. A command; a socket may make it.
    fn set_new_project_defaults(&self, cx: &Cx, payload: SetNewProjectDefaultsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetPlansAndReviews`. A command; a socket may make it.
    fn set_plans_and_reviews(&self, cx: &Cx, payload: SetPlansAndReviewsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetPostTeamReviews`. A command; a socket may not make it.
    fn set_post_team_reviews(&self, cx: &Cx, payload: SetPostTeamReviewsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetReviewSeal`. A command; a socket may make it.
    fn set_review_seal(&self, cx: &Cx, payload: SetReviewSealPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetReviewSealStyle`. A command; a socket may make it.
    fn set_review_seal_style(&self, cx: &Cx, payload: SetReviewSealStylePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetRunOutside`. A command; a socket may make it.
    fn set_run_outside(&self, cx: &Cx, payload: SetRunOutsidePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetSendMidTurn`. A command; a socket may make it.
    fn set_send_mid_turn(&self, cx: &Cx, payload: SetSendMidTurnPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetShipRoute`. A command; a socket may make it.
    fn set_ship_route(&self, cx: &Cx, payload: SetShipRoutePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `TunePreset`. A command; a socket may make it.
    fn tune_preset(&self, cx: &Cx, payload: TunePresetPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `UndoSettingChange`. A command; a socket may not make it.
    fn undo_setting_change(&self, cx: &Cx, payload: UndoSettingChangePayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `skills` area's calls, as a workspace answers them.
pub trait SkillsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `ApproveSkill`. A command; a socket may make it.
    fn approve_skill(&self, cx: &Cx, payload: ApproveSkillPayload) -> impl Future<Output = Answered<InstalledSkill>> + Send;

    /// `CheckSkillUpdates`. A call; a socket may make it.
    fn check_skill_updates(&self, cx: &Cx) -> impl Future<Output = Answered<Vec<SkillUpdate>>> + Send;

    /// `FindSkills`. A call; a socket may make it.
    fn find_skills(&self, cx: &Cx, payload: FindSkillsPayload) -> impl Future<Output = Answered<SkillsFound>> + Send;

    /// `ListSkills`. A call; a socket may make it.
    fn list_skills(&self, cx: &Cx) -> impl Future<Output = Answered<SkillList>> + Send;

    /// `RollBackSkill`. A command; a socket may make it.
    fn roll_back_skill(&self, cx: &Cx, payload: RollBackSkillPayload) -> impl Future<Output = Answered<InstalledSkill>> + Send;

    /// `StageSkill`. A call; a socket may make it.
    fn stage_skill(&self, cx: &Cx, payload: StageSkillPayload) -> impl Future<Output = Answered<SkillReviewCard>> + Send;

    /// `UninstallSkill`. A command; a socket may make it.
    fn uninstall_skill(&self, cx: &Cx, payload: UninstallSkillPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `tasks` area's calls, as a workspace answers them.
pub trait TasksCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AbandonTask`. A command; a socket may make it.
    fn abandon_task(&self, cx: &Cx, payload: AbandonTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CreateTask`. A command; a socket may make it.
    fn create_task(&self, cx: &Cx, payload: CreateTaskPayload) -> impl Future<Output = Answered<TaskSummary>> + Send;

    /// `DropMove`. A command; a socket may not make it.
    fn drop_move(&self, cx: &Cx, payload: DropMovePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `GetBoard`. A call; a socket may make it; in the background lane.
    fn get_board(&self, cx: &Cx, payload: GetBoardPayload) -> impl Future<Output = Answered<BoardSnapshot>> + Send;

    /// `GetOlderSettled`. A call; a socket may make it.
    fn get_older_settled(&self, cx: &Cx, payload: GetOlderSettledPayload) -> impl Future<Output = Answered<GetOlderSettledSuccess>> + Send;

    /// `GetPins`. A call; a socket may make it.
    fn get_pins(&self, cx: &Cx, payload: GetPinsPayload) -> impl Future<Output = Answered<Vec<String>>> + Send;

    /// `KeepTaskForLater`. A command; a socket may make it.
    fn keep_task_for_later(&self, cx: &Cx, payload: KeepTaskForLaterPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `LineOldestFirst`. A command; a socket may make it.
    fn line_oldest_first(&self, cx: &Cx, payload: LineOldestFirstPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ListTasks`. A call; a socket may make it.
    fn list_tasks(&self, cx: &Cx, payload: ListTasksPayload) -> impl Future<Output = Answered<TaskList>> + Send;

    /// `MakeItAFullTask`. A command; a socket may make it.
    fn make_it_a_full_task(&self, cx: &Cx, payload: MakeItAFullTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `MarkTaskDone`. A command; a socket may make it.
    fn mark_task_done(&self, cx: &Cx, payload: MarkTaskDonePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `MoveInLine`. A command; a socket may make it.
    fn move_in_line(&self, cx: &Cx, payload: MoveInLinePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `MoveTask`. A command; a socket may not make it.
    fn move_task(&self, cx: &Cx, payload: MoveTaskPayload) -> impl Future<Output = Answered<MoveOutcome>> + Send;

    /// `MoveTaskTo`. A command; a socket may make it.
    fn move_task_to(&self, cx: &Cx, payload: MoveTaskToPayload) -> impl Future<Output = Answered<PlaceOutcome>> + Send;

    /// `PinTask`. A command; a socket may make it.
    fn pin_task(&self, cx: &Cx, payload: PinTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RenameTask`. A command; a socket may make it.
    fn rename_task(&self, cx: &Cx, payload: RenameTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ReopenTask`. A command; a socket may make it.
    fn reopen_task(&self, cx: &Cx, payload: ReopenTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ResumeTask`. A command; a socket may make it.
    fn resume_task(&self, cx: &Cx, payload: ResumeTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SeeTask`. A command; a socket may make it.
    fn see_task(&self, cx: &Cx, payload: SeeTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetTaskAllowEverything`. A command; a socket may not make it.
    fn set_task_allow_everything(&self, cx: &Cx, payload: SetTaskAllowEverythingPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SettledWithOnePress`. A command; a socket may make it.
    fn settled_with_one_press(&self, cx: &Cx, payload: SettledWithOnePressPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ShapeTask`. A command; a socket may make it.
    fn shape_task(&self, cx: &Cx, payload: ShapeTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `ShelveTask`. A command; a socket may make it.
    fn shelve_task(&self, cx: &Cx, payload: ShelveTaskPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `StartAnyway`. A command; a socket may make it.
    fn start_anyway(&self, cx: &Cx, payload: StartAnywayPayload) -> impl Future<Output = Answered<bool>> + Send;

    /// `StopTask`. A command; a socket may make it.
    fn stop_task(&self, cx: &Cx, payload: StopTaskPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `threads` area's calls, as a workspace answers them.
pub trait ThreadsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `ClearView`. A command; a socket may make it.
    fn clear_view(&self, cx: &Cx, payload: ClearViewPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CountTableRows`. A call; a socket may make it.
    fn count_table_rows(&self, cx: &Cx, payload: CountTableRowsPayload) -> impl Future<Output = Answered<CountTableRowsSuccess>> + Send;

    /// `GetThread`. A call; a socket may make it; in the background lane.
    fn get_thread(&self, cx: &Cx, payload: GetThreadPayload) -> impl Future<Output = Answered<ThreadSnapshot>> + Send;

    /// `GetThreadItem`. A call; a socket may make it; in the background lane.
    fn get_thread_item(&self, cx: &Cx, payload: GetThreadItemPayload) -> impl Future<Output = Answered<Option<ThreadItem>>> + Send;

    /// `GetThreadItems`. A call; a socket may make it; in the background lane.
    fn get_thread_items(&self, cx: &Cx, payload: GetThreadItemsPayload) -> impl Future<Output = Answered<Vec<ThreadItem>>> + Send;

    /// `ReadCanvasPiece`. A call; a socket may make it.
    fn read_canvas_piece(&self, cx: &Cx, payload: ReadCanvasPiecePayload) -> impl Future<Output = Answered<FilePiece>> + Send;

    /// `ReadDocument`. A call; a socket may make it.
    fn read_document(&self, cx: &Cx, payload: ReadDocumentPayload) -> impl Future<Output = Answered<DocumentText>> + Send;

    /// `ReadFilePiece`. A call; a socket may make it.
    fn read_file_piece(&self, cx: &Cx, payload: ReadFilePiecePayload) -> impl Future<Output = Answered<FilePiece>> + Send;

    /// `ReadOutput`. A call; a socket may make it.
    fn read_output(&self, cx: &Cx, payload: ReadOutputPayload) -> impl Future<Output = Answered<OutputText>> + Send;

    /// `ReadPicture`. A call; a socket may make it.
    fn read_picture(&self, cx: &Cx, payload: ReadPicturePayload) -> impl Future<Output = Answered<PictureBytes>> + Send;

    /// `ReadTable`. A call; a socket may make it.
    fn read_table(&self, cx: &Cx, payload: ReadTablePayload) -> impl Future<Output = Answered<TablePage>> + Send;

    /// `Send`. A command; a socket may make it.
    fn send(&self, cx: &Cx, payload: SendPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetThreadGoal`. A command; a socket may make it.
    fn set_thread_goal(&self, cx: &Cx, payload: SetThreadGoalPayload) -> impl Future<Output = Answered<Option<ThreadGoal>>> + Send;

    /// `ShowEarlier`. A command; a socket may make it.
    fn show_earlier(&self, cx: &Cx, payload: ShowEarlierPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `TakeBack`. A command; a socket may make it.
    fn take_back(&self, cx: &Cx, payload: TakeBackPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `UndoClearView`. A command; a socket may make it.
    fn undo_clear_view(&self, cx: &Cx, payload: UndoClearViewPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `tools` area's calls, as a workspace answers them.
pub trait ToolsCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AddServer`. A command; a socket may make it.
    fn add_server(&self, cx: &Cx, payload: AddServerPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CheckServers`. A command; a socket may make it.
    fn check_servers(&self, cx: &Cx, payload: CheckServersPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CheckSetup`. A command; a socket may make it.
    fn check_setup(&self, cx: &Cx, payload: CheckSetupPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `GetAgentTools`. A call; a socket may make it.
    fn get_agent_tools(&self, cx: &Cx, payload: GetAgentToolsPayload) -> impl Future<Output = Answered<AgentTools>> + Send;

    /// `GetServerDetail`. A call; a socket may make it.
    fn get_server_detail(&self, cx: &Cx, payload: GetServerDetailPayload) -> impl Future<Output = Answered<ServerDetail>> + Send;

    /// `PickToolWay`. A command; a socket may make it.
    fn pick_tool_way(&self, cx: &Cx, payload: PickToolWayPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RemoveServer`. A command; a socket may make it.
    fn remove_server(&self, cx: &Cx, payload: RemoveServerPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetToolInProject`. A command; a socket may make it.
    fn set_tool_in_project(&self, cx: &Cx, payload: SetToolInProjectPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetToolKeptOut`. A command; a socket may make it.
    fn set_tool_kept_out(&self, cx: &Cx, payload: SetToolKeptOutPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetToolRoles`. A command; a socket may make it.
    fn set_tool_roles(&self, cx: &Cx, payload: SetToolRolesPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetToolSync`. A command; a socket may make it.
    fn set_tool_sync(&self, cx: &Cx, payload: SetToolSyncPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SignInToolServer`. A command; a socket may not make it; only a window on the workspace's own computer may.
    fn sign_in_tool_server(&self, cx: &Cx, payload: SignInToolServerPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `UndoToolSync`. A command; a socket may make it.
    fn undo_tool_sync(&self, cx: &Cx, payload: UndoToolSyncPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `workers` area's calls, as a workspace answers them.
pub trait WorkersCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `AddWorker`. A command; a socket may make it; only the person's own clients may.
    fn add_worker(&self, cx: &Cx, payload: AddWorkerPayload) -> impl Future<Output = Answered<WorkerGrant>> + Send;

    /// `CancelWorkerUpdate`. A command; a socket may make it.
    fn cancel_worker_update(&self, cx: &Cx, payload: CancelWorkerUpdatePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CloseLaunchPreviewSocket`. A call; a socket may make it.
    fn close_launch_preview_socket(&self, cx: &Cx, payload: CloseLaunchPreviewSocketPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `CreateWorkerCode`. A call; a socket may make it; only the person's own clients may.
    fn create_worker_code(&self, cx: &Cx, payload: CreateWorkerCodePayload) -> impl Future<Output = Answered<CreateWorkerCodeSuccess>> + Send;

    /// `GetWorkers`. A call; a socket may make it.
    fn get_workers(&self, cx: &Cx) -> impl Future<Output = Answered<WorkspaceWorkers>> + Send;

    /// `ListProjectWorkers`. A call; a socket may make it.
    fn list_project_workers(&self, cx: &Cx, payload: ListProjectWorkersPayload) -> impl Future<Output = Answered<Vec<ProjectWorker>>> + Send;

    /// `OpenLaunchPreviewSocket`. A call; a socket may make it.
    fn open_launch_preview_socket(&self, cx: &Cx, payload: OpenLaunchPreviewSocketPayload) -> impl Future<Output = Answered<WorkerPreviewSocketId>> + Send;

    /// `PrepareWorkerSnapshot`. A call; a socket may make it.
    fn prepare_worker_snapshot(&self, cx: &Cx, payload: PrepareWorkerSnapshotPayload) -> impl Future<Output = Answered<WorkerSnapshot>> + Send;

    /// `ReadLaunchPreview`. A call; a socket may make it.
    fn read_launch_preview(&self, cx: &Cx, payload: ReadLaunchPreviewPayload) -> impl Future<Output = Answered<WorkerPreviewResponse>> + Send;

    /// `ReadLaunchPreviewSocket`. A stream; a socket may make it.
    fn read_launch_preview_socket(&self, cx: &Cx, payload: ReadLaunchPreviewSocketPayload) -> impl Stream<Item = Answered<Vec<WorkerPreviewSocketData>>> + Send + 'static + use<Self, Cx>;

    /// `ReadWorkerFile`. A call; a socket may make it.
    fn read_worker_file(&self, cx: &Cx, payload: ReadWorkerFilePayload) -> impl Future<Output = Answered<WorkerFile>> + Send;

    /// `ReadWorkerSnapshotChunk`. A call; a socket may make it.
    fn read_worker_snapshot_chunk(&self, cx: &Cx, payload: ReadWorkerSnapshotChunkPayload) -> impl Future<Output = Answered<WorkerSnapshotChunk>> + Send;

    /// `ReleaseWorkerSnapshot`. A call; a socket may make it.
    fn release_worker_snapshot(&self, cx: &Cx, payload: ReleaseWorkerSnapshotPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `RemoveWorker`. A command; a socket may make it; only the person's own clients may.
    fn remove_worker(&self, cx: &Cx, payload: RemoveWorkerPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetWorkerAgentsAtOnce`. A command; a socket may make it; only the person's own clients may.
    fn set_worker_agents_at_once(&self, cx: &Cx, payload: SetWorkerAgentsAtOncePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SetWorkerProjects`. A command; a socket may make it; only the person's own clients may.
    fn set_worker_projects(&self, cx: &Cx, payload: SetWorkerProjectsPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `UpdateWorker`. A command; a socket may make it.
    fn update_worker(&self, cx: &Cx, payload: UpdateWorkerPayload) -> impl Future<Output = Answered<()>> + Send;

    /// `WriteLaunchPreviewSocket`. A call; a socket may make it.
    fn write_launch_preview_socket(&self, cx: &Cx, payload: WriteLaunchPreviewSocketPayload) -> impl Future<Output = Answered<()>> + Send;
}

/// The `workspace` area's calls, as a workspace answers them.
pub trait WorkspaceCalls<Cx: Sync + ?Sized>: Send + Sync {
    /// `GetHome`. A call; a socket may make it; in the background lane.
    fn get_home(&self, cx: &Cx, payload: GetHomePayload) -> impl Future<Output = Answered<HomeSnapshot>> + Send;

    /// `GetLoad`. A call; a socket may make it.
    fn get_load(&self, cx: &Cx) -> impl Future<Output = Answered<Load>> + Send;

    /// `GetMachine`. A call; a socket may make it.
    fn get_machine(&self, cx: &Cx) -> impl Future<Output = Answered<Machine>> + Send;

    /// `GetMissedReports`. A call; a socket may make it.
    fn get_missed_reports(&self, cx: &Cx) -> impl Future<Output = Answered<Vec<MissedReports>>> + Send;

    /// `GetPlaces`. A call; a socket may make it.
    fn get_places(&self, cx: &Cx) -> impl Future<Output = Answered<Places>> + Send;

    /// `LeftHome`. A command; a socket may make it.
    fn left_home(&self, cx: &Cx, payload: LeftHomePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `SayPresence`. A call; a socket may make it.
    fn say_presence(&self, cx: &Cx, payload: SayPresencePayload) -> impl Future<Output = Answered<()>> + Send;

    /// `Status`. A call; a socket may make it.
    fn status(&self, cx: &Cx, payload: StatusPayload) -> impl Future<Output = Answered<Status>> + Send;

    /// `Watch`. A stream; a socket may make it.
    fn watch(&self, cx: &Cx, payload: WatchPayload) -> impl Stream<Item = Answered<Vec<HeardEvent>>> + Send + 'static + use<Self, Cx>;

    /// `WatchFrom`. A stream; a socket may make it.
    fn watch_from(&self, cx: &Cx, payload: WatchFromPayload) -> impl Stream<Item = Answered<Vec<HeardEvent>>> + Send + 'static + use<Self, Cx>;

    /// `WatchLive`. A stream; a socket may make it.
    fn watch_live(&self, cx: &Cx, payload: WatchLivePayload) -> impl Stream<Item = Answered<Vec<HeardLiveLaneEvent>>> + Send + 'static + use<Self, Cx>;
}

/// Every area's calls: what a workspace implements to answer the whole API.
pub trait Api<Cx: Sync + ?Sized>:
    AccountsCalls<Cx> +
    ApprovalsCalls<Cx> +
    AttentionCalls<Cx> +
    AutomationsCalls<Cx> +
    CanvasesCalls<Cx> +
    ChangesCalls<Cx> +
    CloudCalls<Cx> +
    CollectionsCalls<Cx> +
    ConnectionsCalls<Cx> +
    CoordinatorCalls<Cx> +
    DevicesCalls<Cx> +
    FoldersCalls<Cx> +
    LaunchesCalls<Cx> +
    ModelsCalls<Cx> +
    PlansCalls<Cx> +
    ProjectsCalls<Cx> +
    ReviewsCalls<Cx> +
    SearchCalls<Cx> +
    SessionsCalls<Cx> +
    SettingsCalls<Cx> +
    SkillsCalls<Cx> +
    TasksCalls<Cx> +
    ThreadsCalls<Cx> +
    ToolsCalls<Cx> +
    WorkersCalls<Cx> +
    WorkspaceCalls<Cx>
{
}

impl<Cx: Sync + ?Sized, H> Api<Cx> for H where
    H: AccountsCalls<Cx>
        + ApprovalsCalls<Cx>
        + AttentionCalls<Cx>
        + AutomationsCalls<Cx>
        + CanvasesCalls<Cx>
        + ChangesCalls<Cx>
        + CloudCalls<Cx>
        + CollectionsCalls<Cx>
        + ConnectionsCalls<Cx>
        + CoordinatorCalls<Cx>
        + DevicesCalls<Cx>
        + FoldersCalls<Cx>
        + LaunchesCalls<Cx>
        + ModelsCalls<Cx>
        + PlansCalls<Cx>
        + ProjectsCalls<Cx>
        + ReviewsCalls<Cx>
        + SearchCalls<Cx>
        + SessionsCalls<Cx>
        + SettingsCalls<Cx>
        + SkillsCalls<Cx>
        + TasksCalls<Cx>
        + ThreadsCalls<Cx>
        + ToolsCalls<Cx>
        + WorkersCalls<Cx>
        + WorkspaceCalls<Cx>
{
}

/// A call by its name, given to its method: its payload read and checked, and what it answers or streams written as the
/// wire's JSON. `None` for a name the API doesn't have.
pub fn route<Cx: Send + Sync + 'static, H: Api<Cx> + 'static>(
    handler: &Arc<H>,
    cx: &Arc<Cx>,
    tag: &str,
    payload: Value,
) -> Option<Routed> {
    let (handler, cx) = (handler.clone(), cx.clone());
    Some(match tag {
        "AbandonTask" => answer::<calls::AbandonTask, _>(payload, move |payload| async move { handler.abandon_task(&cx, payload).await }),
        "AddAccount" => answer::<calls::AddAccount, _>(payload, move |payload| async move { handler.add_account(&cx, payload).await }),
        "AddParentRemote" => answer::<calls::AddParentRemote, _>(payload, move |payload| async move { handler.add_parent_remote(&cx, payload).await }),
        "AddRepositories" => answer::<calls::AddRepositories, _>(payload, move |payload| async move { handler.add_repositories(&cx, payload).await }),
        "AddServer" => answer::<calls::AddServer, _>(payload, move |payload| async move { handler.add_server(&cx, payload).await }),
        "AddWorker" => answer::<calls::AddWorker, _>(payload, move |payload| async move { handler.add_worker(&cx, payload).await }),
        "Answer" => answer::<calls::Answer, _>(payload, move |payload| async move { handler.answer(&cx, payload).await }),
        "AnswerCheckout" => answer::<calls::AnswerCheckout, _>(payload, move |payload| async move { handler.answer_checkout(&cx, payload).await }),
        "AnswerQuestion" => answer::<calls::AnswerQuestion, _>(payload, move |payload| async move { handler.answer_question(&cx, payload).await }),
        "AnswerSettingChange" => answer::<calls::AnswerSettingChange, _>(payload, move |payload| async move { handler.answer_setting_change(&cx, payload).await }),
        "AnswerStuck" => answer::<calls::AnswerStuck, _>(payload, move |payload| async move { handler.answer_stuck(&cx, payload).await }),
        "AnswerTaskAsk" => answer::<calls::AnswerTaskAsk, _>(payload, move |payload| async move { handler.answer_task_ask(&cx, payload).await }),
        "ApplyIssueChanges" => answer::<calls::ApplyIssueChanges, _>(payload, move |payload| async move { handler.apply_issue_changes(&cx, payload).await }),
        "ApplyPreset" => answer::<calls::ApplyPreset, _>(payload, move |payload| async move { handler.apply_preset(&cx, payload).await }),
        "ApproveSkill" => answer::<calls::ApproveSkill, _>(payload, move |payload| async move { handler.approve_skill(&cx, payload).await }),
        "AttachPullRequest" => answer::<calls::AttachPullRequest, _>(payload, move |payload| async move { handler.attach_pull_request(&cx, payload).await }),
        "AttachTerminal" => stream::<calls::AttachTerminal, _>(payload, move |payload| handler.attach_terminal(&cx, payload)),
        "BeginApproval" => answer::<calls::BeginApproval, _>(payload, move |payload| async move { handler.begin_approval(&cx, payload).await }),
        "BringIn" => answer::<calls::BringIn, _>(payload, move |payload| async move { handler.bring_in(&cx, payload).await }),
        "CancelAccountSignIn" => answer::<calls::CancelAccountSignIn, _>(payload, move |payload| async move { handler.cancel_account_sign_in(&cx, payload).await }),
        "CancelCloudDeletion" => answer::<calls::CancelCloudDeletion, _>(payload, move |payload| async move { handler.cancel_cloud_deletion(&cx, payload).await }),
        "CancelCloudSignIn" => answer::<calls::CancelCloudSignIn, _>(payload, move |payload| async move { handler.cancel_cloud_sign_in(&cx, payload).await }),
        "CancelSignIn" => answer::<calls::CancelSignIn, _>(payload, move |payload| async move { handler.cancel_sign_in(&cx, payload).await }),
        "CancelWorkerUpdate" => answer::<calls::CancelWorkerUpdate, _>(payload, move |payload| async move { handler.cancel_worker_update(&cx, payload).await }),
        "ChangeAutomation" => answer::<calls::ChangeAutomation, _>(payload, move |payload| async move { handler.change_automation(&cx, payload).await }),
        "ChangeCloudProfile" => answer::<calls::ChangeCloudProfile, _>(payload, move |payload| async move { handler.change_cloud_profile(&cx, payload).await }),
        "ChangeIssueDraft" => answer::<calls::ChangeIssueDraft, _>(payload, move |payload| async move { handler.change_issue_draft(&cx, payload).await }),
        "ChangePlan" => answer::<calls::ChangePlan, _>(payload, move |payload| async move { handler.change_plan(&cx, payload).await }),
        "ChangeReviewDraft" => answer::<calls::ChangeReviewDraft, _>(payload, move |payload| async move { handler.change_review_draft(&cx, payload).await }),
        "ChangeTeam" => answer::<calls::ChangeTeam, _>(payload, move |payload| async move { handler.change_team(&cx, payload).await }),
        "CheckAcpConnection" => answer::<calls::CheckAcpConnection, _>(payload, move |payload| async move { handler.check_acp_connection(&cx, payload).await }),
        "CheckConnection" => answer::<calls::CheckConnection, _>(payload, move |payload| async move { handler.check_connection(&cx, payload).await }),
        "CheckServers" => answer::<calls::CheckServers, _>(payload, move |payload| async move { handler.check_servers(&cx, payload).await }),
        "CheckSetup" => answer::<calls::CheckSetup, _>(payload, move |payload| async move { handler.check_setup(&cx, payload).await }),
        "CheckSkillUpdates" => answer::<calls::CheckSkillUpdates, _>(payload, move |_| async move { handler.check_skill_updates(&cx).await }),
        "CleanUpFolders" => answer::<calls::CleanUpFolders, _>(payload, move |payload| async move { handler.clean_up_folders(&cx, payload).await }),
        "ClearBackground" => answer::<calls::ClearBackground, _>(payload, move |payload| async move { handler.clear_background(&cx, payload).await }),
        "ClearLaunch" => answer::<calls::ClearLaunch, _>(payload, move |payload| async move { handler.clear_launch(&cx, payload).await }),
        "ClearView" => answer::<calls::ClearView, _>(payload, move |payload| async move { handler.clear_view(&cx, payload).await }),
        "CloneRepository" => answer::<calls::CloneRepository, _>(payload, move |payload| async move { handler.clone_repository(&cx, payload).await }),
        "CloseLaunchPreviewSocket" => answer::<calls::CloseLaunchPreviewSocket, _>(payload, move |payload| async move { handler.close_launch_preview_socket(&cx, payload).await }),
        "ClosePullRequest" => answer::<calls::ClosePullRequest, _>(payload, move |payload| async move { handler.close_pull_request(&cx, payload).await }),
        "CloseTerminal" => answer::<calls::CloseTerminal, _>(payload, move |payload| async move { handler.close_terminal(&cx, payload).await }),
        "CompactContext" => answer::<calls::CompactContext, _>(payload, move |payload| async move { handler.compact_context(&cx, payload).await }),
        "ConfirmApprover" => answer::<calls::ConfirmApprover, _>(payload, move |payload| async move { handler.confirm_approver(&cx, payload).await }),
        "ConfirmCloudIdentity" => answer::<calls::ConfirmCloudIdentity, _>(payload, move |payload| async move { handler.confirm_cloud_identity(&cx, payload).await }),
        "ConnectCli" => answer::<calls::ConnectCli, _>(payload, move |payload| async move { handler.connect_cli(&cx, payload).await }),
        "ConnectToken" => answer::<calls::ConnectToken, _>(payload, move |payload| async move { handler.connect_token(&cx, payload).await }),
        "CountTableRows" => answer::<calls::CountTableRows, _>(payload, move |payload| async move { handler.count_table_rows(&cx, payload).await }),
        "CreateApproverEnrollment" => answer::<calls::CreateApproverEnrollment, _>(payload, move |payload| async move { handler.create_approver_enrollment(&cx, payload).await }),
        "CreateBranch" => answer::<calls::CreateBranch, _>(payload, move |payload| async move { handler.create_branch(&cx, payload).await }),
        "CreatePairingCode" => answer::<calls::CreatePairingCode, _>(payload, move |_| async move { handler.create_pairing_code(&cx).await }),
        "CreateTask" => answer::<calls::CreateTask, _>(payload, move |payload| async move { handler.create_task(&cx, payload).await }),
        "CreateWorkerCode" => answer::<calls::CreateWorkerCode, _>(payload, move |payload| async move { handler.create_worker_code(&cx, payload).await }),
        "DeclinePresetOffer" => answer::<calls::DeclinePresetOffer, _>(payload, move |payload| async move { handler.decline_preset_offer(&cx, payload).await }),
        "DeclineReview" => answer::<calls::DeclineReview, _>(payload, move |payload| async move { handler.decline_review(&cx, payload).await }),
        "DeleteAutomation" => answer::<calls::DeleteAutomation, _>(payload, move |payload| async move { handler.delete_automation(&cx, payload).await }),
        "DeleteCanvas" => answer::<calls::DeleteCanvas, _>(payload, move |payload| async move { handler.delete_canvas(&cx, payload).await }),
        "DiscardIssueChanges" => answer::<calls::DiscardIssueChanges, _>(payload, move |payload| async move { handler.discard_issue_changes(&cx, payload).await }),
        "DiscardIssueDraft" => answer::<calls::DiscardIssueDraft, _>(payload, move |payload| async move { handler.discard_issue_draft(&cx, payload).await }),
        "DiscardReviewDraft" => answer::<calls::DiscardReviewDraft, _>(payload, move |payload| async move { handler.discard_review_draft(&cx, payload).await }),
        "Disconnect" => answer::<calls::Disconnect, _>(payload, move |payload| async move { handler.disconnect(&cx, payload).await }),
        "DismissSignInEnding" => answer::<calls::DismissSignInEnding, _>(payload, move |payload| async move { handler.dismiss_sign_in_ending(&cx, payload).await }),
        "DropChange" => answer::<calls::DropChange, _>(payload, move |payload| async move { handler.drop_change(&cx, payload).await }),
        "DropMove" => answer::<calls::DropMove, _>(payload, move |payload| async move { handler.drop_move(&cx, payload).await }),
        "DropProjectNote" => answer::<calls::DropProjectNote, _>(payload, move |payload| async move { handler.drop_project_note(&cx, payload).await }),
        "DropRunnable" => answer::<calls::DropRunnable, _>(payload, move |payload| async move { handler.drop_runnable(&cx, payload).await }),
        "EditPreset" => answer::<calls::EditPreset, _>(payload, move |payload| async move { handler.edit_preset(&cx, payload).await }),
        "EditProjectNote" => answer::<calls::EditProjectNote, _>(payload, move |payload| async move { handler.edit_project_note(&cx, payload).await }),
        "EndCloudPlace" => answer::<calls::EndCloudPlace, _>(payload, move |payload| async move { handler.end_cloud_place(&cx, payload).await }),
        "EnrollApprover" => answer::<calls::EnrollApprover, _>(payload, move |payload| async move { handler.enroll_approver(&cx, payload).await }),
        "FileIssueDraft" => answer::<calls::FileIssueDraft, _>(payload, move |payload| async move { handler.file_issue_draft(&cx, payload).await }),
        "FindAccounts" => answer::<calls::FindAccounts, _>(payload, move |payload| async move { handler.find_accounts(&cx, payload).await }),
        "FindCode" => answer::<calls::FindCode, _>(payload, move |payload| async move { handler.find_code(&cx, payload).await }),
        "FindProjects" => answer::<calls::FindProjects, _>(payload, move |payload| async move { handler.find_projects(&cx, payload).await }),
        "FindServer" => answer::<calls::FindServer, _>(payload, move |payload| async move { handler.find_server(&cx, payload).await }),
        "FindSkills" => answer::<calls::FindSkills, _>(payload, move |payload| async move { handler.find_skills(&cx, payload).await }),
        "FindWorkspaceFolders" => answer::<calls::FindWorkspaceFolders, _>(payload, move |_| async move { handler.find_workspace_folders(&cx).await }),
        "FixAfterMerge" => answer::<calls::FixAfterMerge, _>(payload, move |payload| async move { handler.fix_after_merge(&cx, payload).await }),
        "FixWithCoordinator" => answer::<calls::FixWithCoordinator, _>(payload, move |payload| async move { handler.fix_with_coordinator(&cx, payload).await }),
        "ForgetConversation" => answer::<calls::ForgetConversation, _>(payload, move |payload| async move { handler.forget_conversation(&cx, payload).await }),
        "GetAccountSignIn" => answer::<calls::GetAccountSignIn, _>(payload, move |payload| async move { handler.get_account_sign_in(&cx, payload).await }),
        "GetAgentCatalog" => answer::<calls::GetAgentCatalog, _>(payload, move |payload| async move { handler.get_agent_catalog(&cx, payload).await }),
        "GetAgentTools" => answer::<calls::GetAgentTools, _>(payload, move |payload| async move { handler.get_agent_tools(&cx, payload).await }),
        "GetArtifactsPlace" => answer::<calls::GetArtifactsPlace, _>(payload, move |payload| async move { handler.get_artifacts_place(&cx, payload).await }),
        "GetAutomation" => answer::<calls::GetAutomation, _>(payload, move |payload| async move { handler.get_automation(&cx, payload).await }),
        "GetAutomations" => answer::<calls::GetAutomations, _>(payload, move |payload| async move { handler.get_automations(&cx, payload).await }),
        "GetBoard" => answer::<calls::GetBoard, _>(payload, move |payload| async move { handler.get_board(&cx, payload).await }),
        "GetCanvas" => answer::<calls::GetCanvas, _>(payload, move |payload| async move { handler.get_canvas(&cx, payload).await }),
        "GetCloudAccount" => answer::<calls::GetCloudAccount, _>(payload, move |_| async move { handler.get_cloud_account(&cx).await }),
        "GetCloudPlaces" => answer::<calls::GetCloudPlaces, _>(payload, move |_| async move { handler.get_cloud_places(&cx).await }),
        "GetCloudSignIn" => answer::<calls::GetCloudSignIn, _>(payload, move |payload| async move { handler.get_cloud_sign_in(&cx, payload).await }),
        "GetCloudSignInWays" => answer::<calls::GetCloudSignInWays, _>(payload, move |_| async move { handler.get_cloud_sign_in_ways(&cx).await }),
        "GetCollections" => answer::<calls::GetCollections, _>(payload, move |payload| async move { handler.get_collections(&cx, payload).await }),
        "GetConnectGuide" => answer::<calls::GetConnectGuide, _>(payload, move |payload| async move { handler.get_connect_guide(&cx, payload).await }),
        "GetConnectionInfo" => answer::<calls::GetConnectionInfo, _>(payload, move |_| async move { handler.get_connection_info(&cx).await }),
        "GetCoordinator" => answer::<calls::GetCoordinator, _>(payload, move |payload| async move { handler.get_coordinator(&cx, payload).await }),
        "GetFileDiff" => answer::<calls::GetFileDiff, _>(payload, move |payload| async move { handler.get_file_diff(&cx, payload).await }),
        "GetHome" => answer::<calls::GetHome, _>(payload, move |payload| async move { handler.get_home(&cx, payload).await }),
        "GetInstructions" => answer::<calls::GetInstructions, _>(payload, move |payload| async move { handler.get_instructions(&cx, payload).await }),
        "GetLineComments" => answer::<calls::GetLineComments, _>(payload, move |payload| async move { handler.get_line_comments(&cx, payload).await }),
        "GetLoad" => answer::<calls::GetLoad, _>(payload, move |_| async move { handler.get_load(&cx).await }),
        "GetMachine" => answer::<calls::GetMachine, _>(payload, move |_| async move { handler.get_machine(&cx).await }),
        "GetMissedReports" => answer::<calls::GetMissedReports, _>(payload, move |_| async move { handler.get_missed_reports(&cx).await }),
        "GetModelRooms" => answer::<calls::GetModelRooms, _>(payload, move |payload| async move { handler.get_model_rooms(&cx, payload).await }),
        "GetModels" => answer::<calls::GetModels, _>(payload, move |_| async move { handler.get_models(&cx).await }),
        "GetOlderSettled" => answer::<calls::GetOlderSettled, _>(payload, move |payload| async move { handler.get_older_settled(&cx, payload).await }),
        "GetOwnApprover" => answer::<calls::GetOwnApprover, _>(payload, move |_| async move { handler.get_own_approver(&cx).await }),
        "GetOwnApproverEnrollment" => answer::<calls::GetOwnApproverEnrollment, _>(payload, move |_| async move { handler.get_own_approver_enrollment(&cx).await }),
        "GetPairingStatus" => answer::<calls::GetPairingStatus, _>(payload, move |payload| async move { handler.get_pairing_status(&cx, payload).await }),
        "GetPhoneAccess" => answer::<calls::GetPhoneAccess, _>(payload, move |_| async move { handler.get_phone_access(&cx).await }),
        "GetPins" => answer::<calls::GetPins, _>(payload, move |payload| async move { handler.get_pins(&cx, payload).await }),
        "GetPlaces" => answer::<calls::GetPlaces, _>(payload, move |_| async move { handler.get_places(&cx).await }),
        "GetPlanUsage" => answer::<calls::GetPlanUsage, _>(payload, move |payload| async move { handler.get_plan_usage(&cx, payload).await }),
        "GetProjectNotes" => answer::<calls::GetProjectNotes, _>(payload, move |payload| async move { handler.get_project_notes(&cx, payload).await }),
        "GetProjectPulse" => answer::<calls::GetProjectPulse, _>(payload, move |payload| async move { handler.get_project_pulse(&cx, payload).await }),
        "GetProjectRules" => answer::<calls::GetProjectRules, _>(payload, move |payload| async move { handler.get_project_rules(&cx, payload).await }),
        "GetProjectTracker" => answer::<calls::GetProjectTracker, _>(payload, move |payload| async move { handler.get_project_tracker(&cx, payload).await }),
        "GetRelayReach" => answer::<calls::GetRelayReach, _>(payload, move |_| async move { handler.get_relay_reach(&cx).await }),
        "GetRepositories" => answer::<calls::GetRepositories, _>(payload, move |payload| async move { handler.get_repositories(&cx, payload).await }),
        "GetRepositoryScripts" => answer::<calls::GetRepositoryScripts, _>(payload, move |payload| async move { handler.get_repository_scripts(&cx, payload).await }),
        "GetRunnableRefs" => answer::<calls::GetRunnableRefs, _>(payload, move |payload| async move { handler.get_runnable_refs(&cx, payload).await }),
        "GetSearchDocuments" => answer::<calls::GetSearchDocuments, _>(payload, move |payload| async move { handler.get_search_documents(&cx, payload).await }),
        "GetSearchFiles" => answer::<calls::GetSearchFiles, _>(payload, move |payload| async move { handler.get_search_files(&cx, payload).await }),
        "GetServerDetail" => answer::<calls::GetServerDetail, _>(payload, move |payload| async move { handler.get_server_detail(&cx, payload).await }),
        "GetSettingChanges" => answer::<calls::GetSettingChanges, _>(payload, move |payload| async move { handler.get_setting_changes(&cx, payload).await }),
        "GetSettings" => answer::<calls::GetSettings, _>(payload, move |_| async move { handler.get_settings(&cx).await }),
        "GetSignIn" => answer::<calls::GetSignIn, _>(payload, move |payload| async move { handler.get_sign_in(&cx, payload).await }),
        "GetStorageSize" => answer::<calls::GetStorageSize, _>(payload, move |payload| async move { handler.get_storage_size(&cx, payload).await }),
        "GetTaskFindings" => answer::<calls::GetTaskFindings, _>(payload, move |payload| async move { handler.get_task_findings(&cx, payload).await }),
        "GetTaskFolders" => answer::<calls::GetTaskFolders, _>(payload, move |_| async move { handler.get_task_folders(&cx).await }),
        "GetThread" => answer::<calls::GetThread, _>(payload, move |payload| async move { handler.get_thread(&cx, payload).await }),
        "GetThreadItem" => answer::<calls::GetThreadItem, _>(payload, move |payload| async move { handler.get_thread_item(&cx, payload).await }),
        "GetThreadItems" => answer::<calls::GetThreadItems, _>(payload, move |payload| async move { handler.get_thread_items(&cx, payload).await }),
        "GetVocabulary" => answer::<calls::GetVocabulary, _>(payload, move |payload| async move { handler.get_vocabulary(&cx, payload).await }),
        "GetWorkers" => answer::<calls::GetWorkers, _>(payload, move |_| async move { handler.get_workers(&cx).await }),
        "GrantWorkspaceFolder" => answer::<calls::GrantWorkspaceFolder, _>(payload, move |payload| async move { handler.grant_workspace_folder(&cx, payload).await }),
        "HandOverHeld" => answer::<calls::HandOverHeld, _>(payload, move |payload| async move { handler.hand_over_held(&cx, payload).await }),
        "HoldDraft" => answer::<calls::HoldDraft, _>(payload, move |payload| async move { handler.hold_draft(&cx, payload).await }),
        "HoldPlan" => answer::<calls::HoldPlan, _>(payload, move |payload| async move { handler.hold_plan(&cx, payload).await }),
        "InstallAgent" => answer::<calls::InstallAgent, _>(payload, move |payload| async move { handler.install_agent(&cx, payload).await }),
        "Interrupt" => answer::<calls::Interrupt, _>(payload, move |payload| async move { handler.interrupt(&cx, payload).await }),
        "IssueDevicePairing" => answer::<calls::IssueDevicePairing, _>(payload, move |payload| async move { handler.issue_device_pairing(&cx, payload).await }),
        "JoinChanges" => answer::<calls::JoinChanges, _>(payload, move |payload| async move { handler.join_changes(&cx, payload).await }),
        "KeepRunnable" => answer::<calls::KeepRunnable, _>(payload, move |payload| async move { handler.keep_runnable(&cx, payload).await }),
        "KeepTaskForLater" => answer::<calls::KeepTaskForLater, _>(payload, move |payload| async move { handler.keep_task_for_later(&cx, payload).await }),
        "KeepTheModel" => answer::<calls::KeepTheModel, _>(payload, move |payload| async move { handler.keep_the_model(&cx, payload).await }),
        "LeaveAfterMerge" => answer::<calls::LeaveAfterMerge, _>(payload, move |payload| async move { handler.leave_after_merge(&cx, payload).await }),
        "LeaveMergeLine" => answer::<calls::LeaveMergeLine, _>(payload, move |payload| async move { handler.leave_merge_line(&cx, payload).await }),
        "LeaveOutCommits" => answer::<calls::LeaveOutCommits, _>(payload, move |payload| async move { handler.leave_out_commits(&cx, payload).await }),
        "LeaveOutRepository" => answer::<calls::LeaveOutRepository, _>(payload, move |payload| async move { handler.leave_out_repository(&cx, payload).await }),
        "LeftHome" => answer::<calls::LeftHome, _>(payload, move |payload| async move { handler.left_home(&cx, payload).await }),
        "LineOldestFirst" => answer::<calls::LineOldestFirst, _>(payload, move |payload| async move { handler.line_oldest_first(&cx, payload).await }),
        "ListAgentCommands" => answer::<calls::ListAgentCommands, _>(payload, move |payload| async move { handler.list_agent_commands(&cx, payload).await }),
        "ListApprovers" => answer::<calls::ListApprovers, _>(payload, move |_| async move { handler.list_approvers(&cx).await }),
        "ListArtifactsDrawing" => answer::<calls::ListArtifactsDrawing, _>(payload, move |payload| async move { handler.list_artifacts_drawing(&cx, payload).await }),
        "ListCanvases" => answer::<calls::ListCanvases, _>(payload, move |payload| async move { handler.list_canvases(&cx, payload).await }),
        "ListClientDevices" => answer::<calls::ListClientDevices, _>(payload, move |payload| async move { handler.list_client_devices(&cx, payload).await }),
        "ListConnections" => answer::<calls::ListConnections, _>(payload, move |payload| async move { handler.list_connections(&cx, payload).await }),
        "ListContainers" => answer::<calls::ListContainers, _>(payload, move |payload| async move { handler.list_containers(&cx, payload).await }),
        "ListEditors" => answer::<calls::ListEditors, _>(payload, move |_| async move { handler.list_editors(&cx).await }),
        "ListHostRepositories" => answer::<calls::ListHostRepositories, _>(payload, move |payload| async move { handler.list_host_repositories(&cx, payload).await }),
        "ListIssues" => answer::<calls::ListIssues, _>(payload, move |payload| async move { handler.list_issues(&cx, payload).await }),
        "ListLaunches" => answer::<calls::ListLaunches, _>(payload, move |payload| async move { handler.list_launches(&cx, payload).await }),
        "ListPresets" => answer::<calls::ListPresets, _>(payload, move |payload| async move { handler.list_presets(&cx, payload).await }),
        "ListProjectWorkers" => answer::<calls::ListProjectWorkers, _>(payload, move |payload| async move { handler.list_project_workers(&cx, payload).await }),
        "ListProjects" => answer::<calls::ListProjects, _>(payload, move |payload| async move { handler.list_projects(&cx, payload).await }),
        "ListRepositoryFolders" => answer::<calls::ListRepositoryFolders, _>(payload, move |payload| async move { handler.list_repository_folders(&cx, payload).await }),
        "ListRepositoryOwners" => answer::<calls::ListRepositoryOwners, _>(payload, move |payload| async move { handler.list_repository_owners(&cx, payload).await }),
        "ListSkills" => answer::<calls::ListSkills, _>(payload, move |_| async move { handler.list_skills(&cx).await }),
        "ListTasks" => answer::<calls::ListTasks, _>(payload, move |payload| async move { handler.list_tasks(&cx, payload).await }),
        "ListTerminals" => answer::<calls::ListTerminals, _>(payload, move |payload| async move { handler.list_terminals(&cx, payload).await }),
        "LookElsewhere" => answer::<calls::LookElsewhere, _>(payload, move |payload| async move { handler.look_elsewhere(&cx, payload).await }),
        "LookForConflicts" => answer::<calls::LookForConflicts, _>(payload, move |payload| async move { handler.look_for_conflicts(&cx, payload).await }),
        "MakeAutomation" => answer::<calls::MakeAutomation, _>(payload, move |payload| async move { handler.make_automation(&cx, payload).await }),
        "MakeItAFullTask" => answer::<calls::MakeItAFullTask, _>(payload, move |payload| async move { handler.make_it_a_full_task(&cx, payload).await }),
        "MakeRepository" => answer::<calls::MakeRepository, _>(payload, move |payload| async move { handler.make_repository(&cx, payload).await }),
        "MarkReady" => answer::<calls::MarkReady, _>(payload, move |payload| async move { handler.mark_ready(&cx, payload).await }),
        "MarkTaskDone" => answer::<calls::MarkTaskDone, _>(payload, move |payload| async move { handler.mark_task_done(&cx, payload).await }),
        "Merge" => answer::<calls::Merge, _>(payload, move |payload| async move { handler.merge(&cx, payload).await }),
        "MergeHere" => answer::<calls::MergeHere, _>(payload, move |payload| async move { handler.merge_here(&cx, payload).await }),
        "MergeNote" => answer::<calls::MergeNote, _>(payload, move |payload| async move { handler.merge_note(&cx, payload).await }),
        "MergeWhenGreen" => answer::<calls::MergeWhenGreen, _>(payload, move |payload| async move { handler.merge_when_green(&cx, payload).await }),
        "MoveInLine" => answer::<calls::MoveInLine, _>(payload, move |payload| async move { handler.move_in_line(&cx, payload).await }),
        "MoveTask" => answer::<calls::MoveTask, _>(payload, move |payload| async move { handler.move_task(&cx, payload).await }),
        "MoveTaskTo" => answer::<calls::MoveTaskTo, _>(payload, move |payload| async move { handler.move_task_to(&cx, payload).await }),
        "NewRelayKey" => answer::<calls::NewRelayKey, _>(payload, move |payload| async move { handler.new_relay_key(&cx, payload).await }),
        "OpenChange" => answer::<calls::OpenChange, _>(payload, move |payload| async move { handler.open_change(&cx, payload).await }),
        "OpenCode" => answer::<calls::OpenCode, _>(payload, move |payload| async move { handler.open_code(&cx, payload).await }),
        "OpenInEditor" => answer::<calls::OpenInEditor, _>(payload, move |payload| async move { handler.open_in_editor(&cx, payload).await }),
        "OpenLaunchPreviewSocket" => answer::<calls::OpenLaunchPreviewSocket, _>(payload, move |payload| async move { handler.open_launch_preview_socket(&cx, payload).await }),
        "OpenProject" => answer::<calls::OpenProject, _>(payload, move |payload| async move { handler.open_project(&cx, payload).await }),
        "OpenTerminal" => answer::<calls::OpenTerminal, _>(payload, move |payload| async move { handler.open_terminal(&cx, payload).await }),
        "OrderAccounts" => answer::<calls::OrderAccounts, _>(payload, move |payload| async move { handler.order_accounts(&cx, payload).await }),
        "OrderRunnables" => answer::<calls::OrderRunnables, _>(payload, move |payload| async move { handler.order_runnables(&cx, payload).await }),
        "PasteAccountSignInCode" => answer::<calls::PasteAccountSignInCode, _>(payload, move |payload| async move { handler.paste_account_sign_in_code(&cx, payload).await }),
        "PauseAutomation" => answer::<calls::PauseAutomation, _>(payload, move |payload| async move { handler.pause_automation(&cx, payload).await }),
        "PickToolWay" => answer::<calls::PickToolWay, _>(payload, move |payload| async move { handler.pick_tool_way(&cx, payload).await }),
        "PinTask" => answer::<calls::PinTask, _>(payload, move |payload| async move { handler.pin_task(&cx, payload).await }),
        "PlaceInTask" => answer::<calls::PlaceInTask, _>(payload, move |payload| async move { handler.place_in_task(&cx, payload).await }),
        "PlaceOfCode" => answer::<calls::PlaceOfCode, _>(payload, move |payload| async move { handler.place_of_code(&cx, payload).await }),
        "PlacePlan" => answer::<calls::PlacePlan, _>(payload, move |payload| async move { handler.place_plan(&cx, payload).await }),
        "PlaceRepository" => answer::<calls::PlaceRepository, _>(payload, move |payload| async move { handler.place_repository(&cx, payload).await }),
        "PostReviewDraft" => answer::<calls::PostReviewDraft, _>(payload, move |payload| async move { handler.post_review_draft(&cx, payload).await }),
        "PostScreenshots" => answer::<calls::PostScreenshots, _>(payload, move |payload| async move { handler.post_screenshots(&cx, payload).await }),
        "PreferIssueCards" => answer::<calls::PreferIssueCards, _>(payload, move |payload| async move { handler.prefer_issue_cards(&cx, payload).await }),
        "PrepareFolder" => answer::<calls::PrepareFolder, _>(payload, move |payload| async move { handler.prepare_folder(&cx, payload).await }),
        "PrepareWorkerSnapshot" => answer::<calls::PrepareWorkerSnapshot, _>(payload, move |payload| async move { handler.prepare_worker_snapshot(&cx, payload).await }),
        "PublishRepository" => answer::<calls::PublishRepository, _>(payload, move |payload| async move { handler.publish_repository(&cx, payload).await }),
        "Push" => answer::<calls::Push, _>(payload, move |payload| async move { handler.push(&cx, payload).await }),
        "PushBranch" => answer::<calls::PushBranch, _>(payload, move |payload| async move { handler.push_branch(&cx, payload).await }),
        "PushFromWorker" => answer::<calls::PushFromWorker, _>(payload, move |payload| async move { handler.push_from_worker(&cx, payload).await }),
        "PushHere" => answer::<calls::PushHere, _>(payload, move |payload| async move { handler.push_here(&cx, payload).await }),
        "PutCloudEndingAside" => answer::<calls::PutCloudEndingAside, _>(payload, move |payload| async move { handler.put_cloud_ending_aside(&cx, payload).await }),
        "ReadBackgroundOutput" => answer::<calls::ReadBackgroundOutput, _>(payload, move |payload| async move { handler.read_background_output(&cx, payload).await }),
        "ReadCanvasPiece" => answer::<calls::ReadCanvasPiece, _>(payload, move |payload| async move { handler.read_canvas_piece(&cx, payload).await }),
        "ReadCanvasText" => answer::<calls::ReadCanvasText, _>(payload, move |payload| async move { handler.read_canvas_text(&cx, payload).await }),
        "ReadCode" => answer::<calls::ReadCode, _>(payload, move |payload| async move { handler.read_code(&cx, payload).await }),
        "ReadDocument" => answer::<calls::ReadDocument, _>(payload, move |payload| async move { handler.read_document(&cx, payload).await }),
        "ReadFilePiece" => answer::<calls::ReadFilePiece, _>(payload, move |payload| async move { handler.read_file_piece(&cx, payload).await }),
        "ReadFolder" => answer::<calls::ReadFolder, _>(payload, move |payload| async move { handler.read_folder(&cx, payload).await }),
        "ReadHostReach" => answer::<calls::ReadHostReach, _>(payload, move |payload| async move { handler.read_host_reach(&cx, payload).await }),
        "ReadLaunchOutput" => answer::<calls::ReadLaunchOutput, _>(payload, move |payload| async move { handler.read_launch_output(&cx, payload).await }),
        "ReadLaunchPreview" => answer::<calls::ReadLaunchPreview, _>(payload, move |payload| async move { handler.read_launch_preview(&cx, payload).await }),
        "ReadLaunchPreviewSocket" => stream::<calls::ReadLaunchPreviewSocket, _>(payload, move |payload| handler.read_launch_preview_socket(&cx, payload)),
        "ReadOutput" => answer::<calls::ReadOutput, _>(payload, move |payload| async move { handler.read_output(&cx, payload).await }),
        "ReadPicture" => answer::<calls::ReadPicture, _>(payload, move |payload| async move { handler.read_picture(&cx, payload).await }),
        "ReadTable" => answer::<calls::ReadTable, _>(payload, move |payload| async move { handler.read_table(&cx, payload).await }),
        "ReadWorkerFile" => answer::<calls::ReadWorkerFile, _>(payload, move |payload| async move { handler.read_worker_file(&cx, payload).await }),
        "ReadWorkerSnapshotChunk" => answer::<calls::ReadWorkerSnapshotChunk, _>(payload, move |payload| async move { handler.read_worker_snapshot_chunk(&cx, payload).await }),
        "RefreshTask" => answer::<calls::RefreshTask, _>(payload, move |payload| async move { handler.refresh_task(&cx, payload).await }),
        "RegisterClientDevice" => answer::<calls::RegisterClientDevice, _>(payload, move |payload| async move { handler.register_client_device(&cx, payload).await }),
        "ReleaseWorkerSnapshot" => answer::<calls::ReleaseWorkerSnapshot, _>(payload, move |payload| async move { handler.release_worker_snapshot(&cx, payload).await }),
        "RemoveAccount" => answer::<calls::RemoveAccount, _>(payload, move |payload| async move { handler.remove_account(&cx, payload).await }),
        "RemoveAcpConnection" => answer::<calls::RemoveAcpConnection, _>(payload, move |payload| async move { handler.remove_acp_connection(&cx, payload).await }),
        "RemoveCloudPasskey" => answer::<calls::RemoveCloudPasskey, _>(payload, move |payload| async move { handler.remove_cloud_passkey(&cx, payload).await }),
        "RemoveCloudPicture" => answer::<calls::RemoveCloudPicture, _>(payload, move |payload| async move { handler.remove_cloud_picture(&cx, payload).await }),
        "RemovePreset" => answer::<calls::RemovePreset, _>(payload, move |payload| async move { handler.remove_preset(&cx, payload).await }),
        "RemoveProject" => answer::<calls::RemoveProject, _>(payload, move |payload| async move { handler.remove_project(&cx, payload).await }),
        "RemoveServer" => answer::<calls::RemoveServer, _>(payload, move |payload| async move { handler.remove_server(&cx, payload).await }),
        "RemoveTaskFolder" => answer::<calls::RemoveTaskFolder, _>(payload, move |payload| async move { handler.remove_task_folder(&cx, payload).await }),
        "RemoveWorker" => answer::<calls::RemoveWorker, _>(payload, move |payload| async move { handler.remove_worker(&cx, payload).await }),
        "RenameAccount" => answer::<calls::RenameAccount, _>(payload, move |payload| async move { handler.rename_account(&cx, payload).await }),
        "RenameProject" => answer::<calls::RenameProject, _>(payload, move |payload| async move { handler.rename_project(&cx, payload).await }),
        "RenameTask" => answer::<calls::RenameTask, _>(payload, move |payload| async move { handler.rename_task(&cx, payload).await }),
        "ReopenTask" => answer::<calls::ReopenTask, _>(payload, move |payload| async move { handler.reopen_task(&cx, payload).await }),
        "ReplacePullRequest" => answer::<calls::ReplacePullRequest, _>(payload, move |payload| async move { handler.replace_pull_request(&cx, payload).await }),
        "ReportUnreached" => answer::<calls::ReportUnreached, _>(payload, move |payload| async move { handler.report_unreached(&cx, payload).await }),
        "ResetPreset" => answer::<calls::ResetPreset, _>(payload, move |payload| async move { handler.reset_preset(&cx, payload).await }),
        "ResizeTerminal" => answer::<calls::ResizeTerminal, _>(payload, move |payload| async move { handler.resize_terminal(&cx, payload).await }),
        "ResolveConflictsNow" => answer::<calls::ResolveConflictsNow, _>(payload, move |payload| async move { handler.resolve_conflicts_now(&cx, payload).await }),
        "ResumeTask" => answer::<calls::ResumeTask, _>(payload, move |payload| async move { handler.resume_task(&cx, payload).await }),
        "RevokeApprover" => answer::<calls::RevokeApprover, _>(payload, move |payload| async move { handler.revoke_approver(&cx, payload).await }),
        "RevokeClientDevice" => answer::<calls::RevokeClientDevice, _>(payload, move |payload| async move { handler.revoke_client_device(&cx, payload).await }),
        "RevokeConnectionDevice" => answer::<calls::RevokeConnectionDevice, _>(payload, move |payload| async move { handler.revoke_connection_device(&cx, payload).await }),
        "RevokeOwnApprover" => answer::<calls::RevokeOwnApprover, _>(payload, move |payload| async move { handler.revoke_own_approver(&cx, payload).await }),
        "RollBackSkill" => answer::<calls::RollBackSkill, _>(payload, move |payload| async move { handler.roll_back_skill(&cx, payload).await }),
        "RouteShip" => answer::<calls::RouteShip, _>(payload, move |payload| async move { handler.route_ship(&cx, payload).await }),
        "RunAutomationNow" => answer::<calls::RunAutomationNow, _>(payload, move |payload| async move { handler.run_automation_now(&cx, payload).await }),
        "RunIt" => answer::<calls::RunIt, _>(payload, move |payload| async move { handler.run_it(&cx, payload).await }),
        "RunProject" => answer::<calls::RunProject, _>(payload, move |payload| async move { handler.run_project(&cx, payload).await }),
        "SaveAcpConnection" => answer::<calls::SaveAcpConnection, _>(payload, move |payload| async move { handler.save_acp_connection(&cx, payload).await }),
        "SaveCanvas" => answer::<calls::SaveCanvas, _>(payload, move |payload| async move { handler.save_canvas(&cx, payload).await }),
        "SavePreset" => answer::<calls::SavePreset, _>(payload, move |payload| async move { handler.save_preset(&cx, payload).await }),
        "SayPresence" => answer::<calls::SayPresence, _>(payload, move |payload| async move { handler.say_presence(&cx, payload).await }),
        "ScheduleCloudDeletion" => answer::<calls::ScheduleCloudDeletion, _>(payload, move |payload| async move { handler.schedule_cloud_deletion(&cx, payload).await }),
        "SearchTasks" => answer::<calls::SearchTasks, _>(payload, move |payload| async move { handler.search_tasks(&cx, payload).await }),
        "SeeCanvas" => answer::<calls::SeeCanvas, _>(payload, move |payload| async move { handler.see_canvas(&cx, payload).await }),
        "SeeTask" => answer::<calls::SeeTask, _>(payload, move |payload| async move { handler.see_task(&cx, payload).await }),
        "Send" => answer::<calls::Send, _>(payload, move |payload| async move { handler.send(&cx, payload).await }),
        "SetAgent" => answer::<calls::SetAgent, _>(payload, move |payload| async move { handler.set_agent(&cx, payload).await }),
        "SetAgentOff" => answer::<calls::SetAgentOff, _>(payload, move |payload| async move { handler.set_agent_off(&cx, payload).await }),
        "SetAgentsAtOnce" => answer::<calls::SetAgentsAtOnce, _>(payload, move |payload| async move { handler.set_agents_at_once(&cx, payload).await }),
        "SetArtifactsHome" => answer::<calls::SetArtifactsHome, _>(payload, move |payload| async move { handler.set_artifacts_home(&cx, payload).await }),
        "SetAutomationPostsReviews" => answer::<calls::SetAutomationPostsReviews, _>(payload, move |payload| async move { handler.set_automation_posts_reviews(&cx, payload).await }),
        "SetAutomationsPaused" => answer::<calls::SetAutomationsPaused, _>(payload, move |payload| async move { handler.set_automations_paused(&cx, payload).await }),
        "SetCloudPicture" => answer::<calls::SetCloudPicture, _>(payload, move |payload| async move { handler.set_cloud_picture(&cx, payload).await }),
        "SetCoAuthor" => answer::<calls::SetCoAuthor, _>(payload, move |payload| async move { handler.set_co_author(&cx, payload).await }),
        "SetDefaultEffort" => answer::<calls::SetDefaultEffort, _>(payload, move |payload| async move { handler.set_default_effort(&cx, payload).await }),
        "SetEffort" => answer::<calls::SetEffort, _>(payload, move |payload| async move { handler.set_effort(&cx, payload).await }),
        "SetFolderWait" => answer::<calls::SetFolderWait, _>(payload, move |payload| async move { handler.set_folder_wait(&cx, payload).await }),
        "SetInstructions" => answer::<calls::SetInstructions, _>(payload, move |payload| async move { handler.set_instructions(&cx, payload).await }),
        "SetModel" => answer::<calls::SetModel, _>(payload, move |payload| async move { handler.set_model(&cx, payload).await }),
        "SetModelBlocked" => answer::<calls::SetModelBlocked, _>(payload, move |payload| async move { handler.set_model_blocked(&cx, payload).await }),
        "SetNewProjectDefaults" => answer::<calls::SetNewProjectDefaults, _>(payload, move |payload| async move { handler.set_new_project_defaults(&cx, payload).await }),
        "SetPhoneAccess" => answer::<calls::SetPhoneAccess, _>(payload, move |payload| async move { handler.set_phone_access(&cx, payload).await }),
        "SetPlansAndReviews" => answer::<calls::SetPlansAndReviews, _>(payload, move |payload| async move { handler.set_plans_and_reviews(&cx, payload).await }),
        "SetPostTeamReviews" => answer::<calls::SetPostTeamReviews, _>(payload, move |payload| async move { handler.set_post_team_reviews(&cx, payload).await }),
        "SetProjectAccounts" => answer::<calls::SetProjectAccounts, _>(payload, move |payload| async move { handler.set_project_accounts(&cx, payload).await }),
        "SetProjectInk" => answer::<calls::SetProjectInk, _>(payload, move |payload| async move { handler.set_project_ink(&cx, payload).await }),
        "SetProjectRules" => answer::<calls::SetProjectRules, _>(payload, move |payload| async move { handler.set_project_rules(&cx, payload).await }),
        "SetProjectTracker" => answer::<calls::SetProjectTracker, _>(payload, move |payload| async move { handler.set_project_tracker(&cx, payload).await }),
        "SetRelayReach" => answer::<calls::SetRelayReach, _>(payload, move |payload| async move { handler.set_relay_reach(&cx, payload).await }),
        "SetRepository" => answer::<calls::SetRepository, _>(payload, move |payload| async move { handler.set_repository(&cx, payload).await }),
        "SetReviewAfterMerge" => answer::<calls::SetReviewAfterMerge, _>(payload, move |payload| async move { handler.set_review_after_merge(&cx, payload).await }),
        "SetReviewSeal" => answer::<calls::SetReviewSeal, _>(payload, move |payload| async move { handler.set_review_seal(&cx, payload).await }),
        "SetReviewSealStyle" => answer::<calls::SetReviewSealStyle, _>(payload, move |payload| async move { handler.set_review_seal_style(&cx, payload).await }),
        "SetRunOutside" => answer::<calls::SetRunOutside, _>(payload, move |payload| async move { handler.set_run_outside(&cx, payload).await }),
        "SetSendMidTurn" => answer::<calls::SetSendMidTurn, _>(payload, move |payload| async move { handler.set_send_mid_turn(&cx, payload).await }),
        "SetShipRoute" => answer::<calls::SetShipRoute, _>(payload, move |payload| async move { handler.set_ship_route(&cx, payload).await }),
        "SetTaskAllowEverything" => answer::<calls::SetTaskAllowEverything, _>(payload, move |payload| async move { handler.set_task_allow_everything(&cx, payload).await }),
        "SetTaskIssuePart" => answer::<calls::SetTaskIssuePart, _>(payload, move |payload| async move { handler.set_task_issue_part(&cx, payload).await }),
        "SetTaskResolveConflicts" => answer::<calls::SetTaskResolveConflicts, _>(payload, move |payload| async move { handler.set_task_resolve_conflicts(&cx, payload).await }),
        "SetThreadGoal" => answer::<calls::SetThreadGoal, _>(payload, move |payload| async move { handler.set_thread_goal(&cx, payload).await }),
        "SetToolInProject" => answer::<calls::SetToolInProject, _>(payload, move |payload| async move { handler.set_tool_in_project(&cx, payload).await }),
        "SetToolKeptOut" => answer::<calls::SetToolKeptOut, _>(payload, move |payload| async move { handler.set_tool_kept_out(&cx, payload).await }),
        "SetToolRoles" => answer::<calls::SetToolRoles, _>(payload, move |payload| async move { handler.set_tool_roles(&cx, payload).await }),
        "SetToolSync" => answer::<calls::SetToolSync, _>(payload, move |payload| async move { handler.set_tool_sync(&cx, payload).await }),
        "SetUsageLimit" => answer::<calls::SetUsageLimit, _>(payload, move |payload| async move { handler.set_usage_limit(&cx, payload).await }),
        "SetWorkerAgentsAtOnce" => answer::<calls::SetWorkerAgentsAtOnce, _>(payload, move |payload| async move { handler.set_worker_agents_at_once(&cx, payload).await }),
        "SetWorkerProjects" => answer::<calls::SetWorkerProjects, _>(payload, move |payload| async move { handler.set_worker_projects(&cx, payload).await }),
        "SettledWithOnePress" => answer::<calls::SettledWithOnePress, _>(payload, move |payload| async move { handler.settled_with_one_press(&cx, payload).await }),
        "ShapeTask" => answer::<calls::ShapeTask, _>(payload, move |payload| async move { handler.shape_task(&cx, payload).await }),
        "ShelveTask" => answer::<calls::ShelveTask, _>(payload, move |payload| async move { handler.shelve_task(&cx, payload).await }),
        "Ship" => answer::<calls::Ship, _>(payload, move |payload| async move { handler.ship(&cx, payload).await }),
        "ShowEarlier" => answer::<calls::ShowEarlier, _>(payload, move |payload| async move { handler.show_earlier(&cx, payload).await }),
        "SignInAccount" => answer::<calls::SignInAccount, _>(payload, move |payload| async move { handler.sign_in_account(&cx, payload).await }),
        "SignInToolServer" => answer::<calls::SignInToolServer, _>(payload, move |payload| async move { handler.sign_in_tool_server(&cx, payload).await }),
        "SignOutAccount" => answer::<calls::SignOutAccount, _>(payload, move |payload| async move { handler.sign_out_account(&cx, payload).await }),
        "SignOutOfCloud" => answer::<calls::SignOutOfCloud, _>(payload, move |payload| async move { handler.sign_out_of_cloud(&cx, payload).await }),
        "SkipReview" => answer::<calls::SkipReview, _>(payload, move |payload| async move { handler.skip_review(&cx, payload).await }),
        "StageSkill" => answer::<calls::StageSkill, _>(payload, move |payload| async move { handler.stage_skill(&cx, payload).await }),
        "StartAccountSignIn" => answer::<calls::StartAccountSignIn, _>(payload, move |payload| async move { handler.start_account_sign_in(&cx, payload).await }),
        "StartAnyway" => answer::<calls::StartAnyway, _>(payload, move |payload| async move { handler.start_anyway(&cx, payload).await }),
        "StartCloudSignIn" => answer::<calls::StartCloudSignIn, _>(payload, move |payload| async move { handler.start_cloud_sign_in(&cx, payload).await }),
        "StartPlan" => answer::<calls::StartPlan, _>(payload, move |payload| async move { handler.start_plan(&cx, payload).await }),
        "StartSession" => answer::<calls::StartSession, _>(payload, move |payload| async move { handler.start_session(&cx, payload).await }),
        "StartSignIn" => answer::<calls::StartSignIn, _>(payload, move |payload| async move { handler.start_sign_in(&cx, payload).await }),
        "StartTask" => answer::<calls::StartTask, _>(payload, move |payload| async move { handler.start_task(&cx, payload).await }),
        "Status" => answer::<calls::Status, _>(payload, move |payload| async move { handler.status(&cx, payload).await }),
        "StopBackground" => answer::<calls::StopBackground, _>(payload, move |payload| async move { handler.stop_background(&cx, payload).await }),
        "StopHelper" => answer::<calls::StopHelper, _>(payload, move |payload| async move { handler.stop_helper(&cx, payload).await }),
        "StopLaunch" => answer::<calls::StopLaunch, _>(payload, move |payload| async move { handler.stop_launch(&cx, payload).await }),
        "StopListening" => answer::<calls::StopListening, _>(payload, move |payload| async move { handler.stop_listening(&cx, payload).await }),
        "StopRunning" => answer::<calls::StopRunning, _>(payload, move |payload| async move { handler.stop_running(&cx, payload).await }),
        "StopSavingCanvas" => answer::<calls::StopSavingCanvas, _>(payload, move |payload| async move { handler.stop_saving_canvas(&cx, payload).await }),
        "StopSession" => answer::<calls::StopSession, _>(payload, move |payload| async move { handler.stop_session(&cx, payload).await }),
        "StopTask" => answer::<calls::StopTask, _>(payload, move |payload| async move { handler.stop_task(&cx, payload).await }),
        "StopWaiting" => answer::<calls::StopWaiting, _>(payload, move |payload| async move { handler.stop_waiting(&cx, payload).await }),
        "SwitchAgent" => answer::<calls::SwitchAgent, _>(payload, move |payload| async move { handler.switch_agent(&cx, payload).await }),
        "TakeBack" => answer::<calls::TakeBack, _>(payload, move |payload| async move { handler.take_back(&cx, payload).await }),
        "TrustBot" => answer::<calls::TrustBot, _>(payload, move |payload| async move { handler.trust_bot(&cx, payload).await }),
        "TryAgain" => answer::<calls::TryAgain, _>(payload, move |payload| async move { handler.try_again(&cx, payload).await }),
        "TunePreset" => answer::<calls::TunePreset, _>(payload, move |payload| async move { handler.tune_preset(&cx, payload).await }),
        "TurnOnAutomation" => answer::<calls::TurnOnAutomation, _>(payload, move |payload| async move { handler.turn_on_automation(&cx, payload).await }),
        "UndoAutomationChange" => answer::<calls::UndoAutomationChange, _>(payload, move |payload| async move { handler.undo_automation_change(&cx, payload).await }),
        "UndoClearView" => answer::<calls::UndoClearView, _>(payload, move |payload| async move { handler.undo_clear_view(&cx, payload).await }),
        "UndoSettingChange" => answer::<calls::UndoSettingChange, _>(payload, move |payload| async move { handler.undo_setting_change(&cx, payload).await }),
        "UndoTheModelMove" => answer::<calls::UndoTheModelMove, _>(payload, move |payload| async move { handler.undo_the_model_move(&cx, payload).await }),
        "UndoToolSync" => answer::<calls::UndoToolSync, _>(payload, move |payload| async move { handler.undo_tool_sync(&cx, payload).await }),
        "UndoTurn" => answer::<calls::UndoTurn, _>(payload, move |payload| async move { handler.undo_turn(&cx, payload).await }),
        "UninstallSkill" => answer::<calls::UninstallSkill, _>(payload, move |payload| async move { handler.uninstall_skill(&cx, payload).await }),
        "UnlinkCloudProvider" => answer::<calls::UnlinkCloudProvider, _>(payload, move |payload| async move { handler.unlink_cloud_provider(&cx, payload).await }),
        "UpdateWorker" => answer::<calls::UpdateWorker, _>(payload, move |payload| async move { handler.update_worker(&cx, payload).await }),
        "Watch" => stream::<calls::Watch, _>(payload, move |payload| handler.watch(&cx, payload)),
        "WatchAttention" => stream::<calls::WatchAttention, _>(payload, move |_| handler.watch_attention(&cx)),
        "WatchFrom" => stream::<calls::WatchFrom, _>(payload, move |payload| handler.watch_from(&cx, payload)),
        "WatchLive" => stream::<calls::WatchLive, _>(payload, move |payload| handler.watch_live(&cx, payload)),
        "WorkToward" => answer::<calls::WorkToward, _>(payload, move |payload| async move { handler.work_toward(&cx, payload).await }),
        "WriteLaunchPreviewSocket" => answer::<calls::WriteLaunchPreviewSocket, _>(payload, move |payload| async move { handler.write_launch_preview_socket(&cx, payload).await }),
        "WriteTerminal" => answer::<calls::WriteTerminal, _>(payload, move |payload| async move { handler.write_terminal(&cx, payload).await }),
        _ => return None,
    })
}

/// A call's payload read and checked, as `route` reads it before its method: why, where it doesn't. `None` for a name
/// the API doesn't have.
pub fn check(tag: &str, payload: Value) -> Option<Result<(), String>> {
    Some(match tag {
        "AbandonTask" => decode::<<calls::AbandonTask as Call>::Payload>(payload).map(drop),
        "AddAccount" => decode::<<calls::AddAccount as Call>::Payload>(payload).map(drop),
        "AddParentRemote" => decode::<<calls::AddParentRemote as Call>::Payload>(payload).map(drop),
        "AddRepositories" => decode::<<calls::AddRepositories as Call>::Payload>(payload).map(drop),
        "AddServer" => decode::<<calls::AddServer as Call>::Payload>(payload).map(drop),
        "AddWorker" => decode::<<calls::AddWorker as Call>::Payload>(payload).map(drop),
        "Answer" => decode::<<calls::Answer as Call>::Payload>(payload).map(drop),
        "AnswerCheckout" => decode::<<calls::AnswerCheckout as Call>::Payload>(payload).map(drop),
        "AnswerQuestion" => decode::<<calls::AnswerQuestion as Call>::Payload>(payload).map(drop),
        "AnswerSettingChange" => decode::<<calls::AnswerSettingChange as Call>::Payload>(payload).map(drop),
        "AnswerStuck" => decode::<<calls::AnswerStuck as Call>::Payload>(payload).map(drop),
        "AnswerTaskAsk" => decode::<<calls::AnswerTaskAsk as Call>::Payload>(payload).map(drop),
        "ApplyIssueChanges" => decode::<<calls::ApplyIssueChanges as Call>::Payload>(payload).map(drop),
        "ApplyPreset" => decode::<<calls::ApplyPreset as Call>::Payload>(payload).map(drop),
        "ApproveSkill" => decode::<<calls::ApproveSkill as Call>::Payload>(payload).map(drop),
        "AttachPullRequest" => decode::<<calls::AttachPullRequest as Call>::Payload>(payload).map(drop),
        "AttachTerminal" => decode::<<calls::AttachTerminal as StreamCall>::Payload>(payload).map(drop),
        "BeginApproval" => decode::<<calls::BeginApproval as Call>::Payload>(payload).map(drop),
        "BringIn" => decode::<<calls::BringIn as Call>::Payload>(payload).map(drop),
        "CancelAccountSignIn" => decode::<<calls::CancelAccountSignIn as Call>::Payload>(payload).map(drop),
        "CancelCloudDeletion" => decode::<<calls::CancelCloudDeletion as Call>::Payload>(payload).map(drop),
        "CancelCloudSignIn" => decode::<<calls::CancelCloudSignIn as Call>::Payload>(payload).map(drop),
        "CancelSignIn" => decode::<<calls::CancelSignIn as Call>::Payload>(payload).map(drop),
        "CancelWorkerUpdate" => decode::<<calls::CancelWorkerUpdate as Call>::Payload>(payload).map(drop),
        "ChangeAutomation" => decode::<<calls::ChangeAutomation as Call>::Payload>(payload).map(drop),
        "ChangeCloudProfile" => decode::<<calls::ChangeCloudProfile as Call>::Payload>(payload).map(drop),
        "ChangeIssueDraft" => decode::<<calls::ChangeIssueDraft as Call>::Payload>(payload).map(drop),
        "ChangePlan" => decode::<<calls::ChangePlan as Call>::Payload>(payload).map(drop),
        "ChangeReviewDraft" => decode::<<calls::ChangeReviewDraft as Call>::Payload>(payload).map(drop),
        "ChangeTeam" => decode::<<calls::ChangeTeam as Call>::Payload>(payload).map(drop),
        "CheckAcpConnection" => decode::<<calls::CheckAcpConnection as Call>::Payload>(payload).map(drop),
        "CheckConnection" => decode::<<calls::CheckConnection as Call>::Payload>(payload).map(drop),
        "CheckServers" => decode::<<calls::CheckServers as Call>::Payload>(payload).map(drop),
        "CheckSetup" => decode::<<calls::CheckSetup as Call>::Payload>(payload).map(drop),
        "CheckSkillUpdates" => decode::<<calls::CheckSkillUpdates as Call>::Payload>(payload).map(drop),
        "CleanUpFolders" => decode::<<calls::CleanUpFolders as Call>::Payload>(payload).map(drop),
        "ClearBackground" => decode::<<calls::ClearBackground as Call>::Payload>(payload).map(drop),
        "ClearLaunch" => decode::<<calls::ClearLaunch as Call>::Payload>(payload).map(drop),
        "ClearView" => decode::<<calls::ClearView as Call>::Payload>(payload).map(drop),
        "CloneRepository" => decode::<<calls::CloneRepository as Call>::Payload>(payload).map(drop),
        "CloseLaunchPreviewSocket" => decode::<<calls::CloseLaunchPreviewSocket as Call>::Payload>(payload).map(drop),
        "ClosePullRequest" => decode::<<calls::ClosePullRequest as Call>::Payload>(payload).map(drop),
        "CloseTerminal" => decode::<<calls::CloseTerminal as Call>::Payload>(payload).map(drop),
        "CompactContext" => decode::<<calls::CompactContext as Call>::Payload>(payload).map(drop),
        "ConfirmApprover" => decode::<<calls::ConfirmApprover as Call>::Payload>(payload).map(drop),
        "ConfirmCloudIdentity" => decode::<<calls::ConfirmCloudIdentity as Call>::Payload>(payload).map(drop),
        "ConnectCli" => decode::<<calls::ConnectCli as Call>::Payload>(payload).map(drop),
        "ConnectToken" => decode::<<calls::ConnectToken as Call>::Payload>(payload).map(drop),
        "CountTableRows" => decode::<<calls::CountTableRows as Call>::Payload>(payload).map(drop),
        "CreateApproverEnrollment" => decode::<<calls::CreateApproverEnrollment as Call>::Payload>(payload).map(drop),
        "CreateBranch" => decode::<<calls::CreateBranch as Call>::Payload>(payload).map(drop),
        "CreatePairingCode" => decode::<<calls::CreatePairingCode as Call>::Payload>(payload).map(drop),
        "CreateTask" => decode::<<calls::CreateTask as Call>::Payload>(payload).map(drop),
        "CreateWorkerCode" => decode::<<calls::CreateWorkerCode as Call>::Payload>(payload).map(drop),
        "DeclinePresetOffer" => decode::<<calls::DeclinePresetOffer as Call>::Payload>(payload).map(drop),
        "DeclineReview" => decode::<<calls::DeclineReview as Call>::Payload>(payload).map(drop),
        "DeleteAutomation" => decode::<<calls::DeleteAutomation as Call>::Payload>(payload).map(drop),
        "DeleteCanvas" => decode::<<calls::DeleteCanvas as Call>::Payload>(payload).map(drop),
        "DiscardIssueChanges" => decode::<<calls::DiscardIssueChanges as Call>::Payload>(payload).map(drop),
        "DiscardIssueDraft" => decode::<<calls::DiscardIssueDraft as Call>::Payload>(payload).map(drop),
        "DiscardReviewDraft" => decode::<<calls::DiscardReviewDraft as Call>::Payload>(payload).map(drop),
        "Disconnect" => decode::<<calls::Disconnect as Call>::Payload>(payload).map(drop),
        "DismissSignInEnding" => decode::<<calls::DismissSignInEnding as Call>::Payload>(payload).map(drop),
        "DropChange" => decode::<<calls::DropChange as Call>::Payload>(payload).map(drop),
        "DropMove" => decode::<<calls::DropMove as Call>::Payload>(payload).map(drop),
        "DropProjectNote" => decode::<<calls::DropProjectNote as Call>::Payload>(payload).map(drop),
        "DropRunnable" => decode::<<calls::DropRunnable as Call>::Payload>(payload).map(drop),
        "EditPreset" => decode::<<calls::EditPreset as Call>::Payload>(payload).map(drop),
        "EditProjectNote" => decode::<<calls::EditProjectNote as Call>::Payload>(payload).map(drop),
        "EndCloudPlace" => decode::<<calls::EndCloudPlace as Call>::Payload>(payload).map(drop),
        "EnrollApprover" => decode::<<calls::EnrollApprover as Call>::Payload>(payload).map(drop),
        "FileIssueDraft" => decode::<<calls::FileIssueDraft as Call>::Payload>(payload).map(drop),
        "FindAccounts" => decode::<<calls::FindAccounts as Call>::Payload>(payload).map(drop),
        "FindCode" => decode::<<calls::FindCode as Call>::Payload>(payload).map(drop),
        "FindProjects" => decode::<<calls::FindProjects as Call>::Payload>(payload).map(drop),
        "FindServer" => decode::<<calls::FindServer as Call>::Payload>(payload).map(drop),
        "FindSkills" => decode::<<calls::FindSkills as Call>::Payload>(payload).map(drop),
        "FindWorkspaceFolders" => decode::<<calls::FindWorkspaceFolders as Call>::Payload>(payload).map(drop),
        "FixAfterMerge" => decode::<<calls::FixAfterMerge as Call>::Payload>(payload).map(drop),
        "FixWithCoordinator" => decode::<<calls::FixWithCoordinator as Call>::Payload>(payload).map(drop),
        "ForgetConversation" => decode::<<calls::ForgetConversation as Call>::Payload>(payload).map(drop),
        "GetAccountSignIn" => decode::<<calls::GetAccountSignIn as Call>::Payload>(payload).map(drop),
        "GetAgentCatalog" => decode::<<calls::GetAgentCatalog as Call>::Payload>(payload).map(drop),
        "GetAgentTools" => decode::<<calls::GetAgentTools as Call>::Payload>(payload).map(drop),
        "GetArtifactsPlace" => decode::<<calls::GetArtifactsPlace as Call>::Payload>(payload).map(drop),
        "GetAutomation" => decode::<<calls::GetAutomation as Call>::Payload>(payload).map(drop),
        "GetAutomations" => decode::<<calls::GetAutomations as Call>::Payload>(payload).map(drop),
        "GetBoard" => decode::<<calls::GetBoard as Call>::Payload>(payload).map(drop),
        "GetCanvas" => decode::<<calls::GetCanvas as Call>::Payload>(payload).map(drop),
        "GetCloudAccount" => decode::<<calls::GetCloudAccount as Call>::Payload>(payload).map(drop),
        "GetCloudPlaces" => decode::<<calls::GetCloudPlaces as Call>::Payload>(payload).map(drop),
        "GetCloudSignIn" => decode::<<calls::GetCloudSignIn as Call>::Payload>(payload).map(drop),
        "GetCloudSignInWays" => decode::<<calls::GetCloudSignInWays as Call>::Payload>(payload).map(drop),
        "GetCollections" => decode::<<calls::GetCollections as Call>::Payload>(payload).map(drop),
        "GetConnectGuide" => decode::<<calls::GetConnectGuide as Call>::Payload>(payload).map(drop),
        "GetConnectionInfo" => decode::<<calls::GetConnectionInfo as Call>::Payload>(payload).map(drop),
        "GetCoordinator" => decode::<<calls::GetCoordinator as Call>::Payload>(payload).map(drop),
        "GetFileDiff" => decode::<<calls::GetFileDiff as Call>::Payload>(payload).map(drop),
        "GetHome" => decode::<<calls::GetHome as Call>::Payload>(payload).map(drop),
        "GetInstructions" => decode::<<calls::GetInstructions as Call>::Payload>(payload).map(drop),
        "GetLineComments" => decode::<<calls::GetLineComments as Call>::Payload>(payload).map(drop),
        "GetLoad" => decode::<<calls::GetLoad as Call>::Payload>(payload).map(drop),
        "GetMachine" => decode::<<calls::GetMachine as Call>::Payload>(payload).map(drop),
        "GetMissedReports" => decode::<<calls::GetMissedReports as Call>::Payload>(payload).map(drop),
        "GetModelRooms" => decode::<<calls::GetModelRooms as Call>::Payload>(payload).map(drop),
        "GetModels" => decode::<<calls::GetModels as Call>::Payload>(payload).map(drop),
        "GetOlderSettled" => decode::<<calls::GetOlderSettled as Call>::Payload>(payload).map(drop),
        "GetOwnApprover" => decode::<<calls::GetOwnApprover as Call>::Payload>(payload).map(drop),
        "GetOwnApproverEnrollment" => decode::<<calls::GetOwnApproverEnrollment as Call>::Payload>(payload).map(drop),
        "GetPairingStatus" => decode::<<calls::GetPairingStatus as Call>::Payload>(payload).map(drop),
        "GetPhoneAccess" => decode::<<calls::GetPhoneAccess as Call>::Payload>(payload).map(drop),
        "GetPins" => decode::<<calls::GetPins as Call>::Payload>(payload).map(drop),
        "GetPlaces" => decode::<<calls::GetPlaces as Call>::Payload>(payload).map(drop),
        "GetPlanUsage" => decode::<<calls::GetPlanUsage as Call>::Payload>(payload).map(drop),
        "GetProjectNotes" => decode::<<calls::GetProjectNotes as Call>::Payload>(payload).map(drop),
        "GetProjectPulse" => decode::<<calls::GetProjectPulse as Call>::Payload>(payload).map(drop),
        "GetProjectRules" => decode::<<calls::GetProjectRules as Call>::Payload>(payload).map(drop),
        "GetProjectTracker" => decode::<<calls::GetProjectTracker as Call>::Payload>(payload).map(drop),
        "GetRelayReach" => decode::<<calls::GetRelayReach as Call>::Payload>(payload).map(drop),
        "GetRepositories" => decode::<<calls::GetRepositories as Call>::Payload>(payload).map(drop),
        "GetRepositoryScripts" => decode::<<calls::GetRepositoryScripts as Call>::Payload>(payload).map(drop),
        "GetRunnableRefs" => decode::<<calls::GetRunnableRefs as Call>::Payload>(payload).map(drop),
        "GetSearchDocuments" => decode::<<calls::GetSearchDocuments as Call>::Payload>(payload).map(drop),
        "GetSearchFiles" => decode::<<calls::GetSearchFiles as Call>::Payload>(payload).map(drop),
        "GetServerDetail" => decode::<<calls::GetServerDetail as Call>::Payload>(payload).map(drop),
        "GetSettingChanges" => decode::<<calls::GetSettingChanges as Call>::Payload>(payload).map(drop),
        "GetSettings" => decode::<<calls::GetSettings as Call>::Payload>(payload).map(drop),
        "GetSignIn" => decode::<<calls::GetSignIn as Call>::Payload>(payload).map(drop),
        "GetStorageSize" => decode::<<calls::GetStorageSize as Call>::Payload>(payload).map(drop),
        "GetTaskFindings" => decode::<<calls::GetTaskFindings as Call>::Payload>(payload).map(drop),
        "GetTaskFolders" => decode::<<calls::GetTaskFolders as Call>::Payload>(payload).map(drop),
        "GetThread" => decode::<<calls::GetThread as Call>::Payload>(payload).map(drop),
        "GetThreadItem" => decode::<<calls::GetThreadItem as Call>::Payload>(payload).map(drop),
        "GetThreadItems" => decode::<<calls::GetThreadItems as Call>::Payload>(payload).map(drop),
        "GetVocabulary" => decode::<<calls::GetVocabulary as Call>::Payload>(payload).map(drop),
        "GetWorkers" => decode::<<calls::GetWorkers as Call>::Payload>(payload).map(drop),
        "GrantWorkspaceFolder" => decode::<<calls::GrantWorkspaceFolder as Call>::Payload>(payload).map(drop),
        "HandOverHeld" => decode::<<calls::HandOverHeld as Call>::Payload>(payload).map(drop),
        "HoldDraft" => decode::<<calls::HoldDraft as Call>::Payload>(payload).map(drop),
        "HoldPlan" => decode::<<calls::HoldPlan as Call>::Payload>(payload).map(drop),
        "InstallAgent" => decode::<<calls::InstallAgent as Call>::Payload>(payload).map(drop),
        "Interrupt" => decode::<<calls::Interrupt as Call>::Payload>(payload).map(drop),
        "IssueDevicePairing" => decode::<<calls::IssueDevicePairing as Call>::Payload>(payload).map(drop),
        "JoinChanges" => decode::<<calls::JoinChanges as Call>::Payload>(payload).map(drop),
        "KeepRunnable" => decode::<<calls::KeepRunnable as Call>::Payload>(payload).map(drop),
        "KeepTaskForLater" => decode::<<calls::KeepTaskForLater as Call>::Payload>(payload).map(drop),
        "KeepTheModel" => decode::<<calls::KeepTheModel as Call>::Payload>(payload).map(drop),
        "LeaveAfterMerge" => decode::<<calls::LeaveAfterMerge as Call>::Payload>(payload).map(drop),
        "LeaveMergeLine" => decode::<<calls::LeaveMergeLine as Call>::Payload>(payload).map(drop),
        "LeaveOutCommits" => decode::<<calls::LeaveOutCommits as Call>::Payload>(payload).map(drop),
        "LeaveOutRepository" => decode::<<calls::LeaveOutRepository as Call>::Payload>(payload).map(drop),
        "LeftHome" => decode::<<calls::LeftHome as Call>::Payload>(payload).map(drop),
        "LineOldestFirst" => decode::<<calls::LineOldestFirst as Call>::Payload>(payload).map(drop),
        "ListAgentCommands" => decode::<<calls::ListAgentCommands as Call>::Payload>(payload).map(drop),
        "ListApprovers" => decode::<<calls::ListApprovers as Call>::Payload>(payload).map(drop),
        "ListArtifactsDrawing" => decode::<<calls::ListArtifactsDrawing as Call>::Payload>(payload).map(drop),
        "ListCanvases" => decode::<<calls::ListCanvases as Call>::Payload>(payload).map(drop),
        "ListClientDevices" => decode::<<calls::ListClientDevices as Call>::Payload>(payload).map(drop),
        "ListConnections" => decode::<<calls::ListConnections as Call>::Payload>(payload).map(drop),
        "ListContainers" => decode::<<calls::ListContainers as Call>::Payload>(payload).map(drop),
        "ListEditors" => decode::<<calls::ListEditors as Call>::Payload>(payload).map(drop),
        "ListHostRepositories" => decode::<<calls::ListHostRepositories as Call>::Payload>(payload).map(drop),
        "ListIssues" => decode::<<calls::ListIssues as Call>::Payload>(payload).map(drop),
        "ListLaunches" => decode::<<calls::ListLaunches as Call>::Payload>(payload).map(drop),
        "ListPresets" => decode::<<calls::ListPresets as Call>::Payload>(payload).map(drop),
        "ListProjectWorkers" => decode::<<calls::ListProjectWorkers as Call>::Payload>(payload).map(drop),
        "ListProjects" => decode::<<calls::ListProjects as Call>::Payload>(payload).map(drop),
        "ListRepositoryFolders" => decode::<<calls::ListRepositoryFolders as Call>::Payload>(payload).map(drop),
        "ListRepositoryOwners" => decode::<<calls::ListRepositoryOwners as Call>::Payload>(payload).map(drop),
        "ListSkills" => decode::<<calls::ListSkills as Call>::Payload>(payload).map(drop),
        "ListTasks" => decode::<<calls::ListTasks as Call>::Payload>(payload).map(drop),
        "ListTerminals" => decode::<<calls::ListTerminals as Call>::Payload>(payload).map(drop),
        "LookElsewhere" => decode::<<calls::LookElsewhere as Call>::Payload>(payload).map(drop),
        "LookForConflicts" => decode::<<calls::LookForConflicts as Call>::Payload>(payload).map(drop),
        "MakeAutomation" => decode::<<calls::MakeAutomation as Call>::Payload>(payload).map(drop),
        "MakeItAFullTask" => decode::<<calls::MakeItAFullTask as Call>::Payload>(payload).map(drop),
        "MakeRepository" => decode::<<calls::MakeRepository as Call>::Payload>(payload).map(drop),
        "MarkReady" => decode::<<calls::MarkReady as Call>::Payload>(payload).map(drop),
        "MarkTaskDone" => decode::<<calls::MarkTaskDone as Call>::Payload>(payload).map(drop),
        "Merge" => decode::<<calls::Merge as Call>::Payload>(payload).map(drop),
        "MergeHere" => decode::<<calls::MergeHere as Call>::Payload>(payload).map(drop),
        "MergeNote" => decode::<<calls::MergeNote as Call>::Payload>(payload).map(drop),
        "MergeWhenGreen" => decode::<<calls::MergeWhenGreen as Call>::Payload>(payload).map(drop),
        "MoveInLine" => decode::<<calls::MoveInLine as Call>::Payload>(payload).map(drop),
        "MoveTask" => decode::<<calls::MoveTask as Call>::Payload>(payload).map(drop),
        "MoveTaskTo" => decode::<<calls::MoveTaskTo as Call>::Payload>(payload).map(drop),
        "NewRelayKey" => decode::<<calls::NewRelayKey as Call>::Payload>(payload).map(drop),
        "OpenChange" => decode::<<calls::OpenChange as Call>::Payload>(payload).map(drop),
        "OpenCode" => decode::<<calls::OpenCode as Call>::Payload>(payload).map(drop),
        "OpenInEditor" => decode::<<calls::OpenInEditor as Call>::Payload>(payload).map(drop),
        "OpenLaunchPreviewSocket" => decode::<<calls::OpenLaunchPreviewSocket as Call>::Payload>(payload).map(drop),
        "OpenProject" => decode::<<calls::OpenProject as Call>::Payload>(payload).map(drop),
        "OpenTerminal" => decode::<<calls::OpenTerminal as Call>::Payload>(payload).map(drop),
        "OrderAccounts" => decode::<<calls::OrderAccounts as Call>::Payload>(payload).map(drop),
        "OrderRunnables" => decode::<<calls::OrderRunnables as Call>::Payload>(payload).map(drop),
        "PasteAccountSignInCode" => decode::<<calls::PasteAccountSignInCode as Call>::Payload>(payload).map(drop),
        "PauseAutomation" => decode::<<calls::PauseAutomation as Call>::Payload>(payload).map(drop),
        "PickToolWay" => decode::<<calls::PickToolWay as Call>::Payload>(payload).map(drop),
        "PinTask" => decode::<<calls::PinTask as Call>::Payload>(payload).map(drop),
        "PlaceInTask" => decode::<<calls::PlaceInTask as Call>::Payload>(payload).map(drop),
        "PlaceOfCode" => decode::<<calls::PlaceOfCode as Call>::Payload>(payload).map(drop),
        "PlacePlan" => decode::<<calls::PlacePlan as Call>::Payload>(payload).map(drop),
        "PlaceRepository" => decode::<<calls::PlaceRepository as Call>::Payload>(payload).map(drop),
        "PostReviewDraft" => decode::<<calls::PostReviewDraft as Call>::Payload>(payload).map(drop),
        "PostScreenshots" => decode::<<calls::PostScreenshots as Call>::Payload>(payload).map(drop),
        "PreferIssueCards" => decode::<<calls::PreferIssueCards as Call>::Payload>(payload).map(drop),
        "PrepareFolder" => decode::<<calls::PrepareFolder as Call>::Payload>(payload).map(drop),
        "PrepareWorkerSnapshot" => decode::<<calls::PrepareWorkerSnapshot as Call>::Payload>(payload).map(drop),
        "PublishRepository" => decode::<<calls::PublishRepository as Call>::Payload>(payload).map(drop),
        "Push" => decode::<<calls::Push as Call>::Payload>(payload).map(drop),
        "PushBranch" => decode::<<calls::PushBranch as Call>::Payload>(payload).map(drop),
        "PushFromWorker" => decode::<<calls::PushFromWorker as Call>::Payload>(payload).map(drop),
        "PushHere" => decode::<<calls::PushHere as Call>::Payload>(payload).map(drop),
        "PutCloudEndingAside" => decode::<<calls::PutCloudEndingAside as Call>::Payload>(payload).map(drop),
        "ReadBackgroundOutput" => decode::<<calls::ReadBackgroundOutput as Call>::Payload>(payload).map(drop),
        "ReadCanvasPiece" => decode::<<calls::ReadCanvasPiece as Call>::Payload>(payload).map(drop),
        "ReadCanvasText" => decode::<<calls::ReadCanvasText as Call>::Payload>(payload).map(drop),
        "ReadCode" => decode::<<calls::ReadCode as Call>::Payload>(payload).map(drop),
        "ReadDocument" => decode::<<calls::ReadDocument as Call>::Payload>(payload).map(drop),
        "ReadFilePiece" => decode::<<calls::ReadFilePiece as Call>::Payload>(payload).map(drop),
        "ReadFolder" => decode::<<calls::ReadFolder as Call>::Payload>(payload).map(drop),
        "ReadHostReach" => decode::<<calls::ReadHostReach as Call>::Payload>(payload).map(drop),
        "ReadLaunchOutput" => decode::<<calls::ReadLaunchOutput as Call>::Payload>(payload).map(drop),
        "ReadLaunchPreview" => decode::<<calls::ReadLaunchPreview as Call>::Payload>(payload).map(drop),
        "ReadLaunchPreviewSocket" => decode::<<calls::ReadLaunchPreviewSocket as StreamCall>::Payload>(payload).map(drop),
        "ReadOutput" => decode::<<calls::ReadOutput as Call>::Payload>(payload).map(drop),
        "ReadPicture" => decode::<<calls::ReadPicture as Call>::Payload>(payload).map(drop),
        "ReadTable" => decode::<<calls::ReadTable as Call>::Payload>(payload).map(drop),
        "ReadWorkerFile" => decode::<<calls::ReadWorkerFile as Call>::Payload>(payload).map(drop),
        "ReadWorkerSnapshotChunk" => decode::<<calls::ReadWorkerSnapshotChunk as Call>::Payload>(payload).map(drop),
        "RefreshTask" => decode::<<calls::RefreshTask as Call>::Payload>(payload).map(drop),
        "RegisterClientDevice" => decode::<<calls::RegisterClientDevice as Call>::Payload>(payload).map(drop),
        "ReleaseWorkerSnapshot" => decode::<<calls::ReleaseWorkerSnapshot as Call>::Payload>(payload).map(drop),
        "RemoveAccount" => decode::<<calls::RemoveAccount as Call>::Payload>(payload).map(drop),
        "RemoveAcpConnection" => decode::<<calls::RemoveAcpConnection as Call>::Payload>(payload).map(drop),
        "RemoveCloudPasskey" => decode::<<calls::RemoveCloudPasskey as Call>::Payload>(payload).map(drop),
        "RemoveCloudPicture" => decode::<<calls::RemoveCloudPicture as Call>::Payload>(payload).map(drop),
        "RemovePreset" => decode::<<calls::RemovePreset as Call>::Payload>(payload).map(drop),
        "RemoveProject" => decode::<<calls::RemoveProject as Call>::Payload>(payload).map(drop),
        "RemoveServer" => decode::<<calls::RemoveServer as Call>::Payload>(payload).map(drop),
        "RemoveTaskFolder" => decode::<<calls::RemoveTaskFolder as Call>::Payload>(payload).map(drop),
        "RemoveWorker" => decode::<<calls::RemoveWorker as Call>::Payload>(payload).map(drop),
        "RenameAccount" => decode::<<calls::RenameAccount as Call>::Payload>(payload).map(drop),
        "RenameProject" => decode::<<calls::RenameProject as Call>::Payload>(payload).map(drop),
        "RenameTask" => decode::<<calls::RenameTask as Call>::Payload>(payload).map(drop),
        "ReopenTask" => decode::<<calls::ReopenTask as Call>::Payload>(payload).map(drop),
        "ReplacePullRequest" => decode::<<calls::ReplacePullRequest as Call>::Payload>(payload).map(drop),
        "ReportUnreached" => decode::<<calls::ReportUnreached as Call>::Payload>(payload).map(drop),
        "ResetPreset" => decode::<<calls::ResetPreset as Call>::Payload>(payload).map(drop),
        "ResizeTerminal" => decode::<<calls::ResizeTerminal as Call>::Payload>(payload).map(drop),
        "ResolveConflictsNow" => decode::<<calls::ResolveConflictsNow as Call>::Payload>(payload).map(drop),
        "ResumeTask" => decode::<<calls::ResumeTask as Call>::Payload>(payload).map(drop),
        "RevokeApprover" => decode::<<calls::RevokeApprover as Call>::Payload>(payload).map(drop),
        "RevokeClientDevice" => decode::<<calls::RevokeClientDevice as Call>::Payload>(payload).map(drop),
        "RevokeConnectionDevice" => decode::<<calls::RevokeConnectionDevice as Call>::Payload>(payload).map(drop),
        "RevokeOwnApprover" => decode::<<calls::RevokeOwnApprover as Call>::Payload>(payload).map(drop),
        "RollBackSkill" => decode::<<calls::RollBackSkill as Call>::Payload>(payload).map(drop),
        "RouteShip" => decode::<<calls::RouteShip as Call>::Payload>(payload).map(drop),
        "RunAutomationNow" => decode::<<calls::RunAutomationNow as Call>::Payload>(payload).map(drop),
        "RunIt" => decode::<<calls::RunIt as Call>::Payload>(payload).map(drop),
        "RunProject" => decode::<<calls::RunProject as Call>::Payload>(payload).map(drop),
        "SaveAcpConnection" => decode::<<calls::SaveAcpConnection as Call>::Payload>(payload).map(drop),
        "SaveCanvas" => decode::<<calls::SaveCanvas as Call>::Payload>(payload).map(drop),
        "SavePreset" => decode::<<calls::SavePreset as Call>::Payload>(payload).map(drop),
        "SayPresence" => decode::<<calls::SayPresence as Call>::Payload>(payload).map(drop),
        "ScheduleCloudDeletion" => decode::<<calls::ScheduleCloudDeletion as Call>::Payload>(payload).map(drop),
        "SearchTasks" => decode::<<calls::SearchTasks as Call>::Payload>(payload).map(drop),
        "SeeCanvas" => decode::<<calls::SeeCanvas as Call>::Payload>(payload).map(drop),
        "SeeTask" => decode::<<calls::SeeTask as Call>::Payload>(payload).map(drop),
        "Send" => decode::<<calls::Send as Call>::Payload>(payload).map(drop),
        "SetAgent" => decode::<<calls::SetAgent as Call>::Payload>(payload).map(drop),
        "SetAgentOff" => decode::<<calls::SetAgentOff as Call>::Payload>(payload).map(drop),
        "SetAgentsAtOnce" => decode::<<calls::SetAgentsAtOnce as Call>::Payload>(payload).map(drop),
        "SetArtifactsHome" => decode::<<calls::SetArtifactsHome as Call>::Payload>(payload).map(drop),
        "SetAutomationPostsReviews" => decode::<<calls::SetAutomationPostsReviews as Call>::Payload>(payload).map(drop),
        "SetAutomationsPaused" => decode::<<calls::SetAutomationsPaused as Call>::Payload>(payload).map(drop),
        "SetCloudPicture" => decode::<<calls::SetCloudPicture as Call>::Payload>(payload).map(drop),
        "SetCoAuthor" => decode::<<calls::SetCoAuthor as Call>::Payload>(payload).map(drop),
        "SetDefaultEffort" => decode::<<calls::SetDefaultEffort as Call>::Payload>(payload).map(drop),
        "SetEffort" => decode::<<calls::SetEffort as Call>::Payload>(payload).map(drop),
        "SetFolderWait" => decode::<<calls::SetFolderWait as Call>::Payload>(payload).map(drop),
        "SetInstructions" => decode::<<calls::SetInstructions as Call>::Payload>(payload).map(drop),
        "SetModel" => decode::<<calls::SetModel as Call>::Payload>(payload).map(drop),
        "SetModelBlocked" => decode::<<calls::SetModelBlocked as Call>::Payload>(payload).map(drop),
        "SetNewProjectDefaults" => decode::<<calls::SetNewProjectDefaults as Call>::Payload>(payload).map(drop),
        "SetPhoneAccess" => decode::<<calls::SetPhoneAccess as Call>::Payload>(payload).map(drop),
        "SetPlansAndReviews" => decode::<<calls::SetPlansAndReviews as Call>::Payload>(payload).map(drop),
        "SetPostTeamReviews" => decode::<<calls::SetPostTeamReviews as Call>::Payload>(payload).map(drop),
        "SetProjectAccounts" => decode::<<calls::SetProjectAccounts as Call>::Payload>(payload).map(drop),
        "SetProjectInk" => decode::<<calls::SetProjectInk as Call>::Payload>(payload).map(drop),
        "SetProjectRules" => decode::<<calls::SetProjectRules as Call>::Payload>(payload).map(drop),
        "SetProjectTracker" => decode::<<calls::SetProjectTracker as Call>::Payload>(payload).map(drop),
        "SetRelayReach" => decode::<<calls::SetRelayReach as Call>::Payload>(payload).map(drop),
        "SetRepository" => decode::<<calls::SetRepository as Call>::Payload>(payload).map(drop),
        "SetReviewAfterMerge" => decode::<<calls::SetReviewAfterMerge as Call>::Payload>(payload).map(drop),
        "SetReviewSeal" => decode::<<calls::SetReviewSeal as Call>::Payload>(payload).map(drop),
        "SetReviewSealStyle" => decode::<<calls::SetReviewSealStyle as Call>::Payload>(payload).map(drop),
        "SetRunOutside" => decode::<<calls::SetRunOutside as Call>::Payload>(payload).map(drop),
        "SetSendMidTurn" => decode::<<calls::SetSendMidTurn as Call>::Payload>(payload).map(drop),
        "SetShipRoute" => decode::<<calls::SetShipRoute as Call>::Payload>(payload).map(drop),
        "SetTaskAllowEverything" => decode::<<calls::SetTaskAllowEverything as Call>::Payload>(payload).map(drop),
        "SetTaskIssuePart" => decode::<<calls::SetTaskIssuePart as Call>::Payload>(payload).map(drop),
        "SetTaskResolveConflicts" => decode::<<calls::SetTaskResolveConflicts as Call>::Payload>(payload).map(drop),
        "SetThreadGoal" => decode::<<calls::SetThreadGoal as Call>::Payload>(payload).map(drop),
        "SetToolInProject" => decode::<<calls::SetToolInProject as Call>::Payload>(payload).map(drop),
        "SetToolKeptOut" => decode::<<calls::SetToolKeptOut as Call>::Payload>(payload).map(drop),
        "SetToolRoles" => decode::<<calls::SetToolRoles as Call>::Payload>(payload).map(drop),
        "SetToolSync" => decode::<<calls::SetToolSync as Call>::Payload>(payload).map(drop),
        "SetUsageLimit" => decode::<<calls::SetUsageLimit as Call>::Payload>(payload).map(drop),
        "SetWorkerAgentsAtOnce" => decode::<<calls::SetWorkerAgentsAtOnce as Call>::Payload>(payload).map(drop),
        "SetWorkerProjects" => decode::<<calls::SetWorkerProjects as Call>::Payload>(payload).map(drop),
        "SettledWithOnePress" => decode::<<calls::SettledWithOnePress as Call>::Payload>(payload).map(drop),
        "ShapeTask" => decode::<<calls::ShapeTask as Call>::Payload>(payload).map(drop),
        "ShelveTask" => decode::<<calls::ShelveTask as Call>::Payload>(payload).map(drop),
        "Ship" => decode::<<calls::Ship as Call>::Payload>(payload).map(drop),
        "ShowEarlier" => decode::<<calls::ShowEarlier as Call>::Payload>(payload).map(drop),
        "SignInAccount" => decode::<<calls::SignInAccount as Call>::Payload>(payload).map(drop),
        "SignInToolServer" => decode::<<calls::SignInToolServer as Call>::Payload>(payload).map(drop),
        "SignOutAccount" => decode::<<calls::SignOutAccount as Call>::Payload>(payload).map(drop),
        "SignOutOfCloud" => decode::<<calls::SignOutOfCloud as Call>::Payload>(payload).map(drop),
        "SkipReview" => decode::<<calls::SkipReview as Call>::Payload>(payload).map(drop),
        "StageSkill" => decode::<<calls::StageSkill as Call>::Payload>(payload).map(drop),
        "StartAccountSignIn" => decode::<<calls::StartAccountSignIn as Call>::Payload>(payload).map(drop),
        "StartAnyway" => decode::<<calls::StartAnyway as Call>::Payload>(payload).map(drop),
        "StartCloudSignIn" => decode::<<calls::StartCloudSignIn as Call>::Payload>(payload).map(drop),
        "StartPlan" => decode::<<calls::StartPlan as Call>::Payload>(payload).map(drop),
        "StartSession" => decode::<<calls::StartSession as Call>::Payload>(payload).map(drop),
        "StartSignIn" => decode::<<calls::StartSignIn as Call>::Payload>(payload).map(drop),
        "StartTask" => decode::<<calls::StartTask as Call>::Payload>(payload).map(drop),
        "Status" => decode::<<calls::Status as Call>::Payload>(payload).map(drop),
        "StopBackground" => decode::<<calls::StopBackground as Call>::Payload>(payload).map(drop),
        "StopHelper" => decode::<<calls::StopHelper as Call>::Payload>(payload).map(drop),
        "StopLaunch" => decode::<<calls::StopLaunch as Call>::Payload>(payload).map(drop),
        "StopListening" => decode::<<calls::StopListening as Call>::Payload>(payload).map(drop),
        "StopRunning" => decode::<<calls::StopRunning as Call>::Payload>(payload).map(drop),
        "StopSavingCanvas" => decode::<<calls::StopSavingCanvas as Call>::Payload>(payload).map(drop),
        "StopSession" => decode::<<calls::StopSession as Call>::Payload>(payload).map(drop),
        "StopTask" => decode::<<calls::StopTask as Call>::Payload>(payload).map(drop),
        "StopWaiting" => decode::<<calls::StopWaiting as Call>::Payload>(payload).map(drop),
        "SwitchAgent" => decode::<<calls::SwitchAgent as Call>::Payload>(payload).map(drop),
        "TakeBack" => decode::<<calls::TakeBack as Call>::Payload>(payload).map(drop),
        "TrustBot" => decode::<<calls::TrustBot as Call>::Payload>(payload).map(drop),
        "TryAgain" => decode::<<calls::TryAgain as Call>::Payload>(payload).map(drop),
        "TunePreset" => decode::<<calls::TunePreset as Call>::Payload>(payload).map(drop),
        "TurnOnAutomation" => decode::<<calls::TurnOnAutomation as Call>::Payload>(payload).map(drop),
        "UndoAutomationChange" => decode::<<calls::UndoAutomationChange as Call>::Payload>(payload).map(drop),
        "UndoClearView" => decode::<<calls::UndoClearView as Call>::Payload>(payload).map(drop),
        "UndoSettingChange" => decode::<<calls::UndoSettingChange as Call>::Payload>(payload).map(drop),
        "UndoTheModelMove" => decode::<<calls::UndoTheModelMove as Call>::Payload>(payload).map(drop),
        "UndoToolSync" => decode::<<calls::UndoToolSync as Call>::Payload>(payload).map(drop),
        "UndoTurn" => decode::<<calls::UndoTurn as Call>::Payload>(payload).map(drop),
        "UninstallSkill" => decode::<<calls::UninstallSkill as Call>::Payload>(payload).map(drop),
        "UnlinkCloudProvider" => decode::<<calls::UnlinkCloudProvider as Call>::Payload>(payload).map(drop),
        "UpdateWorker" => decode::<<calls::UpdateWorker as Call>::Payload>(payload).map(drop),
        "Watch" => decode::<<calls::Watch as StreamCall>::Payload>(payload).map(drop),
        "WatchAttention" => decode::<<calls::WatchAttention as StreamCall>::Payload>(payload).map(drop),
        "WatchFrom" => decode::<<calls::WatchFrom as StreamCall>::Payload>(payload).map(drop),
        "WatchLive" => decode::<<calls::WatchLive as StreamCall>::Payload>(payload).map(drop),
        "WorkToward" => decode::<<calls::WorkToward as Call>::Payload>(payload).map(drop),
        "WriteLaunchPreviewSocket" => decode::<<calls::WriteLaunchPreviewSocket as Call>::Payload>(payload).map(drop),
        "WriteTerminal" => decode::<<calls::WriteTerminal as Call>::Payload>(payload).map(drop),
        _ => return None,
    })
}
