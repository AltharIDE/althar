import type { BoardSnapshot, BoardTask, ProjectSummary, TaskFinding, ThreadItem, ThreadSnapshot } from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import {
  card,
  change,
  connectionList,
  coordinatorSnapshot,
  fakeClient,
  githubConnection,
  home,
  items,
  repositories,
  snapshot,
} from '../../tests/fixtures'
import { changedFiles, fileDiff, TOTAL } from './change.ts'
import { CONVERSATION, SOURCES } from './record.ts'
import { P } from './story.ts'

/*
 * What the lab's fake runtime says to the window: althar, its board, and the
 * task under review, "Watch pull request checks once per host", done, its
 * pull request open with its checks passed, its conversation, its two review
 * findings fixed, and each file's diff from the lab's made-up change.
 */

export const ALTHAR = 'p_althar'
export const TASK = 't_watch_checks'
export const THREAD = 'th_watch_checks'
const SLUG = 'watch-checks-once-per-host'

const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()

const OTHERS: ReadonlyArray<{ slug: string; title: string; ago: number }> = [
  { slug: 'ssh-workers-sleep', title: 'SSH workers come back after sleep', ago: 70 },
  { slug: 'review-findings', title: 'A review’s findings readable at a glance', ago: 40 },
]

const pullRequest = change({
  number: 1612,
  title: 'Watch pull request checks once per host',
  url: 'https://github.com/charrette/althar/pull/1612',
  repository: 'charrette/althar',
  draft: false,
  additions: TOTAL.add,
  deletions: TOTAL.del,
  changedFiles: TOTAL.files,
  head: '9c41e0a',
  checks: {
    outcome: 'passed',
    passed: 6,
    failed: 0,
    running: 0,
    total: 6,
    failing: [],
    list: ['lint', 'typecheck', 'unit (runtime)', 'unit (connectors)', 'unit (desktop)', 'CodeQL'].map((name) => ({
      name,
      state: 'passed' as const,
      summary: null,
    })),
  },
})

const taskCard = (slug: string, title: string, minutes: number, mine: boolean): BoardTask => ({
  ...card({
    taskId: mine ? TASK : `t_${slug}`,
    threadId: mine ? THREAD : `th_${slug}`,
    title,
    slug,
    phase: mine ? 'ready' : 'running',
    kind: 'change',
    branch: `althar/${slug}`,
    plan: null,
    change: mine ? pullRequest : null,
    step: mine ? null : 'implement',
    lead: 'claude-code',
    startedAt: ago(minutes),
  }),
  state: 'active',
  createdAt: ago(minutes),
  settledAt: null,
  changed: null,
  here: [],
})

const project: ProjectSummary = {
  id: ALTHAR,
  name: 'althar',
  slug: 'althar',
  ink: 'clay',
  lastWorkAt: ago(2),
  repository: '/Users/you/Code/althar',
  repositories: ['althar'],
  worktrees: '/Users/you/Charrette/althar',
  tasks: 3,
  running: 2,
  yours: 1,
  working: 2,
  usageLimit: 'move',
  rotateAccounts: false,
  onlyAccounts: null,
}

let cursor = 3
const board = (): BoardSnapshot => {
  cursor += 1
  return {
    cursor,
    tasks: [
      taskCard(SLUG, 'Watch pull request checks once per host', 26 * 60, true),
      ...OTHERS.map((one) => taskCard(one.slug, one.title, one.ago, false)),
    ],
    calls: [],
    settledTotal: 777,
  }
}

const said = (who: 'you' | 'lead', text: string, minutes: number): ThreadItem =>
  ({ ...(who === 'you' ? items.you(text) : items.says(text, 'claude-code')), createdAt: ago(minutes) }) as ThreadItem

const thread = (threadId: string): ThreadSnapshot => {
  const base = snapshot()
  return snapshot({
    threadId,
    project: { id: ALTHAR, name: 'althar' },
    task: {
      ...base.task,
      id: TASK,
      title: 'Watch pull request checks once per host',
      slug: SLUG,
      branch: `althar/${SLUG}`,
      worktree: `/Users/you/Charrette/althar/${SLUG}`,
      baseRef: 'origin/main',
      phase: 'ready',
      startedAt: ago(26 * 60),
      changes: [pullRequest],
      files: [...changedFiles],
      commits: 7,
    } as ThreadSnapshot['task'],
    session: { ...base.session!, model: 'opus', effort: 'high', turnRunning: false, turnEndedAt: ago(3 * 60) },
    items: CONVERSATION.map((one) => said(one.who, one.text, one.ago)),
  })
}

const finding = (id: string, title: string, claim: string, path: string, line: number, commit: string): TaskFinding => ({
  id,
  review: 'review-1',
  round: 0,
  severity: 'major',
  title,
  claim,
  file: path,
  line,
  at: { path, line, changed: true, untouched: false },
  state: 'fixed',
  reason: null,
  commit,
})

export const makeClient = (): Client =>
  fakeClient({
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
    getThread: async ({ threadId }: { threadId: string }) => thread(threadId),
    getFileDiff: async ({ path }: { path: string }) => fileDiff(path),
    getTaskFindings: async () => ({
      review: 'review-1',
      findings: [
        finding('f1', 'A re-run that fails the same way wakes the lead twice', SOURCES.twice!.quote, P.watcher, 48, '9c41e0a'),
        finding('f2', 'Each round reads every link on the connection', SOURCES.scan!.quote, P.migration, 5, '3b07d12'),
      ],
    }),
    getRepositories: async () => repositories.slice(0, 1).map((one) => ({ ...one, name: 'althar', path: '/Users/you/Code/althar' })),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
  } as Partial<Client>).client

/** The tabs the window keeps at every load: althar's. */
export const TABS = { open: [ALTHAR], places: {}, rooms: { [ALTHAR]: 'both' } }
