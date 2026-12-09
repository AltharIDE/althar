import { act, render, screen, waitFor } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { CoordinatorSnapshot, ThreadSnapshot } from '@althar/contracts'

import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { useProject } from '../../../../src/renderer/features/project/useProject'
import { useTask } from '../../../../src/renderer/features/task/useTask'
import { changed, coordinatorSnapshot, fakeClient, items, snapshot } from '../../../fixtures'
import { servicesFor } from '../../../render'

/*
 * A thread's head and its items, read apart: its items are the window's store's, read as the changes that moved them
 * arrive, and its head the screen's, read again for the rest. A head shows only with the store's items as current as it,
 * so the thread never shows new work under an idle head, nor the turn running while what it took still waits in the
 * queue.
 */

/** What a screen shows of its thread, each time it draws: who works, its items, and the state of what waited. */
const shownOf = (queuedId: string, seen: Array<string>) => (current: ThreadSnapshot | CoordinatorSnapshot | null) => {
  const input = current?.items.find((item) => item.id === queuedId)
  const state = input?.kind === 'user_message' ? input.input?.state : ''
  const value =
    current === null
      ? 'Loading'
      : `${current.session?.turnRunning ? 'Running' : 'Idle'}:${current.items.map((item) => item.id).join(',')}:${state}`
  seen.push(value)
  return <span>{value}</span>
}

