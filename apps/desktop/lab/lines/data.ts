import type { AgentStatus, BoardTask, CoordinatorSnapshot, ProjectSummary, ThreadItem, ThreadSnapshot } from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import {
  agents as fixtureAgents,
  card,
  change,
  connectionList,
  coordinatorSnapshot,
  fakeClient,
  githubConnection,
  home,
  items,
  models,
  repositories,
  snapshot,
} from '../../tests/fixtures'
import { lab, type LabState, type Moment, type Place } from './state'

/*
 * What the lab's fake runtime says. Kestrel, a payments API, on a busy
 * afternoon: its coordinator seeing pull requests in and a release out, and
 * one task's lead at work through a lost connection, failed checks and a
 * conflict. Every system line is worded as the runtime words it today
 * (runtime/src/connections/errands/errandNotes.ts, workflow/runs/recovery.ts,
 * workflow/conflicts/changeConflicts.ts); the project round them is made up.
 *
 * The last stretch of each thread comes a step at a time (`Step`), so the
 * lab can stop in the middle of it, play it, or end it badly.
 */

export const PROJECT = 'p_kestrel'
export const COORDINATOR = 'thc_kestrel'
export const TASK_THREAD = 'th_refunds'
export const TASK = 't_refunds'
const LEAD = 'claude-code'

const opened = Date.now()
export const minutesAgo = (minutes: number) => new Date(opened - minutes * 60_000).toISOString()

/** Everything the threads shown hold, by its item: what a line is grouped and said by (story.ts). */
const known = new Map<string, ThreadItem>()
export const itemOf = (id: string) => known.get(id)

const at = <T extends ThreadItem>(item: T, minutes: number, id: string): T => {
  const placed = { ...item, id, sequence: Math.round((10_000 - minutes) * 1000), createdAt: minutesAgo(minutes) }
  known.set(id, placed)
  return placed
}
let nth = 0
const id = (name: string) => `i_${name}_${++nth}`

const PULLS: Readonly<Record<number, string>> = {
  1565: 'Refunds retry when the bank times out',
  1566: 'Refunds go through the rate limiter',
  1571: 'Receipts name the bank',
  1572: 'Webhooks keep their order',
  1574: 'Refund retries',
}
/** When each went in: its card, which stays where it was asked, doesn't say. */
const IN: Readonly<Record<number, number>> = { 1565: 74, 1566: 49, 1571: 6.5, 1572: 2 }
export const mergedAt = (number: number) => opened - (IN[number] ?? 0) * 60_000
const pull = (number: number) => `https://github.com/kestrel/api/pull/${number}`
const link = (number: number) => ({ label: `#${number}`, url: pull(number) })

const you = (text: string, ago: number) => at(items.you(text), ago, id('you'))
const says = (text: string, ago: number) => at(items.says(text, LEAD), ago, id('says'))
const did = (
  toolKind: 'read' | 'edit' | 'execute' | 'search',
  title: string,
  ago: number,
  status: 'completed' | 'in_progress' = 'completed',
  name = id('tool'),
) =>
  at(
    items.tool(
      {
        title,
        toolKind,
        status,
        command: toolKind === 'execute' ? title : null,
        locations: toolKind === 'read' || toolKind === 'edit' ? [{ path: title }] : [],
      },
      LEAD,
    ),
    ago,
    name,
  )
type Notice = Extract<ThreadItem, { kind: 'notice' }>['content']
/** A line of Althar's own. */
const line = (title: string, ago: number, more: Partial<Notice> = {}, name = id('line')) =>
  at(items.notice({ title, description: null, source: 'runtime', ...more }, null), ago, name)

const kept = (number: number, ago: number, then = '') =>
  line(`Kept your errand: merge #${number} once its turn to merge comes and its checks pass${then}`, ago, { links: [link(number)] })
const queued = (number: number, head: string, ago: number) =>
  line(
    `PR #${number} is in main’s merge queue at ${head}: GitHub merges it once the queue’s checks pass, and it is done once a read shows it.`,
    ago,
    { links: [link(number)] },
  )
