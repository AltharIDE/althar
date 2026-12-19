import { Schema } from 'effect'

/*
 * The model's vocabularies: every state and kind the store records. The words
 * are the architecture's, not the interface's (see docs/glossary.md). The
 * store checks each column against the same list, and a test keeps the two in
 * step.
 */

export const ActorKind = Schema.Literals(['person', 'agent', 'system'])
export type ActorKind = typeof ActorKind.Type

export const RepositoryAccess = Schema.Literals(['read', 'write', 'observe'])
export type RepositoryAccess = typeof RepositoryAccess.Type

/** What a repository is to its project, as the person or the reading said. Tasks and the coordinator are told it. */
export const RepositoryRole = Schema.Literals(['service', 'frontend', 'infrastructure', 'library', 'docs', 'other'])
export type RepositoryRole = typeof RepositoryRole.Type

/**
 * Where a fork's tasks' work goes: pull requests on the repository it was forked from, from the fork's branches; on the fork; or
 * branches and pull requests both on the repository it was forked from, where the person can push there (ADR-085).
 */
export const ChangeTarget = Schema.Literals(['upstream', 'fork', 'upstream_branch'])
export type ChangeTarget = typeof ChangeTarget.Type

export const LocationKind = Schema.Literals(['existing', 'managed'])
export type LocationKind = typeof LocationKind.Type

export const LocationState = Schema.Literals(['ready', 'needs_access', 'changed', 'unavailable'])
export type LocationState = typeof LocationState.Type

export const TaskState = Schema.Literals(['draft', 'open', 'done', 'abandoned'])
export type TaskState = typeof TaskState.Type

/** A plan the coordinator proposes before a task starts. */
export const PlanState = Schema.Literals(['proposed', 'accepted', 'replaced', 'declined'])
export type PlanState = typeof PlanState.Type

/** A run's logical state. `suspended` is Stopped on screen, and what an abandoned task's run was on stays suspended, for reopening. */
export const RunState = Schema.Literals(['admitted', 'running', 'suspended', 'succeeded', 'failed', 'cancelled'])
export type RunState = typeof RunState.Type

export const RunAttemptState = Schema.Literals(['active', 'succeeded', 'failed', 'cancelled', 'interrupted'])
export type RunAttemptState = typeof RunAttemptState.Type

export const FolderState = Schema.Literals(['preparing', 'ready', 'published', 'cleaned', 'failed', 'away'])
export type FolderState = typeof FolderState.Type

/**
 * Where a task works (ADR-091): a worktree of its own, or its repository's own checkout on this device, where the person works,
 * held by one task at a time. Local on screen. A project's default for new tasks, a plan's choice, and each folder's kind.
 */
export const WorksIn = Schema.Literals(['worktree', 'checkout'])
export type WorksIn = typeof WorksIn.Type

/**
 * What a folder is (a task is a conversation plus parts, "The folder moves up"): a worktree, its own branch, kept; the
 * person's checkout (Local); or a copy, a checkout detached at a commit that keeps nothing.
 */
export const FolderKind = Schema.Literals(['worktree', 'checkout', 'copy'])
export type FolderKind = typeof FolderKind.Type

/**
 * Another tool, whose work a project brings in (docs/decisions/folders-and-runs.md, "Bringing in other tools' work"): one
 * that makes worktrees and keeps a setup for them, an agent whose conversations are on this computer, or `hand`, a
 * worktree nobody's tool claims, made by the person.
 */
export const OtherTool = Schema.Literals(['conductor', 'orca', 't_three_code', 'paradev', 'cursor', 'codex', 'claude_code', 'hand'])
export type OtherTool = typeof OtherTool.Type

/** What is brought in from another tool: a worktree, as a task in place; its setup, as a repository's; a conversation. */
export const BroughtKind = Schema.Literals(['worktree', 'setup', 'conversation'])
export type BroughtKind = typeof BroughtKind.Type

export const ExecutionState = Schema.Literals(['running', 'succeeded', 'failed', 'cancelled'])
export type ExecutionState = typeof ExecutionState.Type

export const GraphRevisionCause = Schema.Literals(['materialized', 'patch'])
export type GraphRevisionCause = typeof GraphRevisionCause.Type

/** The node types of docs/architecture/05. */
export const NodeType = Schema.Literals([
  'deterministic_action',
  'agent',
  'integration',
  'human_decision',
  'condition',
  'bounded_map',
  'join',
  'verification',
  'compensation',
  'subworkflow',
  'bounded_loop',
])
export type NodeType = typeof NodeType.Type

export const NodeState = Schema.Literals(['pending', 'ready', 'running', 'succeeded', 'failed', 'skipped', 'cancelled', 'uncertain'])
export type NodeState = typeof NodeState.Type

export const ThreadKind = Schema.Literals(['coordinator', 'task', 'step'])
export type ThreadKind = typeof ThreadKind.Type

