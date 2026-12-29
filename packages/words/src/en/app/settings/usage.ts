/* Plan usage and the updates in the window's bar (features/usage, updates, update). */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

export const usage = {
  /** A sign-in that ends soon. */
  signInEnding: {
    /** Claude Code (work): the agent, then which of its accounts. */
    whose: (agent: string, account: string) => `${agent} (${account})`,
  },
  /** Plan usage: the gauge and its peek. */
  plan: {
    fiveHours: '5 hours',
    week: 'Week',
    month: 'Month',
    /** A model's own window: Opus week. */
    named: (label: string, kind: string) => `${label} ${kind.toLowerCase()}`,
    limitOf: { five_hour: 'five-hour', weekly: 'weekly', monthly: 'monthly', other: '' },
    /** A window's limit as a sentence names it: weekly Opus limit. `kind` is from `limitOf`; either may be empty. */
    limit: (kind: string, label: string) => [kind, label, 'limit'].filter((word) => word !== '').join(' '),
    read: (age: string) => `Last read ${age}`,
    /** An agent all of whose accounts read are signed out: no work starts on it. */
    signedOut: 'Signed out',
    /** An agent every window read of which has reset since: how much is used no one has said yet. */
    unread: 'Reset since last check',
    /** A plan signed in and able to run, whose usage nothing reads (OpenCode Go without a Console sign-in). */
    connected: 'Connected',
    /** Hover on it: when the window resets, and the time left. */
    resetsAt: (at: string, left: string | null) => (left === null ? `Resets ${at}` : `Resets ${at} · ${left}`),
    /** Where a bar would be, for a window that has reset since it was read and not been read again. */
    notRead: 'not checked since',
    /** The end of such a row: when it reset, short; and in full on hover. */
    resetAt: (at: string) => `reset ${at}`,
    resetAtFull: (at: string) => `Reset at ${at} · not checked since`,
    /** The provider gave no reset time for the window. */
    noReset: 'no reset time',
    noResetFull: 'The provider gave no reset time for this window.',
    /** What the figure of an account that ran out is of, where no window of its plan says it. */
    usageLimit: 'usage limit',
    usageLimitNoReset: 'usage limit, no reset time',
    /** The row of what ran out, among its windows, where none of them is it. */
    limitRow: 'Limit',
    /** An account that ran out, on hover: when it resets, and the time left. */
    limited: (at: string, left: string | null) => (left === null ? `Out of usage. Resets ${at}.` : `Out of usage. Resets ${at}, ${left}.`),
    /** The same, where nothing said when it resets: `at` is when Althar tries it again. */
    limitedNoReset: (at: string) => `Out of usage, with no reset time given. It’s tried again at ${at}.`,
    /** One provider through an account that ran out, while the rest run: ChatGPT in OpenCode. */
    providerLimited: (name: string, at: string, left: string | null) =>
      left === null ? `${name} is out of usage. Resets ${at}.` : `${name} is out of usage. Resets ${at}, ${left}.`,
    providerLimitedNoReset: (name: string, at: string) => `${name} is out of usage, with no reset time given. It’s tried again at ${at}.`,
  },
  /** The bar's Updates, a row an update. */
  updates: {
    installsOnQuit: 'Installs when you quit, as tasks are running here.',
    restarting: (version: string) => `Restarting into Althar ${version}`,
    couldNotRestart: (version: string) => `Couldn’t restart into Althar ${version}`,
    tryAgain: 'Try again',
    workspace: (name: string, newest: string) => `${name} can update to ${newest}`,
    byHand: (name: string) => `Run this on ${name} to update it.`,
    update: 'Update',
    workers: (count: number) => plural(count, { one: '1 worker', other: `${number(count)} workers` }),
    althar: (version: string) => `Althar ${version}`,
    /* Where an update put aside still is. */
    inAbout: 'Settings › About Althar',
    inComputers: 'Settings › Computers',
  },
  /** The page shown where an update couldn't move the store. */
  updateStopped: {
    /** `files` is this system's file manager: Finder. */
    show: (files: string) => `Show in ${files}`,
  },
}