const bound = (number: number, ago: number) => line(`Its task’s pull request is #${number}`, ago, { links: [link(number)] })
type Row = Extract<ThreadItem, { kind: 'merge_line' }>['content']['rows'][number]
const merging = (rows: ReadonlyArray<readonly [number, Row['state'], string?]>, ago: number, name: string) =>
  at(
    items.mergeLine({
      key: 'github:kestrel/api main',
      rows: rows.map(([number, state, reason]) => ({
        number,
        title: PULLS[number] ?? '',
        url: pull(number),
        state,
        ...(reason === undefined ? {} : { reason }),
      })),
    }),
    ago,
    name,
  )
const compaction = (
  status: 'in_progress' | 'completed' | 'failed',
  ago: number,
  name: string,
  more: { span?: string; error?: string } = {},
) =>
  line(
    status === 'completed' ? 'Context compacted' : 'Compacting context',
    ago,
    {
      role: 'compacted',
      description: more.span ?? null,
      compaction: {
        status,
        ...(more.error === undefined ? {} : { error: more.error }),
        ...(status === 'completed'
          ? {
              summary:
                'Seeing two pull requests in for 0.13, one after the other. 0.12.0 is out, with #1565 and #1566 in it. Reviews go five rounds.',
            }
          : {}),
      },
    },
    name,
  )
const lost = (attempt: number, wait: string, ago: number, name: string) =>
  line(
    'Lost the connection to Anthropic.',
    ago,
    {
      description: `Reconnecting to Claude, attempt ${attempt} of 10. Connection error: no HTTP response. Next attempt in ${wait}.`,
    },
    name,
  )
const SSL = 'Error during compaction: API Error: Unable to connect to API: SSL certificate hostname mismatch'
const checks = (number: number, failing: ReadonlyArray<string>, passed: number, ago: number) =>
  at(
    items.arrival({
      kind: 'checks',
      from: null,
      where: `PR #${number}`,
      url: pull(number),
      text: null,
      passed,
      failed: failing.length,
      failing: [...failing],
      logs: failing.map((name) => ({
        name,
        url: `${pull(number)}/checks`,
        log:
          name === 'types'
            ? "src/refunds.ts(41,18): error TS2345: Argument of type 'string | null'\nis not assignable to parameter of type 'number'."
            : 'FAIL  tests/refunds.e2e.ts > gives up after three tries\nAssertionError: expected 4 to be 3',
        missing: null,
      })),
    }),
    ago,
    id('checks'),
  )
const shipped = (count: number, number: number, ago: number) =>
  line(`Shipped · Refund retries, ${count} commits to PR #${number}.`, ago, {
    step: { kind: 'shipped', name: `Refund retries, ${count} commits`, branch: `PR #${number}`, toward: null, by: 'person' },
  })
const rounds = (ago: number) =>
  at(
    items.setting({
      changeId: 'change_rounds',
      project: 'kestrel',
      moves: [{ key: 'rounds', label: 'Review rounds', before: '3', after: '5', changes: ['Review rounds: 3 → 5'] }],
    }),
    ago,
    id('setting'),
  )

/** One step of a thread's last stretch: what comes, an item again where it changed, and whether the agent is mid-turn after it. */
interface Step {
  readonly put: ReadonlyArray<ThreadItem>
  readonly running?: boolean
}
interface Thread {
  /** What was there before. */
  readonly past: ReadonlyArray<ThreadItem>
  readonly steps: ReadonlyArray<Step>
  /** Which of its steps shows it happening. */
  readonly live: number
  /** How it ends instead where something doesn't recover: from which step it parts, and its own steps. */
  readonly stuck: { readonly from: number; readonly steps: ReadonlyArray<Step> }
}

/* ---- The coordinator's chat ------------------------------------------- */

