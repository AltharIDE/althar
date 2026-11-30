/*
 * The domain's vocabularies: the fixed sets of kinds and states that data
 * arrives in and components branch on. String enums, so values read the
 * same in data, stories and the DOM. Branch on them with an exhaustive
 * switch (see `unreachable`), so adding a member is a compile error
 * wherever it is not yet handled.
 */

/** Where something the agent listens to lives. */
export enum SourceKind {
  GitHub = 'github',
  GitLab = 'gitlab',
  Bitbucket = 'bitbucket',
  Linear = 'linear',
  Jira = 'jira',
  Confluence = 'confluence',
  Trello = 'trello',
  ClickUp = 'clickup',
  Opsgenie = 'opsgenie',
  Statuspage = 'statuspage',
  Loom = 'loom',
  /** Checks on a change, from whatever runs them. */
  Ci = 'ci',
}

/** A line of a diff. */
export enum DiffLineKind {
  /** The `@@` line that starts a run of changes. */
  Hunk = 'hunk',
  /** Unchanged, shown around the change. */
  Context = 'context',
  Added = 'added',
  Removed = 'removed',
}

/** Who made a model; decides its mark. A model from a lab not listed here shows no mark. */
export enum Lab {
  Anthropic = 'anthropic',
  OpenAI = 'openai',
  Google = 'google',
  Meta = 'meta',
  Mistral = 'mistral',
  DeepSeek = 'deepseek',
  XAI = 'xai',
  Alibaba = 'alibaba',
  Moonshot = 'moonshot',
  Zai = 'zai',
  MiniMax = 'minimax',
  Cohere = 'cohere',
  Microsoft = 'microsoft',
  Amazon = 'amazon',
  Nvidia = 'nvidia',
  IBM = 'ibm',
  Perplexity = 'perplexity',
  AI21 = 'ai21',
  Baidu = 'baidu',
  ByteDance = 'bytedance',
  Tencent = 'tencent',
  StepFun = 'stepfun',
  HuggingFace = 'huggingface',
  Ai2 = 'ai2',
  Liquid = 'liquid',
  Reka = 'reka',
  NousResearch = 'nousresearch',
  Inflection = 'inflection',
}

/**
 * What a tool call did. ACP's kinds, one for one (its execute is Run), and
 * finer kinds a consumer may pick from the tool's name where ACP has only one:
 * List and Create are reads and edits, Mcp, Agent, PullRequest, Comment and
 * Push are calls out. Anything else is Other, never a guess.
 */
export enum ToolKind {
  Read = 'read',
  List = 'list',
  Search = 'search',
  Edit = 'edit',
  Create = 'create',
  Delete = 'delete',
  Move = 'move',
  Run = 'run',
  Think = 'think',
  Fetch = 'fetch',
  Mcp = 'mcp',
  Agent = 'agent',
  PullRequest = 'pr',
  Comment = 'comment',
  Push = 'push',
  Skill = 'skill',
  Other = 'other',
}

/** A tool call's progress. ACP's pending and in progress are both Running. */
export enum ToolState {
  Running = 'running',
  Done = 'done',
  /** It ran and did not succeed. The only state drawn in red. */
  Failed = 'failed',
  /** It never ran: you, a rule or the lead said no. */
  Declined = 'declined',
  /** It was stopped part way, with the turn. */
  Cancelled = 'cancelled',
}

/** What you told a task that couldn't finish to do. */
export enum StuckAnswer {
  /** Told the lead what to do instead. */
  Told = 'told',
  /** Handed the step to another agent. */
  Retried = 'retried',
  /** Ran the step again as it was: one Althar does itself, such as opening the pull request. */
  Again = 'again',
  Abandoned = 'abandoned',
}

/** What you told work a usage limit paused to do. */
export enum LimitAnswer {
  /** Moved it to another model now. */
  Moved = 'moved',
  /** Kept its place until the reset. */
  Waiting = 'waiting',
  /** Tried the same agent again, as one that didn't say when it resets may be back. */
  Again = 'again',
  /** Went on without the step: a review, skipped. */
  Skipped = 'skipped',
}

