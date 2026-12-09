import { Option, Schema } from 'effect'

import { ApiError } from '../api/shared'
import { ErrorCode, type SentCode } from '../versions/errorCodes'
import { fiveOf } from './sentence'
import {
  agentConnectionRefused,
  approvalRefused,
  cloudRefused,
  commandRefused,
  connectionRefused,
  deviceRefused,
  goalRefused,
  pairingRefused,
  phonesRefused,
  relayRefused,
  snapshotRequired,
  workersOff,
  folderSnapshotRefused,
} from './workspaceWords'
import {
  accountRefused,
  changesClosed,
  connectorFailed,
  draftClosed,
  pushRefused,
  reviewDraftClosed,
  reviewDraftIncomplete,
} from './hostWords'
import {
  cloneRefused,
  documentRefused,
  fileRefused,
  folderRefused,
  imageRefused,
  noteRefused,
  projectRefused,
  publishRefused,
  repositoriesNeeded,
  repositoryRefused,
  tableRefused,
} from './projectWords'
import {
  attachRefused,
  branchRefused,
  changeRefused,
  launchRefused,
  mergeReviewRefused,
  placementRefused,
  presetRefused,
  reviewRefused,
  screenshotsRefused,
  serverRefused,
  skillRefused,
  undoRefusedWords,
} from './workWords'

/*
 * What a client says went wrong, from the code it was sent (versions/errorCodes.ts), in the interface's words
 * (docs/glossary.md, DESIGN.md). Made where it is shown, never read from the workspace: a window or a command line says
 * an error in the words of its own release, whatever release its workspace is. The window (its client's `messageOf`) and
 * the command line say an error through `errorWords`. A workspace fills an error's `message` from `codeWords` too, for
 * clients already released, which show it as it is, and for its agents, so all of them read one sentence. A code a
 * client doesn't know, or a fact of one that it doesn't, it says by the workspace's message.
 */

/** What a client says of an error it has no words for, where its workspace sent none either, as no workspace of Althar's does. */
const UNSAID = 'Althar couldn’t do that.'

/**
 * What a client says of a workspace of another major version than its own: which of the two runs the older Althar, and so
 * which to update. A workspace that says the client's own version and refuses it all the same is of two releases itself,
 * as an SSH host whose runtime another release left running.
 */
export const versionWords = (homeVersion: number, clientVersion: number): string =>
  homeVersion === clientVersion
    ? 'This workspace’s host and its runtime are different releases of Althar. Update Althar on the workspace, then connect again.'
    : homeVersion > clientVersion
      ? 'This workspace runs a newer Althar than this one. Update this one, then connect again.'
      : 'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.'

