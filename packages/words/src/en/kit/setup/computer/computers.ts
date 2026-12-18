/* Settings › Computers: the workspace, its workers, and Althar Cloud. */

import { formats } from '../../../../formats'

const { number, plural, list } = formats('en-GB')

/** Where a worker stands. */
type State = 'working' | 'free' | 'unready' | 'full' | 'offline'

/** What a worker's line under where it stands is made of. */
interface Worker {
  state: State
  tasks: readonly { title: string }[]
  atOnce?: { count: number } | undefined
  agents: readonly { name: string; signedIn?: boolean | undefined; started?: boolean | undefined }[]
  unready?: object | undefined
  cantFetch?: readonly { repository: string }[] | undefined
  stranded?: boolean | undefined
}

/** Settings › Computers. */
interface ComputersText {
  computers: string
  workspace: string
  /** Under the workspace's name: what a workspace is. */
  workspaceLine: string
  /** Over a worker opened out, as Home is over the workspace. */
  worker: string
  workers: string
  cloud: string
  add: string
  /** Under Add a worker, while there are none. */
  addLine: string
  reading: string
  state: Record<State, string>
  /** In place of Offline, for one that has never connected to this workspace. */
  never: string
  /** Under where a worker stands: how busy it is against its number, or what is off. */
  stateLine: (worker: Worker) => string
  /** Over the tasks at work on it, opened out. */
  atWork: string
  /** Its Agents at once, as the workspace's is, said of it. */
  atOnce: (name: string) => {
    note: (n: number, machine: { count: number; memory: number; cores: number }) => string
    mark: (machine: { count: number }) => string
    value: (n: number, machine: { count: number }) => string
  }
  /** In place of its Agents at once, for an older release. */
  oneAtATime: string
  memoryFree: string
  diskFree: string
  unknown: string
  facts: {
    computer: string
    agents: string
    projects: string
    id: string
    memory: string
    workers: string
    ready: string
    codeHost: string
  }
  /** A repository it can't fetch, from where; what signs its git in there; and that it checks again by itself. */
  cantFetch: (repository: string, host: string | undefined) => string
  signInGit: string
  signInGitAnyHow: string
  fetchChecksItself: string
  checkAgain: string
  checkingAgain: string
  noAgents: string
  noProjects: string
  /** The projects it works on, by name, in a line. */
  projectNames: (names: readonly string[]) => string
  /** Over the projects to pick, while none is. */
  pickProjects: string
  signedIn: string
  notSignedIn: string
  agentCouldNotStart: string
  agentUnavailable: string
  providerSignIn: (names: readonly string[]) => string
  signInOnWorker: string
  signIn: string
  /** For a signed-in agent that couldn't start: its sign-in again, on the worker. */
  signInAgain: string
  signInHere: string
  /** Where this window can't run a worker's check: that it runs again by itself, then the line that runs it now there. */
  checksItself: string
  signInSteps: {
    code: (page: string) => string
    copyCode: string
    openPage: string
    browser: string
    paste: string
    pasteHint: string
    send: string
    cancel: string
    starting: string
    /** The agent's own program, downloading to the worker first: how far, in whole percent. */
    getting: string
    percent: (percent: number) => string
    /** Its sign-in in a terminal here, by the line that runs it on the worker. */
    terminal: string
    check: string
    checking: string
    notYet: string
  }
  /** How many of the workspace's workers are connected. */
  connected: (connected: number, all: number) => string
  noWorkers: string
  remove: (name: string) => string
  /** Under Remove, for one gone offline during a task. */
  removeStranded: string
  /** Where this connection can't take workers out, as a window on a device paired over the network can't: who can. */
  removeElsewhere: (home: string) => string
  removeTitle: (name: string) => string
  removeNote: (home: string) => string
  /** For a worker its home set up: it takes itself off its computer. */
  removeOff: (home: string) => string
  /** For one of those offline now: when it does, and the line that does it there now. */
  removeOffline: (home: string) => string
  removeConfirm: string
  /** Where its tasks' leads are at work there: the removal stops them first. */
  removeStop: string
  /** The tasks planned or placed on it, which move back first. */
  removeTasks: (workspace: string) => string
  /** Their leads at work there, stopped first. */
  removeWorking: (workspace: string) => string
  /** Off a worker that is offline, as its last turn there left them. */
  removeTasksOffline: string
  /** Where each of those tasks stands on it. */
  removeTaskOn: { planned: string; placed: string; working: string }
  /** While the tasks that move back are found out: Remove waits for them. */
  removeTasksReading: string
  /** They couldn't be found out: Remove waits until they are. */
  removeTasksFailed: string
  removeTasksRetry: string
  cancel: string
  addTitle: (home: string) => string
  addNote: string
  steps: { listen: string; enroll: string; agents: string; start: string }
  /** On a Linux workspace of its own: what differs, run there with althar-host. */
  hostSteps: { listen: string; enroll: string }
  addWaiting: string
  /** The drawing's worker, before there is one: set up by hand. */
  addNew: string
  addByHand: string
  done: string
}

