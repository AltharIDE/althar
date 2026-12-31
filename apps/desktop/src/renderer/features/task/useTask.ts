import { useQuery } from '@tanstack/react-query'
import { doing, type Doing } from './outputs/actions'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import {
  type CheckoutAnswer,
  ApiError,
  type AgentStatus,
  type AlwaysScope,
  type Attachment,
  type FieldAnswer,
  PAGE,
  type ReviewVerdict,
  type ShipRoute,
  type ShipUnderWay,
  type TaskPlace,
  type ThreadSnapshot,
  type GoalControl,
  nextGoal,
  type UndoTurnResult,
  refusedAs,
  refusalOf,
  touches,
} from '@althar/contracts'
import { words } from '@althar/words'

import { goalsSetBy, messageOf, newCommandId, type StuckAnswer } from '../../data/client'
import {
  type MergeStanding,
  type Pressing,
  mergeStandingOf,
  shownChangeOf,
  useHeldMerges,
  useHoldMerges,
  useMerge,
  useMerging,
  usePressedMerges,
  useTakenOut,
} from '../../data/merges'
import { usePress } from '../../data/press'
import { keys, reads } from '../../data/reads'
import { canPick } from '../../shared/models/agents'
import { type Showing as ShowingOver, useConversation } from '../../shared/conversation/useConversation'
import { unmovedWhy } from '../../shared/calls/calls'
import { headsOf } from '../../shared/merges/mergeHere'
import { commitsToShip } from '../../shared/tasks/shipping'
import { type Choice, startOf } from '../../shared/models/models'
import type { OutputSoFar } from '../../shared/items/handed'
import type { Heard } from '../../shared/items/heard'
import { isSending, withHeadsOwn } from '../../shared/items/items'
import { type Outgoing, sentWith } from '../../shared/composer/useAttachments'
import type { Streamed } from '../../shared/thread/thread'
import { useServices } from '../../data/Services'
import { openHostPage } from '../../shared/window/links'

/*
 * A task's view model: its conversation, as every thread with a composer
 * has it (shared/conversation: its thread as the store has it, the text its
 * lead is streaming, talking to the lead, interrupting it, changing its model
 * and effort or handing the task to another agent with one), and what is the
 * task's own: answering its calls, and steering its course: start its plan
 * now, stop it, resume it, abandon it, reopen it, ship it. Besides its items,
 * it hears its own on the change feed: what it runs, what its lead left
 * running, its project's rules and its card.
 */

/** The task's own presses that show as busy, each by its key, beside its outputs' (`doing`); any other is `act`'s. */
export const presses = {
  /** What the person sends, or hands over with. */
  send: 'send',
  undo: 'undo',
  abandon: 'abandon',
  attach: 'attach',
  /** Its lead's drafted issues, filed in turn. */
  fileIssues: 'file-issues',
  /** Any other: what it changes is read again, and nothing shows it as working. */
  act: 'act',
} as const

/** A task as its head says it. */
type Task = ThreadSnapshot['task']

/**
 * What a press shows of the task before the runtime says so, over the thread as read: held, by its press, until a head
 * read after its answer is shown, so a read from before it never takes it back.
 */
type Shown = (task: Task) => Task

/**
 * A press's change of the task, and the setting it changes: once a press is confirmed, an earlier one of the same setting
 * still waiting for its answer shows no more, as the later is what the person wants. Without a setting, it stands alone.
 */
interface Showing {
  readonly setting?: string
  readonly show: Shown
}

/** A press's change of the task, as its conversation holds it over the thread. */
const overTask = ({ setting, show }: Showing): ShowingOver<ThreadSnapshot> => ({
  ...(setting === undefined ? {} : { setting }),
  show: (snapshot) => ({ ...snapshot, task: show(snapshot.task) }),
})

/** A draft's revision, as its card showed it, where it showed one: a card written before it was said sends none. */
const seenAt = (revision: number | undefined) => (revision === undefined ? {} : { revision })

/** What File all says of the drafts it left as they changed since the person looked, by their titles, and whether others were filed. */
export const changedWords = (titles: ReadonlyArray<string>, others: boolean) => words.app.task.useTask.changed(titles, others)

/** The presses that are the task's own, not its outputs'. */
const OWN: ReadonlySet<string> = new Set(Object.values(presses))

/** A pull request to close as the task is abandoned: its address, its name in the host's words, and whether its branch goes too. */
export interface ToClose {
  readonly url: string
  readonly name: string
  readonly deleteBranch: boolean
}

/** What closing them said, where it didn't all go through. */
export const closeText = {
  stillOpen: words.app.task.useTask.stillOpen,
  branchKept: words.app.task.useTask.branchKept,
}

/** More of what went wrong than its sentence: a failed push's reason, for its way out, and all git said. */
export interface ErrorMore {
  readonly why: string | null
  readonly detail: string | null
}

/** A merge here held back by the person's own checkout: its repository, by its slug, and the branch it has checked out; null where unsaid. */
export interface MergeBlocked {
  readonly repository: string | null
  readonly checkedOut: string | null
}