describe('thread reads that outlive a cache update', () => {
  for (const kind of ['coordinator', 'task'] as const) {
    it(`publishes a ${kind} head with the items the store read after it, together`, async () => {
      vi.useFakeTimers({ shouldAdvanceTime: true })
      const slow = Promise.withResolvers<ThreadSnapshot | CoordinatorSnapshot>()
      try {
        const queued = items.you('Already waiting', { state: 'queued', interrupting: false })
        if (queued.kind !== 'user_message') throw new Error('The fixture must be a queued message.')
        const arrived = { ...items.says('New work'), id: 'new-work' }
        const session = snapshot().session!
        const first = kind === 'coordinator' ? coordinatorSnapshot({ session, items: [queued] }) : snapshot({ session, items: [queued] })
        const head = { ...first, session: { ...session, turnRunning: true }, items: [] }
        let moved = false
        // Its head at once, idle until it moved; its items as they were, then, once it moved, only when the test says.
        const read = async ({ limit }: { readonly limit?: number }) =>
          limit === 0 ? (moved ? head : { ...first, items: [] }) : moved ? slow.promise : first
        const fake = fakeClient({
          getCoordinator: vi.fn(async (ask) => (await read(ask)) as CoordinatorSnapshot),
          getThread: vi.fn(async (ask) => (await read(ask)) as ThreadSnapshot),
        })
        const seen: Array<string> = []
        const capture = shownOf(queued.id, seen)
        function TaskRead() {
          return capture(useTask(first.threadId).snapshot)
        }
        function CoordinatorRead() {
          return capture(useProject('p1').coordinator)
        }
        const services = servicesFor(fake.client)
        render(<ServicesProvider value={services}>{kind === 'task' ? <TaskRead /> : <CoordinatorRead />}</ServicesProvider>)
        await screen.findByText(`Idle:${queued.id}:queued`)
        await vi.advanceTimersByTimeAsync(50)
        moved = true
        const heads = () => [...vi.mocked(fake.client.getCoordinator).mock.calls, ...vi.mocked(fake.client.getThread).mock.calls]
        const headsBefore = heads().filter(([ask]) => ask.limit === 0).length
        act(() => {
          fake.emit(changed('provider_session', 's1', first.threadId))
          fake.emit(changed('thread_item', arrived.id, first.threadId))
        })
        await vi.advanceTimersByTimeAsync(50)
        await waitFor(() => expect(heads().filter(([ask]) => ask.limit === 0).length).toBe(headsBefore + 1))
        expect(seen.some((value) => value.startsWith('Running:'))).toBe(false)
        slow.resolve({ ...head, items: [{ ...queued, input: { state: 'delivered', interrupting: false } }, arrived] })
        await vi.advanceTimersByTimeAsync(0)
        await waitFor(() => expect(screen.getByText(/^Running:/).textContent).toBe(`Running:${queued.id},${arrived.id}:delivered`))
        expect(seen.some((value) => value.startsWith('Running:') && value.endsWith(':queued'))).toBe(false)
        expect(seen.some((value) => value.startsWith('Idle:') && value.includes(arrived.id))).toBe(false)
      } finally {
        slow.resolve(coordinatorSnapshot())
        vi.useRealTimers()
      }
    })
  }

  for (const kind of ['coordinator', 'task'] as const) {
    it(`holds a ${kind} head read before the store first read its items, until it has`, async () => {
      vi.useFakeTimers({ shouldAdvanceTime: true })
      const slow = Promise.withResolvers<ThreadSnapshot | CoordinatorSnapshot>()
      try {
        const queued = items.you('Already waiting', { state: 'queued', interrupting: false })
        if (queued.kind !== 'user_message') throw new Error('The fixture must be a queued message.')
        const session = snapshot().session!
        const first = kind === 'coordinator' ? coordinatorSnapshot({ session, items: [queued] }) : snapshot({ session, items: [queued] })
        const head = { ...first, session: { ...session, turnRunning: true }, items: [] }
        let reads = 0
        // The screen's first read at once, its head at once, and the store's first read only when the test says.
        const read = async ({ limit }: { readonly limit?: number }) => {
          if (limit === 0) return head
          reads += 1
          return reads === 1 ? first : slow.promise
        }
        const fake = fakeClient({
          getCoordinator: vi.fn(async (ask) => (await read(ask)) as CoordinatorSnapshot),
          getThread: vi.fn(async (ask) => (await read(ask)) as ThreadSnapshot),
        })
        const seen: Array<string> = []
        const capture = shownOf(queued.id, seen)
        function TaskRead() {
          return capture(useTask(first.threadId).snapshot)
        }
        function CoordinatorRead() {
          return capture(useProject('p1').coordinator)
        }
        const services = servicesFor(fake.client)
        render(<ServicesProvider value={services}>{kind === 'task' ? <TaskRead /> : <CoordinatorRead />}</ServicesProvider>)
        await screen.findByText(`Idle:${queued.id}:queued`)
        act(() => fake.emit(changed('provider_session', 's1', first.threadId)))
        await vi.advanceTimersByTimeAsync(100)
        expect(seen.some((value) => value.startsWith('Running:'))).toBe(false)
        slow.resolve({ ...head, items: [{ ...queued, input: { state: 'delivered', interrupting: false } }] })
        await vi.advanceTimersByTimeAsync(0)
        await waitFor(() => expect(screen.getByText(/^Running:/).textContent).toBe(`Running:${queued.id}:delivered`))
        expect(seen.some((value) => value.startsWith('Running:') && value.endsWith(':queued'))).toBe(false)
      } finally {
        slow.resolve(coordinatorSnapshot())
        vi.useRealTimers()
      }
    })
  }

  for (const kind of ['coordinator', 'task'] as const) {
    it(`never shows new work under the idle ${kind} head, its items arriving with the change that moved them`, async () => {
      vi.useFakeTimers({ shouldAdvanceTime: true })
      const slow = Promise.withResolvers<ThreadSnapshot | CoordinatorSnapshot>()
      try {
        const said = items.you('Hi')
        const arrived = { ...items.says('New work'), id: 'new-work' }
        const session = snapshot().session!
        const first = kind === 'coordinator' ? coordinatorSnapshot({ session, items: [said] }) : snapshot({ session, items: [said] })
        const head = { ...first, session: { ...session, turnRunning: true }, items: [] }
        let moved = false
        // Its items as they are; its head at once, idle until it moved, and then only when the test says.
        const read = async ({ limit }: { readonly limit?: number }) =>
          limit === 0 ? (moved ? slow.promise : { ...first, items: [] }) : moved ? { ...first, items: [said, arrived] } : first
        const fake = fakeClient({
          getCoordinator: vi.fn(async (ask) => (await read(ask)) as CoordinatorSnapshot),
          getThread: vi.fn(async (ask) => (await read(ask)) as ThreadSnapshot),
        })
        const seen: Array<string> = []
        const capture = shownOf(said.id, seen)
        function TaskRead() {
          return capture(useTask(first.threadId).snapshot)
        }
        function CoordinatorRead() {
          return capture(useProject('p1').coordinator)
        }
        render(<ServicesProvider value={servicesFor(fake.client)}>{kind === 'task' ? <TaskRead /> : <CoordinatorRead />}</ServicesProvider>)
        await screen.findByText(`Idle:${said.id}:delivered`)
        await vi.advanceTimersByTimeAsync(50)
        moved = true
        // A turn begun, and its first words, which the store has as they arrive: before the head they go with is read.
        act(() => {
          fake.emit(changed('provider_session', 's1', first.threadId))
          fake.emitItem(changed('thread_item', arrived.id, first.threadId), arrived)
        })
        await vi.advanceTimersByTimeAsync(50)
        expect(seen.some((value) => value.includes(arrived.id))).toBe(false)
        slow.resolve(head)
        await waitFor(() => expect(screen.getByText(/^Running:/).textContent).toBe(`Running:${said.id},${arrived.id}:delivered`))
        expect(seen.some((value) => value.startsWith('Idle:') && value.includes(arrived.id))).toBe(false)
      } finally {
        slow.resolve(coordinatorSnapshot())
        vi.useRealTimers()
      }
    })
  }

  for (const kind of ['coordinator', 'task'] as const) {
    it(`shows a ${kind} head read past where the store stands once the store has heard as far`, async () => {
      vi.useFakeTimers({ shouldAdvanceTime: true })
      try {
        const said = items.you('Hi')
        const arrived = { ...items.says('New work'), id: 'new-work' }
        const session = snapshot().session!
        const first = kind === 'coordinator' ? coordinatorSnapshot({ session, items: [said] }) : snapshot({ session, items: [said] })
        let headAt: number | null = null
        // Its head at once: idle, then running, read as of `headAt` in the workspace's order.
        const read = async ({ limit }: { readonly limit?: number }) =>
          limit !== 0
            ? first
            : headAt === null
              ? { ...first, items: [] }
              : { ...first, cursor: headAt, session: { ...session, turnRunning: true }, items: [] }
        const fake = fakeClient({
          getCoordinator: vi.fn(async (ask) => (await read(ask)) as CoordinatorSnapshot),
          getThread: vi.fn(async (ask) => (await read(ask)) as ThreadSnapshot),
        })
        const seen: Array<string> = []
        const capture = shownOf(said.id, seen)
        function TaskRead() {
          return capture(useTask(first.threadId).snapshot)
        }
        function CoordinatorRead() {
          return capture(useProject('p1').coordinator)
        }
        render(<ServicesProvider value={servicesFor(fake.client)}>{kind === 'task' ? <TaskRead /> : <CoordinatorRead />}</ServicesProvider>)
        await screen.findByText(`Idle:${said.id}:delivered`)
        act(() => fake.emit(changed('provider_session', 's1', first.threadId)))
        // Its head is read after the agent's first words, which are still on their way to the store.
        headAt = fake.cursor() + 1
        await vi.advanceTimersByTimeAsync(100)
        expect(seen.some((value) => value.startsWith('Running:'))).toBe(false)
        act(() => fake.emitItem(changed('thread_item', arrived.id, first.threadId), arrived))
        await waitFor(() => expect(screen.getByText(/^Running:/).textContent).toBe(`Running:${said.id},${arrived.id}:delivered`))
        expect(seen.filter((value) => value.startsWith('Running:'))).toEqual([`Running:${said.id},${arrived.id}:delivered`])
      } finally {
        vi.useRealTimers()
      }
    })
  }

  it('shows the items of the thread it went to as they come, while a head of the one it left is still read', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    const slow = Promise.withResolvers<ThreadSnapshot>()
    try {
      const session = snapshot().session!
      const one = snapshot({ session, items: [items.you('Hi')] })
      const two = snapshot({ threadId: 'th2', session, items: [items.you('Over here')] })
      let moved = false
      // Each thread's items as they are, and its head at once; the first's, once it moved, only when the test says.
      const getThread = vi.fn(async ({ threadId, limit }: { readonly threadId: string; readonly limit?: number }) => {
        const thread = threadId === two.threadId ? two : one
        if (limit !== 0) return thread
        return thread === one && moved ? slow.promise : { ...thread, items: [] }
      })
      const fake = fakeClient({ getThread })
      const seen: Array<string> = []
      const capture = shownOf('', seen)
      function TaskRead({ threadId }: { readonly threadId: string }) {
        return capture(useTask(threadId).snapshot)
      }
      const services = servicesFor(fake.client)
      const view = render(
        <ServicesProvider value={services}>
          <TaskRead threadId={one.threadId} />
        </ServicesProvider>,
      )
      await screen.findByText(`Idle:${one.items[0]?.id}:`)
      moved = true
      act(() => fake.emit(changed('provider_session', 's1', one.threadId)))
      await vi.advanceTimersByTimeAsync(50)
      view.rerender(
        <ServicesProvider value={services}>
          <TaskRead threadId={two.threadId} />
        </ServicesProvider>,
      )
      await screen.findByText(`Idle:${two.items[0]?.id}:`)
      const answered = { ...items.says('Answered'), id: 'answered' }
      act(() => fake.emitItem(changed('thread_item', answered.id, two.threadId), answered))
      await waitFor(() => expect(screen.getByText(/^Idle:/).textContent).toBe(`Idle:${two.items[0]?.id},${answered.id}:`))
    } finally {
      slow.resolve(snapshot())
      vi.useRealTimers()
    }
  })
})
