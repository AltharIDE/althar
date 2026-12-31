/* A project’s own chrome: its tabs, switcher, header, views and what it runs. */

import { formats } from '../../../formats'

const { number, plural, list } = formats('en-GB')

/** What a project runs, from the top of its screen or a task's bar. */
interface RunButtonText {
  run: string
  /** The list's name. */
  label: string
  /** A line's own actions. */
  start: string
  stop: string
  again: string
  retry: string
  clear: string
  /** Those actions, named with what they act on. */
  startOf: (name: string) => string
  stopOf: (name: string) => string
  clearOf: (name: string) => string
  open: (url: string) => string
  /** Where it runs, on a worker: on Linux worker 3f9a2c. */
  on: (where: string) => string
  starting: string
  fetching: string
  up: string
  /** Running, on a worker, with no address to show. */
  upOn: (where: string) => string
  finished: (since: string) => string
  stopped: (since: string) => string
  exited: (code: number | null) => string
  unfetched: string
  /** After Run: how many run, how many failed, one on its way. */
  live: (n: number) => string
  failed: (n: number) => string
  coming: string
  find: string
  none: (words: string) => string
  from: Record<'repository' | 'person' | 'coordinator' | 'agent', string>
  add: string
  edit: string
  /** A terminal, where Run runs. */
  terminal: string
  /** With nothing known to run. */
  emptyLabel: string
  emptyNote: string
  ask: string
  askAbout: string
  scripts: string
  scriptsAbout: string
  type: string
}

const runButton: RunButtonText = {
  run: 'Run',
  label: 'What it runs',
  start: 'Run',
  stop: 'Stop',
  again: 'Run again',
  retry: 'Try again',
  clear: 'Clear',
  startOf: (name) => `Run ${name}`,
  stopOf: (name) => `Stop ${name}`,
  clearOf: (name) => `Clear ${name}`,
  open: (url) => `Open ${url}`,
  on: (where) => `on ${where}`,
  starting: 'Starting…',
  fetching: 'Fetching…',
  up: 'Running',
  upOn: (where) => `Running on ${where}`,
  finished: (since) => `Finished ${since}`,
  stopped: (since) => `Stopped ${since}`,
  exited: (code) => (code === null ? 'Ended' : `Exited ${code}`),
  unfetched: 'Couldn’t fetch',
  live: (n) => plural(n, { one: '1 running', other: `${number(n)} running` }),
  failed: (n) => plural(n, { one: '1 failed', other: `${number(n)} failed` }),
  coming: 'Starting',
  find: 'Find something to run',
  none: (words) => `Nothing to run matches “${words}”`,
  from: {
    repository: 'Worked out from the repository',
    person: 'Added by you',
    coordinator: 'Added by the coordinator',
    agent: 'Kept by an agent',
  },
  add: 'Add something to run',
  edit: 'Edit the list',
  terminal: 'Open a terminal',
  emptyLabel: 'Something to run',
  emptyNote: 'Althar runs it itself, with no agent, and shows where it answers.',
  ask: 'Ask the coordinator to work it out',
  askAbout: 'Writes the request in its composer, for you to change or send.',
  scripts: 'Pick from package.json…',
  scriptsAbout: 'Any of the repository’s scripts.',
  type: 'Type a command…',
}

/** Where the project's Run runs: the switcher beside it. */
interface RunPlaceText {
  label: string
  find: string
  tasks: string
  pulls: string
  branches: string
  loading: string
  /** Searching the host's other open pull requests for what is typed. */
  searching: string
  none: (query: string) => string
  count: (n: number) => string
  /** A number typed that the list doesn't have. */
  typed: (number: number) => string
  draft: string
  fork: string
  /** A name typed that no branch has, to make: Create release/0.9.0; quieter, where it starts. */
  create: string
  from: (branch: string) => string
  /** A repository's default branch, in its heading. */
  defaultIs: string
  /** Quieter, on a repository's default branch. */
  isDefault: string
  /** Under a host Althar has no connection to. */
  needsConnection: string
  connect: string
  connectHost: (host: string) => string
  /** What picking does, under the ⓘ at the field's end, for whoever wonders. */
  picking: string
  pickingLabel: string
  /** What runs at a place, by name, in a row. */
  running: (names: ReadonlyArray<string>) => string
}

