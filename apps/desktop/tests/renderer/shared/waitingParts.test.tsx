import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { type Holder, type SessionSummary, workerPreviewAddress } from '@althar/contracts'

import { holdersWords, queuedOfWords, queuedWords } from '../../../src/renderer/shared/models/agents'
import { titleOf } from '../../../src/renderer/shared/calls/callCommand'
import { contextMeter } from '../../../src/renderer/shared/models/contextMeter'
import { Holders } from '../../../src/renderer/shared/cards/Holders'
import { headsOf } from '../../../src/renderer/shared/merges/mergeHere'
import { pillOf, runCardOf, runIdOf, runningOf } from '../../../src/renderer/shared/tasks/running'
import { fakeClient, snapshot } from '../../fixtures'
import { withServices } from '../../render'

/*
 * The parts of a conversation that say what it waits on and what runs
 * behind it, on their own: who holds the places a task waits for, how full
 * its lead's context is, and what runs.
 */

const NOW = '2026-10-10T09:05:00.000Z'
const serving = { id: 'bg-1', command: 'bun dev', url: 'http://localhost:5173/', startedAt: '2026-10-10T09:00:00.000Z', ended: null }

describe('who holds the places a task waits for', () => {
  it('offers the front of the line, naming none of the tasks at work', async () => {
    const onFront = vi.fn()
    const holders: ReadonlyArray<Holder> = [{ taskId: 't2', title: 'Fix the login', threadId: 'th2', kept: false, running: [] }]
    withServices(<Holders holders={holders} onStop={vi.fn()} onFront={onFront} />, fakeClient().client)
    expect(screen.queryByText(/Fix the login/)).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Move to the front of the line' }))
    expect(onFront).toHaveBeenCalled()
  })

  it('draws nothing where nothing can be stopped and it is first in line', () => {
    const holders: ReadonlyArray<Holder> = [
      { taskId: 't2', title: 'Fix the login', threadId: null, kept: false, running: [serving] },
      { taskId: 't3', title: 'Tidy the docs', threadId: 'th3', kept: false, running: [] },
    ]
    const { container } = withServices(<Holders holders={holders} onStop={vi.fn()} />, fakeClient().client)
    expect(container.textContent).toBe('')
  })

  it('opens where a server that keeps a place answers', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    try {
      const holders: ReadonlyArray<Holder> = [
        { taskId: 't2', title: 'Prototype the board', threadId: 'th2', kept: true, running: [serving] },
      ]
      withServices(<Holders holders={holders} onStop={vi.fn()} />, fakeClient().client)
      await userEvent.click(screen.getByRole('button', { name: /^Keeping a place/ }))
      const list = within(await screen.findByRole('dialog', { name: 'Keeping a place' }))
      await userEvent.click(list.getByRole('button', { name: 'Open localhost:5173' }))
      expect(open).toHaveBeenCalledWith('http://localhost:5173/', '_blank')
    } finally {
      open.mockRestore()
    }
  })
})

describe('how full the lead’s context is', () => {
  it('shows the ring without Compact where the conversation can’t compact', async () => {
    const session: SessionSummary = { ...snapshot().session!, context: { used: 42_000, size: 200_000 } }
    const named = () => ({ id: 'claude-code:opus', name: 'Claude Opus', short: 'Opus', runtime: 'claude-code', efforts: [] })
    withServices(<>{contextMeter(session, named)}</>, fakeClient().client)
    // Its detail, as the person points at it, has the numbers and nothing to press.
    await userEvent.click(screen.getByRole('button', { name: 'Context 21% used' }))
    expect(await screen.findByText(/42/)).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Compact/ })).toBeNull()
    // Where the agent hasn't said, nothing shows.
    expect(contextMeter({ ...session, context: null }, named)).toBeUndefined()
  })
})