/** A size as the interface says it: 2.3 GB, 14 GB, 640 MB, under 1 MB. */
const bytesWords = (bytes: number) => {
  const gb = bytes / 1024 ** 3
  if (bytes < 1024 ** 2) return bytes <= 0 ? 'no space' : 'under 1 MB'
  if (gb < 1) return `${Math.round(bytes / 1024 ** 2)} MB`
  return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`
}

/** What isn't there any more, by the noun the interface says. */
const gone = {
  project: 'project',
  task: 'task',
  worktree: 'task’s worktree',
  message: 'message',
  plan: 'plan',
  automation: 'automation',
  call: 'call',
  agent: 'agent',
  folder: 'folder',
  account: 'account',
  repository: 'repository',
  output: 'output',
  document: 'document',
  file: 'file',
  note: 'note',
  preset: 'preset',
  helper: 'helper',
  change: 'change',
} as const

/** The tools that may hold a conversation brought into a thread, by the name the person knows them by. */
const elsewhere = { claude_code: 'Claude Code', codex: 'Codex' } as const

/** What isn't there any more that is said its own way: what a workspace's workers and windows elsewhere ask of it, by its name where it has one. */
const goneOwnWay = {
  remote: () => 'Its repositories have no remote to push to. Add one with git, then push again.',
  offered_model: () =>
    'No account this project uses offers that model. Allow the account that does in the project’s settings, or pick another model.',
  worker: () => 'This workspace has no such worker.',
  project_here: () => 'That project isn’t in this workspace.',
  worker_file: () => 'This worker file is unavailable.',
  task_file: (name: string) => `The task has no file at ${name}.`,
  terminal: (name: string) => `No terminal ${name}.`,
  picture: () => 'This picture isn’t kept here.',
  snapshot: () => 'This folder snapshot is unavailable.',
  preview: () => 'This worker preview connection is unavailable.',
} as const

/** Why a task can't be abandoned, reopened, renamed or have its folder removed, by why. */
const taskRefused = {
  merged: 'The task is merged.',
  branch_gone: 'The task’s worktree and branch are gone.',
  abandoned: 'The task is abandoned. Reopen it to carry on.',
  no_title: 'Give the task a title.',
  title_too_long: 'Keep the title to a few words.',
  folder_in_use: 'Something is running in the task’s folder. Stop it, then remove the folder.',
  folder_in_way: 'Something else is where the task’s folder goes. Move it away, then try again.',
  no_lead: 'The task has no lead to change.',
  pull_open: 'Its pull request is open, so it waits there: merge or close it first.',
} as const

/** Why a task can't ship as asked, by why. */
const shipRefused = {
  held: 'These commits wait for Ship, which runs the review first.',
  working: 'The task is at work. Ship once it’s done.',
  nothing: 'Nothing waits to ship.',
  not_shipping: 'The task isn’t shipping now, so there is no route to change.',
  merging: 'It’s merging already: the merge reached its host before the change.',
} as const

/** A couple of files by name, the rest counted: a.ts, b.ts and 3 more. */
const fewOf = (files: ReadonlyArray<string>) => {
  const names = files.map((file) => file.slice(file.lastIndexOf('/') + 1))
  if (names.length <= 2) return names.join(' and ')
  return `${names.slice(0, 2).join(', ')} and ${names.length - 2} more`
}

type Merge = Extract<ErrorCode, { readonly _tag: 'CantMerge' }>

/**
 * Why a task won't merge here, by why: in a few words, a couple of files by name. Where its default branch isn't on
 * the workspace, the workspace says so itself, naming its computer as only it can (`missing`).
 */
const cantMerge = {
  pull_request: () => 'The task has a pull request: merge it there.',
  settled: () => 'The task is settled.',
  changed: () => 'The task’s branch changed since you looked. Look again, then merge.',
  conflicts: ({ into, files, detail }) => `It conflicts with ${into} in ${files.length > 0 ? fewOf(files) : detail}.`,
  resolving: ({ into, files, detail }) =>
    `It conflicts with ${into} in ${files.length > 0 ? fewOf(files) : detail}. The lead is resolving it.`,
  busy: ({ into, files }) =>
    files.length > 0
      ? `Your ${into} checkout has uncommitted changes to ${fewOf(files)}.`
      : `Your ${into} checkout has changes in the way.`,
  submodule: ({ files, detail }) => `Submodule ${files[0] ?? detail} has uncommitted changes, or isn’t at the commit recorded for it.`,
  unreadable: () => 'Couldn’t read the default branch’s checkout. Nothing was merged.',
  untracked: ({ into, files }) =>
    `Your ${into} checkout has ${files.length === 1 ? 'an untracked file' : 'untracked files'} in the way: ${fewOf(files)}.`,
  moved: ({ detail }) => `${detail} moved meanwhile. Merge again.`,
  missing: () => undefined,
  nothing: ({ into }) => `Its work is already in ${into}: there's nothing to merge.`,
  unknown: () => undefined,
} as const satisfies Record<Merge['why'], (merge: Merge & { readonly into: string }) => string | undefined>

/** A line git said, ending as a sentence does. */
const asSaid = (said: string | undefined) => {
  const line = (said ?? '').trim()
  return line === '' ? '' : /[.!?]$/u.test(line) ? ` ${line}` : ` ${line}.`
}

/** Why a task's work on its worker didn't reach its code host, by why, with the worker by its name and what git said there. */
const notInWorkspace = {
  // A workspace of the release before, which copied a task's work back.
  unsent: (name: string) => `${name} hasn’t sent the task’s last work back yet. Try again in a moment.`,
  kept: (name: string) => `${name} isn’t connected, so it can’t send the task’s work here now. Try again once it’s back.`,
  old: (name: string) => `${name} runs an older release that can’t send the task’s work here. Update it in Settings › Computers.`,
  sign_in: (name: string, said?: string) =>
    `${name} isn’t signed in to the code host for git, so it can’t push the task’s branch.${asSaid(said)} Sign in there (gh auth login, then gh auth setup-git), then try again.`,
  push: (name: string, said?: string) => `${name} couldn’t send the task’s work here.${asSaid(said)}`,
} as const

