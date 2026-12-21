import type { AgentModels, BoardSnapshot, BoardTask, PlanUsage, ProjectSummary, ThreadItem, ThreadSnapshot } from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import {
  agents,
  card,
  connectionList,
  coordinatorSnapshot,
  efforts,
  fakeClient,
  githubConnection,
  home,
  items,
  repositories,
  snapshot,
  usageAccount,
} from '../../tests/fixtures'
import { ago, type Child, childrenAt, RUN, titleOf, USAGE } from './run.ts'
import { lab } from './state.ts'

/*
 * What the lab's fake runtime says to the window: one project, althar, whose
 * board holds the lead's task and every task it started, as the board has
 * them today (each its own card, "Started by Rust rewrite"); the lead's
 * conversation; each task's own; and the plans' usage, as the moment has it.
 */

export const ALTHAR = 'p_althar'

const kids = () => childrenAt(lab.get().moment).filter((one) => one.helper !== true)

const THURSDAY = (() => {
  const at = new Date()
  at.setDate(at.getDate() + ((4 - at.getDay() + 7) % 7 || 7))
  at.setHours(9, 0, 0, 0)
  return at.toISOString()
})()

const leadOf = (one: Child) => one.moved?.to ?? one.lead

const phaseOf = (one: Child): BoardTask['phase'] =>
  one.standing === 'landed'
    ? 'settled'
    : one.standing === 'ready' || one.standing === 'landing' || one.standing === 'conflict'
      ? 'ready'
      : one.standing === 'waiting'
        ? 'planned'
        : one.standing === 'failed'
          ? 'stopped'
          : 'running'

const childCard = (one: Child): BoardTask => {
  const lead = leadOf(one)
  return {
    ...card({
      taskId: `t_${one.slug}`,
      threadId: `th_${one.slug}`,
      title: one.title,
      slug: one.slug,
      phase: phaseOf(one),
      kind: 'change',
      branch: `rust/${one.slug}`,
      plan:
        one.standing === 'waiting'
          ? {
              id: `pln_${one.slug}`,
              steps: [{ key: 'implement', agentId: lead.agent, model: lead.model, skipped: false }],
              startsAt: null,
              reason: null,
              end: null,
            }
          : null,
      change: null,
      step: one.standing === 'waiting' ? null : 'implement',
      lead: lead.agent,
      leadModel: lead.model,
      leadEffort: lead.effort,
      startedAt: one.started === null ? null : ago(one.started),
      waits: one.standing === 'held' ? { agentId: 'claude-code', until: THURSDAY } : null,
    }),
    startedBy: { taskId: RUN.taskId, slug: RUN.slug, title: RUN.title, threadId: RUN.threadId },
    ...(one.standing === 'failed' ? { stopped: { by: 'althar' as const, at: ago(one.report.ago) } } : {}),
    ...(one.standing === 'conflict' ? { handedBack: one.report.text } : {}),
    ...(one.standing === 'waiting'
      ? {
          waitsFor: one.waitsFor.map((slug) => ({
            taskId: `t_${slug}`,
            slug,
            title: titleOf(slug),
            threadId: `th_${slug}`,
            stands: 'working' as const,
          })),
        }
      : {}),
    state: one.standing === 'landed' ? 'done' : 'active',
    createdAt: ago(one.started ?? 600),
    settledAt: one.standing === 'landed' ? ago(one.report.ago) : null,
    changed: one.add > 0 ? { files: Math.round(one.add / 180), add: one.add, del: one.del } : null,
    here: [],
  }
}

const parentCard = (): BoardTask => ({
  ...card({
    taskId: RUN.taskId,
    threadId: RUN.threadId,
    title: RUN.title,
    slug: RUN.slug,
    phase: 'running',
    kind: 'change',
    branch: RUN.branch,
    plan: null,
    change: null,
    step: 'implement',
    lead: lead().agent,
    leadModel: lead().model,
    leadEffort: lead().effort,
    startedAt: ago(620),
  }),
  state: 'active',
  createdAt: ago(620),
  settledAt: null,
  changed: { files: 240, add: 31200, del: 0 },
  here: [],
})

/** The lead: on GPT-6.2 Sol while Claude's week is out, as the project's setting moves it. */
const lead = () => (lab.get().moment === 'out' ? { agent: 'codex', model: 'gpt-6.2-sol', effort: 'high' } : RUN.lead)