const CARD = 'i_card_013'
const CHAT_COMPACTION = 'i_compaction_chat'
const chat: Thread = {
  past: [
    you('What’s left before 0.12?', 186),
    did('search', 'the pull requests open on kestrel/api', 185.6),
    says(
      'Two pull requests. **#1565** retries refunds when the bank times out, and it’s approved. **#1566** puts refunds through the rate limiter, and its review is nearly done.',
      185,
    ),
    you('Merge them both once they’re green, then tag 0.12.0. And let reviews go five rounds from now on.', 96),
    did('read', 'the checks on #1565 and #1566', 95.6),
    did('read', 'main’s merge queue', 95.4),
    kept(1565, 95.3),
    kept(1566, 95.2, ', then tag v0.12.0'),
    rounds(95),
    says('Both go in once their checks pass, #1565 first. I tag v0.12.0 once #1566 is in, and reviews go five rounds from here.', 94.5),
    queued(1565, '4dcbd5e3427b', 88),
    bound(1566, 79),
    merging([[1565, 'merged']], 74, 'i_card_1565'),
    compaction('completed', 72, 'i_compaction_past', { span: '412k to 38k' }),
    queued(1566, '9c1be70d22af', 61),
    merging([[1566, 'merged']], 49, 'i_card_1566'),
    line('Pushed tag v0.12.0 to origin.', 48),
    line('Approved the v0.12.0 release run', 41),
    line('Published the v0.12.0 release', 33, {
      links: [{ label: 'v0.12.0', url: 'https://github.com/kestrel/api/releases/tag/v0.12.0' }],
    }),
    says('0.12.0 is out, with both in it. Nothing else was waiting on it.', 32.5),
    you('Good. Put #1571 and #1572 in as well, for 0.13.', 14),
    did('read', 'the checks on #1571 and #1572', 13.8),
    did('read', 'main’s merge queue', 13.65),
    kept(1571, 13.6),
    kept(1572, 13.5),
    says('They go in one after the other, #1571 first. Its checks have passed, #1572’s are nearly through.', 13),
  ],
  steps: [
    { put: [] },
    {
      put: [
        merging(
          [
            [1571, 'queued'],
            [1572, 'waiting'],
          ],
          12.8,
          CARD,
        ),
        queued(1571, 'e07c1fa4b9d2', 12),
      ],
    },
    { put: [compaction('in_progress', 10, CHAT_COMPACTION)] },
    { put: [compaction('completed', 9, CHAT_COMPACTION, { span: '388k to 41k' })] },
    {
      put: [
        merging(
          [
            [1571, 'merged'],
            [1572, 'checks'],
          ],
          12.8,
          CARD,
        ),
        queued(1572, '71d0c2be88a3', 6),
      ],
    },
    {
      put: [
        merging(
          [
            [1571, 'merged'],
            [1572, 'merging'],
          ],
          12.8,
          CARD,
        ),
      ],
    },
    {
      put: [
        merging(
          [
            [1571, 'merged'],
            [1572, 'merged'],
          ],
          12.8,
          CARD,
        ),
      ],
    },
    { put: [says('Both are in. They go out with 0.13.', 1)] },
  ],
  live: 4,
  stuck: {
    from: 4,
    steps: [
      {
        put: [
          merging(
            [
              [1571, 'merged'],
              [1572, 'sent_back', '2 checks failed in the queue, and its task is settled, so no lead is on it.'],
            ],
            12.8,
            CARD,
          ),
          line('PR #1572 came back from main’s merge queue: 2 checks failed. Its task is settled, so no lead is on it.', 2, {
            severity: 'warning',
            links: [link(1572)],
            logs: [
              {
                name: 'webhooks e2e',
                url: `${pull(1572)}/checks`,
                log: 'FAIL  tests/webhooks.e2e.ts > keeps the order across two workers\nAssertionError: expected [2, 1] to equal [1, 2]',
                missing: null,
              },
              { name: 'types', url: `${pull(1572)}/checks`, log: "src/webhooks.ts(88,9): error TS2322: Type 'undefined'", missing: null },
            ] as never,
          }),
        ],
      },
    ],
  },
}

/* ---- The task's thread ------------------------------------------------ */

