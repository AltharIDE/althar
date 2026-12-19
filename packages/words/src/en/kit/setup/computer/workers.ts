/* A worker: adding one, its update and the fleet's, why it can't reach its workspace, and what came of removing one. */

import { formats } from '../../../../formats'

const { number, list } = formats('en-GB')

/** Add a worker: over SSH, as it goes, or with a code. */
interface AddWorkerText {
  title: (home: string) => string
  note: string
  /** The drawing's: the workspace, a line under it; the worker before it has a name or an address. */
  workspaceLine: string
  newWorker: string
  noAddress: string
  fromCode: string
  overSsh: string
  withCode: string
  address: string
  addressHint: string
  /** An example address, in the empty field. */
  addressPlaceholder: string
  add: string
  cancel: string
  close: string
  steps: (home: string) => readonly string[]
  /** Under its last step, while it waits, and while it finds out why. */
  connecting: string
  reaching: (home: string) => string
  /** Under the steps, where it couldn't connect: it stays added. */
  staysAdded: string
  sent: (done: number, all: number) => string
  downloading: (done: number, all: number) => string
  checked: (version: string) => string
  enrolled: (home: string) => string
  started: string
  firstTime: string
  isThisKey: (name: string) => string
  /** The sentence about the machine's own command that prints its key: what comes before the command, and after. */
  keyWhere: { before: string; after: string }
  trust: string
  again: string
  stop: string
  waiting: string
  codeNote: (home: string) => string
  making: string
  checkAgain: string
  checking: string
  allow: string
}

const addWorker: AddWorkerText = {
  title: (home) => `Add a worker to ${home}`,
  note: 'A Linux computer this workspace runs tasks on, several side by side. Althar installs the worker there, with its agents, as a service that keeps itself up to date.',
  workspaceLine: 'Keeps your projects',
  newWorker: 'New worker',
  noAddress: 'user@host',
  fromCode: 'From a one-time code',
  overSsh: 'Over SSH',
  withCode: 'With a code',
  address: 'SSH address',
  addressHint: 'As you would type it after ssh: a name from your SSH config, or user@host.',
  addressPlaceholder: 'build@build-box',
  add: 'Add worker',
  cancel: 'Cancel',
  close: 'Close',
  steps: (home) => [
    'Reach the machine',
    'Look it over',
    'Install the worker',
    `Enroll it with ${home}`,
    'Start its service',
    'Check it can run a task',
    `Connect to ${home}`,
  ],
  connecting: 'Waiting for it to connect',
  reaching: (home) => `Not connected yet: checking whether it reaches ${home}`,
  staysAdded: 'It stays added, and connects by itself once it can.',
  sent: (done, all) => `Sending from this computer · ${number(done)} of ${number(all)} MB`,
  downloading: (done, all) => `Downloading · ${number(done)} of ${number(all)} MB`,
  checked: (version) => `${version}, signature checked`,
  enrolled: (home) => `Signed by ${home}`,
  started: 'Starts with the machine, updates as it connects',
  firstTime: 'First time on this machine',
  isThisKey: (name) => `Is this ${name}’s key?`,
  keyWhere: { before: 'On the machine, ', after: ' prints it.' },
  trust: 'Trust and go on',
  again: 'Try again',
  stop: 'Stop',
  waiting: 'Waiting for it to connect…',
  codeNote: (home) => `Run this on the machine. It installs the worker and enrolls it with ${home}. The code works once.`,
  making: 'Making a code…',
  checkAgain: 'Check again',
  checking: 'Checking…',
  allow: 'Allow with sudo',
}

