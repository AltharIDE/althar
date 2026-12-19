/* @althar/ui/board. */

import { formats } from '../../formats'

const { number, plural } = formats('en-GB')

/** Board: the lanes. Their names are the vocabulary's, beside these. */
interface BoardText {
  /** The chevron on a lane's head, by the lane's name. */
  collapse: (lane: string) => string
  /** A collapsed lane's rail, by the lane's name and how many it holds. */
  expand: (lane: string, count: number) => string
  /** The chevron on Needs you's head while something waits in it. */
  stays: string
  /** The button on a lane's head that chooses its order, by the lane's name. */
  sort: (lane: string) => string
  /** What an empty lane says, where its consumer doesn't say more: what will be here, then how it gets here. */
  empty: Record<'next' | 'running' | 'you' | 'settled', { title: string; how: string }>
}

const lanes: BoardText = {
  collapse: (lane) => `Collapse ${lane}`,
  expand: (lane, count) => `Expand ${lane}, ${number(count)}`,
  stays: 'Needs you stays open while something waits on you',
  sort: (lane) => `Sort ${lane}`,
  empty: {
    next: { title: 'Nothing queued', how: 'The tasks the coordinator plans line up here.' },
    running: { title: 'Nothing running', how: 'A task shows here while an agent works on it.' },
    you: { title: 'Nothing needs you', how: 'Questions, permissions and finished work wait here.' },
    settled: { title: 'Nothing settled yet', how: 'Merged and finished tasks are kept here.' },
  },
}

/** A task's card on the board. */
interface BoardCardText {
  /** A kind's word on the card; a plain task has none. */
  kind: Record<'change' | 'review' | 'plain', string>
  /** A kind's word for a task in the person's own checkout (ADR-091): with Local after it, or Local alone. */
  local: (kind: string) => string
  /** The automation whose run it is. */
  from: (automation: string) => string
  /** The task whose lead started it (ADR-097). */
  startedBy: (task: string) => string
  /** What comes before the parent's title, where the title opens the parent. */
  startedByLead: string
  /** What its work goes into, where it isn't the default branch (ADR-093), for a screen reader: the card shows an arrow. */
  toward: (branch: string) => string
  /** How many changes it holds, where it holds several (a task is a conversation plus parts). */
  changes: (count: number) => string
  /** The worker its task runs on (ADR-103), for a screen reader: the tag shows its name alone. */
  runsOn: (worker: string) => string
  /** The same, of a worker that has gone offline. */
  runsOnOffline: (worker: string) => string
  /** That worker gone offline, after its name. */
  offline: string
  /** An artifact's own chat, said in its kind's place, with the artifact's glyph (ADR-104). */
  artifact: string
}

const boardCard: BoardCardText = {
  kind: {
    // A change is the usual kind: unsaid, so the word only shows where a task is something else.
    change: '',
    review: 'Review',
    plain: '',
  },
  local: (kind) => (kind === '' ? 'Local' : `${kind} · Local`),
  from: (automation) => `From ${automation}`,
  startedBy: (task) => `Started by ${task}`,
  startedByLead: 'Started by',
  toward: (branch) => `Toward ${branch}`,
  changes: (count) => plural(count, { one: '1 change', other: `${number(count)} changes` }),
  runsOn: (worker) => `Runs on ${worker}`,
  runsOnOffline: (worker) => `Runs on ${worker}, offline`,
  offline: 'Offline',
  artifact: 'Artifact',
}

/** The line up next: the menu that moves a row in it. */
interface NextLineText {
  /** The grip's name: what it moves. */
  grip: (title: string) => string
  menu: string
  front: string
  up: string
  down: string
  back: string
}

const nextLine: NextLineText = {
  grip: (title) => `Move ${title} in the line`,
  menu: 'Move in the line',
  front: 'Move to the front of the line',
  up: 'Move up',
  down: 'Move down',
  back: 'Move to the back of the line',
}

/** A pull request's chip on a card. */
interface PullChipText {
  number: (n: number) => string
}

const pullChip: PullChipText = { number: (n) => `#${n}` }

/** The pictures a task handed back, on its card. */
interface ThumbsText {
  /** The pictures, as a list, for assistive technology. */
  label: string
  /** One still being made, in its place. */
  making: string
}

const thumbs: ThumbsText = { label: 'Pictures', making: 'Being made' }

/** How many findings a review has, on its card. */
interface FindingsText {
  count: (n: number) => string
}

const findings: FindingsText = { count: (n) => plural(n, { one: '1 finding', other: `${number(n)} findings` }) }

/** The ways a finished task that isn't a change moves on: on its card, and in its header. */
interface SettleWaysText {
  done: string
  keep: string
  ship: string
  fix: string
  leave: string
  /** A glyph's tooltip: its name, then what it does. */
  named: (name: string, hint: string) => string
}

