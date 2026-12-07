import { cleanup, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { BoardTask, HomeCall, HomeTask } from '@althar/contracts'

import { BoardView } from '../../../../src/renderer/features/board/BoardView'
import { lanesOf, yoursByProject, yoursOf } from '../../../../src/renderer/features/board/lanes'
import { HomeView } from '../../../../src/renderer/features/home/HomeView'
import { useHome } from '../../../../src/renderer/features/home/useHome'
import { useStart } from '../../../../src/renderer/features/start/useStart'
import { agents, card, change, fakeClient, home, project } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * What needs the person is one rule (`needsYou`, shared/calls/calls.ts), and the
 * board's Needs you lane, the home's list, its count and its project's line
 * all take it. The same tasks and calls go to both here, each case the
 * person can meet, and the two must agree on which wait on them: a task
 * that finished and isn't a change does, until the person keeps it for
 * later.
 */

const NOW = '2026-10-14T12:00:00.000Z'

const task = (overrides: Partial<HomeTask>): HomeTask => ({
  ...card(),
  state: 'open',
  createdAt: '2026-10-14T09:00:00.000Z',
  settledAt: null,
  changed: null,
  here: [],
  projectId: 'p1',
  ...overrides,
})

const blocker = (stands: 'working' | 'abandoned' | 'merged') => ({
  taskId: 'seal',
  slug: 'seal-secrets',
  title: 'Seal secrets',
  threadId: 'thseal',
  stands,
})

const passed = { outcome: 'passed' as const, passed: 2, failed: 0, running: 0, total: 2, failing: [], list: [] }

/** Each case the person can meet, and whether it waits on them. */
const cases: ReadonlyArray<{ readonly why: string; readonly needs: boolean; readonly task: HomeTask }> = [
  {
    why: 'a change with its pull request open and its checks passed',
    needs: true,
    task: task({ taskId: 'a', threadId: 'tha', title: 'Accept the retry', phase: 'ready', change: change({ checks: passed }) }),
  },
  {
    why: 'a change whose pull request fails its checks',
    needs: true,
    task: task({ taskId: 'b', threadId: 'thb', title: 'Fix the failing checks', phase: 'ready', change: change() }),
  },
  {
    why: 'a change whose open pull request has commits not pushed yet',
    needs: true,
    task: task({
      taskId: 'c',
      threadId: 'thc',
      title: 'Push the last commits',
      phase: 'ready',
      change: change({ checks: passed, localHead: 'def456', unpushed: 2 }),
    }),
  },
  {
    why: 'a task whose pull request merged, with commits after it',
    needs: true,
    task: task({
      taskId: 'd',
      threadId: 'thd',
      title: 'Merged, then more',
      phase: 'ready',
      change: change({ state: 'merged' }),
      unshipped: { commits: 3, add: 40, del: 2 },
    }),
  },
  {
    why: 'a task handed back after a conflict its lead could not resolve',
    needs: true,
    task: task({ taskId: 'e', threadId: 'the', title: 'Conflict handed back', phase: 'ready', handedBack: 'It conflicts in README.md.' }),
  },
  {
    why: 'a review drafted, to post',
    needs: true,
    task: task({ taskId: 'f', threadId: 'thf', title: 'Review #1199', phase: 'ready', kind: 'review', branch: null }),
  },
  {
    why: 'a quick task that finished with an answer, no pull request coming',
    needs: true,
    task: task({
      taskId: 'g',
      threadId: 'thg',
      title: 'Which partners call v1?',
      phase: 'ready',
      kind: 'plain',
      branch: null,
      summary: 'Two partners still call v1.',
    }),
  },
  {
    why: 'a prototype that finished on its branch, with nothing to accept',
    needs: true,
    task: task({ taskId: 'h', threadId: 'thh', title: 'Prototype the usage limits', phase: 'ready', kind: 'plain' }),
  },
  {
    why: 'a prototype the person kept for later',
    needs: false,
    task: task({
      taskId: 'k',
      threadId: 'thk',
      title: 'Prototype the tabs',
      phase: 'kept',
      kind: 'plain',
      keptAt: '2026-10-14T10:00:00.000Z',
    }),
  },
  {
    why: 'a task at work',
    needs: false,
    task: task({ taskId: 'i', threadId: 'thi', title: 'Still going', phase: 'running' }),
  },
  {
    why: 'a plan that waits for a task that was abandoned',
    needs: true,
    task: task({ taskId: 'w1', threadId: 'thw1', title: 'Set a host up over SSH', phase: 'planned', waitsFor: [blocker('abandoned')] }),
  },
  {
    why: 'a plan that waits for a task still at work',
    needs: false,
    task: task({ taskId: 'w2', threadId: 'thw2', title: 'Reconnect on wake', phase: 'planned', waitsFor: [blocker('working')] }),
  },
]

const permission = {
  id: 'a1',
  kind: 'permission',
  title: 'Run npm publish',
  reason: 'Deploying or publishing always asks.',
  command: 'npm publish',
  stuck: null,
  createdAt: '2026-10-14T09:30:00.000Z',
  taskId: 'wait',
  threadId: 'thwait',
  taskTitle: 'Waits on a call',
  taskSlug: 'waits',
  projectId: 'p1',
} as unknown as HomeCall

// The same task waits on a second call, later: it is one thing to answer, with the oldest first.
const second = {
  ...permission,
  id: 'a2',
  title: 'Run npm install',
  command: 'npm install',
  createdAt: '2026-10-14T09:45:00.000Z',
} as unknown as HomeCall
const calls: ReadonlyArray<HomeCall> = [second, permission]

const waiting = task({ taskId: 'wait', threadId: 'thwait', title: 'Waits on a call', phase: 'waiting' })
const tasks: ReadonlyArray<HomeTask> = [...cases.map((one) => one.task), waiting]
const wanted = [...cases.filter((one) => one.needs).map((one) => one.task.title), 'Run npm publish'].toSorted()

function Home() {
  return <HomeView model={useHome()} start={useStart()} onProject={vi.fn()} onTalk={vi.fn()} onTask={vi.fn()} />
}

/** The titles of the cards in a lane of the board. */
const onBoard = (lane: string) =>
  within(screen.getByRole('region', { name: new RegExp(`^${lane}`) }))
    .queryAllByRole('article')
    .map((card) => card.querySelector('button')?.textContent ?? '')
    .toSorted()

describe('what needs the person', () => {
  it('is the same on the board and on the home, for each case', async () => {
    const lanes = lanesOf({ cursor: 1, tasks: tasks as ReadonlyArray<BoardTask>, calls, settledTotal: 0 })

    withServices(<BoardView lanes={lanes} agents={agents} now={NOW} onOpen={vi.fn()} />, fakeClient().client)
    // The board: what needs them, and a call once, as its task's card is; a task that finished and isn't a change among it.
    const board = onBoard('Needs you')
      .map((title) => (title === 'Waits on a call' ? 'Run npm publish' : title))
      .toSorted()
    expect(board).toEqual(wanted)
    expect(yoursOf(lanes)).toBe(wanted.length)
    // What was kept for later is out of it, behind Settled's tab.
    expect(lanes.kept.map((one) => one.title)).toEqual(['Prototype the tabs'])
    cleanup()

    const { client } = fakeClient({ getHome: vi.fn(async () => home({ tasks: [...tasks], calls: [...calls], projects: [project] })) })
    withServices(<Home />, client)
    const needs = await screen.findByRole('region', { name: /needs? you/ })
    const lines = within(needs)
      .getAllByRole('article')
      .map((line) => line.getAttribute('aria-label') ?? line.querySelector('h3, h4, button')?.textContent ?? '')
      .toSorted()
    expect(lines).toEqual(wanted)
    // The count at the head of the home, and the project's line, say the same number.
    expect(screen.getByRole('heading', { level: 2, name: new RegExp(`^${wanted.length} `) })).toBeTruthy()
    expect(within(screen.getByRole('complementary', { name: 'Projects' })).getByText(String(wanted.length))).toBeTruthy()

    // Each line says what to do: merge, fix, push, open a new pull request, or take over a conflict.
    const line = (title: string) => within(within(needs).getByRole('article', { name: title }))
    expect(line('Accept the retry').getByRole('button', { name: /^Accept and merge/ })).toBeTruthy()
    expect(line('Fix the failing checks').getByText(/test failed/)).toBeTruthy()
    expect(line('Fix the failing checks').getByRole('button', { name: 'Ask the lead to fix it' })).toBeTruthy()
    expect(line('Push the last commits').getByText(/checks passed/)).toBeTruthy()
    expect(line('Push the last commits').getByRole('button', { name: /^Push 2 commits/ })).toBeTruthy()
    expect(line('Merged, then more').getByText('Ready for a new pull request')).toBeTruthy()
    expect(line('Merged, then more').getByText('3 commits in no pull request · +40 −2')).toBeTruthy()
    expect(line('Merged, then more').getByRole('button', { name: 'Open' })).toBeTruthy()
    // What its lead handed back says so, as its card does, and opens its task, where it is settled.
    expect(line('Conflict handed back').getByText('Merge conflict')).toBeTruthy()
    expect(line('Conflict handed back').getByText('It conflicts in README.md.')).toBeTruthy()
    expect(line('Conflict handed back').getByRole('button', { name: 'Open' })).toBeTruthy()
    expect(line('Review #1199').getByRole('button', { name: 'Review' })).toBeTruthy()
    // A task that finished and isn't a change says so, and what its lead said.
    expect(line('Which partners call v1?').getByText('Finished')).toBeTruthy()
    expect(line('Which partners call v1?').getByText('Two partners still call v1.')).toBeTruthy()
  })

  for (const one of cases)
    it(`says ${one.needs ? 'it waits' : 'nothing waits'} for ${one.why}, on the board and the home alike`, async () => {
      const lanes = lanesOf({ cursor: 1, tasks: [one.task as BoardTask], calls: [], settledTotal: 0 })
      expect(yoursOf(lanes)).toBe(one.needs ? 1 : 0)
      const { client } = fakeClient({ getHome: vi.fn(async () => home({ tasks: [one.task], projects: [project] })) })
      withServices(<Home />, client)
      await screen.findByRole('complementary', { name: 'Projects' })
      if (one.needs) expect(await screen.findByRole('article', { name: one.task.title })).toBeTruthy()
      else expect(screen.queryByRole('article', { name: one.task.title })).toBeNull()
    })
})

/*
 * A project's dot is the count of its board's Needs you lane, from the same
 * cards: the tabs, the switcher and Elsewhere take it from the home
 * (`yoursByProject`), never a second reading of what waits.
 */
describe('a plan that waits for a task that was abandoned', () => {
  it('is in Needs you, saying which, until that one is reopened or let go, when it is Up next again', async () => {
    const waits = task({
      taskId: 'w',
      threadId: 'thw',
      title: 'Set a host up over SSH',
      phase: 'planned',
      waitsFor: [blocker('abandoned')],
    })
    const lanes = lanesOf({ cursor: 1, tasks: [waits as BoardTask], calls: [], settledTotal: 0 })
    expect({ yours: yoursOf(lanes), upNext: lanes.next.length }).toEqual({ yours: 1, upNext: 0 })
    expect(yoursByProject(home({ tasks: [waits], projects: [project] })).get('p1')).toBe(1)
    withServices(<BoardView lanes={lanes} agents={agents} now={NOW} onOpen={vi.fn()} />, fakeClient().client)
    expect(within(screen.getByRole('region', { name: /^Needs you/ })).getByText('Seal secrets was abandoned')).toBeTruthy()
    cleanup()
    // Reopened, it waits for that one at work again: Up next, nothing of it the person's.
    for (const stands of ['working', 'merged'] as const) {
      const back = lanesOf({ cursor: 1, tasks: [{ ...waits, waitsFor: [blocker(stands)] } as BoardTask], calls: [], settledTotal: 0 })
      expect({ yours: yoursOf(back), upNext: back.next.length }).toEqual({ yours: 0, upNext: 1 })
    }
  })
})

describe('a project’s dot', () => {
  /** What its board counts in Needs you, and what its dot says, from the same cards. */
  const alike = (tasks: ReadonlyArray<HomeTask>, calls: ReadonlyArray<HomeCall> = []) => [
    yoursOf(lanesOf({ cursor: 1, tasks: tasks as ReadonlyArray<BoardTask>, calls, settledTotal: 0 })),
    yoursByProject(home({ tasks: [...tasks], calls: [...calls], projects: [project] })).get(project.id) ?? 0,
  ]

  it('is lit only where its board has a card in Needs you', () => {
    // A task kept for later waits behind Settled, out of Needs you.
    expect(alike([task({ taskId: 'kept', threadId: 'thk', title: 'Kept', phase: 'kept', keptAt: NOW })])).toEqual([0, 0])
    // A settled task with a call never answered still waits on the person, once, as its board shows it.
    expect(
      alike(
        [task({ taskId: 'settled', threadId: 'ths', title: 'Settled', phase: 'settled', state: 'done', settledAt: NOW })],
        [{ ...permission, id: 'a3', taskId: 'settled', threadId: 'ths', taskTitle: 'Settled' }],
      ),
    ).toEqual([1, 1])
    // The coordinator's own question, in no task, is theirs too.
    expect(alike([], [{ ...permission, id: 'a4', taskId: null, threadId: 'thcoord', taskTitle: null }])).toEqual([1, 1])
    // fnt: its last runs passed, but its pull requests' checks run now, so its board has them in Running and its dot is dark.
    expect(
      alike([
        task({ taskId: 'run1', threadId: 'thr1', title: 'Checks run', phase: 'running' }),
        task({ taskId: 'run2', threadId: 'thr2', title: 'Fixing', phase: 'running' }),
        task({ taskId: 'run3', threadId: 'thr3', title: 'Pushing', phase: 'running' }),
      ]),
    ).toEqual([0, 0])
    // A lead stopped with no agent on it waits for the person to carry on or abandon it, as its board says.
    expect(alike([task({ taskId: 'stop', threadId: 'thp', title: 'Stopped', phase: 'stopped' })])).toEqual([0, 0])
  })
})