/** What a thread item is: a normalized entry of the conversation record. */
export const ThreadItemKind = Schema.Literals([
  'user_message',
  'agent_message',
  'agent_thought',
  'tool_call',
  'plan',
  'step_result',
  'notice',
  /** A task in the coordinator's thread: its plan, then its card. Althar posts it. */
  'task',
  /** Something heard from outside, written by someone else: a comment on the task's pull request, its checks. */
  'arrival',
  /** A question an agent asks the person, answered where it is. */
  'question',
  /** A run of the project Althar started, in the thread it was asked for in. Althar posts it and keeps it current. */
  'run',
  /** An issue the coordinator drafted, in its thread: the person files it, changes it or discards it there. Althar posts it. */
  'issue_draft',
  /** Althar setting up a task's worktree, in the task's thread, before its lead starts. Althar posts it and keeps it current. */
  'setup',
  /** The lead asking the person to push its new commits to the task's pull request. Althar posts it and keeps it current. */
  'push_request',
  /** A review the lead drafted of someone else's pull request, in the task's thread: the person posts it, changes it or discards it there. */
  'review_draft',
  /**
   * Changes to issues on the person's trackers, in the thread of whoever
   * proposed them: a card the person applies or discards, or, applied
   * already (a comment, a link, or a change the project lets through), a line.
   */
  'issue_changes',
  /** An automation the coordinator proposed or changed, or asks the person to resume or run now, in its thread: the person turns it on there. Althar posts it and keeps it current. */
  'automation',
  /** Pictures a lead showed the person, with their captions, at any time: Althar keeps them, and they stay when its worktree goes. */
  'pictures',
  /** The coordinator asking the person to stop, hold, restart or settle a task, where no message of theirs asked it to: one button, pressed there. Althar posts it and keeps it current. */
  'task_ask',
  /** An agent's change to a setting, with Undo; or, where it loosens what asks, a card the person presses (ADR-097). Althar posts it and keeps it current. */
  'setting',
  /** A change of a few lines on the fast lane: what its one-step path skipped, each step with its time, and Merge. Althar posts it and keeps it current. */
  'small_change',
  /** Auto moving a task's lead to a lighter model because the plan is nearly out, with the way back. Althar posts it and keeps it current. */
  'model_move',
  /** A version of one of the project's canvases an agent published (ADR-104): its name, title and version, which open it beside the conversation. Althar posts it. */
  'canvas',
  /** The merge line for a branch, in the thread of whoever asked for the merges: one card listing each pull request with where it stands. Althar posts it and keeps it current. */
  'merge_line',
  /** An artifact in the thread that started it (ADR-104): a picture of it, drawing, then its latest; a later version arriving as one of its own. Althar posts it. */
  'artifact',
])
export type ThreadItemKind = typeof ThreadItemKind.Type

/** How a message written during a turn is delivered (docs/architecture/01). */
export const InputDisposition = Schema.Literals(['after_current', 'interrupt_and_continue', 'supersede_pending', 'cancel_run'])
export type InputDisposition = typeof InputDisposition.Type

/** Where something the person said stands: waiting its turn, given to the agent, replaced, or taken back before it went. */
export const UserInputState = Schema.Literals(['queued', 'delivered', 'superseded', 'withdrawn', 'noted'])
export type UserInputState = typeof UserInputState.Type

export const TurnDeliveryState = Schema.Literals(['pending', 'delivered', 'completed', 'interrupted', 'interruption_uncertain', 'failed'])
export type TurnDeliveryState = typeof TurnDeliveryState.Type

export const InstallationStatus = Schema.Literals(['supported', 'degraded', 'blocked', 'missing'])
export type InstallationStatus = typeof InstallationStatus.Type

export const AuthMode = Schema.Literals(['vendor_cli', 'api_key', 'oauth', 'enterprise', 'workload'])
export type AuthMode = typeof AuthMode.Type

export const AccountState = Schema.Literals(['ok', 'warning', 'limited'])
export type AccountState = typeof AccountState.Type

export const AccountStatusSource = Schema.Literals(['error', 'side_channel'])
export type AccountStatusSource = typeof AccountStatusSource.Type

export const ProcessPurpose = Schema.Literals(['agent', 'verify', 'setup', 'git', 'other', 'probe', 'run'])
export type ProcessPurpose = typeof ProcessPurpose.Type

/** `launching` is written before the process is spawned, so a crash in between still leaves a trace to reconcile. */
export const ProcessState = Schema.Literals(['launching', 'running', 'exited', 'killed', 'unknown'])
export type ProcessState = typeof ProcessState.Type

/** ACP's tool kinds. */
export const ToolKind = Schema.Literals(['read', 'edit', 'delete', 'move', 'search', 'execute', 'think', 'fetch', 'switch_mode', 'other'])
export type ToolKind = typeof ToolKind.Type

