/* @althar/ui/dock. */

import { formats } from '../../formats'

const { number, plural } = formats('en-GB')

/** Accepting from the board, without opening the task. */
interface AcceptPeekText {
  number: (n: number) => string
  openOnHost: (repo: string, n: number, host: string) => string
  led: string
  reviewed: string
  files: string
  checks: string
  accept: string
  /** Opens a note to the lead about what should change. */
  sendBack: string
  sendBackPlaceholder: string
  /** Sends that note; the lead takes the work up again with it. */
  sendNote: string
  cancel: string
  /** Said in place of Accept while any check has not passed. */
  checksFirst: string
  /** Said where the checks would be, when none ran. */
  noChecks: string
  /** Said in place of Accept while the lead's later commits aren't on the pull request. */
  unpushed: (n: number) => string
  /** Said in place of Accept while the lead's later commits go up on their own. */
  going: (n: number) => string
  push: string
  /** Said in place of Accept while commits wait on the branch for Ship. */
  held: (n: number) => string
  ship: string
}

const acceptPeek: AcceptPeekText = {
  number: (n) => `#${n}`,
  openOnHost: (repo, n, host) => `Open ${repo} #${n} on ${host}`,
  led: 'Led by',
  reviewed: 'reviewed by',
  files: 'Files',
  checks: 'Checks',
  accept: 'Accept and merge',
  sendBack: 'Ask for changes',
  sendBackPlaceholder: 'What should change?',
  sendNote: 'Send to the lead',
  cancel: 'Cancel',
  checksFirst: 'Waiting for its checks',
  noChecks: 'No checks ran on it.',
  unpushed: (n) =>
    plural(n, { one: 'One commit isn’t on the pull request yet', other: `${number(n)} commits aren’t on the pull request yet` }),
  going: (n) =>
    plural(n, { one: 'One commit is going up to the pull request', other: `${number(n)} commits are going up to the pull request` }),
  push: 'Push',
  held: (n) => plural(n, { one: 'One commit isn’t shipped yet', other: `${number(n)} commits aren’t shipped yet` }),
  ship: 'Ship',
}

/** A task opened in the dock: its steps and who leads it. */
interface WorkPeekText {
  steps: string
  waiting: string
  /** What it waits for, as a sentence under that heading. */
  waitingSays: (what: string) => string
  /** In the lead's place, before there is one. */
  chosenLater: string
  lead: string
  added: string
  state: Record<'done' | 'now' | 'seen' | 'next', string>
  /** A step's state, read after its name. */
  after: (state: string) => string
}

const workPeek: WorkPeekText = {
  steps: 'Steps',
  waiting: 'Waiting for',
  waitingSays: (what) => `${what}.`,
  chosenLater: 'Its lead is chosen when it starts',
  lead: 'Lead',
  added: 'added by rule',
  state: { done: 'done', now: 'now', seen: 'reached, then sent back', next: 'to come' },
  after: (state) => `, ${state}`,
}

/** Settled work opened in the dock. */
interface SettledPeekText {
  kept: string
}

const settledPeek: SettledPeekText = { kept: 'Kept by the project' }

/** A call of the person's, opened in the dock. */
interface CallPeekText {
  choice: string
  knows: string
  record: string
  /** Said when Record is pressed with nothing chosen. */
  missing: string
}

const callPeek: CallPeekText = {
  choice: 'Your choice',
  knows: 'What the project knows',
  record: 'Record decision',
  missing: 'Choose one first',
}

/** What the project keeps, listed in the dock. */
interface ListPeekText {
  /** How a flagged entry is read out. */
  flagged: string
  /** That, read before the entry's title. */
  before: (flagged: string) => string
}

const listPeek: ListPeekText = { flagged: 'needs you', before: (flagged) => `${flagged}: ` }

export const dock = { acceptPeek, workPeek, settledPeek, callPeek, listPeek }