export interface TaskModel {
  /** The thread's head and the items read so far, oldest first. */
  readonly snapshot: ThreadSnapshot | null
  /** Text still streaming, by thread item: held apart, for what shows it to read (`useStreaming`). */
  readonly streaming: Heard<Streamed>
  /** Commands' output as far as it has come, by their tool call's item, while they run: held apart, for what shows it to read (`usePrinted`). */
  readonly outputs: Heard<OutputSoFar>
  /** Agents that could lead: signed in, or that don't say. */
  readonly agents: ReadonlyArray<AgentStatus>
  /** The agents have been read: none above then means none can lead, not that none are known yet. */
  readonly agentsKnown: boolean
  readonly error: string | null
  /** The error is a code host or tracker that no longer takes Althar's sign-in: signing in to it again in Settings puts it right. */
  readonly hostSignedOut: boolean
  /** Where the error is a push that failed, or git's own failure: why (`denied`, `unreachable`…) and all git said, for Details. */
  readonly errorMore: ErrorMore | null
  /** The files merging it here conflicts in, after a merge that couldn't go ahead for that; null otherwise. */
  readonly conflict: string | null
  readonly dismissConflict: () => void
  /**
   * The error is a merge here refused for what the person has in their own checkout, changed or untracked: theirs to put
   * right, in the repository it names (by its slug, null where it names none) and its working tree that has the branch it
   * names checked out, or to go by a pull request instead. Null once the error is another's.
   */
  readonly mergeBlocked: MergeBlocked | null
  /** The pull request a push was refused by for commits on it that aren't on the branch, by its address; null otherwise. */
  readonly refused: string | null
  /** Of its pull requests being accepted in turn, the one merging now, by its address; null otherwise. */
  readonly merging: string | null
  /** The pull request whose merge the error is about, by its address, so its card says why there; null otherwise. */
  readonly mergeRefused: string | null
  /**
   * Where the merge of its pull request at this address stands, as every Merge of the task shows it in place of the button:
   * merging from the press, in the queue or merged as the runtime reads it; null where it is the person's to merge.
   */
  readonly mergeStanding: (url: string) => MergeStanding | null
  /** Whether the pull request at this address merges later in a press under way, after one before it lands: no Merge of its own meanwhile. */
  readonly mergeAwaits: (url: string) => boolean
  /** What the person sent is on its way, or the lead it starts: until the thread's head is read again after it. */
  readonly pending: boolean
  /** Which action on its outputs is on its way, where one is (see `doing`): the others wait, but aren't working. */
  readonly doing: Doing | null
  /** The presses under way, by key: the outputs' (`doing`), and the task's own (`presses`). */
  readonly busy: ReadonlySet<string>
  /** Earlier items are on their way. */
  readonly loadingEarlier: boolean
  /** Rejects on failure; quiet keeps automatic reads from opening the global error notice. */
  readonly loadEarlier: (quiet?: boolean) => Promise<void>
  /** Reads the files the task changed from git, past what the runtime keeps: for the person looking at them, hand edits and all. */
  readonly readFiles: () => void
  /**
   * Says something to the lead. With no lead working, `start` names the one
   * to start: the message is its first turn, with its brief. A task stopped
   * in the middle of its step resumes with it, on that one; an abandoned one
   * is reopened first. Whether Althar has the message: once it is queued it
   * has, whether or not the lead it starts does, which is said apart.
   */
  readonly send: (body: string, start?: Choice, images?: Outgoing) => Promise<boolean>
  readonly sendNow: (body: string, images?: Outgoing) => Promise<boolean>
  readonly setGoal: (control: GoalControl, start?: Choice, restore?: () => void) => Promise<void>
  /**
   * Takes back a message still waiting its turn: out of the queue at once, false for one still on its way. Where the lead
   * already had it, it comes back as it was, the line says why, and `refused` is called, to put back what it was taken for.
   */
  readonly takeBack: (itemId: string, refused?: () => void) => boolean
  /**
   * Sends a message waiting its turn now, interrupting the lead: out of the queue, and said again, at once. Where the lead
   * already had it, it stays as it was, said why; where Althar didn't take it, `unsent` puts it back to send again.
   */
  readonly sendQueuedNow: (itemId: string, body: string, images?: Outgoing, unsent?: () => void) => void
  readonly undoTurn: (itemId: string) => Promise<UndoTurnResult>
  readonly interrupt: () => Promise<void>
  /** Has the agent on the task compact its context, after what it was told before. */
  readonly compact: () => Promise<void>
  /** Tries its lead's last turn again, where it failed: what the person said in it goes again. */
  readonly tryAgain: () => Promise<void>
  /** Puts the lead on another model or effort, or hands the task to another agent with one. */
  /** Puts the lead on the model and effort chosen; whether it was taken, for the picker to go back to what it was if not. */
  readonly choose: (choice: Choice) => Promise<boolean>
  /** Hands the task to another agent with what the person says, and any images: the new lead's first turn, after its brief. */
  readonly handOver: (choice: Choice, body: string, images?: Outgoing) => Promise<boolean>
  /** Stops the task: every agent on it, until it is resumed. */
  readonly stop: () => Promise<void>
  /** Skips the review of the work under way: ready once its lead is done. */
  /** Whether it went through. */
  readonly skipReview: () => Promise<boolean>
  /** Makes it a change in one move: a reviewer on, and its pull request ending (a task is a conversation plus parts). */
  readonly makeChange: () => Promise<void>
  /** Carries the task on from the step it stopped on, with its last lead. */
  readonly resume: () => Promise<void>
  /** Whether its lead resolves conflicts on its own, otherwise than its project says; null goes back to the project. */
  readonly setResolveConflicts: (on: boolean | null) => Promise<void>
  /** Resolve now: its conflict with its default branch asked of its lead, whatever kept it from being asked. */
  readonly resolveConflictsNow: () => Promise<void>
  /** Allows everything its agents ask, short of what its project never allows, or takes it back: what waits goes ahead. */
  readonly setAllowEverything: (on: boolean) => Promise<void>
  /**
   * Settles it without its change; its worktree and branch stay. A merged one settles without the commits after its pull
   * request, which stay on its branch, and stays merged. Then closes on their hosts the pull requests the person left on,
   * each with its branch there where they said. Whether it was abandoned, and the pull requests it was to close that are
   * still open, by address: what their host said is the model's error.
   */
  readonly abandon: (close?: ReadonlyArray<ToClose>) => Promise<{ readonly abandoned: boolean; readonly open: ReadonlyArray<string> }>
  /** Opens it again, once abandoned, on its worktree and branch. */
  readonly reopen: () => Promise<void>
  /** Settles it as Done, where it finished and isn't a change: what it left running, such as a page, stops. */
  readonly markDone: () => Promise<void>
  /** Takes it out of Needs you as it is, kept for later, where it finished and isn't a change. */
  readonly keep: () => Promise<void>
  /** Gives it another title, in any state; the title shown is Althar's, once it is back. */
  /** Whether it went through. */
  readonly rename: (title: string) => Promise<boolean>
  /**
   * Attaches it to an open pull request it didn't open, by its link or
   * number; `start` starts its branch from that one's head. What happened,
   * or null where it didn't go through and the error says why.
   */
  readonly attach: (pullRequest: string, start: boolean) => Promise<Attachment | null>
  /** Starts its plan now, while it waits to start. */
  readonly startPlan: (planId: string) => Promise<void>
  /** Stops it waiting for another task (tasks wait for their blockers), by that task's id. */
  readonly stopWaiting: (on: string) => Promise<void>
  /** Reopens a task it waits for that was abandoned, by its id. */
  readonly reopenBlocker: (taskId: string) => Promise<void>
  /** Holds its plan until it is started, while it counts down or waits for a free agent. */
  readonly holdPlan: (planId: string) => Promise<void>
  /** Answers a call; with `always`, the answer is kept in the project's rules by that scope. */
  readonly answer: (attentionId: string, decision: 'allow' | 'reject', reason?: string, always?: AlwaysScope) => Promise<boolean>
  /** Answers a step that needs the person. */
  /** Whether it went through: a stuck step whose answer didn't is answerable again. */
  readonly answerStuck: (attentionId: string, answer: StuckAnswer) => Promise<boolean>
  /** False where asking didn't go through, and the card offers it again. */
  readonly fixWithCoordinator: (attentionId: string) => Promise<boolean>
  /** The person's answer to what Althar asked before a Local task takes their checkout (ADR-091): whether it went through. */
  readonly answerCheckout: (attentionId: string, answer: CheckoutAnswer) => Promise<boolean>
  /** Moves the running task between a worktree and Local; with what it asked about the person's checkout, as they saw it, Switch it. */
  readonly move: (to: 'worktree' | 'checkout', consent?: { readonly branch: string | null; readonly head: string }) => Promise<void>
  /** Calls off a move that waits: the task stays where it works. */
  readonly dropMove: () => Promise<void>
  /** Points the running task at another branch to work toward, or its default with null: why it was refused, or null. */
  readonly workToward: (toward: string | null) => Promise<string | null>
  /** Run it, on the pull request a review task reviews: as far as `how` trusts it, the team's own fully. */
  readonly runIt: (how?: 'safe' | 'full') => Promise<void>
  /** Stop running it: the pull request's copy read only again, and its lead a reader. */
  readonly stopRunning: () => Promise<void>
  /** Puts the task on Scratch, or on the board with null (a task is a conversation plus parts). */
  readonly shelve: (shelf: 'scratch' | null) => Promise<void>
  /**
   * Moves it between the workspace and its workers (ADR-103): shown going there at once; there once its lead's turn ends, with
   * its work, its lead on `lead`'s model where its own isn't offered there. Back where it runs calls off a move that waits.
   */
  readonly moveTo: (place: string, lead?: { readonly model?: string; readonly effort?: string }) => Promise<void>
  /** Saves the task's parts, team and the start of its brief as a preset, by name. */
  readonly savePreset: (name: string) => Promise<void>
  /** Stops a helper its lead started, by its id. */
  readonly stopHelper: (helper: string) => Promise<void>
  /** Keep them together: a change its lead split carried onto the task's first. */
  readonly joinChanges: (change: string) => Promise<void>
  /** Drop it: a change's folder goes, its branch stays. */
  readonly dropChange: (change: string) => Promise<void>
  /** Hands its step held for a usage limit to another agent, on the account and model picked, rather than waiting for the reset: whether it went through. */
  readonly handOverHeld: (to: { readonly agentId: string; readonly accountId?: string; readonly model?: string }) => Promise<boolean>
  /** Answers an agent's question: what went wrong, in words, or null when it went through. */
  readonly answerQuestion: (attentionId: string, answers: Readonly<Record<string, FieldAnswer>>) => Promise<string | null>
  /** Marks the task's draft pull request ready for review: the one at `url`, in a task of several. */
  readonly markReady: (url?: string) => Promise<void>
  /**
   * Puts the screenshots Outputs shows in the comment on the pull request at
   * `url`, without the views `leftOut` names: null once they're up, else
   * what went wrong, for the sheet that posted them to say.
   */
  readonly postScreenshots: (url: string, leftOut: ReadonlyArray<string>) => Promise<string | null>
  /** Marks each of these draft pull requests ready for review, in turn: as its menu does, for all of them. */
  readonly markAllReady: (urls: ReadonlyArray<string>) => Promise<void>
  /** Opens the pull request of a task whose work ended on its branch. */
  readonly openChange: () => Promise<void>
  /**
   * Ships what waits on its branch for Ship, on the route chosen for this Ship (`shipChoice`), else its own: its review first
   * where the route has one, then the commits go up, as far as the route goes. It shows under way at once (`shipPressed`).
   */
  readonly ship: () => Promise<void>
  /** The route the person chose for its next Ship, where they changed it from its own; null where they haven't. */
  readonly shipChoice: ShipRoute | null
  readonly chooseShipRoute: (route: ShipRoute) => void
  /** Its Ship as pressed here, under way at once, until a read has it under way (`TaskView.shipping`), or it failed. */
  readonly shipPressed: ShipUnderWay | null
  /** Changes the route of its Ship under way, shown at once (`shipRerouted`) until a read has it. */
  readonly routeShip: (route: ShipRoute) => Promise<void>
  readonly shipRerouted: ShipRoute | null
  /** Ships one of its several changes, in a Ship of its own, with what waits beneath it in its stack: its row's Ship. */
  readonly shipChange: (change: string) => Promise<void>
  /** Fix it, on what its review after a merge found: the lead takes the findings, and its fix ships after the merged pull request. */
  readonly fixAfterMerge: () => Promise<void>
  /** Leave it, on what its review after a merge found: the findings close, and stay in the thread. */
  readonly leaveAfterMerge: () => Promise<void>
  /** Merges the task into its repositories' default branches here, up to the heads it showed; it has no pull request. */
  readonly mergeHere: () => Promise<void>
  /** Pushes what it merged here to the remotes its default branches follow. */
  readonly pushHere: () => Promise<void>
  /** Try again, where its worker's last push failed: the worker pushes its branch, and the workspace takes it in. */
  readonly pushFromWorker: () => Promise<void>
  /**
   * Pushes its branch to its repositories' remotes, up to the heads shown, with the person's own git. Given `open`, only that
   * repository's (by its slug), then opens its page in the browser, the host's own for a new pull request from it, which so
   * isn't missing a commit. Not where the push failed.
   */
  readonly pushBranch: (open?: { readonly repository: string; readonly url: string }) => Promise<void>
  /**
   * Accepts its pull requests: merges each on its host in turn, at the head
   * the person saw, and stops at the first that is refused, so the rest
   * wait; pending throughout.
   */
  readonly accept: (
    changes: ReadonlyArray<{ readonly head: string; readonly url: string; readonly bypassQueue?: boolean }>,
  ) => Promise<void>
  /** Pushes the task's branch to its pull request, up to the commit the person saw: the one at `url`, in a task of several. */
  readonly push: (head: string, url?: string) => Promise<void>
  /** What to tell the lead so its branch takes the pull request's commits in by merging, fetched to it first; null where that failed, having said why. */
  readonly mergeNote: (url: string) => Promise<string | null>
  /** Stops listening to the task's pull request at this address. */
  readonly stopListening: (url: string) => Promise<void>
  /** Changes the review a review task's lead drafted: its verdict, summary, or which comments are kept and what they say. */
  readonly changeReview: (
    draftId: string,
    edit: {
      readonly verdict?: ReviewVerdict
      readonly summary?: string
      readonly comments?: ReadonlyArray<{ readonly id: string; readonly kept?: boolean; readonly body?: string }>
    },
    /** Called where it didn't go through, for the form to stay on what the person wrote. */
    refused?: () => void,
  ) => Promise<void>
  /** Posts that review, as its card showed it (`revision`); or again, after it wasn't posted. */
  readonly postReview: (draftId: string, revision?: number) => Promise<void>
  /** An automation's review: lets its next reviews post themselves, then posts this one, as its card showed it. */
  readonly postReviewsFromNow: (draftId: string, automationId: string, revision?: number) => Promise<void>
  readonly discardReview: (draftId: string) => Promise<void>
  /**
   * Files an issue the lead drafted, as the person says, as its card showed it (`revision`), and, `atOnce`, the rest at once
   * from now on once it went; changes it before; or throws it away.
   */
  readonly fileIssueDraft: (draftId: string, revision?: number, atOnce?: boolean) => Promise<void>
  /** Files each of these drafts in turn, as one press, each as its card showed it: File all. Those changed since are left, and said. */
  readonly fileIssueDrafts: (
    drafts: ReadonlyArray<{ readonly draftId: string; readonly revision?: number | undefined; readonly title: string }>,
  ) => Promise<void>
  readonly changeIssueDraft: (
    draftId: string,
    edit: { readonly title: string; readonly body: string; readonly labels: ReadonlyArray<string> },
    /** Called where it didn't go through, for the form to stay on what the person wrote. */
    refused?: () => void,
  ) => Promise<void>
  readonly discardIssueDraft: (draftId: string) => Promise<void>
  /** Applies changes to the task's issue its lead or Althar proposed, or throws them away. */
  readonly applyIssueChanges: (changesId: string) => Promise<void>
  readonly discardIssueChanges: (changesId: string) => Promise<void>
  /** From an issue card: issues filed and changed at once from now on, or each on a card first, said to the coordinator and the lead. */
  readonly preferIssueCards: (atOnce: boolean) => Promise<void>
  /** Whether the task does only part of an issue it came from (by its ref; its first where none), so its merge comments on it and leaves it open. */
  readonly setIssuePart: (partOf: boolean, issue?: string) => Promise<void>
  /** Stops a command its lead left running. */
  readonly stopBackground: (id: string) => Promise<void>
  /** Stops a command another task's lead left running, which keeps a place this task waits for. */
  readonly stopHolding: (threadId: string, id: string) => Promise<void>
  /** Puts the task, waiting for a free agent, at the front of its project's line. */
  readonly moveToFront: () => Promise<void>
  /** Starts it now, held back though it is, as the person's own start: it shows as no longer waiting at once. */
  readonly startAnyway: () => Promise<void>
  /** Clears one that ended by itself from the list. */
  readonly clearBackground: (id: string) => Promise<void>
  /** Runs what it built, with no agent, in its worktree. */
  /** Runs one of the project's runnables in its worktree, its default without one. */
  /** Whether it went: false where the runtime refused it, saying why in the error. */
  readonly runProject: (runnableId?: string | null) => Promise<boolean>
  readonly stopLaunch: (id: string) => Promise<void>
  readonly clearLaunch: (id: string) => Promise<void>
  readonly dismissError: () => void
}