export const PermissionRequestState = Schema.Literals(['open', 'decided', 'cancelled'])
export type PermissionRequestState = typeof PermissionRequestState.Type

/**
 * What was decided. `allow` and `reject` answer a permission request; `fix`,
 * `answer` and `dismiss` answer a finding or a question. The option sent to the
 * agent is recorded apart, and is never an "always" option (ADR-007).
 */
export const DecisionOutcome = Schema.Literals(['allow', 'reject', 'answer', 'fix', 'dismiss'])
export type DecisionOutcome = typeof DecisionOutcome.Type

/**
 * How far a permission decision reaches: this request only, the rest of the
 * turn (when the agent offers nothing narrower), or a rule for later ones.
 */
export const DecisionScope = Schema.Literals(['once', 'turn', 'rule'])
export type DecisionScope = typeof DecisionScope.Type

export const FindingSeverity = Schema.Literals(['blocking', 'major', 'minor', 'nit'])
export type FindingSeverity = typeof FindingSeverity.Type

/** A review finding: open until the lead fixes it or sets it aside, or a person dismisses it. */
export const FindingState = Schema.Literals(['open', 'fixed', 'set_aside', 'dismissed'])
export type FindingState = typeof FindingState.Type

/** Why Althar recorded what code a folder held. */
export const SnapshotReason = Schema.Literals(['node_started', 'node_ended', 'switch', 'interrupt'])
export type SnapshotReason = typeof SnapshotReason.Type

/**
 * Why a node attempt is held without needing a person: `machine_busy` waits for a place among the agents this machine runs at
 * once; `checkout`, a Local task's first step, for its repository's checkout (ADR-091).
 */
export const HoldReason = Schema.Literals(['usage_limit', 'agent_unavailable', 'machine_busy', 'checkout', 'external'])
export type HoldReason = typeof HoldReason.Type

export const AttentionKind = Schema.Literals([
  'permission',
  'question',
  'stuck',
  'plan',
  'graph_patch',
  'usage_limit',
  'review_disagreement',
  'checkout',
])
export type AttentionKind = typeof AttentionKind.Type

export const AttentionState = Schema.Literals(['open', 'answered', 'expired', 'withdrawn'])
export type AttentionState = typeof AttentionState.Type

export const ChangeSetState = Schema.Literals(['open', 'published', 'abandoned'])
export type ChangeSetState = typeof ChangeSetState.Type

export const PullRequestState = Schema.Literals(['none', 'draft', 'ready', 'merged', 'closed'])
export type PullRequestState = typeof PullRequestState.Type

export const WorkItemState = Schema.Literals(['pending', 'claimed', 'done', 'failed', 'uncertain'])
export type WorkItemState = typeof WorkItemState.Type

export const MutationState = Schema.Literals(['intended', 'confirmed', 'failed', 'uncertain'])
export type MutationState = typeof MutationState.Type

/** The code hosts and trackers Althar connects to (docs/architecture/06). Cloud and Data Center are separate products. */
export const ConnectionProduct = Schema.Literals([
  'github',
  'gitlab',
  'bitbucket_cloud',
  'bitbucket_dc',
  'linear',
  'jira_cloud',
  'jira_dc',
  'trello',
  'clickup',
])
export type ConnectionProduct = typeof ConnectionProduct.Type

/** How a person signed in to a service: its device flow, its browser sign-in with PKCE, or a token they pasted. */
export const ConnectionAuth = Schema.Literals(['device_flow', 'pkce', 'token'])
export type ConnectionAuth = typeof ConnectionAuth.Type

/** The command-line tool whose sign-in a connection's token was copied from, or none, where it was signed in otherwise. */
export const ConnectionCli = Schema.Literals(['gh', 'glab', 'none'])
export type ConnectionCli = typeof ConnectionCli.Type

/** Whether a connection works: ready, needing its person to sign in again, or removed. */
export const ConnectionState = Schema.Literals(['ready', 'reauth_required', 'removed'])
export type ConnectionState = typeof ConnectionState.Type

/** What a task's external link points at: the issue it came from, a change it opened, or someone else's change it reviews. */
export const ExternalKind = Schema.Literals(['issue', 'change', 'review'])
export type ExternalKind = typeof ExternalKind.Type

/**
 * Where an issue the coordinator drafted stands: waiting on the person,
 * filed by them and waiting its turn on its tracker's account or for the
 * tracker's limit to reset (nothing of it sent yet), being filed, filed, not
 * filed for a reason the tracker gave, perhaps filed (its answer was lost,
 * so the tracker is looked at before filing it again), or discarded.
 */
export const IssueDraftState = Schema.Literals(['pending', 'waiting', 'filing', 'filed', 'failed', 'uncertain', 'discarded'])
export type IssueDraftState = typeof IssueDraftState.Type