/** A step of a task's graph. */
export enum StepState {
  Started = 'started',
  Running = 'running',
  Done = 'done',
  Stopped = 'stopped',
}

/** How much a review finding matters. */
export enum Severity {
  High = 'high',
  Medium = 'medium',
  Low = 'low',
}

/** What a review step concluded. */
export enum Verdict {
  Pass = 'pass',
  Changes = 'changes',
  Blocked = 'blocked',
}

/** What a piece of evidence is: what a lead shows to say its change does what it should. */
export enum EvidenceKind {
  Screenshot = 'screenshot',
  Recording = 'recording',
  Command = 'command',
  TestRun = 'test_run',
  Response = 'response',
  Log = 'log',
  Note = 'note',
}

/**
 * Where a review finding stands. The lead settles findings by default: it
 * fixes what holds and sets aside what does not. A finding reaches you when
 * the lead cannot settle it, or when the project says every one should.
 */
export enum FindingState {
  /** Raised and not settled. */
  Open = 'open',
  /** The lead cannot settle it: it waits on you. */
  Yours = 'yours',
  /** You asked the lead to fix it. */
  ToFix = 'tofix',
  /** You told the lead what to do instead. */
  Told = 'told',
  /** You left it to the lead. */
  Lead = 'lead',
  Fixed = 'fixed',
  /** The lead set it aside, with a reason. */
  Aside = 'aside',
  /** You dismissed it. */
  Dismissed = 'dismissed',
}

/** How review findings reach you: a project setting. */
export enum FindingsReach {
  /** Only when the lead cannot settle one. */
  Stuck = 'stuck',
  /** Every finding, before the lead acts. */
  All = 'all',
  /** Every finding at first, then fewer as you agree with the lead. */
  Learn = 'learn',
}

/** A node of a task's graph, as a graph change shows it. */
export enum GraphNodeState {
  Done = 'done',
  Now = 'now',
  Next = 'next',
  /** Added by the change; dashed until it runs. */
  Added = 'added',
  /** A stopped attempt, which stays, hollow. */
  Stopped = 'stopped',
  /** It waits on you: a permission, a question, or a step that needs you. */
  Waiting = 'waiting',
  /** It waits for an agent: a free place on this machine, or one back from its usage limit. */
  Held = 'held',
  /** A change to the steps that waits for your say; dashed, in your colour, until you answer it. */
  Proposed = 'proposed',
}

/** Your answer to a graph change that needs more than the run was given. */
export enum GraphAnswer {
  Apply = 'apply',
  Keep = 'keep',
}

/** Where a running task stands, on its card. */
export enum TaskStatus {
  Running = 'running',
  /** Something in it waits on you. */
  Yours = 'you',
  Done = 'done',
  /** Held for a usage limit. */
  Paused = 'paused',
  /** Waits for a free agent: every one this machine runs at once is busy. It starts on its own. */
  Queued = 'queued',
  /** Stopped by you. */
  Stopped = 'stopped',
}

/**
 * How a task another waits for stands (tasks wait for their blockers): not
 * started yet, at work, stuck on you or stopped, in review, merged (its work
 * in, so it holds nothing up), or abandoned, when what waits for it waits on
 * you instead.
 */
export enum BlockerStands {
  Planned = 'planned',
  Working = 'working',
  Stuck = 'stuck',
  Review = 'review',
  Merged = 'merged',
  Abandoned = 'abandoned',
}

/**
 * What a task makes, read from what it has (DEV-96): a change ends in a pull
 * request of its own, or has commits; a review reads someone else's; any
 * other task is plain, and has no word on its card.
 */
export enum TaskKind {
  Change = 'change',
  Review = 'review',
  Plain = 'plain',
}

/** What a task does with its work when it is done. */
/**
 * Where a task works (ADR-091): Local, in each of its repositories' own
 * checkouts, where the person works, one task at a time; or a worktree of
 * its own, side by side with other tasks.
 */
export enum WorksIn {
  Local = 'checkout',
  Worktree = 'worktree',
}

