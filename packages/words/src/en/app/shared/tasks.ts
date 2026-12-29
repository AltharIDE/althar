/* A task as its card, its header and Needs you say it (shared/tasks). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** A step of git’s a checkout is part way through, as far as the workspace names it (contracts’ CheckoutMidway). */
type Midway = 'merge' | 'rebase' | 'cherry-pick' | 'revert' | 'am' | 'unknown'

/** Why a task waits for the person’s checkout, as far as its words say it (contracts’ CheckoutWait). */
type Wait =
  | { readonly why: 'taken'; readonly by: { readonly title: string } }
  | {
      readonly why: 'changes'
      readonly repository: string
      readonly overwrites?: ReadonlyArray<string> | undefined
      readonly midway?: Midway | undefined
    }

const standing = {
  commits: (n: number): string => plural(n, { one: '1 commit', other: `${number(n)} commits` }),
  parted: (short: string) => `Branch and ${short} have parted`,
  unpushed: (n: number, short: string): string => `${standing.commits(n)} not on the ${short}`,
  going: (n: number, short: string): string => `${standing.commits(n)} going up to the ${short}`,
  /** Commits to push that bring the branch up to date with the one the pull request conflicts with: pushing them clears the conflict. */
  pushResolves: (target: string | null) => `The push should resolve the conflict${target === null ? '' : ` with ${target}`}`,
  conflict: (target: string | null) => (target === null ? 'Has a merge conflict' : `Conflicts with ${target}`),
  failed: (failing: ReadonlyArray<string>, failed: number) =>
    failing.length === 1 ? `${failing[0]} failed` : plural(failed, { one: '1 check failed', other: `${number(failed)} checks failed` }),
  running: (passed: number, total: number) => `Checks running, ${number(passed)} of ${number(total)} passed`,
  cancelled: (cancelled: ReadonlyArray<string>) =>
    plural(cancelled.length, { one: `${cancelled[0]} cancelled`, other: `${number(cancelled.length)} checks cancelled` }),
  passed: (n: number) => plural(n, { one: '1 check passed', other: `All ${number(n)} checks passed` }),
  /** Checks its host doesn't require that failed or were cancelled: nothing in the way, so no red (#1117). */
  optional: (names: ReadonlyArray<string>) =>
    plural(names.length, { one: `Optional ${names[0]} failed`, other: `${number(names.length)} optional checks failed` }),
  passedRequired: (n: number) => plural(n, { one: '1 required check passed', other: `All ${number(n)} required checks passed` }),
  /** Its host takes the required ones as met, though some were skipped or said nothing rather than passed. */
  metRequired: (n: number) => plural(n, { one: 'Required check met', other: `All ${number(n)} required checks met` }),
  /** Some skipped, or said nothing: not all passed, though none is in the way. */
  soFar: (passed: number, total: number) => `${number(passed)} of ${number(total)} checks passed`,
  none: 'No checks ran',
  next: {
    merge: 'Accept and merge',
    push: (n: number) => plural(n, { one: 'Push 1 commit', other: `Push ${number(n)} commits` }),
    resolve: 'Ask the lead to resolve it',
    fix: 'Ask the lead to fix it',
  },
  /** While a next thing done from where it is shown is under way. */
  doing: {
    merge: 'Merging',
    push: (n: number) => plural(n, { one: 'Pushing 1 commit', other: `Pushing ${number(n)} commits` }),
  },
  /** After one failed: what happened, and the button that tries it again. */
  nextFailed: {
    merge: (why: string) => `Merge failed: ${why}`,
    push: (why: string) => `Push failed: ${why}`,
    ship: (why: string) => `Ship failed: ${why}`,
    fix_after_merge: (why: string) => `Fix it failed: ${why}`,
    again: 'Try again',
  },
  /** What a screen reader hears of the button for a next thing, naming the pull request it acts on. */
  label: {
    merge: (where: string) => `Accept and merge ${where}`,
    push: (n: number, where: string) => plural(n, { one: `Push 1 commit to ${where}`, other: `Push ${number(n)} commits to ${where}` }),
    mergeAgain: (where: string) => `Try merging ${where} again`,
    pushAgain: (n: number, where: string) =>
      plural(n, { one: `Try pushing 1 commit to ${where} again`, other: `Try pushing ${number(n)} commits to ${where} again` }),
  },
}

