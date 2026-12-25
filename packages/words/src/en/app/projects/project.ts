/* A project’s screen (features/project). */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** The project’s screen (features/project/ProjectView.tsx). */
const projectView = {
  /** Dictation carried once the person leaves the coordinator: whose it is, and putting another thread's here. */
  carriedTo: (project: string) => `To the coordinator · ${project}`,
  carriedSend: 'Send to the coordinator',
  carriedTake: 'Move it to the coordinator',
  project: 'Project',
  conversation: 'Conversation',
  coordinator: 'Coordinator',
  /** The coordinator, named inside a command’s line about it. */
  coordinatorInSentence: 'coordinator',
  placeholder: 'Tell the coordinator something',
  /** Another agent's model, picked: nothing happens until the person says something. */
  handingOver: (to: string, from: string) => `${to} takes over from ${from} when you send.`,
  keep: (from: string) => `Keep ${from}`,
  queued: 'Queued',
  queue: (n: number) => plural(n, { one: 'Queued', other: `${number(n)} queued` }),
  placeholderBusy: 'Add to the queue, or interrupt the coordinator',
  placeholderBusySteer: 'Steer the coordinator, or add to the queue',
  /** Whose usage the composer's ring says, under the context. */
  usageHeading: 'Today',
  signedOut: (agent: string, instead: string) => `${agent} isn't signed in. Using ${instead}.`,
  signIn: 'Sign in again',
  needsAgent: 'No agent is signed in.',
  signOneIn: 'Sign one in',
  dismiss: 'Dismiss',
  boardFailed: 'Althar couldn’t read the board.',
  olderFailed: 'Althar couldn’t load older tasks.',
  boardReading: 'Reading the board',
  width: 'Width of the conversation',
}

/** The asides beside its coordinator (features/project/Asides.tsx). */
const asides = {
  newPlaceholder: 'Ask on the side',
  quotePlaceholder: 'Ask about this, on the side',
  dropQuote: 'Drop the quote',
  quoting: 'Quoting the coordinator',
  asked: (when: string) => `Asked ${when}`,
  clearFailed: (title: string, why: string) => `Couldn’t clear ${title}. ${why}`,
  stillOpen: 'Something of it is still open.',
  taskFailed: (title: string, why: string) => `Couldn’t make ${title} a task. ${why}`,
  startFailed: (why: string) => `Couldn’t start the aside. ${why}`,
  dismiss: 'Dismiss',
  /** Whose pick the new aside's picker is: its lead's, as in an aside's own composer. */
  lead: 'Lead',
  /** An aside named in a sentence: by its title, where it has one. */
  named: (title: string) => (title === '' ? 'the aside' : `“${title}”`),
}

/** A task’s card in the coordinator’s thread (features/project/Card.tsx). */
const card = {
  /** A task done, as its card in the coordinator's thread says it: what you asked for there is ready. Its header and the board say Done. */
  ready: 'Ready',
  /** A small change's card, as Team's dialog entry elsewhere is named. */
  changeTeam: 'Change the team…',
  /** A task discarded once it had begun: its card's word. */
  discarded: 'Discarded',
  /**
   * Under a step whose model is short of usage, before it starts: what is left, until when, and what the project's rule then
   * does with the step. `atStart`, so little is left that it happens as the step starts, rather than once it runs out.
   */
  short: (left: number, limit: string, until: string | null, rule: 'move' | 'wait' | 'ask', atStart: boolean) => {
    const has = until === null ? `${left}% of its ${limit} left.` : `${left}% of its ${limit} left, until ${until}.`
    const when = !atStart ? 'Once it runs out' : until === null ? 'As it starts' : 'Started before then'
    const what = { move: 'it goes to another model with room', wait: 'it waits for the reset', ask: 'you’re asked who takes it' }[rule]
    return `${has} ${when}, ${what}.`
  },
}

/** The project’s rules in a line, and the parts it is made of (features/project/front.ts). */
const front = {
  /** The tracker its tasks name, by the key their issues share, else by its name: KES issues, Trello cards, ClickUp tasks. */
  issues: (tracker: string, product: string) => `${tracker} ${product === 'trello' ? 'cards' : product === 'clickup' ? 'tasks' : 'issues'}`,
  /** What opening a repository or tracker part says it does: Open on GitHub, Open on Linear. */
  openOn: (where: string) => `Open on ${where}`,
  moreTrackers: (n: number) => `+${number(n)} more`,
  alwaysAsks: (whats: ReadonlyArray<string>) =>
    `Always asks you: ${whats.map((what, i) => (i === 0 ? what : what.charAt(0).toLowerCase() + what.slice(1))).join(', ')}.`,
  /** A command of the person’s own rules, named among what always asks. */
  command: (pattern: string) => `“${pattern}”`,
  /** More than two: how many, rather than a list that runs on. */
  alwaysAsksMany: (n: number) => `${number(n)} things always ask you.`,
  nothingAsks: 'Nothing always asks you.',
  /** Everything allowed: what always asks is kept, but doesn't ask. */
  nothingWaits: 'Nothing waits for you.',
}

/** The first connections a project is offered (features/project/FirstConnectionsView.tsx). */
const firstConnections = {
  back: 'Back',
  /* Why a sign-in can’t push to a repository, and what to do about it. */
  appMayNotPush: (service: string) =>
    `Althar’s ${service} app may not push there. Its owners can let it write, or connect again with a token that can push.`,
  noPush: (service: string, login: string) =>
    `${service} won’t take a push there with ${login}’s token. Give it write access on ${service}, or connect again with one that can push.`,
  scope: (scope: string) => `The token wasn’t given the ${scope} scope. Connect again with one that has it.`,
  role: (login: string) =>
    `${login} may only read there: its owners can give the account write access, or connect again as one that can push.`,
  refused: (service: string) => `${service} won’t take a push from this sign-in there. Connect again with one that can push.`,
}

/** A task the coordinator asks about (features/project/TaskAskOf.tsx). */
const taskAsk = {
  failed: (why: string) => `That didn’t go through. ${why}`,
}

export const project = { projectView, asides, card, front, firstConnections, taskAsk }
