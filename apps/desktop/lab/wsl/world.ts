import type { BoardTask, HomeTask, ProjectSummary, ThreadItem } from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import { card, coordinatorSnapshot, fakeClient, githubConnection, connectionList, home, items, snapshot } from '../../tests/fixtures'
import { lab } from './state'

/*
 * What the lab's fake runtime says to the window, on a PC with Windows: This PC's projects (storefront busy, docs-site
 * quiet), and, once a WSL distro is a home, that home's own (api and infra, whose code lives in Ubuntu). The homes
 * themselves, and WSL's distros, are the lab's homes host (directions/wslHomes.ts).
 */

export const STOREFRONT = 'p_storefront'
export const DOCS = 'p_docs'
export const API = 'p_api'
export const INFRA = 'p_infra'

export const NOW = Date.now()
export const MIN = 60_000
export const ago = (minutes: number) => new Date(NOW - minutes * MIN).toISOString()

const project = (
  id: string,
  name: string,
  ink: string,
  minutes: number | null,
  where: string,
  extra: Partial<ProjectSummary> = {},
): ProjectSummary =>
  ({
    id,
    name,
    slug: name,
    ink,
    lastWorkAt: minutes === null ? null : ago(minutes),
    repository: where,
    repositories: [name],
    worktrees: where,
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

/** This PC's own projects, their code on Windows. */
export const PC_PROJECTS = [
  project(STOREFRONT, 'storefront', 'clay', 6, 'C:\\Users\\maya\\code\\storefront'),
  project(DOCS, 'docs-site', 'moss', 2 * 1440, 'C:\\Users\\maya\\code\\docs-site'),
]
/** Ubuntu's, as a home of its own: its code in the distro, where its agents and git run. */
export const WSL_PROJECTS = [
  project(API, 'api', 'indigo', 12, '/home/maya/code/api'),
  project(INFRA, 'infra', 'teal', 3 * 60, '/home/maya/code/infra'),
]

type Shape = { slug: string; title: string; project: string; phase: BoardTask['phase']; ago: number; lead?: string }

const TASKS: ReadonlyArray<Shape> = [
  { slug: 'cart-badge', title: 'The cart badge counts bundles once', project: STOREFRONT, phase: 'running', ago: 18 },
  { slug: 'checkout-copy', title: 'Checkout says what a failed card means', project: STOREFRONT, phase: 'ready', ago: 70 },
  { slug: 'rate-limit', title: 'Rate-limit the search endpoint', project: API, phase: 'running', ago: 22, lead: 'codex' },
  { slug: 'pg-17', title: 'Move the dev database to Postgres 17', project: INFRA, phase: 'running', ago: 41 },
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
    step: 'implement' as never,
    lead: shape.lead ?? 'claude-code',
    startedAt: ago(shape.ago),
  }),
  state: 'open',
  createdAt: ago(shape.ago),
  settledAt: null,
  changed: null,
  here: [],
  projectId: shape.project,
})

/** D's: Ubuntu's projects on This PC's own home, their code reached across WSL's share and run through wsl.exe. */
const BRIDGED = WSL_PROJECTS.map((one) => ({
  ...one,
  repository: `\\\\wsl.localhost\\Ubuntu${(one.repository ?? '').replaceAll('/', '\\')}`,
  worktrees: `\\\\wsl.localhost\\Ubuntu${(one.worktrees ?? '').replaceAll('/', '\\')}`,
}))

/** The projects the window's home has: This PC's, or Ubuntu's where the window is on it; in D, both on This PC. */
export const projectsHere = (): ReadonlyArray<ProjectSummary> =>
  lab.get().onWsl ? WSL_PROJECTS : lab.get().pick === 'd' ? [...PC_PROJECTS, ...BRIDGED] : PC_PROJECTS

let cursor = 3
const homeOf = () => {
  cursor += 1
  const projects = projectsHere()
  const ids = new Set(projects.map((one) => one.id))
  return home({
    cursor,
    looked: ago(180),
    since: ago(180),
    projects: [...projects],
    tasks: TASKS.filter((one) => ids.has(one.project)).map(taskOf),
    calls: [],
    events: [],
  })
}

const threadOf = (threadId: string) => {
  const shape = TASKS.find((one) => `th_${one.slug}` === threadId) ?? TASKS[0]!
  const base = snapshot()
  const name = [...PC_PROJECTS, ...WSL_PROJECTS].find((one) => one.id === shape.project)?.name ?? 'storefront'
  return snapshot({
    threadId,
    project: { id: shape.project, name },
    task: { ...base.task, id: `t_${shape.slug}`, title: shape.title, slug: shape.slug, branch: `althar/${shape.slug}`, phase: shape.phase },
    items: [items.you(`${shape.title}.`), items.says('On it.')] as ThreadItem[],
  })
}

const idOf = (input: unknown): string =>
  typeof input === 'string' ? input : ((input as { projectId?: string } | null)?.projectId ?? projectsHere()[0]!.id)

const projectBoard = (projectId: string) => ({
  cursor: 4,
  tasks: TASKS.filter((one) => one.project === projectId).map(taskOf),
  calls: [],
  settledTotal: 0,
})

export const makeClient = (): Client =>
  fakeClient({
    listProjects: async () => ({ cursor: 3, projects: [...projectsHere()] }),
    openProject: async (input) => projectsHere().find((one) => one.id === idOf(input)) ?? projectsHere()[0]!,
    getHome: async () => homeOf(),
    getBoard: async (input) => projectBoard(idOf(input)) as never,
    getCoordinator: async (input) => {
      const projectId = idOf(input)
      return coordinatorSnapshot({
        threadId: `thc_${projectId}`,
        project: { id: projectId, name: projectsHere().find((one) => one.id === projectId)?.name ?? 'storefront' },
        host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
        items: [],
      })
    },
    getThread: async (input) => threadOf((input as { threadId: string }).threadId),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
  }).client

/** The tabs this window keeps at every load: storefront's, the home first. */
export const TABS = { open: [STOREFRONT], places: {}, rooms: { [STOREFRONT]: 'board' } }
/** Where the window keeps Althar's own tab's news (features/news/store.ts). */
export const NEWS = 'althar.news'