/** Why a task has no pull request to open, by why, with the files it concerns where it names them. */
const noChangeToOpen = {
  working: () => "The task's work isn't done yet.",
  settled: () => 'The task is settled.',
  opened: () => 'The task already has its pull request.',
  nothing: () => 'Every commit is in a pull request already.',
  uncommitted: (files: string) =>
    `The lead left changes it didn’t commit${files === '' ? '' : `, in ${files}`}. Ask it to commit them, then open the pull request again.`,
  conflicts: (files: string) =>
    `It conflicts with the default branch${files === '' ? '' : `, in ${files}`}. Ask the lead to merge the default branch in, then open the pull request again.`,
} as const

/** What a client says of a code: undefined for one it doesn't know, or a fact of one it doesn't, which the workspace's message says. */
export const codeWords = (code: ErrorCode): string | undefined => {
  switch (code._tag) {
    case 'ApiVersionMismatch':
      return code.clientVersion === undefined
        ? `This client didn’t say which API version it speaks; this runtime serves version ${code.runtimeVersion}.`
        : versionWords(code.runtimeVersion, code.clientVersion)
    case 'WorkspaceLacks':
      return 'This workspace runs an older Althar, without this yet. Update Althar on the workspace to use it.'
    case 'WorkspaceKeeps':
      return 'This workspace doesn’t take that from a window on another computer yet.'
    case 'PersonRequired':
      return code.why === 'socket'
        ? 'This workspace doesn’t take that from this connection yet.'
        : code.why === 'trackers'
          ? 'Connect or remove a tracker in the person’s own window.'
          : undefined
    case 'Forbidden':
      return code.why === 'admin'
        ? 'Pair and remove devices from a window over SSH, or on the workspace itself.'
        : code.why === 'goals'
          ? 'Set goals from Althar’s window on the workspace itself.'
          : code.why === 'network'
            ? 'This workspace’s HTTPS access is set on its host: run althar-host configure-network there.'
            : undefined
    case 'NotFound':
      if (code.what === 'unknown') return undefined
      // A push with nowhere to go, a model only an account the project keeps out offers, and what a workspace is asked for elsewhere.
      if (code.what !== undefined && Object.hasOwn(goneOwnWay, code.what))
        return goneOwnWay[code.what as keyof typeof goneOwnWay](code.name ?? '')
      return `That ${code.what === undefined ? 'thing' : gone[code.what as keyof typeof gone]} isn't there any more.`
    case 'TaskRefused':
      return code.why === 'unknown' ? undefined : taskRefused[code.why]
    case 'ShipRefused':
      return code.why === 'unknown' ? undefined : shipRefused[code.why]
    case 'CantMerge':
      return cantMerge[code.why]({ ...code, into: code.into ?? 'the default branch' })
    case 'NotInWorkspace':
      return code.why === 'unknown' ? undefined : notInWorkspace[code.why](code.name, code.said)
    case 'NoChangeToOpen':
      return code.why === 'unknown'
        ? undefined
        : noChangeToOpen[code.why](code.paths === undefined ? (code.files ?? '') : fiveOf(code.paths))
    case 'ChangedSinceSeen':
      return code.what === 'branch'
        ? 'The branch changed since you looked. Look again, then push.'
        : code.what === 'folder'
          ? 'The task’s folder changed since you looked. Look again, then remove it.'
          : code.what === undefined
            ? 'The pull request changed since you looked. Look again, then accept it.'
            : undefined
    case 'DraftChanged':
      return code.what === 'review'
        ? 'The review draft changed since you looked. Look again, then post it.'
        : code.what === 'issue'
          ? 'The issue draft changed since you looked. Look again, then file it.'
          : code.what === 'automation'
            ? 'The automation changed since you looked. Look at it again first.'
            : undefined
    case 'NoRoom':
      return `The disk where task folders go has ${bytesWords(code.free)} free, and this task’s folder needs about ${bytesWords(code.needed)}. Free some space there, then try again.`
    case 'SessionRunning':
      return 'An agent is already working on this task.'
    case 'NoSession':
      return 'The task isn’t running.'
    case 'RetryRefused':
      return 'There is no failed turn or lost connection to try again.'
    case 'NothingToClear':
      return 'The view is already clear.'
    case 'AlreadyDelivered':
      return 'The agent already has that message.'
    case 'AttentionClosed':
      return 'That call is closed.'
    case 'QuestionUnanswered':
      return 'Answer each question: pick an option, or write your own.'
    case 'AlwaysNotOffered':
      return "That can't be kept as a rule. Answer it once."
    case 'NothingToWaitFor':
      return "The agent didn't say when its limit resets. Pick another model, or try again."
    case 'NotHeld':
      return "The step isn't waiting for its usage limit any more."
    case 'RulesChanged':
      return "The project's rules changed meanwhile. Make the change again."
    case 'NotARepository':
      return `${code.path} isn't a git repository. Choose another folder.`
    case 'FolderRefused':
      return folderRefused(code)
    case 'CloneRefused':
      return cloneRefused(code)
    case 'PublishRefused':
      return publishRefused(code)
    case 'RepositoryRefused':
      return repositoryRefused(code)
    case 'RepositoriesNeeded':
      return repositoriesNeeded(code)
    case 'BranchNotFound':
      return `${code.repository} has no branch ${code.branch}, on its remote or here.`
    case 'ProjectRefused':
      return projectRefused[code.why]
    case 'UnknownAgent':
      return `Althar has no agent called ${code.agentId}.`
    case 'DocumentRefused':
      return documentRefused[code.why]
    case 'TableRefused':
      return tableRefused(code)
    case 'ImageRefused':
      return imageRefused(code)
    case 'FileRefused':
      return fileRefused(code)
    case 'NoteRefused':
      return noteRefused(code)
    case 'NotConnected':
      return `Althar isn't connected to ${code.service ?? 'The service'}. Connect it, then try again.`
    case 'NotAnIssue':
      return `That link is to a ${code.what}, not an issue.`
    // Names the workspace's computer, as only the workspace can.
    case 'CliSignedOut':
      return undefined
    case 'CliUnanswered':
      return `${code.tool} didn't answer in time. Try again in a moment.`
    case 'CliElsewhere':
      return `Althar only gives ${code.tool}'s sign-in to a server it knows, over HTTPS. ${code.address} isn't one.`
    case 'OtherAccount':
      return `This token is ${code.login}'s. Make one as ${code.expected}, or connect ${code.login} as well from the list.`
    case 'ConnectorFailed':
      return connectorFailed(code)
    case 'PushRefused':
      return pushRefused(code)
    // What git said, which only the workspace has.
    case 'GitFailed':
      return undefined
    // One about to be removed names the workspace's computer, where its sign-in may stay.
    case 'SignOutFailed':
      return code.staying && code.line !== undefined
        ? `Couldn't sign this account out. Try again, or run ${code.line} in Terminal.`
        : undefined
    case 'AccountRefused':
      return accountRefused[code.why]
    case 'OutwardUncertain':
      return 'That may have gone through. Check on the host before trying again.'
    case 'DraftClosed':
      return code.state === undefined ? 'That issue draft can’t change now.' : draftClosed[code.state]
    case 'DraftUntitled':
      return 'An issue needs a title.'
    case 'ChangesClosed':
      return code.state === undefined ? 'Those issue changes can’t change now.' : changesClosed[code.state]
    case 'ReviewDraftClosed':
      return code.state === undefined ? 'That review draft can’t change now.' : reviewDraftClosed[code.state]
    case 'ReviewDraftIncomplete':
      return reviewDraftIncomplete[code.missing]
    case 'RuleOnAnotherList': {
      const list = code.list === 'never' ? '“Never”' : code.list === 'ask' ? '“Always ask me”' : undefined
      if (list === undefined) return undefined
      return code.exact
        ? `“${code.pattern}” is on ${list}. Take it off ${list} first.`
        : `Commands starting “${code.pattern}” are on ${list}. Take them off ${list} first.`
    }
    case 'CommandIdReused':
      return 'Something went wrong. Try again.'
    case 'OptionUnavailable':
      return `The agent doesn't offer ${code.value}.`
    case 'TurnInProgress':
      return 'The lead is still on its last turn.'
    case 'CoordinatorUnavailable':
      return `${code.name} isn't signed in. Sign it in, or pick another agent for the coordinator.`
    case 'DatabaseInUse':
      return 'Another copy of Althar is using this profile.'
    case 'SnapshotRequired':
      return snapshotRequired[code.why]
    case 'RequestFailed':
      return 'Althar could not complete this action.'
    case 'ConnectionClosed':
      return 'The Althar connection closed.'
    case 'CommandRefused':
      return commandRefused[code.why]
    case 'DeviceRefused':
      return deviceRefused[code.why]
    case 'ConnectionRefused':
      return connectionRefused[code.why]
    case 'PairingRefused':
      return pairingRefused[code.why]
    case 'ApprovalRefused':
      return approvalRefused[code.why]
    case 'OpenElsewhere':
      return code.agent === 'unknown'
        ? undefined
        : `${elsewhere[code.agent]} still has this conversation open in another window. Close it there and send again.`
    case 'PhonesRefused':
      return phonesRefused[code.why]
    case 'RelayRefused':
      return relayRefused[code.why]
    case 'WorkersOff':
      return workersOff[code.why]
    // In the words of what manages the workspace's workers, which the workspace says.
    case 'WorkerRefused':
      return undefined
    case 'FolderSnapshotRefused':
      return folderSnapshotRefused[code.why]
    case 'AgentConnectionRefused':
      return agentConnectionRefused[code.why]
    case 'GoalRefused':
      return goalRefused[code.why]
    case 'InstructionsRefused':
      return code.why === 'long' && code.most !== undefined
        ? `Instructions are at most ${code.most.toLocaleString('en')} characters.`
        : undefined
    case 'PresetRefused':
      return presetRefused(code)
    case 'CloudRefused':
      return cloudRefused(code)
    case 'ChangeRefused':
      return changeRefused(code)
    case 'MergeReviewRefused':
      return mergeReviewRefused[code.why]
    case 'SkillRefused':
      return skillRefused(code)
    case 'ServerRefused':
      return serverRefused(code)
    case 'UndoRefused':
      return undoRefusedWords(code)
    case 'BranchRefused':
      return branchRefused(code)
    case 'ScreenshotsRefused':
      return screenshotsRefused(code)
    case 'AttachRefused':
      return attachRefused(code)
    case 'ReviewRefused':
      return reviewRefused(code)
    case 'LaunchRefused':
      return launchRefused(code)
    case 'PlacementRefused':
      return placementRefused(code)
    case 'Unknown':
      return undefined
  }
}

