import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useRouterState,
} from '@tanstack/react-router'
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { HomeCall, HomeSnapshot, HomeTask, ProjectSummary } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import { GATHER } from '../../../../src/renderer/data/feed'
import { draftsOf } from '../../../../src/renderer/features/newProject/draft'
import { TabsFrame, useLastRoom, useNewTab, useVisit } from '../../../../src/renderer/features/tabs/TabsFrame'
import { glanceOf, memoryOf } from '../../../../src/renderer/features/tabs/useLoad'
import { brandOf } from '../../../../src/renderer/shared/models/agents'
import { moved } from '../../../../src/renderer/features/tabs/store'
import { afterClosing, beside, byNumber, firstOpen, keptFrom, whereOf } from '../../../../src/renderer/features/tabs/tabs'
import type { Host } from '../../../../src/renderer/data/Services'
import { forgetHiddenUpdates } from '../../../../src/renderer/features/updates/hidden'
import { forgetPressed } from '../../../../src/renderer/shared/computers/workerUpdates'
import { card, changed, fakeClient, fakeHost, home, load, onLinuxWorkspace, project, remoteConnection } from '../../../fixtures'
import { withServices } from '../../../render'

const halyard: ProjectSummary = { ...project, id: 'p2', name: 'halyard', slug: 'halyard', running: 0, working: 0, yours: 0 }
const tessera: ProjectSummary = { ...project, id: 'p3', name: 'tessera', slug: 'tessera', running: 0, working: 0, yours: 2 }

/**
 * The home's cards for what the projects list counts: a coordinator's call for
 * each thing waiting. A tab's dot counts these as its board does; a test that
 * says the dot differs gives its own home.
 */
const homeOf = (projects: ReadonlyArray<ProjectSummary>): HomeSnapshot =>
  home({
    projects: [...projects],
    calls: projects.flatMap((one) =>
      Array.from({ length: one.yours }, (_, at): HomeCall => ({
        id: `${one.id}-call-${at}`,
        kind: 'question',
        title: `${one.name} asks`,
        reason: '',
        command: null,
        stuck: null,
        createdAt: `2026-10-14T09:0${at}:00.000Z`,
        taskId: null,
        threadId: `${one.id}-coordinator`,
        taskTitle: null,
        taskSlug: null,
        projectId: one.id,
      })),
    ),
  })

/* The app's places, with screens that only say where they are; a task's says its project, as the task screen does once it reads it. */
const THREADS: Readonly<Record<string, string>> = { th1: 'p1', th9: 'p2' }
function Where() {
  return <p data-testid="where">{useRouterState({ select: (state) => state.location.pathname })}</p>
}
function Thread() {
  const { threadId } = threadRoute.useParams()
  useVisit(threadId, THREADS[threadId])
  return <Where />
}
/* A project's screen names the view it was last on, as it opens on it, and changes view. */
function ProjectScreen() {
  const { projectId } = projectRoute.useParams()
  const [last, keep] = useLastRoom(projectId)
  return (
    <>
      <Where />
      <p data-testid="last">{last ?? 'none'}</p>
      <button type="button" onClick={() => keep(Room.Board)}>
        To the board
      </button>
    </>
  )
}
/* A new project's screen: made, under the id it was drawn with, or closed. */
function NewScreen({ projectId }: { projectId: () => string }) {
  const tab = useNewTab()
  return (
    <>
      <Where />
      <button type="button" onClick={() => tab.made(projectId())}>
        Made
      </button>
      <button type="button" onClick={tab.close}>
        Escape
      </button>
    </>
  )
}
const rootRoute = createRootRoute({
  component: () => (
    <TabsFrame>
      <Outlet />
    </TabsFrame>
  ),
})
const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: '/', component: Where })
const projectRoute = createRoute({ getParentRoute: () => rootRoute, path: '/projects/$projectId', component: ProjectScreen })
const threadRoute = createRoute({ getParentRoute: () => rootRoute, path: '/threads/$threadId', component: Thread })
let making = () => ''
const newRoute = createRoute({ getParentRoute: () => rootRoute, path: '/new', component: () => <NewScreen projectId={() => making()} /> })
const settingsRoute = createRoute({ getParentRoute: () => rootRoute, path: '/settings/$section', component: Where })
const altharRoute = createRoute({ getParentRoute: () => rootRoute, path: '/althar', component: Where })

const windowAt = (
  path: string,
  projects: ReadonlyArray<ProjectSummary> = [project, halyard, tessera],
  host: Host = fakeHost(),
  homeFor: (projects: ReadonlyArray<ProjectSummary>) => HomeSnapshot = homeOf,
  more: Parameters<typeof fakeClient>[0] = {},
) => {
  const router = createRouter({
    routeTree: rootRoute.addChildren([homeRoute, projectRoute, threadRoute, newRoute, settingsRoute, altharRoute]),
    history: createMemoryHistory({ initialEntries: [path] }),
  })
  const { client, emit } = fakeClient({
    listProjects: vi.fn(async () => ({ cursor: 3, projects })),
    getHome: vi.fn(async () => homeFor(projects)),
    ...more,
  })
  making = () => draftsOf(client).get()?.id ?? ''
  withServices(<RouterProvider router={router} />, client, host)
  const go = (to: string) => act(() => router.history.push(to))
  return { client, emit, go, router, host }
}

const nav = () => within(screen.getByRole('navigation', { name: 'Projects' }))
const tab = (name: string) => nav().getByRole('button', { name: new RegExp(`^${name}`) })
const where = () => screen.getByTestId('where').textContent
/** Each tab as it is read out: its name, then what goes on there. */
const names = () =>
  nav()
    .getAllByRole('listitem')
    .map((item) => {
      const [select] = within(item).getAllByRole('button')
      return [...(select?.childNodes ?? [])]
        .filter((node) => !(node instanceof HTMLElement && node.getAttribute('aria-hidden') === 'true'))
        .map((node) => node.textContent)
        .join('')
    })

