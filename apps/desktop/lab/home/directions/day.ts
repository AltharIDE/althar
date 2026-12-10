import { ALTHAR, FIELD, MERIDIAN, MIN, NOW } from '../world'

/*
 * G–J draw the whole day, so they know more of it than the home reads today: every task of today, settled ones too,
 * each step with its agent and when, and what each project settled before today. Times are minutes before now (a
 * negative one is ahead). Made up, as the rest of the lab's world is, and kept beside what world.ts says.
 */

export type Agent = 'claude-code' | 'codex'

export interface Step {
  readonly name: string
  /** Minutes before now it started, and ended (none: it runs). */
  readonly from: number
  readonly to?: number
  readonly agent: Agent
}

export interface DayTask {
  /** Its task's id, as the home's runs have it. */
  readonly id: string
  readonly threadId: string
  readonly project: string
  readonly title: string
  /** running: an agent is at it; waiting: on the person's call; ready: to merge; merged: today. */
  readonly state: 'running' | 'waiting' | 'ready' | 'merged'
  readonly start: number
  /** When it merged. */
  readonly end?: number
  readonly number?: number
  readonly steps: ReadonlyArray<Step>
  /** On the worker, not this Mac. */
  readonly where?: string
  /** What happened to it since the person looked, a few words, for its line. */
  readonly news?: string
}

/** When the person last looked: three hours ago, as the home's `looked` says. */
export const LOOKED = 180

const task = (slug: string, project: string, title: string, rest: Omit<DayTask, 'id' | 'threadId' | 'project' | 'title'>): DayTask => ({
  id: `t_${slug}`,
  threadId: `th_${slug}`,
  project,
  title,
  ...rest,
})

export const DAY: ReadonlyArray<DayTask> = [
  task('worker-connects', ALTHAR, 'The home updates a worker as it connects', {
    state: 'merged',
    start: 720,
    end: 590,
    number: 1489,
    steps: [
      { name: 'Implement', from: 720, to: 650, agent: 'claude-code' },
      { name: 'Review', from: 650, to: 605, agent: 'codex' },
    ],
  }),
  task('host-bump', ALTHAR, 'Bump the host to 0.4.0 with its release notes', {
    state: 'merged',
    start: 640,
    end: 520,
    number: 1496,
    steps: [
      { name: 'Implement', from: 640, to: 575, agent: 'claude-code' },
      { name: 'Review', from: 575, to: 535, agent: 'codex' },
    ],
  }),
  task('load-popover', ALTHAR, 'The load popover shows workers at a glance', {
    state: 'ready',
    start: 430,
    number: 1497,
    steps: [
      { name: 'Plan', from: 430, to: 410, agent: 'claude-code' },
      { name: 'Implement', from: 410, to: 120, agent: 'claude-code' },
      { name: 'Review', from: 120, to: 52, agent: 'codex' },
      { name: 'Publish', from: 52, to: 38, agent: 'claude-code' },
    ],
    news: 'Review passed; #1497 opened',
  }),
  task('worker-fetches', ALTHAR, 'A worker fetches, reviews and pushes a task’s code', {
    state: 'running',
    start: 340,
    where: 'studio',
    steps: [
      { name: 'Implement', from: 340, to: 95, agent: 'claude-code' },
      { name: 'Review', from: 70, agent: 'codex' },
    ],
    news: 'Implemented; in review',
  }),
  task('compaction-tokens', ALTHAR, 'Every compaction line says its token counts', {
    state: 'running',
    start: 250,
    steps: [
      { name: 'Implement', from: 250, to: 160, agent: 'claude-code' },
      { name: 'Implement', from: 160, agent: 'codex' },
    ],
    news: 'Moved to Codex at Claude Code’s limit',
  }),
  task('window-chrome', ALTHAR, 'Prototype: window chrome, coordinator bar, settings', {
    state: 'running',
    start: 145,
    steps: [{ name: 'Prototype', from: 145, agent: 'claude-code' }],
  }),
  task('webhook-secret', MERIDIAN, 'Webhook signatures use the new secret', {
    state: 'merged',
    start: 700,
    end: 470,
    number: 212,
    steps: [
      { name: 'Implement', from: 700, to: 540, agent: 'claude-code' },
      { name: 'Review', from: 540, to: 490, agent: 'codex' },
    ],
  }),
  task('refund-limiter', MERIDIAN, 'Refunds go through the rate limiter', {
    state: 'running',
    start: 380,
    steps: [
      { name: 'Implement', from: 380, to: 150, agent: 'claude-code' },
      { name: 'Review', from: 150, to: 130, agent: 'codex' },
      { name: 'Fix', from: 130, agent: 'claude-code' },
    ],
    news: 'Review found 2 things',
  }),
  task('sdk-release', MERIDIAN, 'Release the SDK 2.3', {
    state: 'waiting',
    start: 190,
    steps: [
      { name: 'Changelog', from: 190, to: 100, agent: 'claude-code' },
      { name: 'Build', from: 100, to: 9, agent: 'claude-code' },
    ],
    news: 'Asks to run npm publish',
  }),
]

/** What's due ahead, on a project's line: an automation's run, a task that starts once another merges. */
export const AHEAD = [
  { id: 'nightly', project: ALTHAR, at: -36, what: 'Nightly dependency check', kind: 'automation' as const },
  { id: 'notes', project: ALTHAR, at: null, what: 'Release notes for 0.11', after: 't_load-popover', kind: 'after' as const },
]

/** What each project settled before today, newest first: the faint stars of G's sky. */
export const EARLIER: Readonly<Record<string, ReadonlyArray<{ title: string; days: number }>>> = {
  [ALTHAR]: [
    { title: 'Threads keep their place when you come back', days: 1 },
    { title: 'The dock shows plan usage', days: 1 },
    { title: 'A lab’s port frees itself when it stops', days: 2 },
    { title: 'Search finds a task by its branch', days: 3 },
    { title: 'Windows: the title bar’s buttons', days: 4 },
    { title: 'What’s new shows the release notes', days: 5 },
    { title: 'The CLI signs in with a code', days: 6 },
  ],
  [MERIDIAN]: [
    { title: 'Invoices in the customer’s currency', days: 1 },
    { title: 'Webhooks retry with backoff', days: 3 },
    { title: 'Refund receipts by email', days: 5 },
  ],
  [FIELD]: [
    { title: 'A page for each tag', days: 3 },
    { title: 'An RSS feed of the notes', days: 4 },
    { title: 'The site in dark', days: 8 },
    { title: 'Images load as they scroll in', days: 11 },
  ],
}

/** A time of today, as the person's clock says it: 20:07. */
export const clockOf = (minutesAgo: number) =>
  new Date(NOW - minutesAgo * MIN).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false })

/** How long, in words: 2 h 14 min. */
export const spanOf = (minutes: number) => {
  const m = Math.max(1, Math.round(minutes))
  return m < 60 ? `${m} min` : m % 60 === 0 ? `${m / 60} h` : `${Math.floor(m / 60)} h ${m % 60} min`
}

export const modelOf = (agent: Agent) => (agent === 'codex' ? 'GPT-6.2 Sol' : 'Opus 5.5')