export enum TaskEnd {
  DraftPr = 'draft',
  ReadyPr = 'ready',
  /** Push the branch; no PR. */
  PushOnly = 'none',
  /** Keep it on this computer: nothing pushed until the person ships it. */
  KeepHere = 'here',
}

/** Who answers a step's permission requests in a project. */
export enum PermissionPolicy {
  /** What no rule keeps is allowed: the always-ask list waits for you, the never list is refused. */
  Rules = 'rules',
  /** The coordinator decides within the project’s rules and asks you when unsure. */
  Coordinator = 'coordinator',
  /** Nothing asks; every request is still recorded. */
  AllowAll = 'all',
  /** Anything no rule covers waits for you. */
  Ask = 'ask',
}

/** What happens to a task when its runtime's account runs out. */
export enum LimitPolicy {
  /** Move to the strongest model with usage left. */
  Move = 'move',
  /** Keep its place and resume after the reset. */
  Wait = 'wait',
  Ask = 'ask',
}

/** A kind of request a project's rules know by what it does, whatever the command (ADR-013). */
export enum RuleKind {
  DefaultBranch = 'default-branch',
  ForcePush = 'force-push',
  /** Every branch, tags, or a pattern of branches. */
  ManyBranches = 'many-branches',
  /** A branch that isn't the task's own. */
  DeleteBranch = 'delete-branch',
  Deploy = 'deploy',
  /** Writing outside the task's worktree. */
  Outside = 'outside',
  /** Posting for the person on a pull request, an issue or another service (ADR-097). */
  Speak = 'speak',
}

/** Where a project's rules put a kind of request or a command, in the order a request meets them. */
export enum RulePlace {
  /** Refused outright, whoever would answer. */
  Never = 'never',
  /** Held for the person, whoever would answer. */
  Ask = 'ask',
  /** Let through without asking, short of the two before it. */
  Allow = 'allow',
  /** Left to what the project says of everything else. A command is never here. */
  Rest = 'rest',
}

/** How a command rule meets a command: by how it starts, or as the whole line. */
export enum CommandMatch {
  Prefix = 'prefix',
  Exact = 'exact',
}

/** An issue's workflow state, as issue trackers name them. */
export enum IssueStatus {
  Backlog = 'backlog',
  Todo = 'todo',
  InProgress = 'in_progress',
  Done = 'done',
  Cancelled = 'cancelled',
}

/** An issue's priority. */
export enum IssuePriority {
  None = 'none',
  Urgent = 'urgent',
  High = 'high',
  Medium = 'medium',
  Low = 'low',
}

/** Where an issue the coordinator drafted stands. */
export enum IssueDraftState {
  Pending = 'pending',
  /** Filed by the person, waiting before its tracker is asked: its turn on the account, or the time the tracker said. */
  Waiting = 'waiting',
  Filing = 'filing',
  Filed = 'filed',
  Failed = 'failed',
  /** Perhaps filed: the tracker's answer was lost, so it is looked at before filing it again. */
  Uncertain = 'uncertain',
  Discarded = 'discarded',
}

/** Where changes to issues stand: waiting on you, being applied, applied, not all applied, or discarded. */
export enum IssueChangesState {
  Pending = 'pending',
  Applying = 'applying',
  Applied = 'applied',
  /** Not all of it applied: each issue says why, and applying it again tries what didn't. */
  Failed = 'failed',
  Discarded = 'discarded',
}

/** Where a review a lead drafted of someone else's pull request stands. */
export enum ReviewDraftState {
  Pending = 'pending',
  Posting = 'posting',
  Posted = 'posted',
  Failed = 'failed',
  /** Perhaps posted: the host's answer was lost, so the pull request is looked at before posting it again. */
  Uncertain = 'uncertain',
  Discarded = 'discarded',
}

/** What a review says of a pull request as a whole. */
export enum ReviewVerdict {
  Comment = 'comment',
  Approve = 'approve',
  Changes = 'changes',
}

/** Why a pull request counts as from outside the team: its branch is on a fork, or its author isn't one of the repository's people. */
export enum Outside {
  Fork = 'fork',
  Author = 'author',
}

/** An entry of the agent's plan. */
export enum PlanState {
  Done = 'done',
  Running = 'running',
  Queued = 'queued',
}

