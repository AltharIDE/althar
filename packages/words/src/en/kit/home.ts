/* @althar/ui/home. */

import { formats } from '../../formats'

const { number, plural, list } = formats('en-GB')

/** Every project, as the workspace's side list. Its New project chord is the component's. */
interface ProjectListText {
  title: string
  newProject: string
  /** Read after a project's name. */
  yours: (n: number) => string
  held: (n: number) => string
  /** Tasks waiting for a free agent, and why: every one the machine runs at once is busy. */
  /** How many of its tasks wait for a free agent, those tasks by id: the window says what they wait for. */
  queued: (n: number, ids: ReadonlyArray<string>) => string
  waiting: (n: number) => string
  /** Under a project's name, with nothing off: how many tasks are in progress in it. */
  inProgress: (n: number) => string
  quiet: (n: number) => string
  /** What is read after a project's name, set off from it. */
  after: (said: string) => string
  /** The menu at a row's end, read with the project's name. */
  menu: (project: string) => string
  talk: string
  settings: string
  remove: string
}

const projectList: ProjectListText = {
  title: 'Projects',
  newProject: 'New project',
  yours: (n) => plural(n, { one: '1 needs you', other: `${number(n)} need you` }),
  held: (n) => `${number(n)} held for a reset`,
  queued: (n) => `${number(n)} waiting for a free agent`,
  waiting: (n) => `${number(n)} waiting`,
  inProgress: (n) => plural(n, { one: '1 task in progress', other: `${number(n)} tasks in progress` }),
  quiet: (n) => plural(n, { one: '1 quiet project', other: `${number(n)} quiet projects` }),
  after: (said) => `, ${said}`,
  menu: (project) => `Manage ${project}`,
  talk: 'Conversation',
  settings: 'Project settings',
  remove: 'Remove from Althar…',
}

/** What to ask, over the workspace's composer. */
interface IdeasText {
  /** What every idea finishes: the sentence's start. */
  lead: string
  /** The sentence whole, as the button is named: its start, then the idea. */
  whole: (lead: string, idea: string) => string
}

const ideas: IdeasText = { lead: 'Ask Althar to', whole: (lead, idea) => `${lead} ${idea}` }

/** The person's chats, under the projects. */
interface ChatListText {
  title: string
  /** The + beside the heading. */
  newChat: string
  pin: string
  unpin: string
  archive: string
  /** The fold of the chats put away, its count quiet beside it. */
  archived: string
  /** The fold's name, with its count. */
  archivedCount: (archived: string, n: number) => string
  /** Under the list: when a chat is put away by itself. */
  note: string
  /** With no chat at all: what will be here, and how it gets here. */
  empty: string
  /** Read after a pinned chat's title. */
  pinned: string
  /** Read after a chat whose agent is at it. */
  live: string
  /** Read after a chat that waits on the person. */
  waiting: string
  /** A row's parts read in a row: its title, how it stands, when. */
  parts: (parts: ReadonlyArray<string>) => string
  /** How it stands, read after its title. */
  after: (state: string) => string
}

const chatList: ChatListText = {
  title: 'Chats',
  newChat: 'New chat',
  pin: 'Pin',
  unpin: 'Unpin',
  archive: 'Archive',
  archived: 'Archived',
  archivedCount: (archived, n) => `${archived} ${n}`,
  note: 'A chat quiet for a week is archived.',
  empty: 'Ask with no project picked, and the chat is kept here.',
  pinned: 'pinned',
  live: 'at work',
  waiting: 'needs you',
  parts: (parts) => list(parts, 'unit'),
  after: (state) => `, ${state}`,
}

/** A line of the home's list: something that waits on the person. */
interface NeedLineText {
  /** Read before the task's number. */
  task: string
  /** The task, read after whose it is. */
  taskRead: (label: string, task: string) => string
}

const needLine: NeedLineText = { task: 'Task', taskRead: (label, task) => `, ${label} ${task}` }

/** Althar round the notch. */
interface IslandText {
  /** The island's name, as a landmark. */
  label: string
  /** The mark, as a way into the app. */
  openApp: string
  waiting: (n: number) => string
  /** The count's name when nothing waits: it still opens the sheet. */
  nothing: string
}

const island: IslandText = {
  label: 'Althar',
  openApp: 'Open Althar',
  waiting: (n) => plural(n, { one: '1 needs you', other: `${number(n)} need you` }),
  nothing: 'Nothing needs you',
}

/** What the edge of the screen opens to. */
interface EdgeSheetText {
  waiting: (n: number) => string
  /** The head, when nothing waits. */
  rest: string
  /** The way into the app. */
  openApp: string
  /** The foot: the work in progress, in one line. */
  work: (work: { inProgress: number; held?: number }) => string
}

const edgeSheet: EdgeSheetText = {
  waiting: (n) => plural(n, { one: '1 needs you', other: `${number(n)} need you` }),
  rest: 'Nothing needs you',
  openApp: 'Open Althar',
  work: ({ inProgress, held = 0 }) =>
    inProgress === 0
      ? 'Nothing in progress'
      : [`${number(inProgress)} in progress`, held > 0 && `${number(held)} held`].filter(Boolean).join(' · '),
}

/** What waits on the person in their other workspaces. */
interface OtherWorkspacesText {
  /** The line's name, said before it. */
  label: string
  /** A workspace's button, read whole: studio, 2 things need you there. */
  workspace: (name: string, yours: number) => string
}

const otherWorkspaces: OtherWorkspacesText = {
  label: 'In your other workspaces',
  workspace: (name, yours) =>
    plural(yours, { one: `${name}, 1 thing needs you there`, other: `${name}, ${number(yours)} things need you there` }),
}

/** A line of what happened while the person was away. */
interface SinceRowText {
  /** Read before the task's number, which is shown alone. */
  task: string
  /** Whose it is, when it is every project's: Leads answered 9 asks. */
  everywhere: string
}

const sinceRow: SinceRowText = { task: 'Task', everywhere: 'All projects' }

/** A project's work in progress, as ticks. */
interface WorkTicksText {
  label: (n: number) => string
}

const workTicks: WorkTicksText = {
  label: (n) => plural(n, { one: '1 in progress', other: `${number(n)} in progress` }),
}

export const home = { projectList, ideas, chatList, needLine, island, edgeSheet, otherWorkspaces, sinceRow, workTicks }
