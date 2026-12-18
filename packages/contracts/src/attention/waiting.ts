import { words } from '@althar/words'

import type { ChangeSummary, TaskPhase } from '../api/shared'
import { isBlocked, pushResolves, standingOf } from './standing'

/*
 * What waits on the person, the one rule every place counts and says it by:
 * the board's Needs you and its tabs, the workspace, the edge of the screen, the
 * bar's preview, a task's header, and the runtime's Dock badge, menu bar
 * count and notifications. A task's card says where it stands (its phase);
 * from its cards and the calls that wait, `waitingOn` places each task, and
 * `readyWordOf` says a ready one in a word. Asides, chats on Scratch, are
 * off it but for a call of theirs.
 */

/**
 * What waits on the person, by kind, in the words every place uses for it (docs/glossary.md): one word a kind.
 * Each is read as it is asked for, since a process chooses its locale after this module loads.
 */
export const kindWords = {
  get permission() {
    return words.errors.work.waiting.permission
  },
  get stuck() {
    return words.errors.work.waiting.stuck
  },
  get waiting() {
    return words.errors.work.waiting.waiting
  },
  get question() {
    return words.errors.work.waiting.question
  },
  get checkout() {
    return words.errors.work.waiting.checkout
  },
  get limit() {
    return words.errors.work.waiting.limit
  },
  get ready() {
    return words.errors.work.waiting.ready
  },
  get nothingBuilt() {
    return words.errors.work.waiting.nothingBuilt
  },
  get unshipped() {
    return words.errors.work.waiting.unshipped
  },
  get drafted() {
    return words.errors.work.waiting.drafted
  },
  get finished() {
    return words.errors.work.waiting.finished
  },
  get notShipped() {
    return words.errors.work.waiting.notShipped
  },
  get replied() {
    return words.errors.work.waiting.replied
  },
  get stopped() {
    return words.errors.work.waiting.stopped
  },
  get abandoned() {
    return words.errors.work.waiting.abandoned
  },
  get issues() {
    return words.errors.work.waiting.issues
  },
  get issueChanges() {
    return words.errors.work.waiting.issueChanges
  },
}

/** What a task's lead left for the person on a tracker, in a word: issues to file first, else changes to its issue. */
export const issuesWordOf = (issues: { readonly drafts: number; readonly changes: number } | undefined): string =>
  (issues?.drafts ?? 0) > 0 ? kindWords.issues : kindWords.issueChanges

/** A ready change's word, where it isn't plainly ready to accept. */
export const readyText = {
  get mergeConflict() {
    return words.errors.work.ready.mergeConflict
  },
  get blocked() {
    return words.errors.work.ready.blocked
  },
  get readyOnPush() {
    return words.errors.work.ready.readyOnPush
  },
  get checksStuck() {
    return words.errors.work.ready.checksStuck
  },
  get toPush() {
    return words.errors.work.ready.toPush
  },
}

/** What a review after a merge found, in a word: how many. */
export const foundWords = (n: number) => words.errors.work.found(n)

/** What a review task's card knows of its review: whether it was posted, whether a draft waits since, and whether it ever had one. */
export type Reviewing =
  | { readonly posted: unknown; readonly waiting?: boolean | undefined; readonly drafted?: boolean | undefined }
  | null
  | undefined

/**
 * A review whose review was posted, written to again, that its lead answered
 * drafting nothing to post: finished, as a quick task is (ADR-051).
 */
export const isAnswered = (reviewing: Reviewing): boolean => reviewing != null && reviewing.posted != null && reviewing.waiting === false

/**
 * A review that never had a draft saved, as where its lead's draft couldn't be (DEV-315). Once its lead has finished, Done
 * settles it, as nothing will ever post. One whose draft the person discarded isn't.
 */
export const isUndrafted = (reviewing: Reviewing): boolean => reviewing != null && reviewing.drafted === false

/** Whether a task has commits after its last pull request merged or closed (or with none), and no pull request open to accept. */
export const isUnshipped = (task: {
  readonly unshipped?: unknown
  readonly change?: { readonly state: string } | null | undefined
}): boolean => task.unshipped != null && task.change?.state !== 'open'

/** What of a ready task its word is read from: the card's own fields, `change` the pull request it shows. */
export interface ReadyTask {
  readonly kind?: string | undefined
  readonly change?: ChangeSummary | null | undefined
  readonly reviewing?: Reviewing
  readonly handedBack?: string | null | undefined
  readonly conflictUnsent?: string | null | undefined
  readonly notInWorkspace?: string | null | undefined
  readonly unshipped?: unknown
  readonly nothingBuilt?: boolean | undefined
  readonly held?: unknown
  readonly replied?: string | undefined
  readonly afterMerge?: { readonly state: string; readonly findings: number } | undefined
}