const settleWays: SettleWaysText = {
  done: 'Done',
  keep: 'Keep for later',
  ship: 'Ship',
  fix: 'Fix it',
  leave: 'Leave it',
  named: (name, hint) => `${name}: ${hint}`,
}

/** A task up next, in its place in line. */
interface NextRowText {
  place: (n: number) => string
  task: (task: string) => string
  /** Under way, it goes on: with the step it goes on with, where it has one. */
  continues: (step?: string) => string
  start: string
  hold: string
}

const nextRow: NextRowText = {
  place: (n) => `${number(n)}.`,
  task: (task) => `Task ${task}`,
  continues: (step) => (step === undefined || step === '' ? 'Continues' : `Continues · ${step}`),
  start: 'Start',
  hold: 'Hold',
}

/** A call only the person can make, on the board. */
interface CallCardText {
  /** The option's key: A, B. */
  key: (i: number) => string
  /** Before the numbers of the tasks it holds. */
  holds: string
  decide: string
}

const callCard: CallCardText = {
  key: (i) => String.fromCharCode(65 + i),
  holds: 'Holds',
  decide: 'Decide',
}

/** A row of settled work: what it came to. */
interface SettledRowText {
  outcome: Record<'merged' | 'done' | 'answered' | 'artifact' | 'knowledge' | 'abandoned', string>
  task: (task: string) => string
}

const settledRow: SettledRowText = {
  outcome: {
    merged: 'Merged',
    done: 'Done',
    answered: 'Answered',
    artifact: 'Artifact',
    knowledge: 'Knowledge',
    abandoned: 'Abandoned',
  },
  task: (task) => `Task ${task}`,
}

/** Finished work waiting to be accepted. */
interface AcceptCardText {
  kind: string
  task: (task: string) => string
  number: (n: number) => string
  /** Ready means every check passed; with none, none ran. */
  checks: (n: number) => string
  review: string
}

const acceptCard: AcceptCardText = {
  kind: 'Ready to accept',
  task: (task) => `Task ${task}`,
  number: (n) => `#${n}`,
  checks: (n) => (n === 0 ? 'No checks ran' : plural(n, { one: '1 check passed', other: `All ${number(n)} checks passed` })),
  review: 'Review',
}

/** A running task's card. Its statuses are the vocabulary's, beside these. */
interface WorkCardText {
  task: (task: string) => string
  /** The step it is on, of how many. */
  of: (step: number, steps: number) => string
  /** Before the model that leads it. */
  lead: string
  /** How many of its steps a project rule added. */
  added: (n: number) => string
}

const workCard: WorkCardText = {
  task: (task) => `Task ${task}`,
  of: (step, steps) => `${number(step)} of ${number(steps)}`,
  lead: 'Lead',
  added: (n) => plural(n, { one: '1 step added by rule', other: `${number(n)} steps added by rule` }),
}

/** An artifact's tile on the board. */
const artifactTile = {
  /** A choice's button, under what its chat asks. */
  answer: (choice: string) => `Answer ${choice}`,
}

/** Scratch: the chats off the board's lanes, behind one chip. */
interface ScratchShelfText {
  chip: (count: number) => string
  label: string
  you: string
  /** Before what was said last, where the person said it. */
  by: (who: string) => string
  clear: (title: string) => string
  empty: string
}

const scratchShelf: ScratchShelfText = {
  chip: (count) => `Scratch · ${number(count)}`,
  label: 'Chats on Scratch',
  you: 'You',
  by: (who) => `${who}: `,
  clear: (title) => `Clear “${title}”`,
  empty: 'Nothing on Scratch.',
}

/** A task stopped because its work went on in another. */
interface FoldedRowText {
  /** Before the other task's title. */
  folded: string
  /** The line whole, on hover. */
  foldedInto: (task: string) => string
  resume: string
}

const foldedRow: FoldedRowText = {
  folded: 'Folded into',
  foldedInto: (task) => `Folded into ${task}`,
  resume: 'Resume',
}

/** A task kept for later. */
interface KeptRowText {
  done: string
  /** Done's tooltip where there is more to say: its name, then what it does. */
  named: (name: string, hint: string) => string
}

const keptRow: KeptRowText = {
  done: 'Done',
  named: (name, hint) => `${name}: ${hint}`,
}

export const board = {
  board: lanes,
  boardCard,
  nextLine,
  pullChip,
  thumbs,
  findings,
  settleWays,
  nextRow,
  callCard,
  settledRow,
  acceptCard,
  workCard,
  artifactTile,
  scratchShelf,
  foldedRow,
  keptRow,
}