/** What a client says of an error: its code's words, else the workspace's message, else that Althar couldn't do it. */
export const errorWords = (error: ApiError): string =>
  (error.code === undefined ? undefined : codeWords(error.code)) ?? (error.message.trim() === '' ? UNSAID : error.message)

/**
 * What an error made of a code says besides it, for a client already released: its reason, where not the code's name,
 * and its fields; and, for a code whose words only its workspace has (`said`), as what another part of it said, those.
 */
type Besides = Partial<Pick<ApiError, 'reason' | 'why' | 'detail' | 'clientVersion' | 'runtimeVersion'>> & { readonly said?: string }

/**
 * An error of a code, as a workspace or a client makes one: named by the code, or by the reason it had before codes, and
 * in the words a client says of it, for a client already released, which shows `message` as it is. A code a client has
 * no words for is said in its workspace's.
 */
export const codedError = (code: SentCode, { said, ...besides }: Besides = {}): ApiError =>
  new ApiError({ reason: code._tag, ...besides, message: codeWords(code) ?? said ?? UNSAID, code })

const encodesCode = Schema.encodeOption(ErrorCode)

/**
 * An error as it can be sent: without a code it can't send, as one read from a newer workspace's or a newer runtime's
 * receipt that this release doesn't know, and with all else as it was, which its message says.
 */
export const sendable = (error: ApiError): ApiError =>
  error.code === undefined || Option.isSome(encodesCode(error.code))
    ? error
    : new ApiError({
        reason: error.reason,
        message: error.message,
        ...(error.why === undefined ? {} : { why: error.why }),
        ...(error.detail === undefined ? {} : { detail: error.detail }),
        ...(error.clientVersion === undefined ? {} : { clientVersion: error.clientVersion }),
        ...(error.runtimeVersion === undefined ? {} : { runtimeVersion: error.runtimeVersion }),
      })