/** What you attached to a message. */
export enum AttachmentKind {
  Image = 'image',
  File = 'file',
  Folder = 'folder',
  Paste = 'paste',
}

/** Where a message you sent stands with the agent. */
export enum Delivery {
  /** Read, or the agent was free when it arrived. */
  Delivered = 'delivered',
  /** Sent while the agent works: it waits until the agent is done with what it is doing. */
  Queued = 'queued',
  /** Sent now, while the agent works: it is stopping at a safe point to read it. */
  Interrupting = 'interrupting',
  /** No agent is on its way to read it: the one started for it couldn't start. It waits for you to send it again. */
  NotSent = 'not-sent',
}

/** How far a permission reaches when you allow it always. */
export enum PermissionScope {
  /** Commands that start the same way: `bun test *`. */
  Prefix = 'prefix',
  /** This exact command. */
  Exact = 'exact',
  /** Everything of the request's kind, as the request describes it: anything that reaches staging. */
  Kind = 'kind',
}

/** An answer to a permission: ACP's four option kinds. */
export enum Decision {
  AllowOnce = 'allow_once',
  AllowAlways = 'allow_always',
  /** ACP's reject once. */
  Deny = 'deny',
  /** ACP's reject always: saved as a rule, like an always-allow. */
  DenyAlways = 'deny_always',
}

/** Who allowed a request without asking you. */
export enum AllowedBy {
  Rule = 'rule',
  Lead = 'lead',
}

/** For the default branch of an exhaustive switch: TypeScript fails the build if a member is unhandled. */
export function unreachable(value: never): never {
  throw new Error(`Unhandled value: ${String(value)}`)
}

/** One step on a task's track. */
export enum TrackStep {
  Done = 'done',
  /** The step it is on. */
  Now = 'now',
  /** Reached before, then sent back. */
  Seen = 'seen',
  Next = 'next',
}

/** The board's lanes, in the order work moves through them. */
export enum BoardLane {
  /** Handed out, not started. */
  Next = 'next',
  Running = 'running',
  /** A call only you can make. */
  Yours = 'you',
  Settled = 'settled',
}

/** Why a planned task has not started. */
export enum Wait {
  /** It starts after another task. */
  After = 'after',
  /** The project's workers are all busy. */
  Workers = 'workers',
  /** It is held on a call of yours. */
  You = 'you',
}

/** Where a task a search found stands, in a word. */
export enum FoundState {
  /** Its plan waits to start. */
  Planned = 'planned',
  Running = 'running',
  /** A call in it waits on you. */
  Yours = 'you',
  /** Done, waiting for you to accept it. */
  Ready = 'ready',
  /** Finished, not a change, and kept for later: out of Needs you as it is. */
  Kept = 'kept',
  Stopped = 'stopped',
  Merged = 'merged',
  /** Settled without a merge to show for it. */
  Done = 'done',
  Abandoned = 'abandoned',
}

/** What a piece of settled work came to. */
export enum Outcome {
  Merged = 'merged',
  /** Finished, without a merge to show for it: a conversation that ended, a change taken some other way. */
  Done = 'done',
  /** A question, answered; nothing built. */
  Answered = 'answered',
  /** A document, no code. */
  Artifact = 'artifact',
  /** Something the project now knows. */
  Knowledge = 'knowledge',
  /** Given up on; the reasoning kept. */
  Abandoned = 'abandoned',
}

/** Where a push the lead asked the person for stands. */
export enum PushState {
  /** Waiting for the person to push. */
  Open = 'open',
  Pushed = 'pushed',
  /** The lead asked again, with more, further down. */
  Replaced = 'replaced',
  /** Its pull request was merged or closed first. */
  Closed = 'closed',
}

/** Why what is on the branch now can't go up, where it changed since the lead asked. */
export enum PushBlocked {
  /** The branch no longer has what the pull request has: a push would need forcing. */
  Rewritten = 'rewritten',
  /** The pull request has commits the branch doesn't, pushed from elsewhere. */
  Behind = 'behind',
  /** Althar can't tell what the pull request has. */
  Unknown = 'unknown',
}