const runPlace: RunPlaceText = {
  label: 'Where Run runs',
  find: 'Find a task, pull request or branch',
  tasks: 'Tasks',
  pulls: 'Pull requests',
  branches: 'Branches',
  loading: 'Asking the remote…',
  searching: 'Searching its other pull requests…',
  none: (query) => `Nothing matches “${query}”`,
  count: (n) => plural(n, { one: '1 place', other: `${number(n)} places` }),
  typed: (n) => `Pull request #${n}`,
  draft: 'Draft',
  fork: 'From a fork',
  create: 'Create',
  from: (branch) => `from ${branch}`,
  defaultIs: 'default',
  isDefault: 'Default',
  needsConnection: 'Pull requests need a connection',
  connect: 'Connect',
  connectHost: (host) => `Connect ${host}`,
  picking:
    'Picking a branch here also makes it what new tasks start from and their pull requests go into. Picking a task or a pull request only moves Run.',
  pickingLabel: 'What picking a branch does',
  running: (names) => list(names, 'unit'),
}

/** The window's one bar of tabs. Its New project chord is the component's. */
interface ProjectTabsText {
  label: string
  home: string
  /** The settings' tab, and closing it. */
  settings: string
  closeSettings: string
  /** Althar's own tab, closing it, and what its dot says. */
  althar: string
  closeAlthar: string
  news: string
  /** Althar's tab, named whole while there is news. */
  altharNews: (althar: string, news: string) => string
  close: (name: string) => string
  /** The pages' tabs, as a list. */
  pages: string
  /** Read after a tab's count. */
  yours: (n: number) => string
  running: string
  /** What is read after a tab's name, set off from it. */
  after: (said: string) => string
  open: string
  others: string
  newProject: string
  /** The menu of every open project, when more are open than fit. */
  all: string
  /** The window's own buttons, where the system draws none. */
  closeWindow: string
  minimizeWindow: string
  maximizeWindow: string
  restoreWindow: string
}

const projectTabs: ProjectTabsText = {
  label: 'Projects',
  home: 'Home',
  settings: 'Settings',
  closeSettings: 'Close Settings',
  althar: 'Althar',
  closeAlthar: 'Close Althar',
  news: 'what’s new in this version',
  altharNews: (althar, news) => `${althar}, ${news}`,
  close: (name) => `Close ${name}`,
  pages: 'Pages',
  yours: (n) => plural(n, { one: '1 call waits on you', other: `${number(n)} calls wait on you` }),
  running: 'work running',
  after: (said) => `, ${said}`,
  open: 'Open a project',
  others: 'Other projects',
  newProject: 'New project',
  all: 'All open projects',
  closeWindow: 'Close the window',
  minimizeWindow: 'Minimize the window',
  maximizeWindow: 'Maximize the window',
  restoreWindow: 'Restore the window',
}

/** The project you are in, named at the start of the bar. */
interface ProjectSwitcherText {
  label: string
  rename: string
  renameLabel: string
  /** Said when Save is pressed with no name. */
  emptyName: string
  save: string
  yoursHead: string
  yours: (n: number) => string
  running: string
  /** What is read after a project's name, set off from it. */
  after: (said: string) => string
  find: string
  none: string
  add: string
}

const projectSwitcher: ProjectSwitcherText = {
  label: 'Projects',
  rename: 'Rename',
  renameLabel: 'The project’s name',
  emptyName: 'Give it a name',
  save: 'Save',
  yoursHead: 'Needs you',
  yours: (n) => plural(n, { one: '1 call waits on you', other: `${number(n)} calls wait on you` }),
  running: 'running',
  after: (said) => `, ${said}`,
  find: 'Find a project',
  none: 'No project by that name',
  add: 'New project',
}

/** The top of a project's screen. */
interface ProjectHeaderText {
  /** The views, for their landmark. */
  views: string
  /** Nothing waits and nothing runs. */
  quiet: string
  /** ⋯, its button and its menu. */
  more: string
  /** What the project is made of, as ⋯ heads it. */
  madeOf: string
}

const projectHeader: ProjectHeaderText = {
  views: 'View',
  quiet: 'Nothing running',
  more: 'More',
  madeOf: 'Made of',
}

