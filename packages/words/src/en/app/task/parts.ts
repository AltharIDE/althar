/* A task’s parts, as its bar shows them (features/task/parts.tsx). */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** A pull request's checks, as far as its row counts them. */
interface Checks {
  readonly outcome: string
  readonly passed: number
  readonly running: number
}

/** The failures of those checks, those its host requires apart from the optional ones. */
interface Failures {
  readonly outcome: string
  readonly failed: number
  readonly optional: ReadonlyArray<string>
}

/** A pull request, as far as where it stands reads it. */
interface Change {
  readonly state: string
  readonly draft: boolean
  readonly queued?: boolean | undefined
  readonly checks: { readonly outcome: string } | null
}

const parts = {
  worktree: 'Worktree',
  /** A task on a worker: its files, as they are there, copied into a folder the person picks. */
  copyWorker: (computer: string) => `Copy to ${computer}…`,
  copyingWorker: 'Copying…',
  local: 'Local',
  /** Moving a running task between a worktree and Local (a task is a conversation plus parts). */
  toLocal: 'Move to Local',
  toWorktree: 'Move to a worktree',
  switchIt: 'Switch it',
  stayInWorktree: 'Stay in the worktree',
  callOff: 'Call it off',
  /** A helper its lead started, at work on one of its changes (ADR-087). */
  helper: (name: string) => `Helper · ${name}`,
  helperOn: (change: string | null, model: string) => `${change === null ? 'On the task’s change' : `On ${change}`}, ${model}`,
  stopHelper: 'Stop',
  /** The branch a running task works toward, changed (a task is a conversation plus parts). */
  towardField: 'Another branch to work toward',
  towardIt: 'Work toward it',
  /**
   * What working toward another branch does, said for this task as its runtime decides it: an open pull request it
   * follows can't change its history, so its commits go to a fresh branch and a new pull request; without one, its
   * branch is rebased onto it. A task with some repositories of each says both.
   */
  towardNote: (open: 'all' | 'none' | 'some') =>
    open === 'all'
      ? 'Its commits go to a new pull request into it.'
      : open === 'none'
        ? 'Its branch moves onto it.'
        : 'With an open pull request, its commits go to a new one into it; without, its branch moves onto it.',
  files: (n: number) => (n === 0 ? 'No changes' : plural(n, { one: '1 file changed', other: `${number(n)} files changed` })),
  branch: 'Branch',
  where: 'Where',
  from: 'From',
  more: (n: number) => `${number(n)} more`,
  seeChanges: 'See the changes',
  /** In the worktree's footer, the editor by its name, with the outside mark: VS Code ↗. */
  openIn: (editor: string) => editor,
  remove: 'Remove',
  uncommitted: (n: number) =>
    plural(n, {
      one: '1 file isn’t committed. They’d be lost.',
      other: `${number(n)} files aren’t committed. They’d be lost.`,
    }),
  removeAll: 'Its folder goes. Its branch stays.',
  keep: 'Keep it',
  checks: 'Checks',
  title: 'Title',
  into: 'Into',
  /** Only the checks its host requires fail it; an optional one's failure is said after, quietly (#1117). */
  checksSaid: (checks: Checks, counted: Failures) => {
    const optional = counted.optional.length === 0 ? '' : `, ${number(counted.optional.length)} optional failed`
    return checks.outcome === 'none'
      ? 'None'
      : counted.failed > 0
        ? plural(counted.failed, {
            one: `${number(checks.passed)} pass, 1 fails${optional}`,
            other: `${number(checks.passed)} pass, ${number(counted.failed)} fail${optional}`,
          })
        : checks.running > 0
          ? `${number(checks.running)} running${optional}`
          : `${number(checks.passed)} pass${optional}`
  },
  /** Where a pull request stands, and how its checks do. */
  stands: (change: Change, standing: string | null, counted: { readonly outcome: string; readonly failed: number }) => {
    if (change.state === 'merged' || standing === 'merged') return 'Merged'
    if (change.state === 'closed') return 'Closed'
    if (standing === 'merging') return 'Merging'
    if (standing === 'queued' || change.queued === true) return 'In the merge queue'
    const open = change.draft ? 'Draft' : 'Open'
    if (change.checks === null || change.checks.outcome === 'none') return open
    return counted.outcome === 'failed'
      ? plural(counted.failed, { one: `${open} · 1 check fails`, other: `${open} · ${number(counted.failed)} checks fail` })
      : counted.outcome === 'running'
        ? `${open} · checks running`
        : `${open} · checks pass`
  },
  merge: 'Merge',
  /** Why a press of Merge when checks pass came back unmerged. */
  notMerged: 'Not merged',
  /** One of several changes, in its own row: where it stands without a pull request yet. */
  noPullRequest: 'No pull request yet',
  waitingForShip: 'Commits waiting for Ship',
  stackedOn: 'Stacked on',
  helperOnIt: 'Helper',
  ship: 'Ship',
  /** A change that waits for another of the task's to merge, without building on its code. */
  waitsFor: (name: string) => `Waits for ${name} to merge`,
  /** Merge on a change stacked on another's open pull request: the one below first. */
  mergeThrough: (below: string, short: string) => `Merge ${below}, then ${short}`,
  onHost: (host: string) => `On ${host}`,
  /** The code host, where the task doesn't say which it is. */
  theHost: 'the host',
  seeCheck: 'See the check',
  fixIt: 'Ask the lead to fix it',
  /** Sent to the lead as the person's own message: the checks that fail, on which pull request. */
  fixAsk: (names: ReadonlyArray<string>, short: string) =>
    `${names.join(', ')} ${names.length === 1 ? 'fails' : 'fail'} on ${short}. Fix it.`,
  draft: 'Review draft',
  findings: (n: number) => plural(n, { one: '1 finding, not posted', other: `${number(n)} findings, not posted` }),
  postIt: 'Post it',
  postOn: (short: string) => `Post it on ${short}`,
  issueStatus: 'Status',
  inTracker: (tracker: string) => `In ${tracker}`,
  running: 'Running',
  runningOn: (worker: string) => `Running on ${worker}`,
  open: 'Open',
  stop: 'Stop',
  answersAt: 'Address',
  shots: (n: number) => plural(n, { one: '1 screenshot', other: `${number(n)} screenshots` }),
  inOutputs: 'See them in Outputs',
  add: {
    pr: { name: 'A pull request', about: 'Opened from its branch, or one that exists' },
    worktree: { name: 'A worktree', about: 'A checkout of its own, to change code in' },
    review: { name: 'A review', about: 'Of any pull request, by another model' },
    issue: { name: 'An issue', about: 'For its lead to read' },
    browser: { name: 'A browser', about: 'A page its lead can see and click' },
    access: { name: 'Access', about: 'Something that asks, given for this task' },
  },
  openOne: 'Open one',
  attachOne: 'One that exists',
  openIt: 'Open it',
  addIt: 'Add',
  draftNote: (branch: string) => `From ${branch}, as a draft. The lead writes its description.`,
  /** The task's branch, where the note on a new draft has no name for it. */
  itsBranch: 'its branch',
  prField: 'Its link, or its number',
  makeChange: 'Its lead makes it a change, with a worktree and a branch of its own.',
  /** This and the other …Ask sentences are sent to the lead as the person's own message. */
  makeChangeAsk: 'Make this a change: a worktree and a branch of its own, reviewed, ending in a pull request.',
  reviewField: 'The pull request: its link, or its number',
  reviewAsk: (pr: string) => `Review ${pr} and draft what you find; don't post it.`,
  issueField: 'Its key or link',
  issueAsk: (issue: string) => `Add ${issue} to the issues this task comes from, with add_issue, and read it: it is part of this task.`,
  pageField: 'Its address',
  pageAsk: (url: string) => `Open ${url} in the browser and keep it open while you work.`,
  accessNote: 'With everything allowed, only what can’t be undone asks. Ask for one in the conversation when you want it to go ahead.',
  ask: 'Ask the lead',
}

export const partsOfTask = { parts }
