//! Which calls this runtime serves, each with its handler, in one list: the router is made of it, and what it leaves
//! out is refused as not served yet, its payload read and checked first as any call's is. `apps/runtime/owed.json`
//! keeps those left out, held to this list by a test, and may only shrink.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use althar_kit::background::slow_call;
use althar_kit::clock::SharedClock;
use althar_protocol::Caller;
use althar_record::ledger::pressed;
use althar_rt_store::failures::{Failure as Unexpected, Failures};
use althar_wire::generated::ApiError;
use althar_wire::generated::areas;
use althar_wire::generated::calls::{self, CALLS};
use althar_wire::rpc::{Call, CallKind, rules};
use althar_wire::server::{Answered, Failure, Routed, Router, answer, decode, encode, stream};
use althar_wire::validate::Validate;
use futures_util::FutureExt as _;
use futures_util::stream::once;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::commanded::Commanded;
use crate::commands::{Gives, Request, cause};
use crate::errors::{client_refused, not_yet_served, panicked, unexpected};
use crate::{
    Services, accounts, approvals, attention, automations, changes, cloud, connections, devices,
    drafts, elsewhere, folders, goals, home, keeps, launches, live_lane, marks, models, places,
    plans, presets, previews, projects, repositories, rules as project_rules, runs, search,
    sending, sessions, settings, skills, starting, stuck, task_folders, tasks, teams, terminals,
    threads, tools, workers, workspace,
};

/// The API, as far as it is served.
pub struct Api(pub Arc<Services>);

/// A command, taken once whoever sends it again ([`crate::commands`]): refused by its rules, that is what its receipt
/// says. One that gives something names its fields in the order the TypeScript's receipt has them, and none where it is
/// no object.
fn command<C, F>(
    services: Arc<Services>,
    caller: Arc<Caller>,
    payload: Value,
    gives: Gives,
    handle: impl FnOnce(Commanded<C::Payload>) -> F + Send + 'static,
) -> Routed
where
    C: Call<Payload: DeserializeOwned + Validate + Send + 'static, Success: Serialize>,
    F: Future<Output = Answered<C::Success>> + Send + 'static,
{
    let read = decode::<C::Payload>(payload.clone())
        .and_then(|read| automations::admits(C::RULES.tag, &payload).map(|()| read));
    let read = match read {
        Ok(read) => read,
        Err(why) => return Routed::Refused(why),
    };
    Routed::Command(Box::new(move |refused: Option<Box<ApiError>>| {
        let commands = services.commands.clone();
        let command_id = payload["commandId"].as_str().unwrap_or_default().to_owned();
        // An approved command is the person's, its receipt too: a retry of it, approved again, finds what it answered.
        let approval = caller.approval.get().cloned();
        let made_as = approval.as_ref().map(|approval| &approval.identity);
        let identity = made_as.unwrap_or(&caller.identity).clone();
        let asked = Commanded {
            services,
            caller,
            command_id,
            payload: read,
        };
        let request = Request {
            identity,
            method: C::RULES.tag,
            command_id: asked.command_id.clone(),
            payload,
            gives,
            approval,
            work: Box::new(move || {
                let identities = asked.services.identities.clone();
                let identity = asked.caller.identity.clone();
                // Again as its turn comes, as it may have waited while its client's leave was taken.
                let checked = async move {
                    let checked = identities.check(&identity).await;
                    checked.map_err(|error| Failure::Fail(client_refused(error)))
                };
                if let Some(refused) = refused {
                    return Box::pin(async move {
                        checked.await?;
                        Err(Failure::Fail(refused))
                    });
                }
                let cause = cause(&asked.caller.identity, &asked.command_id);
                let device = asked.caller.identity.device_id.clone();
                let answering = pressed::over(device, cause.over(handle(asked)));
                Box::pin(async move {
                    checked.await?;
                    encode(&answering.await?)
                })
            }),
        };
        Box::pin(async move { commands.execute(request).await })
    }))
}

