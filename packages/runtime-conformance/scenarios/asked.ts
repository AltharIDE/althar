import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { at, atWork, folders } from './pushes'

const task = { taskId: '$task.id' }
const digits = '3'.repeat(32)
const url = 'https://github.test/kestrel/api/pull/9'

/** Someone else's pull request, as the task's review keeps it, and the copy of it its lead only reads. */
const reviewed: ReadonlyArray<Put> = [
  {
    into: 'external_links',
    row: {
      id: `xlink_${digits}`,
      project_id: '$project.id',
      task_id: '$task.id',
      connection_id: '$connection.id',
      product: 'github',
      kind: 'review',
      external_id: '9',
      ref: 'kestrel/api#9',
      key: '#9',
      url,
      snapshot: {
        repository: ['kestrel', 'api'],
        number: 9,
        url,
        title: 'Round up',
        author: 'sam',
        member: false,
        fork: ['sam', 'api'],
        outside: true,
        head: '9'.repeat(40),
        base: 'main',
        baseCommit: '8'.repeat(40),
        additions: 1,
        deletions: 0,
        changedFiles: 1,
        words: { noun: 'pull request', short: 'PR', prefix: '#' },
      },
      created_at: at,
      updated_at: at,
    },
  },
]
const copy: Put = {
  into: 'folders',
  row: {
    id: `ws_${digits}`,
    project_id: '$project.id',
    task_id: '$task.id',
    binding_id: { lastOf: 'repository_bindings' },
    device_id: { lastOf: 'devices' },
    access: 'read',
    path: '/nowhere',
    base_ref: 'main',
    branch: 'round-up',
    reviewing: url,
    state: 'ready',
    created_at: at,
  },
}

/** The coordinator's card in its chat, asking the person to move a task. */
export const card = (of: string, sequence: number, taskId: string, state = 'open'): Put => ({
  into: 'thread_items',
  row: {
    id: `item_${of.repeat(32)}`,
    project_id: '$project.id',
    thread_id: '$project.coordinatorThreadId',
    sequence,
    kind: 'task_ask',
    content: {
      taskId,
      threadId: '$task.threadId',
      slug: 'retry-checkout',
      title: 'Retry checkout',
      move: 'stop',
      why: null,
      state,
      said: null,
    },
    created_at: at,
  },
})
export const answers = (of: string, yes: boolean) => ({ itemId: `item_${of.repeat(32)}`, yes })

/** What the person is asked of a task, or takes back of what they allowed it. */
export const asked: ReadonlyArray<Scenario> = [
  {
    name: 'a pull request under review that runs nothing, asked to stop running',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { call: 'StopRunning', with: task, refused: true },
      { call: 'StopRunning', with: { taskId: 'task_gone' }, refused: true },
      { beside: reviewed },
      { call: 'StopRunning', with: task },
      { beside: [copy] },
      { call: 'StopRunning', with: task, command: 'stop' },
      { call: 'StopRunning', with: task, command: 'stop' },
      { call: 'StopRunning', with: task, as: 'device' },
    ],
  },
  {
    name: 'the coordinator’s cards asking to move a task, answered no',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { beside: [card('1', 101, '$task.id'), card('2', 102, 'task_gone'), card('3', 103, '$task.id', 'done'), card('4', 104, '$task.id')] },
      { call: 'AnswerTaskAsk', with: answers('1', false), command: 'no' },
      { call: 'AnswerTaskAsk', with: answers('1', false), command: 'no' },
      // Answered already, a second press is the first.
      { call: 'AnswerTaskAsk', with: answers('1', true) },
      { call: 'AnswerTaskAsk', with: answers('2', true) },
      { call: 'AnswerTaskAsk', with: answers('3', true) },
      { call: 'AnswerTaskAsk', with: answers('4', false), as: 'device' },
      { call: 'AnswerTaskAsk', with: answers('5', false) },
      { call: 'GetCoordinator', with: { projectId: '$project.id' } },
    ],
  },
]