/** The project window's views. Each view's chord is the component's. */
interface RoomSwitchText {
  label: string
  room: Record<'talk' | 'board' | 'both' | 'automations' | 'artifacts' | 'settings', string>
  news: string
  yours: string
  /** An artifact finished something you haven't opened. */
  ready: string
  /** An artifact is being drawn. */
  drawing: string
}

const roomSwitch: RoomSwitchText = {
  label: 'View',
  room: {
    both: 'Tasks',
    talk: 'Conversation',
    board: 'Board',
    automations: 'Automations',
    artifacts: 'Artifacts',
    settings: 'Settings',
  },
  news: 'new messages',
  yours: 'needs you',
  ready: 'new to you',
  drawing: 'being drawn',
}

/** The layout of a project's home, in the header's ⋯ menu. */
interface PaneLayoutText {
  /** The menu's group. */
  layout: string
  talk: string
  board: string
  /** Swap, as a choice. */
  talkRight: string
  /** The status line along the window's foot. */
  foot: string
}

const paneLayout: PaneLayoutText = {
  layout: 'Layout',
  talk: 'Conversation',
  board: 'Board',
  talkRight: 'Conversation on the right',
  foot: 'Terminal bar',
}

/** Taking a project out of Althar, asked first. */
interface RemoveProjectText {
  title: (project: string) => string
  /** Its tasks under way, by how many, which stop. */
  working: (tasks: number) => string
  /** What goes until its folder is added again, which brings it back, and what stays: with its tasks' worktrees, or with none. */
  kept: string
  keptFolders: string
  remove: string
  cancel: string
}

const removeProject: RemoveProjectText = {
  title: (project) => `Remove ${project} from Althar?`,
  working: (tasks) => plural(tasks, { one: 'Its task under way stops.', other: `Its ${number(tasks)} tasks under way stop.` }),
  kept: 'Its conversation and tasks go until you add its folder again. Its folders, worktrees and branches stay.',
  keptFolders: 'Its conversation and tasks go until you add its folder again. Its folders stay.',
  remove: 'Remove project',
  cancel: 'Cancel',
}

/** A link to Althar the window can't follow as it is. */
interface LinkRefusedText {
  unknown: string
  /** How a link to what it names can be followed: by adding it, then opening the link again. The project is drawn as code. */
  unknownWhat: <T>(project: T) => Array<string | T>
  several: string
  severalWhat: <T>(project: T) => Array<string | T>
  unread: string
  noProject: string
  /** A link longer than it may be: its task, mostly, and, rarely, its project or the whole link. */
  tooLong: (most: number) => string
  command: string
  /** A task the link names that Althar doesn't have: deleted, or on a home this computer isn't connected to. */
  taskGone: string
  taskGoneWhat: string
  /** A home Althar is connected to couldn't be looked on, so the task may be on it. */
  taskGoneUnreached: string
  /** A home runs an older Althar that can't look a task up by its link, so the task may be on it. */
  taskGoneUnsearched: string
  taskUnreadWhat: string
  board: string
  close: string
  newProject: string
  tryAgain: string
}

const linkRefused: LinkRefusedText = {
  unknown: 'This project isn’t in Althar',
  unknownWhat: <T>(project: T) => ['Add ', project, ' as a project, then open the link again.'],
  several: 'Which project is it for?',
  severalWhat: <T>(project: T) => [project, ' is in more than one project.'],
  unread: 'This link can’t be opened',
  noProject: 'It doesn’t say which project the task is for.',
  tooLong: (most) =>
    `It’s longer than a link can be: a task may be at most ${number(most)} characters. Copy the text into the project’s composer instead.`,
  command: 'Its task starts with a command, which a link can’t give. Copy the text into the project’s composer instead.',
  taskGone: 'This task isn’t in Althar',
  taskGoneWhat: 'It may have been deleted, or it may be on a computer this one isn’t connected to.',
  taskGoneUnreached: 'Althar couldn’t look on every computer it’s connected to, so the task may be on one of them.',
  taskGoneUnsearched:
    'A computer Althar is connected to runs an older version that can’t look up a task from a link, so the task may be on it. Update Althar there, then open the link again.',
  taskUnreadWhat: 'A link to a task holds its task and its project, and nothing else.',
  board: 'Open the board',
  close: 'Close',
  newProject: 'New project',
  tryAgain: 'Try again',
}

export { runButton, runPlace, projectTabs, projectSwitcher, projectHeader, roomSwitch, paneLayout, removeProject, linkRefused }