/// The calls served: each with whether it answers once, streams or is a command, with what that gives, and its handler,
/// given what the services are, who asks and what the call takes.
macro_rules! served {
    (@ command() $call:ident $handler:path, $services:ident $caller:ident $payload:ident) => {
        command::<calls::$call, _>($services, $caller, $payload, Gives::Plain, $handler)
    };
    (@ command([$($field:literal),*]) $call:ident $handler:path, $services:ident $caller:ident $payload:ident) => {
        command::<calls::$call, _>($services, $caller, $payload, Gives::Fields(&[$($field),*]), $handler)
    };
    (@ $kind:ident() $call:ident $handler:path, $services:ident $caller:ident $payload:ident) => {
        $kind::<calls::$call, _>($payload, move |payload| $handler(($services, $caller, payload)))
    };
    ($($kind:ident $call:ident $(gives($($field:literal),*))? => $handler:path;)*) => {
        /// The names of the calls served.
        pub const SERVED: &[&str] = &[$(stringify!($call)),*];

        fn handled(services: &Arc<Services>, caller: &Arc<Caller>, tag: &str, payload: Value) -> Option<Routed> {
            let (services, caller) = (services.clone(), caller.clone());
            match tag {
                $(stringify!($call) => Some(
                    served!(@ $kind($([$($field),*])?) $call $handler, services caller payload)
                ),)*
                _ => None,
            }
        }
    };
}