/**
 * What waits on a task's branch for Ship (a task is a conversation plus
 * parts, "A tweak waits for Ship"), as its card, its header and Needs you
 * say it: how many commits, and Ship, which reviews them where the plan has a
 * reviewer before the work ships, and then sends them up.
 */
const ship = {
  commits: (n: number) => `${standing.commits(n)} not shipped`,
  ship: 'Ship',
  shipping: 'Shipping',
  failed: (why: string) => `Ship failed: ${why}`,
  label: (n: number) => `Ship ${standing.commits(n)}`,
  /** What Ship does, on hover: its review reads them first, where the plan has a reviewer, and then they go up. */
  hint: (n: number, reviewed: boolean) =>
    reviewed ? `Its review reads ${standing.commits(n)} first, then they go up` : `${standing.commits(n)} go up`,
  again: (n: number) => `Try shipping ${standing.commits(n)} again`,
}

/**
 * A review after a merge, in the same task (a task is a conversation plus
 * parts): what it found waits on the person, for the change that merged, as
 * its card, its header and Needs you say it, with Fix it and Leave it.
 */
const afterMerge = {
  /** Under the word, which already says what it found: which merge it was about. */
  after: (change: string) => `After ${change} merged`,
  sentence: (n: number, change: string) => `Review found ${number(n)} after ${change} merged`,
  fix: 'Fix it',
  fixing: 'Fixing',
  /** What Fix it does, on hover. */
  fixHint: (change: string) => `The lead fixes them, and its fix goes up as a new pull request after ${change}`,
  leave: 'Leave it',
  leaving: 'Leaving',
  leaveHint: 'Close the findings: they stay in the thread',
}

const steps = {
  label: { implement: 'Implement', review: 'Review' } satisfies Record<'implement' | 'review', string>,
  /** A round of work after its plan, in place of Implement (ADR-034), and what it does there. */
  followUp: 'Follow-up',
  followingUp: 'Following up',
  /** What it does while on a step, by the step's key. */
  now: {
    implement: 'Implementing',
    review: 'Reviewing',
    settle: 'Settling the review',
    publish: 'Opening the pull request',
    // A conflict round's lead, once the task's steps are done: the conflict with its default branch, or the checks on the merge.
    conflict: 'Resolving a conflict',
    checks: 'Fixing the checks',
    // A change while its checks run, whether or not the person has seen it (ADR-040, DEV-173).
    checks_running: 'Checks running',
    // Its commits going up on their own as its lead's turn ends (ADR-072), until they're on its pull request.
    pushing: 'Pushing',
    // Its pull request, as the person pressed Merge, until its host says it merged (data/merges).
    merging: 'Merging',
    // Its pull request in its branch's merge queue, until its host merges it or the queue takes it out (data/merges).
    merge_queue: 'In the merge queue',
  } as Readonly<Record<string, string>>,
  /** Its Ship past its push, its step still the opening of its pull request: the stop it is at, as Ship's button says it. */
  shipAt: { ready: 'Marking ready', merge: 'Merges once checks pass' } satisfies Record<'ready' | 'merge', string>,
  /** Stopped with its pull request ready to merge as it is: the word, and that it can be accepted all the same. */
  stoppedMergeable: 'Stopped, ready to merge',
  stoppedBy: {
    declined: 'Stopped when you declined a command',
    interrupted: 'Stopped when you interrupted it',
    althar: 'Stopped by Althar',
  } satisfies Record<'declined' | 'interrupted' | 'althar', string>,
  /** Who stopped it, where that is on record: a lead by its task's title. */
  stoppedByWho: {
    person: 'Stopped by you',
    coordinator: 'Stopped by the coordinator',
    lead: (task: string) => `Stopped by ${task}`,
    aLead: 'Stopped by another task’s lead',
  },
  /** Its work went on in another task: where, in place of who stopped it. */
  folded: (task: string) => `Folded into ${task}`,
  /** Who stopped it, followed by the reason it gave. */
  because: (by: string, why: string) => `${by}: ${why}`,
}

