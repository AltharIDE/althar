/* The window’s own: its foot, its terminals, its buttons and what it says of the app. */

import { formats } from '../../../formats'

const { number, plural, list } = formats('en-GB')

/** The window's status line: its runs and terminals. */
interface StatusLineText {
  label: string
  starting: string
  finished: string
  stopped: string
  failed: (code: number | null | undefined) => string
  newTerminal: string
  close: (name: string) => string
  stopRun: (name: string) => string
  stopRunWhy: string
  stop: string
  closeTerminal: string
  closeTerminalWhy: (busy: string) => string
  keep: string
  ended: (code: number) => string
  /** Where it runs, on a worker: on Linux worker 3f9a2c. */
  on: (where: string) => string
}

const statusLine: StatusLineText = {
  label: 'Runs and terminals',
  starting: 'Starting…',
  finished: 'Finished',
  stopped: 'Stopped',
  failed: (code) => (code == null ? 'Failed' : `Exited ${code}`),
  newTerminal: 'New terminal',
  close: (name) => `Close ${name}`,
  stopRun: (name) => `Stop ${name}?`,
  stopRunWhy: 'It’s still running. Closing it stops it.',
  stop: 'Stop',
  closeTerminal: 'Close terminal',
  closeTerminalWhy: (busy) => `${busy} is still running in it. Closing the terminal stops it.`,
  keep: 'Keep',
  ended: (code) => `Exited ${code}`,
  on: (where) => `on ${where}`,
}

/** A terminal's find bar. */
interface TerminalViewText {
  find: string
  findLabel: string
  previous: string
  next: string
  closeFind: string
  /** The key that closes it, on its tooltip. */
  closeFindKey: string
  caseSensitive: string
  wholeWord: string
  regex: string
  none: string
  of: (index: number, count: number) => string
  /** How many it found, where none is chosen yet. */
  many: (count: number) => string
}

const terminalView: TerminalViewText = {
  find: 'Find',
  findLabel: 'Find in the terminal',
  previous: 'Previous match',
  next: 'Next match',
  closeFind: 'Close find',
  closeFindKey: 'Esc',
  caseSensitive: 'Match case',
  wholeWord: 'Match whole word',
  regex: 'Use regular expression',
  none: 'No results',
  of: (index, count) => `${number(index + 1)} of ${number(count)}`,
  many: (count) => `${number(count)} found`,
}

/** The window's own buttons, where the system draws none. */
interface WindowButtonsText {
  close: string
  minimize: string
  maximize: string
  restore: string
}

const windowButtons: WindowButtonsText = {
  close: 'Close the window',
  minimize: 'Minimize the window',
  maximize: 'Maximize the window',
  restore: 'Restore the window',
}

/** Report a problem. Its send chord is the component's. */
interface ReportProblemText {
  title: string
  what: string
  whatPlaceholder: string
  empty: string
  screenshot: string
  screenshotAlt: string
  logs: string
  logsNote: string
  seeSent: string
  hideSent: string
  reading: string
  email: string
  send: string
  cancel: string
  close: string
}

const reportProblem: ReportProblemText = {
  title: 'Report a problem',
  what: 'What happened?',
  whatPlaceholder: 'What you did, what you expected, and what happened instead',
  empty: 'Say what happened first',
  screenshot: 'Include a screenshot of this window',
  screenshotAlt: 'Screenshot of this window',
  logs: 'Include logs',
  logsNote: 'Paths and repository names hidden',
  seeSent: 'See what’s sent',
  hideSent: 'Hide what’s sent',
  reading: 'Reading…',
  email: 'Email, if you’d like a reply',
  send: 'Send',
  cancel: 'Cancel',
  close: 'Close',
}

/** Every update in one place in the bar. */
interface UpdatesText {
  heading: string
  check: string
  checking: string
  hide: string
  cancel: string
  /** The glyph's name: what's under it. */
  label: (who: readonly string[]) => string
  /** With none left: where they still are. */
  still: (where: string) => string
  /** How far a row's count has got. */
  count: (done: number, of: number) => string
}

const updates: UpdatesText = {
  heading: 'Updates',
  check: 'Check for updates',
  checking: 'Checking…',
  hide: 'Hide until its next release',
  cancel: 'Cancel',
  label: (who) => `Updates: ${list(who)}`,
  still: (where) => `Still in ${where}`,
  count: (done, of) => `${number(done)} of ${number(of)}`,
}

/** A newer Althar downloaded and in place. */
interface UpdateReadyText {
  ready: (version: string) => string
  restart: string
  restarting: string
  /** Said while there is no Restart: work runs. */
  onQuit: string
  failed: (why: string) => string
}

const updateReady: UpdateReadyText = {
  ready: (version) => `Althar ${version} is ready`,
  restart: 'Restart',
  restarting: 'Restarting…',
  onQuit: 'Installs when you quit',
  failed: (why) => `Couldn’t restart: ${why}`,
}

/** Quitting with work under way. */
interface QuitWorkText {
  title: string
  /** What quitting stops: the parts, in a sentence. */
  stops: (parts: ReadonlyArray<string>) => string
  /** What quitting says where nothing could be counted: the runtime didn't answer. */
  mayStop: string
  leads: (count: number) => string
  reviews: (count: number) => string
  runs: (count: number) => string
  left: (count: number) => string
  terminals: (count: number) => string
  /** An update waits; the version, as words: 0.7.0. */
  update: (version: string) => string
  cancel: string
  background: string
  quit: string
}

const quitWork: QuitWorkText = {
  title: 'Quit Althar?',
  stops: (parts) => `Quitting stops ${list(parts)}.`,
  mayStop: 'Quitting may stop work that is under way.',
  leads: (count) => plural(count, { one: '1 lead at work', other: `${number(count)} leads at work` }),
  reviews: (count) => plural(count, { one: '1 review', other: `${number(count)} reviews` }),
  runs: (count) => plural(count, { one: '1 run', other: `${number(count)} runs` }),
  left: (count) => plural(count, { one: '1 thing left running', other: `${number(count)} things left running` }),
  terminals: (count) => plural(count, { one: 'what’s running in a terminal', other: `what’s running in ${number(count)} terminals` }),
  update: (version) => `Althar ${version} waits for the work to finish. Quitting installs it now.`,
  cancel: 'Cancel',
  background: 'Keep working in the background',
  quit: 'Quit anyway',
}

/** An agent's sign-in ending, or ended. */
interface SignInEndsText {
  /** Whose sign-in ends, and by when as the person reads it, the latest its agent gives: Claude Code’s sign-in ends by Mon 14:00. */
  ends: (whose: string, when: string) => string
  ended: (whose: string) => string
  /** The same, shorter, where the window is narrow and the bar holds other lines too: its account named only in the tooltip. */
  endsShort: (when: string) => string
  endedShort: string
  signIn: string
  dismiss: string
}

const signInEnds: SignInEndsText = {
  ends: (whose, when) => `${whose}’s sign-in ends by ${when}`,
  ended: (whose) => `${whose}’s sign-in has ended`,
  endsShort: (when) => `Sign-in ends by ${when}`,
  endedShort: 'Sign-in has ended',
  signIn: 'Sign in again',
  dismiss: 'Dismiss',
}

/** The computer is offline. */
interface OfflineText {
  offline: string
}

const offline: OfflineText = {
  offline: 'Offline',
}

export { statusLine, terminalView, windowButtons, reportProblem, updates, updateReady, quitWork, signInEnds, offline }
