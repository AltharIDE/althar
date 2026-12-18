import { createMemoryHistory, RouterProvider } from '@tanstack/react-router'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { BoardSnapshot, BoardTask, HomeCall, HomeSnapshot, Machine } from '@althar/contracts'

import { keys } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { makeRouter, PENDING } from '../../src/renderer/router'
import { pendingText } from '../../src/renderer/shared/window/Pending'
import { card, changed, fakeClient, home, items, snapshot } from '../fixtures'
import { servicesFor } from '../render'

/*
 * Going back to the home is instant, as going back to a project's tab is:
 * the home the window holds shows at once, the same screen the person left,
 * never the outline of one being read, and what changed while they were
 * away is read behind it and shows as it lands. Only the very first time,
 * before the window has read the home at all, does a slow read show the outline.
 */

const permission: HomeCall = {
  id: 'a1',
  kind: 'permission',
  title: 'Run npm publish',
  reason: 'Deploying or publishing always asks.',
  command: 'npm publish',
  stuck: null,
  createdAt: '2026-10-07T09:10:00.000Z',
  projectId: 'p1',
  taskId: 't3',
  threadId: 'th3',
  taskTitle: 'Ship it',
  taskSlug: 'ship-it',
}

/** A read the test answers when it says, as a busy runtime's. */
const later = <T,>() => {
  let answer: (value: T) => void = () => undefined
  const promise = new Promise<T>((resolve) => {
    answer = resolve
  })
  return { promise, answer: (value: T) => answer(value) }
}

const glance = () => new Promise((resolve) => setTimeout(resolve, PENDING.after + 100))

const projectsAside = () => screen.queryByRole('complementary', { name: 'Projects' })

beforeEach(() => window.localStorage.clear())

describe('going back to the home', () => {
  it('shows the home it holds at once, never the outline, and takes what changed as it lands', async () => {
    const getHome = vi.fn(async (_request?: { readonly cached?: boolean }): Promise<HomeSnapshot> => home({ calls: [permission] }))
    const { client, emit } = fakeClient({ getHome })
    const services = servicesFor(client)
    const router = makeRouter({ client, cache: services.cache, synced: services.synced }, createMemoryHistory({ initialEntries: ['/'] }))
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    const shown = await screen.findByRole('complementary', { name: 'Projects' })
    expect(await screen.findByRole('article', { name: 'Run npm publish' })).toBeTruthy()

    // To a task; leaving, the home tells the runtime, and is read again from then.
    act(() => router.history.push('/threads/th1'))
    await waitFor(() => expect(projectsAside()).toBeNull())
    await waitFor(() => expect(client.leftHome).toHaveBeenCalled())
    await waitFor(() => expect(services.cache.isFetching()).toBe(0))

    // Meanwhile another call came to wait on the person, on its task's card: the home is out of date, and the runtime is
    // slow to read it again.
    const slow = later<HomeSnapshot>()
    getHome.mockImplementation(() => slow.promise)
    await act(() => services.cache.invalidateQueries({ queryKey: keys.home, refetchType: 'none' }))
    act(() => emit(changed('card', 't3', 'th3', 'p1')))
    // The window's own reads of it, not the store's fake workspace's.
    const reads = () => getHome.mock.calls.filter(([request]) => request?.cached === true).length
    const read = reads()

    act(() => router.history.push('/'))
    // The very screen the person left, at once: scrolled where it was.
    await waitFor(() => expect(projectsAside()).toBe(shown))
    await act(glance)
    expect(screen.queryByRole('status', { name: pendingText.home })).toBeNull()
    expect(projectsAside()).toBe(shown)
    // Read again behind it.
    expect(reads()).toBe(read + 1)

    // What changed shows as the read lands: both calls now need the person.
    expect(screen.getByRole('article', { name: 'Run npm publish' })).toBeTruthy()
    expect(screen.queryByRole('article', { name: 'Write outside the worktree' })).toBeNull()
    act(() => slow.answer(home({ calls: [permission, { ...permission, id: 'a2', title: 'Write outside the worktree', command: null }] })))
    expect(await screen.findByRole('article', { name: 'Write outside the worktree' })).toBeTruthy()
  })

  it('shows the outline only the first time, while the home has never been read', async () => {
    const slow = later<HomeSnapshot>()
    const { client } = fakeClient({ getHome: vi.fn(() => slow.promise) })
    const services = servicesFor(client)
    const router = makeRouter({ client, cache: services.cache, synced: services.synced }, createMemoryHistory({ initialEntries: ['/'] }))
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    expect(await screen.findByRole('status', { name: pendingText.home })).toBeTruthy()
    act(() => slow.answer(home()))
    expect(await screen.findByRole('complementary', { name: 'Projects' })).toBeTruthy()
    expect(screen.queryByRole('status', { name: pendingText.home })).toBeNull()
  })
})

