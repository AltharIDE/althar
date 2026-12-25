/* The other processes: the runtime’s, computer use, dictation, the connection, report a problem and point and comment’s overlay. */

import { formats } from '../../formats'

const { list, number } = formats('en-GB')

/**
 * A page canvas's chip beside a conversation. On its own export: the chip's script, which is put into the canvas's page,
 * takes these alone.
 */
export const chip = {
  comment: 'Comment',
  close: 'Close',
  open: (title: string) => `Open ${title}`,
}

/** What is drawn over a canvas's page, in scripts of their own. */
const overlay = {
  chip,
  /** What a comment on a whole board says it is on. */
  wholeBoard: 'the board',
}

/** Computer use: what a task's session says it is doing, or why it stopped. */
const computer = {
  stopped: 'Computer use stopped.',
  youHaveControl: 'You have control.',
  resumed: 'Computer use resumed. The task will observe again.',
  turnEnded: 'The task’s turn ended.',
  expired: 'Computer access expired.',
  notApprovedInTime: 'Computer access was not approved in time.',
  finding: 'Finding apps and windows…',
  waitingForTask: 'Waiting for the task’s next action.',
  waitingForYou: 'Waiting for you to approve computer use.',
  approved: 'Computer access approved.',
  declined: 'Computer access declined.',
  agentCancelled: 'The agent cancelled computer use.',
  runtimeStopped: 'The task runtime stopped.',
  taskEnded: 'The task ended.',
  windowClosed: 'The Althar window closed.',
  quitting: 'Althar is quitting.',
  locked: 'The screen locked.',
  asleep: 'The computer went to sleep.',
  sessionChanged: 'The graphical session changed.',
  layoutChanged: 'The screen layout changed.',
  stoppedByYou: 'Computer access stopped by you.',
  opening: (app: string) => `Opening ${app}…`,
  opened: (app: string) => `Opened ${app}.`,
  observed: (app: string) => `Observed ${app}.`,
  observedDisplay: 'Observed the primary display.',
  using: (app: string, foreground: boolean) => `Using ${app}${foreground ? ' in the foreground' : ''}.`,
  usingDisplay: (foreground: boolean) => `Using the primary display${foreground ? ' in the foreground' : ''}.`,
}

/** What stops dictation, where the window says it. */
const dictation = {
  processStopped: 'The speech process stopped.',
  busy: 'Althar is writing down speech. Try again in a moment.',
  nothing: 'Nothing to write down.',
}

/** The process that connects a window to a workspace on another computer. */
const connection = {
  noStatus: 'The host did not answer its status check.',
  closed: 'The workspace connection closed. Check the host and reconnect.',
  invalid: 'This saved workspace connection is invalid. Check its settings and connect again.',
  /** A workspace in a WSL distro on this PC; `distro` is its name. */
  wsl: {
    missing: (distro: string) => `${distro} isn’t in WSL on this PC any more. If you renamed it, connect it again by its new name.`,
    notInstalled: 'WSL isn’t installed or turned on on this PC. Run wsl --install in a terminal, restart, and try again.',
    wontStart: (distro: string) => `WSL couldn’t start ${distro}. Open it in a terminal to see why, then reconnect.`,
    silent: (distro: string) =>
      `althar-host in ${distro} didn’t answer. Open ${distro} in a terminal and run systemctl --user status althar-host.`,
  },
}

/** Settings › Computers, reaching this computer from anywhere. */
const relay = {
  cloudUnreached: 'Althar couldn’t reach Althar Cloud for this computer’s pass. It keeps trying.',
  relayUnreached: 'Althar’s relay can’t be reached from this network. It keeps trying.',
  refused: 'Althar Cloud refused this computer’s pass. Turn it off and on again, or sign in again.',
  anotherAccount: 'This computer’s relay belongs to another Althar account. Sign in with that account to use it here.',
  tooManyComputers: 'Your account reaches 20 computers from anywhere already. Turn it off on one you don’t use, then try again.',
  tooManyKeys: 'This account made too many new relay keys today. Try again tomorrow.',
  keysPaused: 'New relay keys are paused for a while at Althar Cloud. It keeps trying, and goes on by itself.',
}

/** Letting phones in to this computer's workspace. `computer` is what it is called: this Mac. */
const phones = {
  portTaken: (port: number, computer: string) =>
    `Phones can’t be let in: port ${port} is taken, or ${computer}’s network refused it. Quit what uses it and try again.`,
}

/** The workspace's workers. */
const workers = {
  transportNotLoaded: 'Could not load the workspace’s worker transport.',
  notReady: 'The workspace isn’t ready yet. Try again in a moment.',
  noneYet: 'This workspace has no workers yet.',
  takesNone: 'This workspace takes no workers.',
}

/** What seals sign-ins, as the process that does the work asks it. `store` is what this computer calls it: keychain, keyring. */
const keychain = {
  unopened: (store: string) => `Althar couldn’t open its ${store}.`,
  noAnswer: (store: string) => `Althar’s ${store} didn’t answer.`,
}

/** The system's file manager, among the editors a file opens in. */
const fileManagers = {
  windows: 'File Explorer',
  linux: 'Files',
}

/** The screen that says an update couldn't move the person's data. */
const store = {
  rowsMissing: (tables: ReadonlyArray<string>) => `Rows in ${list(tables, 'unit')} point at rows that aren’t there.`,
}

/** Whether an agent is signed in, as the report saved for mail says it. */
const signIn = {
  signed_in: 'signed in',
  signed_out: 'signed out',
  unknown: 'sign-in not known',
  not_installed: 'not installed',
}

/** Report a problem: what the dialog is told, the mail it is sent with, and the report as a person reads it. */
const report = {
  sayFirst: 'Say what happened first.',
  tooLong: 'That’s longer than a report takes: 20,000 characters.',
  badEmail: 'That email address doesn’t look right.',
  notOpen: 'That report isn’t open.',
  notOpenAnyMore: 'That report isn’t open any more.',
  notAssembled: 'Althar couldn’t put the report together.',
  answered: (status: number) => `It answered ${status}.`,
  noAnswer: 'Althar’s reports service didn’t answer.',
  unreachable: 'Althar couldn’t reach its reports service.',
  tooMany: 'Too many reports in the last minute. Try again in a minute.',
  /** `why` is what the service said. */
  notTaken: (why: string) => `Althar’s reports service didn’t take it. ${why}`,
  /** The mail's subject: the first line the person wrote, or undefined where there is none. */
  subject: (firstLine: string | undefined) => `Althar: ${firstLine ?? 'a problem'}`,
  attach: (file: string) => `(The report from Althar is in Downloads as ${file}. Attach it to this message.)`,
  whatHappened: 'What happened',
  replyTo: (email: string) => `Reply to: ${email}`,
  screen: (parts: ReadonlyArray<string>) => `Screen: ${list(parts, 'unit')}`,
  install: (id: string) => `Install: ${id}`,
  agent: (agent: { readonly name: string; readonly version: string | null; readonly adapter: string | null }, state: keyof typeof signIn) =>
    `${agent.name}: ${agent.version ?? 'version unknown'}${agent.adapter === null ? '' : `, adapter ${agent.adapter}`}, ${signIn[state]}`,
  migrations: (count: number, last: string | null) => `Migrations: ${number(count)}${last === null ? '' : `, the last ${last}`}`,
  lastErrors: 'Last errors',
}

export const processes = {
  overlay,
  computer,
  dictation,
  connection,
  relay,
  phones,
  workers,
  keychain,
  fileManagers,
  store,
  report,
}
