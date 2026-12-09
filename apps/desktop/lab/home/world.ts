import type { BoardTask, HomeCall, HomeEvent, HomeTask, ProjectSummary, ThreadItem } from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import type { HomesHost, HomeState } from '../../src/homes/homes'
import {
  card,
  change,
  coordinatorSnapshot,
  fakeClient,
  githubConnection,
  connectionList,
  home,
  items,
  snapshot,
} from '../../tests/fixtures'
import { chatClient, coordinatorItems } from './directions/chats/engine'
import { lab } from './state'

/*
 * What the lab's fake runtime says to the window: three projects (althar busy, meridian with a release waiting on
 * the person, field-notes quiet for days), what the loop did since the person last looked, and, for A–C, the chats on
 * This Mac that belong to no project (directions/chats). With Q on the bar, nothing waits: the home at rest.
 */

export const ALTHAR = 'p_althar'
export const MERIDIAN = 'p_meridian'
export const FIELD = 'p_field'

export const NOW = Date.now()
export const MIN = 60_000
export const ago = (minutes: number) => new Date(NOW - minutes * MIN).toISOString()
export const ahead = (minutes: number) => new Date(NOW + minutes * MIN).toISOString()

const project = (id: string, name: string, ink: string, minutes: number | null, extra: Partial<ProjectSummary> = {}): ProjectSummary =>
  ({
    id,
    name,
    slug: name,
    ink,
    lastWorkAt: minutes === null ? null : ago(minutes),
    repository: `/Users/balazs/Projects/${name}`,
    repositories: [name],
    worktrees: `/Users/balazs/Charrette/${name}`,
    tasks: 0,
    running: 0,
    yours: 0,
    working: 0,
    usageLimit: 'move',
    rotateAccounts: false,
    onlyAccounts: null,
    coordinatorThreadId: `thc_${id}`,
    ...extra,
  }) as ProjectSummary

export const PROJECTS = [
  project(ALTHAR, 'althar', 'teal', 2, { repositories: ['althar', 'althar-mobile', 'althar-cloud', 'althar-brand'] }),
  project(MERIDIAN, 'meridian', 'clay', 14),
  project(FIELD, 'field-notes', 'moss', 3 * 1440 + 200),
]

type Shape = {
  slug: string
  title: string
  project: string
  phase: BoardTask['phase']
  ago: number
  step?: string
  lead?: string
  extra?: Partial<HomeTask>
}

/** Every task the home reads: what's at work, and what waits on the person. */
const TASKS: ReadonlyArray<Shape> = [
  { slug: 'window-chrome', title: 'Prototype: window chrome, coordinator bar, settings', project: ALTHAR, phase: 'running', ago: 25 },
  {
    slug: 'worker-fetches',
    title: 'A worker fetches, reviews and pushes a task’s code',
    project: ALTHAR,
    phase: 'running',
    ago: 70,
    step: 'review',
    lead: 'codex',
  },
  { slug: 'compaction-tokens', title: 'Every compaction line says its token counts', project: ALTHAR, phase: 'running', ago: 40 },
  { slug: 'refund-limiter', title: 'Refunds go through the rate limiter', project: MERIDIAN, phase: 'running', ago: 55 },
  {
    slug: 'load-popover',
    title: 'The load popover shows workers at a glance',
    project: ALTHAR,
    phase: 'ready',
    ago: 90,
    extra: {
      change: change({
        number: 1497,
        title: 'The load popover shows workers at a glance',
        url: 'https://github.com/charrette/althar/pull/1497',
        repository: 'charrette/althar',
        draft: false,
        additions: 412,
        deletions: 96,
        changedFiles: 9,
        head: 'f4c21a9',
        checks: {
          outcome: 'passed',
          passed: 7,
          failed: 0,
          running: 0,
          total: 7,
          failing: [],
          list: [],
        },
      }),
    },
  },
  {
    slug: 'sdk-release',
    title: 'Release the SDK 2.3',
    project: MERIDIAN,
    phase: 'waiting',
    ago: 14,
  },
]

