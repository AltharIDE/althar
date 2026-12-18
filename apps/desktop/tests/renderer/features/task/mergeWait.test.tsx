import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { ChangeSummary, ShipRoute, ShipUnderWay, ThreadSnapshot } from '@althar/contracts'

import { useWhenGreen } from '../../../../src/renderer/data/whenGreen'
import { latestOf, Outputs } from '../../../../src/renderer/features/task/Outputs'
import { mergeWaitOf, shipNow } from '../../../../src/renderer/features/task/outputs/mergeWait'
import { statusOf } from '../../../../src/renderer/features/task/TaskView'
import { change, fakeClient, snapshot } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A task's one merge wait, however it was asked for, from the press of Don't merge on: the card and the header let go of
 * it at once, while the runtime's read still says it waits; and a Ship's wait is only on the pull requests it names.
 */

const running = {
  outcome: 'running' as const,
  passed: 0,
  failed: 0,
  running: 1,
  total: 1,
  failing: [],
  list: [{ name: 'merge queue', state: 'running' as const, summary: null }],
}

const pr = (repository: string, number: number, overrides: Partial<ChangeSummary> = {}): ChangeSummary =>
  change({
    repository: `kestrel/${repository}`,
    slug: repository,
    number,
    url: `https://github.com/kestrel/${repository}/pull/${number}`,
    draft: false,
    head: `head-${number}`,
    checks: running,
    ...overrides,
  })

const task = (overrides: Partial<ThreadSnapshot['task']>): ThreadSnapshot =>
  snapshot({ session: null, task: { ...snapshot().task, id: 't1', phase: 'running', ...overrides } })

const MERGES: ShipRoute = { review: true, far: 'merge' }

/** The task's card and header as TaskView puts them together, its read held as it was: only the press moves them. */
function Held({ snap, routeShip }: { snap: ThreadSnapshot; routeShip: (route: ShipRoute) => void }) {
  const green = useWhenGreen()
  const [rerouted, setRerouted] = useState<ShipRoute | null>(null)
  const ship = shipNow(snap.task, null, rerouted)
  const whenGreen = mergeWaitOf(
    {
      waiting: green.waiting,
      back: green.back,
      onPress: (url, head) => green.press('t1', url, head),
      onLeave: (url) => green.leave('t1', url, snap.task.changes),
    },
    ship,
    snap.task.changes,
    (route) => {
      setRerouted(route)
      routeShip(route)
    },
  )
  const headed = ship === null ? snap : { ...snap, task: { ...snap.task, shipping: ship } }
  return (
    <div>
      <span data-testid="header">{statusOf(headed, undefined, undefined, whenGreen.waiting).state}</span>
      <Outputs
        snapshot={snap}
        pending={false}
        error={null}
        whenGreen={whenGreen}
        onAccept={vi.fn()}
        onMergeHere={vi.fn()}
        onOpenChange={vi.fn()}
        onPush={vi.fn()}
        onMarkReady={vi.fn()}
        onMarkAllReady={vi.fn()}
        onOpenFile={vi.fn()}
        onPushBranch={vi.fn()}
        onConnect={vi.fn()}
        onBringIn={vi.fn()}
      />
    </div>
  )
}

/** A runtime that hasn't answered Don't merge yet, nor read the task again. */
const unanswered = () =>
  fakeClient({
    leaveMergeLine: vi.fn(() => new Promise<void>(() => {})),
    routeShip: vi.fn(() => new Promise<void>(() => {})),
  }).client

const header = () => screen.getByTestId('header').textContent

