/* How the agents and the computer stand: the load meter and the plan gauge. */

import { formats } from '../../../formats'

const { number, plural, list } = formats('en-GB')

/** How this computer's agents stand under load, as the meter, the slider and a held task say it. */
const load = {
  /** Until when fewer may work: “until memory frees up”. */
  freesUp: (why: 'memory' | 'cpu') => (why === 'memory' ? 'until memory frees up' : 'until the CPU frees up'),
  /** Fewer for now, and until when: “1 at a time until memory frees up”. */
  fewer: (atOnce: number, why: 'memory' | 'cpu') =>
    why === 'memory' ? `${number(atOnce)} at a time until memory frees up` : `${number(atOnce)} at a time until the CPU frees up`,
  /** A task held back by it: “Held back until memory frees up”. */
  heldBack: (why: 'memory' | 'cpu') => (why === 'memory' ? 'Held back until memory frees up' : 'Held back until the CPU frees up'),
}

/** What the load meter opens to. The computer's title is the device's word. */
interface LoadPeekText {
  cpu: string
  memory: string
  /** Swap, under memory, where the computer has any. */
  swap: string
  percent: (percent: number) => string
  memoryFigure: (used: string, total: string) => string
  /** Althar's work's part, under a bar. */
  work: (percent: number) => string
  agents: string
  /** How many are at work, of the number. */
  agentsFigure: (busy: number, configured: number) => string
  /** Tasks waiting for an agent. */
  waiting: (n: number) => string
  /** Of those at work, the ones on the home's workers rather than here. */
  onWorkers: (n: number) => string
  running: string
  /** Over what runs here, where the workspace's workers are listed above it. */
  runningOn: (machine: string) => string
  workers: string
  /** Where a worker stands, at its row's end. */
  workerState: Record<'working' | 'free' | 'unready' | 'full' | 'offline' | 'updating', string>
  /** A worker's agents at work, of how many it takes at once. */
  workerAgents: (running: number, atOnce: number) => string
  /** Offline, and since when. */
  workerAway: (since: string) => string
  /** An update waits to start: in place of Free, else after where it stands. */
  workerUpdateNext: string
  /** Where it stands, then that an update waits. */
  workerStandingThen: (standing: string, next: string) => string
  /** Its CPU and memory, as figures in its row. */
  workerCpu: (percent: number) => string
  workerMemory: (percent: number) => string
  /** The names alone, beside the small meters. */
  workerCpuShort: string
  workerMemoryShort: string
  processes: (n: number) => string
  otherApps: string
  nothingRuns: string
  /** The ends of the trace. */
  ago: string
  now: string
  show: string
  showNote: string
}

const loadPeek: LoadPeekText = {
  cpu: 'CPU',
  memory: 'Memory',
  swap: 'Swap',
  percent: (p) => `${number(p)}%`,
  memoryFigure: (used, total) => `${used} of ${total}`,
  work: (p) => `Althar’s work ${number(p)}%`,
  agents: 'Agents',
  agentsFigure: (busy, configured) => `${number(busy)} of ${number(configured)}`,
  waiting: (n) => plural(n, { one: '1 task waiting', other: `${number(n)} tasks waiting` }),
  onWorkers: (n) => plural(n, { one: '1 more on a worker', other: `${number(n)} more on workers` }),
  running: 'Running',
  runningOn: (machine) => `Running on ${machine}`,
  workers: 'Workers',
  workerState: { working: 'At work', free: 'Free', unready: 'Not ready', full: 'Full', offline: 'Offline', updating: 'Updating' },
  workerAgents: (running, atOnce) => `${number(running)} of ${number(atOnce)}`,
  workerAway: (since) => `Offline ${since}`,
  workerUpdateNext: 'Update next',
  workerStandingThen: (standing, next) => `${standing} · ${next}`,
  workerCpu: (p) => `CPU ${number(p)}%`,
  workerMemory: (p) => `Mem ${number(p)}%`,
  workerCpuShort: 'CPU',
  workerMemoryShort: 'Mem',
  processes: (n) => plural(n, { one: '1 process', other: `${number(n)} processes` }),
  otherApps: 'Other apps',
  nothingRuns: 'Nothing running',
  ago: '2 min ago',
  now: 'now',
  show: 'Show in the bar',
  showNote: 'Settings brings it back.',
}