const LOST = 'i_lost'
const COMPACTING = 'i_compaction_task'
const TEST = 'i_tool_test'
const task: Thread = {
  past: [
    you('Refunds fail for good when the bank times out. Retry them, and stop after three.', 150),
    says('I’ll add the retry where refunds are sent, wait as long as the bank asks, and cover the cap with a test.', 149.5),
    did('read', 'src/refunds.ts', 149),
    did('read', 'src/bank/client.ts', 148),
    did('edit', 'src/refunds.ts', 141),
    did('edit', 'tests/refunds.test.ts', 136),
    did('execute', 'bun test tests/refunds.test.ts', 131),
    says(
      'Refunds retry when the bank times out, three times at most, and wait as long as the bank asks between tries. After the third, the refund is marked failed, as before.',
      129,
    ),
    shipped(3, 1574, 124),
    checks(1574, ['refunds e2e', 'types'], 12, 118),
    line('2 checks failed on PR #1574: refunds e2e, types. The lead is fixing them.', 117.8, { links: [link(1574)] }),
    did('read', 'tests/refunds.e2e.ts', 117),
    did('edit', 'src/refunds.ts', 114),
    did('execute', 'bun run check', 111),
    says('Both were mine: the first try counted as a retry, so it stopped after four. It counts from the first now.', 108),
    line('The lead fixed the checks, and pushed the fix to PR #1574.', 107.6, { links: [link(1574)] }),
    checks(1574, [], 14, 101),
    line('PR #1574 conflicts with main, in src/refunds.ts and 2 more files. The lead is resolving it.', 98, { links: [link(1574)] }),
    did('execute', 'git merge origin/main', 97.5),
    did('edit', 'src/refunds.ts', 95),
    did('execute', 'bun run check', 93),
    says('Main had moved refunds behind the rate limiter. A retry goes through it too now, so three tries count as three calls.', 90),
    line('The lead resolved the conflict with main, and pushed it to PR #1574.', 89.6, { links: [link(1574)] }),
    checks(1574, [], 14, 82),
    you('One more thing. Support wants to see why a refund was given up on.', 17),
    says('I’ll keep the bank’s last answer with the refund, and show it on the refund’s page.', 16.5),
    did('read', 'src/refunds/page.tsx', 16),
    did('edit', 'src/refunds.ts', 14),
    did('edit', 'src/refunds/page.tsx', 11),
  ],
  steps: [
    { put: [did('execute', 'bun test tests/refunds.test.ts', 8, 'in_progress', TEST)], running: true },
    { put: [did('execute', 'bun test tests/refunds.test.ts', 8, 'completed', TEST), lost(1, '1s', 6, LOST)], running: true },
    { put: [lost(3, '8s', 6, LOST)], running: true },
    { put: [compaction('failed', 5, COMPACTING, { error: SSL })], running: true },
    { put: [line('The connection is back.', 4)], running: true },
    { put: [did('edit', 'tests/refundPage.test.tsx', 3, 'completed')], running: true },
    { put: [did('execute', 'bun run check', 2.6, 'in_progress', 'i_tool_check')], running: true },
    {
      put: [
        did('execute', 'bun run check', 2.6, 'completed', 'i_tool_check'),
        says(
          'A refund that was given up on now says why on its page: the bank’s last answer, in its own words, and when each try was made.',
          2,
        ),
      ],
    },
    { put: [shipped(2, 1574, 1.8)] },
    { put: [checks(1574, [], 14, 1.4), kept(1574, 1.3)] },
    { put: [queued(1574, '4dcbd5e3427b', 1.2)] },
    {
      put: [at(items.arrival({ kind: 'merged', from: null, where: 'PR #1574', url: pull(1574), text: null }), 0.5, 'i_merged_task')],
    },
  ],
  live: 3,
  stuck: {
    from: 3,
    steps: [
      {
        put: [
          lost(10, '4m', 6, LOST),
          line('Couldn’t reach Anthropic after 10 attempts. The work waits where it was.', 2, { severity: 'warning' }),
        ],
        running: false,
      },
    ],
  },
}

/* ---- Where each is ---------------------------------------------------- */

const THREADS: Readonly<Record<Place, Thread>> = { chat, task }

/** The steps a moment goes through. */
const stepsOf = (place: Place, moment: Moment): ReadonlyArray<Step> => {
  const thread = THREADS[place]
  return moment === 'stuck' ? [...thread.steps.slice(0, thread.stuck.from + 1), ...thread.stuck.steps] : thread.steps
}
export const lastOf = (place: Place, moment: Moment) => stepsOf(place, moment).length - 1
/** The step a moment opens on. */
export const openingOf = (place: Place, moment: Moment) => (moment === 'live' ? THREADS[place].live : lastOf(place, moment))

const shown = (s: LabState, place: Place) => {
  const steps = stepsOf(place, s.moment)
  const upTo = steps.slice(0, Math.min(s.at, steps.length - 1) + 1)
  const all = new Map(THREADS[place].past.map((item) => [item.id, item]))
  // A step puts an item again where it changed: it stays where it stood.
  for (const item of upTo.flatMap((step) => step.put)) all.set(item.id, item)
  for (const item of all.values()) known.set(item.id, item)
  return { items: [...all.values()], running: upTo.at(-1)?.running === true }
}

/* ---- The snapshots the app reads -------------------------------------- */