export const useTask = (threadId: string): TaskModel => {
  const { client, cache, feed, synced } = useServices()
  // Kept by the window: back on the board meanwhile, its card says Merging, and why it didn't, if it doesn't.
  const merge = useMerge()
  const read = reads(client)
  // What a code host or tracker said as it stopped taking Althar's sign-in, so the error offers signing in to it again.
  const [hostSaid, setHostSaid] = useState<string | null>(null)
  // A press refused as its lead's work on its worker hasn't come back: its card says why from the read that follows, and
  // stops saying it once the work is workspace, so the refusal isn't said again beside it, nor kept once it's past.
  const [notInWorkspaceSaid, setNotInWorkspaceSaid] = useState<string | null>(null)
  // A push that failed, or git: why and all git said, kept with its sentence so it goes when the error does.
  const [gitSaid, setGitSaid] = useState<(ErrorMore & { readonly message: string }) | null>(null)
  const thread = useQuery(read.thread(threadId))
  const { refetch } = thread
  const projectId = thread.data?.project.id ?? null
  // A kept screen stops hearing its thread while hidden. Shown again, its latest page catches up where the feed said
  // something of it meanwhile (`missed`), or where it held none to ask by: read again at every return, it was read and
  // decoded on this thread each time, and the runtime read it ahead of the task the person opened next.
  const hiddenAt = useRef<{ readonly threadId: string; readonly at: number } | null>(null)
  useEffect(() => {
    const was = hiddenAt.current
    if (was !== null && was.threadId === threadId && (projectId === null || feed.missed(was.at, { threadId, projectId })))
      void refetch({ cancelRefetch: false })
    return () => void (hiddenAt.current = { threadId, at: feed.now() })
  }, [feed, refetch, threadId, projectId])
  // Its conversation: the thread as the window keeps it, what the person says to its lead, and who leads (shared/conversation).
  const conversation = useConversation<ThreadSnapshot>({
    key: keys.thread(threadId),
    thread,
    threadId,
    head: () => client.getThread({ threadId, limit: 0 }),
    version: (snapshot) => snapshot.conversationVersion,
    // A head of the conversation before an undo rewrote it goes; one after the window last read it reads it whole again.
    over: (head, held) => {
      if ((head.conversationVersion ?? 1) < (held?.conversationVersion ?? 1)) return null
      if (held !== undefined && head.conversationVersion !== held.conversationVersion) return 'whole'
      // The items the window holds, which the store keeps current, but the head's own, as its small change's card, as read now.
      return held === undefined ? head : { ...head, items: withHeadsOwn(held.items, head.items), earlier: held.earlier }
    },
    whole: () => client.getThread({ threadId }),
    headOf: (snapshot) => snapshot.task,
    hear: (event, held, setSnapshot) => {
      // What Althar runs of the project, whole each time: this task's, which the pill over the composer shows.
      if (event._tag === 'Launches') {
        setSnapshot((current) =>
          current.project.id !== event.projectId
            ? current
            : { ...current, task: { ...current.task, launches: event.launches.filter((launch) => launch.taskId === current.task.id) } },
        )
        return true
      }
      // What its lead left running, whole each time: kept on its session, which the pill over the composer shows.
      if (event._tag === 'Background') {
        if (event.threadId === threadId)
          setSnapshot((current) =>
            current.session === null ? current : { ...current, session: { ...current.session, background: event.background } },
          )
        return true
      }
      // Its project's name or rules, which belong to no thread and every thread of it says (`threads`): by the rules' switch
      // it may allow everything now, or no longer. Its head again.
      if (event._tag === 'Changed' && touches(event).some((place) => place.place === 'threads' && place.projectId === held?.project.id))
        return 'head'
      // Its card, which belongs to no thread: what it waits for moved on, as a task it waits for did (tasks wait for their blockers).
      if (event._tag === 'Changed' && event.aggregateType === 'card' && event.aggregateId === held?.task.id) return 'head'
      return undefined
    },
    pickStarts: true,
    noted: (failure) => {
      if (refusedAs(failure, 'ConnectorFailed', 'unauthorized')) setHostSaid(messageOf(failure))
      if (refusedAs(failure, 'NotInWorkspace')) setNotInWorkspaceSaid(messageOf(failure))
      if (failure instanceof ApiError && (refusedAs(failure, 'PushRefused') || refusedAs(failure, 'GitFailed')))
        setGitSaid({ message: messageOf(failure), why: refusalOf(failure)?.why ?? null, detail: failure.detail ?? null })
    },
  })
  const { snapshot } = conversation
  const error = conversation.error !== null && conversation.error === notInWorkspaceSaid ? null : conversation.error
  const { newest, mark, setError, fail, order, setShows, confirm, shown, asSeen } = conversation.tools
  const status = useQuery(read.status()).data
  // Its merges as the window keeps them: pressed and not answered, or answered and not yet read back merged, wherever pressed.
  const shownChange = snapshot === null ? null : shownChangeOf(snapshot.task.changes)
  const windowMerges = useMerging(snapshot === null ? null : [{ taskId: snapshot.task.id, change: shownChange }])
  // Each of its pull requests' merges as the window keeps them, by address: pressed on any screen, this one left and back included.
  const pressedByUrl = usePressedMerges(snapshot?.task.changes ?? null)
  // Those its merge queue took out again since a read had them in it: the person's to merge, though the press hasn't answered.
  const takenOut = useTakenOut(snapshot?.task.changes ?? null)
  const underWay = useRef(pressedByUrl)
  // The pull requests pressed here, Merging at once, until the window's own record of the press takes over.
  const [pressedMerges, setPressedMerges] = useState<ReadonlyMap<string, Pressing>>(new Map())
  // Those a press here merges after the one before has landed: waiting, not merging, and not to be merged on their own meanwhile.
  const [awaitingMerges, setAwaitingMerges] = useState<ReadonlySet<string>>(new Set())
  // The same, held by the window for the press's whole life, wherever it was pressed: back on the task, still not Merge.
  const holdMerges = useHoldMerges()
  const heldMerges = useHeldMerges()
  const heldNow = useRef(heldMerges)
  // Read by a press, not in render: what the window holds as of the last render.
  useEffect(() => {
    underWay.current = pressedByUrl
    heldNow.current = heldMerges
  })
  const agents = useMemo(() => status?.agents.filter(canPick) ?? [], [status])
  // The task's own presses, each its own, in the order its conversation's are made in: what fails is taken back whichever
  // it was, an older one too.
  const pressed = usePress({ order })
  // Ship's route as the person chose it for the next Ship, and as pressed or changed under way, held until a read has it.
  // The choice is kept with the task it was made on, so another task's never shows on this one.
  const [choice, setChoice] = useState<{ readonly taskId: string; readonly route: ShipRoute | null } | null>(null)
  const shipChoice = choice !== null && choice.taskId === snapshot?.task.id ? choice.route : null
  const setShipChoice = (route: ShipRoute | null) => {
    if (snapshot !== null) setChoice({ taskId: snapshot.task.id, route })
  }
  const [shipPressed, setShipPressed] = useState<ShipUnderWay | null>(null)
  const [shipRerouted, setShipRerouted] = useState<ShipRoute | null>(null)
  const [conflict, setConflict] = useState<string | null>(null)
  // A merge here refused for the person's own checkout: its words, so it holds only while that is the error, and where.
  const [blocked, setBlocked] = useState<(MergeBlocked & { readonly message: string }) | null>(null)
  const [refused, setRefused] = useState<string | null>(null)
  const [merging, setMerging] = useState<string | null>(null)
  const [mergeFailed, setMergeFailed] = useState<string | null>(null)
  const taskId = snapshot?.task.id ?? null
  const hasChange = (snapshot?.task.changes.length ?? 0) > 0

  // A task with a pull request asks its host for news as it opens, rather than at the next turn of listening.
  useEffect(() => {
    if (taskId !== null && hasChange) client.refreshTask({ taskId }).catch(() => undefined)
  }, [client, taskId, hasChange])

  // Its screen open, the task is seen: when, kept. It moves nothing: a task that finished waits for the person to settle it.
  useEffect(() => {
    if (taskId !== null) client.seeTask({ taskId }).catch(() => undefined)
  }, [client, taskId])

  // And as it becomes ready in front of the person, however quickly it got there: it has been seen finishing.
  const phase = snapshot?.task.phase ?? null
  useEffect(() => {
    if (phase === 'ready' && taskId !== null && document.visibilityState === 'visible') client.seeTask({ taskId }).catch(() => undefined)
  }, [client, taskId, phase])

  /** Whether its pull request at `url` has merged, as its host reads it now; merged, the task's head shown says so at once. */
  const landed = async (url: string) => {
    const head = await client.getThread({ threadId, limit: 0 })
    const merged = head.task.changes.some((change) => change.url === url && change.state === 'merged')
    if (merged)
      cache.setQueryData<ThreadSnapshot>(keys.thread(threadId), (current) =>
        current === undefined ? head : { ...head, items: current.items, earlier: current.earlier },
      )
    return merged
  }

  const readFiles = useCallback(
    () =>
      void newest(
        'head',
        client.getThread({ threadId, limit: 0, fresh: true }),
        (head) =>
          cache.setQueryData<ThreadSnapshot>(keys.thread(threadId), (current) =>
            current === undefined ? head : { ...head, items: current.items, earlier: current.earlier },
          ),
        fail,
      ),
    [client, cache, threadId, newest, fail],
  )

  /**
   * Runs an action as a press (data/press.ts), as its conversation runs its own: says what went wrong if it did, and
   * reads the thread's head again. It is under way by its own key (`which`), so nothing else shows as busy for it, until a
   * head read begun after its answer is shown, so what it changed shows as it ends: a Push never shows its count from
   * before it went. What it `shows` of the task is there from the press, over whatever is read, until that read is shown;
   * what fails takes it back, whichever press it was, and the line says why.
   */
  const act = useCallback(
    async (action: () => Promise<unknown>, which: string = presses.act, shows?: Shown | Showing) => {
      const showing = typeof shows === 'function' ? { show: shows } : shows
      let press = 0
      const kept = await pressed({
        show: (at) => {
          setError(null)
          mark(which, 1)
          press = at
          if (showing !== undefined) setShows((now) => new Map([...now, [at, overTask(showing)]]))
        },
        send: action,
        back: (failure, at) => {
          setShows((now) => (now.has(at) ? new Map([...now].filter(([one]) => one !== at)) : now))
          fail(failure)
        },
      })
      await confirm(which, press, kept ? showing?.setting : undefined)
    },
    [pressed, setError, mark, setShows, fail, confirm],
  )

  /** A press here is over: the window's record of each merge, by its address, says where it stands from here. */
  const forget = (urls: ReadonlyArray<string>) => {
    const drop = <T>(now: ReadonlyMap<string, T>) => new Map([...now].filter(([url]) => !urls.includes(url)))
    setPressedMerges(drop)
    setAwaitingMerges((now) => new Set([...now].filter((url) => !urls.includes(url))))
  }

  /** Runs an action on the task, once it has been read, as `act` does: by its key, showing what it changes. */
  const onTask = (action: (taskId: string) => Promise<unknown>, which: string = presses.act, shows?: Shown | Showing) =>
    act(async () => (snapshot === null ? undefined : action(snapshot.task.id)), which, shows)

  /** Whether what `press` sends went through, once it is answered: `act` says why it didn't, and answers all the same. */
  const wentThrough = async (press: (send: (sent: Promise<unknown>) => Promise<unknown>) => Promise<unknown>) => {
    let through = true
    await press((sent) =>
      sent.catch((failure: unknown) => {
        through = false
        throw failure
      }),
    )
    return through
  }

  /** Settles it, or keeps it for later, shown at once as its card will be; one the runtime answered without moving says so. */
  const settle = (how: 'done' | 'kept', which: Doing) =>
    act(
      async () => {
        if (snapshot === null) return
        await (how === 'done' ? client.markTaskDone({ taskId: snapshot.task.id }) : client.keepTaskForLater({ taskId: snapshot.task.id }))
        // Not moved, as an aside's Clear finds: read afresh after the answer, never what the cache holds, and say why.
        const after = await client.getThread({ threadId, limit: 0 })
        if (after.task.phase !== (how === 'done' ? 'settled' : 'kept'))
          throw new ApiError({
            reason: 'Unchanged',
            message: unmovedWhy({ phase: after.task.phase ?? '', pullOpen: after.task.changes.some((one) => one.state === 'open') }),
          })
      },
      which,
      { setting: 'phase', show: (task) => ({ ...task, phase: how === 'done' ? 'settled' : 'kept' }) },
    )

  return {
    snapshot,
    streaming: conversation.streaming,
    outputs: conversation.outputs,
    agents,
    agentsKnown: status !== undefined,
    error,
    hostSignedOut: error !== null && error === hostSaid,
    errorMore: error !== null && gitSaid !== null && error === gitSaid.message ? { why: gitSaid.why, detail: gitSaid.detail } : null,
    conflict,
    dismissConflict: () => setConflict(null),
    mergeBlocked: blocked !== null && error === blocked.message ? { repository: blocked.repository, checkedOut: blocked.checkedOut } : null,
    refused,
    merging: merging !== null && takenOut.has(merging) ? null : merging,
    mergeRefused: error === null ? null : mergeFailed,
    mergeStanding: (url) => {
      // The window's record first, once it has the press: it says when the press is answered and it goes into its queue.
      const pressing = takenOut.has(url) ? undefined : (pressedByUrl.get(url) ?? pressedMerges.get(url))
      const unaddressed = snapshot !== null && shownChange?.url === url && windowMerges.unaddressed.has(snapshot.task.id)
      return mergeStandingOf(
        snapshot?.task.changes.find((change) => change.url === url),
        // A merge pressed without its address, on a screen that knew only the task: its shown pull request's.
        (merging === url && !takenOut.has(url)) || pressing !== undefined || (unaddressed && !takenOut.has(url)),
        pressing === 'bypass',
        pressing === 'queue' || (unaddressed && windowMerges.queuing.has(snapshot.task.id)),
      )
    },
    mergeAwaits: (url) =>
      (awaitingMerges.has(url) || heldMerges.has(url)) && merging !== url && !pressedMerges.has(url) && !pressedByUrl.has(url),
    pending: conversation.pending,
    // A merge its queue took out again is the person's, Merge no longer busy, though its press hasn't answered.
    doing:
      [...conversation.busy].find((key) => !OWN.has(key) && !(key === doing.accept && merging !== null && takenOut.has(merging))) ?? null,
    busy: conversation.busy,
    loadingEarlier: conversation.loadingEarlier,
    loadEarlier: conversation.loadEarlier,
    readFiles,
    send: (body, start, images) =>
      shown(
        body,
        'after_current',
        async (accepted) => {
          // Abandoned, what the person says reopens it first, as its menu would; refused, nothing is sent.
          const reopening = snapshot?.task.actions.includes('reopen') === true
          if (reopening && snapshot !== null) await client.reopenTask({ taskId: snapshot.task.id })
          // Queued first, so the lead that starts reads it in its first turn rather than after one of its own.
          await client.send({ threadId, body, disposition: 'after_current', ...sentWith(images) })
          // Althar has it now: a lead that doesn't start is said, and what was said waits in the queue for the next.
          accepted(start !== undefined || snapshot?.session?.held === true)
          if (start === undefined || snapshot === null) return
          // Reopened, it stands where it was, which only the runtime knows: read again.
          const actions = reopening ? (await client.getThread({ threadId, limit: 0 })).task.actions : snapshot.task.actions
          // Stopped in the middle of its step, the task carries that step on, with what the person said first.
          if (actions.includes('resume'))
            await client.resumeTask({ taskId: snapshot.task.id, agentId: start.agentId, model: start.model, effort: start.effort })
          else await client.startSession(startOf(threadId, start))
        },
        images,
      ),
    setGoal: (control, start, restore) =>
      act(
        async () => {
          try {
            const lead = start === undefined ? undefined : startOf(threadId, start)
            await client.setThreadGoal({
              threadId,
              control,
              ...(lead === undefined
                ? {}
                : {
                    lead: {
                      agentId: lead.agentId,
                      ...(lead.model === undefined ? {} : { model: lead.model }),
                      ...(lead.effort === undefined ? {} : { effort: lead.effort }),
                    },
                  }),
            })
          } catch (failure) {
            restore?.()
            throw failure
          }
        },
        presses.act,
        // Who set it shows at once as its workspace will keep it: the person, or another connection from another computer's window.
        { setting: 'goal', show: (task) => ({ ...task, goal: nextGoal(task.goal ?? null, control, goalsSetBy(client)) }) },
      ),
    sendNow: conversation.sendNow,
    undoTurn: async (itemId) => {
      mark(presses.undo, 1)
      try {
        // Undone: the turn and what came after go from the thread from the press, held so over the store's items until the
        // conversation rewritten arrives, and its newest page is read again behind it.
        const from = snapshot?.items.find((item) => item.id === itemId)?.sequence
        const gone = from === undefined ? [] : (snapshot?.items ?? []).filter((item) => item.sequence >= from && !isSending(item.id))
        const commandId = newCommandId()
        const result = await synced.press({ commandId, edits: gone.map((item) => ({ kind: 'item', id: item.id, to: () => null })) }, () =>
          client.undoTurn({ commandId, itemId }),
        )
        void newest('head', client.getThread({ threadId, limit: PAGE }), (fresh) => cache.setQueryData(keys.thread(threadId), fresh), fail)
        return result
      } finally {
        mark(presses.undo, -1)
      }
    },
    takeBack: conversation.takeBack,
    sendQueuedNow: conversation.sendQueuedNow,
    // Interrupted, its goal pauses, as the runtime pauses it: written here, where what it shows is read with it.
    interrupt: () =>
      act(() => client.interrupt({ threadId }), presses.act, {
        setting: 'goal',
        show: (task) => ({ ...task, goal: nextGoal(task.goal ?? null, { action: 'pause' }) }),
      }),
    compact: conversation.compact,
    tryAgain: conversation.tryAgain,
    choose: conversation.choose,
    handOver: conversation.handOver,
    stop: () =>
      onTask((taskId) => client.stopTask({ taskId }), presses.act, {
        setting: 'goal',
        show: (task) => ({ ...task, goal: nextGoal(task.goal ?? null, { action: 'pause' }) }),
      }),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    skipReview: () => wentThrough((send) => onTask((taskId) => send(client.skipReview({ taskId })))),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    makeChange: () => onTask((taskId) => client.shapeTask({ taskId, preset: 'Change' })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    resume: () => onTask((taskId) => client.resumeTask({ taskId })),
    setResolveConflicts: (on) =>
      onTask((taskId) => client.setTaskResolveConflicts({ taskId, resolveConflicts: on }), presses.act, {
        setting: 'resolveConflicts',
        show: (task) => ({ ...task, resolveConflicts: { ...task.resolveConflicts, task: on } }),
      }),
    // Resolve now and Look again: why it waits goes at once, as asking its lead or looking again leaves it; back, with why,
    // where Althar still can't look or ask.
    resolveConflictsNow: () =>
      onTask(
        (taskId) => client.resolveConflictsNow({ taskId }),
        presses.act,
        (task) => ({
          ...task,
          handedBack: null,
          conflictUnsent: null,
          conflictUnchecked: null,
        }),
      ),
    setAllowEverything: (on) =>
      onTask((taskId) => client.setTaskAllowEverything({ taskId, allowEverything: on }), presses.act, {
        setting: 'allowEverything',
        show: (task) => ({ ...task, allowEverything: { ...task.allowEverything, task: on } }),
      }),
    // oxlint-disable-next-line althar/press-at-once -- A dialog the host answers (closing pull requests): it stays open, busy, so a refusal lands in it.
    abandon: async (close = []) => {
      let abandoned = false
      const open: Array<string> = []
      const said: Array<string> = []
      // Merged, the runtime offers leaving out what came after in its place: the person abandons either way.
      const merged = snapshot?.task.actions.includes('leaveOut') === true
      await onTask(async (taskId) => {
        await (merged ? client.leaveOutCommits({ taskId }) : client.abandonTask({ taskId }))
        abandoned = true
        // One at a time, each on its own: one its host refuses doesn't keep the next open.
        for (const one of close) {
          try {
            const { branch } = await client.closePullRequest({ taskId, url: one.url, deleteBranch: one.deleteBranch })
            if (branch !== null) said.push(closeText.branchKept(one.name, branch))
          } catch (failure) {
            open.push(one.url)
            said.push(closeText.stillOpen(one.name, messageOf(failure)))
          }
        }
      }, presses.abandon)
      if (said.length > 0) setError(said.join(' '))
      return { abandoned, open }
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    reopen: () => onTask((taskId) => client.reopenTask({ taskId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    rename: async (title) => {
      let through = true
      await onTask((taskId) =>
        client.renameTask({ taskId, title }).catch((failure: unknown) => {
          through = false
          throw failure
        }),
      )
      return through
    },
    // oxlint-disable-next-line althar/press-at-once -- A dialog the host answers: it stays open, busy, so a refusal lands in it.
    attach: async (pullRequest, start) => {
      let done = null as Attachment | null
      await onTask(async (taskId) => {
        done = await client.attachPullRequest({ taskId, pullRequest, start })
      }, presses.attach)
      return done
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    startPlan: (planId) => act(() => client.startPlan({ planId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopWaiting: (on) => onTask((taskId) => client.stopWaiting({ taskId, on })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    reopenBlocker: (taskId) => act(() => client.reopenTask({ taskId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    holdPlan: (planId) => act(() => client.holdPlan({ planId })),
    // oxlint-disable-next-line althar/press-at-once -- The kit's card shows the answer from the press; this says whether it went through.
    answer: async (attentionId, decision, reason, always) => {
      // Whether it went through: a call whose answer didn't is answerable again.
      let through = true
      await act(() =>
        client
          .answer({
            attentionId,
            decision,
            ...(reason === undefined || reason === '' ? {} : { reason }),
            ...(always === undefined ? {} : { always }),
          })
          .catch((failure: unknown) => {
            through = false
            throw failure
          }),
      )
      return through
    },
    // oxlint-disable-next-line althar/press-at-once -- The kit's card shows the answer from the press; this says whether it went through.
    answerStuck: (attentionId, answer) => wentThrough((send) => act(() => send(client.answerStuck({ attentionId, answer })))),
    // oxlint-disable-next-line althar/press-at-once -- The kit's card shows the answer from the press; this says whether it went through.
    fixWithCoordinator: (attentionId) => wentThrough((send) => act(() => send(client.fixWithCoordinator({ attentionId })))),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    answerCheckout: (attentionId, answer) => wentThrough((send) => act(() => send(client.answerCheckout({ attentionId, answer })))),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    move: (to, consent) => onTask((taskId) => client.moveTask({ taskId, to, ...(consent === undefined ? {} : { consent }) })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    dropMove: () => onTask((taskId) => client.dropMove({ taskId })),
    // A refusal goes back to the field it was asked from, with the name kept there, rather than to the composer.
    // oxlint-disable-next-line althar/press-at-once -- A form the runtime checks: a refusal goes back to the field it was asked from.
    workToward: async (toward) => {
      let refused = null as string | null
      await onTask(async (taskId) => {
        try {
          await client.workToward({ taskId, toward })
        } catch (failure) {
          refused = messageOf(failure)
        }
      })
      return refused
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    runIt: (how) => onTask((taskId) => client.runIt({ taskId, ...(how === undefined ? {} : { how }) })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopRunning: () => onTask((taskId) => client.stopRunning({ taskId })),
    shelve: (shelf) =>
      onTask((taskId) => client.shelveTask({ taskId, shelf }), presses.act, {
        setting: 'shelf',
        show: (task) => ({ ...task, scratch: shelf === 'scratch' }),
      }),
    moveTo: (place, lead) =>
      onTask((taskId) => client.moveTaskTo({ taskId, to: place as TaskPlace, ...(lead === undefined ? {} : { lead }) }), presses.act, {
        setting: 'place',
        // Going there at once; the runtime's word says whether it is there or waits for its lead's turn.
        show: (task) =>
          place === (task.workerId ?? 'workspace')
            ? (({ placing: _gone, ...rest }) => rest)(task)
            : { ...task, placing: { to: place, why: '' } },
      }),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    savePreset: (name) => onTask((taskId) => client.savePreset({ name, taskId })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopHelper: (helper) => onTask((taskId) => client.stopHelper({ taskId, helper })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    joinChanges: (change) => onTask((taskId) => client.joinChanges({ taskId, change })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    dropChange: (change) => onTask((taskId) => client.dropChange({ taskId, change })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    handOverHeld: (to) => wentThrough((send) => onTask((taskId) => send(client.handOverHeld({ taskId, ...to })))),
    answerQuestion: conversation.answerQuestion,
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    markReady: (url) =>
      act(
        async () => (snapshot === null ? undefined : client.markReady({ taskId: snapshot.task.id, ...(url === undefined ? {} : { url }) })),
        doing.markReady(url ?? ''),
      ),
    postScreenshots: (url, leftOut) =>
      snapshot === null
        ? Promise.resolve(null)
        : client.postScreenshots({ taskId: snapshot.task.id, url, leftOut }).then(
            () => null,
            (failure: unknown) => messageOf(failure),
          ),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    markAllReady: (urls) =>
      act(async () => {
        if (snapshot === null) return
        for (const url of urls) await client.markReady({ taskId: snapshot.task.id, url })
      }, doing.markAllReady),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    openChange: () =>
      act(
        async () =>
          snapshot === null
            ? undefined
            : commitsToShip(snapshot.task) > 0
              ? client.ship({ taskId: snapshot.task.id })
              : client.openChange({ taskId: snapshot.task.id }),
        snapshot !== null && commitsToShip(snapshot.task) > 0 ? doing.ship : doing.openChange,
      ),
    ship: () => {
      if (snapshot === null) return Promise.resolve()
      const route = shipChoice ?? snapshot.task.shipRoute?.route
      // Under way at once, at its first stop; held until the read after it lands, which has the Ship as the runtime has it.
      if (route !== undefined) setShipPressed({ route, at: route.review ? 'review' : 'push' })
      const taskId = snapshot.task.id
      return act(async () => {
        await client.ship({ taskId, ...(shipChoice === null ? {} : { route: shipChoice }) })
        // Shipped: the choice was this Ship's. Refused, it stays, for the next press.
        setShipChoice(null)
      }, doing.ship).finally(() => setShipPressed(null))
    },
    shipChoice,
    chooseShipRoute: setShipChoice,
    shipPressed,
    routeShip: (route) => {
      if (snapshot === null) return Promise.resolve()
      setShipRerouted(route)
      const taskId = snapshot.task.id
      return act(async () => client.routeShip({ taskId, route })).finally(() => setShipRerouted(null))
    },
    shipRerouted,
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    shipChange: (change) =>
      act(async () => (snapshot === null ? undefined : client.ship({ taskId: snapshot.task.id, change })), doing.ship),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    fixAfterMerge: () =>
      act(
        async () =>
          snapshot === null
            ? undefined
            : client.fixAfterMerge({
                taskId: snapshot.task.id,
                ...(snapshot.task.afterMerge?.url === undefined ? {} : { url: snapshot.task.afterMerge.url }),
              }),
        doing.fixAfterMerge,
      ),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    leaveAfterMerge: () =>
      act(
        async () =>
          snapshot === null
            ? undefined
            : client.leaveAfterMerge({
                taskId: snapshot.task.id,
                ...(snapshot.task.afterMerge?.url === undefined ? {} : { url: snapshot.task.afterMerge.url }),
              }),
        doing.leaveAfterMerge,
      ),
    markDone: () => settle('done', doing.markDone),
    keep: () => settle('kept', doing.keep),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    mergeHere: () =>
      act(async () => {
        setConflict(null)
        setBlocked(null)
        if (snapshot === null) return
        try {
          await client.mergeHere({ taskId: snapshot.task.id, heads: headsOf(snapshot.task.here) })
        } catch (failure) {
          // Conflicting with the default branch is the lead's to settle: the window offers to ask it.
          if (failure instanceof ApiError && refusedAs(failure, 'CantMerge', 'conflicts')) setConflict(failure.detail ?? '')
          // What the person has in their own checkout is theirs: the window offers to open it, or a pull request instead.
          if (failure instanceof ApiError && (refusedAs(failure, 'CantMerge', 'busy') || refusedAs(failure, 'CantMerge', 'untracked')))
            setBlocked({
              message: messageOf(failure),
              repository: failure.code?._tag === 'CantMerge' ? (failure.code.repository ?? null) : null,
              checkedOut: failure.code?._tag === 'CantMerge' ? (failure.code.checkedOut ?? null) : null,
            })
          throw failure
        }
      }, doing.mergeHere),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    pushHere: () => act(async () => (snapshot === null ? undefined : client.pushHere({ taskId: snapshot.task.id })), doing.pushHere),
    // Shown gone at once, as the push it asks for would leave it; back, with the worker's reason, where that push fails too.
    pushFromWorker: () =>
      act(
        async () => (snapshot === null ? undefined : client.pushFromWorker({ taskId: snapshot.task.id })),
        doing.pushFromWorker,
        (task) => ({ ...task, notInWorkspace: null }),
      ),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    pushBranch: (open) =>
      act(async () => {
        if (snapshot === null) return
        // Each repository with a remote, at the head the person saw: a commit the lead made since isn't pushed unseen. For a
        // page to open, only that one's: its siblings aren't published unasked, nor can one of theirs refused hold it back.
        const heads = snapshot.task.here.flatMap((repo) =>
          repo.remote == null || repo.head === null || (open !== undefined && repo.repository !== open.repository)
            ? []
            : [{ repository: repo.repository, head: repo.head }],
        )
        if (heads.length === 0) return
        await client.pushBranch({ taskId: snapshot.task.id, heads })
        // Pushed, or it would have thrown: its page opens on what it now has.
        if (open !== undefined) openHostPage(open.url)
      }, doing.pushBranch),
    accept: (pressed) => {
      // One already under way, wherever it was pressed, isn't merged again.
      const changes = pressed.filter((change) => !underWay.current.has(change.url) && !heldNow.current.has(change.url))
      const [first, ...later] = changes
      if (first === undefined) return Promise.resolve()
      const urls = changes.map((change) => change.url)
      setPressedMerges((now) => new Map([...now, [first.url, first.bypassQueue === true ? 'bypass' : 'merge']]))
      setAwaitingMerges((now) => new Set([...now, ...later.map((change) => change.url)]))
      const release =
        snapshot === null
          ? () => {}
          : holdMerges(
              snapshot.task.id,
              later.map((change) => change.url),
            )
      return act(async () => {
        setMergeFailed(null)
        if (snapshot === null) return
        try {
          for (const [at, change] of changes.entries()) {
            setAwaitingMerges((now) => {
              const next = new Set(now)
              next.delete(change.url)
              return next
            })
            // Pressed on its own meanwhile, wherever: not merged twice.
            if (at > 0 && underWay.current.has(change.url)) continue
            setMerging(change.url)
            try {
              await merge({
                taskId: snapshot.task.id,
                head: change.head,
                url: change.url,
                ...(change.bypassQueue ? { bypassQueue: true } : {}),
              })
            } catch (failure) {
              setMergeFailed(change.url)
              throw failure
            }
            // The next builds on this one, so it merges only once this one has landed: not while its host's merge queue still
            // holds it, nor while its host is still landing it. Pressed again, what is left merges from there.
            if (at < changes.length - 1 && !(await landed(change.url))) return
            // Landed: it says Merged from the read that found it so, not Merging till the press ends.
            forget([change.url])
          }
        } finally {
          setMerging(null)
        }
      }, doing.accept).finally(() => {
        release()
        forget(urls)
      })
    },
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    push: (head, url) =>
      act(
        async () => {
          setRefused(null)
          if (snapshot === null) return
          try {
            await client.push({ taskId: snapshot.task.id, head, ...(url === undefined ? {} : { url }) })
          } catch (failure) {
            // Commits on it the branch doesn't have are the lead's to bring in: the card says so, and offers to ask it, in place of an error.
            if (refusedAs(failure, 'PushRefused', 'behind')) {
              setRefused(url ?? (snapshot.task.changes.find((one) => one.state === 'open') ?? snapshot.task.changes.at(-1))?.url ?? '')
              return
            }
            throw failure
          }
        },
        doing.push(url ?? ''),
      ),
    // oxlint-disable-next-line althar/press-at-once -- A read: what the note says is what the fetch finds; the card is busy from the press.
    mergeNote: async (url) => {
      let note: string | null = null
      await act(async () => {
        if (snapshot === null) return
        note = await client.mergeNote(snapshot.task.id, url)
        setRefused(null)
      }, doing.bringIn(url))
      return note
    },
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopListening: (url) => onTask((taskId) => client.stopListening({ taskId, url })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    changeReview: (draftId, edit, refused) =>
      act(() =>
        client.changeReviewDraft({ draftId, ...edit }).catch((failure: unknown) => {
          refused?.()
          throw failure
        }),
      ),
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    postReview: (draftId, revision) => act(() => asSeen(draftId, () => client.postReviewDraft({ draftId, ...seenAt(revision) }))),
    // Its next reviews post themselves only once this one went, as the person saw it: one refused turns nothing on.
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    postReviewsFromNow: (draftId, automationId, revision) =>
      act(async () => {
        await asSeen(draftId, () => client.postReviewDraft({ draftId, ...seenAt(revision) }))
        await client.setAutomationPostsReviews({ automationId, on: true })
      }),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    discardReview: (draftId) => act(() => client.discardReviewDraft({ draftId })),
    fileIssueDraft: conversation.fileIssueDraft,
    // Each as its card showed it: one changed since is left, its card read again, and the rest are filed; then it says which.
    // oxlint-disable-next-line althar/press-at-once -- Long work at the code host, the tracker or git, under way by its key from the press: what it did is theirs to say.
    fileIssueDrafts: (drafts) =>
      act(async () => {
        const changed: Array<string> = []
        for (const { draftId, revision, title } of drafts)
          await asSeen(draftId, () => client.fileIssueDraft({ draftId, ...seenAt(revision) })).catch((failure: unknown) => {
            if (!refusedAs(failure, 'DraftChanged')) throw failure
            changed.push(title)
          })
        if (changed.length > 0)
          throw new ApiError({ reason: 'DraftChanged', message: changedWords(changed, changed.length < drafts.length) })
      }, presses.fileIssues),
    changeIssueDraft: conversation.changeIssueDraft,
    discardIssueDraft: conversation.discardIssueDraft,
    applyIssueChanges: conversation.applyIssueChanges,
    discardIssueChanges: conversation.discardIssueChanges,
    preferIssueCards: conversation.preferIssueCards,
    // Shown at once on the issue it names, by the task's tie to it or its key; with none named, on the task's first.
    setIssuePart: (partOf, issue) =>
      onTask((taskId) => client.setTaskIssuePart({ taskId, partOf, ...(issue === undefined ? {} : { issue }) }), presses.act, {
        setting: `issuePartOf:${issue ?? ''}`,
        show: (task) => {
          const named = (one: { readonly link?: string | undefined; readonly ref: string }, at: number) =>
            issue === undefined ? at === 0 : one.link === issue || one.ref === issue
          const first = task.fromIssues?.[0]
          return {
            ...task,
            ...(first === undefined || named(first, 0) ? { issuePartOf: partOf } : {}),
            ...(task.fromIssues === undefined
              ? {}
              : { fromIssues: task.fromIssues.map((one, at) => (named(one, at) ? { ...one, partOf } : one)) }),
          }
        },
      }),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopBackground: (id) => act(() => client.stopBackground({ threadId, id })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    stopHolding: (holder, id) => act(() => client.stopBackground({ threadId: holder, id })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    moveToFront: () => onTask((taskId) => client.moveInLine({ taskId, to: 0 })),
    startAnyway: () =>
      onTask(
        (taskId) => client.startAnyway({ taskId }),
        presses.act,
        (task) => ({ ...task, queued: null }),
      ),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: under way by its key from the press, it shows once the runtime has it and the thread is read again.
    clearBackground: (id) => act(() => client.clearBackground({ threadId, id })),
    // oxlint-disable-next-line althar/press-at-once -- Runs shows it starting from the press; this answers whether it went.
    runProject: async (runnableId = null) => {
      let went = true
      await act(async () => {
        try {
          if (snapshot !== null)
            await client.runProject({
              projectId: snapshot.project.id,
              taskId: snapshot.task.id,
              threadId,
              ...(runnableId === null ? {} : { runnableId }),
            })
        } catch (failure) {
          went = false
          throw failure
        }
      })
      return went
    },
    stopLaunch: conversation.stopLaunch,
    clearLaunch: conversation.clearLaunch,
    dismissError: conversation.dismissError,
  }
}