/**
 * Whether a ready task's Ship or Merge waits for its lead's last work on its worker to come back: a change, or commits
 * held for Ship, whose card says it hasn't. A task with nothing to ship or merge waits on nothing.
 */
export const waitsToComeBack = (task: Pick<ReadyTask, 'kind' | 'notInWorkspace' | 'held'>): boolean =>
  task.notInWorkspace != null && task.kind !== 'review' && (task.kind !== 'plain' || task.held !== undefined)

/** Which word `readyWordOf` says, so a notification can say the same one in the window's language. */
export type ReadyKind = { readonly key: 'found'; readonly findings: number } | { readonly key: Exclude<ReadyWord, 'found'> }

/** Each word a ready task may be in, as `ReadyKind` names it. */
export const READY_WORDS = [
  'found',
  'drafted',
  'blocked',
  'notShipped',
  'finished',
  'replied',
  'mergeConflict',
  'nothingBuilt',
  'unshipped',
  'ready',
  'readyOnPush',
  'toPush',
  'checksStuck',
] as const
export type ReadyWord = (typeof READY_WORDS)[number]

/**
 * Which word a ready task is in, as its card, its header, the workspace, the edge, the
 * bar and a notification all say it. What a review after a merge found
 * comes first; then a review drafted; a change, or what waits for Ship,
 * whose lead's last work on its worker hasn't come back; what waits for
 * Ship; a task that isn't a change, finished. A change: its lead's answer,
 * unread, where no open pull request says more; a conflict that is the
 * person's (its lead couldn't resolve it, or wasn't asked); nothing built;
 * commits for a new pull request; its open pull request with something in
 * its way, or what a push puts right, or checks still running that Althar
 * gave up waiting on; else ready to accept. Each says what the person is
 * asked, never a state alone: its lead's answer, unread, comes before checks
 * that only run.
 */
export const readyKindOf = (task: ReadyTask): ReadyKind => {
  if (task.afterMerge?.state === 'found') return { key: 'found', findings: task.afterMerge.findings }
  if (task.kind === 'review' && !isAnswered(task.reviewing)) return { key: 'drafted' }
  // Its lead's last work still on its worker: nothing of it ships or merges until it comes back.
  if (waitsToComeBack(task)) return { key: 'blocked' }
  if (task.held !== undefined) return { key: 'notShipped' }
  if (task.kind === 'plain' || task.kind === 'review') return { key: 'finished' }
  const latest = task.change ?? null
  const change = task.unshipped == null || latest?.state === 'open' ? latest : null
  if (task.replied !== undefined && latest?.state !== 'open' && task.unshipped == null) return { key: 'replied' }
  // Its lead's answer, unread, beside an open pull request whose checks only run: reading it is what is asked, not the checks.
  const blockers = latest?.state === 'open' ? standingOf(latest).blockers : []
  const quiet = blockers.some((one) => one.kind === 'running') && blockers.every((one) => one.kind === 'running' || one.kind === 'going')
  if (task.replied !== undefined && quiet && task.handedBack == null && task.conflictUnsent == null) return { key: 'replied' }
  if (task.handedBack != null || task.conflictUnsent != null) return { key: 'mergeConflict' }
  if (task.nothingBuilt === true) return { key: 'nothingBuilt' }
  if (change === null && task.unshipped != null) return { key: 'unshipped' }
  if (change?.state !== 'open') return { key: 'ready' }
  const standing = standingOf(change)
  if (isBlocked(standing)) return { key: 'blocked' }
  if (pushResolves(standing)) return { key: 'readyOnPush' }
  // Its checks still run: commits the person pushes come first, as pushing runs them again; else Althar gave up waiting on
  // them, the person's to look at. Never "Ready to accept", nor a state alone.
  if (standing.blockers.some((one) => one.kind === 'running'))
    return standing.next?.kind === 'push' ? { key: 'toPush' } : { key: 'checksStuck' }
  return { key: 'ready' }
}

/** A ready task's word, by its kind, in the language in use. */
export const readyKindWord = (kind: ReadyKind): string => {
  switch (kind.key) {
    case 'found':
      return foundWords(kind.findings)
    case 'drafted':
      return kindWords.drafted
    case 'blocked':
      return readyText.blocked
    case 'notShipped':
      return kindWords.notShipped
    case 'finished':
      return kindWords.finished
    case 'replied':
      return kindWords.replied
    case 'mergeConflict':
      return readyText.mergeConflict
    case 'nothingBuilt':
      return kindWords.nothingBuilt
    case 'unshipped':
      return kindWords.unshipped
    case 'ready':
      return kindWords.ready
    case 'readyOnPush':
      return readyText.readyOnPush
    case 'toPush':
      return readyText.toPush
    case 'checksStuck':
      return readyText.checksStuck
  }
}

