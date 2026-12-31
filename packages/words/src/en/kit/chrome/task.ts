/* A task’s chrome: its bar, its parts and what can be done with it. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** The way back from a task, and its title. */
interface BackCrumbText {
  label: string
  back: (to: string) => string
  /** The title's button and field, which rename it. */
  rename: string
  /** The title's button, named with the title it renames. */
  renameNamed: (rename: string, title: string) => string
  /** Why an emptied title isn't kept. */
  empty: string
}

const backCrumb: BackCrumbText = {
  label: 'Where you are',
  back: (to) => `Back to ${to}`,
  rename: 'Rename',
  renameNamed: (rename, title) => `${rename}: ${title}`,
  empty: 'Give the task a title.',
}

/** The head of a task that has the window. */
interface TaskHeaderText {
  faces: string
  /** How long it has run in all, under its steps. */
  inAll: (took: string) => string
}

const taskHeader: TaskHeaderText = {
  faces: 'Face',
  inAll: (took) => `${took} in all`,
}

/** What can be done with a task as a whole, from its bar. */
interface TaskMenuText {
  trigger: string
  label: string
  /** Opening the folder, in the editor named. */
  open: (editor: string) => string
  rename: string
  /** Copies a link that opens Althar on the task (althar://task). */
  copyLink: string
  startNow: string
  /** Takes its plan out of the line, or stops its countdown, until it is started. */
  hold: string
  changeTeam: string
  /** Makes it a change in one move: a reviewer on, and a pull request to end in; and what that does, at the menu's foot. */
  makeChange: string
  makeChangeAbout: string
  markReady: string
  attach: string
  /** Its parts kept as a preset of the person's own (a task is a conversation plus parts). */
  savePreset: string
  /** A chat moved off Scratch to the board, or a task to Scratch. */
  toBoard: string
  toScratch: string
  stop: string
  resume: string
  abandon: string
  /** For a merged task, which abandons only what came after its pull request. */
  abandonMergedAbout: string
  reopen: string
  conflicts: string
  /** Going by the project, with what the project says now. */
  conflictsProject: (on: boolean) => string
  conflictsOn: string
  conflictsOff: string
  /** On the button, where the task says otherwise than its project. */
  conflictsHint: (on: boolean) => string
  /** Allowing everything its agents ask on the task: the switch, what it leaves out, and, while its project allows everything, where that is changed. */
  allowAll: string
  allowAllAbout: string
  allowAllHeld: string
  /** The branch its work goes into (ADR-093): the word before it, and what choosing it does, at the menu's foot. */
  into: string
  intoAbout: string
  /** Where it runs (ADR-103): the group's heading, and what picking another place does, at the menu's foot. */
  runsOn: string
  runsOnAbout: string
}

const taskMenu: TaskMenuText = {
  trigger: 'More for this task',
  label: 'This task',
  open: (editor) => `Open in ${editor}`,
  rename: 'Rename',
  copyLink: 'Copy link',
  startNow: 'Start now',
  hold: 'Hold',
  changeTeam: 'Change the team…',
  makeChange: 'Make it a change',
  makeChangeAbout: 'Adds a reviewer and a pull request. Ship reviews it, then opens the pull request.',
  markReady: 'Mark ready for review',
  attach: 'Attach a pull request…',
  savePreset: 'Save as preset',
  toBoard: 'Move to the board',
  toScratch: 'Move to Scratch',
  stop: 'Stop the task',
  resume: 'Resume',
  abandon: 'Abandon',
  abandonMergedAbout: 'Its pull request stays merged.',
  reopen: 'Reopen',
  conflicts: 'Resolve conflicts automatically',
  conflictsProject: (on) => (on ? 'Project (on)' : 'Project (off)'),
  conflictsOn: 'On',
  conflictsOff: 'Off',
  conflictsHint: (on) => (on ? 'Resolve conflicts automatically: on' : 'Resolve conflicts automatically: off'),
  allowAll: 'Allow everything on this task',
  allowAllAbout: 'Except what can’t be undone.',
  allowAllHeld: 'On for the project, in its Rules',
  into: 'Into',
  intoAbout: 'Its pull request goes into this branch. Copies its name.',
  runsOn: 'Runs on',
  runsOnAbout: 'Moves it there once its lead’s turn ends, with its work.',
}