const project: ProjectSummary = {
  id: ALTHAR,
  name: 'althar',
  slug: 'althar',
  ink: 'clay',
  lastWorkAt: ago(1),
  repository: '/Users/balazs/Code/althar',
  repositories: ['althar'],
  worktrees: '/Users/balazs/Charrette/althar',
  tasks: 18,
  running: 9,
  yours: 2,
  working: 9,
  usageLimit: 'move',
  rotateAccounts: false,
  onlyAccounts: null,
}

let cursor = 3
const board = (): BoardSnapshot => {
  cursor += 1
  return { cursor, tasks: [parentCard(), ...kids().map(childCard)], calls: [], settledTotal: 812 }
}

const said = (who: 'you' | 'lead', text: string, minutes: number, agentId = 'claude-code'): ThreadItem =>
  ({ ...(who === 'you' ? items.you(text) : items.says(text, agentId)), createdAt: ago(minutes) }) as ThreadItem

const passedOn = (from: string, text: string, minutes: number): ThreadItem =>
  ({
    ...items.notice(
      { title: `${from}: ${text}`, description: `${from}, from the person: ${text}`, role: 'relayed', source: 'runtime' },
      null,
    ),
    createdAt: ago(minutes),
  }) as ThreadItem

const althar = (text: string, minutes: number): ThreadItem =>
  ({ ...items.notice({ title: text, source: 'runtime' }, null), createdAt: ago(minutes) }) as ThreadItem

const PLAN = `Here’s the split. Everything lands on **rust-rewrite**; I merge each task into it in order and keep it building, and it goes to main as one pull request at the end.

- **Wave 1, the base.** The engine here in my worktree, with three helpers: layout, text and events change the same files, so they land together and I commit them. Beside it, on workers: Kit primitives, Kit chrome, and the runtime’s store.
- **Wave 2, once its base lands.** The rest of the kit (thread, composer, board, outputs), the window’s shell and channels, the runtime’s records, the workers’ gRPC and the accessibility tree.
- **Wave 3.** The runtime’s agents and git, settings, packaging and a bench.

Seventeen tasks over six workers and this Mac, Opus at xhigh where it’s the runtime’s core, Sonnet for the ports that follow a pattern, GPT-6.2 Sol on Codex for three, to spread the usage.`

const leadItems = (): ReadonlyArray<ThreadItem> => {
  const moment = lab.get().moment
  const start = [
    said(
      'you',
      'Rewrite the app in Rust, on one native engine instead of Electron. Split it so the tasks don’t step on each other, and let me watch and step in.',
      640,
    ),
    said('lead', PLAN, 630),
    said('you', 'Go.', 625),
    althar('Started 17 tasks: 6 at once, 11 once what they wait for lands.', 620),
  ]
  const under = [
    passedOn('Kit: chrome and tabs', 'Tabs, title bar parts and menus ported; screenshots match within 1 px.', 144),
    passedOn('Kit: primitives', '41 components ported; 212 tests pass on Linux and macOS.', 99),
    passedOn('Runtime wave 1: the store', 'The store reads and writes the same SQLite file; all 64 migrations replay.', 74),
    said(
      'lead',
      'Kit primitives, Kit chrome and the store are on **rust-rewrite**, and it builds on both. Their waits are over, so Kit thread, composer, board and outputs, the shell, the channels, records, gRPC and the accessibility tree are under way.',
      70,
    ),
    passedOn('Workers: gRPC handshake', 'The build ran out of memory on build-5 linking tonic. 4 commits pushed.', 31),
    passedOn('Kit: outputs and diffs', 'Outputs and the diff viewer ported; checks pass. Ready to land.', 25),
    passedOn('Window: shell and title bar', 'On Linux, draw the title bar ourselves or use the desktop’s?', 18),
    passedOn('Kit: thread', 'Thread ported: 38 item kinds draw as before; checks pass. Ready to land.', 9),
    said(
      'lead',
      'Three things for you:\n\n1. **Window: shell** asks whether the window draws its own title bar on Linux too. I’d say yes: the tabs live in it.\n2. **Workers: gRPC** ran out of memory linking on build-5 (8 GB). I’d move it to build-2 (32 GB) and carry on.\n3. **Kit: thread** and **Kit: outputs** are ready. I’d land thread first, since composer and bench build on it.\n\nAt this pace Claude’s week runs out about 15:40, before wave 3 starts.',
      8,
    ),
  ]
  const out = [
    ...under,
    said('you', 'Own title bar. Move gRPC to build-2. Land both.', 230),
    passedOn('Runtime wave 2: records and moves', 'Records and moves in; all 14 modules pass their old tests.', 134),
    passedOn('Kit: board', 'Board ported with its list motion; checks pass. Ready to land.', 40),
    passedOn('Window: channels to the runtime', 'All 58 channels typed and generated; checks pass.', 15),
    althar(
      'Claude’s week ran out at 15:38; it comes back Thursday at 09:00. Each task on Claude committed and pushed its work, and stopped.',
      2,
    ),
    althar('This conversation moved to GPT-6.2 Sol on Codex until Thursday, as the project says.', 2),
    said(
      'lead',
      'Claude’s week is out until Thursday 09:00. Where it stands:\n\n- **Held, work pushed:** 4 tasks on Claude, and my three helpers. Nothing was lost.\n- **Carrying on, on Codex:** gRPC, which was there already, and Runtime agents and Bench, which Althar moved to GPT-6.2 Sol.\n- **Ready to land:** Kit board and Window channels.\n\nCodex is at 47% of its week. I can move the held ones there too, the shell and composer first, or let them wait for Thursday.',
      1,
      'codex',
    ),
  ]
  const landing = [
    ...out.slice(0, -1),
    said('you', 'Let them wait for Thursday. Keep landing what’s ready.', 2600),
    althar('Claude’s week is back. 4 tasks and 3 helpers carried on where they stopped.', 1740),
    althar('This conversation moved back to Claude Opus 5.5.', 1740),
    said(
      'lead',
      '12 tasks and the engine are on **rust-rewrite**; it builds, and its pull request to main, #1702, is open as a draft.\n\n- **Next to land, in order:** Runtime git, then Kit settings, then Packaging once its checks finish.\n- **Kit: composer** conflicts with Kit thread in `kit/src/thread/composer.rs`. I asked it to merge rust-rewrite in and resolve.\n- **Two tests fail on rust-rewrite**, both focus order in the accessibility tree; Bench is measuring memory.',
      12,
    ),
  ]
  return [...start, ...(moment === 'under' ? under : moment === 'out' ? out : landing)]
}