served! {
    answer GetConnectionInfo => devices::connection_info;
    answer Status => workspace::status;
    answer GetLoad => workspace::get_load;
    answer ListProjects => home::list_projects;
    answer GetHome => home::get_home;
    answer GetBoard => home::get_board;
    answer GetOlderSettled => home::get_older_settled;
    answer GetThread => threads::get_thread;
    answer GetCoordinator => threads::get_coordinator;
    answer ListAgentCommands => threads::list_agent_commands;
    answer GetThreadItem => threads::get_thread_item;
    answer GetThreadItems => threads::get_thread_items;
    answer ReadOutput => threads::read_output;
    answer ReadDocument => threads::read_document;
    answer ReadTable => threads::read_table;
    answer CountTableRows => threads::count_table_rows;
    answer ReadPicture => threads::read_picture;
    answer ReadFilePiece => threads::read_file_piece;
    answer ReadCanvasPiece => threads::read_canvas_piece;
    answer GetCollections => threads::get_collections;
    answer ListTasks => projects::list_tasks;
    answer GetPins => projects::get_pins;
    answer GetProjectPulse => projects::get_project_pulse;
    answer GetProjectRules => project_rules::get_project_rules;
    answer GetProjectNotes => projects::get_project_notes;
    answer GetProjectTracker => projects::get_project_tracker;
    answer FindProjects => repositories::find_projects;
    answer GetRepositories => repositories::get_repositories;
    answer ListRepositoryFolders => repositories::list_repository_folders;
    answer GetRepositoryScripts => repositories::get_repository_scripts;
    answer GetVocabulary => repositories::get_vocabulary;
    answer ReadFolder => folders::read_folder;
    answer GetMachine => workspace::get_machine;
    answer FindWorkspaceFolders => folders::find_workspace_folders;
    answer GrantWorkspaceFolder => folders::grant_workspace_folder;
    answer PlaceRepository => folders::place;
    answer MakeRepository => folders::make;
    answer GetSettings => settings::get_settings;
    answer GetSettingChanges => settings::get_setting_changes;
    answer GetPlaces => places::get_places;
    answer GetInstructions => projects::get_instructions;
    answer GetAutomations => projects::get_automations;
    answer GetAutomation => projects::get_automation;
    answer ListCanvases => projects::list_canvases;
    answer ListArtifactsDrawing => projects::list_artifacts_drawing;
    answer GetCanvas => projects::get_canvas;
    answer ReadCanvasText => projects::read_canvas_text;
    answer SearchTasks => projects::search_tasks;
    answer GetSearchDocuments => search::get_search_documents;
    answer GetSearchFiles => search::get_search_files;
    answer FindCode => search::find_code;
    answer ReadCode => search::read_code;
    answer GetFileDiff => search::get_file_diff;
    answer GetTaskFolders => task_folders::get_task_folders;
    answer GetStorageSize => task_folders::get_storage_size;
    answer ListEditors => launches::list_editors;
    command OpenInEditor => launches::open_in_editor;
    command OpenCode => launches::open_code;
    answer PlaceInTask => launches::place_in_task;
    answer PlaceOfCode => launches::place_of_code;
    answer ListLaunches => runs::list_launches;
    answer ReadLaunchOutput => runs::read_launch_output;
    answer ReadLaunchPreview => previews::read_launch_preview;
    answer OpenLaunchPreviewSocket => previews::open_launch_preview_socket;
    stream ReadLaunchPreviewSocket => previews::read_launch_preview_socket;
    answer WriteLaunchPreviewSocket => previews::write_launch_preview_socket;
    answer CloseLaunchPreviewSocket => previews::close_launch_preview_socket;
    answer GetRunnableRefs => runs::get_runnable_refs;
    command OpenTerminal gives(
        "id", "projectId", "taskId", "launchId", "folder", "where", "title", "busy", "startedAt", "exited"
    ) => terminals::open_terminal;
    answer ListTerminals => terminals::list_terminals;
    stream AttachTerminal => terminals::attach_terminal;
    answer WriteTerminal => terminals::write_terminal;
    answer ResizeTerminal => terminals::resize_terminal;
    command CloseTerminal => terminals::close_terminal;
    answer GetTaskFindings => search::get_task_findings;
    answer GetLineComments => search::get_line_comments;
    answer ListClientDevices => projects::list_client_devices;
    command IssueDevicePairing gives("homeId", "expiresAt") => devices::issue_device_pairing;
    answer CreatePairingCode => devices::create_pairing_code;
    answer GetPairingStatus => devices::get_pairing_status;
    answer GetPhoneAccess => devices::get_phone_access;
    command SetPhoneAccess gives("origin", "switchable", "on") => devices::set_phone_access;
    command RegisterClientDevice gives(
        "deviceId", "name", "publicKey", "role", "revision", "createdAt", "revokedAt"
    ) => devices::register_client_device;
    command RevokeClientDevice => devices::revoke_client_device;
    command RevokeConnectionDevice => devices::revoke_connection_device;
    answer GetRelayReach => devices::get_relay_reach;
    command SetRelayReach gives("switchable", "on", "state", "why", "problem", "missed", "deviceId", "name", "at") => devices::set_relay_reach;
    command NewRelayKey gives("switchable", "on", "state", "why", "problem", "missed", "deviceId", "name", "at") => devices::new_relay_key;
    command ReportUnreached => devices::report_unreached;
    answer GetCloudAccount => cloud::get_cloud_account;
    command StartCloudSignIn gives("flowId", "state", "message") => cloud::start_cloud_sign_in;
    answer GetCloudSignIn => cloud::get_cloud_sign_in;
    command CancelCloudSignIn => cloud::cancel_cloud_sign_in;
    command SignOutOfCloud => cloud::sign_out_of_cloud;
    command PutCloudEndingAside => cloud::put_cloud_ending_aside;
    command ChangeCloudProfile gives("id", "name", "email", "handle", "picture", "deletion", "dueAt") => cloud::change_cloud_profile;
    command SetCloudPicture gives("id", "name", "email", "handle", "picture", "deletion", "dueAt") => cloud::set_cloud_picture;
    command RemoveCloudPicture gives("id", "name", "email", "handle", "picture", "deletion", "dueAt") => cloud::remove_cloud_picture;
    answer GetCloudSignInWays => cloud::get_cloud_sign_in_ways;
    command RemoveCloudPasskey => cloud::remove_cloud_passkey;
    command UnlinkCloudProvider => cloud::unlink_cloud_provider;
    answer GetCloudPlaces => cloud::get_cloud_places;
    command EndCloudPlace => cloud::end_cloud_place;
    command ConfirmCloudIdentity gives("page") => cloud::confirm_cloud_identity;
    command ScheduleCloudDeletion gives("dueAt") => cloud::schedule_cloud_deletion;
    command CancelCloudDeletion => cloud::cancel_cloud_deletion;
    answer BeginApproval => approvals::begin_approval;
    answer CreateApproverEnrollment => approvals::create_approver_enrollment;
    command EnrollApprover gives(
        "approverId", "deviceId", "fingerprint", "platform", "protection", "unlock", "enrolledAt", "confirmedAt", "revokedAt"
    ) => approvals::enroll_approver;
    command ConfirmApprover gives(
        "approverId", "deviceId", "fingerprint", "platform", "protection", "unlock", "enrolledAt", "confirmedAt", "revokedAt"
    ) => approvals::confirm_approver;
    command RevokeApprover => approvals::revoke_approver;
    answer ListApprovers => approvals::list_approvers;
    answer GetOwnApprover => approvals::get_own_approver;
    answer GetOwnApproverEnrollment => approvals::get_own_approver_enrollment;
    command RevokeOwnApprover => approvals::revoke_own_approver;
    command SetInstructions => settings::set_instructions;
    command SetCoAuthor => settings::set_co_author;
    command SetReviewSeal => settings::set_review_seal;
    command SetReviewSealStyle => settings::set_review_seal_style;
    command SetPlansAndReviews => settings::set_plans_and_reviews;
    command SetNewProjectDefaults => settings::set_new_project_defaults;
    command SetPostTeamReviews => settings::set_post_team_reviews;
    command SetSendMidTurn => settings::set_send_mid_turn;
    command SetShipRoute => settings::set_ship_route;
    command SetRunOutside => settings::set_run_outside;
    answer LookElsewhere => elsewhere::look;
    command BringIn gives("tasks", "asides", "setups", "histories", "failed", "key", "why") => elsewhere::bring_in;
    command CloneRepository gives("grant", "path") => folders::clone;
    command PublishRepository gives("remote", "webUrl", "branch") => folders::publish;
    command CreateBranch => repositories::create_branch;
    command PrepareFolder gives("did", "path", "branch", "files") => folders::prepare;
    command OpenProject gives(
        "id", "name", "slug", "ink", "lastWorkAt", "repository", "repositories", "worktrees", "tasks", "running", "yours",
        "working", "usageLimit", "rotateAccounts", "onlyAccounts", "coordinatorThreadId"
    ) => repositories::open_project;
    command RemoveProject => repositories::remove_project;
    command AddRepositories => repositories::add_repositories;
    command SetRepository => repositories::set_repository;
    command AddParentRemote => repositories::add_parent_remote;
    command RenameProject => marks::rename_project;
    command SetProjectInk => marks::set_project_ink;
    command SetProjectTracker => marks::set_project_tracker;
    command LeaveOutRepository => marks::leave_out_repository;
    command EditProjectNote => marks::edit_project_note;
    command DropProjectNote => marks::drop_project_note;
    command PinTask => marks::pin_task;
    command LeftHome => marks::left_home;
    command CreateTask gives(
        "id", "projectId", "title", "slug", "threadId", "state", "branch", "agentId", "waiting", "createdAt"
    ) => tasks::create_task;
    command StopTask => tasks::stop_task;
    command StopHelper => tasks::stop_helper;
    command ResumeTask => tasks::resume_task;
    command AbandonTask => tasks::abandon_task;
    command MarkTaskDone => tasks::mark_task_done;
    command ReopenTask => tasks::reopen_task;
    command ShelveTask => tasks::shelve_task;
    command ShapeTask => teams::shape_task;
    command ChangeTeam => teams::change_team;
    command MakeItAFullTask => teams::make_it_a_full_task;
    command SkipReview => teams::skip_review;
    command DeclineReview => teams::decline_review;
    command WorkToward => tasks::work_toward;
    command MoveTask gives(
        "kind", "why", "ask", "seen", "repository", "holdup", "files", "branch", "base", "head"
    ) => tasks::move_task;
    command MoveTaskTo gives("kind", "said", "why") => tasks::move_task_to;
    command DropMove => tasks::drop_move;
    command SetFolderWait => task_folders::set_folder_wait;
    command CleanUpFolders gives("freed", "failed") => task_folders::clean_up_folders;
    command RemoveTaskFolder gives("freed", "failed") => task_folders::remove_task_folder;
    command RenameTask => tasks::rename_task;
    command SeeTask => tasks::see_task;
    command KeepTaskForLater => tasks::keep_task_for_later;
    command StopWaiting => tasks::stop_waiting;
    command SettledWithOnePress => tasks::settled_with_one_press;
    command KeepRunnable gives("id") => keeps::keep_runnable;
    command DropRunnable => keeps::drop_runnable;
    command OrderRunnables => keeps::order_runnables;
    command RunProject gives(
        "id", "command", "name", "label", "url", "startedAt", "ended", "taskId", "runnableId", "where", "workerId", "shown",
        "branch"
    ) => runs::run_project;
    command StopLaunch => runs::stop_launch;
    command ClearLaunch => runs::clear_launch;
    command SeeCanvas => keeps::see_canvas;
    answer GetArtifactsPlace => keeps::get_artifacts_place;
    command SaveCanvas => keeps::save_canvas;
    command StopSavingCanvas => keeps::stop_saving_canvas;
    command DeleteCanvas => keeps::delete_canvas;
    command SetArtifactsHome => keeps::set_artifacts_home;
    command ClearView => keeps::clear_view;
    command ShowEarlier => keeps::show_earlier;
    command UndoClearView => keeps::undo_clear_view;
    command AnswerTaskAsk => keeps::answer_task_ask;
    command AnswerSettingChange => settings::answer_setting_change;
    command UndoSettingChange => settings::undo_setting_change;
    command ForgetConversation => keeps::forget_conversation;
    command EditPreset => presets::edit_preset;
    command SavePreset gives("name") => presets::save_preset;
    command TunePreset => presets::tune_preset;
    command ResetPreset => presets::reset_preset;
    command RemovePreset => presets::remove_preset;
    command DeclinePresetOffer => presets::decline_preset_offer;
    command SetUsageLimit => project_rules::set_usage_limit;
    command SetProjectRules gives(
        "projectId", "revision", "permissions", "allowEverything", "alwaysAsk", "never", "alwaysAllow", "commands", "end",
        "worksIn", "resolveConflicts", "pushCommits", "postScreenshots", "trustedBots", "suggestedBots", "leadsReachWeb",
        "usageLimit", "rotateAccounts", "accountStrategy", "onlyAccounts", "branchPattern", "titlePattern", "moveIssues",
        "linkIssues", "afterMergeReview", "repositoryFiles", "conventions", "sandbox", "tally", "pattern", "decision",
        "match", "from", "login", "name", "writeSkills", "writeOpenSpec", "pushProtected", "repository", "branch", "title",
        "template", "hosts", "edits", "added", "removed", "kind", "asked", "allowed", "refused", "workedAround"
    ) => project_rules::set_project_rules;
    command SetProjectAccounts => project_rules::set_project_accounts;
    command SetTaskAllowEverything => project_rules::set_task_allow_everything;
    command SetTaskResolveConflicts => plans::set_task_resolve_conflicts;
    command SetReviewAfterMerge => plans::set_review_after_merge;
    command FixAfterMerge => plans::fix_after_merge;
    command LeaveAfterMerge => plans::leave_after_merge;
    command StartPlan => plans::start_plan;
    command HoldPlan => plans::hold_plan;
    command PlacePlan => plans::place_plan;
    command ChangePlan => plans::change_plan;
    command ApplyPreset => plans::apply_preset;
    command StartTask gives(
        "id", "projectId", "title", "slug", "threadId", "state", "branch", "agentId", "waiting", "createdAt"
    ) => starting::start_task;
    command HoldDraft => plans::hold_draft;
    command ChangeReviewDraft => drafts::change_review_draft;
    command PostReviewDraft => drafts::post_review_draft;
    command DiscardReviewDraft => drafts::discard_review_draft;
    command TrustBot => project_rules::trust_bot;
    command ChangeIssueDraft => drafts::change_issue_draft;
    command FileIssueDraft => drafts::file_issue_draft;
    command DiscardIssueDraft => drafts::discard_issue_draft;
    command ApplyIssueChanges => drafts::apply_issue_changes;
    command DiscardIssueChanges => drafts::discard_issue_changes;
    command SetTaskIssuePart => drafts::set_task_issue_part;
    command PreferIssueCards => drafts::prefer_issue_cards;
    command MakeAutomation gives("automationId") => automations::make_automation;
    command ChangeAutomation => automations::change_automation;
    command TurnOnAutomation => automations::turn_on_automation;
    command RunAutomationNow => automations::run_automation_now;
    command PauseAutomation => automations::pause_automation;
    command DeleteAutomation => automations::delete_automation;
    command UndoAutomationChange => automations::undo_automation_change;
    command SetAutomationPostsReviews => automations::set_automation_posts_reviews;
    command SetAutomationsPaused => automations::set_automations_paused;
    command RefreshTask => changes::refresh_task;
    command OpenChange => changes::open_change;
    command MarkReady => changes::mark_ready;
    command PostScreenshots => changes::post_screenshots;
    command Push => changes::push;
    command ReplacePullRequest => changes::replace_pull_request;
    command Ship => changes::ship;
    command RouteShip => changes::route_ship;
    command AnswerCheckout => stuck::answer_checkout;
    command AnswerStuck => stuck::answer_stuck;
    command FixWithCoordinator => stuck::fix_with_coordinator;
    command HandOverHeld => stuck::hand_over_held;
    command Merge => changes::merge;
    command MergeHere => changes::merge_here;
    command MergeWhenGreen => changes::merge_when_green;
    command LeaveMergeLine => changes::leave_merge_line;
    command MergeNote => changes::merge_note;
    command PushBranch => changes::push_branch;
    command PushFromWorker => changes::push_from_worker;
    command PushHere => changes::push_here;
    command AttachPullRequest gives("kind", "name", "source", "started", "kept", "own") => changes::attach_pull_request;
    command ClosePullRequest => changes::close_pull_request;
    command StopListening => changes::stop_listening;
    command ResolveConflictsNow => changes::resolve_conflicts_now;
    command LookForConflicts => changes::look_for_conflicts;
    command LeaveOutCommits => changes::leave_out_commits;
    command JoinChanges => changes::join_changes;
    command DropChange => changes::drop_change;
    command LineOldestFirst => places::line_oldest_first;
    command MoveInLine => places::move_in_line;
    command StartAnyway => places::start_anyway;
    command SetAgentsAtOnce => places::set_agents_at_once;
    answer GetWorkers => workers::get_workers;
    answer ListProjectWorkers => workers::list_project_workers;
    command AddWorker gives(
        "workspaceId", "workerId", "authority", "certificate", "serverName", "port", "addresses", "relays"
    ) => workers::add_worker;
    answer CreateWorkerCode => workers::create_worker_code;
    answer ReadWorkerFile => workers::read_worker_file;
    answer PrepareWorkerSnapshot => workers::prepare_worker_snapshot;
    answer ReadWorkerSnapshotChunk => workers::read_worker_snapshot_chunk;
    answer ReleaseWorkerSnapshot => workers::release_worker_snapshot;
    command RemoveWorker => workers::remove_worker;
    command UpdateWorker => workers::update_worker;
    command CancelWorkerUpdate => workers::cancel_worker_update;
    command SetWorkerAgentsAtOnce => workers::set_worker_agents_at_once;
    command SetWorkerProjects => workers::set_worker_projects;
    command SetToolInProject => settings::set_tool_in_project;
    answer GetAgentTools => tools::get_agent_tools;
    answer GetServerDetail => tools::get_server_detail;
    command SetToolRoles => tools::set_tool_roles;
    command AddServer => tools::add_server;
    command RemoveServer => tools::remove_server;
    command SetToolSync => tools::set_tool_sync;
    command CheckServers => tools::check_servers;
    command CheckSetup => tools::check_setup;
    command SetToolKeptOut => tools::set_tool_kept_out;
    command PickToolWay => tools::pick_tool_way;
    command UndoToolSync => tools::undo_tool_sync;
    command SignInToolServer => tools::sign_in_tool_server;
    answer ListSkills => skills::list_skills;
    answer FindSkills => skills::find_skills;
    answer StageSkill => skills::stage_skill;
    command ApproveSkill gives("id", "source", "description", "license", "repo", "subpath", "ref", "sha", "treeHash", "review", "active", "canRollBack") => skills::approve_skill;
    answer CheckSkillUpdates => skills::check_skill_updates;
    command RollBackSkill gives("id", "source", "description", "license", "repo", "subpath", "ref", "sha", "treeHash", "review", "active", "canRollBack") => skills::roll_back_skill;
    command UninstallSkill => skills::uninstall_skill;
    answer FindAccounts => accounts::find_accounts;
    answer GetAccountSignIn => accounts::get_account_sign_in;
    answer GetPlanUsage => accounts::get_plan_usage;
    command AddAccount gives("id", "name", "home", "signIn", "paidBy", "outUntil", "adoptedFrom", "signInHost", "endsAt", "endsSoon", "providers") => accounts::add_account;
    command RenameAccount => accounts::rename_account;
    command RemoveAccount => accounts::remove_account;
    command OrderAccounts => accounts::order_accounts;
    command SignInAccount gives("line", "opened") => accounts::sign_in_account;
    command SignOutAccount => accounts::sign_out_account;
    command StartAccountSignIn gives("flowId", "state") => accounts::start_account_sign_in;
    command PasteAccountSignInCode => accounts::paste_account_sign_in_code;
    command CancelAccountSignIn => accounts::cancel_account_sign_in;
    command DismissSignInEnding => accounts::dismiss_sign_in_ending;
    answer GetModels => models::get_models;
    answer GetModelRooms => models::get_model_rooms;
    answer GetMissedReports => models::get_missed_reports;
    answer ListPresets => presets::list_presets;
    command SetDefaultEffort => models::set_default_effort;
    command SetModelBlocked => models::set_model_blocked;
    command SetModel => models::set_model;
    command SetEffort => models::set_effort;
    command SetAgent => models::set_agent;
    command SetAgentOff => models::set_agent_off;
    command KeepTheModel => models::keep_the_model;
    command UndoTheModelMove => models::undo_the_model_move;
    answer GetAgentCatalog => models::get_agent_catalog;
    command InstallAgent => models::install_agent;
    command SaveAcpConnection gives() => models::save_acp_connection;
    command CheckAcpConnection gives() => models::check_acp_connection;
    command RemoveAcpConnection gives() => models::remove_acp_connection;
    answer ListConnections => connections::list_connections;
    command StartSignIn gives() => connections::start_sign_in;
    answer GetSignIn => connections::get_sign_in;
    command CancelSignIn => connections::cancel_sign_in;
    command ConnectToken gives("id", "product", "login", "key", "name", "webUrl", "account", "auth", "state", "workspace") => connections::connect_token;
    answer GetConnectGuide => connections::get_connect_guide;
    answer FindServer => connections::find_server;
    command ConnectCli gives("id", "product", "login", "key", "name", "webUrl", "account", "auth", "state", "workspace") => connections::connect_cli;
    answer CheckConnection => connections::check_connection;
    command Disconnect => connections::disconnect;
    answer ListHostRepositories => connections::list_host_repositories;
    answer ReadHostReach => connections::read_host_reach;
    answer ListRepositoryOwners => connections::list_repository_owners;
    answer ListContainers => connections::list_containers;
    answer ListIssues => connections::list_issues;
    answer SayPresence => live_lane::say_presence;
    command StartSession => sessions::start_session;
    command Send => sending::send;
    command SwitchAgent => sending::switch_agent;
    command TakeBack => sending::take_back;
    command Interrupt => sessions::interrupt;
    command StopSession => sessions::stop_session;
    command UndoTurn gives("prompt", "restored", "messages", "id", "name", "kind", "text", "links", "pictures", "files", "comments", "mediaType", "bytes", "entries", "path", "side", "start", "end", "under", "code", "note") => sessions::undo_turn;
    command SetThreadGoal gives("revision", "objective", "status", "rounds", "roundLimit", "progress", "detail", "waiting", "setBy") => goals::set_thread_goal;
    command TryAgain => sessions::try_again;
    command CompactContext => sessions::compact_context;
    command StopBackground => runs::stop_background;
    command RunIt => runs::run_it;
    command StopRunning => runs::stop_running;
    command ClearBackground => runs::clear_background;
    answer ReadBackgroundOutput => runs::read_background_output;
    command Answer => sessions::answer;
    command AnswerQuestion => sessions::answer_question;
    stream Watch => workspace::watch;
    stream WatchFrom => workspace::watch_from;
    stream WatchAttention => attention::watch_attention;
    stream WatchLive => workspace::watch_live;
}

