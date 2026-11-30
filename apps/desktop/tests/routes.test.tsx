import { createMemoryHistory, createRoute, createRouter, RouterProvider } from '@tanstack/react-router'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { ChangedFile, ThreadSnapshot } from '@althar/contracts'

import { settingsRoute } from '../src/renderer/features/settings/route'
import { startRoute } from '../src/renderer/features/start/route'
import { taskRoute } from '../src/renderer/features/task/route'
import { projectRoute } from '../src/renderer/features/project/route'
import { keptFrom } from '../src/renderer/features/tabs/tabs'
import { keys } from '../src/renderer/data/reads'
import { ServicesProvider } from '../src/renderer/data/services'
import { rootRoute } from '../src/renderer/root'
import { automationsSnapshot, card, coordinatorSnapshot, fakeClient, items, project, snapshot } from './fixtures'
import { servicesFor } from './render'

/*
 * The app's own routes, under its tabs: what the window does going from one
 * place to another, which a single screen's test can't see.
 */

const file: ChangedFile = { path: 'src/checkout.ts', from: null, status: 'modified', add: 4, del: 1, binary: false, uncommitted: false }

/** A task's thread, in a project, ready or under way, with something changed either way. */
const taskIn = (threadId: string, projectId: string, title: string, phase: 'ready' | 'running'): ThreadSnapshot => {
  const base = snapshot()
  return {
    ...base,
    threadId,
    project: { id: projectId, name: projectId },
    task: { ...base.task, id: `t-${threadId}`, title, phase, files: [file], commits: 1 },
  }
}

beforeEach(() => window.localStorage.clear())

describe('going from one task to another', () => {
  it('reads the second afresh: its own face, and the way back to its own project', async () => {
    // The second answers only when the test says, so the window is seen in between.
    let answer: (snapshot: ThreadSnapshot) => void = () => undefined
    const second = new Promise<ThreadSnapshot>((resolve) => {
      answer = resolve
    })
    const getThread = vi.fn(async (threadId: string) => (threadId === 'tha' ? taskIn('tha', 'p1', 'Ready one', 'ready') : second))
    const { client } = fakeClient({
      getThread,
      listProjects: vi.fn(async () => ({ cursor: 3, projects: [project, { ...project, id: 'p2', name: 'halyard', slug: 'halyard' }] })),
    })
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([taskRoute]),
      history: createMemoryHistory({ initialEntries: ['/threads/tha'] }),
      context: { client, cache: services.cache },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    // Ready, the first opens on what it made.
    expect(await screen.findByRole('article', { name: 'Ready one' })).toBeTruthy()

    act(() => router.history.push('/threads/thb'))
    // Until the second is read, nothing of the first stands in for it: after a glance, the place's outline shows.
    await waitFor(() => expect(screen.queryByRole('article', { name: 'Ready one' })).toBeNull())
    act(() => answer(taskIn('thb', 'p2', 'Running one', 'running')))

    // Under way, the second opens on its conversation, though the first had opened on its outputs.
    expect(await screen.findByRole('region', { name: 'Thread' })).toBeTruthy()
    expect(screen.queryByRole('article', { name: 'Running one' })).toBeNull()
    // Its way back goes to its own project, over its own title, and that project's tab to it, not to the first.
    expect(await screen.findByRole('button', { name: 'Back to p2' })).toBeTruthy()
    expect(screen.getByRole('heading', { name: 'Running one' })).toBeTruthy()
    await waitFor(() =>
      expect(keptFrom(window.localStorage.getItem('althar.tabs'))?.places.p2).toEqual({ kind: 'thread', threadId: 'thb' }),
    )
    expect(keptFrom(window.localStorage.getItem('althar.tabs'))?.places.p1).not.toEqual({ kind: 'thread', threadId: 'thb' })
  })
})

