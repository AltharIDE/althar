/* Connecting a code host or a tracker: the card of a walk in, what its steps are made of, and the services connected. */

import { formats } from '../../../../formats'

const { number, plural, list } = formats('en-GB')

/** A one-time code to type on the service's page. */
interface ConnectCodeText {
  copy: string
}

const connectCode: ConnectCodeText = { copy: 'Copy the code' }

interface ConnectStepsText {
  title: string
}

const connectSteps: ConnectStepsText = { title: 'On the page' }

/** The permissions a token is made with. */
interface ConnectPermsText {
  title: string
  /** The press that shows them, where they are folded away. */
  see: (count: number) => string
}

const connectPerms: ConnectPermsText = {
  title: 'Filled in on the page',
  see: (count) => plural(count, { one: 'See the permission it sets', other: `See the ${number(count)} permissions it sets` }),
}

/** A token noticed on the clipboard. */
interface ConnectClipText {
  seen: (what: string) => string
  use: string
}

const connectClip: ConnectClipText = {
  seen: (what) => `${what} is on your clipboard`,
  use: 'Use it',
}

/** What a connection can do. */
interface ConnectChecksText {
  /** Each state, read out after the line. */
  can: string
  cannot: string
  unknown: string
  checking: string
  waiting: string
}

const connectChecks: ConnectChecksText = {
  can: 'it can',
  cannot: 'it can’t',
  unknown: 'not known',
  checking: 'checking',
  waiting: 'not checked yet',
}

/** The card of a walk in to a service. */
interface ConnectCardText {
  /** The pager, read out: Step 2 of 3. */
  step: (at: number, of: number) => string
  /** The tick on the mark, read out. */
  connected: string
}

const connectCard: ConnectCardText = {
  step: (at, of) => `Step ${number(at)} of ${number(of)}`,
  connected: 'Connected',
}

/** The code hosts and trackers, each connected or not. */
interface ConnectionsText {
  notConnected: string
  signedInAs: (account: string) => string
  connect: string
  signInAgain: string
  addServer: string
  /** Another of the service's own workspaces, named with it, so it isn't read as Althar's: Add another Linear workspace. */
  addWorkspace: (service: string) => string
  disconnect: string
  /** Disconnect's name for a screen reader, saying which it disconnects: Disconnect Blushh. */
  disconnectOne: (which: string) => string
  /** Sign in again's, the same way: Sign in again to Blushh. */
  signInAgainTo: (which: string) => string
}

const connections: ConnectionsText = {
  notConnected: 'Not connected',
  signedInAs: (account) => `Signed in as ${account}`,
  connect: 'Connect',
  signInAgain: 'Sign in again',
  addServer: 'Add a server',
  addWorkspace: (service) => `Add another ${service} workspace`,
  disconnect: 'Disconnect',
  disconnectOne: (which) => `Disconnect ${which}`,
  signInAgainTo: (which) => `Sign in again to ${which}`,
}

/** A new project's card, while what its tasks will need later isn't connected. */
interface FirstConnectionsText {
  title: string
  line: string
  /** With a code host connected, only a tracker is asked for. */
  issuesTitle: string
  issuesLine: string
  code: string
  issues: string
  connect: string
  /** Its host's sign-in may not push to these: GitHub can’t push to acme/api. */
  cantPush: (names: readonly string[]) => string
  /** Signs in to the host again, with a sign-in that may push. */
  connectAgain: string
  /** What × does, said and read out. */
  hide: string
  /** The services behind a menu, by name: Linear, Jira or Trello. */
  either: (names: readonly string[]) => string
  /** The menus, read when they open. */
  hostsLabel: string
  trackersLabel: string
}

const firstConnections: FirstConnectionsText = {
  title: 'Before the first pull request',
  line: 'Tasks start without these. Connect them before a task needs to open a pull request or take an issue.',
  issuesTitle: 'Bring in your issues',
  issuesLine: 'Hand the coordinator an issue, and its task links back to it.',
  code: 'Code',
  issues: 'Issues',
  connect: 'Connect',
  cantPush: (names) =>
    `Can’t push to ${names.length <= 2 ? list(names, 'disjunction') : `${names.slice(0, 2).join(', ')} and ${number(names.length - 2)} more`}`,
  connectAgain: 'Connect again',
  hide: 'Not now',
  either: (names) => list(names, 'disjunction'),
  hostsLabel: 'Code hosts',
  trackersLabel: 'Trackers',
}

export const connectionWords = {
  connectCode,
  connectSteps,
  connectPerms,
  connectClip,
  connectChecks,
  connectCard,
  connections,
  firstConnections,
}
