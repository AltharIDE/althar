import type { BoardCall, BoardTask, CardObject, ItemObject, ProjectObject } from '@althar/contracts'

/*
 * Objects in the workspace's shape, every field the contract asks for, for a fake workspace and the tests of a client: a task's
 * card, a project's own, a message in a thread, a project as listed, and a call that waits on the person. What a test
 * doesn't say is what a task just made has.
 */

/** A task as its board shows it: open, or settled where it says when. */
export const boardTask = (input: {
  readonly id: string
  readonly threadId: string
  readonly title: string
  readonly createdAt: string
  readonly settledAt?: string | null
}): BoardTask => {
  const settledAt = input.settledAt ?? null
  return {
    taskId: input.id,
    threadId: input.threadId,
    title: input.title,
    slug: input.title.toLowerCase().replaceAll(/[^a-z0-9]+/g, '-'),
    phase: settledAt === null ? 'running' : 'settled',
    kind: 'plain',
    plan: null,
    issue: null,
    change: null,
    step: null,
    summary: null,
    lead: null,
    leadModel: null,
    leadEffort: null,
    branch: null,
    startedAt: null,
    waits: null,
    queued: null,
    state: settledAt === null ? 'open' : 'done',
    createdAt: input.createdAt,
    settledAt,
    changed: null,
    here: [],
  }
}

/** A task's card, where the workspace's order stood as it was made: on Home and its board's open cards until it settles. */
export const taskCard = (input: {
  readonly projectId: string
  readonly at: number
  readonly task: BoardTask
  readonly calls?: ReadonlyArray<BoardCall>
}): CardObject => {
  const settled = input.task.settledAt !== null
  return {
    kind: 'card',
    id: input.task.taskId,
    projectId: input.projectId,
    at: input.at,
    task: input.task,
    calls: input.calls ?? [],
    onHome: !settled,
    settled,
    turnsAt: null,
  }
}

/** A project's own card, by the project's id: the calls of no task, which the workspace doesn't put on Workspace itself. */
export const ownCard = (projectId: string, at: number, calls: ReadonlyArray<BoardCall> = []): CardObject => ({
  kind: 'card',
  id: projectId,
  projectId,
  at,
  task: null,
  calls,
  onHome: false,
  settled: false,
  turnsAt: null,
})

/** A call that waits on the person: a question, in a task's thread, or the coordinator's for none. */
export const question = (input: {
  readonly id: string
  readonly threadId: string
  readonly taskId?: string | null
  readonly createdAt?: string
}): BoardCall => ({
  id: input.id,
  kind: 'question',
  title: 'A question',
  reason: '',
  command: null,
  stuck: null,
  createdAt: input.createdAt ?? '2026-01-01T00:00:00.000Z',
  taskId: input.taskId ?? null,
  threadId: input.threadId,
  taskTitle: null,
  taskSlug: null,
})

/** A message the person said in a thread, or one taken back (`withdrawn`), which takes no place on its page. */
export const message = (input: {
  readonly id: string
  readonly threadId: string
  readonly sequence: number
  readonly at: number
  readonly text: string
  readonly withdrawn?: boolean
}): ItemObject => ({
  kind: 'item',
  id: input.id,
  threadId: input.threadId,
  at: input.at,
  item: {
    id: input.id,
    sequence: input.sequence,
    agentId: null,
    createdAt: '2026-01-01T00:00:00.000Z',
    kind: 'user_message',
    content: { text: input.text, links: [], pictures: [], files: [] },
    input: input.withdrawn === true ? { state: 'withdrawn', interrupting: false } : null,
  },
})

/** A project as the projects list it, with how many tasks it settled. */
export const listedProject = (input: {
  readonly id: string
  readonly at: number
  readonly name: string
  readonly coordinatorThreadId?: string | null
  readonly settledTotal?: number
}): ProjectObject => ({
  kind: 'project',
  id: input.id,
  at: input.at,
  project: {
    id: input.id,
    name: input.name,
    slug: input.name.toLowerCase().replaceAll(/[^a-z0-9]+/g, '-'),
    ink: 'clay',
    lastWorkAt: null,
    repository: null,
    repositories: [],
    worktrees: null,
    tasks: 0,
    running: 0,
    yours: 0,
    working: 0,
    usageLimit: 'wait',
    rotateAccounts: false,
    onlyAccounts: null,
    coordinatorThreadId: input.coordinatorThreadId ?? null,
  },
  settledTotal: input.settledTotal ?? 0,
})

/** The words of a message, as an item shows them; undefined for any other item. */
export const wordsOf = (object: { readonly kind: string } & Partial<Pick<ItemObject, 'item'>>) =>
  object.kind === 'item' && object.item?.kind === 'user_message' ? object.item.content.text : undefined