/** A worker's update, and the whole fleet's in a line. */
interface WorkerUpdateText {
  /** What a worker's update is now, in a few words: under where it stands, and in the load popover. */
  short: Record<'offer' | 'byItself' | 'afterTask' | 'whenOnline' | 'done' | 'failed', (to: string) => string>
  step: { starting: (to: string) => string; restarting: (name: string) => string }
  /** Its big word while its updater runs, where Free or At work would be. */
  updating: string
  release: string
  out: (version: string) => string
  offer: { one: (name: string, to: string) => string; many: (count: number, to: string) => string }
  offerLine: {
    free: (from: string | undefined) => string
    /** At work on these tasks, by title: it updates once they're done. */
    atWork: (tasks: readonly string[]) => string
    many: (atWork: number) => string
  }
  byItself: { one: (name: string, to: string) => string; line: string; also: (count: number) => string }
  press: { one: string; atWork: string; all: string; tryAgain: string; cancel: string; anyway: string }
  /** What Update anyway does to what runs there, beside its press. */
  anyway: string
  afterTask: {
    one: (name: string) => string
    /** Asked, and not yet told, with no task of its home's at work there: it's told once nothing runs on it. */
    asking: (name: string) => string
    asked: string
    /** It said something still runs on it that is none of its home's tasks: Update anyway stops it. */
    free: (name: string) => string
    busy: string
    many: (count: number) => string
    line: (tasks: readonly string[]) => string
    /** It waits for what the person runs in these tasks' folders there: theirs to stop. */
    commands: (tasks: readonly string[]) => string
    /** It waits for these tasks' last work there to come back: each task says why it hasn't. */
    unsent: (tasks: readonly string[]) => string
  }
  whenOnline: { one: (name: string) => string; many: (count: number) => string; line: string }
  running: { one: (name: string) => string; many: (count: number) => string; of: (done: number, all: number) => string }
  done: { one: (name: string, version: string) => string; many: (version: string) => string; line: string }
  failed: { one: (name: string) => string; many: (count: number) => string; line: string }
  /** The rest of the fleet, after what leads: joined by a dot. */
  rest: {
    on: (count: number, version: string) => string
    afterTask: (count: number) => string
    whenOnline: (count: number) => string
    failed: (names: readonly string[]) => string
  }
  /** Whole sentences, one after another, on one line. */
  sentences: (all: readonly string[]) => string
  /** Run on the worker itself, by hand. */
  byHand: { one: (name: string) => string; many: string; note: string }
}

const workers = (count: number) => (count === 1 ? '1 worker' : `${number(count)} workers`)

const workerUpdate: WorkerUpdateText = {
  short: {
    offer: (to) => `Can update to ${to}`,
    byItself: (to) => `Can update to ${to} by hand`,
    afterTask: () => 'Updates once it’s free',
    whenOnline: () => 'Updates when it connects',
    done: (to) => `Updated to ${to}`,
    failed: () => 'Couldn’t update',
  },
  step: { starting: (to) => `Starting the update to ${to}`, restarting: (name) => `Restarting ${name}` },
  updating: 'Updating',
  release: 'Release',
  out: (version) => `${version} is out`,
  offer: { one: (name, to) => `${name} can update to ${to}`, many: (count, to) => `${workers(count)} can update to ${to}` },
  offerLine: {
    free: (from) => (from === undefined ? 'It restarts once, in about a minute.' : `From ${from}. It restarts once, in about a minute.`),
    atWork: (tasks) =>
      tasks.length === 1
        ? `It’s at work on ${tasks[0] ?? ''}. It updates once that’s done, before its next task.`
        : `It’s at work on ${number(tasks.length)} tasks. It updates once they’re done, before its next.`,
    many: (atWork) =>
      atWork === 0
        ? 'Each restarts once, between its tasks.'
        : `Each restarts once, between its tasks: ${atWork === 1 ? 'the one at work once it’s' : `the ${number(atWork)} at work once they’re`} done.`,
  },
  byItself: {
    one: (name, to) => `${name} can update to ${to}`,
    line: 'It can’t be asked to update. Run its update on it yourself.',
    also: (count) => (count === 1 ? '1 more can’t be asked to update.' : `${number(count)} more can’t be asked to update.`),
  },
  press: { one: 'Update', atWork: 'Update once free', all: 'Update all', tryAgain: 'Try again', cancel: 'Cancel', anyway: 'Update anyway' },
  anyway: 'Stops the work running there now.',
  afterTask: {
    one: (name) => `${name} updates once its tasks are done`,
    asking: (name) => `Asking ${name} to update`,
    asked: 'It updates once nothing runs on it.',
    free: (name) => `${name} updates once it’s free`,
    busy: 'Something still runs on it.',
    many: (count) => `${workers(count)} update after their tasks`,
    line: (tasks) =>
      tasks.length === 0
        ? 'Before its next task.'
        : tasks.length === 1
          ? `Once ${tasks[0] ?? ''} is done, before its next task.`
          : `Once its ${number(tasks.length)} tasks at work are done, before its next.`,
    commands: (tasks) => `Once what you run in ${list(tasks)} stops. Stop it to update now.`,
    unsent: (tasks) =>
      tasks.length === 1
        ? `Once ${tasks[0] ?? ''}’s last work there comes back to this computer. The task says why it hasn’t yet.`
        : `Once the last work of ${list(tasks)} there comes back to this computer. Each task says why it hasn’t yet.`,
  },
  whenOnline: {
    one: (name) => `${name} updates when it connects`,
    many: (count) => `${workers(count)} update when they connect`,
    line: 'It’s offline now.',
  },
  running: {
    one: (name) => `Updating ${name}`,
    many: (count) => `Updating ${workers(count)}`,
    of: (done, all) => `${number(done)} of ${number(all)}`,
  },
  done: {
    one: (name, version) => `${name} is on ${version}`,
    many: (version) => `Your workers are on ${version}`,
    line: 'Updated just now.',
  },
  failed: {
    one: (name) => `Couldn’t update ${name}`,
    many: (count) => `Couldn’t update ${workers(count)}`,
    line: 'Each takes tasks on its release as before.',
  },
  rest: {
    on: (count, version) => `${number(count)} on ${version}`,
    afterTask: (count) => (count === 1 ? '1 once its tasks are done' : `${number(count)} once their tasks are done`),
    whenOnline: (count) => (count === 1 ? '1 when it connects' : `${number(count)} when they connect`),
    failed: (names) => `${list(names)} couldn’t`,
  },
  sentences: (all) => all.join(' '),
  byHand: {
    one: (name) => `Update it on ${name} yourself`,
    many: 'Update them yourself',
    note: 'Run it on the worker, as its own login.',
  },
}