beforeEach(() => window.localStorage.clear())

describe('the window’s tabs', () => {
  it('open with the projects where something goes on, and go back to where each was', async () => {
    const { go } = windowAt('/')
    // Kestrel runs a task; Tessera has a call and a ready task. Halyard is quiet, so it waits under the +.
    await waitFor(() =>
      expect(names()).toEqual(['Home, 2 calls wait on you', 'Althar', 'kestrel, work running', 'tessera, 2 calls wait on you']),
    )
    expect(tab('Home').getAttribute('aria-current')).toBe('page')

    // Into a task of Kestrel's, then home: Kestrel's tab goes back to the task.
    go('/threads/th1')
    await waitFor(() => expect(tab('kestrel').getAttribute('aria-current')).toBe('page'))
    await userEvent.click(tab('Home'))
    expect(where()).toBe('/')
    await userEvent.click(tab('kestrel'))
    expect(where()).toBe('/threads/th1')

    // The + gives Halyard a tab, at the end, and takes the window there.
    await userEvent.click(nav().getByRole('button', { name: 'Open a project' }))
    await userEvent.click(within(await screen.findByRole('menu')).getByRole('menuitem', { name: 'halyard' }))
    expect(where()).toBe('/projects/p2')
    expect(names()).toEqual(['Home, 2 calls wait on you', 'Althar', 'kestrel, work running', 'tessera, 2 calls wait on you', 'halyard'])

    // Kept for the next launch.
    expect(keptFrom(window.localStorage.getItem('althar.tabs'))).toEqual({
      open: ['p1', 'p3', 'p2'],
      places: { p1: { kind: 'thread', threadId: 'th1' }, p2: { kind: 'project' } },
    })
  })

  it('go by ⌘ and a number, and Control-Tab, and close to the next', async () => {
    // Its rules were a place of their own once: kept from then, its tab opens the project.
    window.localStorage.setItem('althar.tabs', JSON.stringify({ open: ['p1', 'p2', 'p3'], places: { p3: { kind: 'rules' } } }))
    windowAt('/projects/p2')
    await waitFor(() => expect(tab('halyard').getAttribute('aria-current')).toBe('page'))
    fireEvent.keyDown(window, { key: '1', metaKey: true })
    await waitFor(() => expect(where()).toBe('/'))
    fireEvent.keyDown(window, { key: '9', metaKey: true })
    await waitFor(() => expect(where()).toBe('/projects/p3'))
    fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true })
    await waitFor(() => expect(where()).toBe('/'))
    fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true, shiftKey: true })
    await waitFor(() => expect(where()).toBe('/projects/p3'))
    fireEvent.keyDown(window, { key: '2', metaKey: true })
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    // Typing a number isn't a shortcut, nor a number with no tab.
    fireEvent.keyDown(window, { key: '3' })
    fireEvent.keyDown(window, { key: '7', metaKey: true })
    expect(where()).toBe('/projects/p1')

    await userEvent.click(nav().getByRole('button', { name: 'Close kestrel' }))
    await waitFor(() => expect(where()).toBe('/projects/p2'))
    expect(nav().queryByRole('button', { name: /^kestrel/ })).toBeNull()
    // Closing one without the window leaves the window where it is.
    await userEvent.click(nav().getByRole('button', { name: 'Close tessera' }))
    expect(where()).toBe('/projects/p2')
    await userEvent.click(nav().getByRole('button', { name: 'Close halyard' }))
    await waitFor(() => expect(where()).toBe('/'))
  })

  it('reorder the projects’ tabs by key, keep the order for the next launch, and never move the home’s', async () => {
    window.localStorage.setItem('althar.tabs', JSON.stringify({ open: ['p1', 'p2', 'p3'], places: {} }))
    windowAt('/projects/p1')
    await waitFor(() => expect(tab('kestrel').getAttribute('aria-current')).toBe('page'))
    const order = () => keptFrom(window.localStorage.getItem('althar.tabs'))?.open
    // ⌥⇧→ moves the focused tab one place along.
    await userEvent.type(tab('kestrel'), '{Alt>}{Shift>}{ArrowRight}{/Shift}{/Alt}')
    await waitFor(() => expect(order()).toEqual(['p2', 'p1', 'p3']))
    expect(names().map((name) => name.replace(/, .*/, ''))).toEqual(['Home', 'Althar', 'halyard', 'kestrel', 'tessera'])
    // The last has nowhere further, and the first none before it: it stays after the home's.
    await userEvent.type(tab('tessera'), '{Alt>}{Shift>}{ArrowRight}{/Shift}{/Alt}')
    await userEvent.type(tab('halyard'), '{Alt>}{Shift>}{ArrowLeft}{/Shift}{/Alt}')
    expect(order()).toEqual(['p2', 'p1', 'p3'])
    // Plain arrows move nothing.
    await userEvent.type(tab('kestrel'), '{ArrowLeft}')
    expect(order()).toEqual(['p2', 'p1', 'p3'])
  })

  it('keep the tab that had the window while a task is read, give a project reached from anywhere a tab, and show its work as it changes', async () => {
    window.localStorage.setItem('althar.tabs', JSON.stringify({ open: ['p1'], places: {} }))
    const { go, client, emit } = windowAt('/projects/p1')
    await waitFor(() => expect(tab('kestrel').getAttribute('aria-current')).toBe('page'))
    // A task not read yet, of another project: the tab stays, then Halyard's opens once it is.
    go('/threads/th8')
    expect(tab('kestrel').getAttribute('aria-current')).toBe('page')
    go('/threads/th9')
    await waitFor(() => expect(tab('halyard').getAttribute('aria-current')).toBe('page'))

    const asked = [project, { ...halyard, yours: 3 }]
    vi.mocked(client.listProjects).mockResolvedValue({ cursor: 4, projects: asked })
    vi.mocked(client.getHome).mockResolvedValue(homeOf(asked))
    emit(changed('card', 't9'))
    await waitFor(() => expect(tab('halyard, 3 calls wait on you')).toBeTruthy())
    // What changes elsewhere doesn't read them again.
    const read = vi.mocked(client.listProjects).mock.calls.length
    emit(changed('thread_item', 'i1'))
    await act(() => new Promise((resolve) => setTimeout(resolve, GATHER * 2)))
    expect(client.listProjects).toHaveBeenCalledTimes(read)
  })

  it('keep a project’s dot dark while its work is running, though the projects list counts it ready', async () => {
    // fnt: three tasks whose last runs passed, but whose pull requests' checks run now. Its board shows them in Running; the
    // projects list counted them ready, and lit the dot with nothing in Needs you.
    const fnt: ProjectSummary = { ...project, id: 'p4', name: 'fnt', slug: 'fnt', running: 3, working: 3, yours: 3 }
    const running = Array.from({ length: 3 }, (_, at): HomeTask => ({
      ...card(),
      taskId: `t${at}`,
      threadId: `th${at}`,
      title: `Work ${at}`,
      phase: 'running',
      state: 'open',
      createdAt: '2026-10-14T09:00:00.000Z',
      settledAt: null,
      changed: null,
      here: [],
      projectId: fnt.id,
    }))
    windowAt('/', [fnt], fakeHost(), (projects) => home({ projects: [...projects], tasks: running }))
    // Its work runs, so its tab says so; nothing waits on the person, so the tab has no dot and the home counts none.
    await waitFor(() => expect(names()).toEqual(['Home', 'Althar', 'fnt, work running']))
  })

  it('forget projects removed since, and open the busy ones when none of what was kept is left', async () => {
    window.localStorage.setItem('althar.tabs', JSON.stringify({ open: ['gone', 'p2'], places: { gone: { kind: 'project' } } }))
    windowAt('/')
    await waitFor(() => expect(names()).toEqual(['Home, 2 calls wait on you', 'Althar', 'halyard']))
    await waitFor(() => expect(keptFrom(window.localStorage.getItem('althar.tabs'))).toEqual({ open: ['p2'], places: {} }))
  })

  it('open the busy projects when none of the tabs kept is a project any more', async () => {
    window.localStorage.setItem('althar.tabs', JSON.stringify({ open: ['gone', 'also-gone'], places: {} }))
    windowAt('/')
    await waitFor(() =>
      expect(names()).toEqual(['Home, 2 calls wait on you', 'Althar', 'kestrel, work running', 'tessera, 2 calls wait on you']),
    )
  })

  it('remember the view each project was last on, to open on it again back from a task', async () => {
    const { go } = windowAt('/projects/p1')
    await waitFor(() => expect(screen.getByTestId('last').textContent).toBe('none'))
    await userEvent.click(await screen.findByRole('button', { name: 'To the board' }))
    go('/threads/th1')
    await waitFor(() => expect(tab('kestrel').getAttribute('aria-current')).toBe('page'))
    go('/projects/p1')
    await waitFor(() => expect(screen.getByTestId('last').textContent).toBe('board'))
    expect(keptFrom(window.localStorage.getItem('althar.tabs'))?.rooms).toEqual({ p1: 'board' })
    // Another project hasn't been on one.
    go('/projects/p2')
    await waitFor(() => expect(screen.getByTestId('last').textContent).toBe('none'))
  })

  it('on another computer’s home with no projects, the welcome is under Home, and ⌘N goes from it into New project, which has its tab', async () => {
    const { client } = windowAt('/', [], fakeHost(), homeOf, { connection: remoteConnection() })
    // No projects there: its welcome under the window's bar, with Home, the gear and the home. Althar's own tab is this
    // computer's window's.
    await waitFor(() => expect(names()).toEqual(['Home']))
    expect(screen.getByRole('button', { name: /^Althar settings/ })).toBeTruthy()
    fireEvent.keyDown(window, { key: 'n', metaKey: true })
    await waitFor(() => expect(where()).toBe('/new'))
    expect(draftsOf(client).get()).not.toBeNull()
    expect(names()).toEqual(['Home', 'New project'])
  })

  it('keeps the window’s bar on settings and Althar’s page with no project, on this computer or another’s, so Home is a press away', async () => {
    windowAt('/althar', [], fakeHost(), homeOf, { connection: remoteConnection() })
    await waitFor(() => expect(names()).toEqual(['Home', 'Althar']))
    cleanup()
    windowAt('/settings/agents', [])
    await waitFor(() => expect(names()[0]).toBe('Home'))
    await userEvent.click(tab('Home'))
    await waitFor(() => expect(where()).toBe('/'))
    // This computer's first screen is all page again.
    await waitFor(() => expect(screen.queryByRole('navigation', { name: 'Projects' })).toBeNull())
  })

  it('open New project where another window’s Manage workspaces asks for it', async () => {
    let asked: () => void = () => {}
    const workspaces = { onProject: () => () => {}, onNewProject: (listener: () => void) => ((asked = listener), () => {}) }
    const { client } = windowAt('/projects/p1', [project], fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] }))
    await waitFor(() => expect(names()).toEqual(['Home', 'Althar', 'kestrel, work running']))
    act(() => asked())
    await waitFor(() => expect(where()).toBe('/new'))
    expect(draftsOf(client).get()).not.toBeNull()
  })

  it('start a new project in a tab of its own, named as it is typed, and closed with nothing made', async () => {
    const { client } = windowAt('/projects/p1', [project])
    const drafts = draftsOf(client)
    // No other project to open: the + is New project itself.
    await waitFor(() => expect(names()).toEqual(['Home', 'Althar', 'kestrel, work running']))
    await userEvent.click(nav().getByRole('button', { name: 'New project' }))
    await waitFor(() => expect(where()).toBe('/new'))
    const id = drafts.get()?.id ?? ''
    expect(id).toMatch(/^proj_[0-9a-f]{32}$/)
    expect(names()).toEqual(['Home', 'Althar', 'kestrel, work running', 'New project'])
    expect(nav().getAllByRole('listitem').at(-1)?.querySelector('[aria-current="page"]')).not.toBeNull()
    act(() => drafts.change(id, (now) => ({ ...now, name: '  Northwind ' })))
    expect(names()).toEqual(['Home', 'Althar', 'kestrel, work running', 'Northwind'])

    // Away and back, it is the same; ⌘N goes to it rather than starting another.
    await userEvent.click(tab('kestrel'))
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    expect(tab('Northwind').getAttribute('aria-current')).toBeNull()
    fireEvent.keyDown(window, { key: 'n', metaKey: true })
    await waitFor(() => expect(where()).toBe('/new'))
    expect(drafts.get()?.id).toBe(id)
    expect(tab('Northwind').getAttribute('aria-current')).toBe('page')

    // Closed, nothing is made, and the tab before it has the window.
    await userEvent.click(nav().getByRole('button', { name: 'Close Northwind' }))
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    expect(drafts.get()).toBeNull()
    expect(names()).toEqual(['Home', 'Althar', 'kestrel, work running'])

    // Closed from another tab, it goes at once; Escape on its page goes back as closing it does.
    await userEvent.click(nav().getByRole('button', { name: 'New project' }))
    await waitFor(() => expect(where()).toBe('/new'))
    await userEvent.click(tab('kestrel'))
    await userEvent.click(nav().getByRole('button', { name: 'Close New project' }))
    expect(drafts.get()).toBeNull()
    await userEvent.click(nav().getByRole('button', { name: 'New project' }))
    await waitFor(() => expect(where()).toBe('/new'))
    await userEvent.click(screen.getByRole('button', { name: 'Escape' }))
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    expect(drafts.get()).toBeNull()
  })

  it('make the new project’s tab the project’s own, open on Home', async () => {
    const { client, emit, router } = windowAt('/', [project, halyard, tessera])
    const drafts = draftsOf(client)
    // With other projects to open, New project is the + menu's last.
    await userEvent.click(await screen.findByRole('button', { name: 'Open a project' }))
    await userEvent.click(within(await screen.findByRole('menu')).getByRole('menuitem', { name: /New project/ }))
    await waitFor(() => expect(where()).toBe('/new'))
    const id = drafts.get()?.id ?? ''
    act(() => drafts.change(id, (now) => ({ ...now, name: 'Northwind', ink: 'umber' })))
    const northwind: ProjectSummary = { ...halyard, id, name: 'Northwind', slug: 'northwind', ink: 'umber' }
    vi.mocked(client.listProjects).mockResolvedValue({ cursor: 4, projects: [project, halyard, tessera, northwind] })
    const read = vi.mocked(client.listProjects).mock.calls.length
    emit(changed('project', id))
    await waitFor(() => expect(vi.mocked(client.listProjects).mock.calls.length).toBeGreaterThan(read))
    await userEvent.click(screen.getByRole('button', { name: 'Made' }))
    await waitFor(() => expect(where()).toBe(`/projects/${id}`))
    // No view is named: a project with none kept opens on Home.
    expect(router.state.location.search).toEqual({})
    expect(drafts.get()).toBeNull()
    await waitFor(() =>
      expect(names()).toEqual([
        'Home, 2 calls wait on you',
        'Althar',
        'kestrel, work running',
        'tessera, 2 calls wait on you',
        'Northwind',
      ]),
    )
    expect(tab('Northwind').getAttribute('aria-current')).toBe('page')
  })

  it('gather Althar’s update under one glyph left of CPU and MEM, with Restart only while no work runs', async () => {
    let tell: (glance: unknown) => void = () => undefined
    const restart = vi.fn(async () => true)
    const host = fakeHost({
      update: {
        glance: vi.fn(async () => ({ ready: '0.1.1', working: true, restarting: false, failed: null })),
        restart,
        onChange: (listener) => {
          tell = listener
          return () => undefined
        },
      },
    })
    windowAt('/', [project], host)
    const glyph = await screen.findByRole('button', { name: 'Updates: Althar 0.1.1' })
    await userEvent.click(glyph)
    const row = () => within(screen.getByRole('dialog', { name: 'Updates' })).getByRole('listitem')
    expect(row().textContent).toContain('Althar 0.1.1 is ready')
    expect(row().textContent).toContain('Installs when you quit, as tasks are running here.')
    expect(within(row()).queryByRole('button', { name: 'Restart' })).toBeNull()

    act(() => tell({ ready: '0.1.1', working: false, restarting: false, failed: null }))
    await userEvent.click(within(row()).getByRole('button', { name: 'Restart' }))
    expect(restart).toHaveBeenCalledOnce()
    act(() => tell({ ready: '0.1.1', working: false, restarting: true, failed: null }))
    expect(row().textContent).toContain('Restarting into Althar 0.1.1')
    // Nothing ready, nothing there at all.
    act(() => tell({ ready: null, working: false, restarting: false, failed: null }))
    await waitFor(() => expect(screen.queryByRole('button', { name: /^Updates:/ })).toBeNull())
  })

  const hermes = {
    workerId: 'wrk_hermes',
    name: 'hermes-box',
    connected: true,
    busy: false,
    providers: ['codex'],
    projects: [],
    task: null,
    release: '0.2.2',
    updatesOnRequest: true,
  }
  /** A window whose home has hermes-box on 0.2.2, with 0.3.0 out for workers: nothing put aside or pressed before it. */
  const withWorkers = () => {
    act(() => {
      forgetHiddenUpdates()
      forgetPressed()
    })
    const host = fakeHost({
      workers: {
        release: vi.fn(async () => ({ kind: 'ready' as const, version: '0.3.0', base: 'https://x' })),
      } as unknown as Host['workers'],
    })
    // The home records an update asked, and its reads say so after.
    let asked = false
    return windowAt('/', [project], host, homeOf, {
      getWorkers: vi.fn(async () => ({ enabled: true, workers: [asked ? { ...hermes, update: { state: 'started' as const } } : hermes] })),
      updateWorker: vi.fn(async () => {
        asked = true
      }),
    })
  }

  it('offer the workers’ update beside it, and ask it from there at once', async () => {
    const { client } = withWorkers()
    await userEvent.click(await screen.findByRole('button', { name: 'Updates: hermes-box' }))
    const row = () => {
      const found = within(screen.getByRole('dialog', { name: 'Updates' }))
        .getAllByRole('listitem')
        .find((item) => item.textContent?.includes('hermes-box'))
      if (found === undefined) throw new Error('No row for hermes-box')
      return found
    }
    expect(row().textContent).toContain('hermes-box can update to 0.3.0')
    await userEvent.click(within(row()).getByRole('button', { name: 'Update' }))
    expect(client.updateWorker).toHaveBeenCalledWith({ workerId: 'wrk_hermes' })
    // Asked, it shows at once, before the workspace says.
    expect(row().textContent).toContain('Updating hermes-box')
  })

  it('put an update aside until its next release, saying where it still is', async () => {
    withWorkers()
    await userEvent.click(await screen.findByRole('button', { name: 'Updates: hermes-box' }))
    await userEvent.click(
      within(screen.getByRole('dialog', { name: 'Updates' })).getByRole('button', { name: 'Hide until its next release' }),
    )
    await waitFor(() => expect(screen.queryByRole('button', { name: /^Updates:/ })).toBeNull())
    expect(screen.getByRole('button', { name: 'Still in Settings › Computers' })).toBeTruthy()
    expect(JSON.parse(window.localStorage.getItem('althar.updates.hidden') ?? '{}')).toEqual({ workers: '0.3.0' })
    act(() => forgetHiddenUpdates())
  })
})

