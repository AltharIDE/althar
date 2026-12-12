import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { ChangeSummary, ShipRoute, ShipUnderWay, ThreadSnapshot } from '@althar/contracts'

import { useWhenGreen } from '../../../../src/renderer/data/whenGreen'
import { Outputs } from '../../../../src/renderer/features/task/Outputs'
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
      onLeave: (url) => green.leave('t1', url),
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

  it('guesses at none of several from a home that doesn’t name them: one wait for the task, and Don’t merge calls its Ship off', async () => {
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
})
