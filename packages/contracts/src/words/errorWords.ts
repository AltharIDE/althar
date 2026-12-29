import { words } from '@althar/words'
import { Option, Schema } from 'effect'

import { ApiError } from '../api/shared'
import { ErrorCode, type SentCode } from '../versions/errorCodes'
import { cloudRefused, goalRefused } from './workspaceWords'
import { connectorFailed, pushRefused } from './hostWords'
import {
  cloneRefused,
  fileRefused,
  folderRefused,
  imageRefused,
  noteRefused,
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
 *
 * The sentences are @althar/words' (`words.errors`); here is which of them each code gives. They are read as they are
 * said, never as this module loads: a process chooses its locale after.
 */

/**
 * What a client says of a workspace of another major version than its own: which of the two runs the older Althar, and so
 * which to update. A workspace that says the client's own version and refuses it all the same is of two releases itself,
 * as an SSH host whose runtime another release left running.
 */
export const versionWords = (homeVersion: number, clientVersion: number): string => {
  const { split, newerWorkspace, olderWorkspace } = words.errors.general.version
  return homeVersion === clientVersion ? split : homeVersion > clientVersion ? newerWorkspace : olderWorkspace
}

/** The tools that may hold a conversation brought into a thread, by the name the person knows them by. */
const elsewhere = { claude_code: 'Claude Code', codex: 'Codex' } as const

/** A line git said, ending as a sentence does. */
const asSaid = (said: string | undefined) => {
  const line = (said ?? '').trim()
  return line === '' ? '' : /[.!?]$/u.test(line) ? ` ${line}` : ` ${line}.`
}

/** What a client says of a code: undefined for one it doesn't know, or a fact of one it doesn't, which the workspace's message says. */
export const codeWords = (code: ErrorCode): string | undefined => {
  const { general, workspace, host, project, work } = words.errors
  const said = general.codes
  switch (code._tag) {
    case 'ApiVersionMismatch':
      return code.clientVersion === undefined
        ? said.noClientVersion(code.runtimeVersion)
        : versionWords(code.runtimeVersion, code.clientVersion)
    case 'WorkspaceLacks':
      return said.workspaceLacks
    case 'WorkspaceKeeps':
      return said.workspaceKeeps
    case 'PersonRequired':
      return said.personRequired[code.why]
    case 'Forbidden':
      return said.forbidden[code.why]
    case 'NotFound': {
      const { what } = code
      if (what === 'unknown') return undefined
      // A push with nowhere to go, a model only an account the project keeps out offers, and what a workspace is asked for elsewhere.
      if (what !== undefined && Object.hasOwn(general.goneOwnWay, what))
        return general.goneOwnWay[what as keyof typeof general.goneOwnWay](code.name ?? '')
      return general.gone[(what ?? 'thing') as keyof typeof general.gone]
    }
    case 'TaskRefused':
      return general.taskRefused[code.why]
    case 'ShipRefused':
      return general.shipRefused[code.why]
    case 'CantMerge':
      return general.cantMerge[code.why](code)
    case 'NotInWorkspace':
      return code.why === 'unknown' ? undefined : general.notInWorkspace[code.why](code.name, asSaid(code.said))
    case 'NoChangeToOpen':
      if (code.why === 'elsewhere') return general.noChangeToOpen.elsewhere(code.branch ?? '', code.on ?? '')
      return code.why === 'unknown'
        ? undefined
        : general.noChangeToOpen[code.why](code.paths === undefined ? (code.files ?? '') : general.fiveOf(code.paths))
    case 'ChangedSinceSeen':
      return said.changedSinceSeen[code.what ?? 'pullRequest']
    case 'DraftChanged':
      return said.draftChanged[code.what]
    case 'NoRoom':
      return said.noRoom(code.free, code.needed)
    case 'SessionRunning':
      return said.sessionRunning
    case 'NoSession':
      return said.noSession
    case 'RetryRefused':
      return said.retryRefused
    case 'NothingToClear':
      return said.nothingToClear
    case 'AlreadyDelivered':
      return said.alreadyDelivered
    case 'AttentionClosed':
      return said.attentionClosed
    case 'QuestionUnanswered':
      return said.questionUnanswered
    case 'AlwaysNotOffered':
      return said.alwaysNotOffered
    case 'NothingToWaitFor':
      return said.nothingToWaitFor
    case 'NotHeld':
      return said.notHeld
    case 'RulesChanged':
      return said.rulesChanged
    case 'NotARepository':
      return said.notARepository(code.path)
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
      return said.branchNotFound(code.repository, code.branch)
    case 'ProjectRefused':
      return project.projectRefused[code.why]
    case 'UnknownAgent':
      return said.unknownAgent(code.agentId)
    case 'DocumentRefused':
      return project.documentRefused[code.why]
    case 'TableRefused':
      return tableRefused(code)
    case 'ImageRefused':
      return imageRefused(code)
    case 'FileRefused':
      return fileRefused(code)
    case 'NoteRefused':
      return noteRefused(code)
    case 'NotConnected':
      return said.notConnected(code.service)
    case 'NotAnIssue':
      return said.notAnIssue(code.what)
    // Names the workspace's computer, as only the workspace can.
    case 'CliSignedOut':
      return undefined
    case 'CliUnanswered':
      return said.cliUnanswered(code.tool)
    case 'CliElsewhere':
      return said.cliElsewhere(code.tool, code.address)
    case 'OtherAccount':
      return said.otherAccount(code.login, code.expected)
    case 'ConnectorFailed':
      return connectorFailed(code)
    case 'PushRefused':
      return pushRefused(code)
    // What git said, which only the workspace has.
    case 'GitFailed':
      return undefined
    case 'GitMissing':
      return project.gitMissing[code.on]
    // One about to be removed names the workspace's computer, where its sign-in may stay.
    case 'SignOutFailed':
      return code.staying && code.line !== undefined ? said.signOutFailed(code.line) : undefined
    case 'AccountRefused':
      return host.accountRefused[code.why]
    case 'OutwardUncertain':
      return said.outwardUncertain
    case 'DraftClosed':
      return code.state === undefined ? said.draftClosed : host.draftClosed[code.state]
    case 'DraftUntitled':
      return said.draftUntitled
    case 'ChangesClosed':
      return code.state === undefined ? said.changesClosed : host.changesClosed[code.state]
    case 'ReviewDraftClosed':
      return code.state === undefined ? said.reviewDraftClosed : host.reviewDraftClosed[code.state]
    case 'ReviewDraftIncomplete':
      return host.reviewDraftIncomplete[code.missing]
    case 'RuleOnAnotherList':
      return code.list === 'unknown' ? undefined : said.ruleOnAnotherList(code.pattern, code.list, code.exact)
    case 'CommandIdReused':
      return said.commandIdReused
    case 'OptionUnavailable':
      return said.optionUnavailable(code.value)
    case 'TurnInProgress':
      return said.turnInProgress
    case 'CoordinatorUnavailable':
      return said.coordinatorUnavailable(code.name)
    case 'DatabaseInUse':
      return said.databaseInUse
    case 'DiskFull':
      return said.diskFull
    case 'SnapshotRequired':
      return workspace.snapshotRequired[code.why]
    case 'RequestFailed':
      return said.requestFailed
    case 'ConnectionClosed':
      return said.connectionClosed
    case 'CommandRefused':
      return workspace.commandRefused[code.why]
    case 'DeviceRefused':
      return workspace.deviceRefused[code.why]
    case 'ConnectionRefused':
      return workspace.connectionRefused[code.why]
    case 'PairingRefused':
      return workspace.pairingRefused[code.why]
    case 'ApprovalRefused':
      return workspace.approvalRefused[code.why]
    case 'ApprovalRequired':
      return workspace.approvalRequired
    case 'ApprovalExpired':
      return workspace.approvalExpired
    case 'ApprovalStale':
      return workspace.approvalStale
    case 'ApprovalNotEnrolled':
      return workspace.approvalNotEnrolled
    case 'ApproverRefused':
      return workspace.approverRefused[code.why]
    case 'OpenElsewhere':
      return code.agent === 'unknown' ? undefined : said.openElsewhere(elsewhere[code.agent])
    case 'PhonesRefused':
      return workspace.phonesRefused[code.why]
    case 'RelayRefused':
      return workspace.relayRefused[code.why]
    case 'WorkersOff':
      return workspace.workersOff[code.why]
    // In the words of what manages the workspace's workers, which the workspace says.
    case 'WorkerRefused':
      return undefined
    case 'FolderSnapshotRefused':
      return workspace.folderSnapshotRefused[code.why]
    case 'AgentConnectionRefused':
      return workspace.agentConnectionRefused[code.why]
    case 'GoalRefused':
      return goalRefused(code)
    case 'InstructionsRefused':
      return code.why === 'long' && code.most !== undefined ? said.instructionsTooLong(code.most) : undefined
    case 'PresetRefused':
      return presetRefused(code)
    case 'CloudRefused':
      return cloudRefused(code)
    case 'ChangeRefused':
      return changeRefused(code)
    case 'MergeReviewRefused':
      return work.mergeReviewRefused[code.why]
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
  (error.code === undefined ? undefined : codeWords(error.code)) ??
  (error.message.trim() === '' ? words.errors.general.unsaid : error.message)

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
  new ApiError({ reason: code._tag, ...besides, message: codeWords(code) ?? said ?? words.errors.general.unsaid, code })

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
