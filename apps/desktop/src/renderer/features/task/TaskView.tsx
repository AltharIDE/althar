import { MessageMotion } from '../../shared/thread/MessageMotion'
import { blockerText, blockerWords, openBlockers, standsOf } from '../../shared/tasks/blockers'
import { EarlierTurns } from '../../shared/thread/EarlierTurns'
import { ThreadWaysContext } from '../../shared/thread/ThreadBlocks'
import { useTurnUndo } from './thread/useTurnUndo'
import {
  commandsOf,
  commandText,
  compactCommandOf,
  goalCommandOf,
  interruptCommandOf,
  modelCommandOf,
  pressOf,
  renameCommandOf,
  runCommandOf,
} from '../../shared/composer/composerCommands'
import { useNavigate } from '@tanstack/react-router'
import {
  type CSSProperties,
  memo,
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react'

import {
  codeWords,
  GOAL_LENGTH,
  goalCommand,
  isLocalAddress,
  type AttentionRequest,
  type ChangeSummary,
  type ProjectWorker,
  type Service,
  type TaskAction,
  type ThreadItem,
  type ThreadSnapshot,
  workerModels,
  workerName,
  workerOffersModel,
  workerUnfit,
} from '@althar/contracts'
import { useQuery } from '@tanstack/react-query'
import { SettleWays } from '@althar/ui/board'
import {
  AbandonTask,
  AttachPullRequest,
  BackCrumb,
  TaskHeader,
  type TaskHeaderStep,
  ReachLine,
  type TaskConflicts,
  TaskMenu,
  TitleBar,
  TaskParts,
  TaskWaitedBy,
} from '@althar/ui/chrome'
import { Behind, Goal, DictationTray } from '@althar/ui/composer'
import { Issue, IssuePart } from '@althar/ui/coordinator'
import { Delivery, DiffLineKind, commandDown, keys, modKey, TaskStatus, taskStatusText } from '@althar/ui/foundations'
import { ChangeView, type FileView } from '@althar/ui/outputs'
import { Button, LinkButton, type ModelInfo, Problem } from '@althar/ui/primitives'
import { CheckoutAsk, Thread, ThreadShellProvider, ThreadMeasure, ThreadSkeleton } from '@althar/ui/thread'
import { FileViewer } from '@althar/ui/files'
import { words } from '@althar/words'

import { isAnswered, isSettleable, kindWords, takesDone, takesKeep } from '../../shared/calls/calls'
import { text as boardText } from '../board/BoardView'
import { doing } from './outputs/actions'
import { useWorkspaceName } from '../../shared/words/workspaceName'
import { externalWaitWords, heldWhyWords, queuedWords, reconnectsWords, upNextWords, waitsWords } from '../../shared/models/agents'
import { useModels } from '../../data/models'
import { contextMeter } from '../../shared/models/contextMeter'
import { CarriedOver } from '../../shared/dictation/Carried'
import { useDictation } from '../../shared/dictation/useDictation'
import { draftKey, draftSent, useSetDraft } from '../../shared/composer/drafts'
import { DraftComposer } from '../../shared/composer/DraftComposer'
import { isGenerated } from '../../shared/tasks/generated'
import { OpenIn, text as openInText, useEditors } from '../../shared/code/OpenIn'
import { queuedOf, queueShown, readingLocallyOf, readingNow, withQueued } from '../../shared/items/items'
import { ModelChoice } from '../../shared/models/ModelChoice'
import { pendingText } from '../../shared/window/Pending'
import { useProjectWorkersRead } from '../../shared/computers/useProjectWorkers'
import { device } from '../../shared/words/device'
import { useWorkspaceState } from '../workspaces/useWorkspaces'
import { runsOnText } from '../project/runsOn'
import { MovePick } from './calls/MovePick'
import { useModelNames } from '../../shared/models/modelNames'
import { type Choice, upcomingOn } from '../../shared/models/models'
import { issuePriority, issueStatus, productBrand, productName } from '../../shared/words/products'
import { afterMergeText, readyWordOf, shipText } from '../../shared/tasks/standing'
import { taskStatusOf } from '../../shared/tasks/taskStatus'
import { stepNow, stepText, stoppedWords, trackFor } from '../../shared/tasks/steps'
import { MERGE_QUEUE_STEP, queuedToMerge, shownChangeOf } from '../../data/merges'
import { useWhenGreen } from '../../data/whenGreen'
import { mergeWaitOf, shipCalledOff, shipNow } from './outputs/mergeWait'
import { ago, clock, MINUTE, running, SECOND, useNow } from '../../shared/words/time'
import { shortFolder } from '../../shared/words/folders'
import { documentVersions, editorPath, type OutputSoFar, wholePath } from '../../shared/items/handed'
import type { Heard } from '../../shared/items/heard'
import { Now } from '../../shared/words/Now'
import { useEdge, usePinnedMerges } from '../../shared/merges/pinnedMerges'
import type { Streamed } from '../../shared/thread/thread'
import { usePrinted } from '../../shared/items/useOutputs'
import { useStreaming } from '../../shared/items/useStreamed'
import { foldLines } from '../../shared/thread/lines/foldLines'
import { type RoundBlock, roundsOf } from '../../shared/thread/rounds'
import { kindsOf, type PartsActions, partsOf } from './parts'
import { useOwnApp, viewedIn } from '../../shared/files/ownApp'
import { showsFile, viewedFile } from '../../shared/files/shown'
import { ConversationFace, DocumentPanel, useThreadHost } from '../../shared/thread/ThreadHost'
import { type Outgoing, takesImages, useAttachments } from '../../shared/composer/useAttachments'
import { pillOf, runIdOf } from '../../shared/tasks/running'
import { RunOf } from '../../shared/cards/RunOf'
import { useHelpMeFix } from '../../shared/composer/helpMeFix'
import { Runs } from '../runs/Runs'
import { PushRequestOf } from '../../shared/cards/PushRequestOf'
import { localText } from '../../shared/tasks/local'
import { LocalPlace } from '../../shared/tasks/LocalPlace'
import { StandInPlace } from '../../shared/tasks/StandInPlace'
import { wayOutText } from '../../shared/thread/WayOut'
import { listeningText, listeningOf, useHeard, waitOf } from './thread/behind'
import { ChangesCard } from '../../shared/cards/ChangesCard'
import { DraftCard } from '../../shared/cards/DraftCard'
import { PermissionCalls } from './calls/PermissionCall'
import { reachOf, reachText, ReviewCard, reviewedUnfurl } from './thread/ReviewCard'
import { usePostTeamReviews } from '../settings/tasks/usePostTeamReviews'
import { useSendMidTurn } from '../settings/tasks/useSendMidTurn'
import { HeldLimit } from './calls/LimitCall'
import { useAfresh } from './calls/useAfresh'
import { StuckCall } from './calls/StuckCall'
import { coordinatorSigned } from '../../shared/thread/signed'
import { countsDown, StartedOf, type StartedReading, startedBy, startedIn, useStartedBoard } from './thread/Started'
import { outcomeOf } from '../../shared/tasks/outcome'
import { TaskThread, workStepText } from './thread/TaskThread'
import { ComputerUse } from './thread/ComputerUse'
import { SmallChangeOf } from './thread/SmallChangeOf'
import { ModelMoveOf } from './thread/ModelMoveOf'
import { latestReport, reviewsIn, useReviewOutcomes } from './thread/reviewOutcomes'
import { ConnectPanel } from '../connections/ConnectPanel'
import { serviceOfProduct } from '../connections/ways'
import { reads } from '../../data/reads'
import { hostChoices, PutOnHost, thingOn } from '../../shared/cards/PutOnHost'
import { canCall, setsGoals as goalsSet } from '../../data/client'
import { useServices } from '../../data/Services'
import { text as reportText } from '../report/reportWords'
import { BackgroundOutput } from './thread/BackgroundOutput'
import { NoOutputsView } from './outputs/NoOutputsView'
import { conflictsOf, hasOutputs, hasOutputsToShow, Outputs } from './Outputs'
import s from './Task.module.css'
import { OpenFinding } from './thread/Reports'
import { useChanges } from './outputs/useChanges'
import { useLineComments } from './outputs/useLineComments'
import { canHold, ChangeTeam, useTeamed } from '../team/Team'
import { presses, type TaskModel } from './useTask'
import { chooseFace, chosenFaces } from './chosenFaces'
import type { PageRun } from '../../../main/browser/page'
import { PageOpenerProvider, runCardsOf, useOpener } from '../browser/opener'
import { Foot, useCheckoutTerminal } from '../foot/Foot'
import { pages } from '../browser/pages'
import { useDraftCanvasVersions } from '../canvases/draftVersions'
import { useCanvasArrivals } from '../canvases/arrivals'
import { composerComment, isDiffDraft, takeComments, takeOff, toLineComment, useComments } from '../../shared/composer/comments'
import { useComposer } from '../../shared/conversation/useComposer'
import { QuoteSelected } from '../../shared/conversation/QuoteSelected'
import { useLead } from '../../shared/conversation/useLead'
import { REQUEST, taskGraphOf } from './graph/graph'
import { GraphFace } from './graph/GraphFace'
import { reveal } from './thread/reveal'
import { useSearchReveal } from '../finder/revealSearch'
import { useTaskTitle } from '../../shared/tasks/taskTitle'
import { turnsById } from '../../shared/thread/turnTime'
import { ReadFailed } from '../../shared/window/ReadFailed'
import { pictureOf } from '../../shared/code/FilePicture'

const NO_WORKERS: ReadonlyArray<ProjectWorker> = []

/*
 * A task, with its faces under its header, as in the prototype: the
 * conversation, its thread and the composer that talks to its lead, where
 * the person is while the work happens; its outputs, what it changed, where
 * they decide whether to accept it; and its graph, the steps it went
 * through, once it has any (ADR-054). A ready task opens on its outputs,
 * anything else on the conversation, and the person switches with the
 * header's switch, or c, o and g. The project's bar is over it, so the way
 * around the project is the one its own screen has. What the rules keep for
 * the person arrives as a call at the end of the thread. What it changed
 * opens over the whole window, file by file, from the header, its outputs,
 * or ⌘D. Escape goes back to the project. Everything drawn here is the
 * kit's; this view only arranges it.
 */

/** The task's faces: its conversation, what it made, and the steps it went through. */
export type Face = 'talk' | 'out' | 'graph'

export const text = {
  ...words.app.task.view,
  needsYou: taskStatusText[TaskStatus.Yours],
  /** A goal command where this window's workspace takes no goal from it, as an older one on another computer: where they're set. */
  goalsElsewhere: codeWords({ _tag: 'Forbidden', why: 'goals' }) ?? '',
  /** Issues its lead drafted wait for the person to file. */
  issues: kindWords.issues,
  /** Changes its lead proposed to its issue wait for the person to apply. */
  issueChanges: kindWords.issueChanges,
  done: taskStatusText[TaskStatus.Done],
  facesKbd: { talk: 'c', out: 'o', graph: 'g' } satisfies Record<Face, string>,
  /** Puts the task's page beside its conversation, and takes it away. */
  pageKbd: 'p',
  diffKey: modKey('D'),
}

/**
 * Where a task stands, for its header: the step it is on, by what it does
 * there; a step held for a usage limit says whom it waits for, and until when;
 * one waiting for a free agent, that every agent this computer runs at once is busy;
 * ready, it waits on the person to accept it.
 */
export const statusOf = (
  snapshot: ThreadSnapshot,
  agentName: (id: string) => string = (id) => id,
  /** The computer whose agents it waits for, by the window's name for it: This Mac, or the workspace's. */
  where: string = device.This,
  /** Whether its pull request waits to merge, as the card shows it from a press on (outputs/mergeWait); else as read. */
  mergeWaits: (change: ChangeSummary) => boolean = (change) => change.whenGreen?.state === 'waiting',
): { readonly status: TaskStatus; readonly state: string; readonly why?: string } => {
  const { waits, queued, phase, step } = snapshot.task
  // Its plan waits for other tasks: when it starts, as its row in Up next says it (tasks wait for their blockers).
  const after = blockerWords(snapshot.task)
  // In its merge queue as its card on the board is: by the pull request the card shows, not every one of the task's.
  const shown = shownChangeOf(snapshot.task.changes)
  const inQueue = queuedToMerge({ phase, change: shown })
  // Where it stands is its card's, as the board and the home say it (`taskStatusOf`); only the words are the header's own.
  const status = taskStatusOf({ ...snapshot.task, inMergeQueue: inQueue, calls: snapshot.attention.length })
  if (after !== null && snapshot.attention.length === 0) return { status, state: after }
  if (status === TaskStatus.Running && snapshot.task.externalWait !== undefined)
    return { status, state: text.waiting, why: externalWaitWords(snapshot.task.externalWait, clock) }
  // A round of work after its plan is its lead following up, as the person asked (ADR-034).
  // A Ship called off at its merge stop merges nothing: it is said as the change it leaves behind, not as merging.
  const shipping = snapshot.task.shipping ?? null
  const shipAt = shipCalledOff(shipping) ? null : shipping?.at
  // Its one merge wait, however it was asked for, in the same words: Ship's at its merge stop, or the merge line's.
  // Only while its checks still run: passed, it is merging, and the wait is over.
  const lineWaits =
    shown?.state === 'open' &&
    shown.queued !== true &&
    mergeWaits(shown) &&
    (step === 'checks_running' || (step === 'merging' && shown.checks?.outcome !== 'passed'))
  // Every merge it waited for called off, while the read still says it merges: not said any more, from the press on.
  const lineLeft =
    step === 'merging' &&
    snapshot.task.changes.some((one) => one.whenGreen?.state === 'waiting') &&
    !snapshot.task.changes.some((one) => one.state === 'open' && (one.queued === true || mergeWaits(one)))
  const doing =
    step === 'implement' && snapshot.task.followUp === true
      ? stepText.followingUp
      : lineWaits
        ? stepText.shipAt.merge
        : shipCalledOff(shipping) || lineLeft
          ? undefined
          : stepNow(step, shipAt === 'ready' || shipAt === 'merge' ? shipAt : null)
  switch (status) {
    case TaskStatus.Yours: {
      if (snapshot.attention.length > 0) return { status, state: text.needsYou }
      // No call waits, yet the task does: issues its lead drafted wait to be filed, or changes it proposed to its issue to be applied.
      if (phase === 'waiting')
        return {
          status,
          state: snapshot.items.some(
            (item) => item.kind === 'issue_draft' && item.content.state !== 'filed' && item.content.state !== 'discarded',
          )
            ? text.issues
            : text.issueChanges,
        }
      // A review drafted is the person's to post (DEV-96).
      if (snapshot.task.review != null && !isAnswered(snapshot.task.review)) return { status, state: text.drafted }
      // What its review after a merge found: the person's Fix it or Leave it, beside it.
      if (snapshot.task.afterMerge?.state === 'found')
        return { status, state: afterMergeText.sentence(snapshot.task.afterMerge.findings, snapshot.task.afterMerge.words) }
      // Held for Ship: what waits on its branch, and Ship beside it, whatever kind of task it is.
      if (snapshot.task.held !== undefined) return { status, state: shipText.commits(snapshot.task.held.commits) }
      // A task that isn't a change, finished: settling it, or keeping it for later, is the person's.
      if (snapshot.task.kind === 'plain' || snapshot.task.kind === 'review') return { status, state: text.finished }
      // Said as its card on the board says it: a conflict its lead couldn't resolve, commits for a new pull request, a pull request
      // with something in its way. A run that passed review is ready, whatever its lead is doing now: accepting it is the person's.
      return { status, state: readyWordOf({ ...snapshot.task, change: shown }) }
    }
    case TaskStatus.Paused:
      if (waits !== null) return { status, state: waitsWords(agentName(waits.agentId), clock(waits.until), step, waits.left) }
      // Held for the connection, it carries on by itself once it is back (ADR-060).
      if (snapshot.task.reconnects != null) return { status, state: reconnectsWords(snapshot.task.reconnects, clock) }
      // Kept for later: out of Needs you as it is, until the person writes to it or settles it.
      return { status, state: text.kept }
    case TaskStatus.Queued:
      // Held back for now, it says so and until when; why at length on hover.
      if (queued !== null) {
        const why = heldWhyWords(queued, where)
        return { status, state: queuedWords(queued), ...(why === undefined ? {} : { why }) }
      }
      // Started Local, it waits for its checkout: another task's there, or the person's changes aren't committed (ADR-096).
      return {
        status,
        state: localText.word,
        ...(snapshot.task.waitsForCheckout == null ? {} : { why: localText.waits(snapshot.task.waitsForCheckout) }),
      }
    case TaskStatus.Done:
      // Abandoned, it says so in place of where it stood, as stopped does.
      return { status, state: snapshot.task.state === 'abandoned' ? text.abandoned : text.done }
    case TaskStatus.Stopped: {
      const why = stoppedWords(snapshot.task.stopped)
      // Its pull request ready to merge as it is: said beside the word, as what stopped it is not all there is to say.
      const state = snapshot.task.mergeable === true ? stepText.stoppedMergeable : stepText.stopped
      return { status, state, ...(why === undefined ? {} : { why }) }
    }
    case TaskStatus.Running:
      // Accepted, and in its branch's merge queue: its host merges it once the queue's checks pass, so it isn't the person's meanwhile.
      if (inQueue)
        return {
          status,
          state: stepText.now[MERGE_QUEUE_STEP] ?? readyWordOf({ ...snapshot.task, change: shown }),
        }
      // Its folder coming back from its branch, set up again, before anything it was asked goes on (ADR-056).
      if (snapshot.task.folder === 'returning') return { status, state: text.returning }
      // On a step: what it does there, a review while its lead waits included.
      if (doing !== undefined) return { status, state: doing }
      // Its merge called off, its Ship's or the line's, it stands as its pull request does, open and ready, while that ends.
      if (shipCalledOff(shipping) || lineLeft) return { status, state: readyWordOf({ ...snapshot.task, change: shown }) }
      // Drafted by the coordinator, or its plan counting down or held: being planned.
      if (phase === 'drafting' || phase === 'planned' || phase === 'held') return { status, state: text.planning }
      // Its lead's session kept, with no turn running: idle; else at work, between agents, or on its way, as the board says.
      return { status, state: snapshot.session?.held === true && snapshot.session.turnRunning !== true ? text.idle : text.working }
  }
}

/** A task's clock runs while it is under way or waits on the person. */
const ticking = (snapshot: ThreadSnapshot | null) =>
  snapshot !== null && (snapshot.session?.turnRunning === true || snapshot.task.phase === 'running' || snapshot.task.phase === 'waiting')

/**
 * How long a task has run: from its start until now while its clock runs;
 * once ready, until its last step reported; stopped, until the last thing it
 * said; settled, until it settled. Null before it starts.
 */
export const elapsedOf = (snapshot: ThreadSnapshot, now: string): string | null => {
  const { startedAt, settledAt, phase } = snapshot.task
  if (startedAt === null || snapshot.task.externalWait !== undefined) return null
  if (settledAt !== null) return running(startedAt, settledAt)
  if (ticking(snapshot)) return running(startedAt, now)
  const last = phase === 'ready' ? snapshot.items.findLast((item) => item.kind === 'step_result') : snapshot.items.at(-1)
  return running(startedAt, last?.createdAt ?? now)
}

/** How long the step it is on has run, while it runs: what its header's card says beside that step. */
export const tookOf = (snapshot: ThreadSnapshot, now: string): string | null => {
  const { phase, step, stepAt } = snapshot.task
  if (snapshot.task.externalWait !== undefined) return null
  return phase === 'running' && step !== null && stepAt !== null ? running(stepAt, now) : null
}

/**
 * Its plan's steps, for its header, each with who does it: the work its lead,
 * the one on it now or last, and each review the agent its plan names.
 */
export const stepsOf = (
  snapshot: ThreadSnapshot,
  lead: string,
  named: (agentId: string, model: string | null) => string,
): TaskHeaderStep[] => {
  const { steps, step, phase, followUp } = snapshot.task
  const planned = steps.filter((one) => !one.skipped)
  return trackFor(steps, step, phase === 'ready' || phase === 'settled', followUp === true).map((item, at) => {
    const one = planned[at]
    return { ...item, who: one === undefined || one.key === 'implement' ? lead : named(one.agentId, one.model) }
  })
}

/** Whether a key is meant for a field: one pressed in a text box, or with a modifier. */
const typing = (event: KeyboardEvent) => {
  const target = event.target
  return (
    event.metaKey ||
    event.ctrlKey ||
    event.altKey ||
    (target instanceof HTMLElement && (target.isContentEditable || target.closest('input, textarea, select, [role="textbox"]') !== null))
  )
}

/**
 * The face a task opens on. A call waiting on the person is answered in the
 * conversation, whatever the task is. Otherwise a change that is ready, or
 * merged here with its remote still to have it, opens on what it made: there
 * is something there to accept. Any other task (a quick one, a prototype, a
 * review) has nothing to accept in its outputs, so it opens on its
 * conversation, where its lead's last word, its links and its questions are.
 */
export const openingFace = (snapshot: ThreadSnapshot): Face => {
  const { task } = snapshot
  if (snapshot.attention.length > 0 || (task.kind !== undefined && task.kind !== 'change')) return 'talk'
  return ((task.phase === 'ready' || task.phase === 'kept') && hasOutputs(snapshot)) || task.merged.some((one) => one.ahead > 0)
    ? 'out'
    : 'talk'
}

/** What a task opens on as it stands: its face, the question it is kept to answer, and whether a permission waiting takes focus. */
const opensOn = (snapshot: ThreadSnapshot) => {
  const question = snapshot.attention.find((call) => call.kind === 'question')
  return {
    // A call waiting is answered in the conversation, ahead of a view picked earlier.
    face: snapshot.attention.length > 0 ? 'talk' : (chosenFaces.get(snapshot.task.id) ?? openingFace(snapshot)),
    asking: question?.id ?? null,
    permitting: question === undefined && snapshot.attention.some((call) => call.kind === 'permission'),
  }
}

const noLead: ModelInfo = { id: 'none', name: text.noLead, short: text.noLead, runtime: '', efforts: [] }

/** The task's own say on its lead resolving conflicts, as its menu offers it: none goes by the project. */
const conflictsChoice = (own: boolean | null): TaskConflicts => (own === null ? 'project' : own ? 'on' : 'off')

/** How long a title may be, as the runtime keeps it. */
const TITLE_LENGTH = 60
/** A thread with nothing in it yet, the same each time, so what is read from it is read once. */
const NO_ITEMS: ReadonlyArray<ThreadItem> = []

/** The line of a file's first change, where its diff is read: for an editor to open at. */
const firstChange = (view: FileView): number | undefined => {
  if (view.state !== 'ready') return undefined
  for (const line of view.lines) {
    if (line.kind === DiffLineKind.Added) return line.new
    if (line.kind === DiffLineKind.Removed) return line.old
  }
  return undefined
}

/** When each block was written, as the thread says it: from the time it is drawn. */
const agoNow = (iso: string) => ago(iso)

/** What opens a task's thread: what the person asked for, in their words, or the images and files they sent with none. */
const openingOf = (snapshot: ThreadSnapshot): ReadonlyArray<RoundBlock> =>
  (snapshot.task.request === null && snapshot.task.requestPictures === undefined && snapshot.task.requestFiles === undefined) ||
  snapshot.earlier
    ? []
    : [
        {
          kind: 'you' as const,
          id: REQUEST,
          text: snapshot.task.request ?? '',
          at: snapshot.task.startedAt === null ? '' : ago(snapshot.task.startedAt),
          delivery: Delivery.Delivered,
          // A review's thread opens with the pull request it reviews, under what the person asked.
          links: snapshot.task.review == null ? [] : [reviewedUnfurl(snapshot.task.review)],
          // With the images and files they sent with it, as the coordinator's chat shows them.
          pictures: snapshot.task.requestPictures ?? [],
          files: snapshot.task.requestFiles ?? [],
        },
      ]

/** A task the thread says its lead started, for the chip in its place. */
type StartedTask = { readonly threadId: string; readonly title: string }

/** The document open beside the thread, drawn again only as it or its version changes, not as the thread streams. */
const KeptDocumentPanel = memo(DocumentPanel)

/**
 * A task's thread in rounds, drawn again as its lead's words stream, its
 * commands print and its clock ticks (`heard.ts`, `useNow`), and with it the
 * face it is in, which the task draws once (`children`): the rest of the task,
 * its header and composer, isn't. Its rounds are made again as the task's read
 * changes, a word streamed, or a tick: each second while the task's clock runs
 * (`ticking`), else each minute, for how long ago each was said.
 */
/**
 * The line saying a task's worker is away, put aside, by task: the outage it was put aside for, by since when its worker was
 * away, kept while the window is open, so leaving the task and coming back doesn't bring it back, while the next outage,
 * once its worker was back between, says itself again.
 */
const awayDismissedOf = new Map<string, string>()
const awayListeners = new Set<() => void>()
const onAwayDismissed = (listener: () => void) => {
  awayListeners.add(listener)
  return () => void awayListeners.delete(listener)
}
const dismissAway = (taskId: string, since: string) => {
  awayDismissedOf.set(taskId, since)
  for (const listener of awayListeners) listener()
}

function LiveRounds({
  snapshot,
  pending,
  streaming,
  outputs,
  ticking: clockRuns,
  children,
}: {
  readonly snapshot: ThreadSnapshot
  /** What the person sent is on its way. */
  readonly pending: boolean
  readonly streaming: Heard<Streamed>
  readonly outputs: Heard<OutputSoFar>
  readonly ticking: boolean
  readonly children: (rounds: ReadonlyArray<RoundBlock>, versionOf: (whole: string) => string, now: string) => ReactNode
}) {
  const words = useStreaming(streaming, snapshot.items)
  const printed = usePrinted(outputs, snapshot.items)
  const now = useNow(true, clockRuns ? SECOND : MINUTE)
  const rounds = useMemo(() => {
    const { session } = snapshot
    const held = snapshot.task.reconnects ?? null
    // Its step waits on the person with no agent on it, as one whose agent stopped twice does: nobody reads what was asked.
    const alone = session === null && (snapshot.task.phase === 'waiting' || snapshot.task.phase === 'stopped')
    const thread = [
      ...openingOf(snapshot),
      // The thread in rounds: each ask, its lead's acknowledgement, its work in one line, and its result, which ends it (ADR-042).
      ...roundsOf(
        {
          items: snapshot.items,
          turnRunning: session?.turnRunning ?? false,
          turnStarted: session?.turnStartedAt ?? null,
          // What no agent is on its way to read isn't being read, unless the person just sent it again.
          reading:
            (pending || !(alone || snapshot.items.some((item) => item.kind === 'user_message' && item.input?.unsent === true))) &&
            readingNow(session, pending, snapshot.task.queued !== null || snapshot.task.waits !== null, snapshot.accepting),
          resending: pending,
          readingLocally: readingLocallyOf(session, snapshot.accepting, snapshot.task.queued !== null || snapshot.task.waits !== null),
          turnEnded: session?.turnEndedAt ?? null,
          // What the person asked for, which opens the thread above, is what the lead's first turn answers.
          openedAt: snapshot.task.request === null || snapshot.earlier ? null : snapshot.task.startedAt,
          worktree: snapshot.task.worktree,
          queue: queueShown(session, pending, snapshot.accepting, snapshot.items),
          outputs: printed,
          turns: turnsById(snapshot.turns),
        },
        words,
        agoNow,
        now,
      ),
    ]
    // Held for the connection, its last line says what it waits for; what stops it on this computer is its card's to say.
    return foldLines(thread, snapshot.items, held === null || held.local !== undefined ? null : reconnectsWords(held, clock))
  }, [snapshot, pending, printed, words, now])
  // What each document was last changed by, so one open beside the thread follows its edits: a round folded into its review's line too.
  const versionOf = useMemo(
    () =>
      documentVersions(
        rounds.flatMap((block) => (block.kind === 'round' ? block.parts : block.kind === 'verdict' ? (block.settle?.parts ?? []) : [])),
        snapshot.task.worktree,
      ),
    [rounds, snapshot.task.worktree],
  )
  return children(rounds, versionOf, now)
}

export function TaskView({
  model,
  onBack,
  backTo,
  onRules,
  onSignIn,
  onInstall,
  onConnections,
  onOpenWorker,
  onOpenTask,
  aside,
  drawnAhead = false,
}: {
  model: TaskModel
  /** Back where it was opened from, on Escape. */
  onBack: () => void
  /** Where back goes, by name: its project's, unless it was opened from elsewhere. */
  backTo?: string
  /** Opens its project's rules, from a card the project always asks about. */
  onRules?: () => void
  /** Opens Settings at an agent's sign-in, started, for a lead that is signed out. */
  onSignIn?: (agentId: string) => void
  /** Opens the agent's tab in Settings, where it is installed, for a step whose agent isn't. */
  onInstall?: (agentId: string) => void
  /** Opens the code hosts and trackers in Settings, for one to connect or sign in to again. */
  onConnections?: () => void
  /** Opens a worker's sheet in Settings › Computers, by its id: the one its lead runs on, where its agent couldn't start. */
  onOpenWorker?: (workerId: string) => void
  /** Opens another task, by its thread: one this task's lead started, from its thread's line. */
  onOpenTask?: (threadId: string) => void
  /**
   * Shown as an aside, in the coordinator's pane (docs/decisions/tasks.md, "Asides"): its conversation alone, the same
   * composer as here, with `bar` (its own moves) over it, and no header, other faces or keys of its own.
   */
  aside?: {
    readonly bar: ReactNode
    readonly notice?: ReactNode
    /**
     * An artifact's own chat, in the artifact's room (ADR-104, "Talking to an artifact"): its lead speaks as itself, not as
     * the coordinator; what the person writes is kept by the artifact (`draft`), from before the chat started, with the parts
     * they pointed at; and a canvas its thread opens goes to the canvas beside it (`onCanvas`), never into the conversation.
     */
    readonly artifact?: {
      readonly draft: string
      readonly opened: string | null
      readonly onCanvas: (canvasId: string, version: number | null, follow: boolean) => void
    }
    /** A chat of the person's own on no project, open on the home: its lead speaks as itself, as an artifact's chat's does. */
    readonly own?: boolean
  }
  /**
   * Drawn ahead, hidden, as the person reached for it (`KeptStore.prepare`), and not shown yet: once shown, what it opens on
   * is decided again, from the task as it is then.
   */
  drawnAhead?: boolean
}) {
  // The computer its agents run on, by the window's name for it: This Mac, or the workspace's.
  const { title: workspace } = useWorkspaceName()
  const artifact = aside?.artifact
  // A chat on no project is only ever a chat: its place has no board, no change and nothing to run.
  const own = aside?.own === true
  // What the person writes to the lead, kept by the task while they are elsewhere, as are its images and what they dictate.
  const kept = artifact?.draft ?? draftKey.task(model.snapshot?.threadId ?? '')
  // The words themselves are its composer's to show (DraftComposer): a word typed doesn't draw the task again.
  const setDraft = useSetDraft(kept)
  const threadId = model.snapshot?.threadId ?? null
  const voice = useDictation(kept, {
    projectId: model.snapshot?.project.id ?? null,
    to:
      threadId === null || model.snapshot === null
        ? null
        : {
            to: text.carriedTo(model.snapshot.task.title),
            back: { kind: 'task', threadId },
            // Sent from elsewhere only while its lead is on it; otherwise its own composer starts one.
            threadId: model.snapshot.session?.held === true ? threadId : null,
            send: text.carriedSend,
            take: text.carriedTake,
          },
  })
  // "Help me fix it" on a failed run: a prompt for the composer, unsent.
  const helpMe = useHelpMeFix(kept, model.snapshot?.session?.turnRunning ?? false, voice.inputRef)
  const { client, host: servicesHost } = useServices()
  // Images and files to send with what the person says, and which agents take images.
  const images = useAttachments(kept, servicesHost)
  const models = useModels()
  // Whether the person has their team's reviews posted once drafted: what a review's reach says it posts.
  const postsTeamReviews = usePostTeamReviews()?.on === true
  const steers = useSendMidTurn()?.to === 'steer'
  // What is open on the composer's edge, one at a time: the goal, the run chip's list, or a merging pill.
  const { edge, opens } = useEdge()
  const goalExpanded = edge === 'goal'
  const setGoalExpanded = opens('goal')
  // What is on its way into a branch, pinned on the composer's edge while the thread scrolls on.
  const pinned = usePinnedMerges(model.snapshot?.items ?? NO_ITEMS, edge, opens)
  // The composer's command picked and open: /goal shows the goal itself there, and its line over the composer steps aside.
  const [commanding, setCommanding] = useState<string | null>(null)
  const [savingWorkerCopy, setSavingWorkerCopy] = useState(false)
  const [goalNote, setGoalNote] = useState<string | null>(null)
  // What the person changed the goal to, where that didn't hold: there again to save.
  const [goalUnsent, setGoalUnsent] = useState<string | undefined>(undefined)
  // Goals are set from any window of the person's, one on another computer too, where its home says it takes them: one of
  // an older release took none from it.
  const setsGoals = goalsSet(client)
  // Who leads it, as the picker says it (shared/conversation), and what the composer sends it.
  const who = useLead(model.snapshot?.session ?? null, model.choose)
  // A stopped task picks up with its last lead, on its model, while that agent can lead (or before the agents are read); else the agent that last spoke; else the first; with every one signed out, none.
  const lastLead = model.snapshot?.task.lead ?? null
  const last = model.snapshot?.items.findLast((item) => item.agentId !== null)?.agentId
  const resume = model.agents.find((agent) => agent.id === last) ?? model.agents[0]
  const canLead = (agentId: string) => !model.agentsKnown || model.agents.some((agent) => agent.id === agentId)
  const chosen: Choice | null =
    who.picked ??
    (lastLead !== null && canLead(lastLead.agentId)
      ? { agentId: lastLead.agentId, model: lastLead.model, effort: null }
      : resume === undefined
        ? null
        : { agentId: resume.id, model: null, effort: null })
  // The agent what the person says goes to: one picked to take over, else the lead on it, else the one it would start.
  const onThread = model.snapshot?.session ?? null
  const receiving = who.waiting?.agentId ?? (onThread?.held ? onThread.agentId : undefined) ?? chosen?.agentId ?? null
  const composing = useComposer(kept, images, who, model, { threadId, session: onThread, agentId: receiving })
  // Its thread, where words its lead said, selected, can be quoted into the composer.
  const said = useRef<HTMLElement>(null)
  // Where its code host is connected, opened beside its outputs once its branch is pushed.
  const [connecting, setConnecting] = useState(false)
  // Tasks the person just stopped this one waiting for: gone from its list at once, until its head is read again.
  const [letGo, setLetGo] = useState<ReadonlySet<string>>(new Set())
  // Its one repository only on this computer: the connection it is being put on from its card, or a host to connect first.
  const [putting, setPutting] = useState<string | null>(null)
  const [connectService, setConnectService] = useState<Service | null>(null)
  const connectionList = useQuery(reads(client).connections()).data ?? null
  // The command its lead left running whose output is shown.
  const [outputOf, setOutputOf] = useState<string | null>(null)
  // Abandoning it asks first, saying what happens to its worktree and branch, and offering to close its pull requests.
  const [abandoning, setAbandoning] = useState(false)
  const afresh = useAfresh()
  // A move to where its lead's model isn't offered: the person picks one that is, first.
  const [movingTo, setMovingTo] = useState<{ readonly place: string; readonly name: string; readonly model: string } | null>(null)
  // Its plan's team, while nothing of it has begun, as its project's board reads it; and its dialog, open.
  const teamed = useTeamed(model.snapshot?.project.id ?? null, model.snapshot?.task.id ?? null)
  const [changingTeam, setChangingTeam] = useState(false)
  // Attaching it to a pull request asks which; then, where its branch isn't based on that one's head, whether to start it there.
  const [attaching, setAttaching] = useState<{
    readonly value: string
    readonly start?: { readonly name: string; readonly source: string; readonly own: number }
  } | null>(null)
  // Abandoned, the pull requests it was to close that are still open, by address, offered again: null until then.
  const [leftOpen, setLeftOpen] = useState<ReadonlyArray<string> | null>(null)
  const endAbandoning = () => {
    setAbandoning(false)
    setLeftOpen(null)
  }
  // Whether its title is a field, from its menu's Rename or from pressing the title.
  const [renaming, setRenaming] = useState(false)
  // The face shown: the one the task's state opened on, read once, so it never moves under the person; then theirs.
  const [face, showFace] = useState<Face | null>(null)
  // Their choice is kept for the task, so opening it again from the board or workspace doesn't undo it.
  const taskId = model.snapshot?.task.id
  const setFace = useCallback(
    (value: Face) => {
      if (taskId !== undefined) chooseFace(taskId, value)
      showFace(value)
    },
    [taskId],
  )
  // An agent's question waiting is kept to answer it here, whatever else the task is.
  const [asking, setAsking] = useState<string | null | undefined>(undefined)
  // Without one, a permission waiting as it opens takes focus, so Enter answers it; one that comes later takes it only while nothing else has it.
  const [permitting, setPermitting] = useState(false)
  // Drawn ahead, it opens on what it would open on now that it shows: the task may have moved since, as one ready meanwhile
  // opens on its outputs. The person never saw what it was drawn on.
  const [ahead, setAhead] = useState(drawnAhead)
  if (ahead !== drawnAhead) {
    setAhead(drawnAhead)
    if (!drawnAhead) showFace(null)
  }
  if (face === null && model.snapshot !== null) {
    const opening = opensOn(model.snapshot)
    setAsking(opening.asking)
    setPermitting(opening.permitting)
    showFace(opening.face)
  } else if (permitting && model.snapshot !== null && !model.snapshot.attention.some((call) => call.kind === 'permission')) {
    // Those answered, one that comes later is like any other: it doesn't take focus from what is being typed.
    setPermitting(false)
  }
  const named = useModelNames()
  // What became of each review's findings, for its line in the thread, read again as each step reports.
  const settledOf = useReviewOutcomes(
    model.snapshot?.task.id ?? '',
    reviewsIn(model.snapshot?.items ?? []),
    latestReport(model.snapshot?.items ?? []),
  )
  const editors = useEditors(model.snapshot?.task.id ?? '')
  const editor = editors.main
  // A page beside the conversation (ADR-100): the task's run and the thread's links open there, and the conversation comes to the front for it.
  const showTalk = useCallback(() => setFace('talk'), [setFace])
  // A run's page beside it says whether its run stopped, and runs it again where it ran.
  const runProject = model.runProject
  // Its own run again, its card in this thread; another task's runs from the page itself.
  const runAgain = useCallback((run: PageRun) => (run.taskId === taskId ? runProject(run.runnableId) : null), [runProject, taskId])
  // A link to its run that stopped, as its prototype's once Althar restarted, brings the run back (DEV-190); where Althar
  // can't run its page again, the page asks its lead to, in the person's words.
  const taskLaunches = model.snapshot?.task.launches
  const projectId = model.snapshot?.project.id
  const threadItems = model.snapshot?.items
  const runCards = useMemo(() => (threadItems === undefined ? undefined : runCardsOf(threadItems)), [threadItems])
  // Sent as the composer sends: to the lead on it, else starting the one it would start; read as it is pressed.
  const toLead = useRef<(words: string) => void>(() => undefined)
  useLayoutEffect(() => {
    toLead.current = (words) => void model.send(words, onThread?.held === true ? undefined : (chosen ?? undefined))
  })
  const askLead = useCallback((words: string) => toLead.current(words), [])
  const pageRuns = useMemo(
    () =>
      taskLaunches === undefined || projectId === undefined
        ? undefined
        : { launches: taskLaunches, again: runAgain, projectId, ...(runCards === undefined ? {} : { cards: runCards }), ask: askLead },
    [taskLaunches, runAgain, projectId, runCards, askLead],
  )
  const opener = useOpener(taskId ?? null, showTalk, pageRuns)
  const navigate = useNavigate()
  const comments = useComments(kept)
  useDraftCanvasVersions(kept, comments)
  // The page belongs to the conversation: Outputs and Graph leave it out, and coming back brings it as it was (ADR-100).
  const conversation = face === null || face === 'talk' || (face === 'graph' && (model.snapshot?.task.graph?.length ?? 0) === 0)
  // What the thread's parts open: a picture in the lightbox, a document or a file the lead names, or a page, beside the thread.
  const host = useThreadHost(
    true,
    {
      threadId: model.snapshot?.threadId ?? null,
      taskId: model.snapshot?.task.id ?? null,
      away: model.snapshot?.task.workerId != null,
    },
    taskId === undefined
      ? null
      : {
          owner: taskId,
          kind: 'task',
          draft: kept,
          opener,
          onDock: () => {
            pages.place(taskId, 'tab', { kind: 'task', threadId: model.snapshot?.threadId ?? '', draft: kept })
            void navigate({ to: '/pages/$owner', params: { owner: taskId } })
          },
        },
    conversation,
  )
  // A file it changed that isn't text opens in the app its kind has.
  const inApp = useOwnApp(model.snapshot?.threadId ?? null, model.snapshot?.task.workerId != null)
  // A canvas its lead publishes or opens beside the conversation opens on the workbench as it arrives (ADR-104); an artifact's
  // chat's, beside it in its room.
  const openCanvas = artifact?.onCanvas ?? host.openCanvas
  useCanvasArrivals(model.snapshot?.items, openCanvas)
  // Merge when checks pass, on its Change card: waiting from the press, wherever it was pressed; and a Ship waiting at its
  // merge stop is the same one wait, with the same Don't merge (outputs/mergeWait).
  const green = useWhenGreen()
  const greenTask = model.snapshot?.task.id ?? ''
  const shipping = model.snapshot?.task.shipping
  const { shipPressed, shipRerouted, routeShip } = model
  const greenChanges = model.snapshot?.task.changes
  const whenGreen = useMemo(
    () =>
      mergeWaitOf(
        {
          waiting: green.waiting,
          back: green.back,
          onPress: (url: string, head: string) => green.press(greenTask, url, head),
          onLeave: (url: string) => green.leave(greenTask, url, greenChanges),
        },
        shipNow({ shipping }, shipPressed, shipRerouted),
        greenChanges ?? [],
        (route) => void routeShip(route),
      ),
    [green, greenTask, shipping, shipPressed, shipRerouted, greenChanges, routeShip],
  )
  const shell = useMemo(
    () =>
      artifact === undefined
        ? host.shell
        : {
            ...host.shell,
            openCanvas: (ref: { readonly canvasId: string; readonly version: number | null }) =>
              artifact.onCanvas(ref.canvasId, ref.version, false),
            openedCanvas: artifact.opened,
          },
    [artifact, host.shell],
  )
  // Report this, on a stuck step: Report a problem, with this task (DEV-61).
  const { reportProblem } = useServices().host
  const files = model.snapshot?.task.files ?? []
  // What it changed opens on the first file someone wrote, not a lockfile.
  const changes = useChanges(
    model.snapshot?.task.id ?? null,
    (files.find((file) => !isGenerated(file.path)) ?? files[0])?.path ?? null,
    // What the reviews found is placed and read again as the change moves, and as a review or its settling reports.
    [...files.map((file) => `${file.path}:${file.add}:${file.del}`), ...(model.snapshot?.reports ?? []).map((report) => report.id)].join(
      '\n',
    ),
  )
  const turnUndo = useTurnUndo(
    model,
    images,
    (prompt) => setDraft((current) => withQueued(current, prompt)),
    () => voice.inputRef.current,
    changes,
  )
  // ⌘D opens what the task changed, when it changed something. With its modifier, never set off by typing or by voice.
  const { show } = changes
  // The person's comments on its lines (DEV-175): gathered there, sent to the lead in one message, and read back where they are now.
  const lineComments = useLineComments(
    kept,
    comments,
    model.snapshot?.task.id ?? null,
    changes.open,
    // A commit moves no line against the base, but its files are no longer uncommitted: a comment it addressed is read again.
    [
      ...files.map((file) => `${file.path}:${file.add}:${file.del}:${file.uncommitted}`),
      ...(model.snapshot?.reports ?? []).map((report) => report.id),
    ].join('\n'),
  )
  const [commentShown, setCommentShown] = useState<string | null>(null)
  const [sendingComments, setSendingComments] = useState(false)
  // A comment's excerpt in the thread opens the diff on it, where the task changed something.
  const canOpenComment = files.length > 0
  const ways = useMemo(
    () => ({
      ...(onRules === undefined ? {} : { onRules }),
      ...(onSignIn === undefined ? {} : { onSignIn }),
      ...(canOpenComment
        ? {
            onOpenComment: (id: string, path: string) => {
              setCommentShown(id)
              show(path)
            },
          }
        : {}),
    }),
    [onRules, onSignIn, canOpenComment, show],
  )
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== 'd' || !commandDown(event) || event.shiftKey || event.altKey) return
      if (files.length === 0) return
      event.preventDefault()
      show()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [show, files.length])
  // What it changed is read from git as the task opens, and again as its outputs or changes show: the person's own edits too.
  const { readFiles } = model
  // A terminal in the project's own checkout, where what the person has there holds a merge here back.
  const openCheckout = useCheckoutTerminal()
  const showsTask = face !== null
  const showsOutputs = face === 'out'
  const showsChanges = changes.open
  const showed = useRef({ task: false, outputs: false, changes: false })
  useEffect(() => {
    const was = showed.current
    showed.current = { task: showsTask, outputs: showsOutputs, changes: showsChanges }
    if ((showsTask && !was.task) || (showsOutputs && !was.outputs) || (showsChanges && !was.changes)) readFiles()
  }, [showsTask, showsOutputs, showsChanges, readFiles])
  // Hidden while its screen is kept (`KeptScreens`), it opens again as it shows: a commit made meanwhile with nothing to say so shows.
  useEffect(
    () => () => {
      showed.current = { task: false, outputs: false, changes: false }
    },
    [],
  )
  // c, o and g switch the faces, and Escape goes back to the project: never while typing, or with something else open.
  const open = changes.open || abandoning || attaching !== null
  const hasGraph = (model.snapshot?.task.graph?.length ?? 0) > 0
  const embedded = aside !== undefined
  useEffect(() => {
    // An aside's keys are its project's.
    if (embedded) return
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented || typing(event) || open) return
      if (event.key === 'Escape' && event.target === document.body) onBack()
      else if (event.key === text.facesKbd.talk) setFace('talk')
      else if (event.key === text.facesKbd.out) setFace('out')
      else if (event.key === text.facesKbd.graph && hasGraph) setFace('graph')
      else if (event.key === text.pageKbd && taskId !== undefined) {
        // p puts the task's page beside the conversation, its run's where it has none yet; and takes it away again.
        if (pages.where(taskId) === 'beside') pages.hide(taskId)
        else if (pages.state(taskId) !== null) {
          pages.place(taskId, 'beside')
          setFace('talk')
        } else {
          const url = model.snapshot?.task.launches.find((launch) => launch.ended === null && launch.url != null)?.url
          // None runs: its last run's address on this computer brings that run back, as a link to it does.
          const last = runCards?.findLast((card) => card.taskId === taskId && card.url !== null && isLocalAddress(card.url))?.url
          if (url != null) opener.run(url)
          else if (last != null) opener.link(last)
          else return
        }
      } else return
      event.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [onBack, open, setFace, hasGraph, taskId, opener, model.snapshot?.task.launches, runCards, embedded])
  // The Graph face takes the person to a place in the conversation: earlier pages are read from the model as it is then.
  const latest = useRef(model)
  useLayoutEffect(() => {
    latest.current = model
  })
  const showInThread = useCallback(
    (itemId: string | undefined) => {
      setFace('talk')
      if (itemId === undefined) return
      void reveal(itemId, async () => {
        const now = latest.current
        if (now.snapshot?.earlier !== true) return false
        try {
          await now.loadEarlier()
        } catch {
          return false
        }
        return true
      })
    },
    [setFace],
  )
  useSearchReveal(model.snapshot?.threadId, showInThread)
  // The tasks its lead started, as the board has them: a chip where each was started, and a part of its own.
  const board = useStartedBoard(model.snapshot?.project.id, model.snapshot?.task.id, model.snapshot?.started)
  const started = startedBy(board, model.snapshot?.task.id)
  const startedAll = startedIn(board, model.snapshot?.started)
  // A running turn says how long it has worked so far, a task under way how long it has run, and a run of it how long it has been up.
  // Each place that says so ticks by itself (Now, LiveRounds): the task isn't drawn again each second.
  const clockRuns =
    ticking(model.snapshot) ||
    // A task it started that counts down to starting on its own.
    started.some(countsDown) ||
    // While what the person sent is on its way, or the lead starts for it, how long they have waited.
    model.pending ||
    model.snapshot?.session?.state === 'starting' ||
    (model.snapshot?.task.launches.some((launch) => launch.ended === null) ?? false)
  // What its pull request says while the task is open shows on the pill over the composer for a moment.
  const heard = useHeard(model.snapshot?.items ?? null)
  const snapshot = model.snapshot
  // Its worker away, the line saying so put aside for that outage: it comes back for the next.
  const awayDismissed = useSyncExternalStore(onAwayDismissed, () => (snapshot === null ? undefined : awayDismissedOf.get(snapshot.task.id)))
  // An agent's rename types itself into the title; the person's own shows at once.
  const typedTitle = useTaskTitle(snapshot?.task.id, snapshot?.task.title ?? '')
  // The project's workers: where it may move to, and, on one, what its lead may run there.
  const workersRead = useProjectWorkersRead(snapshot?.project.id)
  const workers = workersRead.workers ?? NO_WORKERS
  // Assigned a worker, it runs there whether or not the worker is listed now: one not listed yet, or gone, has said nothing,
  // so its picker offers only the lead agent's own default, which a run there starts on, never this workspace's models.
  const leadAgent = snapshot?.session?.agentId ?? snapshot?.task.lead?.agentId ?? null
  const onWorker =
    snapshot?.task.workerId == null
      ? undefined
      : (workers.find((one) => one.workerId === snapshot.task.workerId) ?? { providers: leadAgent === null ? [] : [leadAgent] })
  const workspaces = servicesHost.workspaces
  const here = useWorkspaceState(workspaces)
  // The workspace by the window's name for it: This Mac, or the remote workspace's own.
  const workspaceName =
    workspaces === undefined || here?.current.kind === 'local' ? device.This : (here?.current.workspace.name ?? runsOnText.workspace)
  if (snapshot === null) {
    return (
      <div className={embedded ? s.aside : s.window}>
        {!embedded && <TitleBar lights="none">{null}</TitleBar>}
        {model.error === null ? (
          <div className={s.reading}>
            <ThreadMeasure>
              <ThreadSkeleton label={pendingText.thread} />
            </ThreadMeasure>
          </div>
        ) : (
          <div className={s.loading}>
            <ReadFailed error={model.error} />
          </div>
        )}
      </div>
    )
  }

  const session = snapshot.session
  // Another session takes it over after the one going out let it go: the picker and header say who leads as that one will.
  const { taking, moving, waiting } = who
  const agentName = (id: string | null) =>
    model.agents.find((agent) => agent.id === id)?.name ?? (id === session?.agentId ? session.agentName : (id ?? ''))
  // Running or not, the task has its lead: the one on it now, else the last, else the one its plan names.
  // Its model as just picked, or chosen for its next turn, where it is the same agent's: the header says what the picker says.
  const next = session !== null && session.held ? (moving ?? upcomingOn(session)) : taking === null ? null : (moving ?? taking)
  const leadModel =
    session !== null && next !== null && next.agentId === session.agentId ? (next.model ?? session.model) : (session?.model ?? null)
  const lead =
    session !== null && session.held
      ? named(session.agentId, leadModel, session.account)
      : taking !== null
        ? named(taking.agentId, next?.model ?? taking.model, null)
        : snapshot.task.lead === null
          ? noLead
          : named(snapshot.task.lead.agentId, snapshot.task.lead.model, snapshot.task.lead.account)
  // Its Ship's route as just changed here (Don't merge, say), before a read has it.
  const headed =
    model.shipRerouted === null || snapshot.task.shipping === undefined
      ? snapshot
      : { ...snapshot, task: { ...snapshot.task, shipping: { ...snapshot.task.shipping, route: model.shipRerouted } } }
  const { status, state, why } = statusOf(headed, agentName, workspace, whenGreen.waiting)
  // Its steps as a graph, where the runtime keeps rounds of work for it; without, its face isn't offered.
  const shown: Face = face === null || (face === 'graph' && !hasGraph) ? 'talk' : face
  const busy = session?.turnRunning ?? false
  // A step that waits on the person: its call, not the thread, has the ways on.
  const stuckOpen = snapshot.attention.some((request) => request.kind === 'stuck')
  const queue = queueShown(session, model.pending, snapshot?.accepting, snapshot.items)
  const readingLocally = readingLocallyOf(session, snapshot.accepting, snapshot.task.queued !== null || snapshot.task.waits !== null)
  const listening = listeningOf(snapshot)
  const wait = waitOf(snapshot.task, upNextWords)
  // What its lead left running, and what Althar runs of it itself (ADR-096); a run's output is in its card.
  const left = session?.background ?? []
  // The one whose output shows, by its id: how long each has run is its pill's to say (Now), not read here.
  const outputShown = pillOf(left, snapshot.task.launches, '').find((one) => one.id === outputOf)
  // A review running now, while its lead waits: a line at the thread's end, by who reviews and for how long.
  const reviewer = snapshot.task.steps.find((one) => one.key === 'review' && !one.skipped)
  const reviewingAt = (now: string) =>
    snapshot.task.phase === 'running' && snapshot.task.step === 'review' && !busy && reviewer !== undefined
      ? { model: named(reviewer.agentId, reviewer.model), took: tookOf(snapshot, now) ?? '' }
      : null
  // A file the lead wrote or pointed at opens in the person's editor, as its changes do.
  const openFile = editor === undefined || snapshot.task.workerId != null ? undefined : (path: string) => editors.open(editor.id, { path })
  // What may last have rewritten a file it changed without naming it: the last command that ended.
  const ranLast = changes.open
    ? (snapshot.items.findLast((item) => item.kind === 'tool_call' && item.content.output !== null)?.id ?? '')
    : ''
  // The document open beside the thread, as the editor opens it: by its whole path inside the task's folder.
  const docSource = host.doc?.source ?? host.doc?.path
  const docInEditor = docSource === undefined ? null : editorPath(docSource, snapshot.task.worktree)
  // Its lead changed from its next turn, by the picker, the team dialog or a tool: the picker shows who leads it then, and so does the header.
  const pending: Choice | null = session === null || !session.held ? null : upcomingOn(session)
  // What the person just picked, shown until the runtime has it (or has refused it): at once, before anything is asked of the agent.
  // Handed the task by a usage limit, the lead stands in for the one the task was given, which takes it back at its reset.
  const standIn = session?.held === true && waiting === null && moving === null && pending === null ? (session.standsIn ?? null) : null
  const choice = who.leading ?? chosen

  // The agent it goes to, and whether it takes images.
  const receiver = { name: agentName(receiving), takes: takesImages(models, receiving) }
  // With no lead working, what the person says starts the one picked, as its first turn; with another agent picked, that one takes over with it.
  const deliver = (body: string, now: boolean, outgoing?: Outgoing) => {
    if (session === null || !session.held) return model.send(body, chosen ?? undefined, outgoing)
    if (waiting !== null) return model.handOver(waiting, body, outgoing)
    return now ? model.sendNow(body, outgoing) : model.send(body, undefined, outgoing)
  }
  /** Said for the person, apart from the composer, where they may be writing. */
  const say = (body: string) => {
    if (waiting !== null) who.keep()
    return deliver(body, false)
  }
  /**
   * A goal command, typed whole or done from the composer's /goal: set, changed, paused, resumed or cleared at once, never
   * sent to the lead. With attachments it isn't done, and the words stay to send them with a message. False where the words
   * aren't one.
   */
  const runGoal = (body: string) => {
    const goal = goalCommand(body)
    if (goal === undefined) return false
    // Where this window can't set one, it says where they're set, the words kept; a goal there is only shown.
    if (!setsGoals && !(goal.action === 'show' && snapshot.task.goal != null)) {
      setGoalNote(text.goalsElsewhere)
      setDraft((current) => (current === '' ? body : current))
      return true
    }
    const attached = images.props(receiver)
    if (attached.images.length > 0 || attached.files.length > 0 || comments.length > 0) {
      setGoalNote(text.attachmentsWithGoal)
      setDraft((current) => (current === '' ? body : current))
      return true
    }
    setGoalNote(null)
    if (goal.action === 'show') {
      if (snapshot.task.goal != null) {
        setGoalExpanded(true)
        draftSent(kept)
      } else setDraft('/goal ')
      return true
    }
    draftSent(kept)
    const starts = goal.action === 'set' || goal.action === 'resume'
    const lead = starts ? (waiting ?? (session?.held === true ? undefined : (chosen ?? undefined))) : undefined
    if (starts && waiting !== null) who.keep()
    setGoalUnsent(undefined)
    void model.setGoal(goal, lead, () => {
      setDraft((current) => withQueued(current, body))
      if (starts && waiting !== null) who.giveBack(waiting)
    })
    return true
  }
  /**
   * What the composer sends: a goal command is done at once; anything else goes with its images and comments, unless they
   * can't go yet, when the composer says why and keeps it all (useComposer). One Althar doesn't take goes back in the
   * composer, words, images, comments and the agent picked to take over.
   */
  const submit = (body: string, now: boolean) => {
    if (runGoal(body)) return
    setGoalNote(null)
    composing.submit(body, now, {
      receiver,
      deliver,
      taken: () => turnUndo.dismiss(),
      linesKept: () => lineComments.reread(),
    })
  }
  // The comments gathered on the diff go to the lead in one message of their own, the composer left as it is; given back where Althar doesn't take them.
  const sendComments = () => {
    const batch = takeComments(kept, true)
    const comments = batch.taken.filter(isDiffDraft).map(toLineComment)
    if (comments.length === 0) return
    const outgoing: Outgoing = {
      sent: [],
      pictures: [],
      files: [],
      attached: [],
      comments,
      onAccepted: () => batch.finish(true),
    }
    setSendingComments(true)
    void model.send('', session === null || !session.held ? (chosen ?? undefined) : undefined, outgoing).then(
      (accepted) => {
        setSendingComments(false)
        batch.finish(accepted)
        if (accepted) lineComments.reread()
      },
      () => {
        setSendingComments(false)
        batch.finish(false)
      },
    )
  }
  // What waits its turn, in the composer's queue: taken back to change, or sent now.
  const queued = queuedOf(snapshot.items, queue, readingLocally)
  const edit = (id: string) => composing.edit(id, queued)
  const sendQueuedNow = (id: string) => composing.sendQueuedNow(id, queued)

  const issue = snapshot.task.issue
  // Each issue it came from, on any trackers: from a runtime before, its one issue.
  const fromIssues =
    snapshot.task.fromIssues ?? (issue === null ? [] : [{ ...issue, ...(snapshot.task.issuePartOf === true ? { partOf: true } : {}) }])
  // What it can do as a whole, where it stands, as the runtime says: each in its menu only when it applies.
  const can = (action: TaskAction) => snapshot.task.actions.includes(action)
  const { planId } = snapshot.task
  // Its draft pull requests, marked ready from the menu too, while it is under way or ready.
  // The issues its lead drafted that wait to be filed, oldest first: one press files them all.
  const waitingIssues = snapshot.items.flatMap((item) =>
    item.kind === 'issue_draft' && item.content.state === 'pending' ? [item.content] : [],
  )
  const drafts = snapshot.task.phase === 'settled' ? [] : snapshot.task.changes.filter((one) => one.state === 'open' && one.draft)
  // Its pull requests still open, offered to close as it is abandoned; those left open after, offered again.
  const openChanges = snapshot.task.changes.filter((one) => one.state === 'open')
  const offered = leftOpen === null ? openChanges : openChanges.filter((one) => leftOpen.includes(one.url))
  // Its newest pull request that merged: what a merged task's commits came after.
  const mergedChange = snapshot.task.changes.findLast((one) => one.state === 'merged')
  // A task that finished and isn't a change: Done and Keep for later, beside where it stands; a review only keeps, as it settles
  // once posted; a change that built nothing only takes Done. Anything else is said to its lead. Not while its lead is mid-turn: what it does may still change where it stands.
  const settleable =
    !busy &&
    isSettleable({ kind: snapshot.task.kind ?? 'change', phase: snapshot.task.phase ?? '', nothingBuilt: snapshot.task.nothingBuilt })
  // Done for a plain task, or a review posted and answered since; one with a draft settles as it is posted.
  const done = takesDone({
    kind: snapshot.task.kind ?? 'change',
    reviewing: snapshot.task.review,
    nothingBuilt: snapshot.task.nothingBuilt,
  })
  // Held for Ship, Ship is its one way on, first in the chip, kept for later as well: a finished task that isn't a change keeps
  // Done and Keep beside it.
  const held = !busy && (snapshot.task.phase === 'ready' || snapshot.task.phase === 'kept') ? snapshot.task.held : undefined
  // Keep for later, for any kind that finished, a prototype or a chat ending on its branch too, and one held for Ship: not one
  // whose pull request is open, which waits on the person on its host.
  const keeps =
    !busy &&
    takesKeep({
      phase: snapshot.task.phase ?? '',
      state: snapshot.task.state,
      pullOpen: snapshot.task.changes.some((one) => one.state === 'open'),
    })
  // What its review after a merge found: Fix it and Leave it, first in the chip.
  const found = !busy && snapshot.task.afterMerge?.state === 'found' ? snapshot.task.afterMerge : undefined
  const settle =
    settleable || keeps || held !== undefined || found !== undefined ? (
      <SettleWays
        place="header"
        {...(found === undefined
          ? {}
          : {
              onFix: () => void model.fixAfterMerge(),
              fixHint: afterMergeText.fixHint(found.words),
              onLeave: () => void model.leaveAfterMerge(),
              leaveHint: afterMergeText.leaveHint,
            })}
        {...(held === undefined
          ? {}
          : {
              onShip: () => void model.ship(),
              shipHint: shipText.hint(
                held.commits,
                snapshot.task.steps.some((step) => step.key === 'review' && !step.skipped),
              ),
            })}
        {...(settleable && done ? { onDone: () => void model.markDone(), doneHint: boardText.doneHint } : {})}
        {...(keeps ? { onKeep: () => void model.keep(), keepHint: boardText.keepHint } : {})}
        {...(model.doing === doing.ship
          ? { busy: 'ship' as const }
          : model.doing === doing.fixAfterMerge
            ? { busy: 'fix' as const }
            : model.doing === doing.leaveAfterMerge
              ? { busy: 'leave' as const }
              : model.doing === doing.markDone
                ? { busy: 'done' as const }
                : model.doing === doing.keep
                  ? { busy: 'keep' as const }
                  : {})}
      />
    ) : null
  // What it waits for and what waits for it (tasks wait for their blockers): its header's words open them while it waits, and a
  // part of its chip says what waits for it otherwise. One the person stops waiting for goes from the list at once.
  const waitedBy = (snapshot.task.waitedBy ?? []).map((one) => ({
    id: one.taskId,
    title: one.title,
    meta: blockerText.startsOnce,
    ...(onOpenTask === undefined ? {} : { onOpen: () => onOpenTask(one.threadId) }),
  }))
  const waitsList =
    openBlockers(snapshot.task).length === 0
      ? undefined
      : {
          waitsFor: (snapshot.task.waitsFor ?? [])
            .filter((one) => !letGo.has(one.taskId))
            .map((one) => ({
              id: one.taskId,
              title: one.title,
              stands: standsOf(one.stands),
              ...(onOpenTask === undefined ? {} : { onOpen: () => onOpenTask(one.threadId) }),
              onReopen: () => void model.reopenBlocker(one.taskId),
              onStopWaiting: () => {
                setLetGo((was) => new Set([...was, one.taskId]))
                // Read again by then: gone where it went through, back with a line where it didn't.
                void model.stopWaiting(one.taskId).finally(() => setLetGo((was) => new Set([...was].filter((id) => id !== one.taskId))))
              },
            })),
          waitedBy,
          ...(planId === null ? {} : { onStartNow: () => void model.startPlan(planId) }),
        }
  // A change its lead or the coordinator split, before it ships: Keep them together; one its lead's git made: Drop it. Never once
  // it was kept together, dropped, or opened its pull request.
  const settledSteps = new Set(
    snapshot.items.flatMap((item) =>
      item.kind === 'notice' && (item.content.step?.kind === 'joined' || item.content.step?.kind === 'dropped')
        ? [item.content.step.name]
        : [],
    ),
  )
  const stepAction = (step: NonNullable<Extract<ThreadItem, { kind: 'notice' }>['content']['step']>) => {
    if (step.kind !== 'new_change' || step.by === undefined || step.by === 'person' || settledSteps.has(step.name)) return undefined
    if (snapshot.task.phase === 'settled') return undefined
    const shipped = snapshot.task.changes.some((one) => one.change?.name === step.name)
    if (step.by === 'git') return { label: workStepText.dropIt, onPress: () => void model.dropChange(step.name) }
    return shipped ? undefined : { label: workStepText.keepTogether, onPress: () => void model.joinChanges(step.name) }
  }
  const readingAt = (now: string): StartedReading | null =>
    board === null || onOpenTask === undefined ? null : { board, now, agents: model.agents, onOpen: onOpenTask }
  // Its parts, just before the faces: what it changed is in its worktree's, which opens the changes over the window (ADR-097).
  const saveCopy = servicesHost.saveWorkerSnapshot
  const partsActionsAt = (reading: StartedReading | null): PartsActions => ({
    ...(reading === null || startedAll.length === 0 ? {} : { started: { tasks: startedAll, reading } }),
    seeChanges: () => changes.show(),
    changesKey: text.diffKey,
    ...(snapshot.task.worktree === null || editor === undefined || snapshot.task.workerId != null
      ? {}
      : { openInEditor: { name: editor.name, open: () => editors.open(editor.id) } }),
    ...(snapshot.task.workerId == null || saveCopy === undefined
      ? {}
      : {
          copyWorker: {
            pending: savingWorkerCopy,
            open: () => {
              if (savingWorkerCopy) return
              setSavingWorkerCopy(true)
              void saveCopy({ projectId: snapshot.project.id, taskId: snapshot.task.id })
                .catch(() => undefined)
                .finally(() => setSavingWorkerCopy(false))
            },
          },
        }),
    ...(snapshot.task.phase === 'settled' && snapshot.task.worktree !== null
      ? { removeFolder: () => void client.removeTaskFolder({ taskId: snapshot.task.id, seen: null }) }
      : {}),
    // A running task moves between a worktree and Local, between its lead's turns.
    ...(snapshot.task.phase !== 'settled' && snapshot.task.worktree !== null && snapshot.task.branch !== null
      ? {
          move: (to, consent) => void model.move(to, consent),
          dropMove: () => void model.dropMove(),
          // Back where it runs: the move that waited is called off.
          dropPlace: () => void model.moveTo(snapshot.task.workerId ?? 'workspace'),
          workToward: (branch) => model.workToward(branch),
        }
      : {}),
    ...(snapshot.task.helpers === undefined ? {} : { stopHelper: (helper: string) => void model.stopHelper(helper) }),
    ...(snapshot.task.lines === undefined ? {} : { shipChange: (change: string) => void model.shipChange(change) }),
    merge: (change, bypassQueue) =>
      change.head === null
        ? undefined
        : void model.accept([{ head: change.head, url: change.url, ...(bypassQueue ? { bypassQueue: true } : {}) }]),
    mergeStanding: model.mergeStanding,
    mergeAwaits: model.mergeAwaits,
    whenGreen,
    postReview: (draftId, revision) => void model.postReview(draftId, revision),
    stopLaunch: (id) => void model.stopLaunch(id),
    openUrl: (url) => void window.open(url, '_blank'),
    openRun: opener.run,
    toOutputs: () => setFace('out'),
    askLead: (words) => void model.send(words),
    ...(snapshot.task.changes.length === 0 && snapshot.host?.connected === true ? { openChange: () => void model.openChange() } : {}),
    ...(can('abandon') && snapshot.task.review == null ? { attach: (pullRequest: string) => void model.attach(pullRequest, false) } : {}),
  })
  const partsAt = (now: string) => {
    const partsActions = partsActionsAt(readingAt(now))
    return <TaskParts parts={partsOf(snapshot, partsActions)} kinds={kindsOf(snapshot, partsActions)} />
  }
  // Where it runs, among the workspace and its workers (ADR-103), for a task under way in a worktree of its own: picking another
  // moves it there once its lead's turn ends, with its work; where its lead's model isn't offered there, the person picks one.
  const leadSteps = choice === null ? [] : [{ key: 'implement' as const, agentId: choice.agentId, model: choice.model, skipped: false }]
  const placedOn = snapshot.task.workerId ?? 'workspace'
  const movable =
    workers.length > 0 &&
    snapshot.task.phase !== 'settled' &&
    snapshot.task.review == null &&
    snapshot.task.worktree !== null &&
    snapshot.task.local !== true &&
    planId === null &&
    choice !== null
  const moveOrAsk = (place: string) => {
    if (choice === null) return
    const worker = workers.find((one) => one.workerId === place)
    const name = place === 'workspace' ? workspaceName : worker === undefined ? place : workerName(worker)
    // The workspace's own models: those its agent offers here.
    const offered =
      place === 'workspace'
        ? (models ?? []).find((one) => one.agentId === choice.agentId)?.models.some((one) => one.id === choice.model) !== false
        : workerOffersModel(worker, choice.agentId, choice.model)
    if (!offered && choice.model !== null) return setMovingTo({ place, name, model: named(choice.agentId, choice.model).name })
    void model.moveTo(place)
  }
  const runsOn = !movable
    ? undefined
    : {
        value: snapshot.task.placing?.to ?? placedOn,
        places: [
          { value: 'workspace', label: workspaceName },
          ...workers.map((worker) => {
            const current = worker.workerId === placedOn
            // The worker it runs on is at work on it: that's where it is, not a reason it can't be.
            const unfit = current ? undefined : workerUnfit(worker, leadSteps)
            // As last read, not yet confirmed by the workspace since this view showed: none to move to until it is.
            const unsure = !current && unfit === undefined && !workersRead.confirmed
            const hint = unsure
              ? workersRead.failed
                ? runsOnText.unconfirmed
                : runsOnText.checking
              : unfit === undefined
                ? runsOnText.free(worker)
                : runsOnText.unfit(unfit, agentName)
            return {
              value: worker.workerId,
              label: workerName(worker),
              ...(hint === undefined || hint === '' ? {} : { hint }),
              ...(unfit === undefined && !unsure ? {} : { disabled: true }),
            }
          }),
        ],
        onMove: moveOrAsk,
      }
  // What else it can do is in its menu.
  const actionsAt = (now: string) => (
    <>
      {/* What it built runs with no agent, in its worktree (ADR-044); a review runs nothing of what it reads. */}
      {snapshot.task.worktree !== null && snapshot.task.review == null && (
        <Runs
          projectId={snapshot.project.id}
          project={snapshot.project.name}
          taskId={snapshot.task.id}
          runnables={snapshot.task.runnables}
          launches={snapshot.task.launches}
          now={now}
          onRun={(id) => model.runProject(id)}
          onStop={(id) => void model.stopLaunch(id)}
          onClear={(id) => void model.clearLaunch(id)}
        />
      )}
      <TaskMenu
        // What its work goes into, where it isn't the default branch (ADR-093): first in its menu, out of its bar.
        {...(snapshot.task.toward === undefined ? {} : { toward: snapshot.task.toward })}
        onRename={() => setRenaming(true)}
        {...(can('start') && planId !== null ? { onStartNow: () => void model.startPlan(planId) } : {})}
        {...(teamed !== null && teamed.plan !== null && canHold(teamed) ? { onHold: () => void model.holdPlan(teamed.plan!.id) } : {})}
        {...(teamed === null ? {} : { onChangeTeam: () => setChangingTeam(true) })}
        {...(drafts.length > 0 ? { onMarkReady: () => void model.markAllReady(drafts.map((one) => one.url)) } : {})}
        // A task under way, or drafted, with a worktree, follows a pull request it didn't open, attached by its link (ADR-052); a
        // review reads one only.
        {...(can('abandon') && snapshot.task.phase !== 'settled' && snapshot.task.review == null && snapshot.task.worktree !== null
          ? {
              onAttach: () => {
                model.dismissError()
                setAttaching({ value: '' })
              },
            }
          : {})}
        // A prototype, a chat or a quick task made a change in one move: a reviewer on, and its pull request ending.
        {...(snapshot.task.toChange === true && !own ? { onMakeChange: () => void model.makeChange() } : {})}
        // Its parts kept as a preset, named for it; and a chat moved between Scratch and the board, either way.
        onSavePreset={() => void model.savePreset(snapshot.task.title.slice(0, 40))}
        {...(snapshot.task.phase !== 'settled' &&
        !own &&
        (snapshot.task.scratch === true || (snapshot.task.kind === 'plain' && snapshot.task.changes.length === 0))
          ? {
              shelf: {
                to: snapshot.task.scratch === true ? ('board' as const) : ('scratch' as const),
                onMove: () => void model.shelve(snapshot.task.scratch === true ? null : 'scratch'),
              },
            }
          : {})}
        {...(can('stop') ? { onStop: () => void model.stop() } : {})}
        {...(can('resume') ? { onResume: () => void model.resume() } : {})}
        // A merged task abandons the commits after its pull request, and stays merged: one Abandon, said for what it does.
        {...(can('abandon') || can('leaveOut')
          ? {
              merged: can('leaveOut'),
              onAbandon: () => {
                model.dismissError()
                setAbandoning(true)
              },
            }
          : {})}
        {...(can('reopen') ? { onReopen: () => void model.reopen() } : {})}
        // Whether its lead resolves a conflict unasked, until it settles: as its project says, or otherwise.
        {...(snapshot.task.phase !== 'settled'
          ? {
              conflicts: {
                choice: conflictsChoice(snapshot.task.resolveConflicts.task),
                project: snapshot.task.resolveConflicts.project,
                onChange: (choice: TaskConflicts) => void model.setResolveConflicts(choice === 'project' ? null : choice === 'on'),
              },
              // And whether everything its agents ask is allowed: by its own switch, or its project's.
              allowEverything: {
                on: snapshot.task.allowEverything.task,
                project: snapshot.task.allowEverything.project,
                onChange: (on: boolean) => void model.setAllowEverything(on),
              },
            }
          : {})}
        // Held on by its project, allowing everything opens the project's rules, where it is turned off.
        {...(onRules === undefined ? {} : { onRules })}
        // Where it runs, among the workspace and its workers (ADR-103): another place moves it there, with its work.
        {...(runsOn === undefined ? {} : { runsOn })}
        // Its folder opens in the editor files open in, once it has a worktree: a plain task's has no branch, but is there.
        {...(snapshot.task.worktree === null || editor === undefined
          ? {}
          : { onOpen: () => editors.open(editor.id), editor: editor.name, text: { open: openInText.in } })}
      />
    </>
  )

  // Its lead's work on its worker that hasn't come back: said once, first, as what keeps Althar from looking for a conflict
  // too. Its worker away, it comes back by itself once it's back, so there is nothing to try: it can be put aside.
  const notInWorkspace = snapshot.task.notInWorkspace ?? null
  const awaySince = notInWorkspace === null ? undefined : snapshot.task.notInWorkspaceAwaySince
  const away = awaySince !== undefined
  const notInWorkspaceShown = notInWorkspace !== null && !(away && awayDismissed === awaySince)
  // A conflict that is the person's (its lead couldn't resolve it, or wasn't asked), or one Althar couldn't look for: why, and
  // what asks again. Not looked for as its work isn't workspace: that alone is said.
  const conflict =
    snapshot.task.handedBack != null
      ? { words: snapshot.task.handedBack, act: text.resolveNow }
      : snapshot.task.conflictUnsent != null
        ? { words: text.conflictUnsent(snapshot.task.conflictUnsent), act: text.resolveNow }
        : snapshot.task.conflictUnchecked != null && notInWorkspace === null
          ? { words: text.conflictUnchecked(snapshot.task.conflictUnchecked), act: text.lookAgain }
          : null

  const line: ReactNode =
    waiting !== null ? (
      <>
        {text.handingOver(named(waiting.agentId, waiting.model).name, lead.name)}{' '}
        <LinkButton onClick={who.keep}>{text.keep(lead.name)}</LinkButton>
      </>
    ) : (session === null || !session.held) && model.agentsKnown && model.agents.length === 0 ? (
      text.needsAgent
    ) : null

  // What a slash in the composer offers: what this task can do now, each as its own press does it.
  const shelfMove =
    snapshot.task.phase !== 'settled' &&
    !own &&
    (snapshot.task.scratch === true || (snapshot.task.kind === 'plain' && snapshot.task.changes.length === 0))
  const reviewed = snapshot.task.steps.some((step) => step.key === 'review' && !step.skipped)
  const commands = commandsOf(
    setsGoals && goalCommandOf(snapshot.task.goal ?? null, (body) => void runGoal(body)),
    model.agents.length > 0 && choice !== null && modelCommandOf(models, text.leadNoun, model.agents, choice, who.choose),
    compactCommandOf(session, () => void model.compact()),
    interruptCommandOf(busy, text.leadNoun, () => void model.interrupt()),
    held !== undefined &&
      pressOf('ship', commandText.ship.does(reviewed), 'up', () => void model.ship(), commandText.ship.commits(held.commits)),
    settleable && done && pressOf('done', commandText.done.does, 'check', () => void model.markDone()),
    keeps && pressOf('keep', commandText.keep.does, 'pin', () => void model.keep()),
    snapshot.task.toChange === true && !own && pressOf('change', commandText.change.does, 'pr', () => void model.makeChange()),
    shelfMove &&
      (snapshot.task.scratch === true
        ? pressOf('board', commandText.board.does, 'board', () => void model.shelve(null))
        : pressOf('scratch', commandText.scratch.does, 'boards', () => void model.shelve('scratch'))),
    snapshot.task.worktree !== null &&
      snapshot.task.review == null &&
      !own &&
      runCommandOf(snapshot.task.runnables, (runnableId) => void model.runProject(runnableId)),
    renameCommandOf((title) => void model.rename(title)),
  )

  const composer = (
    <div className={s.composer}>
      <DraftComposer
        draft={kept}
        commands={commands}
        picks={composing.picks}
        onCommand={setCommanding}
        // What a task that finished and isn't a change is likely told next, for Tab to take; its lead marks it done (settle_task). A
        // review's draft is posted by the person, on it, so nothing is suggested there.
        {...(helpMe.suggestion !== undefined
          ? { suggestion: helpMe.suggestion }
          : settleable && done && !embedded
            ? { suggestion: text.suggest }
            : {})}
        inputRef={voice.inputRef}
        dictation={voice.dictation}
        tray={voice.tray && <DictationTray {...voice.tray} />}
        carried={<CarriedOver here={kept} />}
        // The lines about who answers go on the composer's edge, under the chip, so neither covers the other.
        notice={
          model.error !== null ||
          goalNote !== null ||
          conflict !== null ||
          notInWorkspaceShown ||
          line !== null ||
          aside?.notice != null ||
          turnUndo.notice !== null ||
          pinned.back !== null ? (
            <>
              {aside?.notice}
              {turnUndo.notice}
              {goalNote !== null && <div role="alert">{goalNote}</div>}
              {model.error !== null && (
                <Problem
                  as="div"
                  className={s.failure}
                  action={
                    <>
                      {model.hostSignedOut && onConnections !== undefined && (
                        <LinkButton onClick={onConnections}>{wayOutText.signIn}</LinkButton>
                      )}
                      <LinkButton onClick={model.dismissError}>{text.dismiss}</LinkButton>
                    </>
                  }
                >
                  {model.error}
                </Problem>
              )}
              {conflict !== null && (
                <div>
                  {conflict.words} <LinkButton onClick={() => void model.resolveConflictsNow()}>{conflict.act}</LinkButton>
                </div>
              )}
              {/* Its lead's work on its worker hasn't come back: why, until it has; Try again where trying can help. */}
              {notInWorkspaceShown && (
                <div>
                  {notInWorkspace}{' '}
                  {away ? (
                    <LinkButton onClick={() => dismissAway(snapshot.task.id, awaySince)}>{text.dismiss}</LinkButton>
                  ) : (
                    <LinkButton disabled={model.doing === doing.pushFromWorker} onClick={() => void model.pushFromWorker()}>
                      {text.tryAgain}
                    </LinkButton>
                  )}
                </div>
              )}
              {line !== null && <div>{line}</div>}
              {pinned.back}
            </>
          ) : null
        }
        text={{ sendNowKey: modKey(keys.return) }}
        // What goes on outside the conversation, as one chip over its end: why it waits, what its lead left running, the pull requests it listens to.
        above={
          <>
            {aside?.bar}
            {snapshot.task.goal != null && commanding !== 'goal' && (
              <Goal
                goal={snapshot.task.goal}
                expanded={goalExpanded}
                onExpand={setGoalExpanded}
                objectiveLimit={GOAL_LENGTH}
                {...(setsGoals
                  ? {
                      onPause: () => void model.setGoal({ action: 'pause' }),
                      onResume: () => void model.setGoal({ action: 'resume' }, session?.held === true ? undefined : (chosen ?? undefined)),
                      onEdit: (objective: string) => {
                        setGoalUnsent(undefined)
                        void model.setGoal({ action: 'edit', objective }, undefined, () => setGoalUnsent(objective))
                      },
                      ...(goalUnsent === undefined ? {} : { unsent: goalUnsent }),
                      onPutBack: () => setGoalUnsent(undefined),
                      onClear: () => {
                        setGoalUnsent(undefined)
                        void model.setGoal({ action: 'clear' })
                      },
                    }
                  : {})}
              />
            )}
            <Now ticking={clockRuns}>
              {(now) => (
                <Behind
                  wait={wait}
                  onStopHeld={(taskId) => {
                    // Stopping what a task left running frees its place.
                    const holder = snapshot.task.queued?.holders?.find((one) => one.taskId === taskId)
                    if (holder?.threadId != null) for (const command of holder.running) void model.stopHolding(holder.threadId, command.id)
                  }}
                  // Behind another in its project's line, it can go first in it from here; what continues keeps its order (ADR-065).
                  {...(snapshot.task.front === true ? { onFront: () => void model.moveToFront() } : {})}
                  // Held back while the computer lets fewer work than the number: it starts now, as the person's own start.
                  {...(snapshot.task.queued?.held === undefined ? {} : { onStartAnyway: () => void model.startAnyway() })}
                  processes={pillOf(left, snapshot.task.launches, now)}
                  onStop={(id) => {
                    const run = runIdOf(id)
                    void (run === null ? model.stopBackground(id) : model.stopLaunch(run))
                  }}
                  onDismiss={(id) => void model.clearBackground(id)}
                  onOutput={setOutputOf}
                  // Where it answers opens in the person's browser.
                  onOpenUrl={(id) => {
                    const run = runIdOf(id)
                    const url =
                      run === null
                        ? left.find((command) => command.id === id)?.url
                        : snapshot.task.launches.find((launch) => launch.id === run)?.url
                    // A run's address opens beside the conversation; what the lead left running answers there too.
                    if (url != null) opener.run(url)
                  }}
                  sources={listening}
                  heard={heard}
                  onStopListening={(url) => void model.stopListening(url)}
                  text={listeningText}
                  open={edge === 'runs'}
                  onOpenChange={opens('runs')}
                />
              )}
            </Now>
            {pinned.pills}
          </>
        }
        onSubmit={(body) => submit(body, false)}
        onSendNow={(body) => submit(body, true)}
        steer={steers}
        {...images.props(receiver)}
        comments={comments.map((comment, index) => composerComment(comment, index + 1))}
        onOpenComment={(id) => {
          if (taskId === undefined) return
          const spot = comments.find((one) => one.id === id)?.on
          if (spot?.kind === 'diff') {
            setCommentShown(id)
            show(files.some((file) => file.path === spot.line.path) ? spot.line.path : undefined)
            return
          }
          setFace('talk')
          if (spot?.kind === 'canvas') openCanvas(spot.canvasId, spot.version, false)
          if (spot?.kind === 'page') {
            pages.place(taskId, 'beside')
            pages.reopen(taskId, id)
          }
        }}
        onRemoveComment={(id) => takeOff(kept, id)}
        {...(busy ? { onStopAgent: () => void model.interrupt() } : {})}
        busy={busy}
        queued={queued}
        onEditQueued={edit}
        onSendQueuedNow={sendQueuedNow}
        onUnqueue={(id) => void model.takeBack(id)}
        // An aside's is the coordinator's, in a word: its lead is named in the picker.
        placeholder={
          busy ? (steers ? text.placeholderBusySteer : text.placeholderBusy) : embedded ? text.reply : text.placeholder(receiver.name)
        }
        meter={contextMeter(session, named, model.compact, { usage: snapshot.usage, heading: text.usageHeading })}
        // Another agent's model hands the task to that agent.
        picker={
          <>
            {model.agents.length > 0 && choice !== null && (
              <ModelChoice
                owner={text.lead}
                agents={model.agents}
                projectId={snapshot.project.id}
                value={choice}
                onChange={who.choose}
                {...(onWorker === undefined ? {} : { worker: onWorker })}
                {...(teamed === null ? {} : { onTeam: () => setChangingTeam(true) })}
              />
            )}
            {standIn !== null && (
              <StandInPlace
                given={named(standIn.agentId, standIn.model).name}
                until={standIn.until}
                why={standIn.why}
                onPutBack={() => who.choose({ agentId: standIn.agentId, model: standIn.model, effort: standIn.effort })}
              />
            )}
            {/* Where it works, as Codex says it under its composer: Local, in the person's own checkout (ADR-096). */}
            {snapshot.task.local === true && <LocalPlace path={snapshot.task.worktree} />}
          </>
        }
      />
    </div>
  )

  // The worker its lead runs on, as the project lists it, or by its id where it doesn't now.
  const placedWorker =
    snapshot.task.workerId == null
      ? undefined
      : (workers.find((one) => one.workerId === snapshot.task.workerId) ?? { workerId: snapshot.task.workerId })
  const heldAs = `${snapshot.task.waits?.agentId}:${snapshot.task.waits?.until}`
  // A stuck step's call, answered in the conversation or where the Graph face opens it.
  const stuckCall = (request: AttentionRequest) =>
    request.stuck === null ? null : (
      <StuckCall
        key={request.id}
        request={request}
        stuck={request.stuck}
        agents={model.agents}
        agentName={agentName}
        onAnswer={model.answerStuck}
        onFixWithCoordinator={model.fixWithCoordinator}
        {...(onSignIn === undefined ? {} : { onSignIn })}
        {...(onInstall === undefined ? {} : { onInstall })}
        {...(onConnections === undefined ? {} : { onConnect: onConnections })}
        {...(onOpenWorker === undefined || placedWorker === undefined
          ? {}
          : { worker: { name: workerName(placedWorker), onOpen: () => onOpenWorker(placedWorker.workerId) } })}
        {...(reportProblem === undefined
          ? {}
          : {
              onReport: (step: string) =>
                reportProblem({
                  kind: 'failed',
                  taskId: snapshot.task.id,
                  projectId: snapshot.project.id,
                  threadId: snapshot.threadId,
                  what: reportText.stuck(step),
                }),
            })}
      />
    )
  // Permissions waiting, as one stack with Allow all, in the conversation or where the Graph face opens the step asking:
  // there, opened to be answered, it takes focus, so Enter answers it.
  const permissionCalls = (requests: ReadonlyArray<AttentionRequest>, opened = false) => (
    <PermissionCalls
      requests={requests}
      project={snapshot.project.name}
      focusOnMount={opened || permitting || 'idle'}
      onAnswer={model.answer}
      // Out of what the project always asks about: everything on this task allowed, where it isn't yet; or the rules.
      wayOut={{
        ...(snapshot.task.allowEverything.task || snapshot.task.phase === 'settled'
          ? {}
          : { onAllowEverything: () => void model.setAllowEverything(true) }),
        ...(onRules === undefined ? {} : { onRules }),
      }}
    />
  )

  // What opens the thread, over its rounds, and what closes it, under them: drawn by the task, not again as its rounds are.
  // Whether its work ends in a merge: a task that ends with its branch alone merges nothing, unless a pull request is open for it already.
  const merges =
    snapshot.task.state !== 'done' &&
    snapshot.task.state !== 'abandoned' &&
    snapshot.task.kind !== 'plain' &&
    snapshot.task.kind !== 'review' &&
    (snapshot.task.end !== 'none' || snapshot.task.changes.some((one) => one.state === 'open'))
  const opening = (
    <>
      {fromIssues.length > 0 && !snapshot.earlier && (
        <div className={s.issues}>
          {fromIssues.map((issue) => {
            // The task's tie to it names it alone: two trackers may share its key.
            const tie = issue.link ?? `${issue.product}:${issue.ref}`
            return (
              <div key={tie}>
                {/* A task with a merge says at its issue's foot whether that closes it or leaves it open. */}
                {merges ? (
                  <IssuePart
                    id={issue.key}
                    partOf={issue.partOf === true}
                    onChange={(partOf) => void model.setIssuePart(partOf, issue.link ?? issue.ref)}
                  >
                    <Issue
                      mark={productBrand(issue.product)}
                      source={productName(issue.product)}
                      id={issue.key}
                      tone={issue.product === 'linear' ? 'linear' : 'plain'}
                      title={issue.title}
                      href={issue.url}
                      status={{ state: issueStatus(issue.status.category), label: issue.status.name }}
                      {...(issue.priority === null || issue.priority.level === 'none'
                        ? {}
                        : { priority: { level: issuePriority(issue.priority.level), label: issue.priority.name } })}
                      {...(issue.container === null ? {} : { meta: issue.container })}
                    />
                  </IssuePart>
                ) : (
                  <Issue
                    mark={productBrand(issue.product)}
                    source={productName(issue.product)}
                    id={issue.key}
                    tone={issue.product === 'linear' ? 'linear' : 'plain'}
                    title={issue.title}
                    href={issue.url}
                    status={{ state: issueStatus(issue.status.category), label: issue.status.name }}
                    {...(issue.priority === null || issue.priority.level === 'none'
                      ? {}
                      : { priority: { level: issuePriority(issue.priority.level), label: issue.priority.name } })}
                    {...(issue.container === null ? {} : { meta: issue.container })}
                  />
                )}
              </div>
            )
          })}
        </div>
      )}
      <EarlierTurns
        key={snapshot.threadId}
        earlier={snapshot.earlier}
        load={model.loadEarlier}
        version={snapshot.items}
        loading={model.loadingEarlier}
      />
    </>
  )
  const closing = (
    <>
      {waitingIssues.length > 1 && (
        <div className={s.fileAll}>
          <Button
            variant="signal"
            size="small"
            busy={model.busy.has(presses.fileIssues)}
            onClick={() => void model.fileIssueDrafts(waitingIssues)}
          >
            {text.fileAll(waitingIssues.length)}
          </Button>
        </div>
      )}
      {snapshot.attention.map((request) => (request.kind === 'stuck' && request.stuck !== null ? stuckCall(request) : null))}
      {/* Before a Local task takes the person's checkout: its changes not committed, or a branch of theirs (ADR-096). */}
      {snapshot.attention.map((request) =>
        request.kind === 'checkout' && request.checkout !== undefined ? (
          <CheckoutAsk
            key={afresh.keyOf(request.id)}
            repository={request.checkout.repository}
            holdup={request.checkout.holdup}
            files={request.checkout.files}
            untracked={request.checkout.untracked}
            // A step a newer workspace names that this window doesn't know reads as changes: it still waits for them.
            midway={request.checkout.midway === 'unknown' ? undefined : request.checkout.midway}
            branch={request.checkout.branch}
            onAnswer={(answer) => afresh.follow(request.id, model.answerCheckout(request.id, answer))}
          />
        ) : null,
      )}
      {/* Held for a usage limit with nothing asked of the person: another model can carry it on now, or it keeps waiting. */}
      {snapshot.task.waits !== null && snapshot.attention.length === 0 && (
        <HeldLimit
          key={afresh.keyOf(heldAs)}
          waits={snapshot.task.waits}
          step={snapshot.task.step === 'review' || snapshot.task.step === 'settle' ? snapshot.task.step : 'implement'}
          agents={model.agents}
          agentName={agentName}
          onHandOver={(to) => afresh.follow(heldAs, model.handOverHeld(to))}
          {...(snapshot.task.step === 'review' ? { onSkip: () => afresh.follow(heldAs, model.skipReview()) } : {})}
        />
      )}
      {permissionCalls(snapshot.attention.filter((request) => request.kind === 'permission'))}
    </>
  )
  // The document open beside the thread opens in the editor from its panel.
  const openDoc = openFile === undefined || docInEditor === null ? undefined : () => openFile(docInEditor)

  // The finding you're on, where it is in the file you're on: an editor opens there.
  const onFinding = changes.findings.find((one) => one.id === changes.finding && one.path === changes.selected)
  const editorLine = onFinding?.line ?? firstChange(changes.view)
  return (
    <PageOpenerProvider value={opener}>
      <OpenFinding.Provider value={changes.showFindings}>
        <MessageMotion
          className={embedded ? s.aside : s.window}
          // What moves a message between the thread and its composer: not a word typed or streamed, nor a second ticking.
          version={[snapshot.items, queue, model.pending, shown]}
        >
          {/* The bar is the header: the way back and which task, then where it stands, its faces and what it opens. */}
          {!embedded && (
            <TitleBar
              lights="none"
              end={
                <Now ticking={clockRuns}>
                  {(now) => {
                    const took = tookOf(snapshot, now)
                    const elapsed = elapsedOf(snapshot, now)
                    return (
                      <TaskHeader
                        title={snapshot.task.title}
                        status={status}
                        state={state}
                        {...(why === undefined ? {} : { why })}
                        // Who does each step: while its plan runs, where it stands says so on hover, the reviewer not being the lead.
                        steps={stepsOf(snapshot, lead.name, (agentId, model) => named(agentId, model).name)}
                        {...(took === null ? {} : { took })}
                        {...(elapsed === null ? {} : { elapsed })}
                        faces={(hasGraph ? (['talk', 'out', 'graph'] as const) : (['talk', 'out'] as const)).map((value) => ({
                          value,
                          label: text.faces[value],
                          kbd: text.facesKbd[value],
                        }))}
                        face={shown}
                        onFace={setFace}
                        // Finished and the person's to settle: Done and Keep for later, inside where it stands; else who waits for it.
                        {...(settle !== null
                          ? { beside: settle }
                          : waitsList === undefined && waitedBy.length > 0
                            ? { beside: <TaskWaitedBy waitedBy={waitedBy} /> }
                            : {})}
                        {...(waitsList === undefined ? {} : { waits: waitsList })}
                        parts={partsAt(now)}
                        actions={actionsAt(now)}
                      />
                    )
                  }}
                </Now>
              }
            >
              <BackCrumb
                to={backTo ?? snapshot.project.name}
                kbd={text.backKey}
                title={snapshot.task.title}
                shown={typedTitle}
                titleLevel={1}
                maxLength={TITLE_LENGTH}
                editing={renaming}
                onEditingChange={setRenaming}
                onRename={model.rename}
                onBack={onBack}
              />
            </TitleBar>
          )}
          {/* What a review's lead can reach, in a sentence under the header. */}
          {!embedded && snapshot.task.review != null && (
            <ReachLine className={s.reach} phrases={reachOf(snapshot.task.review, postsTeamReviews)} aria-label={text.reach} />
          )}
          {/* Run it, the person's word: how far to trust the pull request's code, an outside author's asked, the team's at once. */}
          {!embedded && snapshot.task.review != null && snapshot.task.phase !== 'settled' && (
            <div className={s.runIt}>
              {/* Running it, the person takes it back: its copy read only again, and its lead a reader. */}
              {snapshot.task.review.trust !== undefined && (
                <Button size="small" variant="quiet" onClick={() => void model.stopRunning()}>
                  {reachText.stopRunning}
                </Button>
              )}
              {snapshot.task.review.trust === 'full' ? null : snapshot.task.review.outside ? (
                <>
                  {snapshot.task.review.trust === undefined && (
                    <Button size="small" variant="quiet" onClick={() => void model.runIt('safe')}>
                      {reachText.runSafely}
                    </Button>
                  )}
                  <Button size="small" variant="quiet" onClick={() => void model.runIt('full')}>
                    {reachText.trustFully}
                  </Button>
                </>
              ) : (
                <Button size="small" variant="quiet" onClick={() => void model.runIt()}>
                  {reachText.runIt}
                </Button>
              )}
            </div>
          )}
          {!embedded && shown === 'graph' && hasGraph ? (
            <Now ticking={clockRuns}>
              {(now) => {
                const graph = taskGraphOf(snapshot, named, now)
                return (
                  graph !== null && (
                    <GraphFace
                      className={s.graphFace}
                      graph={graph}
                      stuck={stuckCall}
                      permissions={(requests) => permissionCalls(requests, true)}
                      onShow={showInThread}
                      onReview={changes.showFindings}
                      // The composer that says what went wrong is the conversation's: here, the face says it.
                      error={model.error}
                      onDismissError={model.dismissError}
                    />
                  )
                )
              }}
            </Now>
          ) : !embedded && shown === 'out' && !hasOutputsToShow(snapshot) ? (
            <NoOutputsView snapshot={snapshot} lead={lead.name} />
          ) : !embedded && shown === 'out' ? (
            <div
              className={connecting || connectService !== null || host.code !== null ? s.withPanel : s.outputsFace}
              style={host.code !== null && !connecting ? ({ '--panel-width': `${host.bench.width}px` } as CSSProperties) : undefined}
            >
              {/* Its evidence's screenshots open in the lightbox, as the thread's pictures do. */}
              <ThreadShellProvider value={shell}>
                <Outputs
                  snapshot={snapshot}
                  pending={model.doing !== null}
                  doing={model.doing}
                  error={model.error}
                  errorMore={model.errorMore}
                  onAccept={(changes) => void model.accept(changes)}
                  onMergeHere={() => void model.mergeHere()}
                  onOpenChange={() => void model.openChange()}
                  ship={model}
                  onPush={(head, url) => void model.push(head, url)}
                  refused={model.refused}
                  // Bringing a pull request's commits in is the lead's: Althar fetches them, and the note says how to merge them.
                  // oxlint-disable-next-line althar/press-at-once -- What the note says is what the fetch found; the card is busy from the press.
                  onBringIn={(url) =>
                    void model.mergeNote(url).then((note) => {
                      if (note !== null) void say(note)
                    })
                  }
                  onMarkReady={(url) => void model.markReady(url)}
                  onMarkAllReady={(urls) => void model.markAllReady(urls)}
                  merging={model.merging}
                  mergeRefused={model.mergeRefused}
                  mergeStanding={model.mergeStanding}
                  mergeAwaits={model.mergeAwaits}
                  whenGreen={whenGreen}
                  onPostScreenshots={model.postScreenshots}
                  onOpenFile={changes.show}
                  conflict={model.conflict}
                  onPushHere={() => void model.pushHere()}
                  onPushBranch={(open) => void model.pushBranch(open)}
                  onConnect={() => setConnecting(true)}
                  mergeBlocked={model.mergeBlocked}
                  // What holds a merge here back is in the project's own checkout: a terminal there, as Ctrl+` opens one on the project.
                  onOpenCheckout={({ repository, checkedOut }) =>
                    openCheckout(
                      snapshot.project.id,
                      snapshot.task.here.find((one) => one.repository === repository)?.name ?? snapshot.project.name,
                      {
                        ...(repository === null ? {} : { repository }),
                        ...(checkedOut === null ? {} : { checkedOut }),
                      },
                    )
                  }
                  // Only where this window may put it on a host: an older workspace doesn't let a window on another computer.
                  putOnHost={
                    canCall(client, 'ListRepositoryOwners') && canCall(client, 'PublishRepository')
                      ? putOnHostOf(snapshot, connectionList, {
                          putting,
                          onPut: (id, connected) => (connected ? setPutting(id) : setConnectService(id as Service)),
                          onEnd: () => setPutting(null),
                        })
                      : undefined
                  }
                  // So is a conflict to settle, in words the lead acts on.
                  onResolve={() => {
                    model.dismissConflict()
                    void say(text.resolve(conflictsOf(model.conflict ?? '', snapshot.task.here)))
                  }}
                />
              </ThreadShellProvider>
              {connectService !== null ? (
                <ConnectPanel service={connectService} onClose={() => setConnectService(null)} />
              ) : connecting && snapshot.host !== null ? (
                // On the host its remote names, a company's own server's address filled in; closed, the task is read afresh, so
                // its card goes on from the connection, and a pull request opened on the host's own page meanwhile is taken.
                <ConnectPanel
                  service={serviceOfProduct(snapshot.host.product)}
                  instanceUrl={snapshot.host.webUrl}
                  onClose={() => {
                    setConnecting(false)
                    readFiles()
                  }}
                />
              ) : (
                // A file a lead's report names, beside it, as beside the thread.
                host.workbench(null)
              )}
            </div>
          ) : (
            // Its rounds are drawn again as its lead's words stream and its clock ticks; the rest of its face is as the task drew it.
            <LiveRounds snapshot={snapshot} pending={model.pending} streaming={model.streaming} outputs={model.outputs} ticking={clockRuns}>
              {(blocks, versionOf, now) => {
                const reading = readingAt(now)
                return (
                  <ConversationFace
                    host={host}
                    versionOf={versionOf}
                    className={s.face}
                    composer={composer}
                    // An aside sits under the conversation bar, which shades the thread scrolled beneath it.
                    under={embedded}
                    // A document the lead wrote, or a file it names, opens beside the thread on its workbench; a document follows its edits.
                    documentPanel={
                      host.doc && (
                        <KeptDocumentPanel
                          key={host.doc.source ?? host.doc.path ?? host.doc.title}
                          threadId={snapshot.threadId}
                          taskId={snapshot.task.id}
                          worktree={snapshot.task.worktree}
                          doc={host.doc}
                          version={versionOf(wholePath(host.doc.source ?? host.doc.path ?? '', snapshot.task.worktree))}
                          onClose={host.closeDoc}
                          {...(openDoc === undefined ? {} : { onOpen: openDoc })}
                        />
                      )
                    }
                  >
                    <Thread ref={said} label={text.thread} busy={busy}>
                      {opening}
                      <ThreadShellProvider value={shell}>
                        <ThreadWaysContext.Provider value={ways}>
                          <TaskThread
                            // An aside is the coordinator's, as its conversation is; an artifact's chat, and a chat on no
                            // project, speak as themselves.
                            {...(embedded && artifact === undefined && aside?.own !== true ? { signed: coordinatorSigned } : {})}
                            rounds={blocks}
                            gallery={{
                              reportId:
                                [...snapshot.reports, ...snapshot.items]
                                  .filter(
                                    (item) =>
                                      item.kind === 'step_result' && (item.content.step === 'implement' || item.content.step === 'settle'),
                                  )
                                  .sort((a, b) => a.sequence - b.sequence)
                                  .at(-1)?.id ?? '',
                              shots: outcomeOf(snapshot).shots,
                            }}
                            stepAction={stepAction}
                            versionOf={versionOf}
                            settledOf={settledOf}
                            reviewing={reviewingAt(now)}
                            threadId={snapshot.threadId}
                            worktree={snapshot.task.worktree}
                            {...(openFile === undefined ? {} : { openFile })}
                            session={session}
                            retryable={snapshot.retryable}
                            undoable={snapshot.undoable}
                            onUndoFrom={busy || model.pending || model.busy.has(presses.undo) ? undefined : turnUndo.ask}
                            project={snapshot.project.name}
                            // A failed turn is tried again here, unless its step waits on the person, whose call has its ways on.
                            {...(busy || stuckOpen
                              ? {}
                              : { onTryAgain: () => void model.tryAgain(), onCompact: () => void model.compact() })}
                            {...(onSignIn === undefined || stuckOpen ? {} : { onSignIn })}
                            onPassOn={(words) => void model.send(words)}
                            onTrustBot={(login) => client.trustBot({ taskId: snapshot.task.id, login })}
                            {...(onOpenTask === undefined ? {} : { onOpenTask })}
                            {...(reading === null
                              ? {}
                              : {
                                  started: (task: StartedTask) => (
                                    <StartedOf threadId={task.threadId} title={task.title} reading={reading} />
                                  ),
                                })}
                            onAnswerQuestion={model.answerQuestion}
                            {...(asking == null ? {} : { focusQuestion: asking })}
                            run={(run) => (
                              <RunOf
                                run={run}
                                threadTask={snapshot.task.id}
                                onStop={(id) => void model.stopLaunch(id)}
                                onRunAgain={(_taskId, runnableId) => void model.runProject(runnableId)}
                                onHelp={helpMe.help}
                              />
                            )}
                            // An issue the lead drafted is filed from its card, only when the person says.
                            draft={(draft) => (
                              <DraftCard
                                draft={draft}
                                actions={{
                                  onFile: (draftId, revision, atOnce) => void model.fileIssueDraft(draftId, revision, atOnce),
                                  onChange: model.changeIssueDraft,
                                  onDiscard: (draftId) => void model.discardIssueDraft(draftId),
                                  onPrefer: (atOnce) => void model.preferIssueCards(atOnce),
                                }}
                              />
                            )}
                            // Changes to its issue its lead or Althar proposed apply from their card, only when the person says.
                            changes={(changes) => (
                              <ChangesCard
                                changes={changes}
                                actions={{
                                  onApply: (changesId) => void model.applyIssueChanges(changesId),
                                  onDiscard: (changesId) => void model.discardIssueChanges(changesId),
                                  onPrefer: (atOnce) => void model.preferIssueCards(atOnce),
                                }}
                              />
                            )}
                            // A review the lead drafted is posted from its card, only when the person says.
                            review={(draft) => (
                              <ReviewCard
                                draft={draft}
                                actions={{
                                  onChange: model.changeReview,
                                  onPost: (draftId, revision) => void model.postReview(draftId, revision),
                                  onPostFromNow: (draftId, automationId, revision) =>
                                    void model.postReviewsFromNow(draftId, automationId, revision),
                                  onDiscard: (draftId) => void model.discardReview(draftId),
                                }}
                              />
                            )}
                            // A small change's card: Merge as the header's, and Make it a full task (README section 6).
                            smallChange={(card) => (
                              <SmallChangeOf
                                card={card}
                                named={named}
                                projectId={snapshot.project.id}
                                agents={model.agents}
                                busy={model.busy.has(doing.accept)}
                                onMerge={(change) => void model.accept([change])}
                                {...(card.taskId === snapshot.task.id
                                  ? { changes: snapshot.task.changes, mergeStanding: model.mergeStanding }
                                  : {})}
                                {...(onOpenTask === undefined ? {} : { onOpen: onOpenTask })}
                                onShow={showInThread}
                              />
                            )}
                            // Auto's line on moving the lead to a lighter model, with Keep and Undo (README section 7).
                            modelMove={(move, itemId) => <ModelMoveOf move={move} itemId={itemId} named={named} />}
                            // A push the lead asked for is pushed as the outputs push: up to the head it shows.
                            push={(request, at) => (
                              <PushRequestOf
                                request={request}
                                at={at}
                                {...(lead.name === '' ? {} : { by: lead.name })}
                                pushing={model.busy.has(doing.push(request.url))}
                                onPush={(head, url) => void model.push(head, url)}
                              />
                            )}
                          />
                        </ThreadWaysContext.Provider>
                        {/* What the turn at work uses on this computer, under it, where the person is reading; its picture opens as the thread's do. */}
                        <ComputerUse taskId={snapshot.task.id} />
                      </ThreadShellProvider>
                      {closing}
                    </Thread>
                  </ConversationFace>
                )
              }}
            </LiveRounds>
          )}
          {host.lightbox}
          {turnUndo.dialog}
          <QuoteSelected within={said} composer={composing} dictation={voice.dictation} />
          {changingTeam && (
            <ChangeTeam projectId={snapshot.project.id} task={teamed} agents={model.agents} onClose={() => setChangingTeam(false)} />
          )}
          {movingTo !== null && choice !== null && (
            <MovePick
              place={movingTo.name}
              model={movingTo.model}
              agents={model.agents}
              // The first model the lead's agent offers there, to start from; the person picks another as they like.
              start={{
                agentId: choice.agentId,
                model:
                  workerModels(
                    workers.find((one) => one.workerId === movingTo.place),
                    choice.agentId,
                  )?.[0]?.id ?? null,
                effort: null,
              }}
              worker={workers.find((one) => one.workerId === movingTo.place)}
              projectId={snapshot.project.id}
              onMove={(picked) => {
                setMovingTo(null)
                void model.moveTo(movingTo.place, {
                  ...(picked.model === null ? {} : { model: picked.model }),
                  ...(picked.effort === null ? {} : { effort: picked.effort }),
                })
              }}
              onClose={() => setMovingTo(null)}
            />
          )}
          {abandoning && (
            <AbandonTask
              worktree={snapshot.task.worktree === null ? null : shortFolder(snapshot.task.worktree)}
              branch={snapshot.task.branch}
              changes={offered.map((one) => ({
                id: one.url,
                name: `${one.noun} ${one.prefix}${one.number}`,
                host: productName(one.product),
              }))}
              abandoned={leftOpen !== null}
              // Commits that wait for Ship: settling asks first, Ship them or leave them on the branch.
              {...(snapshot.task.held === undefined
                ? {}
                : {
                    held: {
                      commits: snapshot.task.held.commits,
                      onShip: () => {
                        endAbandoning()
                        void model.ship()
                      },
                    },
                  })}
              {...(mergedChange === undefined || !can('leaveOut')
                ? {}
                : {
                    merged: {
                      name: `${mergedChange.short} ${mergedChange.prefix}${mergedChange.number}`,
                      commits: snapshot.task.unshipped?.commits ?? 0,
                    },
                  })}
              busy={model.busy.has(presses.abandon)}
              {...(model.error === null ? {} : { error: model.error })}
              // oxlint-disable-next-line althar/press-at-once -- A dialog the host answers (closing pull requests): it stays open, busy, so a refusal lands in it.
              onAbandon={(choices) =>
                void model
                  .abandon(
                    offered
                      .filter((one) => choices.close.includes(one.url))
                      .map((one) => ({
                        url: one.url,
                        name: `${one.short} ${one.prefix}${one.number}`,
                        deleteBranch: choices.deleteBranch.includes(one.url),
                      })),
                  )
                  .then(({ abandoned, open }) => {
                    // Abandoned, with each it was to close closed: done. One its host wouldn't close stays offered, with why.
                    if (!abandoned) return
                    if (open.length === 0) endAbandoning()
                    else setLeftOpen(open)
                  })
              }
              onClose={endAbandoning}
            />
          )}
          {attaching !== null && (
            <AttachPullRequest
              key={attaching.start === undefined ? 'ask' : 'start'}
              defaultValue={attaching.value}
              {...(attaching.start === undefined
                ? {}
                : {
                    start: attaching.start,
                    onBack: () => {
                      model.dismissError()
                      setAttaching({ value: attaching.value })
                    },
                  })}
              busy={model.busy.has(presses.attach)}
              {...(model.error === null ? {} : { error: model.error })}
              // oxlint-disable-next-line althar/press-at-once -- A dialog the host answers: it stays open, busy, so a refusal lands in it.
              onAttach={(pullRequest, start) =>
                void model.attach(pullRequest, start).then((done) => {
                  if (done === null) return
                  setAttaching(
                    done.kind === 'start' ? { value: pullRequest, start: { name: done.name, source: done.source, own: done.own } } : null,
                  )
                })
              }
              onClose={() => setAttaching(null)}
            />
          )}
          {outputShown !== undefined && threadId !== null && (
            <BackgroundOutput
              threadId={threadId}
              id={outputShown.id}
              name={outputShown.name ?? outputShown.label ?? outputShown.command}
              command={outputShown.command}
              onClose={() => setOutputOf(null)}
            />
          )}
          {changes.open && (
            <ChangeView
              lights="space"
              memory={`changes:${snapshot.task.id}`}
              branch={snapshot.task.branch ?? ''}
              {...(snapshot.task.baseRef === null ? {} : { base: snapshot.task.baseRef.replace(/^origin\//, '') })}
              files={[
                ...files.map((file) => ({ ...file, generated: isGenerated(file.path) })),
                ...changes.untouched
                  .filter((path) => !files.some((file) => file.path === path))
                  .map((path) => ({ path, status: 'modified' as const, add: 0, del: 0, untouched: true })),
                // A refused file can be absent from an older file list, or have been edited back to the task's base.
                ...turnUndo.reviewFiles
                  .filter((path) => !files.some((file) => file.path === path) && !changes.untouched.includes(path))
                  .map((path) => ({ path, status: 'modified' as const, add: 0, del: 0 })),
              ]}
              selected={changes.selected}
              onSelect={changes.select}
              findings={changes.findings}
              finding={changes.finding}
              onFinding={changes.goToFinding}
              comments={lineComments.comments}
              comment={commentShown}
              nextCommentNumber={comments.length + 1}
              onRemoveComment={lineComments.remove}
              onEditComment={lineComments.edit}
              // oxlint-disable-next-line althar/press-at-once -- takeComments removes the waiting notes before the request starts.
              onSendComments={sendComments}
              sendingComments={sendingComments}
              {...(snapshot.task.phase === 'settled' ? {} : { onComment: lineComments.add })}
              view={changes.view}
              onRetry={changes.retry}
              onClose={() => {
                setCommentShown(null)
                changes.close()
              }}
              // A markdown file's pictures are read where the task works; a file it links to that isn't in the change opens in the editor.
              markdown={{ image: pictureOf(snapshot.threadId), ...(openFile === undefined ? {} : { open: openFile }) }}
              // A picture, a PDF, a workbook: as it was before the task, and as it is now.
              viewer={(file) =>
                showsFile(file.path) ? (
                  <FileViewer
                    key={file.path}
                    file={
                      file.status === 'deleted'
                        ? null
                        : viewedFile({ threadId: snapshot.threadId, path: file.path, version: `${file.add}:${file.del}:${ranLast}` })
                    }
                    before={
                      file.status === 'added' || file.untouched === true
                        ? null
                        : viewedFile({ threadId: snapshot.threadId, path: file.from ?? file.path, side: 'before' })
                    }
                    {...(file.status === 'deleted' ? {} : viewedIn(inApp, file.path))}
                  />
                ) : null
              }
              // An editor opens the task's folder there, at the file and its first change.
              actions={
                <OpenIn
                  taskId={snapshot.task.id}
                  {...(changes.selected === null ? {} : { path: changes.selected })}
                  {...(editorLine === undefined ? {} : { line: editorLine })}
                />
              }
            />
          )}
          {/* The project's runs and terminals, along its foot; a new terminal opens in this task's worktree. */}
          {!embedded && (
            <Foot
              projectId={snapshot.project.id}
              taskId={snapshot.task.id}
              where={snapshot.task.title}
              onHelp={helpMe.help}
              // This task's run again, its card in this thread; another's, from the line.
              onRunAgain={(launch) => launch.taskId === snapshot.task.id && void model.runProject(launch.runnableId ?? null) === undefined}
            />
          )}
        </MessageMotion>
      </OpenFinding.Provider>
    </PageOpenerProvider>
  )
}

/**
 * For a task whose one repository is only on this computer: the hosts it can
 * be put on from its card, those connected by their connection and the rest
 * to connect first, and the form that puts it on the one chosen.
 */
const putOnHostOf = (
  snapshot: ThreadSnapshot,
  list: import('@althar/contracts').ConnectionList | null,
  put: { readonly putting: string | null; readonly onPut: (id: string, connected: boolean) => void; readonly onEnd: () => void },
) => {
  const [only] = snapshot.task.here
  if (snapshot.task.here.length !== 1 || only === undefined || only.remote != null) return undefined
  const { ready, hosts } = hostChoices(list)
  const chosen = ready.find((connection) => connection.id === put.putting)
  return {
    hosts,
    onPut: (id: string) =>
      put.onPut(
        id,
        ready.some((connection) => connection.id === id),
      ),
    putting:
      chosen === undefined ? null : (
        <PutOnHost
          projectId={snapshot.project.id}
          repository={only.repository}
          name={only.name}
          branch={only.branch}
          connection={{ id: chosen.id, name: chosen.name, product: chosen.product, thing: thingOn(serviceOfProduct(chosen.product)) }}
          onDone={put.onEnd}
          onBack={put.onEnd}
        />
      ),
  }
}
