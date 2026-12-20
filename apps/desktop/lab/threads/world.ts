import type { BoardSnapshot, BoardTask, ProjectSummary, ThreadItem, ThreadSnapshot } from '@althar/contracts'

import type { Client } from '../../src/renderer/data/client'
import {
  card,
  connectionList,
  coordinatorSnapshot,
  fakeClient,
  githubConnection,
  home,
  items,
  repositories,
  snapshot,
} from '../../tests/fixtures'
import { firstWords, startedThreads } from './started.ts'
import { lab } from './state.ts'
import { ago, CROWD, type LabThread, THREADS } from './threads.ts'

/*
 * What the lab's fake runtime says to the window around the Threads view:
 * two projects, althar's board with its work going on now, its coordinator's
 * conversation (which knows the threads, for direction C), and each thread's
 * own conversation, read as a task's is: a thread is a task on a shelf of
 * its own, with no worktree, kept rather than cleared.
 */

export const ALTHAR = 'p_althar'
export const MERIDIAN = 'p_meridian'

/** The threads the project has, as the bar's crowd says. */
export const threadsNow = (): ReadonlyArray<LabThread> => {
  const crowd = lab.get().crowd
  return crowd === 'none' ? [] : crowd === 'many' ? CROWD : THREADS
}

const BOARD: ReadonlyArray<{ slug: string; title: string; phase: BoardTask['phase']; ago: number }> = [
  { slug: 'landing-gallery', title: 'Landing page: a gallery of the app', phase: 'running', ago: 2 * 24 * 60 },
  { slug: 'ssh-workers-sleep', title: 'SSH workers come back after sleep', phase: 'running', ago: 70 },
  { slug: 'review-findings', title: 'A review’s findings readable at a glance', phase: 'running', ago: 40 },
]

const taskCard = (task: (typeof BOARD)[number]): BoardTask => ({
  ...card({
    taskId: `t_${task.slug}`,
    threadId: `th_${task.slug}`,
    title: task.title,
    slug: task.slug,
    phase: task.phase,
    kind: 'change',
    branch: `althar/${task.slug}`,
    plan: null,
    change: null,
    step: 'implement',
    lead: 'claude-code',
    startedAt: ago(task.ago),
  }),
  state: 'active',
  createdAt: ago(task.ago),
  settledAt: null,
  changed: null,
  here: [],
})

const projectOf = (projectId: string): ProjectSummary => {
  const name = projectId === ALTHAR ? 'althar' : 'meridian'
  return {
    id: projectId,
    name,
    slug: name,
    ink: projectId === ALTHAR ? 'clay' : 'teal',
    lastWorkAt: ago(2),
    repository: `/Users/balazs/Code/${name}`,
    repositories: [name],
    worktrees: `/Users/balazs/Charrette/${name}`,
    tasks: projectId === ALTHAR ? BOARD.length : 0,
    running: projectId === ALTHAR ? BOARD.length : 0,
    yours: 0,
    working: projectId === ALTHAR ? BOARD.length : 0,
    usageLimit: 'move',
    rotateAccounts: false,
    onlyAccounts: null,
  }
}

const projects = [projectOf(ALTHAR), projectOf(MERIDIAN)]

let cursor = 3
const boardOf = (projectId: string): BoardSnapshot => {
  cursor += 1
  return projectId === ALTHAR
    ? { cursor, tasks: BOARD.map(taskCard), calls: [], settledTotal: 777 }
    : { cursor, tasks: [], calls: [], settledTotal: 64 }
}

const said = (who: 'you' | 'lead', text: string, minutes: number): ThreadItem =>
  ({ ...(who === 'you' ? items.you(text) : items.says(text, 'claude-code')), createdAt: ago(minutes) }) as ThreadItem

/**
 * The coordinator's conversation: the work on the board, and, as direction C has it, what the threads report back. It hears
 * a thread's news, not its every step, and files what the person says into the thread it belongs to.
 */