describe('Althar’s settings, in the window', () => {
  const gear = () => screen.getByRole('button', { name: /^Althar settings/ })
  const quick = () => screen.findByRole('dialog', { name: 'Quick settings' })
  const noQuick = () => waitFor(() => expect(screen.queryByRole('dialog', { name: 'Quick settings' })).toBeNull())
  const comma = (shiftKey = false) => fireEvent.keyDown(window, { key: shiftKey ? '<' : ',', code: 'Comma', metaKey: true, shiftKey })
  const kept = () => keptFrom(window.localStorage.getItem('althar.tabs'))

  it('open their quick settings on every screen, and a tab of their own beside the home’s, kept on its section', async () => {
    window.localStorage.setItem('althar.tabs', JSON.stringify({ open: ['p1', 'p2'], places: {} }))
    windowAt('/projects/p2')
    await waitFor(() => expect(tab('halyard').getAttribute('aria-current')).toBe('page'))
    // No tab for them until they are open.
    expect(nav().queryByRole('button', { name: /^Settings/ })).toBeNull()

    // From a project's screen, the gear's quick settings; All settings goes to their tab, at its first section.
    await userEvent.click(gear())
    await userEvent.click(within(await quick()).getByRole('button', { name: /^All settings/ }))
    await waitFor(() => expect(where()).toBe('/settings/agents'))
    await noQuick()
    expect(names().map((name) => name.split(',')[0])).toEqual(['Home', 'Settings', 'Althar', 'kestrel', 'halyard'])
    expect(tab('Settings').getAttribute('aria-current')).toBe('page')
    expect(tab('halyard').getAttribute('aria-current')).toBeNull()

    // ⌘, on their own tab too; a card's name goes to the section it is in.
    comma()
    await userEvent.click(within(await quick()).getByRole('button', { name: /^Keep awake/ }))
    await waitFor(() => expect(where()).toBe('/settings/this-mac'))

    // To a project and back: the tab is where it was.
    await userEvent.click(tab('kestrel'))
    expect(where()).toBe('/projects/p1')
    expect(tab('Settings').getAttribute('aria-current')).toBeNull()
    await userEvent.click(tab('Settings'))
    expect(where()).toBe('/settings/this-mac')
    // ⌘⇧, from anywhere goes there too.
    await userEvent.click(tab('Home'))
    comma(true)
    await waitFor(() => expect(where()).toBe('/settings/this-mac'))
    // Control-Tab steps through it too, between the home's and the projects'.
    fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true })
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true, shiftKey: true })
    await waitFor(() => expect(where()).toBe('/settings/this-mac'))
    fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true, shiftKey: true })
    await waitFor(() => expect(where()).toBe('/'))
    fireEvent.keyDown(window, { key: 'Tab', ctrlKey: true })
    await waitFor(() => expect(where()).toBe('/settings/this-mac'))
    // Kept for the next launch, with its section.
    expect(kept()).toMatchObject({ open: ['p1', 'p2'], settings: 'this-mac' })

    // ⌘, opens and closes the quick settings.
    comma()
    expect(await quick()).toBeTruthy()
    comma()
    await noQuick()

    // Closed: the tab after it has the window, and its section is forgotten.
    await userEvent.click(nav().getByRole('button', { name: 'Close Settings' }))
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    expect(nav().queryByRole('button', { name: /^Settings/ })).toBeNull()
    expect(kept()?.settings).toBeUndefined()
  })

  it('open again on the section they were on, after a launch, and close to the home where there is no project tab', async () => {
    // The section the tab was on before the sections moved (Reviews, now Pull requests) is kept as where its settings went.
    window.localStorage.setItem('althar.tabs', JSON.stringify({ open: [], places: {}, settings: 'reviews' }))
    windowAt('/', [halyard])
    await userEvent.click(await waitFor(() => tab('Settings')))
    expect(where()).toBe('/settings/pull-requests')
    await userEvent.click(nav().getByRole('button', { name: 'Close Settings' }))
    await waitFor(() => expect(where()).toBe('/'))
  })

  it('wait for the bar, which comes with the first project', async () => {
    // Until the projects are read the bar is drawn, gear and all; it goes once they're read as none, however long that takes.
    const { client } = windowAt('/', [])
    await waitFor(() => expect(client.listProjects).toHaveBeenCalled())
    await vi.mocked(client.listProjects).mock.results[0]?.value
    await waitFor(() => expect(screen.queryByRole('button', { name: /^Althar settings/ })).toBeNull())
    comma()
    comma(true)
    expect(screen.queryByRole('dialog', { name: 'Quick settings' })).toBeNull()
    expect(where()).toBe('/')
  })
})

