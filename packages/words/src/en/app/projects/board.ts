/* A project’s board (features/board). */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** Where one of a task’s changes stands, as a card marks it (contracts’ change marks). */
type Stands = 'unshipped' | 'draft' | 'checking' | 'failing' | 'ready' | 'merged' | 'closed'

const standsWords: Record<Stands, string> = {
  unshipped: 'not shipped',
  draft: 'a draft',
  checking: 'waiting for checks',
  failing: 'checks failing',
  ready: 'ready to merge',
  merged: 'merged',
  closed: 'closed',
}

/** Several changes of one task that stand alike, in a line: both, all three, or two of three. */
const severalStand = (stands: Stands, alike: number, counted: number): string => {
  const every = alike === counted
  const all = every ? (alike === 2 ? 'both' : `all ${number(alike)}`) : `${number(alike)} of ${number(counted)}`
  const All = `${all.charAt(0).toUpperCase()}${all.slice(1)}`
  return stands === 'checking'
    ? `Waiting for checks on ${all}`
    : stands === 'failing'
      ? `Checks failing on ${all}`
      : stands === 'draft'
        ? `${All} drafts`
        : stands === 'unshipped'
          ? every
            ? alike === 2
              ? 'Neither shipped yet'
              : 'None shipped yet'
            : `${All} not shipped`
          : `${All} ${standsWords[stands]}`
}

/** The board (features/board/BoardView.tsx). */
const boardView = {
  label: 'The project’s work',
  /** Chats on Scratch, off the lanes (a task is a conversation plus parts): the chip that lists them. */
  scratch: (count: number) => `Asides · ${number(count)}`,
  scratchLabel: 'Asides',
  startsIn: (seconds: number) => (seconds <= 0 ? 'Starting' : `Starts in ${number(seconds)}s`),
  held: 'Held. Starts when you say',
  /** Over Up next once the person put it in an order of their own, and at its end, the way back. */
  yourOrder: 'In your order',
  oldestFirst: 'Back to oldest first',
  /** A card's menu, in its corner: its button, what it is for, and Copy link, which copies a link that opens Althar on the task. */
  cardMenu: 'Card options',
  cardMenuLabel: 'This task',
  copyLink: 'Copy link',
  /** In a row's menu, where Althar asked its agent a turn that waits for a place: let it go, read with the agent's next turn. */
  cancelTurn: 'Cancel this turn',
  /** In a row held back while the computer lets fewer agents work than the number, where its line was: it starts now. */
  startAnyway: 'Start anyway',
  /** Start anyway answered that nothing of the task waited any more: its press goes back, as one the workspace refused. */
  nothingWaited: 'Nothing of it waited any more.',
  /** The divider over the rows after those held back: they would wait with the person's number too. */
  waitsAnyway: 'Waiting for an agent to finish',
  /** The quiet divider over work under way held for a usage limit or the connection: it goes on by itself once it can. */
  paused: 'Paused',
  /** The one over tasks started Local that wait for the checkout: another task's there, or the person's changes (ADR-091). */
  planned: 'Planned',
  /** Up next while nothing is in it, on a new project or a busy one: how work gets here. */
  upNextEmpty: {
    title: 'Nothing queued',
    how: 'Tell the coordinator what you want done. The tasks it plans line up here.',
    talk: 'Talk to the coordinator',
  },
  step: { implement: 'Implement', review: 'Review' } satisfies Record<'implement' | 'review', string>,
  /** A round of work after its plan, in place of Implement, as the person asked its lead for more. */
  followUp: 'Follow-up',
  conversation: 'Conversation',
  carryOn: 'Resume',
  carryingOn: 'Telling the lead',
  /** A draft whose plan never came: what it is, in place of Stopped, and what carries it on, the coordinator asked for its plan. */
  unplanned: 'No plan yet',
  planIt: 'Plan it',
  planning: 'Asking the coordinator',
  /** What the lead is told to carry on. */
  carryOnNote: 'Carry on.',
  /** What the lead is told to carry on where its branch conflicts: settle that first, as part of going on. */
  carryOnMergingNote: 'Carry on. Your branch conflicts with the default branch: merge it in and settle the conflict first.',
  /** A stopped task's conflict, one quiet line under what stopped it: Carry on settles it too. */
  conflicts: 'Conflicts with the default branch',
  /** Settles a finished task that isn't a change, from its kept row. */
  done: 'Done',
  /** At a card's foot while everything its task asks is allowed, by its own switch or its project's. */
  /** Its folder being set up before its lead starts: the install its lockfile names, or the setup kept for its repository. */
  settingUp: { install: 'Installing dependencies', kept: 'Setting up' } satisfies Record<'install' | 'kept', string>,
  /** A plain task at work: no steps worth showing, and nothing of its own yet. */
  working: 'Working',
  /** A plain task that finished, waiting to be seen. */
  finished: 'Finished',
  /** A review at work, reading someone else's pull request. */
  reading: 'Reading',
  reviewDrafted: 'Review drafted',
  /** A review whose lead finished with nothing drafted to post, as where its draft couldn't be saved: Done settles it. */
  noDraft: 'No draft to post',
  /** A conflict Althar didn't ask its lead to resolve, though the rules say to: asks it anyway (ADR-030). */
  resolveNow: 'Resolve now',
  resolvingNow: 'Asking the lead',
  /** A running change's checks; a ready one's say what stands (shared/standing). */
  checks: {
    passed: (n: number) => plural(n, { one: '1 check passed', other: `All ${number(n)} checks passed` }),
    soFar: (passed: number, total: number) => `${number(passed)} of ${number(total)} checks passed`,
    failed: (n: number) => plural(n, { one: '1 check failed', other: `${number(n)} checks failed` }),
  },
  /** A picture it handed back with no name, as the thread says it. */
  picture: (n: number) => `Image ${number(n)}`,
  findingsSoFar: (n: number) => plural(n, { one: '1 finding so far', other: `${number(n)} findings so far` }),
  blocking: (n: number) => `${number(n)} blocking`,
  verdict: { approve: 'approve', changes: 'request changes', comment: 'comment' } satisfies Record<
    'approve' | 'changes' | 'comment',
    string
  >,
  /** Before the command a permission's card says it asks to run. */
  wantsToRun: 'Wants to run',
  /** What a question's card offers: to answer it, in its task. */
  answer: 'Answer',
  /** A stuck step whose agent is signed out, from its card: Settings, at its sign-in, started. */
  signIn: 'Sign in again',
  merged: (name: string) => `${name} merged`,
  closed: (name: string) => `${name} closed`,
  /** Settled with its pull request open on its host, as the host last said: an abandoned task's, left open. */
  stillOpen: (name: string) => `${name} still open`,
  closeChange: (name: string) => `Close ${name}`,
  abandoned: 'Abandoned',
  showOlder: 'Show older',
  /** What Done and Keep for later do, on hover. */
  doneHint: 'Settle it: it moves to Settled, and what it left running, such as a page, stops.',
  keepHint: 'Take it out of Needs you as it is, with its page still up. Writing to it brings it back.',
  /** The two the Settled lane's head names, while something is kept for later; the one showing in ink. */
  settledOrKept: 'Settled or kept for later',
  /** Running's orders, from the menu on its head: the oldest first, as it is until the person picks, or by where each stands. */
  runningOrder: { label: 'Order', oldest: 'Oldest first', status: 'Status' },
  settledShelf: 'Settled',
  keptShelf: 'Kept',
  /** When a kept task was kept, under its title. */
  keptAt: (ago: string) => `kept ${ago}`,
  /** Settled, while nothing has settled but something was kept for later. */
  nothingSettled: 'Nothing has settled yet.',
  /** Who is stuck, where its agent has no name. */
  theAgent: 'The agent',
  /* How each of a task’s several changes stands, in words after its name. */
  stands: standsWords,
  /** One change among several, and how it stands. */
  oneStands: (name: string, stands: Stands) => `${name}: ${standsWords[stands]}`,
  /** Several that stand alike: how many of the changes counted, and how. At least two. */
  severalStand,
}