/** A step of git's, as it is said: `git am` by its name, and one a newer workspace names that this window doesn't know, plainly. */
const stepOf = (midway: Midway) => (midway === 'unknown' ? 'step of git’s' : midway === 'am' ? 'git am' : midway)

/** The files git doesn't track that it won't switch the checkout over, in a few words: the one, or how many. */
const overWords = (repository: string, files: ReadonlyArray<string>) =>
  plural(files.length, {
    one: `${repository}’s untracked ${files[0]} is`,
    other: `${number(files.length)} of ${repository}’s untracked files are`,
  })

const local = {
  /** Up next, what it waits for, in place of its place in line. */
  after: (wait: Wait) =>
    wait.why === 'taken'
      ? `After ${wait.by.title}`
      : wait.overwrites !== undefined && wait.overwrites.length > 0
        ? `Once ${overWords(wait.repository, wait.overwrites)} moved or removed`
        : wait.midway !== undefined
          ? `Once ${wait.repository}’s ${stepOf(wait.midway)} is finished`
          : `Once ${wait.repository}’s changes are committed`,
  /** On a card or in the header, what it waits for. */
  waits: (wait: Wait) =>
    wait.why === 'taken'
      ? `Waits for Local: ${wait.by.title} is there`
      : wait.overwrites !== undefined && wait.overwrites.length > 0
        ? `Waits until ${overWords(wait.repository, wait.overwrites)} moved or removed`
        : wait.midway !== undefined
          ? `Waits until ${wait.repository}’s ${stepOf(wait.midway)} is finished`
          : `Waits until ${wait.repository}’s changes are committed`,
  /** Its word, as a waiting card says it. */
  word: 'Waits for Local',
  /** Where it works, beside the lead's model, and in full on pointing. */
  place: 'Local',
  inCheckout: 'Works in your checkout',
  inCheckoutAt: (path: string) => `Works in your checkout, ${path}`,
}

/** A task that waits on others (shared/tasks/blockers.ts). */
const blockers = {
  startsWhen: (names: ReadonlyArray<string>) => `Starts when ${list(names)} ${plural(names.length, { one: 'merges', other: 'merge' })}`,
  held: (when: string) => `Held. ${when}, and you say`,
  abandoned: (name: string) => `${name} was abandoned`,
  /** On a task that waits for this one: what else it waits for, or when it starts. */
  alsoWaits: (names: ReadonlyArray<string>) => `Also waits for ${list(names)}`,
  startsOnce: 'Starts once this merges',
  heldToo: 'Held; waits for your word too',
}

/** The mark of a task a stand-in leads for a while (shared/tasks/StandInPlace.tsx). */
const standIn = {
  place: (given: string) => `For ${given}`,
  why: (given: string, when: string, why: 'limit' | 'low' | 'stall' = 'limit') =>
    why === 'stall'
      ? `${given} ended its step without a report and leads again once the step is done. Press to put it back now.`
      : `${given} ${why === 'low' ? 'was nearly out of usage' : 'ran out of usage'} and leads again${when === '' ? ' once it’s back' : ` at ${when}`}. Press to put it back now.`,
}

/** What runs for a task (shared/tasks/running.ts). */
const running = {
  /** Said in place of the address of a preview reached through a worker, where it has none to show. */
  preview: 'preview',
}

export const tasks = { standing, ship, afterMerge, steps, local, blockers, standIn, running }