describe('how hard the Mac works, in the bar', () => {
  const meter = () => screen.findByRole('button', { name: 'CPU 42%, MEM 39%' })
  const peek = async () => {
    await userEvent.click(await meter())
    return within(await screen.findByRole('dialog', { name: 'This Mac’s load' }))
  }

  it('shows on every screen, and a piece of work’s row opens it: a task’s thread, its project’s conversation, its front', async () => {
    const { client, router } = windowAt('/projects/p2')
    await userEvent.click((await peek()).getByRole('button', { name: /^Add a retry/ }))
    await waitFor(() => expect(where()).toBe('/threads/th1'))
    expect(client.getLoad).toHaveBeenCalled()

    await userEvent.click((await peek()).getByRole('button', { name: /^Coordinator\s*kestrel · Codex · 1 process/ }))
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    expect(router.state.location.search).toEqual({ room: Room.Talk })

    await act(() => router.navigate({ to: '/projects/$projectId', params: { projectId: 'p2' } }))
    await userEvent.click((await peek()).getByRole('button', { name: /^Default branch\s*kestrel · 3 processes/ }))
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    expect(router.state.location.search).toEqual({})
  })

  it('goes from the bar when turned off in its peek, and isn’t read again', async () => {
    const host = fakeHost()
    const { client } = windowAt('/', [project], host)
    await userEvent.click((await peek()).getByRole('switch', { name: 'Show in the bar' }))
    expect(host.setPreference).toHaveBeenCalledWith('showLoad', false)
    await waitFor(() => expect(screen.queryByRole('button', { name: /^CPU/ })).toBeNull())
    const reads = vi.mocked(client.getLoad).mock.calls.length
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)))
    expect(client.getLoad).toHaveBeenCalledTimes(reads)
  })

  it('isn’t read before there is a project, when the first screen has the window and no bar', async () => {
    const { client } = windowAt('/', [])
    await waitFor(() => expect(client.listProjects).toHaveBeenCalled())
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)))
    expect(client.getLoad).not.toHaveBeenCalled()
  })

  it('has this Mac’s agents beside CPU and memory: how many work, of the number', async () => {
    const { client } = windowAt('/projects/p2')
    const load = await peek()
    expect(await load.findByText('2 of 4')).toBeTruthy()
    expect(load.getByText('Agents')).toBeTruthy()
    expect(client.getPlaces).toHaveBeenCalled()
  })

  it('lists the home’s workers under its readings, each where it stands, and a row opens it in Settings › Computers', async () => {
    const capacity = { platform: 'linux', architecture: 'arm64', cpuCores: 8, freeMemoryMib: 12_697, freeDiskMib: 90_000 } as const
    const workers = [
      {
        workerId: `wrk_${'2'.repeat(32)}`,
        connected: true,
        busy: true,
        capacity,
        providers: ['codex'],
        projects: [{ id: 'p1', name: 'kestrel' }],
        task: { taskId: 't1', threadId: 'th1', title: 'Fix the login redirect', project: 'kestrel' },
      },
      { workerId: `wrk_${'1'.repeat(32)}`, connected: true, busy: false, capacity, providers: ['codex'], projects: [], task: null },
      { workerId: `wrk_${'3'.repeat(32)}`, connected: false, busy: false, providers: [], projects: [], task: null },
    ]
    const { router } = windowAt('/projects/p2', undefined, undefined, undefined, {
      getWorkers: vi.fn(async () => ({ enabled: true, workers })),
    })
    const load = await peek()
    expect(await load.findByRole('heading', { name: 'Workers' })).toBeTruthy()
    expect(load.getByRole('heading', { name: 'Running on This Mac' })).toBeTruthy()
    const atWork = load.getByRole('button', { name: /^Linux worker 222222/ }).textContent
    expect(atWork).toContain('At work')
    expect(atWork).not.toContain('Fix the login redirect')
    expect(load.getByRole('button', { name: /^Linux worker 111111/ }).textContent).toContain('Free')
    expect(load.getByRole('button', { name: /^Linux worker 333333/ }).textContent).toContain('Offline')

    await userEvent.click(load.getByRole('button', { name: /^Linux worker 111111/ }))
    await waitFor(() => expect(where()).toBe('/settings/computers'))
    expect(router.state.location.search).toEqual({ worker: workers[1]?.workerId })
    expect(screen.queryByRole('dialog', { name: 'This Mac’s load' })).toBeNull()
  })

  it('in a window on a Linux home, goes by that home’s name, says which agents run on its workers, and opens one in Computers there', async () => {
    const studio = onLinuxWorkspace('studio')
    const worker = {
      workerId: `wrk_${'2'.repeat(32)}`,
      connected: true,
      busy: true,
      providers: ['codex'],
      projects: [],
      task: { taskId: 't1', threadId: 'th1', title: 'Fix the login redirect', project: 'kestrel' },
    }
    const { router } = windowAt('/projects/p2', undefined, fakeHost({ workspaces: studio.workspaces }), undefined, {
      connection: studio.connection,
      getPlaces: vi.fn(async () => ({ busy: 1, configured: 4, atOnce: 4, why: null, waiting: 0, onWorkers: 1 })),
      getWorkers: vi.fn(async () => ({ enabled: true, workers: [worker] })),
    })
    await userEvent.click(await meter())
    const load = within(await screen.findByRole('dialog', { name: 'studio’s load' }))
    expect(await load.findByText('1 more on a worker')).toBeTruthy()
    expect(load.getByRole('heading', { name: 'Running on studio' })).toBeTruthy()
    await userEvent.click(load.getByRole('button', { name: /^Linux worker 222222/ }))
    await waitFor(() => expect(where()).toBe('/settings/computers'))
    expect(router.state.location.search).toEqual({ worker: worker.workerId })
  })

  it('lists no workers where the home takes none', async () => {
    windowAt('/projects/p2')
    const load = await peek()
    expect(await load.findByText('2 of 4')).toBeTruthy()
    expect(load.queryByRole('heading', { name: 'Workers' })).toBeNull()
    expect(load.getByRole('heading', { name: 'Running' })).toBeTruthy()
  })

  it('is never read while it is off', async () => {
    const host = fakeHost()
    await host.setPreference('showLoad', false)
    const { client } = windowAt('/', [project], host)
    await screen.findByRole('navigation', { name: 'Projects' })
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)))
    expect(client.getLoad).not.toHaveBeenCalled()
    expect(client.getPlaces).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: /^CPU/ })).toBeNull()
  })

  it('draws the runtime’s reading: memory as macOS counts it, Althar’s part of each, and its work by name', () => {
    expect([memoryOf(32 * 1024 ** 3), memoryOf(19.54 * 1024 ** 3), memoryOf(300 * 1024 ** 2), memoryOf(10)]).toEqual([
      '32 GB',
      '19.5 GB',
      '300 MB',
      '1 MB',
    ])
    expect(memoryOf(0)).toBe('0 MB')
    const glance = glanceOf(load)
    expect(glance).toMatchObject({ cpu: 0.42, memory: 12.5 / 32, memoryUsed: '12.5 GB', memoryTotal: '32 GB', pressure: 'normal' })
    // Althar itself counts in its part, as a row of its own among its work's by its CPU, which opens nothing.
    expect(glance.work).toBeCloseTo(0.345)
    expect(glance.workMemory).toBeCloseTo((1.5 * 1024 + 520 + 700) / (32 * 1024))
    expect(glance.rows?.map((row) => [row.id, row.title, row.project, row.agent, row.mark, row.memory, row.opens])).toEqual([
      ['task t1', 'Add a retry', 'kestrel', 'Claude Code', brandOf('claude-code'), '1.5 GB', undefined],
      ['coordinator p1', 'Coordinator', 'kestrel', 'Codex', brandOf('codex'), '300 MB', undefined],
      ['althar', 'Althar', undefined, undefined, undefined, '700 MB', false],
      ['run p1', 'Default branch', 'kestrel', undefined, undefined, '220 MB', undefined],
    ])
    // Without its work's processes, nor Althar's own: the rows are what there is.
    expect(glanceOf({ ...load, althar: null }).rows?.map((row) => row.id)).toEqual(['task t1', 'coordinator p1', 'run p1'])
    expect(glanceOf({ ...load, shares: [] }).rows?.map((row) => row.id)).toEqual(['althar'])
    // Where Althar's processes can't be read, its part is unknown, not none; and a computer that says no memory has none in use.
    const unknown = glanceOf({ ...load, shares: null, althar: null, pressure: null, memoryTotal: 0 })
    expect(unknown).toMatchObject({ work: null, workMemory: null, rows: null, pressure: null, memory: 0 })
    expect(glanceOf({ ...load, pressure: 'critical' }).pressure).toBe('critical')
    expect(glanceOf({ ...load, pressure: 'warning' }).pressure).toBe('warning')
    // Swap only where the workspace says it has some: absent from a computer with none, and from an older home.
    expect('swap' in glance).toBe(false)
    expect(glanceOf({ ...load, swap: { used: 2 * 1024 ** 3, total: 8 * 1024 ** 3 } }).swap).toEqual({
      share: 0.25,
      used: '2 GB',
      total: '8 GB',
    })
    expect(glanceOf({ ...load, swap: { used: 0, total: 512 * 1024 ** 2 } }).swap).toEqual({ share: 0, used: '0 MB', total: '512 MB' })
    expect('swap' in glanceOf({ ...load, swap: { used: 0, total: 0 } })).toBe(false)
  })
})

