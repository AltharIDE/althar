// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! A method on the client for each call: `client.get_thread(payload)` for `GetThread`.

#![allow(clippy::all, clippy::pedantic)]

use crate::client::{Answer, Client};
#[allow(unused_imports)]
use crate::generated::*;
use crate::rpc::NoPayload;
use crate::subscription::Subscription;
#[allow(unused_imports)]
use crate::wire::{Flag, Float, Lit, Never};

impl Client {
    /// `AbandonTask`. A command; a socket may make it.
    pub fn abandon_task(&self, payload: AbandonTaskPayload) -> Answer<()> {
        self.call::<calls::AbandonTask>(payload)
    }

    /// `AddAccount`. A command; a socket may make it.
    pub fn add_account(&self, payload: AddAccountPayload) -> Answer<AccountStatus> {
        self.call::<calls::AddAccount>(payload)
    }

    /// `AddParentRemote`. A command; a socket may make it.
    pub fn add_parent_remote(&self, payload: AddParentRemotePayload) -> Answer<()> {
        self.call::<calls::AddParentRemote>(payload)
    }

    /// `AddRepositories`. A command; a socket may make it.
    pub fn add_repositories(&self, payload: AddRepositoriesPayload) -> Answer<()> {
        self.call::<calls::AddRepositories>(payload)
    }

    /// `AddServer`. A command; a socket may make it.
    pub fn add_server(&self, payload: AddServerPayload) -> Answer<()> {
        self.call::<calls::AddServer>(payload)
    }

    /// `AddWorker`. A command; a socket may make it; only the person's own clients may.
    pub fn add_worker(&self, payload: AddWorkerPayload) -> Answer<WorkerGrant> {
        self.call::<calls::AddWorker>(payload)
    }

    /// `Answer`. A command; a socket may not make it.
    pub fn answer(&self, payload: AnswerPayload) -> Answer<()> {
        self.call::<calls::Answer>(payload)
    }

    /// `AnswerCheckout`. A command; a socket may not make it.
    pub fn answer_checkout(&self, payload: AnswerCheckoutPayload) -> Answer<()> {
        self.call::<calls::AnswerCheckout>(payload)
    }

    /// `AnswerQuestion`. A command; a socket may not make it.
    pub fn answer_question(&self, payload: AnswerQuestionPayload) -> Answer<()> {
        self.call::<calls::AnswerQuestion>(payload)
    }

    /// `AnswerSettingChange`. A command; a socket may not make it.
    pub fn answer_setting_change(&self, payload: AnswerSettingChangePayload) -> Answer<()> {
        self.call::<calls::AnswerSettingChange>(payload)
    }

    /// `AnswerStuck`. A command; a socket may not make it.
    pub fn answer_stuck(&self, payload: AnswerStuckPayload) -> Answer<()> {
        self.call::<calls::AnswerStuck>(payload)
    }

    /// `AnswerTaskAsk`. A command; a socket may not make it.
    pub fn answer_task_ask(&self, payload: AnswerTaskAskPayload) -> Answer<()> {
        self.call::<calls::AnswerTaskAsk>(payload)
    }

    /// `ApplyIssueChanges`. A command; a socket may not make it.
    pub fn apply_issue_changes(&self, payload: ApplyIssueChangesPayload) -> Answer<()> {
        self.call::<calls::ApplyIssueChanges>(payload)
    }

    /// `ApplyPreset`. A command; a socket may make it.
    pub fn apply_preset(&self, payload: ApplyPresetPayload) -> Answer<String> {
        self.call::<calls::ApplyPreset>(payload)
    }

    /// `ApproveSkill`. A command; a socket may make it.
    pub fn approve_skill(&self, payload: ApproveSkillPayload) -> Answer<InstalledSkill> {
        self.call::<calls::ApproveSkill>(payload)
    }

    /// `AttachPullRequest`. A command; a socket may not make it.
    pub fn attach_pull_request(&self, payload: AttachPullRequestPayload) -> Answer<Attachment> {
        self.call::<calls::AttachPullRequest>(payload)
    }

    /// `AttachTerminal`. A stream; a socket may make it.
    pub fn attach_terminal(&self, payload: AttachTerminalPayload) -> Subscription<TerminalChunk> {
        self.subscribe::<calls::AttachTerminal>(payload)
    }

    /// `BeginApproval`. A call; a socket may make it.
    pub fn begin_approval(&self, payload: BeginApprovalPayload) -> Answer<ApprovalChallenge> {
        self.call::<calls::BeginApproval>(payload)
    }

    /// `BringIn`. A command; a socket may not make it.
    pub fn bring_in(&self, payload: BringInPayload) -> Answer<BroughtIn> {
        self.call::<calls::BringIn>(payload)
    }

    /// `CancelAccountSignIn`. A command; a socket may make it.
    pub fn cancel_account_sign_in(&self, payload: CancelAccountSignInPayload) -> Answer<()> {
        self.call::<calls::CancelAccountSignIn>(payload)
    }