/** A worker that can't reach its home. */
interface WorkerReachText {
  checkAgain: string
  checking: string
  tried: string
}

const workerReach: WorkerReachText = {
  checkAgain: 'Check again',
  checking: 'Checking…',
  tried: 'What it tried',
}

/**
 * A removed worker taking itself off its computer, as the window found it out. `name` is the worker, `workspace` its workspace. The
 * lines to run there are the kit's own, the same in every language.
 */
interface WorkerRemovedText {
  asking: (name: string) => string
  gone: (name: string) => string
  goneLine: string
  /** Gone but for the sandbox's rule. */
  ruleStays: (name: string) => string
  ruleLine: string
  stays: (name: string) => string
  staysLine: string
  thenRule: string
  later: (name: string, workspace: string) => string
  elsewhere: (name: string) => string
  elsewhereLine: string
  off: (name: string) => string
  offLine: (workspace: string) => string
  unknown: (name: string) => string
  unknownLine: string
  dismiss: string
}

const workerRemoved: WorkerRemovedText = {
  asking: (name) => `Taking ${name} off its computer…`,
  gone: (name) => `${name} is off its computer`,
  goneLine: 'Its agents stay signed in there.',
  ruleStays: (name) => `${name} is off its computer, but for its sandbox rule`,
  ruleLine: 'Only an administrator can take away the AppArmor rule its setup added. Run this there:',
  stays: (name) => `Some of ${name} stays on its computer`,
  staysLine: 'Run this there, as the worker’s own login:',
  thenRule: 'Then, as an administrator:',
  later: (name, workspace) => `${name} takes itself off its computer once it next reaches ${workspace}`,
  elsewhere: (name) => `${name}’s computer is set up as another worker now`,
  elsewhereLine: 'So nothing there was touched.',
  off: (name) => `Couldn’t reach ${name} over SSH to see it go`,
  offLine: (workspace) => `It takes itself off once it next reaches ${workspace}. To do it now, run this there:`,
  unknown: (name) => `Couldn’t tell whether ${name} is off its computer`,
  unknownLine: 'To make sure, run this there:',
  dismiss: 'Dismiss',
}

export const workerWords = { addWorker, workerUpdate, workerReach, workerRemoved }