const computers: ComputersText = {
  computers: 'Computers',
  workspace: 'Workspace',
  workspaceLine: 'Keeps your projects',
  worker: 'Worker',
  workers: 'Workers',
  cloud: 'Cloud',
  add: 'Add a worker',
  addLine: 'A Linux computer this workspace runs tasks on',
  reading: 'Reading…',
  state: { working: 'At work', free: 'Free', unready: 'Not ready', full: 'Full', offline: 'Offline' },
  never: 'Never connected',
  stateLine: (worker) => {
    const most = worker.atOnce?.count ?? 1
    switch (worker.state) {
      case 'working':
        return `${number(Math.max(1, worker.tasks.length))} of ${number(most)} at work`
      case 'free':
        return most === 1 ? 'Takes 1 task at a time' : `Takes ${number(most)} tasks at once`
      case 'unready': {
        // Its check found what stops a task there: its sandbox, said on its Ready line; or each agent signed in there,
        // none of which could start, by name, each with why on its row.
        const failed = worker.agents.filter((agent) => agent.signedIn === true && agent.started === false).map((agent) => agent.name)
        if (worker.unready === undefined && failed.length > 0) return `${list(failed)} couldn’t start`
        // Or a repository of its projects its git can't fetch.
        const [refused, ...others] = worker.cantFetch ?? []
        if (worker.unready === undefined && refused !== undefined)
          return others.length === 0 ? `Can’t fetch ${refused.repository}` : `Can’t fetch ${number(others.length + 1)} repositories`
        return 'Can’t take a task yet'
      }
      case 'full':
        return 'Out of memory or disk space'
      case 'offline': {
        const [held] = worker.tasks
        return worker.stranded === true && held !== undefined ? `Went offline during ${held.title}` : 'Not connected to this workspace'
      }
    }
  },
  atWork: 'At work there',
  atOnce: (name) => ({
    note: (n, { count, memory, cores }) => {
      if (n === count) return `Default for its ${memory} GB and ${cores} cores`
      if (n <= count) return 'Below its default'
      if (n <= count + 2) return 'Its tests may slow down'
      return 'May run it hot'
    },
    mark: ({ count }) => `${count} · ${name}`,
    value: (n, { count }) => (n === count ? `${n}, ${name}’s default` : String(n)),
  }),
  oneAtATime: 'Its release runs one task at a time. Update it to run several side by side.',
  memoryFree: 'Memory free',
  diskFree: 'Disk free',
  unknown: 'Not reported yet',
  facts: {
    computer: 'Computer',
    agents: 'Agents',
    projects: 'Projects',
    id: 'Worker ID',
    memory: 'Memory',
    workers: 'Workers',
    ready: 'Ready',
    codeHost: 'Code host',
  },
  cantFetch: (repository, host) => (host === undefined ? `Can’t fetch ${repository}` : `Can’t fetch ${repository} from ${host}`),
  signInGit: 'Sign its git in there:',
  signInGitAnyHow: 'Sign its git in to the code host there, with a credential helper or an SSH key the host accepts.',
  fetchChecksItself: 'It checks again by itself within a minute.',
  checkAgain: 'Check again',
  checkingAgain: 'Checking…',
  noAgents: 'None it has said',
  noProjects: 'None yet',
  projectNames: (names) => names.join(', '),
  pickProjects: 'Pick the projects it works on. It takes no tasks until one is picked.',
  signedIn: 'Signed in',
  notSignedIn: 'Not signed in on this worker',
  agentCouldNotStart: 'Couldn’t start',
  agentUnavailable: 'Unavailable on this worker',
  providerSignIn: (names) => `Connect ${list(names)} on this worker to use those models here.`,
  signInOnWorker: 'Sign in on this worker',
  signIn: 'Sign in',
  signInAgain: 'Sign in again',
  signInHere: 'Sign in on the worker itself: this window can’t reach it over SSH.',
  checksItself: 'It checks again by itself within 15 minutes. To check now, run this on it:',
  signInSteps: {
    code: (page) => `Enter this code at ${page}`,
    copyCode: 'Copy code',
    openPage: 'Open the page',
    browser: 'Approve it in your browser. Where the page shows a code, paste it here.',
    paste: 'Code from the page',
    pasteHint: 'Paste the code the page shows',
    send: 'Continue',
    cancel: 'Cancel',
    starting: 'Starting its sign-in…',
    getting: 'Downloading to the worker',
    percent: (percent) => `${percent}%`,
    terminal: 'Run this in a terminal, sign in there, then check.',
    check: 'Check',
    checking: 'Checking…',
    notYet: 'Not signed in yet',
  },
  connected: (connected, all) => `${number(connected)} of ${number(all)} connected`,
  noWorkers: 'None',
  remove: (name) => `Remove ${name}`,
  removeStranded: 'It went offline during a task. Start it again so it can stop that work, then remove it.',
  removeElsewhere: (home) => `From a paired device, this window can’t remove workers. A window on ${home} itself, or over SSH, can.`,
  removeTitle: (name) => `Remove ${name}?`,
  removeNote: (home) => `It gets no more tasks from ${home}, and its key isn’t accepted again. To bring it back, add it again.`,
  removeOff: (home) =>
    `It gets no more tasks from ${home}, and takes itself off its computer: its service, its checkouts and its releases. Its agents stay signed in there. To bring it back, add it again.`,
  removeOffline: (home) => `It’s offline, so it does that once it next reaches ${home}. To do it now, run this on it:`,
  removeConfirm: 'Remove',
  removeStop: 'Stop its work and remove',
  removeTasks: (workspace) => `Its tasks move to ${workspace} first:`,
  removeWorking: (workspace) => `The leads at work there stop first, and pick up on ${workspace} where they left off.`,
  removeTasksOffline: 'It’s offline, so they move as its last turn there left them.',
  removeTaskOn: { planned: 'Planned', placed: 'Placed', working: 'At work' },
  removeTasksReading: 'Finding the tasks that move with it…',
  removeTasksFailed: 'Couldn’t find which tasks move with it, so it can’t be removed yet.',
  removeTasksRetry: 'Try again',
  cancel: 'Cancel',
  addTitle: (home) => `Add a worker to ${home}`,
  addNote:
    'A worker is a Linux computer this workspace runs tasks on, several side by side. This workspace takes workers by its own certificates: set one up with Althar’s command line.',
  steps: {
    listen: 'Let this workspace take workers, then restart Althar.',
    enroll: 'Enroll the worker’s certificate for each project it may work on.',
    agents: 'On the worker, sign in to the agent, install its ACP adapter, and say which project it works on.',
    start:
      'Start the worker at a name the workspace’s certificate covers, with the workspace and worker IDs enrolling printed, and leave it running.',
  },
  hostSteps: {
    listen: 'On the workspace, let it take workers at a private address they reach, then restart it.',
    enroll: 'On the workspace, enroll the worker’s certificate for each project it may work on, then read the workspace’s ID.',
  },
  addWaiting: 'It shows here once it connects.',
  addNew: 'New worker',
  addByHand: 'Set up by hand',
  done: 'Done',
}