/// What a handler answers, or, where it panics, what any failure nobody expected does: the app has heard of the panic itself, and
/// where it was.
async fn plainly(answering: impl Future<Output = Answered<Value>>) -> Answered<Value> {
    let answered = AssertUnwindSafe(answering).catch_unwind().await;
    answered.unwrap_or_else(|_| Err(panicked()))
}

/// What a call is watched for: where one that failed for no reason anybody expected is told, and the clock one is late by,
/// where the app asks for the log of it.
struct Watching {
    failures: Failures,
    late: Option<SharedClock>,
}

impl Watching {
    fn by(services: &Services) -> Self {
        Self {
            failures: services.failures.clone(),
            late: (services.says_late).then(|| services.background.clock().clone()),
        }
    }
}

/// A call as the window hears of it (`api`, packages/runtime/src/api/kit.ts): one whose handler panics is answered in the same
/// plain words as any failure nobody expected, and one of those is told the app by the call's name, beside its line in the log.
/// Where the app asks for the log of what is late, one that took long says so.
async fn watched(
    watching: Watching,
    call: &'static str,
    answering: impl Future<Output = Answered<Value>>,
) -> Answered<Value> {
    let answering = plainly(answering);
    let answered = match &watching.late {
        Some(clock) => slow_call(clock, call, answering).await,
        None => answering.await,
    };
    if let Err(failure) = &answered
        && let Some(reason) = unexpected(failure)
    {
        watching.failures.report(Unexpected {
            place: call.into(),
            agent: None,
            name: "CallFailed".into(),
            message: format!("{call} failed: {reason}"),
        });
    }
    answered
}

