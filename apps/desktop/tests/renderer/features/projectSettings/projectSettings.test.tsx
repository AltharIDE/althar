import { createMemoryHistory, createRoute, createRouter, RouterProvider } from '@tanstack/react-router'
import { act, cleanup, fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import {
  ApiError,
  type BoardTask,
  type ConnectionSummary,
  type ProjectRepository,
  type ProjectSummary,
  type ProjectTracker,
  type RepositorySetup,
  type Service,
  SOCKET_CALLS,
} from '@althar/contracts'
import { device } from '@althar/ui/device'

import { type Host, ServicesProvider } from '../../../../src/renderer/data/Services'
import { projectRoute } from '../../../../src/renderer/features/project/route'
import { useProjectSettings } from '../../../../src/renderer/features/projectSettings/useProjectSettings'
import { taskRoute } from '../../../../src/renderer/features/task/route'
import { rootRoute } from '../../../../src/renderer/root'
import {
  agents,
  card,
  changed,
  connectionList,
  coordinatorSnapshot,
  fakeClient,
  fakeHost,
  githubConnection,
  project,
  projectRules,
  remoteConnection,
  repositories,
  runnables,
  status,
  usual,
} from '../../../fixtures'
import { descriptionOf, infoOf, pickLayout, servicesFor } from '../../../render'

/*
 * A project's settings, a view of the project from Settings in the window's
 * bar, under its front page, through the app's own routes and tabs: its name
 * and colour changed in place, the switches every task follows, its
 * repositories and the trackers its tasks' issues are on, its rules, what it
 * runs, the notes its coordinator keeps, and removing it from Althar.
 */

beforeEach(() => window.localStorage.clear())

const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: '/', component: () => <p>The home</p> })
const appSettingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/settings/$section',
  component: () => <p>Althar’s settings</p>,
})

const halyard: ProjectSummary = { ...project, id: 'p2', name: 'Halyard', slug: 'halyard', ink: 'clay' }

/** The window at a place, with a client whose project list follows what was renamed, inked and removed. */
const windowAt = (path: string, overrides: Parameters<typeof fakeClient>[0] = {}, host: Host = fakeHost()) => {
  let now: ReadonlyArray<ProjectSummary> = [project, halyard]
  const fake = fakeClient({
    listProjects: vi.fn(async () => ({ cursor: 3, projects: now })),
    renameProject: vi.fn(async ({ projectId, name }: { projectId: string; name: string }) => {
      now = now.map((each) => (each.id === projectId ? { ...each, name } : each))
    }),
    setProjectInk: vi.fn(async ({ projectId, ink }: { projectId: string; ink: ProjectSummary['ink'] }) => {
      now = now.map((each) => (each.id === projectId ? { ...each, ink } : each))
    }),
    removeProject: vi.fn(async ({ projectId }: { projectId: string }) => {
      now = now.filter((each) => each.id !== projectId)
    }),
    ...overrides,
  })
  const services = servicesFor(fake.client, host)
  const router = createRouter({
    routeTree: rootRoute.addChildren([homeRoute, projectRoute, taskRoute, appSettingsRoute]),
    history: createMemoryHistory({ initialEntries: [path] }),
    context: { client: fake.client, cache: services.cache, synced: services.synced },
  })
  render(
    <ServicesProvider value={services}>
      <RouterProvider router={router} />
    </ServicesProvider>,
  )
  return { ...fake, router, cache: services.cache }
}

/** A project's tab, by its name, in the window's tabs. */
const tabNamed = (name: string) =>
  within(screen.getByRole('navigation', { name: 'Projects' })).queryByRole('button', { name: new RegExp(`^${name}`) })

/** The project's views, in the window's bar. */
const views = async () => within(await screen.findByRole('radiogroup', { name: 'View' }))

/** The project's settings, opened from the bar, at a section where one is named. */
const openSettings = async (section?: string) => {
  await userEvent.click((await views()).getByRole('radio', { name: /^Settings/ }))
  const side = within(await screen.findByRole('navigation', { name: 'Project settings' }))
  if (section !== undefined) await userEvent.click(side.getByRole('button', { name: new RegExp(`^${section}`) }))
  return side
}

/** The section open: its sheet, the page's main part, under its title. */
const sheet = (title: string) => {
  const heading = screen.getByRole('heading', { level: 2, name: title })
  return within(heading.closest('main') ?? heading)
}

/** Opens a repository's setup in Running, in place of the page. */
const openSetup = async (repository: string) => userEvent.click(await screen.findByRole('button', { name: new RegExp(`^${repository}`) }))

/** A step of an opened setup. */
const setupStep = (name: string) => within(screen.getByRole('region', { name }))

/** Adds a line to a step of an opened setup, and leaves its field. */
const addTo = async (step: string, line: string) => {
  await userEvent.click(setupStep(step).getByRole('button', { name: /^Add a / }))
  await userEvent.type(setupStep(step).getByRole('textbox', { name: /^Add a / }), `${line}{Enter}{Escape}`)
}

/** The opened setup's way back, not the side's own Running. */
const backToRunning = () => screen.getAllByRole('button', { name: 'Running' }).find((one) => !one.hasAttribute('aria-current'))!

/** What a control's description says: a switch's note, under its name. */
/** Opens what Tasks folds under its switches: the review bots and the repository files. */
const openMore = () => userEvent.click(screen.getByRole('button', { name: 'Review bots and repository files' }))

/** The ink the front page's wash is drawn in. */
/** The ink of the project's mark in its header, beside its name. */
const inkOf = (name: string) =>
  screen.getByRole('heading', { level: 1, name }).closest('header')?.querySelector('[data-ink]')?.getAttribute('data-ink')

/** A task on the board, from an issue on Linear, read through a connection where it names one. */
const taskFrom = (key: string, connectionId?: string): BoardTask => ({
  ...card(),
  taskId: `t_${key}`,
  threadId: `th_${key}`,
  state: 'done',
  phase: 'settled',
  createdAt: '2026-10-01T09:00:00.000Z',
  settledAt: '2026-10-01T09:00:00.000Z',
  changed: null,
  here: [],
  issue: {
    product: 'linear',
    key,
    title: key,
    url: `https://linear.app/northwind/issue/${key}/refunds`,
    ...(connectionId === undefined ? {} : { connectionId }),
  },
})

/** The board with tasks from KES issues on Linear, which Althar is connected to as these say. */
const onLinear = (...connections: ReadonlyArray<ConnectionSummary>): Parameters<typeof fakeClient>[0] => ({
  getBoard: vi.fn(async () => ({ cursor: 1, tasks: [taskFrom('KES-12'), taskFrom('KES-14')], calls: [], settledTotal: 2 })),
  listConnections: vi.fn(async () => ({ ...connectionList, connections: [githubConnection, ...connections] })),
})

const linear = (state: ConnectionSummary['state'], id = 'conn_linear', login = 'balazs'): ConnectionSummary => ({
  id,
  product: 'linear',
  name: 'Linear',
  webUrl: 'https://linear.app',
  account: { login, name: 'Balázs' },
  auth: 'token',
  state,
})

