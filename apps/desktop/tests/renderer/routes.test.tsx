import { createMemoryHistory, createRoute, createRouter, RouterProvider } from '@tanstack/react-router'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { ChangedFile, ThreadSnapshot } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import { settingsRoute } from '../../src/renderer/features/settings/route'
import { startRoute } from '../../src/renderer/features/start/route'
import { taskRoute } from '../../src/renderer/features/task/route'
import { projectRoute } from '../../src/renderer/features/project/route'
import { keptStoreOf } from '../../src/renderer/features/tabs/kept'
import { originStoreOf } from '../../src/renderer/features/task/origin'
import { keptFrom } from '../../src/renderer/features/tabs/tabs'
import { keys, reads } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { rootRoute } from '../../src/renderer/root'
import { automationsSnapshot, card, coordinatorSnapshot, fakeClient, items, project, snapshot } from '../fixtures'
import { servicesFor } from '../render'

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
    const getThread = vi.fn(async ({ threadId }: { threadId: string }) =>
      threadId === 'tha' ? taskIn('tha', 'p1', 'Ready one', 'ready') : second,
    )
    const { client } = fakeClient({
      getThread,
      listProjects: vi.fn(async () => ({ cursor: 3, projects: [project, { ...project, id: 'p2', name: 'halyard', slug: 'halyard' }] })),
    })
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([taskRoute]),
      history: createMemoryHistory({ initialEntries: ['/threads/tha'] }),
      context: { client, cache: services.cache, synced: services.synced },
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
  it('opens as its project’s conversation, as a question the coordinator asks does from the workspace or a notification', async () => {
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
      context: { client, cache: services.cache, synced: services.synced },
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
  const windowAt = (path: string, phase: () => 'ready' | 'running' = () => 'running', taking = 0) => {
    const { client } = fakeClient({
      getThread: vi.fn(async ({ threadId }: { threadId: string }) => {
        await new Promise((resolve) => setTimeout(resolve, taking))
        return threadId === 'th9' ? taskIn('th9', 'p2', 'Halyard’s', 'running') : taskIn('th1', 'p1', 'Add a retry', phase())
      }),
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.card(card({ phase: 'running', plan: null }), 'c0')] })),
      getAutomations: vi.fn(async () => automationsSnapshot()),
      listProjects: vi.fn(async () => ({ cursor: 3, projects: [project, { ...project, id: 'p2', name: 'halyard', slug: 'halyard' }] })),
    })
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([startRoute, settingsRoute, taskRoute, projectRoute]),
      history: createMemoryHistory({ initialEntries: [path] }),
      context: { client, cache: services.cache, synced: services.synced },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    const settled = () => act(() => new Promise((resolve) => setTimeout(resolve, 50)))
    /** Into a task, as a press anywhere in the project does, and back by its crumb. */
    const intoAndBack = async (threadId: string, back: string) => {
      await act(() => router.navigate({ to: '/threads/$threadId', params: { threadId } }))
      await userEvent.click(await screen.findByRole('button', { name: `Back to ${back}` }))
      await waitFor(() => expect(router.state.location.pathname).not.toBe(`/threads/${threadId}`))
      await settled()
    }
    const views = () => within(screen.getByRole('radiogroup', { name: 'View' }))
    return { client, cache: services.cache, router, settled, intoAndBack, views }
  }

  it('shows a task drawn ahead as the person reached for it as it was drawn, not drawn again', async () => {
    const { client, cache, router } = windowAt('/')
    await waitFor(() => expect(router.state.resolvedLocation?.pathname).toBe('/'))
    await act(() => cache.prefetchQuery(reads(client).thread('th1')))
    act(() => keptStoreOf(client).prepare({ kind: 'thread', threadId: 'th1' }))
    const hidden = (element: Element) => element.closest('[style*="display: none"]') !== null
    // Drawn, and hidden: before it is opened, its way back is to its own project.
    const back = await screen.findByRole('button', { name: 'Back to p1', hidden: true })
    expect(hidden(back)).toBe(true)
    await act(() => router.navigate({ to: '/threads/$threadId', params: { threadId: 'th1' } }))
    // Opened from the workspace, the same button, shown, goes back there.
    expect(await screen.findByRole('button', { name: 'Back to Home' })).toBe(back)
    expect(hidden(back)).toBe(false)
  })

  it('opens a task drawn ahead on what it would open on now: drawn at work, ready since, on its outputs', async () => {
    const { client, cache, router } = windowAt('/')
    await waitFor(() => expect(router.state.resolvedLocation?.pathname).toBe('/'))
    await act(() => cache.prefetchQuery(reads(client).thread('th1')))
    act(() => keptStoreOf(client).prepare({ kind: 'thread', threadId: 'th1' }))
    const conversation = await screen.findByRole('radio', { name: /Conversation/, hidden: true })
    expect(conversation.getAttribute('aria-checked')).toBe('true')
    // Ready while the person still rests on it, as the feed says.
    act(() => void cache.setQueryData(reads(client).thread('th1').queryKey, taskIn('th1', 'p1', 'Add a retry', 'ready')))
    await act(() => router.navigate({ to: '/threads/$threadId', params: { threadId: 'th1' } }))
    expect((await screen.findByRole('radio', { name: /Outputs/ })).getAttribute('aria-checked')).toBe('true')
  })

  it('opens a task read ahead, and out of date since, on what it is now: ready since, on its outputs', async () => {
    let phase: 'ready' | 'running' = 'running'
    // Each read takes a moment, as the runtime's do: what the window holds would show first.
    const { client, cache, router } = windowAt('/', () => phase, 100)
    await waitFor(() => expect(router.state.resolvedLocation?.pathname).toBe('/'))
    // Read as the person reached for it, at work; ready since, as the feed says, and read again only as it opens.
    await act(() => cache.prefetchQuery(reads(client).thread('th1')))
    phase = 'ready'
    await act(() => cache.invalidateQueries({ queryKey: reads(client).thread('th1').queryKey, refetchType: 'none' }))
    await act(() => router.navigate({ to: '/threads/$threadId', params: { threadId: 'th1' } }))
    expect((await screen.findByRole('radio', { name: /Outputs/ })).getAttribute('aria-checked')).toBe('true')
  })

  it('opened from a card in the conversation, goes back to the conversation, not to an automation opened before', async () => {
    // An automation open in Automations, as its address keeps it.
    const { router, settled, views } = windowAt('/projects/p1?room=automations&automation=auto1')
    expect(await screen.findByText('What it does')).toBeTruthy()
    // To the conversation and the board, and into the task from its card there.
    await userEvent.click(views().getByRole('radio', { name: 'Tasks' }))
    const talk = await screen.findByRole('region', { name: 'Conversation' })
    await userEvent.click(await within(talk).findByRole('button', { name: 'Open task' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/threads/th1'))

    await userEvent.click(await screen.findByRole('button', { name: 'Back to p1' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/projects/p1'))
    // Settled, nothing puts Automations back in its address: it is on the conversation it was opened from, the automation
    // kept for when the person goes back to Automations.
    await settled()
    expect(router.state.location.search).toEqual({ room: Room.Both, automation: 'auto1' })
    expect(screen.queryByText('What it does')).toBeNull()
    expect(await screen.findByRole('region', { name: 'Conversation' })).toBeTruthy()
    await userEvent.click(views().getByRole('radio', { name: 'Automations' }))
    expect(await screen.findByText('What it does')).toBeTruthy()
  })

  it('opened from an automation’s page, the board or Artifacts, goes back to that view, its address with it', async () => {
    const { router, intoAndBack, views } = windowAt('/projects/p1?room=automations&automation=auto1')
    expect(await screen.findByText('What it does')).toBeTruthy()
    // From the automation's page, back to it, and its address says so, so a reload opens on it too.
    await intoAndBack('th1', 'p1')
    expect(router.state.location.search).toEqual({ room: Room.Automations, automation: 'auto1' })
    expect(screen.getByText('What it does')).toBeTruthy()

    // From the board alone: the board alone, Automations gone from the address.
    await userEvent.click(views().getByRole('radio', { name: 'Tasks' }))
    await screen.findByRole('region', { name: 'Conversation' })
    ;(document.activeElement as HTMLElement | null)?.blur()
    await userEvent.keyboard('c')
    await waitFor(() => expect(screen.queryByRole('region', { name: 'Conversation' })).toBeNull())
    await intoAndBack('th1', 'p1')
    expect(router.state.location.search).toEqual({ room: Room.Board, automation: 'auto1' })
    expect(screen.queryByRole('region', { name: 'Conversation' })).toBeNull()
    expect(views().getByRole('radio', { name: 'Tasks', checked: true })).toBeTruthy()

    // From Artifacts: Artifacts.
    await userEvent.click(views().getByRole('radio', { name: 'Artifacts' }))
    await intoAndBack('th1', 'p1')
    expect(views().getByRole('radio', { name: 'Artifacts', checked: true })).toBeTruthy()
  })

  it('goes back to the view it was opened from, though the project went to another since and the task came back by its tab', async () => {
    const { client, router, settled, views } = windowAt('/projects/p1')
    await screen.findByRole('region', { name: 'Conversation' })
    // From kestrel's conversation into halyard's task, as the window's search does.
    await act(() => router.navigate({ to: '/threads/$threadId', params: { threadId: 'th9' } }))
    await screen.findByRole('button', { name: 'Back to kestrel' })
    // Kestrel, by its tab, goes to Automations; then halyard's tab opens on its task.
    await act(() => router.navigate({ to: '/projects/$projectId', params: { projectId: 'p1' } }))
    await userEvent.click(
      await within(await screen.findByRole('radiogroup', { name: 'View' })).findByRole('radio', { name: 'Automations' }),
    )
    await screen.findByRole('heading', { name: 'Automations' })
    originStoreOf(client).byTab('th9')
    await act(() => router.navigate({ to: '/threads/$threadId', params: { threadId: 'th9' } }))
    await userEvent.click(await screen.findByRole('button', { name: 'Back to kestrel' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/projects/p1'))
    await settled()
    expect(await screen.findByRole('region', { name: 'Conversation' })).toBeTruthy()
    expect(views().getByRole('radio', { name: 'Tasks', checked: true })).toBeTruthy()
  })

  it('opened from an automation’s page, goes back to it though the project’s screen was let go meanwhile', async () => {
    const { client, router, settled } = windowAt('/projects/p1?room=automations&automation=auto1')
    expect(await screen.findByText('What it does')).toBeTruthy()
    await act(() => router.navigate({ to: '/threads/$threadId', params: { threadId: 'th1' } }))
    await screen.findByRole('button', { name: 'Back to p1' })
    // The window lets the project's screen go, as it does past the last few projects.
    act(() => keptStoreOf(client).keepOnly(() => false))
    await userEvent.click(screen.getByRole('button', { name: 'Back to p1' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/projects/p1'))
    await settled()
    expect(router.state.location.search).toEqual({ room: Room.Automations, automation: 'auto1' })
    expect(await screen.findByText('What it does')).toBeTruthy()
  })

  it('opened from the workspace, or from another project, goes back there, saying so', async () => {
    const { router, intoAndBack } = windowAt('/')
    await waitFor(() => expect(router.state.resolvedLocation?.pathname).toBe('/'))
    await intoAndBack('th1', 'Home')
    expect(router.state.location.pathname).toBe('/')

    // From kestrel, into halyard's task, as the window's search does: back to kestrel.
    await act(() => router.navigate({ to: '/projects/$projectId', params: { projectId: 'p1' } }))
    await intoAndBack('th9', 'kestrel')
    expect(router.state.location.pathname).toBe('/projects/p1')

    // Opened over the settings, as a notification does: back to its own project.
    await act(() => router.navigate({ to: '/settings/$section', params: { section: 'agents' } }))
    await intoAndBack('th9', 'p2')
    expect(router.state.location.pathname).toBe('/projects/p2')
  })
})

describe('opening the settings', () => {
  const settingsAt = (path: string) => {
    const { client } = fakeClient()
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([settingsRoute]),
      history: createMemoryHistory({ initialEntries: [path] }),
      context: { client, cache: services.cache, synced: services.synced },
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

describe('opening the workspace', () => {
  it('draws projects while agent checks have not answered', async () => {
    const { client } = fakeClient({
      status: vi.fn(() => new Promise<never>(() => {})),
      listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })),
    })
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([startRoute]),
      history: createMemoryHistory({ initialEntries: ['/'] }),
      context: { client, cache: services.cache, synced: services.synced },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    expect(await screen.findByRole('complementary', { name: 'Projects' })).toBeTruthy()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('keeps the person’s chats with no project once the last project is gone: the workspace, not the welcome, and a chat opens', async () => {
    const place = 'proj_here'
    const chat = { ...card(), taskId: 'c1', title: 'Why is my Mac slow?', scratch: true, phase: 'ready', threadId: 'th_c1' }
    const { client } = fakeClient({
      listProjects: vi.fn(async () => ({ cursor: 3, projects: [] })),
      getMachine: vi.fn(async () => ({
        system: 'macOS 26.1',
        cores: 8,
        memory: 32 * 1024 ** 3,
        disk: null,
        git: '2.43.0',
        chats: { projectId: place, computer: 'This Mac' },
      })),
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [chat as never], calls: [], settledTotal: 0 })),
      getPins: vi.fn(async () => []),
      getThread: vi.fn(async ({ threadId }: { threadId: string }) =>
        snapshot({
          threadId,
          project: { id: place, name: 'This Mac' },
          task: { ...snapshot().task, id: 'c1', title: 'Why is my Mac slow?', scratch: true, phase: 'ready' },
          items: [items.you('Why is my Mac slow?'), items.says('Spotlight is indexing a large folder.')],
        }),
      ),
    })
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([startRoute]),
      history: createMemoryHistory({ initialEntries: ['/'] }),
      context: { client, cache: services.cache, synced: services.synced },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    const chats = within(await screen.findByRole('region', { name: 'Chats' }))
    await userEvent.click(chats.getByRole('button', { name: /^Why is my Mac slow\?/ }))
    expect(await screen.findByText('Spotlight is indexing a large folder.')).toBeTruthy()
    expect(screen.getByRole('heading', { level: 2, name: 'Why is my Mac slow?' })).toBeTruthy()
  })
})

describe('a chat’s thread reached in a window that holds none of it', () => {
  it('opens on the home, among the chats, once its thread is read', async () => {
    const place = 'proj_here'
    const { client } = fakeClient({
      listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })),
      getMachine: vi.fn(async () => ({
        system: 'macOS 26.1',
        cores: 8,
        memory: 32 * 1024 ** 3,
        disk: null,
        git: '2.43.0',
        chats: { projectId: place, computer: 'This Mac' },
      })),
      getBoard: vi.fn(async ({ projectId }: { projectId: string }) => ({
        cursor: 1,
        tasks:
          projectId === place
            ? [{ ...card(), taskId: 'c1', title: 'Why is my Mac slow?', scratch: true, phase: 'ready', threadId: 'th_c1' } as never]
            : [],
        calls: [],
        settledTotal: 0,
      })),
      getPins: vi.fn(async () => []),
      getThread: vi.fn(async ({ threadId }: { threadId: string }) =>
        snapshot({
          threadId,
          project: { id: place, name: 'This Mac' },
          task: { ...snapshot().task, id: 'c1', title: 'Why is my Mac slow?', scratch: true, phase: 'ready' },
          items: [items.you('Why is my Mac slow?'), items.says('Spotlight is indexing a large folder.')],
        }),
      ),
    })
    const services = servicesFor(client)
    const router = createRouter({
      routeTree: rootRoute.addChildren([startRoute, taskRoute]),
      history: createMemoryHistory({ initialEntries: ['/threads/th_c1'] }),
      context: { client, cache: services.cache, synced: services.synced },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    await waitFor(() => expect(router.state.location.search).toEqual({ chat: 'c1' }))
    expect(router.state.location.pathname).toBe('/')
    expect(await screen.findByRole('heading', { level: 2, name: 'Why is my Mac slow?' })).toBeTruthy()
  })
})