describe('the window’s own buttons in the strip', () => {
  it('draws them off a Mac, and asks the main process for what they say', async () => {
    const host = fakeHost({ platform: 'linux' })
    windowAt('/', [project], host)
    await waitFor(() => expect(tab('Home')).toBeTruthy())
    await userEvent.click(screen.getByRole('button', { name: 'Minimize the window' }))
    expect(host.window).toHaveBeenCalledWith('minimize')
    await userEvent.click(screen.getByRole('button', { name: 'Maximize the window' }))
    expect(host.window).toHaveBeenCalledWith('toggle-maximize')
    await userEvent.click(screen.getByRole('button', { name: 'Close the window' }))
    expect(host.window).toHaveBeenCalledWith('close')
  })

  it('leaves them to the system on macOS', async () => {
    windowAt('/')
    await waitFor(() => expect(tab('Home')).toBeTruthy())
    expect(screen.queryByRole('button', { name: 'Close the window' })).toBeNull()
  })
})

describe('dismissing Home', () => {
  it('closes Home, selects a project, persists dismissal and reopens explicitly', async () => {
    window.localStorage.setItem('althar.tabs', JSON.stringify({ open: ['p1'], places: {} }))
    windowAt('/')
    await userEvent.click(await screen.findByRole('button', { name: 'Close Home' }))
    await waitFor(() => expect(where()).toBe('/projects/p1'))
    expect(nav().queryByRole('button', { name: 'Close Home' })).toBeNull()
    expect(JSON.parse(window.localStorage.getItem('althar.tabs')!).home).toBe(false)
    await userEvent.click(nav().getByRole('button', { name: /^Home/ }))
    await waitFor(() => expect(where()).toBe('/'))
    expect(nav().getByRole('button', { name: 'Close Home' })).toBeTruthy()
    expect(JSON.parse(window.localStorage.getItem('althar.tabs')!).home).toBe(true)
  })

  it('keeps Home closed in a new window and starts on a kept project', async () => {
    window.localStorage.setItem('althar.tabs', JSON.stringify({ home: false, open: ['p2'], places: {} }))
    windowAt('/')
    await waitFor(() => expect(where()).toBe('/projects/p2'))
    expect(nav().queryByRole('button', { name: 'Close Home' })).toBeNull()
    fireEvent.keyDown(window, { key: '1', metaKey: true })
    await waitFor(() => expect(where()).toBe('/projects/p2'))
  })

  it('falls back to Home, shown again, when no project tab remains', async () => {
    window.localStorage.setItem('althar.tabs', JSON.stringify({ home: false, open: ['p1'], places: {} }))
    windowAt('/projects/p1')
    await userEvent.click(await screen.findByRole('button', { name: 'Close kestrel' }))
    await waitFor(() => expect(where()).toBe('/'))
    expect(tab('Home')).toBeTruthy()
    expect(nav().queryByRole('button', { name: 'Close Home' })).toBeNull()
    expect(JSON.parse(window.localStorage.getItem('althar.tabs')!).home).toBe(true)
  })

  it('validates persisted visibility and numbers only visible tabs', () => {
    expect(keptFrom('{"open":[],"home":false}')?.home).toBe(false)
    expect(keptFrom('{"open":[],"home":"false"}')?.home).toBeUndefined()
    expect(byNumber(['a', 'b'], 1, false)).toBe('a')
    expect(beside(['a', 'b'], 'b', 1, false)).toBe('a')
  })
})