export const readyWordOf = (task: ReadyTask): string => readyKindWord(readyKindOf(task))

/** The pull request a task's card shows, out of all of them: the first still open, else the latest. */
export const shownChangeOf = <C extends { readonly state: string }>(changes: ReadonlyArray<C>): C | null =>
  changes.find((change) => change.state === 'open') ?? changes.at(-1) ?? null

/** Whether every pull request of these still open is in its merge queue: its host merges them, and none is the person's meanwhile. */
export const inMergeQueue = (changes: ReadonlyArray<Pick<ChangeSummary, 'state' | 'queued'>>): boolean => {
  const open = changes.filter((change) => change.state === 'open')
  return open.length > 0 && open.every((change) => change.queued === true)
}

/**
 * Whether the pull request a task's card shows, out of all of them, is in its merge queue, as the board, the home, its
 * header and its change card all say it: another of its, in another repository, may wait for that one to land.
 */
export const shownQueued = (changes: ReadonlyArray<Pick<ChangeSummary, 'state' | 'queued'>>): boolean => {
  const shown = shownChangeOf(changes)
  return shown !== null && inMergeQueue([shown])
}

/**
 * Whether a ready task is in its merge queue: the pull request its card shows
 * is queued, and another of its, in another repository, waits for that one
 * to land. Its host is at work on it, not the person, until it lands or the
 * queue takes it out.
 */
export const queuedToMerge = (task: {
  readonly phase: string | null
  readonly change: Pick<ChangeSummary, 'state' | 'queued'> | null
}): boolean => task.phase === 'ready' && task.change !== null && inMergeQueue([task.change])

/** What of a task's card placing it reads. */
export interface Placed {
  readonly taskId: string
  readonly phase: TaskPhase | null
  readonly change: Pick<ChangeSummary, 'state' | 'queued'> | null
  readonly scratch?: boolean | undefined
  /** Issues its lead drafted, and changes it proposed to its issue, waiting for the person. */
  readonly issues?: { readonly drafts: number; readonly changes: number } | undefined
  /** The tasks its plan waits for, and how each stands, before it starts (tasks wait for their blockers). */
  readonly waitsFor?: ReadonlyArray<{ readonly stands: string }> | undefined
  /** What a trusted review bot found that waits for the person's answer, in a line: its pull request is out of rounds. */
  readonly botsHeld?: string | null | undefined
}

/**
 * Whether a plan not started waits for a task that was abandoned (tasks wait
 * for their blockers): it starts by itself no more, and waits on the person
 * instead, in Needs you, to start anyway, reopen that one or stop waiting.
 */
export const blockerAbandoned = (task: Pick<Placed, 'phase' | 'waitsFor'>): boolean =>
  (task.phase === 'planned' || task.phase === 'held') && (task.waitsFor ?? []).some((one) => one.stands === 'abandoned')

/** What of a call placing it reads. */
export interface Asked {
  readonly id: string
  readonly taskId: string | null
  readonly createdAt: string
}

/** An aside, a chat on Scratch: off the board's lanes and every count, but for a call of its that waits, and once it is settled. */
export const isAside = (task: Pick<Placed, 'scratch' | 'phase'>): boolean =>
  task.scratch === true && task.phase !== 'waiting' && task.phase !== 'settled'

/**
 * The calls that stand for what waits on the person: a task that waits on
 * several shows its oldest, once (answering it brings the next), and the
 * calls no waiting task holds each stand alone. So a task with two calls is
 * one thing everywhere.
 */
export const standingCalls = <C extends Asked>(
  tasks: ReadonlyArray<{ readonly taskId: string; readonly phase: string | null }>,
  calls: ReadonlyArray<C>,
): ReadonlyArray<C> => {
  const waiting = new Set(tasks.filter((task) => task.phase === 'waiting' || task.phase === 'stopped').map((task) => task.taskId))
  const oldest = new Map<string, C>()
  for (const call of calls) {
    if (call.taskId === null || !waiting.has(call.taskId)) continue
    const held = oldest.get(call.taskId)
    if (held === undefined || call.createdAt < held.createdAt) oldest.set(call.taskId, call)
  }
  return calls.filter((call) => call.taskId === null || !waiting.has(call.taskId) || oldest.get(call.taskId) === call)
}