/** Where a task's change stands. */
export enum ChangeState {
  /** A draft pull request: still being checked. */
  Draft = 'draft',
  /** Every check passed; waiting for you to accept it. */
  Ready = 'ready',
  Merged = 'merged',
  /** Accepted, and in its branch's merge queue: its host merges it once the queue's checks pass. */
  Queued = 'queued',
  /** Ended on its branch, with no pull request: it merges on this Mac when you accept it. */
  Branch = 'branch',
}

/** One check on a change. */
export enum CheckState {
  Passed = 'passed',
  Running = 'running',
  /** Held on a call of yours. */
  Held = 'held',
  Queued = 'queued',
  Failed = 'failed',
  /** Never ran; the host counts it as met. */
  Skipped = 'skipped',
}

/** The project window's views of its work. */
export enum Room {
  /** The conversation with the coordinator. */
  Talk = 'talk',
  Board = 'board',
  /** The conversation and the board side by side. */
  Both = 'both',
  /** The work that starts by itself, on a schedule: the project's automations, each opening as its own page. */
  Automations = 'automations',
  /** What the project's agents made to keep (ADR-104), every lead's and the coordinator's: its canvases today, more kinds later. */
  Artifacts = 'artifacts',
  /** The project's settings, in place of its work. */
  Settings = 'settings',
}

/**
 * One time an automation ran, or didn't, as its mark says it: starting (its
 * task being made), running, made something, nothing to do, failed, missed
 * (the Mac slept past its window), or skipped (paused, busy, its last run
 * still going, too many of its pull requests open).
 */
export enum AutomationRunState {
  Starting = 'starting',
  Running = 'running',
  NeedsYou = 'needs-you',
  Made = 'made',
  Nothing = 'nothing',
  Failed = 'failed',
  Missed = 'missed',
  Skipped = 'skipped',
}

/** Where an agent runtime on this machine stands, as Althar last found it. */
export enum RuntimeState {
  Ready = 'ready',
  /** Asking the runtime who it is signed in as, and what version it is. */
  Checking = 'checking',
  /** Its own login is open, in the browser or a terminal. */
  SigningIn = 'signing-in',
  SignedOut = 'signed-out',
  /** Its account has used its allowance until a reset. */
  OutOfUsage = 'out-of-usage',
  /** Not installed here. */
  Missing = 'missing',
  /** Althar is downloading it, at the person's asking, and checking it before it runs. */
  Installing = 'installing',
  /** Older than the versions Althar works with. */
  Outdated = 'outdated',
  /** Althar couldn't check it this time; the others are checked all the same. */
  Unchecked = 'unchecked',
}

/** How this device gets at a project's source. */
export enum SourceOrigin {
  /** A folder already on this device, used as it is. */
  Existing = 'existing',
  /** Cloned into Althar's own folder on this device. */
  Clone = 'clone',
  /** Part of the project, not yet on this device. */
  Later = 'later',
}

/** What a repository is to its project. Tasks and the coordinator are told it. */
export enum RepositoryRole {
  Service = 'service',
  Frontend = 'frontend',
  Infrastructure = 'infrastructure',
  Library = 'library',
  Docs = 'docs',
  Other = 'other',
}

/** Where a fork's tasks' work goes. */
export enum ChangeTarget {
  /** Pull requests on the repository it was forked from, from the fork's branches. */
  Upstream = 'upstream',
  /** Branches and pull requests on the fork itself. */
  Fork = 'fork',
  /** Branches and pull requests on the repository it was forked from, where the person can push there. */
  UpstreamBranch = 'upstream_branch',
}

/** Whether Althar reaches the code host a repository's work goes to, as the person's sign-in there stands. */
export enum HostReach {
  /** Signed in: Althar opens the pull requests there, and brings their checks and reviews back. */
  Connected = 'connected',
  /** A host Althar connects to, not connected: branches push with the person's own git. */
  NotConnected = 'not-connected',
  /** Connected once; its sign-in stopped working, and it needs signing in again. */
  SignInAgain = 'sign-in-again',
  /** A host Althar doesn't know, so it can't be connected: branches push with the person's own git. */
  Unknown = 'unknown',
}

