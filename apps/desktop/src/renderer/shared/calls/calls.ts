import { type AnsweredFrom, type ClientIdentity, kindWords, type Reviewing, isAnswered, isUndrafted } from '@althar/contracts'

/*
 * What waits on the person, by kind, in the words every place uses for it:
 * the board's cards, the dock, the bar's preview and the workspace
 * (docs/glossary.md). One word a kind (`kindWords`, in contracts, which the
 * runtime's notifications say too), so the same call never reads two ways.
 */

export { isAnswered, isUndrafted, isUnshipped, kindWords } from '@althar/contracts'

/** A call's kind, in its word: an agent's question; out of usage or stuck if it is about a step; else a permission. */
export const callKindOf = (call: { readonly kind: string; readonly stuck: { readonly why: string } | null }): string =>
  call.kind === 'question'
    ? kindWords.question
    : call.kind === 'checkout'
      ? kindWords.checkout
      : call.stuck === null
        ? kindWords.permission
        : call.stuck.why === 'usage_limit'
          ? kindWords.limit
          : call.stuck.why === 'waiting_on_person'
            ? kindWords.waiting
            : kindWords.stuck

/** Where an answer was given at the command line, said in place of the computer's name. */
export const COMMAND_LINE = 'the command line'

/**
 * Where the person answered a call or a question, where it wasn't in this window: the device they answered on, by the
 * name it was paired by, or the command line. This window is the workspace's own (`here` none), or one on another computer's
 * workspace, its connection that device's; nothing for an answer given here, or from before Althar kept where.
 */
export const answeredElsewhere = (from: AnsweredFrom | undefined, here: ClientIdentity | undefined): string | undefined => {
  if (from === undefined) return undefined
  const mine = here === undefined ? from.kind === 'window' : from.kind === here.role && from.deviceId === here.deviceId
  return mine ? undefined : from.kind === 'command_line' ? COMMAND_LINE : from.device
}

/** Where a call waits, in words: its task, or the conversation with the coordinator, for a question the coordinator asks. */
export const whereOf = (call: { readonly taskTitle: string | null }): string => call.taskTitle ?? 'Coordinator'

/**
 * A plain task that finished (DEV-96), or a review answered, or one that
 * finished with no draft to post: it waits in Needs you, as Finished,
 * counted as any work ready, until the person settles it (Done) or keeps it
 * for later. Opening it moves nothing.
 */
export const isFinished = (task: { readonly kind: string; readonly phase: string; readonly reviewing?: Reviewing }): boolean =>
  (task.kind === 'plain' || (task.kind === 'review' && (isAnswered(task.reviewing) || isUndrafted(task.reviewing)))) &&
  task.phase === 'ready'

/**
 * Whether a task is the person's to settle with Done or Keep for later: a
 * finished task that isn't a change, or a change that built nothing (Done
 * only), waiting in Needs you or kept for later. A review with a draft only
 * keeps: it settles as its draft is posted.
 */
export const isSettleable = (task: {
  readonly kind: string
  readonly phase: string
  readonly nothingBuilt?: boolean | undefined
}): boolean =>
  (task.kind !== 'change' || (task.nothingBuilt === true && task.phase === 'ready')) && (task.phase === 'ready' || task.phase === 'kept')

/**
 * Whether a finished task takes Keep for later: any kind, a prototype or a chat that ends on its branch included, waiting
 * in Needs you and not settled (a merged one's later commits wait for a pull request), with no pull request of its own open:
 * that waits on the person on its host, which a kept row doesn't show. Commits held for Ship keep too: they stay held, and
 * Accept or Ship are there when it is opened.
 */
export const takesKeep = (task: { readonly phase: string; readonly state?: string | undefined; readonly pullOpen: boolean }): boolean =>
  task.phase === 'ready' && task.state !== 'done' && task.state !== 'abandoned' && !task.pullOpen

/** What the window says where Done or Keep for later was answered and the task didn't move, by why it didn't. */
export const unmovedText = {
  pullOpen: 'Its pull request is open, so it waits there: merge or close it first.',
  waits: 'Something of it waits on you, so it stays as it was.',
  other: 'Althar couldn’t move it, so it stays as it was.',
}

/**
 * Why a task Done or Keep for later didn't move, as it reads now, where that says so: its pull request open, or a call of it
 * waiting on the person. Under way reads the same for its lead at work, its turn queued, a pull request opening or checks
 * running, so it, and anything else, says only that it stays.
 */
export const unmovedWhy = (task: { readonly phase: string; readonly pullOpen: boolean }): string =>
  task.pullOpen ? unmovedText.pullOpen : task.phase === 'waiting' ? unmovedText.waits : unmovedText.other

/**
 * What a finished lead's report leaves to the person, in a line: the last line of it that asks, else its last line. Null where
 * it said nothing. Bullets and numbers its options come in are dropped.
 */
export const askOf = (summary: string | null | undefined): string | null => {
  const lines = (summary ?? '')
    .split('\n')
    .map((line) => line.replace(/^\s*(?:[-*•]|\d+[.)])\s+/, '').trim())
    .filter((line) => line !== '')
  return lines.findLast((line) => line.endsWith('?')) ?? lines.at(-1) ?? null
}

/**
 * Whether a settleable task takes Done: a plain one, a change that built nothing, a review answered, or one with no draft to
 * post (DEV-315); a review with a draft settles as it is posted.
 */
export const takesDone = (task: {
  readonly kind: string
  readonly reviewing?: Reviewing
  readonly nothingBuilt?: boolean | undefined
}): boolean =>
  task.kind === 'plain' ||
  task.nothingBuilt === true ||
  (task.kind === 'review' && (isAnswered(task.reviewing) || isUndrafted(task.reviewing)))