describe('one merge wait, from Don’t merge on', () => {
  it('lets go of a Merge when checks pass wait on the card and in the header at once, while the read still says it waits', async () => {
    const one = pr('api', 1533, { whenGreen: { state: 'waiting', head: 'head-1533' } })
    const client = unanswered()
    withServices(<Held snap={task({ step: 'checks_running', changes: [one] })} routeShip={vi.fn()} />, client)
    expect(header()).toBe('Merges once checks pass')
    await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
    expect(header()).not.toBe('Merges once checks pass')
    expect(screen.queryByRole('button', { name: 'Don’t merge' })).toBeNull()
    await waitFor(() => expect(client.leaveMergeLine).toHaveBeenCalled())
  })

  it('calls off a Ship’s wait and the merge line’s on the same pull request at one press, the header with them', async () => {
    const one = pr('api', 1533, { whenGreen: { state: 'waiting', head: 'head-1533' } })
    const shipping: ShipUnderWay = { route: MERGES, at: 'merge', waiting: [one.url] }
    const routeShip = vi.fn()
    const client = unanswered()
    withServices(<Held snap={task({ step: 'publish', changes: [one], shipping })} routeShip={routeShip} />, client)
    expect(header()).toBe('Merges once checks pass')
    expect(screen.getAllByRole('button', { name: 'Don’t merge' })).toHaveLength(1)
    await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
    expect(header()).not.toBe('Merges once checks pass')
    expect(screen.queryByRole('button', { name: 'Don’t merge' })).toBeNull()
    expect(routeShip).toHaveBeenCalledWith({ review: true, far: 'ready' })
    await waitFor(() => expect(client.leaveMergeLine).toHaveBeenCalled())
  })

  it('waits only on the pull requests a Ship names: an unrelated open one has no wait, and calls nothing off', () => {
    const first = pr('api', 1)
    const second = pr('web', 2)
    const routeShip = vi.fn()
    const line = { waiting: () => false, back: () => null, onPress: vi.fn(), onLeave: vi.fn() }
    const wait = mergeWaitOf(line, { route: MERGES, at: 'merge', waiting: [second.url] }, [first, second], routeShip)
    expect(wait.waiting(first)).toBe(false)
    expect(wait.waiting(second)).toBe(true)
    wait.onLeave(first.url)
    expect(routeShip).not.toHaveBeenCalled()
    wait.onLeave(second.url)
    expect(routeShip).toHaveBeenCalledWith({ review: true, far: 'ready' })
  })

  it('guesses at none of several from a workspace that doesn’t name them: one wait for the task, and Don’t merge calls its Ship off', async () => {
    const first = pr('api', 1)
    const second = pr('web', 2)
    const routeShip = vi.fn()
    const line = { waiting: () => false, back: () => null, onPress: vi.fn(), onLeave: vi.fn() }
    const older: ShipUnderWay = { route: MERGES, at: 'merge' }
    const wait = mergeWaitOf(line, older, [first, second], routeShip)
    expect(wait.waiting(first)).toBe(false)
    expect(wait.waiting(second)).toBe(false)
    expect(wait.shipWaitsUnnamed).toBe(true)
    withServices(<Held snap={task({ step: 'publish', changes: [first, second], shipping: older })} routeShip={routeShip} />, unanswered())
    expect(screen.getAllByRole('button', { name: 'Don’t merge' })).toHaveLength(1)
    await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
    expect(routeShip).toHaveBeenCalledWith({ review: true, far: 'ready' })
  })

  it('offers Don’t merge on a track for the one its Ship waits on, the one before it in its host’s queue', async () => {
    const first = pr('api', 1, { queued: true })
    const second = pr('web', 2)
    const routeShip = vi.fn()
    const shipping: ShipUnderWay = { route: MERGES, at: 'merge', waiting: [second.url] }
    withServices(<Held snap={task({ step: 'publish', changes: [first, second], shipping })} routeShip={routeShip} />, unanswered())
    await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
    expect(routeShip).toHaveBeenCalledWith({ review: true, far: 'ready' })
  })

  describe('one merge of a task’s several pull requests', () => {
    const passed = {
      outcome: 'passed' as const,
      passed: 1,
      failed: 0,
      running: 0,
      total: 1,
      failing: [],
      list: [{ name: 'test', state: 'passed' as const, summary: null }],
    }
    const waits = (head: string, errand = 'errand_both') => ({ whenGreen: { state: 'waiting' as const, head, errand } })
    const both = (first: Partial<ChangeSummary> = {}, second: Partial<ChangeSummary> = {}) => [
      pr('api', 1, { checks: passed, ...waits('head-1'), ...first }),
      pr('web', 2, { checks: passed, ...waits('head-2'), ...second }),
    ]
    const stops = () =>
      within(screen.getByRole('list', { name: 'In the order they merge' }))
        .getAllByRole('listitem')
        .map((one) => one.textContent ?? '')

    it('says both green as one wait: the first merges next, the other after it, and one Don’t merge leaves both at once', async () => {
      const client = unanswered()
      withServices(<Held snap={task({ step: 'merging', changes: both() })} routeShip={vi.fn()} />, client)
      const [api, web] = stops()
      expect(api).not.toMatch(/Merges after/)
      expect(web).toMatch(/Merges after api/)
      expect(screen.getByText('Merges next')).toBeTruthy()
      // A wait already over is said nowhere: not here, nor in the header.
      expect(screen.queryByText(/once checks pass/)).toBeNull()
      expect(header()).toBe('Merging')
      await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
      expect(screen.queryByRole('button', { name: 'Don’t merge' })).toBeNull()
      expect(screen.queryByText(/Merges (next|after)/)).toBeNull()
      expect(header()).toBe('Ready to accept')
      // Asked once, of the one merge they are both of.
      await waitFor(() => expect(client.leaveMergeLine).toHaveBeenCalledTimes(1))
      expect(client.leaveMergeLine).toHaveBeenCalledWith(
        expect.objectContaining({ url: 'https://github.com/kestrel/api/pull/1', errand: 'errand_both' }),
      )
    })

    it('leaves one asked for on its own waiting, with a Don’t merge of its own next', async () => {
      const client = unanswered()
      const changes = both(waits('head-1', 'errand_api'), waits('head-2', 'errand_web'))
      withServices(<Held snap={task({ step: 'merging', changes })} routeShip={vi.fn()} />, client)
      // Neither waits for the other, so neither is said to.
      expect(screen.queryByText(/Merges after/)).toBeNull()
      await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
      await waitFor(() => expect(client.leaveMergeLine).toHaveBeenCalledTimes(1))
      expect(header()).toBe('Merging')
      await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
      await waitFor(() => expect(client.leaveMergeLine).toHaveBeenCalledTimes(2))
      expect(client.leaveMergeLine).toHaveBeenLastCalledWith(
        expect.objectContaining({ url: 'https://github.com/kestrel/web/pull/2', errand: 'errand_web' }),
      )
      expect(screen.queryByRole('button', { name: 'Don’t merge' })).toBeNull()
      expect(header()).toBe('Ready to accept')
    })

    it('shows one that replaces a closed one in its place, where the merge takes it', () => {
      const closed = pr('api', 1, { state: 'closed', whenGreen: undefined })
      const changes = [closed, pr('web', 2, { checks: passed, ...waits('head-2') }), pr('api', 3, { checks: passed, ...waits('head-3') })]
      expect(latestOf(changes).latest.map((one) => one.number)).toEqual([3, 2])
      withServices(<Held snap={task({ step: 'merging', changes })} routeShip={vi.fn()} />, unanswered())
      expect(stops()[0]).not.toMatch(/Merges after/)
      expect(stops()[1]).toMatch(/Merges after api/)
    })

    it('says one merged and the other in its queue, with Don’t merge for the one left', () => {
      const changes = both({ state: 'merged', whenGreen: undefined }, { queued: true })
      withServices(<Held snap={task({ step: 'merge_queue', changes })} routeShip={vi.fn()} />, unanswered())
      const [api, web] = stops()
      expect(api).toMatch(/Merged/)
      expect(web).toMatch(/In main’s merge queue|In the merge queue/)
      expect(screen.getAllByRole('button', { name: 'Don’t merge' })).toHaveLength(1)
      expect(screen.queryByText(/once checks pass|Merges next/)).toBeNull()
    })

    it('says what is stuck once, on the pull request it is stuck on, with Merge there to press', () => {
      const reason = 'Not merged: GitHub wants an approval first.'
      const changes = both({ whenGreen: { state: 'sent_back', reason } }, { whenGreen: undefined })
      withServices(<Held snap={task({ step: null, phase: 'ready', changes })} routeShip={vi.fn()} />, unanswered())
      const [api, web] = stops()
      expect(api).toMatch(/GitHub wants an approval first/)
      expect(web).not.toMatch(/approval|Merges after/)
      expect(screen.getAllByText(/GitHub wants an approval first/)).toHaveLength(1)
      expect(screen.getByRole('button', { name: /^Accept and merge/ })).toBeTruthy()
      expect(screen.queryByRole('button', { name: 'Don’t merge' })).toBeNull()
      expect(header()).not.toMatch(/Merg/)
    })

    it('says a later one’s own trouble on it, rather than that it waits its turn', () => {
      withServices(<Held snap={task({ step: 'merging', changes: both({}, { conflicts: true }) })} routeShip={vi.fn()} />, unanswered())
      const [, web] = stops()
      expect(web).toMatch(/Conflicts with/)
      expect(web).not.toMatch(/Merges after/)
    })
  })
})