/** Moving a task where its lead's model isn't offered. */
interface MoveTaskText {
  title: (place: string) => string
  says: (place: string, model: string) => string
  cancel: string
  move: string
}

const moveTask: MoveTaskText = {
  title: (place) => `Move to ${place}`,
  says: (place, model) => `${place} doesn’t offer ${model}. Its lead carries on there on:`,
  cancel: 'Cancel',
  move: 'Move',
}

/** A task's parts, in the bar and its popover. */
const taskParts = {
  label: 'This task’s parts',
  parts: 'Parts',
  add: 'Add',
  back: 'Back',
  /** The marks' name: how many parts, and whether one waits on the person. */
  stack: (count: number, waiting: boolean) => (waiting ? `Parts, ${number(count)}, something waits on you` : `Parts, ${number(count)}`),
}

/** A task's worktree, open in its parts. */
interface WorktreeBodyText {
  /** The button on the branch it goes into. */
  changeTarget: (branch: string) => string
  /** The same button where the branch it goes into isn't known. */
  towardOther: string
  towardField: string
  towardIt: string
  files: (n: number) => string
  /** The bar, said: Show the 21 files, Hide them. */
  showFiles: (n: number) => string
  hideFiles: string
  copyBranch: string
  copyFolder: string
}

const worktreeBody: WorktreeBodyText = {
  changeTarget: (branch) => `Goes into ${branch}. Work toward another branch`,
  towardOther: 'Work toward…',
  towardField: 'Another branch to work toward',
  towardIt: 'Work toward it',
  files: (n) => plural(n, { one: '1 file changed', other: `${number(n)} files changed` }),
  showFiles: (n) => plural(n, { one: 'Show the 1 file', other: `Show the ${number(n)} files` }),
  hideFiles: 'Hide the files',
  copyBranch: 'Copy the branch',
  copyFolder: 'Copy the folder',
}

/** The tasks around one that waits for others. How each stands is the vocabulary's. */
interface TaskWaitsText {
  /** The list's name, where it waits, and where only others wait for it. */
  title: string
  waitedTitle: string
  waitsFor: string
  then: string
  waitedBy: string
  stopWaiting: string
  stopWaitingFor: (title: string) => string
  reopen: string
  reopenOf: (title: string) => string
  startNow: string
  /** The part on a task others wait for: by name with one, a count with more. */
  waitsForThis: (count: number, title: string) => string
}

const taskWaits: TaskWaitsText = {
  title: 'What this waits for',
  waitedTitle: 'What waits for this',
  waitsFor: 'Waits for',
  then: 'Then',
  waitedBy: 'Waiting for this',
  stopWaiting: 'Stop waiting',
  stopWaitingFor: (title) => `Stop waiting for ${title}`,
  reopen: 'Reopen',
  reopenOf: (title) => `Reopen ${title}`,
  startNow: 'Start now, without waiting',
  waitsForThis: (count, title) => plural(count, { one: `${title} waits for this`, other: `${number(count)} wait for this` }),
}

/** Abandoning a task, asked first. */
interface AbandonTaskText {
  title: string
  /** What stays: its branch and worktree, or its worktree alone. */
  kept: string
  keptWorktree: string
  /** What its open pull requests are, for a screen reader. */
  changes: string
  /** Closing a pull request, by name, on its host. */
  close: (name: string, host: string) => string
  /** Deleting that pull request's branch on its host. */
  deleteBranch: (host: string) => string
  /** For a merged task: its pull request, which stays merged, and the commits after it, left out. */
  mergedDescription: (change: string) => string
  mergedCommits: (count: number) => string
  /** Commits that wait for Ship (a task is a conversation plus parts): settling leaves them on its branch, unless they ship first. */
  unshipped: (count: number) => string
  ship: (count: number) => string
  abandon: string
  cancel: string
  /** In place of Cancel, after a refusal that is final: the one way left (Leave it open, where it was abandoned). */
  dismiss: string
  /** Abandoned, with a pull request it was to close still open. */
  abandonedTitle: string
  abandonedDescription: string
  closeAgain: string
  leaveOpen: string
}