/**
 * Where changes to issues stand: waiting on the person, being applied,
 * applied, not all applied (each issue says why; applying again is safe,
 * since a change made twice changes nothing more), or discarded.
 */
export const IssueChangeState = Schema.Literals(['pending', 'applying', 'applied', 'failed', 'discarded'])
export type IssueChangeState = typeof IssueChangeState.Type

/**
 * Where a review the lead drafted of someone else's pull request stands:
 * waiting on the person, being posted, posted, not posted for a reason the
 * host gave, perhaps posted (its answer was lost, so the pull request is
 * looked at before posting it again), or discarded.
 */
export const ReviewDraftState = Schema.Literals(['pending', 'posting', 'posted', 'failed', 'uncertain', 'discarded'])
export type ReviewDraftState = typeof ReviewDraftState.Type

/**
 * Where an automation stands (docs/plans/automations.md): proposed, waiting
 * for the person to turn it on, which a change they didn't make puts it back
 * to; on; paused, by the person or by itself; or deleted.
 */
export const AutomationState = Schema.Literals(['proposed', 'on', 'paused', 'deleted'])
export type AutomationState = typeof AutomationState.Type

/** Who paused an automation: the person, or the automation itself, once its runs kept failing. */
export const AutomationPausedBy = Schema.Literals(['person', 'itself'])
export type AutomationPausedBy = typeof AutomationPausedBy.Type

/** What made an automation run once: its schedule's time, or the person asking it to run now. */
export const AutomationOccurrenceCause = Schema.Literals(['schedule', 'now'])
export type AutomationOccurrenceCause = typeof AutomationOccurrenceCause.Type

/**
 * One time an automation ran, or didn't: starting (its task being made),
 * running (its task under way), made something, nothing to do (it found
 * nothing, so no task), failed, missed (the computer was asleep or Althar closed
 * past its window), or skipped (paused, busy, its last run still going, or
 * too many of its pull requests open).
 */
export const AutomationOccurrenceState = Schema.Literals(['starting', 'running', 'made', 'nothing', 'failed', 'missed', 'skipped'])
export type AutomationOccurrenceState = typeof AutomationOccurrenceState.Type

/** What a review says of a pull request as a whole: approve it, ask for changes, or only comment. */
export const ReviewVerdict = Schema.Literals(['approve', 'changes', 'comment'])
export type ReviewVerdict = typeof ReviewVerdict.Type

/**
 * Where a lead resolving a conflict on its own stands (docs/architecture/06):
 * at it (or at fixing the checks that failed on it), pushed and waiting for
 * the pull request's checks, done, or given back to the person, who settles
 * it or asks again.
 */
export const ConflictResolutionState = Schema.Literals(['resolving', 'checking', 'resolved', 'failed'])
export type ConflictResolutionState = typeof ConflictResolutionState.Type

/** What an artifact is, which decides how long it is kept: a command's output is a log, a picture an agent hands back an image. */
export const ArtifactKind = Schema.Literals([
  'brief',
  'message',
  'transcript',
  'patch',
  'log',
  'report',
  'findings',
  'summary',
  'other',
  'image',
  /** A file of a canvas's version, or the manifest that lists them (ADR-104): kept until the person deletes the canvas. */
  'canvas',
])
export type ArtifactKind = typeof ArtifactKind.Type

export const Sensitivity = Schema.Literals(['normal', 'may_contain_secrets'])
export type Sensitivity = typeof Sensitivity.Type

/** The aggregates whose changes are recorded and fed to clients. */
export const AggregateType = Schema.Literals([
  'errand',
  'followed_pull',
  'project',
  'task',
  'task_plan',
  'run',
  'run_attempt',
  'folder',
  'workflow_execution',
  'node',
  'node_attempt',
  'thread',
  'thread_item',
  'user_input',
  'turn_delivery',
  'provider_session',
  'permission_request',
  'attention_request',
  'decision',
  'finding',
  'change_set',
  'mutation_receipt',
  'agent_installation',
  'account_status',
  'connection',
  'external_link',
  'policy',
  'agent_account',
  'issue_draft',
  'conflict_resolution',
  'project_note',
  'review_draft',
  'issue_change',
  'automation',
  'automation_occurrence',
  'skill',
  'setting',
  'canvas',
  /** What the person decided of a repository's agent settings file (DEV-280). */
  'repository_trust',
  /** A task's card, as its board shows it, came out different as a change of the task was recorded (Queries' `cards`). */
  'card',
  /** The person's preferences of agents and models: one turned off, a model's default effort (0124). */
  'model_preference',
  /** A preset: a built-in one tuned or reset, or one of the person's own saved, edited or removed (0124). */
  'preset',
  /** A device paired with the workspace, or revoked (0124). */
  'client_device',
])
export type AggregateType = typeof AggregateType.Type
