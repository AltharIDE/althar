//! What each call of the workspace's API needs, by its name: the TypeScript's table
//! (packages/runtime/src/policy/permissions/callAccess.ts), whose every row the vectors hold this to.

use althar_access::Permission;

use super::CallAccess::{self, Open, Organization, Personal, Project, Visible};
use super::Locator;

/// What a call needs; none for a name the API doesn't have.
#[rustfmt::skip]
pub(super) fn access_of(call: &str) -> Option<CallAccess> {
    Some(match call {
        "Status" | "GetConnectionInfo" | "GetMachine" | "ListEditors" | "GetLoad" | "GetModels" | "GetSettings"
            | "GetAgentCatalog" | "ListSkills" | "ListConnections" | "GetConnectGuide" | "LeftHome" | "SayPresence"
            | "ReportUnreached" | "BeginApproval" | "EnrollApprover" | "GetOwnApprover" | "GetOwnApproverEnrollment"
            | "RevokeOwnApprover" => Open,
        "ListProjects" | "FindProjects" | "GetHome" | "Watch" | "WatchFrom" | "WatchLive" | "GetCollections"
            | "WatchAttention" | "GetSearchDocuments" => Visible,
        "IssueDevicePairing" | "CreatePairingCode" | "GetPairingStatus" | "GetPhoneAccess" | "SetPhoneAccess"
            | "GetRelayReach" | "SetRelayReach" | "NewRelayKey" | "RevokeConnectionDevice" | "ListClientDevices"
            | "RegisterClientDevice" | "RevokeClientDevice" | "CreateApproverEnrollment" | "ConfirmApprover"
            | "RevokeApprover" | "ListApprovers" | "ReadFolder" | "ListContainers" | "SetAgentsAtOnce"
            | "SetFolderWait" | "SetPlansAndReviews" | "SetNewProjectDefaults" | "SetAutomationsPaused"
            | "GetTaskFolders" | "GetStorageSize" | "CleanUpFolders" | "GetMissedReports" | "InstallAgent"
            | "SaveAcpConnection" | "CheckAcpConnection" | "RemoveAcpConnection" | "FindSkills" | "StageSkill"
            | "ApproveSkill" | "CheckSkillUpdates" | "RollBackSkill" | "UninstallSkill" => Organization(Permission::HomesManage),
        "GetPlaces" | "GetWorkers" | "AddWorker" | "RemoveWorker" | "CreateWorkerCode" | "SetWorkerProjects"
            | "SetWorkerAgentsAtOnce" | "UpdateWorker" | "CancelWorkerUpdate" => Organization(Permission::PoolsManage),
        "StartSignIn" | "GetSignIn" | "CancelSignIn" | "ConnectToken" | "FindServer" | "ConnectCli"
            | "CheckConnection" | "Disconnect" => Organization(Permission::IntegrationsManage),
        "OpenProject" | "FindWorkspaceFolders" | "GrantWorkspaceFolder" | "PlaceRepository" | "MakeRepository"
            | "PrepareFolder" | "CloneRepository" | "PublishRepository" | "ListHostRepositories"
            | "ListRepositoryOwners" | "ReadHostReach" => Organization(Permission::ProjectsCreate),
        "AddAccount" | "RenameAccount" | "RemoveAccount" | "SignOutAccount" | "OrderAccounts" | "FindAccounts"
            | "SignInAccount" | "StartAccountSignIn" | "GetAccountSignIn" | "PasteAccountSignInCode"
            | "CancelAccountSignIn" | "GetCloudAccount" | "StartCloudSignIn" | "GetCloudSignIn"
            | "CancelCloudSignIn" | "SignOutOfCloud" | "PutCloudEndingAside" | "ChangeCloudProfile"
            | "SetCloudPicture" | "RemoveCloudPicture" | "GetCloudSignInWays" | "RemoveCloudPasskey"
            | "UnlinkCloudProvider" | "GetCloudPlaces" | "EndCloudPlace" | "ConfirmCloudIdentity"
            | "ScheduleCloudDeletion" | "CancelCloudDeletion" | "DismissSignInEnding" | "GetPlanUsage"
            | "SetDefaultEffort" | "SetModelBlocked" | "SetAgentOff" | "GetServerDetail" | "CheckServers"
            | "CheckSetup" | "AddServer" | "RemoveServer" | "SetToolSync" | "SetToolKeptOut" | "PickToolWay"
            | "UndoToolSync" | "SignInToolServer" | "SetCoAuthor" | "SetPostTeamReviews" | "SetRunOutside"
            | "SetSendMidTurn" | "SetShipRoute" | "SetReviewSeal" | "SetReviewSealStyle" | "RemovePreset"
            | "EditPreset" | "TunePreset" | "ResetPreset" | "SavePreset" | "DeclinePresetOffer" => Personal,
        "GetInstructions" | "GetProjectTracker" | "GetProjectRules" | "GetProjectPulse" | "GetSettingChanges"
            | "GetVocabulary" | "GetModelRooms" | "ListPresets" | "GetAgentTools" | "GetProjectNotes" | "ListIssues"
            | "GetRepositories" | "ListRepositoryFolders" | "GetRepositoryScripts" | "GetBoard" | "GetOlderSettled"
            | "ListTasks" | "SearchTasks" | "ListProjectWorkers" | "ListCanvases" | "ListArtifactsDrawing"
            | "GetArtifactsPlace" | "ReadWorkerFile" | "GetAutomations" | "GetPins" => Project(Permission::ProjectView, Locator::Project),
        "SetInstructions" | "EditProjectNote" | "DropProjectNote" => Project(Permission::NotesManage, Locator::Project),
        "RenameProject" | "SetProjectInk" | "SetProjectTracker" | "SetArtifactsHome" | "SetProjectAccounts"
            | "SetUsageLimit" | "LineOldestFirst" | "KeepRunnable" | "DropRunnable" | "OrderRunnables" => Project(Permission::ProjectManage, Locator::Project),
        "RemoveProject" => Project(Permission::ProjectDelete, Locator::Project),
        "SetProjectRules" => Project(Permission::RulesLoosen, Locator::Project),
        "SetToolRoles" | "SetToolInProject" => Project(Permission::ToolsManage, Locator::Project),
        "AddRepositories" | "LeaveOutRepository" | "SetRepository" | "AddParentRemote" | "LookElsewhere" => Project(Permission::RepositoriesManage, Locator::Project),
        "CreateBranch" | "LookForConflicts" => Project(Permission::ChangesShip, Locator::Project),
        "GetCoordinator" => Project(Permission::CoordinatorTalk, Locator::Project),
        "CreateTask" | "StartTask" | "BringIn" => Project(Permission::TasksRun, Locator::Project),
        "PrepareWorkerSnapshot" => Project(Permission::WorkDownload, Locator::Project),
        "ReadWorkerSnapshotChunk" | "ReleaseWorkerSnapshot" => Project(Permission::WorkDownload, Locator::WorkerSnapshot),
        "MakeAutomation" => Project(Permission::AutomationsManage, Locator::Project),
        "GetAutomation" => Project(Permission::ProjectView, Locator::Automation),
        "ChangeAutomation" | "TurnOnAutomation" | "PauseAutomation" | "DeleteAutomation"
            | "SetAutomationPostsReviews" => Project(Permission::AutomationsManage, Locator::Automation),
        "RunAutomationNow" => Project(Permission::AutomationsRun, Locator::Automation),
        "UndoAutomationChange" => Project(Permission::AutomationsManage, Locator::Item),
        "RunProject" | "GetRunnableRefs" | "ListLaunches" | "ListTerminals" | "ReadLaunchPreview"
            | "OpenLaunchPreviewSocket" => Project(Permission::RunsUse, Locator::Project),
        "OpenTerminal" => Project(Permission::TerminalsUse, Locator::Project),
        "AttachTerminal" | "WriteTerminal" | "ResizeTerminal" | "CloseTerminal" => Project(Permission::TerminalsUse, Locator::Terminal),
        "StopLaunch" | "ClearLaunch" | "ReadLaunchOutput" => Project(Permission::RunsUse, Locator::Launch),
        "ReadLaunchPreviewSocket" | "WriteLaunchPreviewSocket" | "CloseLaunchPreviewSocket" => Project(Permission::RunsUse, Locator::PreviewSocket),
        "RunIt" | "StopRunning" => Project(Permission::RunsUse, Locator::Task),
        "StartPlan" | "PlacePlan" => Project(Permission::TasksRun, Locator::Plan),
        "HoldPlan" | "ChangePlan" | "ApplyPreset" => Project(Permission::CoordinatorTalk, Locator::Plan),
        "SeeTask" | "GetFileDiff" | "GetTaskFindings" | "GetLineComments" | "RefreshTask" | "OpenInEditor"
            | "PlaceInTask" | "PinTask" => Project(Permission::ProjectView, Locator::Task),
        "GetThread" | "GetThreadItem" | "GetThreadItems" | "GetSearchFiles" | "ReadOutput" | "ReadBackgroundOutput"
            | "ReadDocument" | "ReadTable" | "CountTableRows" | "FindCode" | "ReadCode" | "OpenCode" | "PlaceOfCode"
            | "ShowEarlier" | "ReadFilePiece" | "ListAgentCommands" => Project(Permission::ProjectView, Locator::Thread),
        "GetCanvas" | "ReadCanvasPiece" | "ReadCanvasText" | "SeeCanvas" => Project(Permission::ProjectView, Locator::Canvas),
        "ReadPicture" => Project(Permission::ProjectView, Locator::Picture),
        "Send" | "StartSession" | "SwitchAgent" | "SetModel" | "SetEffort" | "SetAgent" | "SetThreadGoal"
            | "Interrupt" | "TryAgain" | "CompactContext" | "ClearView" | "UndoClearView" | "ForgetConversation"
            | "StopSession" | "StopBackground" | "ClearBackground" => Project(Permission::TasksSteer, Locator::Thread),
        "HoldDraft" | "PreferIssueCards" => Project(Permission::CoordinatorTalk, Locator::Thread),
        "TakeBack" | "UndoTurn" | "KeepTheModel" | "UndoTheModelMove" => Project(Permission::TasksSteer, Locator::Item),
        "StopWaiting" | "ChangeTeam" | "MakeItAFullTask" | "RemoveTaskFolder" | "MoveInLine" | "StartAnyway"
            | "StopTask" | "SetTaskResolveConflicts" | "ResolveConflictsNow" | "ResumeTask" | "LeaveOutCommits"
            | "AbandonTask" | "MarkTaskDone" | "KeepTaskForLater" | "RenameTask" | "ReopenTask" | "HandOverHeld"
            | "MoveTask" | "MoveTaskTo" | "DropMove" | "JoinChanges" | "DropChange" | "StopHelper" | "ShelveTask"
            | "WorkToward" | "SkipReview" | "ShapeTask" | "DeclineReview" | "SetReviewAfterMerge" | "FixAfterMerge"
            | "LeaveAfterMerge" | "StopListening" => Project(Permission::TasksSteer, Locator::Task),
        "AttachPullRequest" => Project(Permission::TasksRun, Locator::Task),
        "SetTaskIssuePart" => Project(Permission::IssuesManage, Locator::Task),
        "AnswerTaskAsk" => Project(Permission::AsksAnswer, Locator::Item),
        "Answer" | "AnswerStuck" | "AnswerQuestion" | "AnswerCheckout" => Project(Permission::AsksAnswer, Locator::Attention),
        "SettledWithOnePress" => Project(Permission::AsksAnswer, Locator::Task),
        "FixWithCoordinator" => Project(Permission::CoordinatorTalk, Locator::Attention),
        "SetTaskAllowEverything" | "TrustBot" => Project(Permission::RulesLoosen, Locator::Task),
        "AnswerSettingChange" | "UndoSettingChange" => Project(Permission::RulesLoosen, Locator::Item),
        "Ship" | "RouteShip" | "OpenChange" | "MarkReady" | "PostScreenshots" | "Push" | "PushBranch" | "PushHere"
            | "PushFromWorker" | "ReplacePullRequest" | "ClosePullRequest" => Project(Permission::ChangesShip, Locator::Task),
        "Merge" | "MergeHere" | "MergeWhenGreen" | "LeaveMergeLine" | "MergeNote" => Project(Permission::ChangesMerge, Locator::Task),
        "SaveCanvas" | "StopSavingCanvas" => Project(Permission::ChangesShip, Locator::Canvas),
        "DeleteCanvas" => Project(Permission::ProjectManage, Locator::Canvas),
        "ChangeIssueDraft" | "FileIssueDraft" | "DiscardIssueDraft" => Project(Permission::IssuesManage, Locator::IssueDraft),
        "ApplyIssueChanges" | "DiscardIssueChanges" => Project(Permission::IssuesManage, Locator::IssueChanges),
        "ChangeReviewDraft" | "PostReviewDraft" | "DiscardReviewDraft" => Project(Permission::ReviewsPost, Locator::ReviewDraft),
        _ => return None,
    })
}