/** Where what waits on the person stands, each thing once. */
export interface WaitingOn<T, C> {
  /** Tasks that wait on a call of the person's, with the call that stands for them: its oldest. */
  readonly waiting: ReadonlyArray<{ readonly task: T; readonly call: C }>
  /** Tasks that wait on nothing but issues their lead drafted, or changes it proposed to their issue, for the person. */
  readonly issues: ReadonlyArray<T>
  /** Calls no waiting task holds: the coordinator's questions, a held plan's. */
  readonly calls: ReadonlyArray<C>
  /** Stopped tasks with no open call: held Up next until the person resumes them, outside Needs you (but for a bot's findings that wait). */
  readonly stopped: ReadonlyArray<T>
  /** Work ready for the person: every ready task, but one its host is merging. */
  readonly ready: ReadonlyArray<T>
  /** Plans that wait for a task that was abandoned: no longer Up next, but the person's (`blockerAbandoned`). */
  readonly abandoned: ReadonlyArray<T>
  /** Tasks said to wait whose call isn't read yet: under way until it is, never in Needs you for a moment (DEV-173). */
  readonly unread: ReadonlyArray<T>
}

/**
 * Where each task waits on the person, if it does, from its card and the
 * calls that wait: on a call (its oldest standing for it), on issues to file
 * or apply, or ready, or a plan waiting for a task that was abandoned; stopped tasks with no call wait Up next; an aside off all of it. `merging`: tasks the
 * person is merging, at work until they settle, as one in its merge queue.
 */
export const waitingOn = <T extends Placed, C extends Asked>(
  tasks: ReadonlyArray<T>,
  calls: ReadonlyArray<C>,
  merging: ReadonlySet<string> = new Set(),
): WaitingOn<T, C> => {
  const shown = tasks.filter((task) => !isAside(task))
  const standing = standingCalls(shown, calls)
  const held = new Map(standing.flatMap((call) => (call.taskId === null ? [] : [[call.taskId, call] as const])))
  const waits = shown.filter((task) => task.phase === 'waiting' || (task.phase === 'stopped' && held.has(task.taskId)))
  const waiting = waits.flatMap((task) => {
    const call = held.get(task.taskId)
    return call === undefined ? [] : [{ task, call }]
  })
  const asked = (task: T) => (task.issues?.drafts ?? 0) + (task.issues?.changes ?? 0) > 0
  const issues = waits.filter((task) => !held.has(task.taskId) && asked(task))
  const folded = new Set(waits.map((task) => task.taskId))
  // Findings that wait for the person's answer are theirs to answer in Needs you, as the task's lead stopped or not.
  const holds = (task: T) => task.phase === 'stopped' && !held.has(task.taskId) && task.botsHeld != null
  return {
    waiting,
    issues,
    calls: standing.filter((call) => call.taskId === null || !folded.has(call.taskId)),
    stopped: shown.filter((task) => task.phase === 'stopped' && !held.has(task.taskId) && !holds(task)),
    ready: shown.filter((task) => (holds(task) || (task.phase === 'ready' && !queuedToMerge(task))) && !merging.has(task.taskId)),
    abandoned: shown.filter(blockerAbandoned),
    unread: waits.filter((task) => !held.has(task.taskId) && !asked(task)),
  }
}

/** How many things wait on the person, each once: what the board's Needs you, its tab, the workspace, the edge and the Dock count. */
export const waitingCount = (on: Omit<WaitingOn<unknown, unknown>, 'unread'>): number =>
  on.waiting.length + on.issues.length + on.calls.length + on.ready.length + on.abandoned.length

/**
 * How many things wait on the person in each project, by its id, as its board counts them: a project's dot, its tab, its
 * row on the home and the tabs a window opens with all take it, so none lights where a board's Needs you is empty.
 */
export const waitingIn = <T extends Placed & { readonly projectId: string }, C extends Asked & { readonly projectId: string }>(
  tasks: ReadonlyArray<T>,
  calls: ReadonlyArray<C>,
  merging: ReadonlySet<string> = new Set(),
): ReadonlyMap<string, number> => {
  const projects = new Map<string, { readonly tasks: Array<T>; readonly calls: Array<C> }>()
  const place = (projectId: string) => {
    const found = projects.get(projectId) ?? { tasks: [], calls: [] }
    projects.set(projectId, found)
    return found
  }
  for (const task of tasks) place(task.projectId).tasks.push(task)
  for (const call of calls) place(call.projectId).calls.push(call)
  return new Map([...projects].map(([projectId, one]) => [projectId, waitingCount(waitingOn(one.tasks, one.calls, merging))]))
}