const childItems = (one: Child): ReadonlyArray<ThreadItem> => [
  {
    ...items.notice({ title: `Rust rewrite, from the person: ${one.title}.`, description: null, role: 'relayed', source: 'runtime' }, null),
    createdAt: ago((one.started ?? 0) + 1),
  } as ThreadItem,
  ...one.said.map((line) =>
    line.from === 'task'
      ? said('lead', line.text, line.ago, leadOf(one).agent)
      : line.from === 'you'
        ? said('you', line.text, line.ago)
        : line.from === 'lead'
          ? passedOn('Rust rewrite', line.text, line.ago)
          : althar(line.text, line.ago),
  ),
]

const working = (one: { standing: string }) => one.standing === 'working'

const threadOf = (threadId: string): ThreadSnapshot => {
  const base = snapshot()
  if (threadId.startsWith('thc_')) return snapshot({ threadId, project: { id: ALTHAR, name: 'althar' }, items: [] })
  if (threadId === RUN.threadId) {
    const moment = lab.get().moment
    const l = lead()
    return snapshot({
      threadId,
      project: { id: ALTHAR, name: 'althar' },
      task: {
        ...base.task,
        id: RUN.taskId,
        title: RUN.title,
        slug: RUN.slug,
        branch: RUN.branch,
        worktree: '/Users/balazs/Charrette/althar/rust-rewrite/althar',
        phase: 'running',
        startedAt: ago(640),
        commits: moment === 'landing' ? 212 : moment === 'out' ? 96 : 61,
      },
      session: {
        ...base.session!,
        agentId: l.agent,
        agentName: l.agent === 'codex' ? 'Codex' : 'Claude Code',
        model: l.model,
        effort: l.effort,
        models: [l.model],
        held: false,
        turnRunning: moment !== 'out',
        turnStartedAt: moment !== 'out' ? ago(1) : null,
        turnEndedAt: moment !== 'out' ? null : ago(1),
      },
      items: [...leadItems()],
      started: kids().map((one) => ({ taskId: `t_${one.slug}`, slug: one.slug, title: one.title, threadId: `th_${one.slug}` })),
    })
  }
  const one = kids().find((each) => `th_${each.slug}` === threadId) ?? kids()[0]!
  const l = leadOf(one)
  return snapshot({
    threadId,
    project: { id: ALTHAR, name: 'althar' },
    task: {
      ...base.task,
      id: `t_${one.slug}`,
      title: one.title,
      slug: one.slug,
      branch: `rust/${one.slug}`,
      worktree: `/Users/balazs/Charrette/althar/${one.slug}/althar`,
      phase: phaseOf(one),
      startedAt: one.started === null ? null : ago(one.started),
      commits: one.commits,
      toward: RUN.branch,
    } as ThreadSnapshot['task'],
    session: {
      ...base.session!,
      agentId: l.agent,
      agentName: l.agent === 'codex' ? 'Codex' : 'Claude Code',
      model: l.model,
      effort: l.effort,
      models: [l.model],
      held: false,
      turnRunning: working(one),
      turnStartedAt: working(one) ? ago(2) : null,
      turnEndedAt: working(one) ? null : ago(one.report.ago),
    },
    items: [...childItems(one)],
  })
}