/** A way an agent's account signs in. */
export enum SignInWay {
  /** The agent's own sign-in, opened in the browser on this machine, which comes back to it by itself. */
  Browser = 'browser',
  /** The agent's own sign-in command, run in a terminal, which may open the browser itself. */
  Terminal = 'terminal',
  /** A one-time code, approved in any browser, profile or device. */
  Code = 'code',
  /** An API key, billed per use to the key's account. */
  Key = 'key',
  /** The provider's console account, signed in through the browser and billed per use. */
  Console = 'console',
  /** A folder the agent already signed in with: one an account switcher made, or one the person chooses. */
  Folder = 'folder',
}

/** Whether a connection can do something Althar needs of it, as its check found. */
export enum CanState {
  Can = 'can',
  Cannot = 'cannot',
  /** The service doesn't say, and only writing would tell. */
  Unknown = 'unknown',
  /** Being asked now. */
  Checking = 'checking',
  /** Not asked yet. */
  Waiting = 'waiting',
}

/** What stands between pressing the microphone and dictating, the first time or when something is in the way. */
export enum DictationSetup {
  /** No speech model on this machine yet: it offers to download one. */
  Offer = 'offer',
  /** The system is asking whether Althar may use the microphone. */
  Asking = 'asking',
  /** The speech model is coming down. */
  Downloading = 'downloading',
  /** It has come down and is being checked and loaded. */
  Preparing = 'preparing',
  /** The download stopped partway; it carries on from there. */
  Stopped = 'stopped',
  /** There isn't room on the disk for the speech model. */
  NoRoom = 'noRoom',
  /** The microphone was refused; only the system's settings can change that. */
  Denied = 'denied',
  /** There is no microphone to listen with. */
  NoMicrophone = 'noMicrophone',
  /** What was said couldn't be written down; the recording is kept to try again. */
  Failed = 'failed',
}

/** Where Althar shows while the person works in another app, as the system it runs on has room for it. */
export enum EdgeSpot {
  /** Round a Mac's notch, as an island. */
  Island = 'island',
  /** Its mark in the menu bar of a Mac with a notch, which it leaves alone. */
  MenuBesideNotch = 'menuBesideNotch',
  /** Its mark in the menu bar of a Mac without a notch. */
  MenuBar = 'menuBar',
  /** Its mark in Windows' system tray, beside the clock. */
  WindowsTray = 'windowsTray',
  /** Its mark in the tray at the end of a Linux desktop's top bar. */
  LinuxTray = 'linuxTray',
  /** Nowhere but its own window: a desktop with no tray. */
  WindowOnly = 'windowOnly',
}

/** How hard the system works to find memory, as macOS says it: the honest sign memory is short, since a Mac keeps it full of cache on purpose. */
export enum MemoryPressure {
  Normal = 'normal',
  /** It compresses memory to make room. */
  Warning = 'warning',
  /** It moves memory to disk, and everything runs slower. */
  Critical = 'critical',
}

/** A stop on a Ship's route, in the order it takes them. */
export enum ShipStop {
  /** Its reviewer reads what waits, and the lead settles what it finds. */
  Review = 'review',
  /** What waits goes up to its pull request, or opens one. */
  Push = 'push',
  /** Its pull request is marked ready for review. */
  Ready = 'ready',
  /** Its pull request merges, once the checks main requires pass. */
  Merge = 'merge',
}

/** How far a Ship goes: the last stop it takes. */
export enum ShipFar {
  /** As far as a push: a draft stays one. */
  Push = 'push',
  /** Ready for review. */
  Ready = 'ready',
  /** Merged. */
  Merge = 'merge',
}

/** Where a task's use of this computer stands. */
export enum ComputerPhase {
  /** It asks the person for apps, windows or the desktop, and waits. */
  Asking = 'asking',
  /** It uses what it was allowed. */
  Active = 'active',
  /** The person took over: it waits until they hand it back. */
  Paused = 'paused',
  /** It ended: released, stopped, declined or expired. */
  Stopped = 'stopped',
}