describe('a chat open in the home', () => {
  const HERE = 'proj_here'
  const machine: Machine = {
    system: 'macOS 26.1',
    cores: 8,
    memory: 32 * 1024 ** 3,
    disk: null,
    git: '2.43.0',
    chats: { projectId: HERE, computer: 'This Mac' },
  }
  const chat = {
    ...card(),
    taskId: 'c1',
    threadId: 'th_c1',
    title: 'Why is my Mac slow?',
    phase: 'ready',
    scratch: true,
    state: 'open',
    createdAt: '2026-12-01T09:00:00.000Z',
    settledAt: null,
    changed: null,
    here: [],
    latest: { at: '2026-12-01T09:01:00.000Z', by: 'lead', said: 'Spotlight is indexing a large folder.' },
  } as BoardTask
  const board = (tasks: ReadonlyArray<BoardTask>): BoardSnapshot => ({ cursor: 1, tasks, calls: [], settledTotal: 0 })
  const tab = (name: string) =>
    within(screen.getByRole('navigation', { name: 'Projects' })).getByRole('button', { name: new RegExp(`^${name}`) })

  it('is kept in the address, goes back by its crumb and the Home tab, and opens from its thread’s address', async () => {
    const { client } = fakeClient({
      getMachine: vi.fn(async () => machine),
      getBoard: vi.fn(async ({ projectId }: { projectId: string }) => board(projectId === HERE ? [chat] : [])),
      getThread: vi.fn(async ({ threadId }: { threadId: string }) =>
        snapshot({
          threadId,
          project: { id: HERE, name: 'This Mac' },
          task: { ...snapshot().task, id: 'c1', title: 'Why is my Mac slow?', scratch: true, phase: 'ready' },
          items: [items.you('Why is my Mac slow?'), items.says('Spotlight is indexing a large folder.')],
        }),
      ),
    })
    const services = servicesFor(client)
    const router = makeRouter(
      { client, cache: services.cache, synced: services.synced },
      createMemoryHistory({ initialEntries: ['/?chat=c1'] }),
    )
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    // Opened by the address.
    expect(await screen.findByText('Spotlight is indexing a large folder.')).toBeTruthy()

    // Its crumb: the home, bare.
    await userEvent.click(screen.getByRole('button', { name: /^Back to Home/ }))
    await waitFor(() => expect(router.state.location.search).toEqual({}))
    expect(await screen.findByRole('textbox', { name: 'Ask anything' })).toBeTruthy()

    // Its thread's address, as Needs you, ⌘K or a notification reach it, opens it in the home.
    act(() => router.history.push('/threads/th_c1'))
    await waitFor(() => expect(router.state.location.search).toEqual({ chat: 'c1' }))
    expect(router.state.location.pathname).toBe('/')
    expect(await screen.findByText('Spotlight is indexing a large folder.')).toBeTruthy()

    // Elsewhere, then the Home tab: the chat as it was left.
    act(() => router.history.push('/projects/p1'))
    await waitFor(() => expect(router.state.location.pathname).toBe('/projects/p1'))
    await userEvent.click(tab('Home'))
    await waitFor(() => expect(router.state.location.search).toEqual({ chat: 'c1' }))
    expect(router.state.location.pathname).toBe('/')

    // The Home tab, pressed on the home, is the way back.
    await userEvent.click(tab('Home'))
    await waitFor(() => expect(router.state.location.search).toEqual({}))
    expect(await screen.findByRole('textbox', { name: 'Ask anything' })).toBeTruthy()
  })
})