describe('working out the tabs', () => {
  it('moves a project’s tab before another’s, or to the end, and leaves what is not a move alone', () => {
    const kept = { open: ['a', 'b', 'c'], places: {} }
    expect(moved('c', 'a')(kept).open).toEqual(['c', 'a', 'b'])
    expect(moved('a', 'c')(kept).open).toEqual(['b', 'a', 'c'])
    expect(moved('a', null)(kept).open).toEqual(['b', 'c', 'a'])
    // Before a tab that isn't open (a project still being made) is the end.
    expect(moved('a', 'new')(kept).open).toEqual(['b', 'c', 'a'])
    expect(moved('a', 'b')(kept)).toBe(kept)
    expect(moved('x', 'a')(kept)).toBe(kept)
  })

  it('reads where the window is from its address', () => {
    expect(whereOf('/')).toEqual({ kind: 'home' })
    expect(whereOf('/settings')).toEqual({ kind: 'home' })
    expect(whereOf('/new')).toEqual({ kind: 'new' })
    expect(whereOf('/projects/p%201')).toEqual({ kind: 'project', projectId: 'p 1', place: { kind: 'project' } })
    // A project's rules and repositories are sections of its settings now, not places of their own.
    expect(whereOf('/projects/p1/rules')).toEqual({ kind: 'home' })
    expect(whereOf('/projects/p1/other')).toEqual({ kind: 'home' })
    expect(whereOf('/threads/th1')).toEqual({ kind: 'thread', threadId: 'th1' })
  })

  it('opens the busy projects first, else the one worked in last', () => {
    expect(firstOpen([halyard, tessera, project])).toEqual(['p3', 'p1'])
    const old = { ...halyard, id: 'old', lastWorkAt: '2026-09-01T00:00:00.000Z' }
    const recent = { ...halyard, id: 'recent', lastWorkAt: '2026-10-01T00:00:00.000Z' }
    expect(firstOpen([old, recent, { ...halyard, lastWorkAt: null }])).toEqual(['recent'])
    expect(firstOpen([{ ...halyard, lastWorkAt: null }])).toEqual([])
  })

  it('finds the next tab on closing, by number, and beside', () => {
    expect(afterClosing(['a', 'b', 'c'], 'b')).toBe('c')
    expect(afterClosing(['a', 'b', 'c'], 'c')).toBe('b')
    expect(afterClosing(['a'], 'a')).toBeNull()
    expect([1, 2, 3, 4, 9].map((n) => byNumber(['a', 'b'], n))).toEqual([null, 'a', 'b', undefined, 'b'])
    expect(byNumber([], 9)).toBeUndefined()
    expect([beside(['a', 'b'], 'b', 1), beside(['a', 'b'], null, -1), beside(['a', 'b'], 'a', -1)]).toEqual([null, 'b', null])
  })

  it('keeps what storage held as far as it reads', () => {
    expect(keptFrom(null)).toBeNull()
    expect(keptFrom('not json')).toBeNull()
    expect(keptFrom('{"open":"p1"}')).toBeNull()
    expect(
      keptFrom(
        JSON.stringify({
          open: ['p1', 2],
          places: { p1: { kind: 'thread', threadId: 't' }, p2: { kind: 'bad' }, p3: 'x', p4: { kind: 'thread' } },
        }),
      ),
    ).toEqual({ open: ['p1'], places: { p1: { kind: 'thread', threadId: 't' } } })
    expect(keptFrom(JSON.stringify({ open: [] }))).toEqual({ open: [], places: {} })
    expect(keptFrom(JSON.stringify({ open: [], rooms: { p1: 'board', p2: 'kitchen', p3: 3 } }))).toEqual({
      open: [],
      places: {},
      rooms: { p1: 'board' },
    })
  })

  it('reads the settings’ tab from its address, a section it doesn’t have as their first, and keeps one it knows', () => {
    expect(whereOf('/settings/this-mac')).toEqual({ kind: 'settings', section: 'this-mac' })
    expect(whereOf('/settings/mac')).toEqual({ kind: 'settings', section: 'agents' })
    expect(keptFrom(JSON.stringify({ open: [], settings: 'notifications' }))).toEqual({ open: [], places: {}, settings: 'notifications' })
    expect(keptFrom(JSON.stringify({ open: [], settings: 'mac' }))).toEqual({ open: [], places: {} })
  })
})