let cursor = 3
const agents: ReadonlyArray<AgentStatus> = fixtureAgents
  .filter((one) => one.id !== 'opencode')
  .map((one) => ({ ...one, signIn: 'signed_in' as const }))
const MODEL = 'opus'

const threadOf = (s: LabState): ThreadSnapshot => {
  const base = snapshot()
  const { items: all, running } = shown(s, 'task')
  return snapshot({
    threadId: TASK_THREAD,
    cursor: ++cursor,
    conversationVersion: cursor,
    project: { id: PROJECT, name: 'kestrel' },
    task: {
      ...base.task,
      id: TASK,
      title: 'Retry a refund when the bank times out',
      slug: 'refund-retries',
      branch: 'althar/refund-retries',
      worktree: '/Users/you/Althar/kestrel/refund-retries',
      phase: running ? 'running' : 'ready',
      steps: [{ key: 'implement', agentId: LEAD, model: MODEL, effort: 'high', skipped: false }],
      step: running ? 'implement' : null,
      lead: { agentId: LEAD, model: MODEL, account: null },
      startedAt: minutesAgo(151),
      commits: 5,
    } as ThreadSnapshot['task'],
    session: {
      ...(base.session as NonNullable<ThreadSnapshot['session']>),
      turnRunning: running,
      turnStartedAt: running ? minutesAgo(16.6) : null,
      turnEndedAt: running ? null : minutesAgo(2),
    },
    items: all,
  })
}

const coordinator = (s: LabState): CoordinatorSnapshot =>
  coordinatorSnapshot({
    threadId: COORDINATOR,
    cursor: ++cursor,
    view: { ...coordinatorSnapshot().view, version: cursor },
    project: { id: PROJECT, name: 'kestrel' },
    suggested: { agentId: LEAD, agentName: 'Claude Code', model: MODEL, effort: 'high', available: true },
    host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
    items: shown(s, 'chat').items,
  })

const onBoard = (s: LabState): ReadonlyArray<BoardTask> => {
  const { running } = shown(s, 'task')
  const base = {
    plan: null,
    kind: 'change',
    lead: LEAD,
    leadModel: MODEL,
    leadEffort: 'high',
    state: 'active',
    settledAt: null,
    changed: null,
    here: [],
  }
  return [
    {
      ...card({ taskId: TASK, threadId: TASK_THREAD, title: 'Retry a refund when the bank times out', slug: 'refund-retries' }),
      ...base,
      phase: running ? 'running' : 'ready',
      step: running ? 'implement' : null,
      branch: 'althar/refund-retries',
      startedAt: minutesAgo(151),
      createdAt: minutesAgo(152),
      change: change({ number: 1574, title: PULLS[1574] ?? '', url: pull(1574), draft: false }),
    } as never,
  ]
}

const project: ProjectSummary = {
  id: PROJECT,
  name: 'kestrel',
  slug: 'kestrel',
  ink: 'teal',
  lastWorkAt: minutesAgo(1),
  repository: '/Users/you/Code/kestrel',
  repositories: ['kestrel'],
  worktrees: '/Users/you/Althar/kestrel',
  tasks: 1,
  running: 0,
  yours: 0,
  working: 0,
  usageLimit: 'move',
  rotateAccounts: false,
  onlyAccounts: null,
  coordinatorThreadId: COORDINATOR,
}

export const makeClient = (): Client =>
  fakeClient({
    status: async () => ({ apiVersion: 1, appVersion: '0.0.0', agents }),
    getModels: async () => models,
    listProjects: async () => ({ cursor: 3, projects: [project] }),
    openProject: async () => project,
    getHome: async () => home({ looked: minutesAgo(180), since: minutesAgo(180), projects: [project] }),
    getBoard: async () => ({ cursor: ++cursor, tasks: onBoard(lab.get()) as Array<BoardTask>, calls: [], settledTotal: 12 }),
    getCoordinator: async () => coordinator(lab.get()),
    getThread: async () => threadOf(lab.get()),
    getRepositories: async () =>
      repositories.slice(0, 1).map((one) => ({ ...one, id: 'r_kestrel', name: 'kestrel', path: '/Users/you/Code/kestrel' })),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
    listCanvases: async () => [],
  }).client

/** The tabs the window keeps at every load. */
export const TABS = { open: [PROJECT], places: {}, rooms: {} }