const COORDINATOR: ReadonlyArray<ThreadItem> = [
  said('you', 'Also: start thinking about who we hire as a designer. Not a task, just keep it going.', 9 * 24 * 60),
  said(
    'lead',
    'That’s one to keep, so I opened a thread for it: **Hiring a product designer**. It has my tools, so it can post, read what comes in and start tasks, and it’ll stay there between turns.',
    9 * 24 * 60 - 1,
  ),
  said('you', 'The SSH workers drop after the Mac sleeps. Can you look?', 75),
  said('lead', 'Started **SSH workers come back after sleep** on Claude Opus 5.5 at high.', 74),
  said('you', 'What’s new while I was out?', 42),
  said(
    'lead',
    'On the board: **SSH workers come back after sleep** is reproducing it now.\n\nFrom the threads:\n\n- **Launch marketing** has three hero lines for you to pick from.\n- **Hiring a product designer** is reading the portfolios, 41 so far.\n- **What people say**: three more ask for Linux.\n\nNothing else needs you.',
    41,
  ),
]

/** A thread's conversation, read as a task's: on its own shelf, its lead at rest unless it is at work. */
const threadOf = (threadId: string): ThreadSnapshot => {
  // The store reads the coordinator's whole thread as a thread's read, too.
  if (threadId.startsWith('thc_'))
    return snapshot({ threadId, project: { id: ALTHAR, name: 'althar' }, items: threadId === `thc_${ALTHAR}` ? [...COORDINATOR] : [] })
  const made = startedThreads.get().find((one) => one.id === threadId)
  const thread = made ?? CROWD.find((one) => one.id === threadId)
  const task = BOARD.find((one) => `th_${one.slug}` === threadId)
  const base = snapshot()
  if (thread === undefined) {
    const one = task ?? BOARD[0]!
    return snapshot({
      threadId,
      project: { id: ALTHAR, name: 'althar' },
      task: { ...base.task, id: `t_${one.slug}`, title: one.title, slug: one.slug, branch: `althar/${one.slug}`, phase: one.phase },
    })
  }
  const working = thread.standing === 'working'
  return snapshot({
    threadId,
    project: { id: ALTHAR, name: 'althar' },
    task: {
      ...base.task,
      id: thread.taskId,
      title: thread.title,
      slug: thread.id.replace(/^th_/, ''),
      branch: null,
      worktree: null,
      phase: 'running',
      startedAt: ago(thread.last + 60),
      actions: [],
      scratch: true,
    } as ThreadSnapshot['task'],
    session: {
      ...base.session!,
      model: 'opus',
      effort: 'high',
      turnRunning: working,
      turnStartedAt: working ? ago(3) : null,
      turnEndedAt: working ? null : ago(thread.last),
    },
    items: (made === undefined ? thread.items() : [said('you', firstWords.get(threadId) ?? thread.title, 0)]) as ThreadItem[],
  })
}

export const makeClient = (): Client =>
  fakeClient({
    listProjects: async () => ({ cursor: 3, projects }),
    openProject: async () => projectOf(ALTHAR),
    getHome: async () => home({ looked: ago(180), since: ago(180), projects }),
    getBoard: async ({ projectId }: { projectId: string }) => boardOf(projectId),
    getCoordinator: async ({ projectId }: { projectId: string }) =>
      coordinatorSnapshot({
        threadId: `thc_${projectId}`,
        project: { id: projectId, name: projectOf(projectId).name },
        host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: true },
        items: projectId === ALTHAR ? [...COORDINATOR] : [],
      }),
    getThread: async ({ threadId }: { threadId: string }) => threadOf(threadId),
    getRepositories: async () => repositories.slice(0, 1).map((one) => ({ ...one, name: 'althar', path: '/Users/balazs/Code/althar' })),
    listConnections: async () => ({ ...connectionList, connections: [githubConnection] }),
  }).client

/** The tabs the window keeps at every load: althar's, on Threads, and meridian's. */
export const TABS = { open: [ALTHAR, MERIDIAN], places: {}, rooms: { [ALTHAR]: 'threads', [MERIDIAN]: 'both' } }