impl Router<Caller> for Api {
    fn route(&self, caller: &Arc<Caller>, tag: &str, payload: Value) -> Option<Routed> {
        let rules = rules(tag)?;
        if SERVED.contains(&tag) {
            let (watching, call) = (Watching::by(&self.0), rules.tag);
            return Some(match handled(&self.0, caller, tag, payload)? {
                Routed::Answer(answering) => {
                    Routed::Answer(Box::pin(watched(watching, call, answering)))
                }
                Routed::Command(command) => Routed::Command(Box::new(move |refused| {
                    Box::pin(watched(watching, call, command(refused)))
                })),
                routed => routed,
            });
        }
        if let Some(Err(why)) = areas::check(tag, payload) {
            return Some(Routed::Refused(why));
        }
        let refused = not_yet_served(rules.tag);
        Some(match rules.kind {
            CallKind::Stream => Routed::Stream(Box::pin(once(async move { Err(refused) }))),
            _ => Routed::Answer(Box::pin(async move { Err(refused) })),
        })
    }
}

/// The calls the contract has that this runtime doesn't serve yet, in the contract's order.
pub fn owed() -> Vec<&'static str> {
    CALLS
        .iter()
        .map(|rules| rules.tag)
        .filter(|tag| !SERVED.contains(tag))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use althar_kit::clock::SteppedClock;

    use super::*;
    use crate::errors::UNSAID;

    #[tokio::test]
    async fn a_handler_that_panics_answers_in_plain_words() {
        let broken = plainly(async { panic!("what only the log should have") }).await;
        let Err(failure) = broken else {
            panic!("it answered");
        };
        assert_eq!(unexpected(&failure), Some("Unknown"));
        let Failure::Fail(error) = failure else {
            panic!("the call died");
        };
        assert_eq!(
            error.message,
            "Althar's runtime couldn't do that. Its log has the details."
        );
    }

    #[tokio::test]
    async fn what_a_handler_answers_is_answered_as_it_is() {
        assert_eq!(plainly(async { Ok(Value::from(1)) }).await, Ok(1.into()));
        let refused = plainly(async { Err(not_yet_served("MoveTaskTo")) }).await;
        assert_eq!(unexpected(&refused.unwrap_err()), None);
    }

    /// The app is told of it by its call and its kind, as the TypeScript tells it, and of no other failure.
    #[tokio::test]
    async fn a_failure_nobody_expected_is_told_to_the_app_by_its_kind() {
        let failures = Failures::default();
        let watching = || Watching {
            failures: failures.clone(),
            late: None,
        };
        let refused = watched(watching(), "MoveTaskTo", async {
            Err(not_yet_served("MoveTaskTo"))
        });
        assert!(refused.await.is_err());
        let answered = watched(watching(), "GetBoard", async { Ok(1.into()) });
        assert_eq!(answered.await, Ok(1.into()));
        assert!(failures.told().is_empty());

        let broken = watched(watching(), "GetBoard", async { panic!("the log's alone") });
        assert!(broken.await.is_err());
        let failed = Err(ApiError::new("StorageFailed", UNSAID).into());
        let kept = watched(watching(), "ListTasks", async move { failed });
        assert!(kept.await.is_err());
        let told = |place: &'static str, kind: &str| Unexpected {
            place: place.into(),
            agent: None,
            name: "CallFailed".into(),
            message: format!("{place} failed: {kind}"),
        };
        assert_eq!(failures.told().len(), 2);
        assert_eq!(
            failures.told().take().await,
            Ok(told("GetBoard", "Unknown"))
        );
        assert_eq!(
            failures.told().take().await,
            Ok(told("ListTasks", "StorageFailed"))
        );
    }

    /// The log, as a thread's lines.
    #[derive(Clone, Default)]
    struct Log(Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Log {
        fn write(&mut self, said: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(said)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Late by the clock its background work runs on, and only where the app asks.
    #[tokio::test]
    async fn a_call_that_took_long_says_so_where_the_app_asks() {
        for asks in [true, false] {
            let log = Log::default();
            let writes = log.clone();
            let lines = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(move || writes.clone())
                .finish();
            let _heard = tracing::subscriber::set_default(lines);
            let clock = SteppedClock::new();
            for (call, takes) in [("GetBoard", 2), ("ListTasks", 0)] {
                let watching = Watching {
                    failures: Failures::default(),
                    late: asks.then(|| clock.shared()),
                };
                let answer = watched(watching, call, async {
                    clock.advance(Duration::from_secs(takes)).await;
                    Ok(Value::Null)
                });
                assert_eq!(answer.await, Ok(Value::Null));
            }
            let said = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
            assert_eq!(
                said.matches("Slow call").count(),
                usize::from(asks),
                "{said}"
            );
            assert_eq!(said.contains("GetBoard"), asks, "{said}");
        }
    }
}