    /// `CancelCloudDeletion`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn cancel_cloud_deletion(&self, payload: CancelCloudDeletionPayload) -> Answer<()> {
        self.call::<calls::CancelCloudDeletion>(payload)
    }

    /// `CancelCloudSignIn`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn cancel_cloud_sign_in(&self, payload: CancelCloudSignInPayload) -> Answer<()> {
        self.call::<calls::CancelCloudSignIn>(payload)
    }

    /// `CancelSignIn`. A command; a socket may make it.
    pub fn cancel_sign_in(&self, payload: CancelSignInPayload) -> Answer<()> {
        self.call::<calls::CancelSignIn>(payload)
    }

    /// `CancelWorkerUpdate`. A command; a socket may make it.
    pub fn cancel_worker_update(&self, payload: CancelWorkerUpdatePayload) -> Answer<()> {
        self.call::<calls::CancelWorkerUpdate>(payload)
    }

    /// `ChangeAutomation`. A command; a socket may not make it.
    pub fn change_automation(&self, payload: ChangeAutomationPayload) -> Answer<()> {
        self.call::<calls::ChangeAutomation>(payload)
    }

    /// `ChangeCloudProfile`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn change_cloud_profile(&self, payload: ChangeCloudProfilePayload) -> Answer<CloudPerson> {
        self.call::<calls::ChangeCloudProfile>(payload)
    }

    /// `ChangeIssueDraft`. A command; a socket may make it.
    pub fn change_issue_draft(&self, payload: ChangeIssueDraftPayload) -> Answer<()> {
        self.call::<calls::ChangeIssueDraft>(payload)
    }

    /// `ChangePlan`. A command; a socket may make it.
    pub fn change_plan(&self, payload: ChangePlanPayload) -> Answer<()> {
        self.call::<calls::ChangePlan>(payload)
    }

    /// `ChangeReviewDraft`. A command; a socket may make it.
    pub fn change_review_draft(&self, payload: ChangeReviewDraftPayload) -> Answer<()> {
        self.call::<calls::ChangeReviewDraft>(payload)
    }

    /// `ChangeTeam`. A command; a socket may make it.
    pub fn change_team(&self, payload: ChangeTeamPayload) -> Answer<()> {
        self.call::<calls::ChangeTeam>(payload)
    }

    /// `CheckAcpConnection`. A command; a socket may make it.
    pub fn check_acp_connection(&self, payload: CheckAcpConnectionPayload) -> Answer<Float> {
        self.call::<calls::CheckAcpConnection>(payload)
    }

    /// `CheckConnection`. A call; a socket may make it.
    pub fn check_connection(&self, payload: CheckConnectionPayload) -> Answer<ConnectionCheck> {
        self.call::<calls::CheckConnection>(payload)
    }

    /// `CheckServers`. A command; a socket may make it.
    pub fn check_servers(&self, payload: CheckServersPayload) -> Answer<()> {
        self.call::<calls::CheckServers>(payload)
    }

    /// `CheckSetup`. A command; a socket may make it.
    pub fn check_setup(&self, payload: CheckSetupPayload) -> Answer<()> {
        self.call::<calls::CheckSetup>(payload)
    }

    /// `CheckSkillUpdates`. A call; a socket may make it.
    pub fn check_skill_updates(&self) -> Answer<Vec<SkillUpdate>> {
        self.call::<calls::CheckSkillUpdates>(NoPayload)
    }

    /// `CleanUpFolders`. A command; a socket may make it.
    pub fn clean_up_folders(&self, payload: CleanUpFoldersPayload) -> Answer<FoldersFreed> {
        self.call::<calls::CleanUpFolders>(payload)
    }

    /// `ClearBackground`. A command; a socket may make it.
    pub fn clear_background(&self, payload: ClearBackgroundPayload) -> Answer<()> {
        self.call::<calls::ClearBackground>(payload)
    }

    /// `ClearLaunch`. A command; a socket may make it.
    pub fn clear_launch(&self, payload: ClearLaunchPayload) -> Answer<()> {
        self.call::<calls::ClearLaunch>(payload)
    }

    /// `ClearView`. A command; a socket may make it.
    pub fn clear_view(&self, payload: ClearViewPayload) -> Answer<()> {
        self.call::<calls::ClearView>(payload)
    }

    /// `CloneRepository`. A command; a socket may make it.
    pub fn clone_repository(&self, payload: CloneRepositoryPayload) -> Answer<ClonedRepository> {
        self.call::<calls::CloneRepository>(payload)
    }

    /// `CloseLaunchPreviewSocket`. A call; a socket may make it.
    pub fn close_launch_preview_socket(&self, payload: CloseLaunchPreviewSocketPayload) -> Answer<()> {
        self.call::<calls::CloseLaunchPreviewSocket>(payload)
    }

    /// `ClosePullRequest`. A command; a socket may not make it.
    pub fn close_pull_request(&self, payload: ClosePullRequestPayload) -> Answer<ClosePullRequestSuccess> {
        self.call::<calls::ClosePullRequest>(payload)
    }

    /// `CloseTerminal`. A command; a socket may make it.
    pub fn close_terminal(&self, payload: CloseTerminalPayload) -> Answer<()> {
        self.call::<calls::CloseTerminal>(payload)
    }

    /// `CompactContext`. A command; a socket may make it.
    pub fn compact_context(&self, payload: CompactContextPayload) -> Answer<()> {
        self.call::<calls::CompactContext>(payload)
    }

    /// `ConfirmApprover`. A command; a socket may make it; only the person's own clients may.
    pub fn confirm_approver(&self, payload: ConfirmApproverPayload) -> Answer<Approver> {
        self.call::<calls::ConfirmApprover>(payload)
    }

    /// `ConfirmCloudIdentity`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn confirm_cloud_identity(&self, payload: ConfirmCloudIdentityPayload) -> Answer<ConfirmCloudIdentitySuccess> {
        self.call::<calls::ConfirmCloudIdentity>(payload)
    }

    /// `ConnectCli`. A command; a socket may make it.
    pub fn connect_cli(&self, payload: ConnectCliPayload) -> Answer<ConnectionSummary> {
        self.call::<calls::ConnectCli>(payload)
    }

    /// `ConnectToken`. A command; a socket may make it.
    pub fn connect_token(&self, payload: ConnectTokenPayload) -> Answer<ConnectionSummary> {
        self.call::<calls::ConnectToken>(payload)
    }

    /// `CountTableRows`. A call; a socket may make it.
    pub fn count_table_rows(&self, payload: CountTableRowsPayload) -> Answer<CountTableRowsSuccess> {
        self.call::<calls::CountTableRows>(payload)
    }

    /// `CreateApproverEnrollment`. A call; a socket may make it; only the person's own clients may.
    pub fn create_approver_enrollment(&self, payload: CreateApproverEnrollmentPayload) -> Answer<ApproverEnrollment> {
        self.call::<calls::CreateApproverEnrollment>(payload)
    }

    /// `CreateBranch`. A command; a socket may make it.
    pub fn create_branch(&self, payload: CreateBranchPayload) -> Answer<String> {
        self.call::<calls::CreateBranch>(payload)
    }

    /// `CreatePairingCode`. A call; a socket may make it; only the person's own clients may.
    pub fn create_pairing_code(&self) -> Answer<PairingCodeMade> {
        self.call::<calls::CreatePairingCode>(NoPayload)
    }

    /// `CreateTask`. A command; a socket may make it.
    pub fn create_task(&self, payload: CreateTaskPayload) -> Answer<TaskSummary> {
        self.call::<calls::CreateTask>(payload)
    }

    /// `CreateWorkerCode`. A call; a socket may make it; only the person's own clients may.
    pub fn create_worker_code(&self, payload: CreateWorkerCodePayload) -> Answer<CreateWorkerCodeSuccess> {
        self.call::<calls::CreateWorkerCode>(payload)
    }

    /// `DeclinePresetOffer`. A command; a socket may make it.
    pub fn decline_preset_offer(&self, payload: DeclinePresetOfferPayload) -> Answer<()> {
        self.call::<calls::DeclinePresetOffer>(payload)
    }

    /// `DeclineReview`. A command; a socket may make it.
    pub fn decline_review(&self, payload: DeclineReviewPayload) -> Answer<()> {
        self.call::<calls::DeclineReview>(payload)
    }

    /// `DeleteAutomation`. A command; a socket may not make it.
    pub fn delete_automation(&self, payload: DeleteAutomationPayload) -> Answer<()> {
        self.call::<calls::DeleteAutomation>(payload)
    }

    /// `DeleteCanvas`. A command; a socket may not make it.
    pub fn delete_canvas(&self, payload: DeleteCanvasPayload) -> Answer<()> {
        self.call::<calls::DeleteCanvas>(payload)
    }

    /// `DiscardIssueChanges`. A command; a socket may not make it.
    pub fn discard_issue_changes(&self, payload: DiscardIssueChangesPayload) -> Answer<()> {
        self.call::<calls::DiscardIssueChanges>(payload)
    }

    /// `DiscardIssueDraft`. A command; a socket may not make it.
    pub fn discard_issue_draft(&self, payload: DiscardIssueDraftPayload) -> Answer<()> {
        self.call::<calls::DiscardIssueDraft>(payload)
    }

    /// `DiscardReviewDraft`. A command; a socket may make it.
    pub fn discard_review_draft(&self, payload: DiscardReviewDraftPayload) -> Answer<()> {
        self.call::<calls::DiscardReviewDraft>(payload)
    }

    /// `Disconnect`. A command; a socket may make it.
    pub fn disconnect(&self, payload: DisconnectPayload) -> Answer<()> {
        self.call::<calls::Disconnect>(payload)
    }

    /// `DismissSignInEnding`. A command; a socket may make it.
    pub fn dismiss_sign_in_ending(&self, payload: DismissSignInEndingPayload) -> Answer<()> {
        self.call::<calls::DismissSignInEnding>(payload)
    }

    /// `DropChange`. A command; a socket may not make it.
    pub fn drop_change(&self, payload: DropChangePayload) -> Answer<()> {
        self.call::<calls::DropChange>(payload)
    }

    /// `DropMove`. A command; a socket may not make it.
    pub fn drop_move(&self, payload: DropMovePayload) -> Answer<()> {
        self.call::<calls::DropMove>(payload)
    }

    /// `DropProjectNote`. A command; a socket may make it.
    pub fn drop_project_note(&self, payload: DropProjectNotePayload) -> Answer<()> {
        self.call::<calls::DropProjectNote>(payload)
    }

    /// `DropRunnable`. A command; a socket may make it.
    pub fn drop_runnable(&self, payload: DropRunnablePayload) -> Answer<()> {
        self.call::<calls::DropRunnable>(payload)
    }

    /// `EditPreset`. A command; a socket may make it.
    pub fn edit_preset(&self, payload: EditPresetPayload) -> Answer<()> {
        self.call::<calls::EditPreset>(payload)
    }

    /// `EditProjectNote`. A command; a socket may make it.
    pub fn edit_project_note(&self, payload: EditProjectNotePayload) -> Answer<()> {
        self.call::<calls::EditProjectNote>(payload)
    }

    /// `EndCloudPlace`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn end_cloud_place(&self, payload: EndCloudPlacePayload) -> Answer<()> {
        self.call::<calls::EndCloudPlace>(payload)
    }

    /// `EnrollApprover`. A command; a socket may make it.
    pub fn enroll_approver(&self, payload: EnrollApproverPayload) -> Answer<Approver> {
        self.call::<calls::EnrollApprover>(payload)
    }

    /// `FileIssueDraft`. A command; a socket may not make it.
    pub fn file_issue_draft(&self, payload: FileIssueDraftPayload) -> Answer<()> {
        self.call::<calls::FileIssueDraft>(payload)
    }

    /// `FindAccounts`. A call; a socket may make it.
    pub fn find_accounts(&self, payload: FindAccountsPayload) -> Answer<FindAccountsSuccess> {
        self.call::<calls::FindAccounts>(payload)
    }

    /// `FindCode`. A call; a socket may make it.
    pub fn find_code(&self, payload: FindCodePayload) -> Answer<FindCodeSuccess> {
        self.call::<calls::FindCode>(payload)
    }

    /// `FindProjects`. A call; a socket may make it.
    pub fn find_projects(&self, payload: FindProjectsPayload) -> Answer<Vec<String>> {
        self.call::<calls::FindProjects>(payload)
    }

    /// `FindServer`. A call; a socket may make it.
    pub fn find_server(&self, payload: FindServerPayload) -> Answer<FoundServer> {
        self.call::<calls::FindServer>(payload)
    }

    /// `FindSkills`. A call; a socket may make it.
    pub fn find_skills(&self, payload: FindSkillsPayload) -> Answer<SkillsFound> {
        self.call::<calls::FindSkills>(payload)
    }

    /// `FindWorkspaceFolders`. A call; a socket may make it.
    pub fn find_workspace_folders(&self) -> Answer<WorkspaceFolders> {
        self.call::<calls::FindWorkspaceFolders>(NoPayload)
    }

    /// `FixAfterMerge`. A command; a socket may not make it.
    pub fn fix_after_merge(&self, payload: FixAfterMergePayload) -> Answer<()> {
        self.call::<calls::FixAfterMerge>(payload)
    }

    /// `FixWithCoordinator`. A command; a socket may not make it.
    pub fn fix_with_coordinator(&self, payload: FixWithCoordinatorPayload) -> Answer<()> {
        self.call::<calls::FixWithCoordinator>(payload)
    }

    /// `ForgetConversation`. A command; a socket may not make it.
    pub fn forget_conversation(&self, payload: ForgetConversationPayload) -> Answer<()> {
        self.call::<calls::ForgetConversation>(payload)
    }

    /// `GetAccountSignIn`. A call; a socket may make it.
    pub fn get_account_sign_in(&self, payload: GetAccountSignInPayload) -> Answer<AccountSignInState> {
        self.call::<calls::GetAccountSignIn>(payload)
    }

    /// `GetAgentCatalog`. A call; a socket may make it.
    pub fn get_agent_catalog(&self, payload: GetAgentCatalogPayload) -> Answer<AcpCatalog> {
        self.call::<calls::GetAgentCatalog>(payload)
    }

    /// `GetAgentTools`. A call; a socket may make it.
    pub fn get_agent_tools(&self, payload: GetAgentToolsPayload) -> Answer<AgentTools> {
        self.call::<calls::GetAgentTools>(payload)
    }

    /// `GetArtifactsPlace`. A call; a socket may make it.
    pub fn get_artifacts_place(&self, payload: GetArtifactsPlacePayload) -> Answer<ArtifactsPlace> {
        self.call::<calls::GetArtifactsPlace>(payload)
    }

    /// `GetAutomation`. A call; a socket may make it.
    pub fn get_automation(&self, payload: GetAutomationPayload) -> Answer<AutomationSnapshot> {
        self.call::<calls::GetAutomation>(payload)
    }

    /// `GetAutomations`. A call; a socket may make it.
    pub fn get_automations(&self, payload: GetAutomationsPayload) -> Answer<AutomationsSnapshot> {
        self.call::<calls::GetAutomations>(payload)
    }

    /// `GetBoard`. A call; a socket may make it; in the background lane.
    pub fn get_board(&self, payload: GetBoardPayload) -> Answer<BoardSnapshot> {
        self.call::<calls::GetBoard>(payload)
    }

    /// `GetCanvas`. A call; a socket may make it.
    pub fn get_canvas(&self, payload: GetCanvasPayload) -> Answer<CanvasDetail> {
        self.call::<calls::GetCanvas>(payload)
    }

    /// `GetCloudAccount`. A call; a socket may not make it; only a window on the workspace's own computer may.
    pub fn get_cloud_account(&self) -> Answer<CloudAccount> {
        self.call::<calls::GetCloudAccount>(NoPayload)
    }

    /// `GetCloudPlaces`. A call; a socket may not make it; only a window on the workspace's own computer may.
    pub fn get_cloud_places(&self) -> Answer<Vec<CloudPlace>> {
        self.call::<calls::GetCloudPlaces>(NoPayload)
    }

    /// `GetCloudSignIn`. A call; a socket may not make it; only a window on the workspace's own computer may.
    pub fn get_cloud_sign_in(&self, payload: GetCloudSignInPayload) -> Answer<CloudSignInState> {
        self.call::<calls::GetCloudSignIn>(payload)
    }

    /// `GetCloudSignInWays`. A call; a socket may not make it; only a window on the workspace's own computer may.
    pub fn get_cloud_sign_in_ways(&self) -> Answer<CloudSignInWays> {
        self.call::<calls::GetCloudSignInWays>(NoPayload)
    }

    /// `GetCollections`. A call; a socket may make it; in the background lane.
    pub fn get_collections(&self, payload: GetCollectionsPayload) -> Answer<CollectionsRead> {
        self.call::<calls::GetCollections>(payload)
    }

    /// `GetConnectGuide`. A call; a socket may make it.
    pub fn get_connect_guide(&self, payload: GetConnectGuidePayload) -> Answer<ConnectGuide> {
        self.call::<calls::GetConnectGuide>(payload)
    }

    /// `GetConnectionInfo`. A call; a socket may make it.
    pub fn get_connection_info(&self) -> Answer<ConnectionInfo> {
        self.call::<calls::GetConnectionInfo>(NoPayload)
    }

    /// `GetCoordinator`. A call; a socket may make it; in the background lane.
    pub fn get_coordinator(&self, payload: GetCoordinatorPayload) -> Answer<CoordinatorSnapshot> {
        self.call::<calls::GetCoordinator>(payload)
    }

    /// `GetFileDiff`. A call; a socket may make it.
    pub fn get_file_diff(&self, payload: GetFileDiffPayload) -> Answer<FileDiff> {
        self.call::<calls::GetFileDiff>(payload)
    }

    /// `GetHome`. A call; a socket may make it; in the background lane.
    pub fn get_home(&self, payload: GetHomePayload) -> Answer<HomeSnapshot> {
        self.call::<calls::GetHome>(payload)
    }

    /// `GetInstructions`. A call; a socket may make it.
    pub fn get_instructions(&self, payload: GetInstructionsPayload) -> Answer<Vec<Instructions>> {
        self.call::<calls::GetInstructions>(payload)
    }

    /// `GetLineComments`. A call; a socket may make it.
    pub fn get_line_comments(&self, payload: GetLineCommentsPayload) -> Answer<TaskLineComments> {
        self.call::<calls::GetLineComments>(payload)
    }

    /// `GetLoad`. A call; a socket may make it.
    pub fn get_load(&self) -> Answer<Load> {
        self.call::<calls::GetLoad>(NoPayload)
    }

    /// `GetMachine`. A call; a socket may make it.
    pub fn get_machine(&self) -> Answer<Machine> {
        self.call::<calls::GetMachine>(NoPayload)
    }

    /// `GetMissedReports`. A call; a socket may make it.
    pub fn get_missed_reports(&self) -> Answer<Vec<MissedReports>> {
        self.call::<calls::GetMissedReports>(NoPayload)
    }

    /// `GetModelRooms`. A call; a socket may make it.
    pub fn get_model_rooms(&self, payload: GetModelRoomsPayload) -> Answer<Vec<ModelRoom>> {
        self.call::<calls::GetModelRooms>(payload)
    }

    /// `GetModels`. A call; a socket may make it.
    pub fn get_models(&self) -> Answer<Vec<AgentModels>> {
        self.call::<calls::GetModels>(NoPayload)
    }

    /// `GetOlderSettled`. A call; a socket may make it.
    pub fn get_older_settled(&self, payload: GetOlderSettledPayload) -> Answer<GetOlderSettledSuccess> {
        self.call::<calls::GetOlderSettled>(payload)
    }

    /// `GetOwnApprover`. A call; a socket may make it.
    pub fn get_own_approver(&self) -> Answer<GetOwnApproverSuccess> {
        self.call::<calls::GetOwnApprover>(NoPayload)
    }

    /// `GetOwnApproverEnrollment`. A call; a socket may make it.
    pub fn get_own_approver_enrollment(&self) -> Answer<GetOwnApproverEnrollmentSuccess> {
        self.call::<calls::GetOwnApproverEnrollment>(NoPayload)
    }

    /// `GetPairingStatus`. A call; a socket may make it; only the person's own clients may.
    pub fn get_pairing_status(&self, payload: GetPairingStatusPayload) -> Answer<PairingStatus> {
        self.call::<calls::GetPairingStatus>(payload)
    }

    /// `GetPhoneAccess`. A call; a socket may make it; only the person's own clients may.
    pub fn get_phone_access(&self) -> Answer<PhoneAccess> {
        self.call::<calls::GetPhoneAccess>(NoPayload)
    }

    /// `GetPins`. A call; a socket may make it.
    pub fn get_pins(&self, payload: GetPinsPayload) -> Answer<Vec<String>> {
        self.call::<calls::GetPins>(payload)
    }

    /// `GetPlaces`. A call; a socket may make it.
    pub fn get_places(&self) -> Answer<Places> {
        self.call::<calls::GetPlaces>(NoPayload)
    }

    /// `GetPlanUsage`. A call; a socket may make it.
    pub fn get_plan_usage(&self, payload: GetPlanUsagePayload) -> Answer<PlanUsage> {
        self.call::<calls::GetPlanUsage>(payload)
    }

    /// `GetProjectNotes`. A call; a socket may make it.
    pub fn get_project_notes(&self, payload: GetProjectNotesPayload) -> Answer<Vec<ProjectNote>> {
        self.call::<calls::GetProjectNotes>(payload)
    }

    /// `GetProjectPulse`. A call; a socket may make it.
    pub fn get_project_pulse(&self, payload: GetProjectPulsePayload) -> Answer<ProjectPulse> {
        self.call::<calls::GetProjectPulse>(payload)
    }

    /// `GetProjectRules`. A call; a socket may make it.
    pub fn get_project_rules(&self, payload: GetProjectRulesPayload) -> Answer<ProjectRulesView> {
        self.call::<calls::GetProjectRules>(payload)
    }

    /// `GetProjectTracker`. A call; a socket may make it.
    pub fn get_project_tracker(&self, payload: GetProjectTrackerPayload) -> Answer<Option<ProjectTracker>> {
        self.call::<calls::GetProjectTracker>(payload)
    }

    /// `GetRelayReach`. A call; a socket may make it; only the person's own clients may.
    pub fn get_relay_reach(&self) -> Answer<RelayReach> {
        self.call::<calls::GetRelayReach>(NoPayload)
    }

    /// `GetRepositories`. A call; a socket may make it.
    pub fn get_repositories(&self, payload: GetRepositoriesPayload) -> Answer<Vec<ProjectRepository>> {
        self.call::<calls::GetRepositories>(payload)
    }

    /// `GetRepositoryScripts`. A call; a socket may make it.
    pub fn get_repository_scripts(&self, payload: GetRepositoryScriptsPayload) -> Answer<Vec<RepositoryScript>> {
        self.call::<calls::GetRepositoryScripts>(payload)
    }

    /// `GetRunnableRefs`. A call; a socket may make it.
    pub fn get_runnable_refs(&self, payload: GetRunnableRefsPayload) -> Answer<Vec<OfferedRefs>> {
        self.call::<calls::GetRunnableRefs>(payload)
    }

    /// `GetSearchDocuments`. A call; a socket may make it.
    pub fn get_search_documents(&self, payload: GetSearchDocumentsPayload) -> Answer<SearchDocuments> {
        self.call::<calls::GetSearchDocuments>(payload)
    }

    /// `GetSearchFiles`. A call; a socket may make it.
    pub fn get_search_files(&self, payload: GetSearchFilesPayload) -> Answer<GetSearchFilesSuccess> {
        self.call::<calls::GetSearchFiles>(payload)
    }

    /// `GetServerDetail`. A call; a socket may make it.
    pub fn get_server_detail(&self, payload: GetServerDetailPayload) -> Answer<ServerDetail> {
        self.call::<calls::GetServerDetail>(payload)
    }

    /// `GetSettingChanges`. A call; a socket may make it.
    pub fn get_setting_changes(&self, payload: GetSettingChangesPayload) -> Answer<Vec<SettingChanged>> {
        self.call::<calls::GetSettingChanges>(payload)
    }

    /// `GetSettings`. A call; a socket may make it.
    pub fn get_settings(&self) -> Answer<AppSettings> {
        self.call::<calls::GetSettings>(NoPayload)
    }

    /// `GetSignIn`. A call; a socket may make it.
    pub fn get_sign_in(&self, payload: GetSignInPayload) -> Answer<SignInState> {
        self.call::<calls::GetSignIn>(payload)
    }

    /// `GetStorageSize`. A call; a socket may not make it; only a window on the workspace's own computer may.
    pub fn get_storage_size(&self, payload: GetStorageSizePayload) -> Answer<StorageSize> {
        self.call::<calls::GetStorageSize>(payload)
    }

    /// `GetTaskFindings`. A call; a socket may make it.
    pub fn get_task_findings(&self, payload: GetTaskFindingsPayload) -> Answer<TaskFindings> {
        self.call::<calls::GetTaskFindings>(payload)
    }

    /// `GetTaskFolders`. A call; a socket may make it.
    pub fn get_task_folders(&self) -> Answer<TaskFolders> {
        self.call::<calls::GetTaskFolders>(NoPayload)
    }

    /// `GetThread`. A call; a socket may make it; in the background lane.
    pub fn get_thread(&self, payload: GetThreadPayload) -> Answer<ThreadSnapshot> {
        self.call::<calls::GetThread>(payload)
    }

    /// `GetThreadItem`. A call; a socket may make it; in the background lane.
    pub fn get_thread_item(&self, payload: GetThreadItemPayload) -> Answer<Option<ThreadItem>> {
        self.call::<calls::GetThreadItem>(payload)
    }

    /// `GetThreadItems`. A call; a socket may make it; in the background lane.
    pub fn get_thread_items(&self, payload: GetThreadItemsPayload) -> Answer<Vec<ThreadItem>> {
        self.call::<calls::GetThreadItems>(payload)
    }

    /// `GetVocabulary`. A call; a socket may make it.
    pub fn get_vocabulary(&self, payload: GetVocabularyPayload) -> Answer<Vec<String>> {
        self.call::<calls::GetVocabulary>(payload)
    }

    /// `GetWorkers`. A call; a socket may make it.
    pub fn get_workers(&self) -> Answer<WorkspaceWorkers> {
        self.call::<calls::GetWorkers>(NoPayload)
    }

    /// `GrantWorkspaceFolder`. A call; a socket may make it; only the person's own clients may.
    pub fn grant_workspace_folder(&self, payload: GrantWorkspaceFolderPayload) -> Answer<GrantedFolder> {
        self.call::<calls::GrantWorkspaceFolder>(payload)
    }

    /// `HandOverHeld`. A command; a socket may not make it.
    pub fn hand_over_held(&self, payload: HandOverHeldPayload) -> Answer<()> {
        self.call::<calls::HandOverHeld>(payload)
    }

    /// `HoldDraft`. A command; a socket may make it.
    pub fn hold_draft(&self, payload: HoldDraftPayload) -> Answer<()> {
        self.call::<calls::HoldDraft>(payload)
    }

    /// `HoldPlan`. A command; a socket may make it.
    pub fn hold_plan(&self, payload: HoldPlanPayload) -> Answer<bool> {
        self.call::<calls::HoldPlan>(payload)
    }

    /// `InstallAgent`. A command; a socket may make it.
    pub fn install_agent(&self, payload: InstallAgentPayload) -> Answer<()> {
        self.call::<calls::InstallAgent>(payload)
    }

    /// `Interrupt`. A command; a socket may make it.
    pub fn interrupt(&self, payload: InterruptPayload) -> Answer<()> {
        self.call::<calls::Interrupt>(payload)
    }

    /// `IssueDevicePairing`. A command; a socket may make it; only the person's own clients may.
    pub fn issue_device_pairing(&self, payload: IssueDevicePairingPayload) -> Answer<IssueDevicePairingSuccess> {
        self.call::<calls::IssueDevicePairing>(payload)
    }

    /// `JoinChanges`. A command; a socket may not make it.
    pub fn join_changes(&self, payload: JoinChangesPayload) -> Answer<()> {
        self.call::<calls::JoinChanges>(payload)
    }

    /// `KeepRunnable`. A command; a socket may make it.
    pub fn keep_runnable(&self, payload: KeepRunnablePayload) -> Answer<KeepRunnableSuccess> {
        self.call::<calls::KeepRunnable>(payload)
    }

    /// `KeepTaskForLater`. A command; a socket may make it.
    pub fn keep_task_for_later(&self, payload: KeepTaskForLaterPayload) -> Answer<()> {
        self.call::<calls::KeepTaskForLater>(payload)
    }

    /// `KeepTheModel`. A command; a socket may make it.
    pub fn keep_the_model(&self, payload: KeepTheModelPayload) -> Answer<()> {
        self.call::<calls::KeepTheModel>(payload)
    }

    /// `LeaveAfterMerge`. A command; a socket may not make it.
    pub fn leave_after_merge(&self, payload: LeaveAfterMergePayload) -> Answer<()> {
        self.call::<calls::LeaveAfterMerge>(payload)
    }

    /// `LeaveMergeLine`. A command; a socket may not make it.
    pub fn leave_merge_line(&self, payload: LeaveMergeLinePayload) -> Answer<()> {
        self.call::<calls::LeaveMergeLine>(payload)
    }

    /// `LeaveOutCommits`. A command; a socket may not make it.
    pub fn leave_out_commits(&self, payload: LeaveOutCommitsPayload) -> Answer<()> {
        self.call::<calls::LeaveOutCommits>(payload)
    }

    /// `LeaveOutRepository`. A command; a socket may make it.
    pub fn leave_out_repository(&self, payload: LeaveOutRepositoryPayload) -> Answer<()> {
        self.call::<calls::LeaveOutRepository>(payload)
    }

    /// `LeftHome`. A command; a socket may make it.
    pub fn left_home(&self, payload: LeftHomePayload) -> Answer<()> {
        self.call::<calls::LeftHome>(payload)
    }

    /// `LineOldestFirst`. A command; a socket may make it.
    pub fn line_oldest_first(&self, payload: LineOldestFirstPayload) -> Answer<()> {
        self.call::<calls::LineOldestFirst>(payload)
    }

    /// `ListAgentCommands`. A call; a socket may make it.
    pub fn list_agent_commands(&self, payload: ListAgentCommandsPayload) -> Answer<AgentCommands> {
        self.call::<calls::ListAgentCommands>(payload)
    }

    /// `ListApprovers`. A call; a socket may make it; only the person's own clients may.
    pub fn list_approvers(&self) -> Answer<ListApproversSuccess> {
        self.call::<calls::ListApprovers>(NoPayload)
    }

    /// `ListArtifactsDrawing`. A call; a socket may make it.
    pub fn list_artifacts_drawing(&self, payload: ListArtifactsDrawingPayload) -> Answer<Vec<ArtifactDrawing>> {
        self.call::<calls::ListArtifactsDrawing>(payload)
    }

    /// `ListCanvases`. A call; a socket may make it.
    pub fn list_canvases(&self, payload: ListCanvasesPayload) -> Answer<Vec<CanvasSummary>> {
        self.call::<calls::ListCanvases>(payload)
    }

    /// `ListClientDevices`. A call; a socket may make it; only the person's own clients may.
    pub fn list_client_devices(&self, payload: ListClientDevicesPayload) -> Answer<ClientPage> {
        self.call::<calls::ListClientDevices>(payload)
    }

    /// `ListConnections`. A call; a socket may make it.
    pub fn list_connections(&self, payload: ()) -> Answer<ConnectionList> {
        self.call::<calls::ListConnections>(payload)
    }

    /// `ListContainers`. A call; a socket may make it.
    pub fn list_containers(&self, payload: ListContainersPayload) -> Answer<Vec<TrackerContainer>> {
        self.call::<calls::ListContainers>(payload)
    }

    /// `ListEditors`. A call; a socket may not make it; only a window on the workspace's own computer may.
    pub fn list_editors(&self) -> Answer<Vec<ListEditorsItem>> {
        self.call::<calls::ListEditors>(NoPayload)
    }

    /// `ListHostRepositories`. A call; a socket may make it.
    pub fn list_host_repositories(&self, payload: ListHostRepositoriesPayload) -> Answer<Vec<HostRepository>> {
        self.call::<calls::ListHostRepositories>(payload)
    }

    /// `ListIssues`. A call; a socket may make it.
    pub fn list_issues(&self, payload: ListIssuesPayload) -> Answer<IssueList> {
        self.call::<calls::ListIssues>(payload)
    }

    /// `ListLaunches`. A call; a socket may make it.
    pub fn list_launches(&self, payload: ListLaunchesPayload) -> Answer<Vec<Launch>> {
        self.call::<calls::ListLaunches>(payload)
    }

    /// `ListPresets`. A call; a socket may make it.
    pub fn list_presets(&self, payload: ListPresetsPayload) -> Answer<Vec<Preset>> {
        self.call::<calls::ListPresets>(payload)
    }

    /// `ListProjectWorkers`. A call; a socket may make it.
    pub fn list_project_workers(&self, payload: ListProjectWorkersPayload) -> Answer<Vec<ProjectWorker>> {
        self.call::<calls::ListProjectWorkers>(payload)
    }

    /// `ListProjects`. A call; a socket may make it; in the background lane.
    pub fn list_projects(&self, payload: ()) -> Answer<ProjectList> {
        self.call::<calls::ListProjects>(payload)
    }

    /// `ListRepositoryFolders`. A call; a socket may make it.
    pub fn list_repository_folders(&self, payload: ListRepositoryFoldersPayload) -> Answer<RepositoryFolders> {
        self.call::<calls::ListRepositoryFolders>(payload)
    }

    /// `ListRepositoryOwners`. A call; a socket may make it.
    pub fn list_repository_owners(&self, payload: ListRepositoryOwnersPayload) -> Answer<Vec<RepositoryOwner>> {
        self.call::<calls::ListRepositoryOwners>(payload)
    }

    /// `ListSkills`. A call; a socket may make it.
    pub fn list_skills(&self) -> Answer<SkillList> {
        self.call::<calls::ListSkills>(NoPayload)
    }

    /// `ListTasks`. A call; a socket may make it.
    pub fn list_tasks(&self, payload: ListTasksPayload) -> Answer<TaskList> {
        self.call::<calls::ListTasks>(payload)
    }

    /// `ListTerminals`. A call; a socket may make it.
    pub fn list_terminals(&self, payload: ListTerminalsPayload) -> Answer<Vec<ShownTerminal>> {
        self.call::<calls::ListTerminals>(payload)
    }

    /// `LookElsewhere`. A call; a socket may not make it.
    pub fn look_elsewhere(&self, payload: LookElsewherePayload) -> Answer<Elsewhere> {
        self.call::<calls::LookElsewhere>(payload)
    }

    /// `LookForConflicts`. A command; a socket may make it.
    pub fn look_for_conflicts(&self, payload: LookForConflictsPayload) -> Answer<()> {
        self.call::<calls::LookForConflicts>(payload)
    }

    /// `MakeAutomation`. A command; a socket may not make it.
    pub fn make_automation(&self, payload: MakeAutomationPayload) -> Answer<MakeAutomationSuccess> {
        self.call::<calls::MakeAutomation>(payload)
    }

    /// `MakeItAFullTask`. A command; a socket may make it.
    pub fn make_it_a_full_task(&self, payload: MakeItAFullTaskPayload) -> Answer<()> {
        self.call::<calls::MakeItAFullTask>(payload)
    }

    /// `MakeRepository`. A call; a socket may make it.
    pub fn make_repository(&self, payload: MakeRepositoryPayload) -> Answer<MadeRepository> {
        self.call::<calls::MakeRepository>(payload)
    }

    /// `MarkReady`. A command; a socket may not make it.
    pub fn mark_ready(&self, payload: MarkReadyPayload) -> Answer<()> {
        self.call::<calls::MarkReady>(payload)
    }

    /// `MarkTaskDone`. A command; a socket may make it.
    pub fn mark_task_done(&self, payload: MarkTaskDonePayload) -> Answer<()> {
        self.call::<calls::MarkTaskDone>(payload)
    }

    /// `Merge`. A command; a socket may not make it.
    pub fn merge(&self, payload: MergePayload) -> Answer<()> {
        self.call::<calls::Merge>(payload)
    }

    /// `MergeHere`. A command; a socket may not make it.
    pub fn merge_here(&self, payload: MergeHerePayload) -> Answer<()> {
        self.call::<calls::MergeHere>(payload)
    }

    /// `MergeNote`. A command; a socket may not make it.
    pub fn merge_note(&self, payload: MergeNotePayload) -> Answer<MergeNoteSuccess> {
        self.call::<calls::MergeNote>(payload)
    }

    /// `MergeWhenGreen`. A command; a socket may not make it.
    pub fn merge_when_green(&self, payload: MergeWhenGreenPayload) -> Answer<()> {
        self.call::<calls::MergeWhenGreen>(payload)
    }

    /// `MoveInLine`. A command; a socket may make it.
    pub fn move_in_line(&self, payload: MoveInLinePayload) -> Answer<()> {
        self.call::<calls::MoveInLine>(payload)
    }

    /// `MoveTask`. A command; a socket may not make it.
    pub fn move_task(&self, payload: MoveTaskPayload) -> Answer<MoveOutcome> {
        self.call::<calls::MoveTask>(payload)
    }

    /// `MoveTaskTo`. A command; a socket may make it.
    pub fn move_task_to(&self, payload: MoveTaskToPayload) -> Answer<PlaceOutcome> {
        self.call::<calls::MoveTaskTo>(payload)
    }

    /// `NewRelayKey`. A command; a socket may make it; only the person's own clients may.
    pub fn new_relay_key(&self, payload: NewRelayKeyPayload) -> Answer<RelayReach> {
        self.call::<calls::NewRelayKey>(payload)
    }

    /// `OpenChange`. A command; a socket may not make it.
    pub fn open_change(&self, payload: OpenChangePayload) -> Answer<()> {
        self.call::<calls::OpenChange>(payload)
    }

    /// `OpenCode`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn open_code(&self, payload: OpenCodePayload) -> Answer<bool> {
        self.call::<calls::OpenCode>(payload)
    }

    /// `OpenInEditor`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn open_in_editor(&self, payload: OpenInEditorPayload) -> Answer<bool> {
        self.call::<calls::OpenInEditor>(payload)
    }

    /// `OpenLaunchPreviewSocket`. A call; a socket may make it.
    pub fn open_launch_preview_socket(&self, payload: OpenLaunchPreviewSocketPayload) -> Answer<WorkerPreviewSocketId> {
        self.call::<calls::OpenLaunchPreviewSocket>(payload)
    }

    /// `OpenProject`. A command; a socket may make it.
    pub fn open_project(&self, payload: OpenProjectPayload) -> Answer<ProjectSummary> {
        self.call::<calls::OpenProject>(payload)
    }

    /// `OpenTerminal`. A command; a socket may make it.
    pub fn open_terminal(&self, payload: OpenTerminalPayload) -> Answer<ShownTerminal> {
        self.call::<calls::OpenTerminal>(payload)
    }

    /// `OrderAccounts`. A command; a socket may make it.
    pub fn order_accounts(&self, payload: OrderAccountsPayload) -> Answer<()> {
        self.call::<calls::OrderAccounts>(payload)
    }

    /// `OrderRunnables`. A command; a socket may make it.
    pub fn order_runnables(&self, payload: OrderRunnablesPayload) -> Answer<()> {
        self.call::<calls::OrderRunnables>(payload)
    }

    /// `PasteAccountSignInCode`. A command; a socket may make it.
    pub fn paste_account_sign_in_code(&self, payload: PasteAccountSignInCodePayload) -> Answer<()> {
        self.call::<calls::PasteAccountSignInCode>(payload)
    }

    /// `PauseAutomation`. A command; a socket may make it.
    pub fn pause_automation(&self, payload: PauseAutomationPayload) -> Answer<()> {
        self.call::<calls::PauseAutomation>(payload)
    }

    /// `PickToolWay`. A command; a socket may make it.
    pub fn pick_tool_way(&self, payload: PickToolWayPayload) -> Answer<()> {
        self.call::<calls::PickToolWay>(payload)
    }

    /// `PinTask`. A command; a socket may make it.
    pub fn pin_task(&self, payload: PinTaskPayload) -> Answer<()> {
        self.call::<calls::PinTask>(payload)
    }

    /// `PlaceInTask`. A call; a socket may make it.
    pub fn place_in_task(&self, payload: PlaceInTaskPayload) -> Answer<Option<EditorPlace>> {
        self.call::<calls::PlaceInTask>(payload)
    }

    /// `PlaceOfCode`. A call; a socket may make it.
    pub fn place_of_code(&self, payload: PlaceOfCodePayload) -> Answer<Option<EditorPlace>> {
        self.call::<calls::PlaceOfCode>(payload)
    }

    /// `PlacePlan`. A command; a socket may make it.
    pub fn place_plan(&self, payload: PlacePlanPayload) -> Answer<bool> {
        self.call::<calls::PlacePlan>(payload)
    }

    /// `PlaceRepository`. A call; a socket may make it.
    pub fn place_repository(&self, payload: PlaceRepositoryPayload) -> Answer<PlacedRepository> {
        self.call::<calls::PlaceRepository>(payload)
    }

    /// `PostReviewDraft`. A command; a socket may not make it.
    pub fn post_review_draft(&self, payload: PostReviewDraftPayload) -> Answer<()> {
        self.call::<calls::PostReviewDraft>(payload)
    }

    /// `PostScreenshots`. A command; a socket may not make it.
    pub fn post_screenshots(&self, payload: PostScreenshotsPayload) -> Answer<()> {
        self.call::<calls::PostScreenshots>(payload)
    }

    /// `PreferIssueCards`. A command; a socket may not make it.
    pub fn prefer_issue_cards(&self, payload: PreferIssueCardsPayload) -> Answer<()> {
        self.call::<calls::PreferIssueCards>(payload)
    }

    /// `PrepareFolder`. A command; a socket may make it.
    pub fn prepare_folder(&self, payload: PrepareFolderPayload) -> Answer<PreparedFolder> {
        self.call::<calls::PrepareFolder>(payload)
    }

    /// `PrepareWorkerSnapshot`. A call; a socket may make it.
    pub fn prepare_worker_snapshot(&self, payload: PrepareWorkerSnapshotPayload) -> Answer<WorkerSnapshot> {
        self.call::<calls::PrepareWorkerSnapshot>(payload)
    }

    /// `PublishRepository`. A command; a socket may make it.
    pub fn publish_repository(&self, payload: PublishRepositoryPayload) -> Answer<PublishedRepository> {
        self.call::<calls::PublishRepository>(payload)
    }

    /// `Push`. A command; a socket may not make it.
    pub fn push(&self, payload: PushPayload) -> Answer<()> {
        self.call::<calls::Push>(payload)
    }

    /// `PushBranch`. A command; a socket may not make it.
    pub fn push_branch(&self, payload: PushBranchPayload) -> Answer<()> {
        self.call::<calls::PushBranch>(payload)
    }

    /// `PushFromWorker`. A command; a socket may not make it.
    pub fn push_from_worker(&self, payload: PushFromWorkerPayload) -> Answer<()> {
        self.call::<calls::PushFromWorker>(payload)
    }

    /// `PushHere`. A command; a socket may not make it.
    pub fn push_here(&self, payload: PushHerePayload) -> Answer<()> {
        self.call::<calls::PushHere>(payload)
    }

    /// `PutCloudEndingAside`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn put_cloud_ending_aside(&self, payload: PutCloudEndingAsidePayload) -> Answer<()> {
        self.call::<calls::PutCloudEndingAside>(payload)
    }

    /// `ReadBackgroundOutput`. A call; a socket may make it.
    pub fn read_background_output(&self, payload: ReadBackgroundOutputPayload) -> Answer<OutputText> {
        self.call::<calls::ReadBackgroundOutput>(payload)
    }

    /// `ReadCanvasPiece`. A call; a socket may make it.
    pub fn read_canvas_piece(&self, payload: ReadCanvasPiecePayload) -> Answer<FilePiece> {
        self.call::<calls::ReadCanvasPiece>(payload)
    }

    /// `ReadCanvasText`. A call; a socket may make it.
    pub fn read_canvas_text(&self, payload: ReadCanvasTextPayload) -> Answer<CanvasText> {
        self.call::<calls::ReadCanvasText>(payload)
    }

    /// `ReadCode`. A call; a socket may make it.
    pub fn read_code(&self, payload: ReadCodePayload) -> Answer<CodeText> {
        self.call::<calls::ReadCode>(payload)
    }

    /// `ReadDocument`. A call; a socket may make it.
    pub fn read_document(&self, payload: ReadDocumentPayload) -> Answer<DocumentText> {
        self.call::<calls::ReadDocument>(payload)
    }

    /// `ReadFilePiece`. A call; a socket may make it.
    pub fn read_file_piece(&self, payload: ReadFilePiecePayload) -> Answer<FilePiece> {
        self.call::<calls::ReadFilePiece>(payload)
    }

    /// `ReadFolder`. A call; a socket may make it.
    pub fn read_folder(&self, payload: ReadFolderPayload) -> Answer<FolderReading> {
        self.call::<calls::ReadFolder>(payload)
    }

    /// `ReadHostReach`. A call; a socket may make it.
    pub fn read_host_reach(&self, payload: ReadHostReachPayload) -> Answer<HostReach> {
        self.call::<calls::ReadHostReach>(payload)
    }

    /// `ReadLaunchOutput`. A call; a socket may make it.
    pub fn read_launch_output(&self, payload: ReadLaunchOutputPayload) -> Answer<OutputText> {
        self.call::<calls::ReadLaunchOutput>(payload)
    }

    /// `ReadLaunchPreview`. A call; a socket may make it.
    pub fn read_launch_preview(&self, payload: ReadLaunchPreviewPayload) -> Answer<WorkerPreviewResponse> {
        self.call::<calls::ReadLaunchPreview>(payload)
    }

    /// `ReadLaunchPreviewSocket`. A stream; a socket may make it.
    pub fn read_launch_preview_socket(&self, payload: ReadLaunchPreviewSocketPayload) -> Subscription<WorkerPreviewSocketData> {
        self.subscribe::<calls::ReadLaunchPreviewSocket>(payload)
    }

    /// `ReadOutput`. A call; a socket may make it.
    pub fn read_output(&self, payload: ReadOutputPayload) -> Answer<OutputText> {
        self.call::<calls::ReadOutput>(payload)
    }

    /// `ReadPicture`. A call; a socket may make it.
    pub fn read_picture(&self, payload: ReadPicturePayload) -> Answer<PictureBytes> {
        self.call::<calls::ReadPicture>(payload)
    }

    /// `ReadTable`. A call; a socket may make it.
    pub fn read_table(&self, payload: ReadTablePayload) -> Answer<TablePage> {
        self.call::<calls::ReadTable>(payload)
    }

    /// `ReadWorkerFile`. A call; a socket may make it.
    pub fn read_worker_file(&self, payload: ReadWorkerFilePayload) -> Answer<WorkerFile> {
        self.call::<calls::ReadWorkerFile>(payload)
    }

    /// `ReadWorkerSnapshotChunk`. A call; a socket may make it.
    pub fn read_worker_snapshot_chunk(&self, payload: ReadWorkerSnapshotChunkPayload) -> Answer<WorkerSnapshotChunk> {
        self.call::<calls::ReadWorkerSnapshotChunk>(payload)
    }

    /// `RefreshTask`. A command; a socket may make it.
    pub fn refresh_task(&self, payload: RefreshTaskPayload) -> Answer<()> {
        self.call::<calls::RefreshTask>(payload)
    }

    /// `RegisterClientDevice`. A command; a socket may not make it.
    pub fn register_client_device(&self, payload: RegisterClientDevicePayload) -> Answer<RegisteredClient> {
        self.call::<calls::RegisterClientDevice>(payload)
    }

    /// `ReleaseWorkerSnapshot`. A call; a socket may make it.
    pub fn release_worker_snapshot(&self, payload: ReleaseWorkerSnapshotPayload) -> Answer<()> {
        self.call::<calls::ReleaseWorkerSnapshot>(payload)
    }

    /// `RemoveAccount`. A command; a socket may make it.
    pub fn remove_account(&self, payload: RemoveAccountPayload) -> Answer<()> {
        self.call::<calls::RemoveAccount>(payload)
    }

    /// `RemoveAcpConnection`. A command; a socket may make it.
    pub fn remove_acp_connection(&self, payload: RemoveAcpConnectionPayload) -> Answer<Float> {
        self.call::<calls::RemoveAcpConnection>(payload)
    }

    /// `RemoveCloudPasskey`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn remove_cloud_passkey(&self, payload: RemoveCloudPasskeyPayload) -> Answer<()> {
        self.call::<calls::RemoveCloudPasskey>(payload)
    }

    /// `RemoveCloudPicture`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn remove_cloud_picture(&self, payload: RemoveCloudPicturePayload) -> Answer<CloudPerson> {
        self.call::<calls::RemoveCloudPicture>(payload)
    }

    /// `RemovePreset`. A command; a socket may make it.
    pub fn remove_preset(&self, payload: RemovePresetPayload) -> Answer<()> {
        self.call::<calls::RemovePreset>(payload)
    }

    /// `RemoveProject`. A command; a socket may make it.
    pub fn remove_project(&self, payload: RemoveProjectPayload) -> Answer<()> {
        self.call::<calls::RemoveProject>(payload)
    }

    /// `RemoveServer`. A command; a socket may make it.
    pub fn remove_server(&self, payload: RemoveServerPayload) -> Answer<()> {
        self.call::<calls::RemoveServer>(payload)
    }

    /// `RemoveTaskFolder`. A command; a socket may make it.
    pub fn remove_task_folder(&self, payload: RemoveTaskFolderPayload) -> Answer<FoldersFreed> {
        self.call::<calls::RemoveTaskFolder>(payload)
    }

    /// `RemoveWorker`. A command; a socket may make it; only the person's own clients may.
    pub fn remove_worker(&self, payload: RemoveWorkerPayload) -> Answer<()> {
        self.call::<calls::RemoveWorker>(payload)
    }

    /// `RenameAccount`. A command; a socket may make it.
    pub fn rename_account(&self, payload: RenameAccountPayload) -> Answer<()> {
        self.call::<calls::RenameAccount>(payload)
    }

    /// `RenameProject`. A command; a socket may make it.
    pub fn rename_project(&self, payload: RenameProjectPayload) -> Answer<()> {
        self.call::<calls::RenameProject>(payload)
    }

    /// `RenameTask`. A command; a socket may make it.
    pub fn rename_task(&self, payload: RenameTaskPayload) -> Answer<()> {
        self.call::<calls::RenameTask>(payload)
    }

    /// `ReopenTask`. A command; a socket may make it.
    pub fn reopen_task(&self, payload: ReopenTaskPayload) -> Answer<()> {
        self.call::<calls::ReopenTask>(payload)
    }

    /// `ReplacePullRequest`. A command; a socket may not make it.
    pub fn replace_pull_request(&self, payload: ReplacePullRequestPayload) -> Answer<()> {
        self.call::<calls::ReplacePullRequest>(payload)
    }

    /// `ReportUnreached`. A command; a socket may make it.
    pub fn report_unreached(&self, payload: ReportUnreachedPayload) -> Answer<()> {
        self.call::<calls::ReportUnreached>(payload)
    }

    /// `ResetPreset`. A command; a socket may make it.
    pub fn reset_preset(&self, payload: ResetPresetPayload) -> Answer<()> {
        self.call::<calls::ResetPreset>(payload)
    }

    /// `ResizeTerminal`. A call; a socket may make it.
    pub fn resize_terminal(&self, payload: ResizeTerminalPayload) -> Answer<()> {
        self.call::<calls::ResizeTerminal>(payload)
    }

    /// `ResolveConflictsNow`. A command; a socket may not make it.
    pub fn resolve_conflicts_now(&self, payload: ResolveConflictsNowPayload) -> Answer<()> {
        self.call::<calls::ResolveConflictsNow>(payload)
    }

    /// `ResumeTask`. A command; a socket may make it.
    pub fn resume_task(&self, payload: ResumeTaskPayload) -> Answer<()> {
        self.call::<calls::ResumeTask>(payload)
    }

    /// `RevokeApprover`. A command; a socket may make it; only the person's own clients may.
    pub fn revoke_approver(&self, payload: RevokeApproverPayload) -> Answer<()> {
        self.call::<calls::RevokeApprover>(payload)
    }

    /// `RevokeClientDevice`. A command; a socket may not make it.
    pub fn revoke_client_device(&self, payload: RevokeClientDevicePayload) -> Answer<()> {
        self.call::<calls::RevokeClientDevice>(payload)
    }

    /// `RevokeConnectionDevice`. A command; a socket may make it; only the person's own clients may.
    pub fn revoke_connection_device(&self, payload: RevokeConnectionDevicePayload) -> Answer<()> {
        self.call::<calls::RevokeConnectionDevice>(payload)
    }

    /// `RevokeOwnApprover`. A command; a socket may make it.
    pub fn revoke_own_approver(&self, payload: RevokeOwnApproverPayload) -> Answer<()> {
        self.call::<calls::RevokeOwnApprover>(payload)
    }

    /// `RollBackSkill`. A command; a socket may make it.
    pub fn roll_back_skill(&self, payload: RollBackSkillPayload) -> Answer<InstalledSkill> {
        self.call::<calls::RollBackSkill>(payload)
    }

    /// `RouteShip`. A command; a socket may not make it.
    pub fn route_ship(&self, payload: RouteShipPayload) -> Answer<()> {
        self.call::<calls::RouteShip>(payload)
    }

    /// `RunAutomationNow`. A command; a socket may not make it.
    pub fn run_automation_now(&self, payload: RunAutomationNowPayload) -> Answer<()> {
        self.call::<calls::RunAutomationNow>(payload)
    }

    /// `RunIt`. A command; a socket may not make it.
    pub fn run_it(&self, payload: RunItPayload) -> Answer<RunItSuccess> {
        self.call::<calls::RunIt>(payload)
    }

    /// `RunProject`. A command; a socket may make it.
    pub fn run_project(&self, payload: RunProjectPayload) -> Answer<Launch> {
        self.call::<calls::RunProject>(payload)
    }

    /// `SaveAcpConnection`. A command; a socket may make it.
    pub fn save_acp_connection(&self, payload: SaveAcpConnectionPayload) -> Answer<Float> {
        self.call::<calls::SaveAcpConnection>(payload)
    }

    /// `SaveCanvas`. A command; a socket may not make it.
    pub fn save_canvas(&self, payload: SaveCanvasPayload) -> Answer<()> {
        self.call::<calls::SaveCanvas>(payload)
    }

    /// `SavePreset`. A command; a socket may make it.
    pub fn save_preset(&self, payload: SavePresetPayload) -> Answer<SavePresetSuccess> {
        self.call::<calls::SavePreset>(payload)
    }

    /// `SayPresence`. A call; a socket may make it.
    pub fn say_presence(&self, payload: SayPresencePayload) -> Answer<()> {
        self.call::<calls::SayPresence>(payload)
    }

    /// `ScheduleCloudDeletion`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn schedule_cloud_deletion(&self, payload: ScheduleCloudDeletionPayload) -> Answer<ScheduleCloudDeletionSuccess> {
        self.call::<calls::ScheduleCloudDeletion>(payload)
    }

    /// `SearchTasks`. A call; a socket may make it.
    pub fn search_tasks(&self, payload: SearchTasksPayload) -> Answer<FoundTasks> {
        self.call::<calls::SearchTasks>(payload)
    }

    /// `SeeCanvas`. A command; a socket may make it.
    pub fn see_canvas(&self, payload: SeeCanvasPayload) -> Answer<()> {
        self.call::<calls::SeeCanvas>(payload)
    }

    /// `SeeTask`. A command; a socket may make it.
    pub fn see_task(&self, payload: SeeTaskPayload) -> Answer<()> {
        self.call::<calls::SeeTask>(payload)
    }

    /// `Send`. A command; a socket may make it.
    pub fn send(&self, payload: SendPayload) -> Answer<()> {
        self.call::<calls::Send>(payload)
    }

    /// `SetAgent`. A command; a socket may make it.
    pub fn set_agent(&self, payload: SetAgentPayload) -> Answer<()> {
        self.call::<calls::SetAgent>(payload)
    }

    /// `SetAgentOff`. A command; a socket may make it.
    pub fn set_agent_off(&self, payload: SetAgentOffPayload) -> Answer<()> {
        self.call::<calls::SetAgentOff>(payload)
    }

    /// `SetAgentsAtOnce`. A command; a socket may make it.
    pub fn set_agents_at_once(&self, payload: SetAgentsAtOncePayload) -> Answer<()> {
        self.call::<calls::SetAgentsAtOnce>(payload)
    }

    /// `SetArtifactsHome`. A command; a socket may make it.
    pub fn set_artifacts_home(&self, payload: SetArtifactsHomePayload) -> Answer<()> {
        self.call::<calls::SetArtifactsHome>(payload)
    }

    /// `SetAutomationPostsReviews`. A command; a socket may not make it.
    pub fn set_automation_posts_reviews(&self, payload: SetAutomationPostsReviewsPayload) -> Answer<()> {
        self.call::<calls::SetAutomationPostsReviews>(payload)
    }

    /// `SetAutomationsPaused`. A command; a socket may make it.
    pub fn set_automations_paused(&self, payload: SetAutomationsPausedPayload) -> Answer<()> {
        self.call::<calls::SetAutomationsPaused>(payload)
    }

    /// `SetCloudPicture`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn set_cloud_picture(&self, payload: SetCloudPicturePayload) -> Answer<CloudPerson> {
        self.call::<calls::SetCloudPicture>(payload)
    }

    /// `SetCoAuthor`. A command; a socket may make it.
    pub fn set_co_author(&self, payload: SetCoAuthorPayload) -> Answer<()> {
        self.call::<calls::SetCoAuthor>(payload)
    }

    /// `SetDefaultEffort`. A command; a socket may make it.
    pub fn set_default_effort(&self, payload: SetDefaultEffortPayload) -> Answer<()> {
        self.call::<calls::SetDefaultEffort>(payload)
    }

    /// `SetEffort`. A command; a socket may make it.
    pub fn set_effort(&self, payload: SetEffortPayload) -> Answer<()> {
        self.call::<calls::SetEffort>(payload)
    }

    /// `SetFolderWait`. A command; a socket may make it.
    pub fn set_folder_wait(&self, payload: SetFolderWaitPayload) -> Answer<()> {
        self.call::<calls::SetFolderWait>(payload)
    }

    /// `SetInstructions`. A command; a socket may not make it.
    pub fn set_instructions(&self, payload: SetInstructionsPayload) -> Answer<()> {
        self.call::<calls::SetInstructions>(payload)
    }

    /// `SetModel`. A command; a socket may make it.
    pub fn set_model(&self, payload: SetModelPayload) -> Answer<()> {
        self.call::<calls::SetModel>(payload)
    }

    /// `SetModelBlocked`. A command; a socket may make it.
    pub fn set_model_blocked(&self, payload: SetModelBlockedPayload) -> Answer<()> {
        self.call::<calls::SetModelBlocked>(payload)
    }

    /// `SetNewProjectDefaults`. A command; a socket may make it.
    pub fn set_new_project_defaults(&self, payload: SetNewProjectDefaultsPayload) -> Answer<()> {
        self.call::<calls::SetNewProjectDefaults>(payload)
    }

    /// `SetPhoneAccess`. A command; a socket may make it; only the person's own clients may.
    pub fn set_phone_access(&self, payload: SetPhoneAccessPayload) -> Answer<PhoneAccess> {
        self.call::<calls::SetPhoneAccess>(payload)
    }

    /// `SetPlansAndReviews`. A command; a socket may make it.
    pub fn set_plans_and_reviews(&self, payload: SetPlansAndReviewsPayload) -> Answer<()> {
        self.call::<calls::SetPlansAndReviews>(payload)
    }

    /// `SetPostTeamReviews`. A command; a socket may not make it.
    pub fn set_post_team_reviews(&self, payload: SetPostTeamReviewsPayload) -> Answer<()> {
        self.call::<calls::SetPostTeamReviews>(payload)
    }

    /// `SetProjectAccounts`. A command; a socket may make it.
    pub fn set_project_accounts(&self, payload: SetProjectAccountsPayload) -> Answer<()> {
        self.call::<calls::SetProjectAccounts>(payload)
    }

    /// `SetProjectInk`. A command; a socket may make it.
    pub fn set_project_ink(&self, payload: SetProjectInkPayload) -> Answer<()> {
        self.call::<calls::SetProjectInk>(payload)
    }

    /// `SetProjectRules`. A command; a socket may make it.
    pub fn set_project_rules(&self, payload: SetProjectRulesPayload) -> Answer<ProjectRulesView> {
        self.call::<calls::SetProjectRules>(payload)
    }

    /// `SetProjectTracker`. A command; a socket may make it.
    pub fn set_project_tracker(&self, payload: SetProjectTrackerPayload) -> Answer<()> {
        self.call::<calls::SetProjectTracker>(payload)
    }

    /// `SetRelayReach`. A command; a socket may make it; only the person's own clients may.
    pub fn set_relay_reach(&self, payload: SetRelayReachPayload) -> Answer<RelayReach> {
        self.call::<calls::SetRelayReach>(payload)
    }

    /// `SetRepository`. A command; a socket may make it.
    pub fn set_repository(&self, payload: SetRepositoryPayload) -> Answer<()> {
        self.call::<calls::SetRepository>(payload)
    }

    /// `SetReviewAfterMerge`. A command; a socket may not make it.
    pub fn set_review_after_merge(&self, payload: SetReviewAfterMergePayload) -> Answer<()> {
        self.call::<calls::SetReviewAfterMerge>(payload)
    }

    /// `SetReviewSeal`. A command; a socket may make it.
    pub fn set_review_seal(&self, payload: SetReviewSealPayload) -> Answer<()> {
        self.call::<calls::SetReviewSeal>(payload)
    }

    /// `SetReviewSealStyle`. A command; a socket may make it.
    pub fn set_review_seal_style(&self, payload: SetReviewSealStylePayload) -> Answer<()> {
        self.call::<calls::SetReviewSealStyle>(payload)
    }

    /// `SetRunOutside`. A command; a socket may make it.
    pub fn set_run_outside(&self, payload: SetRunOutsidePayload) -> Answer<()> {
        self.call::<calls::SetRunOutside>(payload)
    }

    /// `SetSendMidTurn`. A command; a socket may make it.
    pub fn set_send_mid_turn(&self, payload: SetSendMidTurnPayload) -> Answer<()> {
        self.call::<calls::SetSendMidTurn>(payload)
    }

    /// `SetShipRoute`. A command; a socket may make it.
    pub fn set_ship_route(&self, payload: SetShipRoutePayload) -> Answer<()> {
        self.call::<calls::SetShipRoute>(payload)
    }

    /// `SetTaskAllowEverything`. A command; a socket may not make it.
    pub fn set_task_allow_everything(&self, payload: SetTaskAllowEverythingPayload) -> Answer<()> {
        self.call::<calls::SetTaskAllowEverything>(payload)
    }

    /// `SetTaskIssuePart`. A command; a socket may not make it.
    pub fn set_task_issue_part(&self, payload: SetTaskIssuePartPayload) -> Answer<()> {
        self.call::<calls::SetTaskIssuePart>(payload)
    }

    /// `SetTaskResolveConflicts`. A command; a socket may not make it.
    pub fn set_task_resolve_conflicts(&self, payload: SetTaskResolveConflictsPayload) -> Answer<()> {
        self.call::<calls::SetTaskResolveConflicts>(payload)
    }

    /// `SetThreadGoal`. A command; a socket may make it.
    pub fn set_thread_goal(&self, payload: SetThreadGoalPayload) -> Answer<Option<ThreadGoal>> {
        self.call::<calls::SetThreadGoal>(payload)
    }

    /// `SetToolInProject`. A command; a socket may make it.
    pub fn set_tool_in_project(&self, payload: SetToolInProjectPayload) -> Answer<()> {
        self.call::<calls::SetToolInProject>(payload)
    }

    /// `SetToolKeptOut`. A command; a socket may make it.
    pub fn set_tool_kept_out(&self, payload: SetToolKeptOutPayload) -> Answer<()> {
        self.call::<calls::SetToolKeptOut>(payload)
    }

    /// `SetToolRoles`. A command; a socket may make it.
    pub fn set_tool_roles(&self, payload: SetToolRolesPayload) -> Answer<()> {
        self.call::<calls::SetToolRoles>(payload)
    }

    /// `SetToolSync`. A command; a socket may make it.
    pub fn set_tool_sync(&self, payload: SetToolSyncPayload) -> Answer<()> {
        self.call::<calls::SetToolSync>(payload)
    }

    /// `SetUsageLimit`. A command; a socket may make it.
    pub fn set_usage_limit(&self, payload: SetUsageLimitPayload) -> Answer<()> {
        self.call::<calls::SetUsageLimit>(payload)
    }

    /// `SetWorkerAgentsAtOnce`. A command; a socket may make it; only the person's own clients may.
    pub fn set_worker_agents_at_once(&self, payload: SetWorkerAgentsAtOncePayload) -> Answer<()> {
        self.call::<calls::SetWorkerAgentsAtOnce>(payload)
    }

    /// `SetWorkerProjects`. A command; a socket may make it; only the person's own clients may.
    pub fn set_worker_projects(&self, payload: SetWorkerProjectsPayload) -> Answer<()> {
        self.call::<calls::SetWorkerProjects>(payload)
    }

    /// `SettledWithOnePress`. A command; a socket may make it.
    pub fn settled_with_one_press(&self, payload: SettledWithOnePressPayload) -> Answer<()> {
        self.call::<calls::SettledWithOnePress>(payload)
    }

    /// `ShapeTask`. A command; a socket may make it.
    pub fn shape_task(&self, payload: ShapeTaskPayload) -> Answer<()> {
        self.call::<calls::ShapeTask>(payload)
    }

    /// `ShelveTask`. A command; a socket may make it.
    pub fn shelve_task(&self, payload: ShelveTaskPayload) -> Answer<()> {
        self.call::<calls::ShelveTask>(payload)
    }

    /// `Ship`. A command; a socket may not make it.
    pub fn ship(&self, payload: ShipPayload) -> Answer<()> {
        self.call::<calls::Ship>(payload)
    }

    /// `ShowEarlier`. A command; a socket may make it.
    pub fn show_earlier(&self, payload: ShowEarlierPayload) -> Answer<()> {
        self.call::<calls::ShowEarlier>(payload)
    }

    /// `SignInAccount`. A command; a socket may make it.
    pub fn sign_in_account(&self, payload: SignInAccountPayload) -> Answer<SignInAccountSuccess> {
        self.call::<calls::SignInAccount>(payload)
    }

    /// `SignInToolServer`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn sign_in_tool_server(&self, payload: SignInToolServerPayload) -> Answer<()> {
        self.call::<calls::SignInToolServer>(payload)
    }

    /// `SignOutAccount`. A command; a socket may make it.
    pub fn sign_out_account(&self, payload: SignOutAccountPayload) -> Answer<()> {
        self.call::<calls::SignOutAccount>(payload)
    }

    /// `SignOutOfCloud`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn sign_out_of_cloud(&self, payload: SignOutOfCloudPayload) -> Answer<()> {
        self.call::<calls::SignOutOfCloud>(payload)
    }

    /// `SkipReview`. A command; a socket may not make it.
    pub fn skip_review(&self, payload: SkipReviewPayload) -> Answer<()> {
        self.call::<calls::SkipReview>(payload)
    }

    /// `StageSkill`. A call; a socket may make it.
    pub fn stage_skill(&self, payload: StageSkillPayload) -> Answer<SkillReviewCard> {
        self.call::<calls::StageSkill>(payload)
    }

    /// `StartAccountSignIn`. A command; a socket may make it.
    pub fn start_account_sign_in(&self, payload: StartAccountSignInPayload) -> Answer<StartAccountSignInSuccess> {
        self.call::<calls::StartAccountSignIn>(payload)
    }

    /// `StartAnyway`. A command; a socket may make it.
    pub fn start_anyway(&self, payload: StartAnywayPayload) -> Answer<bool> {
        self.call::<calls::StartAnyway>(payload)
    }

    /// `StartCloudSignIn`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn start_cloud_sign_in(&self, payload: StartCloudSignInPayload) -> Answer<StartCloudSignInSuccess> {
        self.call::<calls::StartCloudSignIn>(payload)
    }

    /// `StartPlan`. A command; a socket may make it.
    pub fn start_plan(&self, payload: StartPlanPayload) -> Answer<()> {
        self.call::<calls::StartPlan>(payload)
    }

    /// `StartSession`. A command; a socket may make it.
    pub fn start_session(&self, payload: StartSessionPayload) -> Answer<String> {
        self.call::<calls::StartSession>(payload)
    }

    /// `StartSignIn`. A command; a socket may make it.
    pub fn start_sign_in(&self, payload: StartSignInPayload) -> Answer<SignInStart> {
        self.call::<calls::StartSignIn>(payload)
    }

    /// `StartTask`. A command; a socket may make it.
    pub fn start_task(&self, payload: StartTaskPayload) -> Answer<TaskSummary> {
        self.call::<calls::StartTask>(payload)
    }

    /// `Status`. A call; a socket may make it.
    pub fn status(&self, payload: StatusPayload) -> Answer<Status> {
        self.call::<calls::Status>(payload)
    }

    /// `StopBackground`. A command; a socket may make it.
    pub fn stop_background(&self, payload: StopBackgroundPayload) -> Answer<()> {
        self.call::<calls::StopBackground>(payload)
    }

    /// `StopHelper`. A command; a socket may make it.
    pub fn stop_helper(&self, payload: StopHelperPayload) -> Answer<()> {
        self.call::<calls::StopHelper>(payload)
    }

    /// `StopLaunch`. A command; a socket may make it.
    pub fn stop_launch(&self, payload: StopLaunchPayload) -> Answer<()> {
        self.call::<calls::StopLaunch>(payload)
    }

    /// `StopListening`. A command; a socket may make it.
    pub fn stop_listening(&self, payload: StopListeningPayload) -> Answer<()> {
        self.call::<calls::StopListening>(payload)
    }

    /// `StopRunning`. A command; a socket may make it.
    pub fn stop_running(&self, payload: StopRunningPayload) -> Answer<String> {
        self.call::<calls::StopRunning>(payload)
    }

    /// `StopSavingCanvas`. A command; a socket may not make it.
    pub fn stop_saving_canvas(&self, payload: StopSavingCanvasPayload) -> Answer<()> {
        self.call::<calls::StopSavingCanvas>(payload)
    }

    /// `StopSession`. A command; a socket may make it.
    pub fn stop_session(&self, payload: StopSessionPayload) -> Answer<()> {
        self.call::<calls::StopSession>(payload)
    }

    /// `StopTask`. A command; a socket may make it.
    pub fn stop_task(&self, payload: StopTaskPayload) -> Answer<()> {
        self.call::<calls::StopTask>(payload)
    }

    /// `StopWaiting`. A command; a socket may make it.
    pub fn stop_waiting(&self, payload: StopWaitingPayload) -> Answer<()> {
        self.call::<calls::StopWaiting>(payload)
    }

    /// `SwitchAgent`. A command; a socket may make it.
    pub fn switch_agent(&self, payload: SwitchAgentPayload) -> Answer<String> {
        self.call::<calls::SwitchAgent>(payload)
    }

    /// `TakeBack`. A command; a socket may make it.
    pub fn take_back(&self, payload: TakeBackPayload) -> Answer<()> {
        self.call::<calls::TakeBack>(payload)
    }

    /// `TrustBot`. A command; a socket may not make it.
    pub fn trust_bot(&self, payload: TrustBotPayload) -> Answer<()> {
        self.call::<calls::TrustBot>(payload)
    }

    /// `TryAgain`. A command; a socket may make it.
    pub fn try_again(&self, payload: TryAgainPayload) -> Answer<()> {
        self.call::<calls::TryAgain>(payload)
    }

    /// `TunePreset`. A command; a socket may make it.
    pub fn tune_preset(&self, payload: TunePresetPayload) -> Answer<()> {
        self.call::<calls::TunePreset>(payload)
    }

    /// `TurnOnAutomation`. A command; a socket may not make it.
    pub fn turn_on_automation(&self, payload: TurnOnAutomationPayload) -> Answer<()> {
        self.call::<calls::TurnOnAutomation>(payload)
    }

    /// `UndoAutomationChange`. A command; a socket may not make it.
    pub fn undo_automation_change(&self, payload: UndoAutomationChangePayload) -> Answer<()> {
        self.call::<calls::UndoAutomationChange>(payload)
    }

    /// `UndoClearView`. A command; a socket may make it.
    pub fn undo_clear_view(&self, payload: UndoClearViewPayload) -> Answer<()> {
        self.call::<calls::UndoClearView>(payload)
    }

    /// `UndoSettingChange`. A command; a socket may not make it.
    pub fn undo_setting_change(&self, payload: UndoSettingChangePayload) -> Answer<()> {
        self.call::<calls::UndoSettingChange>(payload)
    }

    /// `UndoTheModelMove`. A command; a socket may make it.
    pub fn undo_the_model_move(&self, payload: UndoTheModelMovePayload) -> Answer<()> {
        self.call::<calls::UndoTheModelMove>(payload)
    }

    /// `UndoToolSync`. A command; a socket may make it.
    pub fn undo_tool_sync(&self, payload: UndoToolSyncPayload) -> Answer<()> {
        self.call::<calls::UndoToolSync>(payload)
    }

    /// `UndoTurn`. A command; a socket may not make it.
    pub fn undo_turn(&self, payload: UndoTurnPayload) -> Answer<UndoTurnResult> {
        self.call::<calls::UndoTurn>(payload)
    }

    /// `UninstallSkill`. A command; a socket may make it.
    pub fn uninstall_skill(&self, payload: UninstallSkillPayload) -> Answer<()> {
        self.call::<calls::UninstallSkill>(payload)
    }

    /// `UnlinkCloudProvider`. A command; a socket may not make it; only a window on the workspace's own computer may.
    pub fn unlink_cloud_provider(&self, payload: UnlinkCloudProviderPayload) -> Answer<()> {
        self.call::<calls::UnlinkCloudProvider>(payload)
    }

    /// `UpdateWorker`. A command; a socket may make it.
    pub fn update_worker(&self, payload: UpdateWorkerPayload) -> Answer<()> {
        self.call::<calls::UpdateWorker>(payload)
    }

    /// `Watch`. A stream; a socket may make it.
    pub fn watch(&self, payload: WatchPayload) -> Subscription<HeardEvent> {
        self.subscribe::<calls::Watch>(payload)
    }

    /// `WatchAttention`. A stream; a socket may make it.
    pub fn watch_attention(&self) -> Subscription<HeardAttention> {
        self.subscribe::<calls::WatchAttention>(NoPayload)
    }

    /// `WatchFrom`. A stream; a socket may make it.
    pub fn watch_from(&self, payload: WatchFromPayload) -> Subscription<HeardEvent> {
        self.subscribe::<calls::WatchFrom>(payload)
    }

    /// `WatchLive`. A stream; a socket may make it.
    pub fn watch_live(&self, payload: WatchLivePayload) -> Subscription<HeardLiveLaneEvent> {
        self.subscribe::<calls::WatchLive>(payload)
    }

    /// `WorkToward`. A command; a socket may not make it.
    pub fn work_toward(&self, payload: WorkTowardPayload) -> Answer<Vec<String>> {
        self.call::<calls::WorkToward>(payload)
    }

    /// `WriteLaunchPreviewSocket`. A call; a socket may make it.
    pub fn write_launch_preview_socket(&self, payload: WriteLaunchPreviewSocketPayload) -> Answer<()> {
        self.call::<calls::WriteLaunchPreviewSocket>(payload)
    }

    /// `WriteTerminal`. A call; a socket may make it.
    pub fn write_terminal(&self, payload: WriteTerminalPayload) -> Answer<()> {
        self.call::<calls::WriteTerminal>(payload)
    }
}