/** What shows beside the board (features/board/DockView.tsx). */
const dockView = {
  label: 'Beside the board',
  phase: {
    drafting: 'Being planned',
    planned: 'Up next',
    held: 'Up next',
    running: 'Running',
    waiting: 'Running',
    stopped: 'Stopped',
    ready: 'Ready',
    kept: 'Kept for later',
    settled: 'Settled',
  } satisfies Record<'drafting' | 'planned' | 'held' | 'running' | 'waiting' | 'stopped' | 'ready' | 'kept' | 'settled', string>,
  openTask: 'Open the task',
  review: 'Review the changes',
  openChange: 'Open a pull request',
  openNewChange: 'Open a new pull request',
  stepNote: { now: 'now', done: 'done' },
}

/** Where a task a conversation started stands (features/board/started.ts). */
const started = {
  drafting: 'Drafting',
  /** A held plan starts only when the person says. */
  held: 'Held',
  heldWhy: 'Starts when you say',
  merged: 'Merged',
  kept: 'Kept for later',
  /** Stopped, its work gone on in another task. */
  folded: 'Folded in',
  /** A task that settled, which the board's page doesn't hold any more. */
  settled: 'Settled',
}

/** What the person’s own presses on a task’s work are refused with (features/board/useWorkActions.ts). */
const workActions = {
  noLead: 'No lead to start. Pick an agent for it first.',
  queuedNotStarted: (why: string) => `Queued, but the lead didn't start. ${why}`,
}

/** What waits on the person, listed (features/board/needs.ts). */
const boardNeeds = {
  /** Someone else’s pull request under review: its number and who opened it. */
  reviewing: (number: number, author: string) => `PR #${number} by ${author}`,
}

export const board = { boardView, dockView, started, workActions, boardNeeds }
