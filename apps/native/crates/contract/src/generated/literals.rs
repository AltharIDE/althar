// Written by apps/native/scripts/contract.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The literals a field can only be one of, as a struct's tag is: `Lit<{ lit::X }>` is `LITERALS[lit::X]`.

/// Every literal a field can only be, by its index.
pub const LITERALS: &[&str] = &[
    "AccountRefused",
    "AgentConnectionRefused",
    "AlreadyDelivered",
    "AlwaysNotOffered",
    "ApiError",
    "ApiVersionMismatch",
    "ApprovalExpired",
    "ApprovalNotEnrolled",
    "ApprovalRefused",
    "ApprovalRequired",
    "ApprovalStale",
    "ApproverRefused",
    "AttachRefused",
    "AttentionClosed",
    "Background",
    "BranchNotFound",
    "BranchRefused",
    "CantMerge",
    "ChangeRefused",
    "Changed",
    "ChangedSinceSeen",
    "Changes",
    "ChangesClosed",
    "CliElsewhere",
    "CliSignedOut",
    "CliUnanswered",
    "CloneRefused",
    "CloudAccount",
    "CloudRefused",
    "CommandIdReused",
    "CommandRefused",
    "Commands",
    "ConnectionClosed",
    "ConnectionRefused",
    "ConnectorFailed",
    "Context",
    "CoordinatorUnavailable",
    "Data",
    "DatabaseInUse",
    "DeviceRefused",
    "DocumentRefused",
    "DraftChanged",
    "DraftClosed",
    "DraftUntitled",
    "Drafting",
    "Exit",
    "FileRefused",
    "FolderRefused",
    "FolderSnapshotRefused",
    "Forbidden",
    "GitFailed",
    "GitMissing",
    "GoalRefused",
    "ImageRefused",
    "InstructionsRefused",
    "LaunchRefused",
    "Launches",
    "MergeReviewRefused",
    "NoChangeToOpen",
    "NoRoom",
    "NoSession",
    "NotARepository",
    "NotAnIssue",
    "NotConnected",
    "NotFound",
    "NotHeld",
    "NotInWorkspace",
    "NoteRefused",
    "NothingToClear",
    "NothingToWaitFor",
    "Nudge",
    "OpenElsewhere",
    "OptionUnavailable",
    "OtherAccount",
    "Output",
    "OutwardUncertain",
    "PairingRefused",
    "PersonRequired",
    "PhonesRefused",
    "PlacementRefused",
    "PlanUsage",
    "Presence",
    "PresetRefused",
    "ProjectRefused",
    "PublishRefused",
    "PushRefused",
    "QuestionUnanswered",
    "Range",
    "RelayRefused",
    "RepositoriesNeeded",
    "RepositoryRefused",
    "RequestFailed",
    "RetryRefused",
    "ReviewDraftClosed",
    "ReviewDraftIncomplete",
    "ReviewRefused",
    "RuleOnAnotherList",
    "RulesChanged",
    "ScreenshotsRefused",
    "ServerRefused",
    "SessionRunning",
    "ShipRefused",
    "SignOutFailed",
    "SkillRefused",
    "SnapshotRequired",
    "Streaming",
    "TableRefused",
    "TaskRefused",
    "Terminals",
    "TurnInProgress",
    "UndoRefused",
    "UnknownAgent",
    "Waiting",
    "WorkerRefused",
    "WorkersOff",
    "Working",
    "WorkspaceKeeps",
    "WorkspaceLacks",
    "abandon",
    "added",
    "answered",
    "approval",
    "area",
    "arrival",
    "artifact",
    "asked",
    "asks",
    "auto",
    "automation",
    "available",
    "branchChecksFailed",
    "branchPushed",
    "bring_in",
    "browser",
    "cant",
    "canvas",
    "card",
    "change",
    "changes",
    "changesRequested",
    "checksFailed",
    "clear",
    "code",
    "context",
    "current",
    "dealt",
    "device",
    "differs",
    "done",
    "edit",
    "element",
    "ended",
    "expired",
    "failed",
    "fetch",
    "file",
    "github",
    "gone",
    "hour",
    "hunk",
    "issue",
    "issueAssigned",
    "issueLabeled",
    "issueOpened",
    "issue_changes",
    "issue_draft",
    "item",
    "items",
    "mentioned",
    "merge_line",
    "missing",
    "model_move",
    "moved",
    "no_check_runs",
    "no_push",
    "not_installed",
    "notice",
    "open",
    "paired",
    "passage",
    "pause",
    "permission",
    "pictures",
    "placed",
    "plan",
    "project",
    "projects",
    "pullRequestApproved",
    "pullRequestClosed",
    "pullRequestCommented",
    "pullRequestConflicted",
    "pullRequestMerged",
    "pullRequestOpened",
    "pullRequestPushed",
    "push_request",
    "question",
    "ran",
    "refused",
    "removed",
    "restricted",
    "resume",
    "retry",
    "review",
    "reviewRequested",
    "review_draft",
    "role",
    "run",
    "same",
    "scope",
    "scratch",
    "search",
    "set",
    "setting",
    "settled",
    "setup",
    "several",
    "signIn",
    "small_change",
    "sso",
    "started",
    "starting",
    "step",
    "step_result",
    "stopped",
    "taken",
    "task",
    "task_ask",
    "tell",
    "tool_call",
    "unreadable",
    "unseen",
    "user_message",
    "wait",
    "waiting",
    "waits",
    "week",
    "whole",
    "workspace",
];