const taskOf = (shape: Shape): HomeTask => ({
  ...card({
    taskId: `t_${shape.slug}`,
    threadId: `th_${shape.slug}`,
    title: shape.title,
    slug: shape.slug,
    phase: shape.phase,
    kind: 'change',
    branch: `althar/${shape.slug}`,
    plan: null,
    change: null,
    step: (shape.step ?? 'implement') as never,
    lead: shape.lead ?? 'claude-code',
    startedAt: ago(shape.ago),
  }),
  state: 'open',
  createdAt: ago(shape.ago),
  settledAt: null,
  changed: null,
  here: [],
  projectId: shape.project,
  ...shape.extra,
})

const PUBLISH: HomeCall = {
  id: 'call_publish',
  kind: 'permission',
  title: 'Run npm publish',
  reason: 'Deploying or publishing always asks.',
  command: 'npm publish --access public',
  stuck: null,
  createdAt: ago(9),
  projectId: MERIDIAN,
  taskId: 't_sdk-release',
  threadId: 'th_sdk-release',
  taskTitle: 'Release the SDK 2.3',
  taskSlug: 'sdk-release',
} as HomeCall

const about = (slug: string) => {
  const one = TASKS.find((task) => task.slug === slug)!
  return { id: `t_${slug}`, threadId: `th_${slug}`, slug, title: one.title }
}
const result = (step: string, extra: Record<string, unknown> = {}) =>
  ({
    step,
    round: 0,
    summary: 'Done.',
    change: null,
    verdict: null,
    findings: [],
    built: null,
    evidence: [],
    unverified: null,
    agentId: null,
    ...extra,
  }) as never

/** What the loop did since the person last looked, three hours ago, newest first. */
export const EVENTS: ReadonlyArray<HomeEvent> = [
  {
    kind: 'step',
    id: 'ev1',
    at: ago(38),
    projectId: ALTHAR,
    task: about('load-popover'),
    result: result('publish', { change: { noun: 'pull request', prefix: '#', number: 1497 } }),
  },
  { kind: 'step', id: 'ev2', at: ago(52), projectId: ALTHAR, task: about('load-popover'), result: result('review', { verdict: 'pass' }) },
  { kind: 'answered', id: 'ev3', by: 'rules', at: ago(80), count: 14 },
  { kind: 'step', id: 'ev4', at: ago(95), projectId: ALTHAR, task: about('worker-fetches'), result: result('implement') },
  {
    kind: 'step',
    id: 'ev5',
    at: ago(130),
    projectId: MERIDIAN,
    task: about('refund-limiter'),
    result: result('review', { verdict: 'changes', findings: [{}, {}] }),
  },
  {
    kind: 'dealt',
    id: 'ev6',
    at: ago(160),
    projectId: ALTHAR,
    task: about('compaction-tokens'),
    about: 'limit',
    title: 'Moved to Codex at Claude Code’s limit',
    description: null,
  },
] as never

let cursor = 3
const homeOf = () => {
  cursor += 1
  const quiet = lab.get().quiet
  const tasks = TASKS.filter((one) => !quiet || one.phase === 'running').map(taskOf)
  return home({
    cursor,
    looked: ago(180),
    since: ago(180),
    projects: PROJECTS,
    tasks,
    calls: quiet ? [] : [PUBLISH],
    events: EVENTS,
  })
}

/** A task's thread, for a press on its line. */
const threadOf = (threadId: string) => {
  const shape = TASKS.find((one) => `th_${one.slug}` === threadId) ?? TASKS[0]!
  const base = snapshot()
  const name = PROJECTS.find((one) => one.id === shape.project)?.name ?? 'althar'
  return snapshot({
    threadId,
    project: { id: shape.project, name },
    task: { ...base.task, id: `t_${shape.slug}`, title: shape.title, slug: shape.slug, branch: `althar/${shape.slug}`, phase: shape.phase },
    items: [items.you(`${shape.title}.`), items.says('On it.')] as ThreadItem[],
  })
}