describe('what runs, and what waits', () => {
  const run = {
    ...serving,
    id: 'proc_1',
    taskId: 't1',
    runnableId: null,
    where: 'Marketing site',
    name: 'Marketing site',
    url: 'http://localhost:5320/',
    startedAt: '2026-10-10T08:00:00.000Z',
  }

  it('lists a task’s running runs after what its lead left, and not one that ended', () => {
    const rows = pillOf([serving], [run, { ...run, id: 'proc_2', ended: { at: NOW, code: 1 } }], NOW)
    expect(rows.map((row) => row.id)).toEqual(['bg-1', 'run:proc_1'])
    expect(rows[1]).toMatchObject({ name: 'Marketing site', url: 'localhost:5320', since: '1h 5m', output: false })
    expect(runIdOf('run:proc_1')).toBe('proc_1')
    expect(runIdOf('bg-1')).toBeNull()
  })

  it('says where a run on a worker answers there, its port by the worker’s name, and names the worker as where it runs', () => {
    const workerId = 'wrk_' + '3'.repeat(32)
    const url = workerPreviewAddress('proj_' + 'a'.repeat(32), 'proc_' + 'b'.repeat(32))
    const [row] = pillOf([], [{ ...run, url, workerId, shown: 'hermes-box:5173' }], NOW)
    expect(row).toMatchObject({ url: 'hermes-box:5173', on: 'Linux worker 333333' })
    // An older workspace doesn't say: its link says it is a preview.
    const [older] = pillOf([], [{ ...run, url, workerId }], NOW)
    expect(older).toMatchObject({ url: 'preview' })
  })

  it('keeps a lead’s row and a run’s apart when they say one address, each stopping its own', () => {
    const rows = pillOf([serving], [{ ...run, url: 'http://localhost:5173' }], NOW)
    expect(rows.map((row) => row.id)).toEqual(['bg-1', 'run:proc_1'])
    expect(rows.map((row) => runIdOf(row.id))).toEqual([null, 'proc_1'])
  })

  it('names a command by its label only where that says it shorter', () => {
    const [same, shorter] = runningOf(
      [
        { ...serving, label: 'bun dev' },
        { ...serving, id: 'bg-2', command: 'cd web && bun run dev --port 5174', label: 'bun run dev' },
      ],
      NOW,
    )
    expect(same).not.toHaveProperty('label')
    expect(shorter).toMatchObject({ command: 'cd web && bun run dev --port 5174', label: 'bun run dev' })
  })

  it('draws a run that answers nowhere without an address', () => {
    const card = runCardOf(
      {
        launchId: 'proc_1',
        taskId: 't1',
        where: 'main',
        command: 'bun test',
        url: null,
        startedAt: '2026-10-10T09:00:00.000Z',
        ended: null,
      },
      't2',
    )
    expect(card).toEqual({ where: 'main', command: 'bun test' })
  })

  it('draws a run on a worker’s card at where it answers there, its port by the worker’s name', () => {
    const url = workerPreviewAddress('proj_' + 'a'.repeat(32), 'proc_' + 'b'.repeat(32))
    const run = { launchId: 'proc_1', taskId: 't1', where: 'main', command: 'bun dev', url, startedAt: NOW, ended: null }
    expect(runCardOf({ ...run, shown: 'hermes-box:5173' })).toMatchObject({ url: 'hermes-box:5173' })
    expect(runCardOf(run)).toMatchObject({ url: 'preview' })
  })

  it('leaves out where a run runs in its own task’s thread, whose header says it', () => {
    const run = {
      launchId: 'proc_1',
      taskId: 't1',
      where: 'Fix the login timeout',
      command: 'bun run dev',
      url: null,
      startedAt: NOW,
      ended: null,
    }
    expect(runCardOf(run, 't1')).toMatchObject({ where: 'Fix the login timeout', ownThread: true })
    expect(runCardOf(run)).not.toHaveProperty('ownThread')
  })

  it('says how many of a project’s tasks wait, and for how many agents', () => {
    expect(queuedOfWords(1, { busy: 4, atOnce: 4 })).toBe('Waiting · 4 agents busy')
    expect(queuedOfWords(3, { busy: 6, atOnce: 2 })).toBe('3 waiting · 6 agents busy, 2 at a time')
  })

  it('says why a task waits in a short line, over the number too', () => {
    expect(queuedWords({ busy: 6, atOnce: 6 }, 'this Mac')).toBe('Waiting · 6 agents busy')
    expect(queuedWords({ busy: 7, atOnce: 6 }, 'this Mac')).toBe('Waiting · 7 agents busy, 6 at a time')
  })

  it('keeps the slot holders out of the line, and groups them for the hover', () => {
    const holder = { title: 'Fix checkout', threadId: null, kept: false, running: [] }
    const queued = {
      busy: 4,
      atOnce: 4,
      holders: [
        { ...holder, taskId: 'a' },
        { ...holder, taskId: 'a' },
        { ...holder, taskId: 'a' },
        { ...holder, taskId: 'b' },
      ],
    }
    expect(queuedWords(queued, 'this Mac')).toBe('Waiting · 4 agents busy')
    expect(holdersWords(queued)).toBe('Fix checkout (3)\nFix checkout')
    expect(holdersWords({ busy: 1, atOnce: 1 })).toBeUndefined()
  })

  it('names what a task holding a place only by what it left running left there', () => {
    const left = (command: string) => ({ id: command, command, url: null, startedAt: NOW, ended: null })
    const holder = { title: 'Fix checkout', threadId: 'th-a', kept: true }
    expect(holdersWords({ busy: 1, atOnce: 1, holders: [{ ...holder, taskId: 'a', running: [left('bun run dev')] }] })).toBe(
      'Fix checkout: bun run dev left running',
    )
    expect(
      holdersWords({
        busy: 2,
        atOnce: 2,
        holders: [
          { ...holder, taskId: 'a', running: [left('bun run dev'), left('bun test --watch')] },
          { title: 'Add search', threadId: null, kept: false, running: [], taskId: 'b' },
        ],
      }),
    ).toBe('Fix checkout: bun run dev and bun test --watch left running\nAdd search')
    const three = [left('bun run dev'), left('bun test --watch'), left('tsc -w')]
    expect(holdersWords({ busy: 1, atOnce: 1, holders: [{ ...holder, taskId: 'a', running: three }] })).toBe(
      'Fix checkout: 3 commands left running',
    )
  })

  it('merges here only the repositories whose branch could be read', () => {
    expect(
      headsOf([
        { repository: 'api', name: 'api', branch: 'main', head: 'abc111' },
        { repository: 'web', name: 'web', branch: 'main', head: null },
      ]),
    ).toEqual([{ repository: 'api', head: 'abc111' }])
  })

  it('heads a permission whose command is its title by what it is, where the agent gave no command apart', () => {
    expect(titleOf({ title: 'cd web\nbun install\nbun run build', command: null })).toBe('Run a script')
  })
})