const offering = (levels: ReturnType<typeof efforts>) => (model: { id: string; name: string; description: string | null }) => ({
  ...model,
  efforts: levels,
  effort: 'high',
})

const MODELS: ReadonlyArray<AgentModels> = [
  {
    agentId: 'claude-code',
    models: [
      { id: 'opus', name: 'Claude Opus 5.5', description: null },
      { id: 'sonnet', name: 'Claude Sonnet 5.5', description: null },
      { id: 'fable', name: 'Claude Fable 5.2', description: null },
      { id: 'haiku', name: 'Claude Haiku 5.5', description: null },
    ].map(offering([...efforts('Low', 'Medium', 'High'), { id: 'xhigh', name: 'Extra high' }])),
    model: 'opus',
    effort: 'high',
    defaults: [],
    blocked: [],
    probing: false,
    images: true,
  },
  {
    agentId: 'codex',
    models: [{ id: 'gpt-6.2-sol', name: 'GPT-6.2 Sol', description: null }].map(
      offering([...efforts('Low', 'Medium', 'High'), { id: 'xhigh', name: 'Extra high' }]),
    ),
    model: 'gpt-6.2-sol',
    effort: 'high',
    defaults: [],
    blocked: [],
    probing: false,
    images: false,
  },
]

const usage = (): PlanUsage => {
  const now = USAGE[lab.get().moment]
  return {
    accounts: [
      usageAccount({
        agentId: 'claude-code',
        agentName: 'Claude Code',
        accountId: 'acc_claude',
        accountName: 'balazs',
        plan: 'max',
        observedAt: ago(1),
        windows: [
          { kind: 'five_hour', label: null, usedPercent: now.claude.fiveHour, resetsAt: ago(-140) },
          { kind: 'weekly', label: null, usedPercent: now.claude.week, resetsAt: THURSDAY },
        ],
      }),
      usageAccount({
        agentId: 'codex',
        agentName: 'Codex',
        accountId: 'acc_codex',
        accountName: 'balazs',
        plan: 'pro',
        observedAt: ago(1),
        windows: [{ kind: 'weekly', label: null, usedPercent: now.codex.week, resetsAt: ago(-5 * 24 * 60) }],
      }),
    ],
  } as PlanUsage
}

export const makeClient = (): Client =>
  fakeClient({
    status: async () =>
      ({
        apiVersion: 0,
        appVersion: '0.0.0',
        agents: agents.filter((one) => one.id !== 'opencode').map((one) => ({ ...one, signIn: 'signed_in' as const })),
      }) as never,
    listProjects: async () => ({ cursor: 3, projects: [project] }),
    openProject: async () => project,
    getHome: async () => home({ looked: ago(180), since: ago(180), projects: [project] }),
    getBoard: async () => board(),
    getCoordinator: async ({ projectId }: { projectId: string }) =>
      coordinatorSnapshot({
        threadId: `thc_${projectId}`,
        project: { id: projectId, name: 'althar' },
        host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
      }),
    getThread: async ({ threadId }: { threadId: string }) => threadOf(threadId),
    getModels: async () => MODELS,
    getPlanUsage: async () => usage(),
    getRepositories: async () => repositories.slice(0, 1).map((one) => ({ ...one, name: 'althar', path: '/Users/balazs/Code/althar' })),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
  }).client

/** The tabs the window keeps at every load: althar's. */
export const TABS = { open: [ALTHAR], places: {}, rooms: { [ALTHAR]: 'both' } }