const idOf = (input: unknown): string =>
  typeof input === 'string' ? input : ((input as { projectId?: string } | null)?.projectId ?? ALTHAR)

const projectBoard = (projectId: string) => ({
  cursor: 4,
  tasks: TASKS.filter((one) => one.project === projectId).map(taskOf),
  calls: projectId === MERIDIAN && !lab.get().quiet ? [PUBLISH] : [],
  settledTotal: 0,
})

export const makeClient = (): Client => {
  const base = fakeClient({
    listProjects: async () => ({ cursor: 3, projects: PROJECTS }),
    openProject: async (input) => PROJECTS.find((one) => one.id === idOf(input)) ?? PROJECTS[0]!,
    getHome: async () => homeOf(),
    getBoard: async (input) => projectBoard(idOf(input)) as never,
    getCoordinator: async (input) => {
      const projectId = idOf(input)
      return coordinatorSnapshot({
        threadId: `thc_${projectId}`,
        project: { id: projectId, name: PROJECTS.find((one) => one.id === projectId)?.name ?? 'althar' },
        host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
        items: [...coordinatorItems(projectId)],
      })
    },
    getThread: async (input) => threadOf((input as { threadId: string }).threadId),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
    getModels: async () => MODELS as never,
  }).client
  // A–C's chats answer for their own threads; everything else is the fixtures'.
  return chatClient(base)
}

const levels = (...names: ReadonlyArray<string>) => names.map((name) => ({ id: name.toLowerCase().replace(' ', '-'), name }))
const offered = (efforts: ReadonlyArray<{ id: string; name: string }>) => (one: { id: string; name: string }) => ({
  ...one,
  description: null,
  efforts,
  effort: 'medium',
})
/** What the person's agents offer: Claude's and GPT's current models. */
const MODELS = [
  {
    agentId: 'claude-code',
    models: [
      { id: 'opus', name: 'Claude Opus 5.5' },
      { id: 'sonnet', name: 'Claude Sonnet 5.5' },
      { id: 'haiku', name: 'Claude Haiku 5.5' },
    ].map(offered(levels('Low', 'Medium', 'High', 'Max'))),
    model: 'opus',
    effort: 'medium',
    defaults: [],
    blocked: [],
    probing: false,
    images: true,
  },
  {
    agentId: 'codex',
    models: [{ id: 'gpt-6.2-sol', name: 'GPT-6.2 Sol' }].map(offered(levels('Low', 'Medium', 'High', 'Extra high'))),
    model: 'gpt-6.2-sol',
    effort: 'medium',
    defaults: [],
    blocked: [],
    probing: false,
    images: true,
  },
]

/** The tabs the window keeps at every load: althar's and meridian's, the home first. */
export const TABS = { open: [ALTHAR, MERIDIAN], places: {}, rooms: { [ALTHAR]: 'both', [MERIDIAN]: 'board' } }

/** The window's homes: this Mac, with a worker beside it, so the home leads the bar as This Mac. */
export const makeHomes = (): HomesHost => {
  const studio = { id: `remote_${'5'.repeat(32)}`, name: 'studio', homeId: `home_${'6'.repeat(32)}`, ssh: { target: 'studio' } }
  const state: HomeState = { current: { kind: 'local' }, connection: 'local' } as HomeState
  const off = () => () => undefined
  const nothing = async () => undefined
  return {
    state: async () => state,
    list: async () => [studio],
    overview: async () => ({ homes: [studio], windows: { [studio.homeId]: 'connected' as const }, projects: {}, opened: {} }),
    inspect: async () => Promise.reject(new Error('Not in the lab')),
    connect: nothing,
    save: nothing,
    open: nothing,
    openNew: nothing,
    rename: nothing,
    change: nothing,
    forget: nothing,
    restore: nothing,
    cancelCheck: nothing,
    reconnect: nothing,
    report: () => undefined,
    onState: off,
    onOverview: off,
    onOpen: off,
    onProject: off,
    onNewProject: off,
  } as unknown as HomesHost
}

/** Where the window keeps Althar's own tab's news (features/news/store.ts). */
export const NEWS = 'althar.news'