describe('a coordinator’s thread', () => {
  it('opens as its project’s conversation, as a question the coordinator asks does from the home or a notification', async () => {
    const getThread = vi.fn(async () => snapshot())
    const { client } = fakeClient({
      getThread,
      listProjects: vi.fn(async () => ({ cursor: 3, projects: [{ ...project, coordinatorThreadId: 'thc' }] })),
    })
    const services = servicesFor(client)
    const projectRoute = createRoute({
      getParentRoute: () => rootRoute,
      path: '/projects/$projectId',
      validateSearch: (search: Record<string, unknown>) => ({ room: String(search.room) }),
      component: () => <p>{`project ${projectRoute.useParams().projectId} ${projectRoute.useSearch().room}`}</p>,
    })
    const router = createRouter({
      routeTree: rootRoute.addChildren([taskRoute, projectRoute]),
      history: createMemoryHistory({ initialEntries: ['/threads/thc'] }),
      context: { client, cache: services.cache },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    expect(await screen.findByText(`project ${project.id} talk`)).toBeTruthy()
    expect(getThread).not.toHaveBeenCalled()
  })
})

describe('back from a task', () => {
  it('opened from a card in the conversation, goes back to the conversation, not to an automation opened before', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => taskIn('th1', 'p1', 'Add a retry', 'running')),
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.card(card({ phase: 'running', plan: null }), 'c0')] })),
      getAutomations: vi.fn(async () => automationsSnapshot()),
    })
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([taskRoute, projectRoute]),
      // An automation open in Automations, as its address keeps it.
      history: createMemoryHistory({ initialEntries: ['/projects/p1?room=automations&automation=auto1'] }),
      context: { client, cache: services.cache },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    expect(await screen.findByText('What it does')).toBeTruthy()
    // To the conversation and the board, and into the task from its card there.
    await userEvent.click(within(screen.getByRole('radiogroup', { name: 'View' })).getByRole('radio', { name: 'Tasks' }))
    const talk = await screen.findByRole('region', { name: 'Conversation' })
    await userEvent.click(await within(talk).findByRole('button', { name: 'Open task' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/threads/th1'))

    await userEvent.click(await screen.findByRole('button', { name: 'Back to p1' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/projects/p1'))
    // Settled, nothing puts Automations back in its address: it is on the conversation it was opened from.
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)))
    expect(router.state.location.search).toEqual({})
    expect(screen.queryByText('What it does')).toBeNull()
    expect(await screen.findByRole('region', { name: 'Conversation' })).toBeTruthy()
    // Automations, when the person goes there, still has the automation they had open.
    await userEvent.click(within(screen.getByRole('radiogroup', { name: 'View' })).getByRole('radio', { name: 'Automations' }))
    expect(await screen.findByText('What it does')).toBeTruthy()
  })
})

describe('opening the settings', () => {
  const settingsAt = (path: string) => {
    const { client } = fakeClient()
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([settingsRoute]),
      history: createMemoryHistory({ initialEntries: [path] }),
      context: { client, cache: services.cache },
    })
    return { client, cache: services.cache, router }
  }

  it('reads the skills before their section shows, and only for it', async () => {
    const skills = settingsAt('/settings/skills')
    await skills.router.load()
    expect(skills.client.listSkills).toHaveBeenCalledTimes(1)
    expect(skills.cache.getQueryData(keys.skills)).toEqual(await skills.client.listSkills())

    const agents = settingsAt('/settings/agents')
    await agents.router.load()
    expect(agents.client.listSkills).not.toHaveBeenCalled()
  })
})

describe('opening the home', () => {
  it('draws projects while agent checks have not answered', async () => {
    const { client } = fakeClient({
      status: vi.fn(() => new Promise<never>(() => {})),
      listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })),
    })
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([startRoute]),
      history: createMemoryHistory({ initialEntries: ['/'] }),
      context: { client, cache: services.cache },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    expect(await screen.findByRole('complementary', { name: 'Projects' })).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
  })
})
