/* Where a plan runs (features/project/runsOn.ts). */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

const memoryOf = (mib: number) => (mib >= 1024 ? `${Math.round(mib / 1024)} GB` : `${mib} MB`)

/** Why a worker can't take a task, as far as its row says it (contracts’ WorkerUnfit). */
type Unfit =
  | { readonly kind: 'gone' | 'busy' | 'full' | 'lead' | 'unchecked' | 'sandbox' | 'git' }
  | { readonly kind: 'agent' | 'signedOut'; readonly agentId: string }
  | { readonly kind: 'agentStarts'; readonly agentId: string; readonly problem?: string }
  | { readonly kind: 'disk'; readonly freeMib: number }
  | { readonly kind: 'repositories'; readonly count: number; readonly limit: number }
  | { readonly kind: 'fetch'; readonly repository: string }

/** A worker’s load, as its row says it. */
interface Load {
  readonly running: number
  readonly atOnce: number
}

/** Where a plan runs, as its card offers it (features/project/runsOn.ts). */
const runsOn = {
  any: 'Any free worker',
  noneFree: 'None free',
  gone: 'Not connected',
  /** With room for this task: how busy it is against its number, where it runs any, and what it has free. */
  free: (worker: { readonly capacity?: { readonly freeMemoryMib: number } | undefined; readonly load?: Load | undefined }) =>
    [
      ...(worker.load === undefined || worker.load.running === 0
        ? []
        : [`${number(worker.load.running)} of ${number(worker.load.atOnce)} at work`]),
      worker.capacity === undefined ? 'Free' : `${memoryOf(worker.capacity.freeMemoryMib)} free`,
    ].join(' · '),
  /** With no room now (at its number, or an older release's one task), it can still be picked: the task waits for it in Up next. */
  queues: (worker: { readonly load?: Load | undefined }) =>
    worker.load === undefined
      ? 'At work · this waits for it'
      : `${number(worker.load.running)} of ${number(worker.load.atOnce)} at work · this waits for it`,
  /** A worker's state, as Settings › Computers says it: At work, Full; and what it lacks for this task. */
  unfit: (unfit: Unfit, agentName: (id: string) => string): string | undefined => {
    switch (unfit.kind) {
      case 'gone':
        return runsOn.gone
      case 'busy':
        return 'At work'
      case 'full':
        return 'Full'
      case 'lead':
        return undefined
      case 'agent':
        return `No ${agentName(unfit.agentId)}`
      case 'signedOut':
        return `${agentName(unfit.agentId)} signed out`
      case 'unchecked':
        return 'Not checked yet'
      case 'agentStarts':
        return unfit.problem === undefined ? `${agentName(unfit.agentId)} isn’t ready` : `${agentName(unfit.agentId)} couldn’t start`
      case 'sandbox':
        return 'Sandbox can’t start'
      case 'disk':
        return `Only ${(unfit.freeMib / 1024).toFixed(1)} GB free`
      case 'git':
        return 'No git'
      case 'repositories':
        return unfit.count === 0
          ? 'No repository'
          : plural(unfit.limit, { one: 'One repository', other: `Up to ${number(unfit.limit)} repositories` })
      case 'fetch':
        return `Can’t fetch ${unfit.repository}`
    }
  },
  note: (home: string) => `The setup and lead run on the worker, the review on ${home}.`,
  /** The workspace, until the window has read which it is: a remote window mustn't say This Mac meanwhile. */
  workspace: 'This workspace',
  workspaceSaid: 'this workspace',
  useHome: 'Use this workspace',
  /** Before the workspace has said which workers this computer has: never read here, the read on its way or failed. */
  reading: 'Reading this workspace’s workers…',
  unread: 'Couldn’t read this workspace’s workers. Trying again.',
  /** As last read, not yet confirmed by the workspace since this view showed: none taken until it is. */
  checking: 'Checking…',
  unconfirmed: 'Can’t check it now',
}

export { runsOn }