/** The month Althar Cloud's use is of. */
interface Month {
  /** November. */
  name: string
  /** When the use starts again: 1 December. */
  next: string
}

/** Althar Cloud: its line in Computers and its own page. */
interface CloudText {
  cloud: string
  computers: string
  takes: (auto: boolean) => string
  thisMonth: string
  spent: string
  hours: string
  tasks: string
  runningNow: string
  nothingRunning: string
  daily: string
  /** The days' chart, read out: its name, then the month's spend. */
  dailyLabel: (name: string, spend: string) => string
  today: string
  resets: (month: Month) => string
  whenItRuns: string
  autoTitle: string
  /** Under the switch, as it stands: what happens to a task that would wait. */
  autoNote: (on: boolean) => string
  limitTitle: string
  limitNote: string
  noLimit: string
  leave: string
  more: (n: number) => string
  reached: string
  pace: (dollars: string) => string
  limitBy: (day: number, month: string) => string
  /** A sum in US dollars, its figure already written: 4, 0.42. */
  dollars: (figure: string) => string
  /** The month's spend against its limit. */
  spentOf: (spent: string, limit: string) => string
  /** How many hours, short: 12 h. */
  hoursFigure: (hours: number) => string
}

const cloud: CloudText = {
  cloud: 'Althar Cloud',
  computers: 'Computers',
  takes: (auto) => (auto ? 'Runs tasks that would wait' : 'Runs the tasks you send there'),
  thisMonth: 'This month',
  spent: 'Spent',
  hours: 'Hours',
  tasks: 'Tasks',
  runningNow: 'Running now',
  nothingRunning: 'Nothing running',
  daily: 'Each day',
  dailyLabel: (name, spend) => `${name}: ${spend}`,
  today: 'Today',
  resets: (month) => `Starts again on ${month.next}`,
  whenItRuns: 'When it runs',
  autoTitle: 'Run tasks here when they would wait',
  autoNote: (on) => (on ? 'A task that would wait for a computer starts here instead.' : 'A task runs here only when you send it.'),
  limitTitle: 'Monthly limit',
  limitNote: 'At the limit nothing new starts here; what runs finishes.',
  noLimit: 'No limit',
  leave: 'Stop using Althar Cloud',
  more: (n) => plural(n, { one: 'and 1 more', other: `and ${number(n)} more` }),
  reached: 'At the limit: tasks wait for a worker',
  pace: (amount) => `On pace for ${amount}`,
  limitBy: (day, month) => `At this pace, the limit by ${day} ${month}`,
  dollars: (figure) => `$${figure}`,
  spentOf: (spent, limit) => `${spent} of ${limit}`,
  hoursFigure: (hours) => `${hours} h`,
}

export const computersWords = { computers, cloud }