/** The load meter in the bar, beside its peek's words. */
interface LoadMeterText {
  /** The meters' own short names. */
  cpuShort: string
  memoryShort: string
  /** The meter's name, with its numbers. */
  label: (cpu: number, memory: number) => string
  /** The peek's name, by the computer's: This Mac’s load. */
  peek: (machine: string) => string
}

const loadMeter: LoadMeterText = {
  cpuShort: 'CPU',
  memoryShort: 'MEM',
  label: (cpu, memory) => `CPU ${number(cpu)}%, MEM ${number(memory)}%`,
  peek: (machine) => `${machine}’s load`,
}

/** What the plan gauge opens to. */
interface PlanPeekText {
  heading: string
  level: {
    nothing: string
    plenty: string
    down: (agent: string) => string
    nearly: (agent: string) => string
    out: (agent: string) => string
    /** Every agent read is stopped: no work can start on any. */
    stopped: (agent: string) => string
    /** No agent has a figure, and one can run: its windows have reset since they were read. */
    unread: (agent: string) => string
  }
  /** An agent's figure: 62% left, Out. */
  left: (percent: number) => string
  out: string
  /** A window's figure: 62%, Out. */
  share: (percent: number) => string
  shareOut: string
  until: (at: string) => string
  /** Hover on the bar's tick: how far through its window now is. */
  through: (percent: number) => string
  /** The button beside an agent a sign-in stops. */
  signIn: string
  /** An account whose sign-in has gone, at the head of its card. */
  signedOut: string
  /** The button on that card. */
  accountSignIn: string
  /** An agent opened that nothing was read of. */
  nothingRead: string
  /** One opened that a sign-in stops: its numbers went with the sign-in. */
  signInToRead: string
  /** Beside an account, among others, that nothing reads the usage of. */
  noUsage: string
  /** The foot's button, to show the agents nothing reads the usage of, and to hide them. */
  showUnmetered: (count: number) => string
  hideUnmetered: string
  /** The agents with no reading, by name. */
  /** "Copilot, Junie and Vibe". */
  list: (names: readonly string[]) => string
  /** What a window that has reset says, in a row: when, and that it wasn't checked since. */
  parts: (parts: ReadonlyArray<string>) => string
}

const planPeek: PlanPeekText = {
  heading: 'Plan usage',
  level: {
    nothing: 'Nothing read yet',
    plenty: 'Plenty left',
    down: (agent) => `${agent} is running down`,
    nearly: (agent) => `${agent} is nearly out`,
    out: (agent) => `${agent} is out`,
    stopped: (agent) => `${agent} can’t start work`,
    unread: (agent) => `${agent} reset since last check`,
  },
  left: (n) => `${number(n)}% left`,
  out: 'Out',
  share: (n) => `${number(n)}%`,
  shareOut: 'Out',
  until: (at) => `until ${at}`,
  through: (n) => `${number(n)}% of the way through`,
  signIn: 'Sign in again',
  signedOut: 'Signed out',
  accountSignIn: 'Sign in',
  nothingRead: 'No usage read yet.',
  signInToRead: 'Sign in again to see its usage.',
  noUsage: 'No usage',
  showUnmetered: (count) => `Show ${number(count)} without usage`,
  hideUnmetered: 'Hide those without usage',
  list: (names) => list(names),
  parts: (parts) => list(parts, 'unit'),
}

/** The plan gauge in the bar, beside its peek's words. */
interface PlanGaugeText {
  short: string
  /** The gauge's name, with the figure that counts. */
  label: (agent: string, percent: number, until: string | null) => string
  /** The gauge's name with no figure: the heading, then how the plans stand. */
  level: (heading: string, level: string) => string
}

const planGauge: PlanGaugeText = {
  short: 'PLAN',
  label: (agent, n, until) =>
    until === null ? `Plan usage: ${agent} has ${number(n)}% left` : `Plan usage: ${agent} has ${number(n)}% left, until ${until}`,
  level: (heading, level) => `${heading}: ${level}`,
}

export { load, loadPeek, loadMeter, planPeek, planGauge }