const abandonTask: AbandonTaskText = {
  title: 'Abandon this task?',
  kept: 'Its branch and worktree stay.',
  keptWorktree: 'Its worktree stays.',
  changes: 'Its pull requests',
  close: (name, host) => `Close ${name} on ${host}`,
  deleteBranch: (host) => `Delete its branch on ${host}`,
  mergedDescription: (change) => `${change} stays merged.`,
  mergedCommits: (count) =>
    plural(count, {
      one: 'The commit after it goes in no pull request.',
      other: `The ${number(count)} commits after it go in no pull request.`,
    }),
  unshipped: (count) =>
    plural(count, {
      one: 'Its commit not shipped stays on its branch.',
      other: `Its ${number(count)} commits not shipped stay on its branch.`,
    }),
  ship: (count) => plural(count, { one: 'Ship 1 commit', other: `Ship ${number(count)} commits` }),
  abandon: 'Abandon task',
  cancel: 'Cancel',
  dismiss: 'Close',
  abandonedTitle: 'Task abandoned',
  abandonedDescription: 'Its pull request is still open.',
  closeAgain: 'Try again',
  leaveOpen: 'Leave it open',
}

/** Attaching a task to an open pull request it didn't open. */
interface AttachPullRequestText {
  title: string
  description: string
  label: string
  placeholder: string
  /** Sent empty. */
  empty: string
  attach: string
  cancel: string
  /** The second page: the task's branch isn't based on the pull request's head. */
  startTitle: (name: string) => string
  startDescription: (name: string) => string
  /** Where its branch starts, by the pull request's branch. */
  startFrom: (name: string, source: string) => string
  /** Its own commits, by how many, which go on top; said only where it has some. */
  keeps: (own: number) => string
  start: string
}

const attachPullRequest: AttachPullRequestText = {
  title: 'Attach a pull request',
  description: 'Its work goes to that pull request.',
  label: 'Its link or number',
  placeholder: 'https://github.com/owner/repo/pull/123, or #123',
  empty: 'Give the pull request’s link, or its number.',
  attach: 'Attach',
  cancel: 'Cancel',
  startTitle: (name) => `Start from ${name}’s head?`,
  startDescription: (name) => `The task’s branch isn’t based on ${name}’s head.`,
  startFrom: (name, source) => `Its branch starts again from ${name}’s head, on ${source}.`,
  keeps: (own) => plural(own, { one: 'Its own commit goes on top.', other: `Its ${number(own)} own commits go on top.` }),
  start: 'Start from its head',
}

/** Finding a task by what it was about. */
interface FinderText {
  /** The dialog's name, for screen readers. */
  title: string
  /** The field's placeholder and name: where it searches. */
  search: string
  /** The list's name, once something is typed. */
  results: string
  /** What the list is with nothing typed. */
  recent: string
  none: (query: string) => string
  /** Said as an answer arrives. */
  count: (n: number) => string
  state: Record<'planned' | 'running' | 'you' | 'ready' | 'kept' | 'stopped' | 'merged' | 'done' | 'abandoned', string>
  keys: { up: string; down: string; enter: string }
  move: string
  open: string
}

const finder: FinderText = {
  title: 'Find a task',
  search: 'Find a task',
  results: 'Tasks found',
  recent: 'Recent',
  none: (query) => `No tasks match “${query}”`,
  count: (n) => plural(n, { one: '1 task', other: `${number(n)} tasks` }),
  state: {
    planned: 'Planned',
    running: 'Running',
    you: 'Needs you',
    ready: 'Ready',
    kept: 'Kept for later',
    stopped: 'Stopped',
    merged: 'Merged',
    done: 'Done',
    abandoned: 'Abandoned',
  },
  keys: { up: '↑', down: '↓', enter: '↵' },
  move: 'move',
  open: 'open',
}

/** The project's work in two words, at the right of the bar. */
interface WorkStatusText {
  running: (n: number) => string
  yours: (n: number) => string
  none: string
  /** The preview's name, for its landmark. */
  preview: string
  /** Said of the need already on screen, in place of how long it has waited. */
  here: string
}

const workStatus: WorkStatusText = {
  running: (n) => `${number(n)} running`,
  yours: (n) => plural(n, { one: '1 needs you', other: `${number(n)} need you` }),
  /* scoped to this project: another one may still need you, and says so beside it */
  none: 'Nothing here needs you',
  preview: 'What needs you',
  here: 'This task',
}

export { backCrumb, taskHeader, taskMenu, moveTask, taskParts, worktreeBody, taskWaits, abandonTask, attachPullRequest, finder, workStatus }