/// Each literal's index in `LITERALS`, by its name.
pub mod lit {
    pub const ACCOUNT_REFUSED: usize = 0;
    pub const AGENT_CONNECTION_REFUSED: usize = 1;
    pub const ALREADY_DELIVERED: usize = 2;
    pub const ALWAYS_NOT_OFFERED: usize = 3;
    pub const API_ERROR: usize = 4;
    pub const API_VERSION_MISMATCH: usize = 5;
    pub const APPROVAL_EXPIRED: usize = 6;
    pub const APPROVAL_NOT_ENROLLED: usize = 7;
    pub const APPROVAL_REFUSED: usize = 8;
    pub const APPROVAL_REQUIRED: usize = 9;
    pub const APPROVAL_STALE: usize = 10;
    pub const APPROVER_REFUSED: usize = 11;
    pub const ATTACH_REFUSED: usize = 12;
    pub const ATTENTION_CLOSED: usize = 13;
    pub const BACKGROUND: usize = 14;
    pub const BRANCH_NOT_FOUND: usize = 15;
    pub const BRANCH_REFUSED: usize = 16;
    pub const CANT_MERGE: usize = 17;
    pub const CHANGE_REFUSED: usize = 18;
    pub const CHANGED: usize = 19;
    pub const CHANGED_SINCE_SEEN: usize = 20;
    pub const CHANGES_2: usize = 21;
    pub const CHANGES_CLOSED: usize = 22;
    pub const CLI_ELSEWHERE: usize = 23;
    pub const CLI_SIGNED_OUT: usize = 24;
    pub const CLI_UNANSWERED: usize = 25;
    pub const CLONE_REFUSED: usize = 26;
    pub const CLOUD_ACCOUNT: usize = 27;
    pub const CLOUD_REFUSED: usize = 28;
    pub const COMMAND_ID_REUSED: usize = 29;
    pub const COMMAND_REFUSED: usize = 30;
    pub const COMMANDS: usize = 31;
    pub const CONNECTION_CLOSED: usize = 32;
    pub const CONNECTION_REFUSED: usize = 33;
    pub const CONNECTOR_FAILED: usize = 34;
    pub const CONTEXT_2: usize = 35;
    pub const COORDINATOR_UNAVAILABLE: usize = 36;
    pub const DATA: usize = 37;
    pub const DATABASE_IN_USE: usize = 38;
    pub const DEVICE_REFUSED: usize = 39;
    pub const DOCUMENT_REFUSED: usize = 40;
    pub const DRAFT_CHANGED: usize = 41;
    pub const DRAFT_CLOSED: usize = 42;
    pub const DRAFT_UNTITLED: usize = 43;
    pub const DRAFTING: usize = 44;
    pub const EXIT: usize = 45;
    pub const FILE_REFUSED: usize = 46;
    pub const FOLDER_REFUSED: usize = 47;
    pub const FOLDER_SNAPSHOT_REFUSED: usize = 48;
    pub const FORBIDDEN: usize = 49;
    pub const GIT_FAILED: usize = 50;
    pub const GIT_MISSING: usize = 51;
    pub const GOAL_REFUSED: usize = 52;
    pub const IMAGE_REFUSED: usize = 53;
    pub const INSTRUCTIONS_REFUSED: usize = 54;
    pub const LAUNCH_REFUSED: usize = 55;
    pub const LAUNCHES: usize = 56;
    pub const MERGE_REVIEW_REFUSED: usize = 57;
    pub const NO_CHANGE_TO_OPEN: usize = 58;
    pub const NO_ROOM: usize = 59;
    pub const NO_SESSION: usize = 60;
    pub const NOT_A_REPOSITORY: usize = 61;
    pub const NOT_AN_ISSUE: usize = 62;
    pub const NOT_CONNECTED: usize = 63;
    pub const NOT_FOUND: usize = 64;
    pub const NOT_HELD: usize = 65;
    pub const NOT_IN_WORKSPACE: usize = 66;
    pub const NOTE_REFUSED: usize = 67;
    pub const NOTHING_TO_CLEAR: usize = 68;
    pub const NOTHING_TO_WAIT_FOR: usize = 69;
    pub const NUDGE: usize = 70;
    pub const OPEN_ELSEWHERE: usize = 71;
    pub const OPTION_UNAVAILABLE: usize = 72;
    pub const OTHER_ACCOUNT: usize = 73;
    pub const OUTPUT: usize = 74;
    pub const OUTWARD_UNCERTAIN: usize = 75;
    pub const PAIRING_REFUSED: usize = 76;
    pub const PERSON_REQUIRED: usize = 77;
    pub const PHONES_REFUSED: usize = 78;
    pub const PLACEMENT_REFUSED: usize = 79;
    pub const PLAN_USAGE: usize = 80;
    pub const PRESENCE: usize = 81;
    pub const PRESET_REFUSED: usize = 82;
    pub const PROJECT_REFUSED: usize = 83;
    pub const PUBLISH_REFUSED: usize = 84;
    pub const PUSH_REFUSED: usize = 85;
    pub const QUESTION_UNANSWERED: usize = 86;
    pub const RANGE: usize = 87;
    pub const RELAY_REFUSED: usize = 88;
    pub const REPOSITORIES_NEEDED: usize = 89;
    pub const REPOSITORY_REFUSED: usize = 90;
    pub const REQUEST_FAILED: usize = 91;
    pub const RETRY_REFUSED: usize = 92;
    pub const REVIEW_DRAFT_CLOSED: usize = 93;
    pub const REVIEW_DRAFT_INCOMPLETE: usize = 94;
    pub const REVIEW_REFUSED: usize = 95;
    pub const RULE_ON_ANOTHER_LIST: usize = 96;
    pub const RULES_CHANGED: usize = 97;
    pub const SCREENSHOTS_REFUSED: usize = 98;
    pub const SERVER_REFUSED: usize = 99;
    pub const SESSION_RUNNING: usize = 100;
    pub const SHIP_REFUSED: usize = 101;
    pub const SIGN_OUT_FAILED: usize = 102;
    pub const SKILL_REFUSED: usize = 103;
    pub const SNAPSHOT_REQUIRED: usize = 104;
    pub const STREAMING: usize = 105;
    pub const TABLE_REFUSED: usize = 106;
    pub const TASK_REFUSED: usize = 107;
    pub const TERMINALS: usize = 108;
    pub const TURN_IN_PROGRESS: usize = 109;
    pub const UNDO_REFUSED: usize = 110;
    pub const UNKNOWN_AGENT: usize = 111;
    pub const WAITING: usize = 112;
    pub const WORKER_REFUSED: usize = 113;
    pub const WORKERS_OFF: usize = 114;
    pub const WORKING: usize = 115;
    pub const WORKSPACE_KEEPS: usize = 116;
    pub const WORKSPACE_LACKS: usize = 117;
    pub const ABANDON: usize = 118;
    pub const ADDED: usize = 119;
    pub const ANSWERED: usize = 120;
    pub const APPROVAL: usize = 121;
    pub const AREA: usize = 122;
    pub const ARRIVAL: usize = 123;
    pub const ARTIFACT: usize = 124;
    pub const ASKED: usize = 125;
    pub const ASKS: usize = 126;
    pub const AUTO: usize = 127;
    pub const AUTOMATION: usize = 128;
    pub const AVAILABLE: usize = 129;
    pub const BRANCH_CHECKS_FAILED: usize = 130;
    pub const BRANCH_PUSHED: usize = 131;
    pub const BRING_IN: usize = 132;
    pub const BROWSER: usize = 133;
    pub const CANT: usize = 134;
    pub const CANVAS: usize = 135;
    pub const CARD: usize = 136;
    pub const CHANGE: usize = 137;
    pub const CHANGES: usize = 138;
    pub const CHANGES_REQUESTED: usize = 139;
    pub const CHECKS_FAILED: usize = 140;
    pub const CLEAR: usize = 141;
    pub const CODE: usize = 142;
    pub const CONTEXT: usize = 143;
    pub const CURRENT: usize = 144;
    pub const DEALT: usize = 145;
    pub const DEVICE: usize = 146;
    pub const DIFFERS: usize = 147;
    pub const DONE: usize = 148;
    pub const EDIT: usize = 149;
    pub const ELEMENT: usize = 150;
    pub const ENDED: usize = 151;
    pub const EXPIRED: usize = 152;
    pub const FAILED: usize = 153;
    pub const FETCH: usize = 154;
    pub const FILE: usize = 155;
    pub const GITHUB: usize = 156;
    pub const GONE: usize = 157;
    pub const HOUR: usize = 158;
    pub const HUNK: usize = 159;
    pub const ISSUE: usize = 160;
    pub const ISSUE_ASSIGNED: usize = 161;
    pub const ISSUE_LABELED: usize = 162;
    pub const ISSUE_OPENED: usize = 163;
    pub const ISSUE_CHANGES: usize = 164;
    pub const ISSUE_DRAFT: usize = 165;
    pub const ITEM: usize = 166;
    pub const ITEMS: usize = 167;
    pub const MENTIONED: usize = 168;
    pub const MERGE_LINE: usize = 169;
    pub const MISSING: usize = 170;
    pub const MODEL_MOVE: usize = 171;
    pub const MOVED: usize = 172;
    pub const NO_CHECK_RUNS: usize = 173;
    pub const NO_PUSH: usize = 174;
    pub const NOT_INSTALLED: usize = 175;
    pub const NOTICE: usize = 176;
    pub const OPEN: usize = 177;
    pub const PAIRED: usize = 178;
    pub const PASSAGE: usize = 179;
    pub const PAUSE: usize = 180;
    pub const PERMISSION: usize = 181;
    pub const PICTURES: usize = 182;
    pub const PLACED: usize = 183;
    pub const PLAN: usize = 184;
    pub const PROJECT: usize = 185;
    pub const PROJECTS: usize = 186;
    pub const PULL_REQUEST_APPROVED: usize = 187;
    pub const PULL_REQUEST_CLOSED: usize = 188;
    pub const PULL_REQUEST_COMMENTED: usize = 189;
    pub const PULL_REQUEST_CONFLICTED: usize = 190;
    pub const PULL_REQUEST_MERGED: usize = 191;
    pub const PULL_REQUEST_OPENED: usize = 192;
    pub const PULL_REQUEST_PUSHED: usize = 193;
    pub const PUSH_REQUEST: usize = 194;
    pub const QUESTION: usize = 195;
    pub const RAN: usize = 196;
    pub const REFUSED: usize = 197;
    pub const REMOVED: usize = 198;
    pub const RESTRICTED: usize = 199;
    pub const RESUME: usize = 200;
    pub const RETRY: usize = 201;
    pub const REVIEW: usize = 202;
    pub const REVIEW_REQUESTED: usize = 203;
    pub const REVIEW_DRAFT: usize = 204;
    pub const ROLE: usize = 205;
    pub const RUN: usize = 206;
    pub const SAME: usize = 207;
    pub const SCOPE: usize = 208;
    pub const SCRATCH: usize = 209;
    pub const SEARCH: usize = 210;
    pub const SET: usize = 211;
    pub const SETTING: usize = 212;
    pub const SETTLED: usize = 213;
    pub const SETUP: usize = 214;
    pub const SEVERAL: usize = 215;
    pub const SIGN_IN: usize = 216;
    pub const SMALL_CHANGE: usize = 217;
    pub const SSO: usize = 218;
    pub const STARTED: usize = 219;
    pub const STARTING: usize = 220;
    pub const STEP: usize = 221;
    pub const STEP_RESULT: usize = 222;
    pub const STOPPED: usize = 223;
    pub const TAKEN: usize = 224;
    pub const TASK: usize = 225;
    pub const TASK_ASK: usize = 226;
    pub const TELL: usize = 227;
    pub const TOOL_CALL: usize = 228;
    pub const UNREADABLE: usize = 229;
    pub const UNSEEN: usize = 230;
    pub const USER_MESSAGE: usize = 231;
    pub const WAIT: usize = 232;
    pub const WAITING_2: usize = 233;
    pub const WAITS: usize = 234;
    pub const WEEK: usize = 235;
    pub const WHOLE: usize = 236;
    pub const WORKSPACE: usize = 237;
}
