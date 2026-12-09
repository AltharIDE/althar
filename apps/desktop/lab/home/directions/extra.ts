import { ALTHAR, FIELD, MERIDIAN, NOW, MIN } from '../world'

/*
 * What D–F show beyond what the home reads today, made up as the rest is: each running task's step and agent, what
 * is due later today, what is ready to start, what runs on this Mac and the room it has.
 */

/** A running task's step, its agent and how hard this Mac works for it, by its task's id. */
export const WORK: Readonly<
  Record<string, { step: string; agent: 'claude-code' | 'codex'; model: string; since: number; cpu: number; mem: string; where?: string }>
> = {
  't_window-chrome': { step: 'Implementing', agent: 'claude-code', model: 'Opus 5.5', since: 25, cpu: 34, mem: '1.2 GB' },
  't_worker-fetches': { step: 'Reviewing', agent: 'codex', model: 'GPT-6.2 Sol', since: 70, cpu: 12, mem: '640 MB', where: 'studio' },
  't_compaction-tokens': { step: 'Implementing', agent: 'codex', model: 'GPT-6.2 Sol', since: 40, cpu: 21, mem: '880 MB' },
  't_refund-limiter': { step: 'Fixing what review found', agent: 'claude-code', model: 'Opus 5.5', since: 55, cpu: 18, mem: '760 MB' },
}

const clock = (minutes: number) =>
  new Date(NOW + minutes * MIN).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false })

/** What's due later today: an automation's run, a task that waits for another to merge, a hold that ends. */
export const LATER = [
  { id: 'l1', at: clock(36), icon: 'automation' as const, project: ALTHAR, what: 'Nightly dependency check', detail: 'Automation' },
  {
    id: 'l2',
    at: clock(65),
    icon: 'clock' as const,
    project: MERIDIAN,
    what: 'Refunds go through the rate limiter',
    detail: 'Back on Claude Code once its limit resets',
  },
  {
    id: 'l3',
    at: '',
    icon: 'branch' as const,
    project: ALTHAR,
    what: 'Release notes for 0.11',
    detail: 'Starts once the load popover merges',
  },
]

/** Ready to start, across projects: issues assigned to the person, a plan they held, a task kept for later. */
export const NEXT = [
  {
    id: 'n1',
    project: ALTHAR,
    key: 'DEV-512',
    what: 'The sidebar flickers as the window resizes',
    from: 'Assigned to you on Linear, in althar',
  },
  { id: 'n2', project: MERIDIAN, key: '#88', what: 'Webhooks retry forever on a 410', from: 'Assigned to you on GitHub, in meridian' },
  { id: 'n3', project: ALTHAR, key: null, what: 'Prototype: the mobile app’s Needs you', from: 'A plan you held yesterday, in althar' },
  { id: 'n4', project: FIELD, key: null, what: 'Move the notes site to Astro 6', from: 'Kept for later on Saturday, in field-notes' },
]

/** What runs on this Mac that someone started: dev servers, Storybook, labs. */
export const RUNS = [
  {
    id: 'r1',
    name: 'Chrome and settings lab',
    address: 'localhost:6196',
    project: ALTHAR,
    by: 'Prototype: window chrome, coordinator bar, settings',
    since: '2 h',
  },
  {
    id: 'r2',
    name: 'Home lab',
    address: 'localhost:6197',
    project: ALTHAR,
    by: 'Prototype: Althar’s home, six directions',
    since: '40 min',
  },
  { id: 'r3', name: 'Storybook', address: 'localhost:6006', project: MERIDIAN, by: 'You', since: '3 d' },
]

/** This Mac's disk, in GB, and what of it Althar can give back. */
export const ROOM = {
  size: 926,
  free: 55,
  parts: [
    { id: 'worktrees', what: 'Worktrees of 31 settled tasks', detail: 'Their branches stay', gb: 12 },
    { id: 'caches', what: 'Agents’ caches', detail: 'bun, Playwright and Electron download again as needed', gb: 6.2 },
    { id: 'logs', what: 'Logs and crash reports older than a month', detail: null, gb: 0.4 },
  ],
}

export const MACHINE = { name: 'This Mac', model: 'MacBook Pro', chip: 'Apple M3 Max', memory: '64 GB' }