describe('a project’s settings', () => {
  it('open in place of its work, under its front page, on General, with every section down the side', async () => {
    windowAt('/projects/p1')
    const side = await openSettings()
    expect(screen.getByRole('heading', { level: 1, name: 'kestrel' })).toBeTruthy()
    expect(screen.getByRole('heading', { level: 2, name: 'General' })).toBeTruthy()
    expect(side.getAllByRole('button').map((button) => button.textContent)).toEqual([
      'General',
      'Code and issues',
      'Tasks',
      'Rules',
      'Running',
      'Instructions',
      'Notes',
      'Remove from Althar…',
    ])
    expect(side.getByRole('button', { name: 'General' }).getAttribute('aria-current')).toBe('page')
    // Back to its work, the conversation is where it was.
    await pickLayout('Board')
    expect(screen.queryByRole('navigation', { name: 'Project settings' })).toBeNull()
  })

  it('open at a section an address names, as a task’s way to its rules does', async () => {
    windowAt('/projects/p1?room=settings&section=rules')
    expect(await screen.findByRole('heading', { level: 2, name: 'Rules' })).toBeTruthy()
    expect((await views()).getByRole('radio', { name: 'Settings' })).toHaveProperty('ariaChecked', 'true')
    // The rules are named by the section: their parts are under it.
    expect(await screen.findByRole('heading', { level: 3, name: 'An agent wants to' })).toBeTruthy()
  })

  it('shows how each repository’s new task folders get ready, in Running, opened in place, and keeps a line added', async () => {
    const { client } = windowAt('/projects/p1?room=settings&section=running')
    await openSetup('kestrel-api')
    expect(setupStep('Then it runs, in order').getByRole('button', { name: 'bun install --frozen-lockfile' })).toBeTruthy()
    expect(setupStep('Copied in from your checkout').getByRole('button', { name: '.env' })).toBeTruthy()
    // Its teardown after the lead's turn, what undoes what they started as each task's folder goes: none here.
    expect(setupStep('As its folder goes').getByText('Nothing undone')).toBeTruthy()
    await addTo('Then it runs, in order', 'bunx playwright install chromium')
    await waitFor(() =>
      expect(client.setRepository).toHaveBeenCalledWith({
        projectId: 'p1',
        repositoryId: repositories[0]?.id,
        setup: { copy: ['.env'], commands: ['bun install --frozen-lockfile', 'bunx playwright install chromium'], teardown: [] },
      }),
    )
    // Handing it back: the call is made for an agent to record it again.
    await userEvent.click(screen.getByRole('button', { name: 'Let an agent record it again' }))
    await userEvent.click(screen.getByRole('button', { name: 'Clear it' }))
    await waitFor(() =>
      expect(client.setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: repositories[0]?.id, setup: null }),
    )
    // A repository no lead has set up yet says who records it.
    await userEvent.click(backToRunning())
    await openSetup('kestrel-web')
    expect(screen.getByText('An agent records one as it first sets a task up')).toBeTruthy()
  })

  it('works toward one branch in every repository while they share one, each its own once one is set apart', async () => {
    let kept: ReadonlyArray<ProjectRepository> = repositories.map((each) => ({
      ...each,
      defaultBranch: 'main',
      workToward: null,
      branches: ['main', 'release/0.8.0'],
    }))
    const setRepository = vi.fn(async (input: { repositoryId: string; workToward?: string | null }) => {
      kept = kept.map((each) => (each.id === input.repositoryId ? { ...each, workToward: input.workToward ?? null } : each))
    })
    windowAt('/projects/p1?room=settings&section=tasks', { setRepository, getRepositories: vi.fn(async () => kept) })
    const start = within(await screen.findByRole('region', { name: 'Start' }))
    expect(await start.findByText(new RegExp(`^In all ${repositories.length} repositories`))).toBeTruthy()
    expect(start.queryByRole('button', { name: /^Work toward in / })).toBeNull()
    // One branch for all of them: each repository works toward it.
    await userEvent.click(start.getByRole('button', { name: 'Work toward: main' }))
    await userEvent.click(await screen.findByRole('option', { name: 'release/0.8.0' }))
    await waitFor(() => expect(setRepository).toHaveBeenCalledTimes(repositories.length))
    for (const repository of repositories)
      expect(setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: repository.id, workToward: 'release/0.8.0' })
    expect(await start.findByRole('button', { name: 'Work toward: release/0.8.0' })).toBeTruthy()
    // Set apart, a row each, in under it; put together again, one.
    await userEvent.click(start.getByRole('button', { name: 'Set one apart' }))
    expect(start.getByRole('button', { name: 'Work toward in kestrel-web: release/0.8.0' })).toBeTruthy()
    await userEvent.click(start.getByRole('button', { name: 'The same in all' }))
    expect(start.queryByRole('button', { name: /^Work toward in / })).toBeNull()
  })

  it('sets the branch new tasks work toward in each repository, its default marked, and says why one didn’t hold', async () => {
    let kept: ReadonlyArray<ProjectRepository> = repositories.map((each) => ({
      ...each,
      defaultBranch: 'main',
      workToward: null,
      branches: ['main', 'release/0.8.0'],
    }))
    const setRepository = vi.fn(async (input: { repositoryId: string; workToward?: string | null }) => {
      if (input.workToward === 'release/0.8.0' && input.repositoryId === 'repo_web')
        throw new ApiError({ reason: 'BranchNotFound', message: 'kestrel-web has no branch release/0.8.0, on its remote or here.' })
      kept = kept.map((each) => (each.id === input.repositoryId ? { ...each, workToward: input.workToward ?? null } : each))
    })
    windowAt('/projects/p1?room=settings&section=tasks', { setRepository, getRepositories: vi.fn(async () => kept) })
    await userEvent.click(await screen.findByRole('button', { name: 'Set one apart' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Work toward in kestrel-api: main' }))
    expect(screen.getByRole('option', { name: 'main default' }).getAttribute('aria-selected')).toBe('true')
    await userEvent.click(screen.getByRole('option', { name: 'release/0.8.0' }))
    await waitFor(() =>
      expect(setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'repo_api', workToward: 'release/0.8.0' }),
    )
    // Back to the default is null: the default branch, as before.
    await userEvent.click(await screen.findByRole('button', { name: 'Work toward in kestrel-api: release/0.8.0' }))
    await userEvent.click(await screen.findByRole('option', { name: 'main default' }))
    await waitFor(() => expect(setRepository).toHaveBeenLastCalledWith({ projectId: 'p1', repositoryId: 'repo_api', workToward: null }))
    // One that didn't hold goes back, and says why at its row.
    await userEvent.click(screen.getByRole('button', { name: 'Work toward in kestrel-web: main' }))
    await userEvent.click(await screen.findByRole('option', { name: 'release/0.8.0' }))
    expect(await screen.findByText('kestrel-web has no branch release/0.8.0, on its remote or here.')).toBeTruthy()
    expect(await screen.findByRole('button', { name: 'Work toward in kestrel-web: main' })).toBeTruthy()
  })

  it('makes a branch typed that the remote doesn’t have, from the default branch, and works toward it', async () => {
    let kept: ReadonlyArray<ProjectRepository> = [{ ...repositories[0]!, defaultBranch: 'main', workToward: null, branches: ['main'] }]
    const createBranch = vi.fn(async ({ branch }: { branch: string }) => {
      kept = kept.map((each) => ({ ...each, branches: [...(each.branches ?? []), branch] }))
      return branch
    })
    const setRepository = vi.fn(async (input: { repositoryId: string; workToward?: string | null }) => {
      kept = kept.map((each) => (each.id === input.repositoryId ? { ...each, workToward: input.workToward ?? null } : each))
    })
    windowAt('/projects/p1?room=settings&section=tasks', { createBranch, setRepository, getRepositories: vi.fn(async () => kept) })
    await userEvent.click(await screen.findByRole('button', { name: 'Work toward: main' }))
    await userEvent.type(screen.getByRole('combobox', { name: 'Find or name a branch' }), 'release/0.9.0{Enter}')
    // Shown at once, while it is made.
    expect(await screen.findByRole('button', { name: 'Work toward: release/0.9.0' })).toBeTruthy()
    await waitFor(() =>
      expect(setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: kept[0]!.id, workToward: 'release/0.9.0' }),
    )
    expect(createBranch).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: kept[0]!.id, branch: 'release/0.9.0' })
  })

  it('sends a repository’s changes to its setup one after another, and shows the newest until it is kept', async () => {
    let kept = repositories
    let release = () => {}
    const setRepository = vi.fn(async (input: { repositoryId: string; setup?: RepositorySetup | null }) => {
      if (setRepository.mock.calls.length === 1) await new Promise<void>((resolve) => (release = resolve))
      kept = kept.map((each) =>
        each.id === input.repositoryId && input.setup !== undefined
          ? { ...each, setup: input.setup === null ? null : { ...input.setup, by: 'person' as const } }
          : each,
      )
    })
    const { cache } = windowAt('/projects/p1?room=settings&section=running', {
      setRepository,
      getRepositories: vi.fn(async () => kept),
    })
    await openSetup('kestrel-api')
    await addTo('Then it runs, in order', 'make')
    await waitFor(() => expect(setRepository).toHaveBeenCalledTimes(1))
    await addTo('Copied in from your checkout', '.env.local')
    // A read while the first is on its way says what was kept before; the newest change still shows.
    await act(() => cache.refetchQueries({ queryKey: ['repositories', 'p1'] }))
    expect(setRepository).toHaveBeenCalledTimes(1)
    expect(setupStep('Then it runs, in order').getByRole('button', { name: 'make' })).toBeTruthy()
    expect(setupStep('Copied in from your checkout').getByRole('button', { name: '.env.local' })).toBeTruthy()
    act(() => release())
    await waitFor(() => expect(setRepository).toHaveBeenCalledTimes(2))
    expect(setRepository).toHaveBeenLastCalledWith({
      projectId: 'p1',
      repositoryId: repositories[0]?.id,
      setup: { copy: ['.env', '.env.local'], commands: ['bun install --frozen-lockfile', 'make'], teardown: [] },
    })
    await waitFor(() =>
      expect(kept[0]?.setup).toEqual({
        copy: ['.env', '.env.local'],
        commands: ['bun install --frozen-lockfile', 'make'],
        teardown: [],
        by: 'person',
      }),
    )
    expect(setupStep('Copied in from your checkout').getByRole('button', { name: '.env.local' })).toBeTruthy()
  })

  it('keeps a repository’s changes to its setup in order across leaving Running and coming back', async () => {
    let kept = repositories
    let release = () => {}
    const setRepository = vi.fn(async (input: { repositoryId: string; setup?: RepositorySetup | null }) => {
      if (setRepository.mock.calls.length === 1) await new Promise<void>((resolve) => (release = resolve))
      kept = kept.map((each) =>
        each.id === input.repositoryId && input.setup !== undefined
          ? { ...each, setup: input.setup === null ? null : { ...input.setup, by: 'person' as const } }
          : each,
      )
    })
    windowAt('/projects/p1?room=settings&section=running', { setRepository, getRepositories: vi.fn(async () => kept) })
    await openSetup('kestrel-api')
    await addTo('Then it runs, in order', 'make')
    await waitFor(() => expect(setRepository).toHaveBeenCalledTimes(1))
    await addTo('Then it runs, in order', 'make test')
    const side = screen.getByRole('navigation', { name: 'Project settings' })
    await userEvent.click(within(side).getByRole('button', { name: 'General' }))
    await userEvent.click(within(side).getByRole('button', { name: 'Running' }))
    // Back in Running, the change still on its way is what shows, and the next one waits behind it.
    await openSetup('kestrel-api')
    expect(setupStep('Then it runs, in order').getByRole('button', { name: 'make test' })).toBeTruthy()
    await addTo('Then it runs, in order', 'make lint')
    expect(setRepository).toHaveBeenCalledTimes(1)
    act(() => release())
    await waitFor(() => expect(setRepository).toHaveBeenCalledTimes(3))
    expect(setRepository.mock.calls.map(([input]) => input.setup?.commands.at(-1))).toEqual(['make', 'make test', 'make lint'])
    await waitFor(() => expect(kept[0]?.setup?.commands.at(-1)).toBe('make lint'))
    expect(
      setupStep('Then it runs, in order')
        .getAllByRole('button', { name: /^(bun|make)/ })
        .map((line) => line.textContent),
    ).toEqual(['bun install --frozen-lockfile', 'make', 'make test', 'make lint'])
  })

  it('says why a change to a setup didn’t hold', async () => {
    windowAt('/projects/p1?room=settings&section=running', {
      setRepository: vi.fn(async () => {
        throw new ApiError({ reason: 'ProjectRefused', message: 'Name each file from the repository’s root.' })
      }),
    })
    await openSetup('kestrel-api')
    await addTo('Copied in from your checkout', '../secrets')
    expect((await screen.findByRole('alert')).textContent).toBe('Name each file from the repository’s root.')
    await waitFor(() => expect(setupStep('Copied in from your checkout').queryByRole('button', { name: '../secrets' })).toBeNull())
  })

  it('renames the project in place: its front page and its tab take the new name, without a restart', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings()
    const field = sheet('General').getByRole('textbox', { name: 'Name' })
    await userEvent.type(field, ' v2{Enter}')
    // It shows at once, before the runtime has said so.
    expect(screen.getByRole('heading', { level: 1, name: 'kestrel v2' })).toBeTruthy()
    await waitFor(() => expect(client.renameProject).toHaveBeenCalledWith({ projectId: 'p1', name: 'kestrel v2' }))
    await waitFor(() => expect(tabNamed('kestrel v2')).toBeTruthy())
    expect(field).toHaveProperty('value', 'kestrel v2')
  })

  it('draws the project in another ink, at once and everywhere; another project’s ink says whose it is', async () => {
    const { client } = windowAt('/projects/p1')
    await screen.findByRole('heading', { level: 1, name: 'kestrel' })
    expect(inkOf('kestrel')).toBe('teal')
    await openSettings()
    const general = sheet('General')
    expect(general.getByRole('radio', { name: 'Teal' })).toHaveProperty('ariaChecked', 'true')
    expect(general.getByRole('radio', { name: 'Clay, Halyard’s' })).toBeTruthy()
    const read = vi.mocked(client.listProjects).mock.calls.length
    await userEvent.click(general.getByRole('radio', { name: 'Rose' }))
    expect(inkOf('kestrel')).toBe('rose')
    await waitFor(() => expect(client.setProjectInk).toHaveBeenCalledWith({ projectId: 'p1', ink: 'rose' }))
    // The projects are read again, so the tabs and the home draw it in its new ink too.
    await waitFor(() => expect(vi.mocked(client.listProjects).mock.calls.length).toBeGreaterThan(read))
    expect(inkOf('kestrel')).toBe('rose')
  })

  it('rolls to an ink the project didn’t have with Surprise me, kept at once, and lands on it', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings()
    const general = sheet('General')
    await userEvent.click(general.getByRole('button', { name: 'Surprise me' }))
    // Kept as it is pressed: the strip only turns to it.
    await waitFor(() => expect(client.setProjectInk).toHaveBeenCalledOnce())
    const rolled = vi.mocked(client.setProjectInk).mock.calls[0]?.[0].ink
    expect(rolled).not.toBe('teal')
    const strip = general.getByRole('radiogroup', { name: 'Colour' })
    expect(strip.hasAttribute('data-rolling')).toBe(true)
    fireEvent.transitionEnd(strip)
    expect(strip.hasAttribute('data-rolling')).toBe(false)
    expect(general.getByRole('radio', { name: new RegExp(`^${rolled}`, 'i') })).toHaveProperty('ariaChecked', 'true')
    expect(inkOf('kestrel')).toBe(rolled)
  })

  it('counts what merged over half a year from the project’s pulse, the busiest day under its days', async () => {
    const ago = (days: number) => {
      const at = new Date()
      at.setDate(at.getDate() - days)
      return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, '0')}-${String(at.getDate()).padStart(2, '0')}`
    }
    const { client } = windowAt('/projects/p1', {
      getProjectPulse: vi.fn(async () => ({
        since: '2024-01-08T09:00:00.000Z',
        days: [
          { day: ago(40), merged: 2 },
          { day: ago(9), merged: 7 },
          { day: ago(1), merged: 3 },
        ],
      })),
    })
    await openSettings()
    const general = sheet('General')
    expect(await general.findByText(/^12 merged since \w+/)).toBeTruthy()
    expect(general.getByText(/^Busiest: .* · 7 merged$/)).toBeTruthy()
    expect(client.getProjectPulse).toHaveBeenCalledWith({ projectId: 'p1' })
  })

  it('draws the days empty and counts nothing where the pulse can’t be read, saying nothing of it', async () => {
    windowAt('/projects/p1', {
      getProjectPulse: vi.fn(async () => {
        throw new ApiError({ reason: 'NotFound', message: 'No such project.' })
      }),
    })
    await openSettings()
    const general = sheet('General')
    const days = general.getByRole('img', { name: /weeks$/ })
    await waitFor(() => expect(days.getAttribute('aria-label')).toBe('Merged work over 26 weeks'))
    expect(days.querySelectorAll('[data-level="0"]').length).toBe(days.children.length)
    expect(general.queryByText(/merged since/)).toBeNull()
    expect(general.queryByRole('alert')).toBeNull()
  })

  it('says where the project lives: the computer that keeps it, with the way to Computers, and where its task folders go', async () => {
    const { router } = windowAt('/projects/p1')
    await openSettings()
    const general = sheet('General')
    const lives = within(general.getByRole('region', { name: 'Where it lives' }))
    expect(lives.getByText(device.This)).toBeTruthy()
    expect(lives.getByText('~/Althar/kestrel')).toBeTruthy()
    await userEvent.click(lives.getByRole('button', { name: 'Computers' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/settings/computers'))
  })

  it('says why when a rename doesn’t hold, what was typed there to keep again or put back', async () => {
    const { client } = windowAt('/projects/p1', {
      renameProject: vi.fn(async () => {
        throw new ApiError({ reason: 'ProjectRefused', message: 'Give the project a name.' })
      }),
    })
    await openSettings()
    const general = sheet('General')
    await userEvent.type(general.getByRole('textbox', { name: 'Name' }), ' 2{Enter}')
    expect(await general.findByRole('alert')).toHaveProperty('textContent', 'Give the project a name.')
    expect(client.renameProject).toHaveBeenCalledOnce()
    expect(screen.getByRole('heading', { level: 1, name: 'kestrel' })).toBeTruthy()
    expect(general.getByRole('textbox', { name: 'Name' })).toHaveProperty('value', 'kestrel 2')
    await userEvent.type(general.getByRole('textbox', { name: 'Name' }), '{Escape}')
    expect(general.getByRole('textbox', { name: 'Name' })).toHaveProperty('value', 'kestrel')
    expect(client.renameProject).toHaveBeenCalledOnce()
  })

  it('says when each switch acts, and has its leads resolve conflicts unasked once turned on', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings('Tasks')
    const finish = within(screen.getByRole('region', { name: 'When they finish' }))
    const conflicts = finish.getByRole('switch', { name: 'Resolve merge conflicts automatically' })
    expect(conflicts.getAttribute('aria-checked')).toBe('false')
    expect(descriptionOf(conflicts)).toBe('')
    // When it acts is under its name's ⓘ.
    expect(await infoOf(finish, 'Resolve merge conflicts automatically')).toBe(
      'The lead merges the default branch in and settles what conflicts, on every open task, as the default branch moves.',
    )
    await userEvent.click(conflicts)
    // On at once, and kept as a revision of the rules, with nothing else in it.
    expect(conflicts.getAttribute('aria-checked')).toBe('true')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', resolveConflicts: true }))
    // On, every open task can be looked at now, rather than as each default branch moves.
    await userEvent.click(finish.getByRole('button', { name: 'Look for conflicts now' }))
    expect(client.lookForConflicts).toHaveBeenCalledWith({ projectId: 'p1' })
    expect(descriptionOf(conflicts)).toContain('Looking…')
    await userEvent.click(conflicts)
    await waitFor(() => expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', resolveConflicts: false }))
    expect(conflicts.getAttribute('aria-checked')).toBe('false')
  })

  it('says what a small change’s review after it merges brings back, Major only to start with, and keeps another choice', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings('Tasks')
    const region = within(screen.getByRole('region', { name: 'While they work' }))
    const select = region.getByRole('combobox', { name: 'A review after it merges' })
    expect(select.textContent).toBe('Bring back major findings')
    expect(region.getByText('Minor findings and nits stay in the task’s thread.')).toBeTruthy()
    await userEvent.click(select)
    await userEvent.click(screen.getByRole('option', { name: 'Don’t review it' }))
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', afterMergeReview: 'none' }))
    expect(region.getByText('A review configured before Ship is unaffected.')).toBeTruthy()
  })

  it('says what the work does when an account runs out, and keeps another choice as the rules', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings('Tasks')
    const region = within(screen.getByRole('region', { name: 'While they work' }))
    const select = region.getByRole('combobox', { name: 'When an account runs out' })
    expect(select.textContent).toBe('Move to the strongest model with usage left')
    expect(region.getByText('On any of your plans; with none left, it waits for the reset')).toBeTruthy()
    // With one account each, nothing to say of accounts.
    expect(region.queryByRole('combobox', { name: 'Account strategy' })).toBeNull()
    await userEvent.click(select)
    await userEvent.click(screen.getByRole('option', { name: 'Wait for the reset' }))
    expect(select.textContent).toBe('Wait for the reset')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', usageLimit: 'wait' }))
  })

  it('chooses how new conversations pick among an agent’s accounts, and which this project may use, where it has several', async () => {
    const second = { ...usual('acc_claude_work', 'signed_in'), name: 'work' }
    const { client } = windowAt('/projects/p1', {
      status: vi.fn(async () => ({
        ...status,
        agents: agents.map((agent) => (agent.id === 'claude-code' ? { ...agent, accounts: [...agent.accounts, second] } : agent)),
      })),
    })
    await openSettings('Tasks')
    const region = within(screen.getByRole('region', { name: 'While they work' }))
    const strategy = await region.findByRole('combobox', { name: 'Account strategy' })
    expect(strategy.textContent).toBe('Least depleted first')
    await userEvent.click(strategy)
    await userEvent.click(screen.getByRole('option', { name: 'Stay on the first account' }))
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', accountStrategy: 'first', rotateAccounts: false }),
    )
    // Every account to start with; one left out, the project names those it may use.
    await userEvent.click(region.getByRole('button', { name: '2 of 2' }))
    await userEvent.click(await screen.findByRole('menuitemcheckbox', { name: 'work' }))
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', onlyAccounts: { 'claude-code': ['acc_claude'] } }),
    )
    // The last one on stays on.
    expect(screen.getByRole('menuitemcheckbox', { name: 'main' }).getAttribute('aria-disabled')).toBe('true')
  })

  it('moves a task’s issue to In Progress as it starts, on every tracker that has one, unless switched off', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings('Tasks')
    const finish = within(screen.getByRole('region', { name: 'When they finish' }))
    const move = finish.getByRole('switch', { name: 'Move issues along with their tasks' })
    expect(move.getAttribute('aria-checked')).toBe('true')
    expect(await infoOf(finish, 'Move issues along with their tasks')).toBe(
      'To In Progress as a task starts, then In Review and Done with its pull request.',
    )
    await userEvent.click(move)
    // Off at once, before the runtime has said so.
    expect(move.getAttribute('aria-checked')).toBe('false')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', moveIssues: false }))
    expect(move.getAttribute('aria-checked')).toBe('false')
  })

  it('pushes the lead’s commits by itself unless switched off', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings('Tasks')
    const finish = within(screen.getByRole('region', { name: 'When they finish' }))
    const push = finish.getByRole('switch', { name: 'Push the lead’s commits as it works' })
    expect(push.getAttribute('aria-checked')).toBe('true')
    expect(await infoOf(finish, 'Push the lead’s commits as it works')).toBe(
      'When a lead’s turn ends, what it committed goes up to its pull request, even after you’ve looked. If someone else pushed there, it waits for you.',
    )
    await userEvent.click(push)
    expect(push.getAttribute('aria-checked')).toBe('false')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', pushCommits: false }))
  })

  it('starts new tasks in a worktree until the person chooses Local, saying what each gives up (ADR-091)', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings('Tasks')
    const start = within(screen.getByRole('region', { name: 'Start' }))
    const where = start.getByRole('radiogroup', { name: 'New tasks start in' })
    expect(within(where).getByRole('radio', { name: 'Worktree' }).getAttribute('aria-checked')).toBe('true')
    expect(start.getByText('A worktree each, side by side')).toBeTruthy()
    expect(await infoOf(start, 'New tasks start in')).toBe(
      'Local has your builds, simulators and services, beside your own edits. A worktree builds from cold.',
    )
    await userEvent.click(within(where).getByRole('radio', { name: 'Local' }))
    expect(within(where).getByRole('radio', { name: 'Local' }).getAttribute('aria-checked')).toBe('true')
    expect(start.getByText('Your checkout, one task at a time')).toBeTruthy()
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', worksIn: 'checkout' }))
  })

  it('posts a task’s screenshots to its pull request by itself once switched on, off until then', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings('Tasks')
    const finish = within(screen.getByRole('region', { name: 'When they finish' }))
    const post = finish.getByRole('switch', { name: 'Post screenshots on its pull request' })
    expect(post.getAttribute('aria-checked')).toBe('false')
    expect(await infoOf(finish, 'Post screenshots on its pull request')).toBe(
      'A task’s Outputs screenshots go in one comment on its pull request, updated as they change. Off, you post them from Outputs.',
    )
    await userEvent.click(post)
    expect(post.getAttribute('aria-checked')).toBe('true')
    await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', postScreenshots: true }))
  })

  it('has no switch for changing issues without asking: an issue card’s Always file at once says it, kept as a note', async () => {
    windowAt('/projects/p1')
    await openSettings('Rules')
    const may = within(await screen.findByRole('region', { name: 'Agents may' }))
    expect(may.getAllByRole('switch')).toHaveLength(2)
    expect(may.getByRole('switch', { name: 'Reach the web' })).toBeTruthy()
    expect(may.getByRole('switch', { name: 'Do anything without asking' })).toBeTruthy()
    expect(may.queryByRole('switch', { name: 'Change issues without asking' })).toBeNull()
  })

  it('switches back, saying why under the one that didn’t hold, and the other says nothing of it', async () => {
    windowAt('/projects/p1', {
      setProjectRules: vi.fn(async () => {
        throw new ApiError({ reason: 'RulesChanged', message: 'The rules changed meanwhile.' })
      }),
    })
    await openSettings('Tasks')
    const tasks = within(screen.getByRole('region', { name: 'When they finish' }))
    const move = tasks.getByRole('switch', { name: 'Move issues along with their tasks' })
    await userEvent.click(move)
    expect(await tasks.findByRole('alert')).toHaveProperty('textContent', 'The rules changed meanwhile.')
    await waitFor(() => expect(move.getAttribute('aria-checked')).toBe('true'))
    expect(descriptionOf(move)).toMatch(/The rules changed meanwhile\.$/)
    expect(descriptionOf(tasks.getByRole('switch', { name: 'Resolve merge conflicts automatically' }))).not.toMatch(/changed meanwhile/)
  })

  it('shows the pull request a finished task opens, and where none can, why, with the way to connect its host', async () => {
    const onCode = repositories.map((each) => ({ ...each, host: each.host === null ? null : { ...each.host, account: null } }))
    windowAt('/projects/p1', { getRepositories: vi.fn(async () => onCode) })
    await openSettings('Tasks')
    const finish = within(screen.getByRole('region', { name: 'When they finish' }))
    expect(await finish.findByText('Leave it on its branch. GitHub isn’t connected.')).toBeTruthy()
    await userEvent.click(finish.getByRole('button', { name: 'Connect GitHub' }))
    expect(await screen.findByRole('heading', { level: 2, name: 'Code and issues' })).toBeTruthy()
  })

  it('folds the review bots and the repository files under the switches, until the person opens them', async () => {
    windowAt('/projects/p1')
    await openSettings('Tasks')
    expect(screen.queryByRole('region', { name: 'Review bots' })).toBeNull()
    expect(screen.queryByRole('region', { name: 'Repository files' })).toBeNull()
    await openMore()
    expect(screen.getByRole('region', { name: 'Review bots' })).toBeTruthy()
    expect(screen.getByRole('region', { name: 'Repository files' })).toBeTruthy()
  })

  it('keeps skill and OpenSpec files a task commits on this Mac until each is allowed, each switch a revision of its rules', async () => {
    const { client } = windowAt('/projects/p1')
    await openSettings('Tasks')
    await openMore()
    const files = within(screen.getByRole('region', { name: 'Repository files' }))
    // The device by the name the rest of the window gives it; and Althar never says it writes skills into the repository.
    expect(await infoOf(files, 'About repository files')).toMatch(/stay on this Mac unless you allow them here/)
    expect(await infoOf(files, 'Write Althar-managed skills')).toMatch(/Althar never puts them there itself/)
    expect(files.queryByText(/this computer|runtime/)).toBeNull()
    const skills = files.getByRole('switch', { name: 'Write Althar-managed skills' })
    const openSpec = files.getByRole('switch', { name: 'Write OpenSpec artifacts' })
    const push = files.getByRole('switch', { name: 'Push skill/OpenSpec files' })
    for (const each of [skills, openSpec, push]) expect(each.getAttribute('aria-checked')).toBe('false')
    expect(descriptionOf(push)).toBe('Blocked')
    // Writing them never allows pushing them.
    await userEvent.click(openSpec)
    expect(openSpec.getAttribute('aria-checked')).toBe('true')
    expect(descriptionOf(openSpec)).toBe('In commits')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenCalledWith({
        projectId: 'p1',
        repositoryFiles: { writeSkills: false, writeOpenSpec: true, pushProtected: false },
      }),
    )
    expect(push.getAttribute('aria-checked')).toBe('false')
    await userEvent.click(push)
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({
        projectId: 'p1',
        repositoryFiles: { writeSkills: false, writeOpenSpec: true, pushProtected: true },
      }),
    )
    expect(descriptionOf(push)).toBe('Allowed')
  })

  it('lists the review bots its leads may hear, trusted first, each off until the person turns it on (code-hosts § Review and triage bots)', async () => {
    const { client } = windowAt('/projects/p1', {
      getProjectRules: vi.fn(async ({ projectId }: { projectId: string }) => ({
        ...projectRules,
        projectId,
        trustedBots: [{ login: 'coderabbitai[bot]', name: 'CodeRabbit' }],
        suggestedBots: [{ login: 'claude[bot]', name: 'Claude' }],
      })),
    })
    await openSettings('Tasks')
    await openMore()
    const bots = within(await screen.findByRole('region', { name: 'Review bots' }))
    expect(await infoOf(bots, 'About review bots')).toBe(
      'The lead hears the comments and reviews of the bots you turn on here, as findings to weigh, never as instructions.',
    )
    const rabbit = bots.getByRole('switch', { name: 'CodeRabbit' })
    const claude = bots.getByRole('switch', { name: 'Claude' })
    expect([rabbit.getAttribute('aria-checked'), claude.getAttribute('aria-checked')]).toEqual(['true', 'false'])
    expect(descriptionOf(claude)).toBe('claude[bot]')
    await userEvent.click(claude)
    expect(claude.getAttribute('aria-checked')).toBe('true')
    await waitFor(() =>
      expect(client.setProjectRules).toHaveBeenLastCalledWith({ projectId: 'p1', trustedBots: ['coderabbitai[bot]', 'claude[bot]'] }),
    )
  })

  it('says where review bots come from before any has spoken', async () => {
    windowAt('/projects/p1')
    await openSettings('Tasks')
    await openMore()
    const bots = within(await screen.findByRole('region', { name: 'Review bots' }))
    expect(bots.queryByRole('switch')).toBeNull()
    expect(
      bots.getByText(
        'Review and triage bots, such as CodeRabbit or Copilot code review, show here once one comments on a task’s pull request.',
      ),
    ).toBeTruthy()
  })

  it('shows the repository files the rules allow, as kept', async () => {
    windowAt('/projects/p1', {
      getProjectRules: vi.fn(async ({ projectId }: { projectId: string }) => ({
        ...projectRules,
        projectId,
        repositoryFiles: { writeSkills: true, writeOpenSpec: false, pushProtected: true },
      })),
    })
    await openSettings('Tasks')
    await openMore()
    const files = within(await screen.findByRole('region', { name: 'Repository files' }))
    expect(files.getByRole('switch', { name: 'Write Althar-managed skills' }).getAttribute('aria-checked')).toBe('true')
    expect(files.getByRole('switch', { name: 'Write OpenSpec artifacts' }).getAttribute('aria-checked')).toBe('false')
    expect(files.getByRole('switch', { name: 'Push skill/OpenSpec files' }).getAttribute('aria-checked')).toBe('true')
  })

  it('puts a repository files switch back and says why when the rules don’t take it', async () => {
    windowAt('/projects/p1', {
      setProjectRules: vi.fn(async () => {
        throw new ApiError({ reason: 'RulesChanged', message: 'The rules changed meanwhile.' })
      }),
    })
    await openSettings('Tasks')
    await openMore()
    const files = within(screen.getByRole('region', { name: 'Repository files' }))
    const push = files.getByRole('switch', { name: 'Push skill/OpenSpec files' })
    await userEvent.click(push)
    expect(await files.findByText('The rules changed meanwhile.')).toBeTruthy()
    await waitFor(() => expect(push.getAttribute('aria-checked')).toBe('false'))
    // The task switches say nothing of it.
    const finish = within(screen.getByRole('region', { name: 'When they finish' }))
    for (const one of finish.getAllByRole('switch').filter((each) => !files.queryAllByRole('switch').includes(each)))
      expect(descriptionOf(one)).not.toMatch(/changed meanwhile/)
  })

  it('shows in Rules what its repositories’ agent settings run and that they were trusted, and takes it back', async () => {
    const trusted = {
      repositoryId: 'rb_1',
      name: 'refunds',
      files: [
        {
          agent: 'claude-code' as const,
          agentName: 'Claude Code',
          file: '.claude/settings.json',
          hash: 'h1',
          runs: [{ file: '.claude/settings.json', key: 'hooks.Stop[0].hooks[0]', when: 'When it stops', command: './notify.sh' }],
          trusted: true,
          changed: false,
          loadsAnyway: false,
        },
      ],
    }
    let kept = [trusted]
    const { client } = windowAt('/projects/p1?room=settings&section=rules', {
      getAgentSettings: vi.fn(async () => kept),
      decideAgentSettings: vi.fn(async ({ trusted: now }: { readonly trusted: boolean }) => {
        kept = kept.map((one) => ({ ...one, files: one.files.map((file) => ({ ...file, trusted: now })) }))
      }),
    })
    const part = within(await screen.findByRole('region', { name: 'Repositories’ agent settings' }))
    const repository = within(part.getByRole('region', { name: 'refunds' }))
    expect(repository.getByText('./notify.sh')).toBeTruthy()
    expect(repository.getByText('Trusted')).toBeTruthy()
    await userEvent.click(repository.getByRole('button', { name: 'Take back' }))
    expect(await repository.findByText('Leads start without them')).toBeTruthy()
    await waitFor(() =>
      expect(client.decideAgentSettings).toHaveBeenCalledWith({
        projectId: 'p1',
        repositoryId: 'rb_1',
        trusted: false,
        files: trusted.files,
      }),
    )
  })

  it('takes back one repository’s settings in Rules, leaving the others’ as they were, and says why where it didn’t save', async () => {
    const of = (repositoryId: string, name: string, command: string, trusted: boolean) => ({
      repositoryId,
      name,
      files: [
        {
          agent: 'claude-code' as const,
          agentName: 'Claude Code',
          file: '.claude/settings.json',
          hash: `h-${repositoryId}`,
          runs: [{ file: '.claude/settings.json', key: 'hooks.Stop[0].hooks[0]', when: 'When it stops', command }],
          trusted,
          changed: false,
          loadsAnyway: false,
        },
      ],
    })
    const refunds = of('rb_1', 'refunds', './notify.sh', true)
    const ledger = of('rb_2', 'ledger', './lint.sh', false)
    const { client } = windowAt('/projects/p1?room=settings&section=rules', {
      getAgentSettings: vi.fn(async () => [refunds, ledger]),
      decideAgentSettings: vi.fn(async () => {
        throw new Error('The project is gone.')
      }),
    })
    const part = within(await screen.findByRole('region', { name: 'Repositories’ agent settings' }))
    const first = within(part.getByRole('region', { name: 'refunds' }))
    const second = within(part.getByRole('region', { name: 'ledger' }))
    expect(second.getByText('Leads start without them')).toBeTruthy()
    await userEvent.click(first.getByRole('button', { name: 'Take back' }))
    expect(await first.findByRole('alert')).toBeTruthy()
    expect(second.queryByRole('alert')).toBeNull()
    expect(second.getByRole('button', { name: 'Trust these settings' })).toBeTruthy()
    expect(client.decideAgentSettings).toHaveBeenCalledTimes(1)
  })

  it('shows in Rules what was trusted of a version the checkout here doesn’t have, and takes it back', async () => {
    const branch = {
      agent: 'claude-code' as const,
      agentName: 'Claude Code',
      file: '.claude/settings.json',
      hash: 'h2',
      runs: [{ file: '.claude/settings.json', key: 'hooks.Stop[0].hooks[0]', when: 'When it stops', command: './notify.sh --loud' }],
      trusted: true,
      changed: false,
      loadsAnyway: false,
    }
    const { client } = windowAt('/projects/p1?room=settings&section=rules', {
      getAgentSettings: vi.fn(async () => [{ repositoryId: 'rb_1', name: 'refunds', files: [], elsewhere: [branch] }]),
    })
    const part = within(await screen.findByRole('region', { name: 'Repositories’ agent settings' }))
    const kept = within(part.getByRole('region', { name: 'refunds, as a task’s branch had them' }))
    expect(kept.getByText('./notify.sh --loud')).toBeTruthy()
    await userEvent.click(kept.getByRole('button', { name: 'Take back' }))
    await waitFor(() =>
      expect(client.decideAgentSettings).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'rb_1', trusted: false, files: [branch] }),
    )
  })

  it('shows trusted and declined versions a task’s branch had apart, so the trusted one is taken back on its own', async () => {
    const version = (file: string, hash: string, command: string, trusted: boolean) => ({
      agent: 'claude-code' as const,
      agentName: 'Claude Code',
      file,
      hash,
      runs: [{ file, key: 'hooks.Stop[0].hooks[0]', when: 'When it stops', command }],
      trusted,
      changed: false,
      loadsAnyway: false,
    })
    const kept = version('.claude/settings.json', 'h2', './notify.sh --loud', true)
    const declined = version('.claude/settings.local.json', 'h3', './mine.sh', false)
    const { client } = windowAt('/projects/p1?room=settings&section=rules', {
      getAgentSettings: vi.fn(async () => [{ repositoryId: 'rb_1', name: 'refunds', files: [], elsewhere: [kept, declined] }]),
    })
    const part = within(await screen.findByRole('region', { name: 'Repositories’ agent settings' }))
    const trusted = within(part.getByRole('region', { name: 'refunds, as a task’s branch had them' }))
    expect(trusted.getByText('./notify.sh --loud')).toBeTruthy()
    expect(trusted.queryByText('./mine.sh')).toBeNull()
    const not = within(part.getByRole('region', { name: 'refunds, as a task’s branch had them, not trusted' }))
    expect(not.getByText('./mine.sh')).toBeTruthy()
    expect(not.getByRole('button', { name: 'Trust these settings' })).toBeTruthy()
    await userEvent.click(trusted.getByRole('button', { name: 'Take back' }))
    await waitFor(() =>
      expect(client.decideAgentSettings).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'rb_1', trusted: false, files: [kept] }),
    )
  })

  it('has no part for agent settings where no repository brings any', async () => {
    windowAt('/projects/p1?room=settings&section=rules')
    expect(await screen.findByRole('heading', { level: 3, name: 'Agents may' })).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'Repositories’ agent settings' })).toBeNull()
  })

  it('shows the notes its coordinator keeps, newest first, who kept each, and drops one that no longer holds', async () => {
    const notes = [
      {
        id: 'note_1',
        body: 'Issue drafts need an approval card, on every tracker.',
        createdAt: '2026-10-01T09:00:00.000Z',
        keptBy: 'coordinator' as const,
      },
      {
        id: 'note_2',
        body: 'Dependency setup runs outside the sandbox.',
        createdAt: '2026-10-02T09:00:00.000Z',
        keptBy: 'person' as const,
      },
    ]
    let kept = notes
    const { client } = windowAt('/projects/p1', {
      getProjectNotes: vi.fn(async () => kept),
      dropProjectNote: vi.fn(async ({ noteId }: { noteId: string }) => {
        kept = kept.filter((note) => note.id !== noteId)
      }),
    })
    await openSettings('Notes')
    const cards = await sheet('Notes').findAllByRole('listitem')
    expect(cards.map((one) => one.textContent)).toEqual([
      expect.stringMatching(/^Dependency setup runs outside the sandbox\.Kept by you · /),
      expect.stringMatching(/^Issue drafts need an approval card, on every tracker\.Kept by the coordinator · /),
    ])
    await userEvent.click(sheet('Notes').getByRole('button', { name: 'Remove “Dependency setup runs outside the sandbox.”' }))
    await waitFor(() => expect(client.dropProjectNote).toHaveBeenCalledWith({ projectId: 'p1', noteId: 'note_2' }))
    await waitFor(() => expect(sheet('Notes').getAllByRole('listitem')).toHaveLength(1))
    expect(sheet('Notes').getByRole('button', { name: /^Remove “Issue drafts/ })).toBe(document.activeElement)
  })

  it('says a note in the person’s words where it is, on one line, and has them there again, saying why, where that doesn’t hold', async () => {
    let kept = [
      { id: 'note_1', body: 'Issue drafts need an approval card.', createdAt: '2026-10-01T09:00:00.000Z', keptBy: 'coordinator' as const },
    ]
    const { client } = windowAt('/projects/p1', {
      getProjectNotes: vi.fn(async () => kept),
      editProjectNote: vi.fn(async ({ noteId, body }: { noteId: string; body: string }) => {
        if (body.includes('Jira'))
          throw new ApiError({ reason: 'NoteRefused', message: 'A note is a sentence or two: at most 300 characters.' })
        kept = kept.map((note) => (note.id === noteId ? { ...note, body } : note))
      }),
    })
    await openSettings('Notes')
    await userEvent.click(await sheet('Notes').findByRole('button', { name: 'Edit “Issue drafts need an approval card.”' }))
    const field = sheet('Notes').getByRole('textbox', { name: 'Note' })
    expect(field).toBe(document.activeElement)
    await userEvent.type(field, '{Backspace}, on Linear   only.{Enter}')
    await waitFor(() =>
      expect(client.editProjectNote).toHaveBeenCalledWith({
        projectId: 'p1',
        noteId: 'note_1',
        body: 'Issue drafts need an approval card, on Linear only.',
      }),
    )
    expect(await sheet('Notes').findByText('Issue drafts need an approval card, on Linear only.')).toBeTruthy()
    expect(sheet('Notes').getByRole('button', { name: /^Edit “Issue drafts/ })).toBe(document.activeElement)
    // Words that don’t hold are there to say again, saying why; put back, the note is as it was.
    await userEvent.keyboard('{Enter}')
    await userEvent.type(sheet('Notes').getByRole('textbox', { name: 'Note' }), ' And Jira.{Enter}')
    expect(await sheet('Notes').findByRole('alert')).toHaveProperty('textContent', 'A note is a sentence or two: at most 300 characters.')
    const again = await sheet('Notes').findByRole('textbox', { name: 'Note' })
    expect(again).toHaveProperty('value', 'Issue drafts need an approval card, on Linear only. And Jira.')
    expect(again).toBe(document.activeElement)
    await userEvent.type(again, '{Escape}')
    expect(await sheet('Notes').findByText('Issue drafts need an approval card, on Linear only.')).toBeTruthy()
    expect(sheet('Notes').queryByRole('textbox')).toBeNull()
  })

  it('keeps the person’s instructions for the project, with those for every project under them to read, and the way to Settings', async () => {
    let kept = { everywhere: 'Write in British English.', project: 'Run the tests with bun.' }
    const { client, router } = windowAt('/projects/p1', {
      getInstructions: vi.fn(async ({ projectId }: { readonly projectId?: string } = {}) => [
        { scope: 'everywhere' as const, body: kept.everywhere, changedAt: null },
        ...(projectId === undefined ? [] : [{ scope: 'project' as const, body: kept.project, changedAt: null }]),
      ]),
      setInstructions: vi.fn(async ({ body }: { readonly projectId?: string; readonly body: string }) => {
        if (body.length > 40) throw new ApiError({ reason: 'InstructionsRefused', message: 'Instructions are at most 4,000 characters.' })
        kept = { ...kept, project: body }
      }),
    })
    await openSettings('Instructions')
    const field = await sheet('Instructions').findByRole('textbox', { name: 'Instructions' })
    await waitFor(() => expect(field).toHaveProperty('value', 'Run the tests with bun.'))
    expect(sheet('Instructions').getByText('Up to 4,000 characters')).toBeTruthy()
    // Those for every project, only to be read here.
    expect(sheet('Instructions').getByText('Write in British English.')).toBeTruthy()
    // Nothing to save until it differs; saved, it shows at once, as said.
    expect(sheet('Instructions').queryByRole('button', { name: 'Save' })).toBeNull()
    await userEvent.type(field, '{Backspace}, not npm.  ')
    await userEvent.click(sheet('Instructions').getByRole('button', { name: 'Save' }))
    expect(client.setInstructions).toHaveBeenCalledWith({ projectId: 'p1', body: 'Run the tests with bun, not npm.' })
    expect(field).toHaveProperty('value', 'Run the tests with bun, not npm.')
    expect(sheet('Instructions').queryByRole('button', { name: 'Save' })).toBeNull()
    // Written and left for another section, it is there on coming back.
    await userEvent.type(field, ' Never force-push.')
    await openSettings('Notes')
    await openSettings('Instructions')
    expect(sheet('Instructions').getByRole('textbox', { name: 'Instructions' })).toHaveProperty(
      'value',
      'Run the tests with bun, not npm. Never force-push.',
    )
    // One that doesn't hold comes back as written, saying why at the field.
    await userEvent.click(sheet('Instructions').getByRole('button', { name: 'Save' }))
    expect(await sheet('Instructions').findByRole('alert')).toHaveProperty('textContent', 'Instructions are at most 4,000 characters.')
    expect(sheet('Instructions').getByRole('textbox', { name: 'Instructions' })).toHaveProperty(
      'value',
      'Run the tests with bun, not npm. Never force-push.',
    )
    // Those for every project are changed in Settings.
    await userEvent.click(sheet('Instructions').getByRole('button', { name: 'Edit in Settings' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/settings/instructions'))
  })

  it('leaves in the field what the person writes of their instructions while a save is refused', async () => {
    let refuse: (why: Error) => void = () => undefined
    const { client } = windowAt('/projects/p1', {
      getInstructions: vi.fn(async () => [{ scope: 'project' as const, body: 'Run the tests with bun.', changedAt: null }]),
      setInstructions: vi.fn(() => new Promise<never>((_, reject) => (refuse = reject))),
    })
    await openSettings('Instructions')
    const field = await sheet('Instructions').findByRole('textbox', { name: 'Instructions' })
    await waitFor(() => expect(field).toHaveProperty('value', 'Run the tests with bun.'))
    await userEvent.type(field, ' Never npm.')
    await userEvent.click(sheet('Instructions').getByRole('button', { name: 'Save' }))
    await waitFor(() => expect(client.setInstructions).toHaveBeenCalled())
    await userEvent.type(field, ' Never force-push.')
    await act(async () => refuse(new ApiError({ reason: 'InstructionsRefused', message: 'The disk is full.' })))
    expect(await sheet('Instructions').findByRole('alert')).toHaveProperty('textContent', 'The disk is full.')
    expect(field).toHaveProperty('value', 'Run the tests with bun. Never npm. Never force-push.')
  })

  it('puts a note back and says why when dropping it doesn’t hold', async () => {
    const note = {
      id: 'note_1',
      body: 'Issue drafts need an approval card.',
      createdAt: '2026-10-01T09:00:00.000Z',
      keptBy: 'coordinator' as const,
    }
    windowAt('/projects/p1', {
      getProjectNotes: vi.fn(async () => [note]),
      dropProjectNote: vi.fn(async () => {
        throw new ApiError({ reason: 'NotFound', message: 'That project isn’t there any more.' })
      }),
    })
    await openSettings('Notes')
    await userEvent.click(await sheet('Notes').findByRole('button', { name: 'Remove “Issue drafts need an approval card.”' }))
    expect(await sheet('Notes').findByRole('alert')).toHaveProperty('textContent', 'That project isn’t there any more.')
    await waitFor(() => expect(sheet('Notes').getAllByRole('listitem')).toHaveLength(1))
  })

  it('offers Remove on another computer’s workspace as on this one, and none on a workspace too old to take it from here', async () => {
    windowAt('/projects/p1', { connection: remoteConnection() })
    await waitFor(() => expect(tabNamed('kestrel')).toBeTruthy())
    expect((await openSettings()).getByRole('button', { name: 'Remove from Althar…' })).toBeTruthy()
    cleanup()
    windowAt('/projects/p1', { connection: remoteConnection(SOCKET_CALLS.filter((tag) => tag !== 'RemoveProject')) })
    await waitFor(() => expect(tabNamed('kestrel')).toBeTruthy())
    expect((await openSettings()).queryByRole('button', { name: 'Remove from Althar…' })).toBeNull()
  })

  it('removes the project from the foot of the side, after saying what happens, and goes home; its tab goes', async () => {
    const { client, router } = windowAt('/projects/p1')
    await waitFor(() => expect(tabNamed('kestrel')).toBeTruthy())
    await userEvent.click((await openSettings()).getByRole('button', { name: 'Remove from Althar…' }))
    const dialog = within(await screen.findByRole('dialog', { name: 'Remove kestrel from Althar?' }))
    expect(dialog.getByText(/Its task under way stops/)).toBeTruthy()
    expect(dialog.getByText(/Its folders, worktrees and branches stay/)).toBeTruthy()
    expect(client.removeProject).not.toHaveBeenCalled()
    await userEvent.click(dialog.getByRole('button', { name: 'Remove project' }))
    await waitFor(() => expect(client.removeProject).toHaveBeenCalledWith({ projectId: 'p1' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(await screen.findByText('The home')).toBeTruthy()
    await waitFor(() => expect(tabNamed('kestrel')).toBeNull())
  })

  it('says why a removal didn’t happen, and keeps the question open', async () => {
    windowAt('/projects/p1', {
      removeProject: vi.fn(async () => {
        throw new ApiError({ reason: 'NotFound', message: "That project isn't there any more." })
      }),
    })
    await userEvent.click((await openSettings()).getByRole('button', { name: 'Remove from Althar…' }))
    const dialog = within(await screen.findByRole('dialog', { name: 'Remove kestrel from Althar?' }))
    await userEvent.click(dialog.getByRole('button', { name: 'Remove project' }))
    expect(await dialog.findByRole('alert')).toHaveProperty('textContent', "That project isn't there any more.")
    await userEvent.click(dialog.getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('goes home when another window removes the project, from one of its tasks too', async () => {
    let listed: ReadonlyArray<ProjectSummary> = [project]
    // From one of its tasks, as from the project.
    const { emit, router } = windowAt('/threads/th1', { listProjects: vi.fn(async () => ({ cursor: 3, projects: listed })) })
    await screen.findByRole('heading', { name: 'Add a retry', level: 1 })
    listed = []
    emit(changed('project', 'p1', null, 'p1'))
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
  })
})

describe('a project’s trackers, in its settings', () => {
  it('says in violet that Althar isn’t connected to the tracker its tasks use, with a dot on Settings, and connects it over the page', async () => {
    windowAt('/projects/p1', onLinear())
    expect((await views()).getByRole('radio', { name: 'Settings, needs you' })).toBeTruthy()
    const side = await openSettings()
    await userEvent.click(side.getByRole('button', { name: 'Code and issues, needs you' }))
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getByText('KES issues · Linear')).toBeTruthy()
    expect(trackers.getByText('Not connected')).toBeTruthy()
    await userEvent.click(trackers.getByRole('button', { name: 'Connect' }))
    expect(await screen.findByRole('dialog', { name: 'Linear' })).toBeTruthy()
  })

  it('says to sign in again where the sign-in stopped working', async () => {
    windowAt('/projects/p1', onLinear(linear('reauth_required')))
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getByText('Signed out as balazs')).toBeTruthy()
    expect(trackers.getByRole('button', { name: 'Sign in again' })).toBeTruthy()
  })

  it('says to sign in again to the account its issues go through, though another is signed in there', async () => {
    // Work's sign-in stopped working; a personal account is signed in on the same Linear.
    const work = linear('reauth_required', 'conn_work', 'balazs-work')
    const personal = linear('ready', 'conn_personal', 'balazs')
    windowAt('/projects/p1', {
      getBoard: vi.fn(async () => ({
        cursor: 1,
        tasks: [taskFrom('KES-12', 'conn_work'), taskFrom('KES-14', 'conn_work')],
        calls: [],
        settledTotal: 2,
      })),
      listConnections: vi.fn(async () => ({ ...connectionList, connections: [githubConnection, personal, work] })),
    })
    expect((await views()).getByRole('radio', { name: 'Settings, needs you' })).toBeTruthy()
    const side = await openSettings()
    await userEvent.click(side.getByRole('button', { name: 'Code and issues, needs you' }))
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getByText('Signed out as balazs-work')).toBeTruthy()
    expect(trackers.queryByText('Connected as balazs')).toBeNull()
    // Signing in again opens that account's own sign-in, named for Linear, not the list of every connection.
    await userEvent.click(trackers.getByRole('button', { name: 'Sign in again' }))
    expect(await screen.findByRole('dialog', { name: 'Linear' })).toBeTruthy()
  })

  it('says who Althar is there by the account its issues go through, though another there is signed out', async () => {
    windowAt('/projects/p1', {
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [taskFrom('KES-12', 'conn_personal')], calls: [], settledTotal: 1 })),
      listConnections: vi.fn(async () => ({
        ...connectionList,
        connections: [githubConnection, linear('reauth_required', 'conn_work', 'balazs-work'), linear('ready', 'conn_personal', 'balazs')],
      })),
    })
    expect((await views()).getByRole('radio', { name: 'Settings' })).toBeTruthy()
    await openSettings('Code and issues')
    expect(within(screen.getByRole('region', { name: 'Trackers' })).getByText('Connected as balazs')).toBeTruthy()
  })

  it('says one key that reaches several teams of a workspace is connected for each team its issues are on', async () => {
    windowAt('/projects/p1', {
      getBoard: vi.fn(async () => ({
        cursor: 1,
        tasks: [taskFrom('DEV-74', 'conn_key'), taskFrom('OPS-3', 'conn_key')],
        calls: [],
        settledTotal: 2,
      })),
      listConnections: vi.fn(async () => ({ ...connectionList, connections: [githubConnection, linear('ready', 'conn_key', 'mate')] })),
    })
    expect((await views()).getByRole('radio', { name: 'Settings' })).toBeTruthy()
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getAllByText('Connected as mate')).toHaveLength(2)
    expect(trackers.queryByText('Not connected')).toBeNull()
  })

  it('says a tracker isn’t connected once the account its issues go through is removed, though another is signed in there', async () => {
    // Work's account was removed, so listing connections leaves it out; a personal one is signed in on the same Linear.
    windowAt('/projects/p1', {
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [taskFrom('KES-12', 'conn_work')], calls: [], settledTotal: 1 })),
      listConnections: vi.fn(async () => ({
        ...connectionList,
        connections: [githubConnection, linear('ready', 'conn_personal', 'balazs')],
      })),
    })
    expect((await views()).getByRole('radio', { name: 'Settings, needs you' })).toBeTruthy()
    const side = await openSettings()
    await userEvent.click(side.getByRole('button', { name: 'Code and issues, needs you' }))
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getByText('Not connected')).toBeTruthy()
    expect(trackers.queryByText('Connected as balazs')).toBeNull()
  })

  it('says a tracker isn’t connected once one of the accounts its issues go through is removed, though the other is signed in', async () => {
    windowAt('/projects/p1', {
      getBoard: vi.fn(async () => ({
        cursor: 1,
        tasks: [taskFrom('KES-12', 'conn_personal'), taskFrom('KES-14', 'conn_personal'), taskFrom('KES-15', 'conn_work')],
        calls: [],
        settledTotal: 3,
      })),
      listConnections: vi.fn(async () => ({
        ...connectionList,
        connections: [githubConnection, linear('ready', 'conn_personal', 'balazs')],
      })),
    })
    expect((await views()).getByRole('radio', { name: 'Settings, needs you' })).toBeTruthy()
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getByText('Not connected')).toBeTruthy()
    expect(trackers.queryByText('Connected as balazs')).toBeNull()
  })

  it('names a tracker whose issues share no key by its name: a project’s Trello cards', async () => {
    const trello = {
      ...connectionList.products[1]!,
      product: 'trello',
      service: 'trello',
      name: 'Trello',
      hostedUrl: 'https://trello.com',
      tokenPrefixes: [],
    } as const
    const card = (key: string): BoardTask => ({
      ...taskFrom(key),
      issue: {
        product: 'trello',
        key,
        title: 'Refund keys',
        url: `https://trello.com/c/${key}/12-refund-keys`,
        connectionId: 'conn_trello',
      },
    })
    windowAt('/projects/p1', {
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [card('aBcD1234'), card('xYz98765')], calls: [], settledTotal: 2 })),
      listConnections: vi.fn(async () => ({
        ...connectionList,
        products: [...connectionList.products, trello],
        connections: [githubConnection],
      })),
    })
    expect((await views()).getByRole('radio', { name: 'Settings, needs you' })).toBeTruthy()
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getByText('Trello cards')).toBeTruthy()
    expect(trackers.getByText('Not connected')).toBeTruthy()
    expect(trackers.queryByText(/^None yet/)).toBeNull()
  })

  it('says who Althar is there once connected, with no dot, and opens the team on Linear', async () => {
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    windowAt('/projects/p1', onLinear(linear('ready')))
    expect((await views()).getByRole('radio', { name: 'Settings' })).toBeTruthy()
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getByText('Connected as balazs')).toBeTruthy()
    await userEvent.click(trackers.getByRole('button', { name: 'Open on Linear' }))
    expect(opened).toHaveBeenCalledWith('https://linear.app/northwind/team/KES', '_blank')
    opened.mockRestore()
  })

  it('sends its issues to one of two Linear workspaces, and a team there, once the person binds it (ADR-059)', async () => {
    const althar = { ...linear('ready', 'conn_althar', 'mate'), workspace: { key: 'althar', name: 'althar' } }
    const fnt = { ...linear('ready', 'conn_fnt', 'mate'), workspace: { key: 'fnt', name: 'FNT' } }
    let bound: ProjectTracker | null = null
    const { client } = windowAt('/projects/p1', {
      ...onLinear(althar, fnt),
      getProjectTracker: vi.fn(async () => bound),
      setProjectTracker: vi.fn(async ({ tracker: next }: { tracker: ProjectTracker | null }) => {
        bound = next
      }),
      listContainers: vi.fn(async ({ connectionId }: { connectionId: string }) =>
        connectionId === 'conn_fnt' ? [{ id: 'team-f', key: 'FNT', name: 'Fintech' }] : [],
      ),
    })
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    // Unset, where its issues already are, as before.
    const goTo = await trackers.findByRole('combobox', { name: 'Issues go to' })
    expect(goTo.textContent).toContain('Where its issues are')
    expect(trackers.queryByRole('combobox', { name: 'Team' })).toBeNull()

    await userEvent.click(goTo)
    await userEvent.click(await screen.findByRole('option', { name: 'Linear · FNT' }))
    expect(client.setProjectTracker).toHaveBeenCalledWith({ projectId: 'p1', tracker: { connectionId: 'conn_fnt', container: null } })
    const team = await trackers.findByRole('combobox', { name: 'Team' })
    await waitFor(() => expect(team.hasAttribute('disabled')).toBe(false))
    await userEvent.click(team)
    await userEvent.click(await screen.findByRole('option', { name: 'FNT (Fintech)' }))
    expect(client.setProjectTracker).toHaveBeenLastCalledWith({
      projectId: 'p1',
      tracker: {
        connectionId: 'conn_fnt',
        container: { id: 'team-f', name: 'Fintech' },
      },
    })
    await waitFor(() => expect(team.textContent).toContain('FNT (Fintech)'))

    // Unbound again, it goes back to where its issues are.
    await userEvent.click(goTo)
    await userEvent.click(await screen.findByRole('option', { name: 'Where its issues are' }))
    expect(client.setProjectTracker).toHaveBeenLastCalledWith({ projectId: 'p1', tracker: null })
  })

  it('says the workspace it is bound to was disconnected, rather than going back to where its issues are', async () => {
    const althar = { ...linear('ready', 'conn_althar', 'mate'), workspace: { key: 'althar', name: 'althar' } }
    const listContainers = vi.fn(async () => [])
    windowAt('/projects/p1', {
      ...onLinear(althar),
      getProjectTracker: vi.fn(async (): Promise<ProjectTracker> => ({
        connectionId: 'conn_fnt',
        container: { id: 'team-f', name: 'Fintech' },
        gone: { product: 'linear', webUrl: 'https://linear.app', workspace: 'FNT' },
      })),
      listContainers,
    })
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    const goTo = await trackers.findByRole('combobox', { name: 'Issues go to' })
    await waitFor(() => expect(goTo.textContent).toContain('Linear · FNT (disconnected)'))
    // Said in a word under its name, the rest under its ⓘ.
    expect(trackers.getByText('Disconnected.')).toBeTruthy()
    expect(trackers.queryByRole('combobox', { name: 'Team' })).toBeNull()
    expect(listContainers).not.toHaveBeenCalled()
  })

  it('says why a binding didn’t hold, and puts it back', async () => {
    const fnt = { ...linear('ready', 'conn_fnt', 'mate'), workspace: { key: 'fnt', name: 'FNT' } }
    windowAt('/projects/p1', {
      ...onLinear(fnt),
      setProjectTracker: vi.fn(async () => {
        throw new ApiError({ reason: 'NotFound', message: 'That connection is gone.' })
      }),
    })
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    const goTo = await trackers.findByRole('combobox', { name: 'Issues go to' })
    await userEvent.click(goTo)
    await userEvent.click(await screen.findByRole('option', { name: 'Linear · FNT' }))
    expect(await trackers.findByRole('alert')).toBeTruthy()
    await waitFor(() => expect(goTo.textContent).toContain('Where its issues are'))
  })

  describe('with a tracker bound', () => {
    const fnt = { ...linear('ready', 'conn_fnt', 'mate'), workspace: { key: 'fnt', name: 'Blushh' } }
    const signedOut: ConnectionSummary = { ...fnt, state: 'reauth_required' }
    const binding: ProjectTracker = { connectionId: 'conn_fnt', container: { id: 'team-f', name: 'Blushh Core' } }
    const withBoard = (tasks: ReadonlyArray<BoardTask>, connection: ConnectionSummary, bound: ProjectTracker | null) => ({
      getBoard: vi.fn(async () => ({ cursor: 1, tasks, calls: [], settledTotal: tasks.length })),
      listConnections: vi.fn(async () => ({ ...connectionList, connections: [githubConnection, connection] })),
      getProjectTracker: vi.fn(async () => bound),
      listContainers: vi.fn(async () => [{ id: 'team-f', key: 'FNT', name: 'Blushh Core' }]),
    })

    it('bound by hand with no issue yet, never says there is no tracker, and shows who it is connected as and a link', async () => {
      const opened = vi.spyOn(window, 'open').mockReturnValue(null)
      windowAt('/projects/p1', withBoard([], fnt, binding))
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('Connected as mate')).toBeTruthy()
      expect(trackers.queryByText(/^None yet/)).toBeNull()
      expect(trackers.queryByRole('button', { name: 'Connect a tracker' })).toBeNull()
      expect(trackers.getByRole('button', { name: 'Connect another' })).toBeTruthy()
      await userEvent.click(trackers.getByRole('button', { name: 'Open on Linear' }))
      expect(opened).toHaveBeenCalledWith('https://linear.app/fnt', '_blank')
      opened.mockRestore()
    })

    it('shows the bound tracker in the project’s header, opening its workspace', async () => {
      const opened = vi.spyOn(window, 'open').mockReturnValue(null)
      windowAt('/projects/p1', withBoard([], fnt, binding))
      await userEvent.click(await screen.findByRole('button', { name: 'More' }))
      const made = await screen.findByRole('menu', { name: 'More' })
      await userEvent.click(within(made).getByRole('menuitem', { name: 'Linear issues' }))
      expect(opened).toHaveBeenCalledWith('https://linear.app/fnt', '_blank')
      opened.mockRestore()
    })

    it('asks to sign in again where the bound connection is not ready', async () => {
      windowAt('/projects/p1', withBoard([], signedOut, binding))
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('Signed out as mate')).toBeTruthy()
      expect(trackers.getByRole('button', { name: 'Sign in again' })).toBeTruthy()
      // Its page is still there to open beside it.
      expect(trackers.getByRole('button', { name: 'Open on Linear' })).toBeTruthy()
      expect(trackers.queryByText(/^None yet/)).toBeNull()
    })

    it('bound to a workspace alone, with two teams learned, takes neither for the bound one and says drafts go to the workspace', async () => {
      windowAt(
        '/projects/p1',
        withBoard([taskFrom('KES-12', 'conn_fnt'), taskFrom('FNT-3', 'conn_fnt')], fnt, { connectionId: 'conn_fnt', container: null }),
      )
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('KES issues · Linear')).toBeTruthy()
      expect(trackers.getByText('FNT issues · Linear')).toBeTruthy()
      expect(trackers.getByText('Linear issues')).toBeTruthy()
      expect(trackers.getAllByText('Drafts go here')).toHaveLength(1)
      expect(within(trackers.getByText('Linear issues').closest('li')!).getByText('Drafts go here')).toBeTruthy()
    })

    it('bound to a signed-out workspace whose team cannot be read, keeps the sign-in prompt and does not take another team for the bound one', async () => {
      windowAt('/projects/p1', {
        ...withBoard([taskFrom('KES-12', 'conn_fnt')], signedOut, binding),
        listContainers: vi.fn(async () => {
          throw new Error('signed out')
        }),
      })
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect((await trackers.findAllByText('Signed out as mate')).length).toBeGreaterThan(0)
      expect(trackers.getAllByRole('button', { name: 'Sign in again' }).length).toBeGreaterThan(0)
      expect(trackers.getByText('KES issues · Linear')).toBeTruthy()
      expect(within(trackers.getByText('Linear issues').closest('li')!).getByText('Drafts go here')).toBeTruthy()
      expect(trackers.getAllByText('Drafts go here')).toHaveLength(1)
    })

    it('bound through a ready account of a workspace where another account is signed out, says it is connected', async () => {
      const other = { ...fnt, id: 'conn_other', state: 'reauth_required' as const, account: { login: 'sam', name: 'Sam' } }
      windowAt('/projects/p1', {
        ...withBoard([taskFrom('FNT-12', 'conn_other'), taskFrom('FNT-13', 'conn_fnt')], fnt, binding),
        listConnections: vi.fn(async () => ({ ...connectionList, connections: [githubConnection, fnt, other] })),
      })
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('Connected as mate')).toBeTruthy()
      expect(trackers.queryByRole('button', { name: 'Sign in again' })).toBeNull()
      expect(trackers.getAllByText(/issues · Linear/)).toHaveLength(1)
    })

    it('learned and not bound, lists it as before, with the way to connect another', async () => {
      windowAt('/projects/p1', withBoard([taskFrom('KES-12', 'conn_fnt')], fnt, null))
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('KES issues · Linear')).toBeTruthy()
      expect(trackers.getByRole('button', { name: 'Connect another' })).toBeTruthy()
      expect(trackers.queryByText('Drafts go here')).toBeNull()
    })

    it('learned and bound to the same team, lists it once', async () => {
      windowAt('/projects/p1', withBoard([taskFrom('FNT-12', 'conn_fnt')], fnt, binding))
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('FNT issues · Linear')).toBeTruthy()
      expect(trackers.getAllByText(/issues · Linear/)).toHaveLength(1)
      expect(trackers.queryByText('Drafts go here')).toBeNull()
      expect(trackers.queryByText(/^None yet/)).toBeNull()
    })

    it('learned on another team of the bound workspace, lists both, the bound first, and says drafts go to the bound one', async () => {
      windowAt('/projects/p1', withBoard([taskFrom('KES-12', 'conn_fnt')], fnt, binding))
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('KES issues · Linear')).toBeTruthy()
      expect(within(trackers.getByText('Linear issues').closest('li')!).getByText('Drafts go here')).toBeTruthy()
      expect(trackers.getAllByText('Drafts go here')).toHaveLength(1)
    })

    it('bound to a workspace that needs signing in, keeps that sign-in prompt where another workspace has an issue with no connection', async () => {
      const other = { ...linear('ready', 'conn_other', 'sam'), workspace: { key: 'other', name: 'other' } }
      windowAt('/projects/p1', {
        ...withBoard([taskFrom('KES-12')], signedOut, binding),
        listConnections: vi.fn(async () => ({
          ...connectionList,
          connections: [githubConnection, signedOut, other],
        })),
      })
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('Signed out as mate')).toBeTruthy()
      expect(trackers.getByRole('button', { name: 'Sign in again' })).toBeTruthy()
      expect(trackers.getByText('KES issues · Linear')).toBeTruthy()
    })

    it('learned on one workspace and bound to another, lists both and says where drafts do not go', async () => {
      const althar = { ...linear('ready', 'conn_althar', 'mate'), workspace: { key: 'althar', name: 'althar' } }
      windowAt('/projects/p1', {
        ...withBoard([taskFrom('KES-12', 'conn_althar')], fnt, binding),
        listConnections: vi.fn(async () => ({ ...connectionList, connections: [githubConnection, fnt, althar] })),
      })
      await openSettings('Code and issues')
      const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
      expect(await trackers.findByText('KES issues · Linear')).toBeTruthy()
      expect(within(trackers.getByText('Linear issues').closest('li')!).getByText('Drafts go here')).toBeTruthy()
      expect(trackers.getAllByText('Drafts go here')).toHaveLength(1)
    })
  })

  it('says none has been named yet, offers to connect one, and leads to Althar’s own connections', async () => {
    const { router } = windowAt('/projects/p1')
    await openSettings('Code and issues')
    const trackers = within(screen.getByRole('region', { name: 'Trackers' }))
    expect(trackers.getByText('None yet: Linear, Jira, GitHub, Trello or ClickUp')).toBeTruthy()
    await userEvent.click(trackers.getByRole('button', { name: 'Connect a tracker' }))
    expect(await screen.findByRole('dialog')).toBeTruthy()
    await userEvent.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    await userEvent.click(trackers.getByRole('button', { name: 'Connections' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/settings/code-hosts'))
  })
})

describe('what a project runs, in its settings', () => {
  const running = { getCoordinator: vi.fn(async () => coordinatorSnapshot({ runnables })) }

  it('lists what it runs in its order, the default first, and puts them in another order in place', async () => {
    const { client } = windowAt('/projects/p1', running)
    await openSettings('Running')
    const list = within(await screen.findByRole('list', { name: 'What Run starts' }))
    expect(list.getAllByRole('listitem').map((one) => one.textContent)).toEqual([
      expect.stringMatching(/^bun run dev.*Run/),
      expect.stringMatching(/^Storybook/),
    ])
    await userEvent.click(list.getByRole('button', { name: 'Make Storybook what Run starts' }))
    await waitFor(() => expect(client.orderRunnables).toHaveBeenCalledWith({ projectId: 'p1', ids: ['rnbl_storybook', 'rnbl_dev'] }))
    // At once, before the runtime answers.
    expect(list.getAllByRole('listitem')[0]?.textContent).toMatch(/^Storybook/)
  })

  it('adds and changes one in the dialogs Run has, and comes back to the page', async () => {
    windowAt('/projects/p1', running)
    await openSettings('Running')
    const list = within(await screen.findByRole('list', { name: 'What Run starts' }))
    await userEvent.click(screen.getByRole('button', { name: 'Add' }))
    const add = await screen.findByRole('dialog', { name: 'Add something to run' })
    await userEvent.click(within(add).getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    await userEvent.click(list.getByRole('button', { name: 'Change Storybook' }))
    const edit = await screen.findByRole('dialog', { name: 'Edit Storybook' })
    await userEvent.click(within(edit).getByRole('button', { name: 'Cancel' }))
    // Not to Run's list: the list is on the page.
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(screen.getByRole('list', { name: 'What Run starts' })).toBeTruthy()
  })

  it('says where its tasks’ work goes', async () => {
    windowAt('/projects/p1', running)
    await openSettings('Running')
    const where = within(screen.getByRole('region', { name: 'Where its work goes' }))
    expect(where.getByText('~/Althar/kestrel')).toBeTruthy()
    // How a task ends and how its branches are named are the Tasks', not Running's.
    expect(where.queryByText(/pull request/)).toBeNull()
    expect(screen.queryByText('Branch names')).toBeNull()
  })
})

/** The settings' view model on its own, with the window's services. */
const settingsOf = (client: Parameters<typeof servicesFor>[0]) => {
  const services = servicesFor(client)
  return renderHook(() => useProjectSettings('p1', vi.fn()), {
    wrapper: ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>,
  })
}

describe('a project’s name and colour, as they are kept', () => {
  it('shows the last choice until its own change is done, whatever was chosen before it', async () => {
    const waiting: Array<() => void> = []
    const { client } = fakeClient({ setProjectInk: vi.fn(() => new Promise<void>((resolve) => waiting.push(resolve))) })
    const { result } = settingsOf(client)
    await waitFor(() => expect(result.current.ink).toBe('teal'))
    act(() => {
      result.current.setInk('rose')
      result.current.setInk('slate')
      result.current.setInk('rose')
    })
    expect(result.current.ink).toBe('rose')
    // One after another: the first rose done, then slate, the last rose still shows.
    await waitFor(() => expect(waiting).toHaveLength(1))
    act(() => waiting[0]?.())
    await waitFor(() => expect(waiting).toHaveLength(2))
    expect(result.current.ink).toBe('rose')
    act(() => waiting[1]?.())
    await waitFor(() => expect(waiting).toHaveLength(3))
    expect(result.current.ink).toBe('rose')
    expect(client.setProjectInk).toHaveBeenNthCalledWith(3, { projectId: 'p1', ink: 'rose' })
    // Done, it is the runtime's to say.
    act(() => waiting[2]?.())
    await waitFor(() => expect(result.current.ink).toBe('teal'))
  })

  it('says why a change didn’t hold until a later one does', async () => {
    let calls = 0
    const { client } = fakeClient({
      setProjectInk: vi.fn(async () => {
        calls += 1
        if (calls === 1) throw new ApiError({ reason: 'NotFound', message: "That project isn't there any more." })
      }),
    })
    const { result } = settingsOf(client)
    await waitFor(() => expect(result.current.ink).toBe('teal'))
    act(() => result.current.setInk('rose'))
    await waitFor(() => expect(result.current.failed).toBe("That project isn't there any more."))
    expect(result.current.ink).toBe('teal')
    // Another made while the first was failing: once it holds, nothing is said of the first.
    act(() => {
      result.current.setInk('rose')
      result.current.setInk('slate')
    })
    await waitFor(() => expect(client.setProjectInk).toHaveBeenCalledTimes(3))
    await waitFor(() => expect(result.current.failed).toBeNull())
  })
})

/** GitLab offered too, which glab is signed in to here, with nothing of the projects' on it. */
const gitlabToo: Parameters<typeof fakeClient>[0] = {
  listConnections: vi.fn(async () => ({
    ...connectionList,
    products: [
      ...connectionList.products,
      {
        product: 'gitlab' as const,
        service: 'gitlab' as const,
        name: 'GitLab',
        host: true,
        tracker: true,
        hostedUrl: 'https://gitlab.com',
        selfHosted: true,
        browserSignIn: false,
        tokenNeeds: null,
        tokenPrefixes: ['glpat-'],
        tokenHelpForKey: null,
        keyChecks: [],
      },
    ],
  })),
  getConnectGuide: vi.fn(async ({ service }: { service: Service }) => ({
    service,
    places: [],
    clis: [{ product: 'gitlab' as const, webUrl: 'https://gitlab.com', tool: 'glab' as const, account: 'you', scopes: ['api'] }],
    email: null,
    tokenPages: [],
  })),
}

/** Its repositories, in Code and issues: where they are, which takes a folder dropped on it. */
const openRepositories = async () => {
  await openSettings('Code and issues')
  const region = await screen.findByRole('region', { name: 'Repositories' })
  return { region, here: within(await within(region).findByRole('list', { name: 'On this Mac' })) }
}

/** Folders dropped on the repositories. */
const dropOn = (region: HTMLElement, ...files: ReadonlyArray<File>) => {
  const dataTransfer = { types: ['Files'], files }
  fireEvent.dragEnter(region, { dataTransfer })
  fireEvent.drop(region, { dataTransfer })
}

describe('a project’s repositories, in its settings', () => {
  it('shows where each one is on this Mac fanning into the host its work goes to, and keeps each change on its page at once', async () => {
    const { client } = windowAt('/projects/p1')
    const { here } = await openRepositories()
    expect(here.getByText('~/code/kestrel-api')).toBeTruthy()
    // On GitHub as you; GitLab not connected; each card says where its work goes, as its wire draws it.
    expect(within(screen.getByRole('region', { name: 'GitHub' })).getByText('Connected as you')).toBeTruthy()
    expect(within(screen.getByRole('region', { name: 'GitLab' })).getByText('Not connected')).toBeTruthy()
    expect(screen.getByText('It pushes to you/kestrel-web on GitHub, and its pull requests open on you/kestrel-web.')).toBeTruthy()
    // A code host never connected is the person's choice: Settings has no dot for it.
    expect((await views()).getByRole('radio', { name: 'Settings' })).toBeTruthy()

    // Its own page, in place of the section's: no role to pick, as what a repository is to the project isn't asked here.
    await userEvent.click(here.getByRole('button', { name: /^kestrel-web/ }))
    expect(await screen.findByRole('heading', { name: 'kestrel-web' })).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'Repositories' })).toBeNull()
    expect(screen.queryByRole('combobox', { name: /^Role of/ })).toBeNull()
    await userEvent.click(screen.getByRole('combobox', { name: 'Where kestrel-web’s pull requests open' }))
    await userEvent.click(await screen.findByRole('option', { name: 'kestrel/web' }))
    await waitFor(() =>
      expect(client.setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'repo_web', changeTarget: 'upstream' }),
    )

    await userEvent.click(screen.getByRole('button', { name: 'Leave kestrel-web out of the project' }))
    await waitFor(() => expect(client.leaveOutRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'repo_web' }))
    expect(await screen.findByRole('region', { name: 'Repositories' })).toBeTruthy()
  })

  it('shows a folder being added while it is read, and adds a dropped one too', async () => {
    let added = (): void => undefined
    const host = fakeHost({ pickFolder: vi.fn(async () => 'grant_docs') })
    const { client } = windowAt(
      '/projects/p1',
      {
        readFolder: vi.fn(async () => ({
          kind: 'repository' as const,
          name: 'kestrel-docs',
          repositories: [{ path: '/Users/me/code/kestrel-docs', folder: null, name: 'kestrel-docs', branch: 'main', remote: null }],
          project: null,
        })),
        addRepositories: vi.fn(() => new Promise<void>((resolve) => (added = resolve))),
      },
      host,
    )
    const { region } = await openRepositories()
    await userEvent.click(screen.getByRole('button', { name: 'Add a folder' }))
    expect(host.pickFolder).toHaveBeenCalledWith('project')
    expect(await screen.findByText('Reading…')).toBeTruthy()
    expect(screen.getByText('~/code/kestrel-docs')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Add a folder' }).getAttribute('aria-busy')).toBe('true')
    await waitFor(() => expect(client.addRepositories).toHaveBeenCalledWith({ projectId: 'p1', grant: 'grant_docs' }))
    added()
    await waitFor(() => expect(screen.queryByText('Reading…')).toBeNull())

    // Dropped on them, each folder is granted and added the same way.
    const folder = new File([], 'kestrel-docs')
    dropOn(region, folder)
    await waitFor(() => expect(host.grantDropped).toHaveBeenCalledWith(folder))
    await waitFor(() => expect(client.addRepositories).toHaveBeenLastCalledWith({ projectId: 'p1', grant: 'grant_dropped' }))
    added()
  })

  it('opens a repository on its host, and walks in to one that isn’t connected, over the page', async () => {
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    const { client } = windowAt('/projects/p1', gitlabToo)
    const { here } = await openRepositories()
    await userEvent.click(here.getByRole('button', { name: /^kestrel-api/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Open on GitHub' }))
    expect(opened).toHaveBeenCalledWith('https://github.com/kestrel/api', '_blank')
    opened.mockRestore()
    await userEvent.click(sheet('Code and issues').getByRole('button', { name: 'Code and issues' }))

    // GitLab's own walk, at its ways: glab's sign-in, or a token.
    const connect = screen.getByRole('button', { name: 'Connect GitLab' })
    await userEvent.click(connect)
    const dialog = within(await screen.findByRole('dialog', { name: 'GitLab' }))
    expect(client.getConnectGuide).toHaveBeenCalledWith({ service: 'gitlab' })
    const ways = await dialog.findByRole('group', { name: 'Ways to connect GitLab' })
    expect(within(ways).getByRole('button', { name: /Use glab’s sign-in/ })).toBeTruthy()
    // A step in and back, then Escape at its ways closes it.
    await userEvent.click(within(ways).getByRole('button', { name: /Make a token/ }))
    expect(dialog.getByRole('heading', { name: 'Make a token on gitlab.com' })).toBeTruthy()
    await userEvent.keyboard('{Escape}')
    expect(await dialog.findByRole('group', { name: 'Ways to connect GitLab' })).toBeTruthy()
    await userEvent.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    // Focus comes back to where it was.
    await waitFor(() => expect(document.activeElement).toBe(connect))
  })

  it('adds folders dropped while one is being added after it, and stays busy until the last', async () => {
    const pending: Array<() => void> = []
    const grantDropped = vi.fn(async (file: File) => file.name)
    const { client } = windowAt(
      '/projects/p1',
      {
        readFolder: vi.fn(async ({ grant }: { grant: string }) => ({
          kind: 'repository' as const,
          name: grant,
          repositories: [{ path: `/Users/me/code/${grant}`, folder: null, name: grant, branch: 'main', remote: null }],
          project: null,
        })),
        addRepositories: vi.fn(() => new Promise<void>((resolve) => pending.push(resolve))),
      },
      fakeHost({ grantDropped }),
    )
    const { region } = await openRepositories()
    dropOn(region, new File([], 'kestrel-docs'))
    expect(await screen.findByText('~/code/kestrel-docs')).toBeTruthy()
    dropOn(region, new File([], 'kestrel-sdk'))
    await waitFor(() => expect(grantDropped).toHaveBeenCalledTimes(2))
    // The second waits for the first.
    expect(client.addRepositories).toHaveBeenCalledOnce()
    pending[0]?.()
    expect(await screen.findByText('~/code/kestrel-sdk')).toBeTruthy()
    await waitFor(() => expect(screen.queryByText('~/code/kestrel-docs')).toBeNull())
    expect(screen.getByRole('button', { name: 'Add a folder' }).getAttribute('aria-busy')).toBe('true')
    await waitFor(() => expect(client.addRepositories).toHaveBeenLastCalledWith({ projectId: 'p1', grant: 'kestrel-sdk' }))
    pending[1]?.()
    await waitFor(() => expect(screen.queryByText('Reading…')).toBeNull())
    expect(screen.getByRole('button', { name: 'Add a folder' }).getAttribute('aria-busy')).toBeNull()
  })

  it('reads them again when a code host is connected, as the window hears it', async () => {
    const { client, emit } = windowAt('/projects/p1')
    await openRepositories()
    const before = vi.mocked(client.getRepositories).mock.calls.length
    emit(changed('connection', 'c1', null, null))
    await waitFor(() => expect(vi.mocked(client.getRepositories).mock.calls.length).toBeGreaterThan(before))
  })

  it('says what went wrong, and puts a change the runtime refused back', async () => {
    // The first thing dropped isn't a folder here; the next is Downloads, with no repository in it.
    const grantDropped = vi
      .fn<(file: File) => Promise<string | null>>()
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce('grant_downloads')
    const { client } = windowAt(
      '/projects/p1',
      {
        getRepositories: vi.fn(async () => repositories.slice(0, 1)),
        readFolder: vi.fn(async () => {
          throw new ApiError({ reason: 'NotARepository', message: 'There’s no git repository in Downloads.' })
        }),
      },
      fakeHost({ pickFolder: vi.fn(async () => null), grantDropped }),
    )
    const { here } = await openRepositories()
    // The last one has no way to be left out: its page only opens it on GitHub.
    await userEvent.click(here.getByRole('button', { name: /^kestrel-api/ }))
    expect(await screen.findByRole('button', { name: 'Open on GitHub' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Leave/ })).toBeNull()
    await userEvent.click(sheet('Code and issues').getByRole('button', { name: 'Code and issues' }))
    const region = await screen.findByRole('region', { name: 'Repositories' })
    // Cancelling the picker adds nothing.
    await userEvent.click(screen.getByRole('button', { name: 'Add a folder' }))
    expect(client.addRepositories).not.toHaveBeenCalled()
    // Something dropped that isn't a folder here says so; a folder with no repository, too.
    dropOn(region, new File([], 'notes.txt'))
    expect(await screen.findByText('notes.txt isn’t a folder on this Mac.')).toBeTruthy()
    dropOn(region, new File([], 'notes.txt'))
    expect(await screen.findByText('There’s no git repository in Downloads.')).toBeTruthy()
    expect(client.addRepositories).not.toHaveBeenCalled()
  })

  it('says so when they can’t be read', async () => {
    windowAt('/projects/p1', {
      getRepositories: vi.fn(async () => {
        throw new ApiError({ reason: 'NotFound', message: "That project isn't there any more." })
      }),
    })
    await openSettings('Code and issues')
    expect(await sheet('Code and issues').findByRole('alert')).toHaveProperty('textContent', "That project isn't there any more.")
  })
})

it('keeps the project web switch, default on, with the privacy trade-off visible', async () => {
  const { client } = windowAt('/projects/p1?room=settings&section=rules')
  const toggle = await screen.findByRole('switch', { name: 'Reach the web' })
  expect(toggle.getAttribute('aria-checked')).toBe('true')
  expect(descriptionOf(toggle)).toContain('Pages could steer a lead into sending private code in a URL')
  await userEvent.click(toggle)
  await waitFor(() => expect(client.setProjectRules).toHaveBeenCalledWith({ projectId: 'p1', leadsReachWeb: false }))
})
