import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useRouterState,
} from '@tanstack/react-router'
import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type AppLink, type ConnectionInfo, type LinkHunt, SOCKET_CALLS, taskLinkOf } from '@althar/contracts'

import { TabsFrame } from '../../../../src/renderer/features/tabs/TabsFrame'
import { fakeClient, fakeHost, project, remoteConnection, task } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A link that opens a task (althar://task), as main hands it to the window: the task is read from the home the window is on and
 * its thread opens, as a notification's does; a home that hasn't it is passed on to the next, through main; and where none has it,
 * the window says why, with the project's board where the project is here. Nothing is sent.
 */

const TASK = `task_${'a1'.repeat(16)}`
const PROJECT = `proj_${'0f'.repeat(16)}`
const link: AppLink = { kind: 'task', task: TASK, project: PROJECT }

function Where() {
  const location = useRouterState({ select: (state) => state.location })
  return <p data-testid="where">{location.pathname}</p>
}
const rootRoute = createRootRoute({
  component: () => (
    <TabsFrame>
      <Outlet />
    </TabsFrame>
  ),
})
const routes = ['/', '/projects/$projectId', '/threads/$threadId'].map((path) =>
  createRoute({ getParentRoute: () => rootRoute, path, component: Where }),
)

/** The window at home, a link to come as main would hand it, and what its home says of the task. */
const windowWith = (getTask: () => Promise<typeof task>, found: ReadonlyArray<string> = [PROJECT], connection?: ConnectionInfo) => {
  // Whether main still has the look as the one it is making, as it answers a window that found the task.
  let current = true
  let hand: (link: AppLink, hunt?: LinkHunt) => void = () => undefined
  const linkMissed = vi.fn()
  const linkFound = vi.fn(async (_hunt: number) => current)
  const host = fakeHost({
    onLink: vi.fn((listener: (link: AppLink, hunt?: LinkHunt) => void) => {
      hand = listener
      return () => undefined
    }),
    linkMissed,
    linkFound,
  })
  const { client } = fakeClient({
    listProjects: vi.fn(async () => ({ cursor: 3, projects: [{ ...project, id: PROJECT }] })),
    findProjects: vi.fn(async () => found),
    getTask: vi.fn(getTask),
    ...(connection === undefined ? {} : { connection }),
  })
  const router = createRouter({ routeTree: rootRoute.addChildren(routes), history: createMemoryHistory({ initialEntries: ['/'] }) })
  withServices(<RouterProvider router={router} />, client, host)
  return { client, linkMissed, linkFound, link: (one: AppLink, hunt?: LinkHunt) => hand(one, hunt), supersede: () => (current = false) }
}

const where = () => screen.getByTestId('where').textContent
const notFound = () =>
  new ApiError({ reason: 'NotFound', message: 'That task isn’t there any more.', code: { _tag: 'NotFound', what: 'task' } })

describe('a link that opens a task', () => {
  it('opens the task’s thread, changing and sending nothing', async () => {
    const { client, link: hand } = windowWith(async () => ({ ...task, id: TASK, threadId: 'th_task' }))
    await screen.findByTestId('where')
    hand(link)
    await waitFor(() => expect(where()).toBe('/threads/th_task'))
    expect(client.getTask).toHaveBeenCalledWith({ taskId: TASK })
    expect(client.send).not.toHaveBeenCalled()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('opens it once main says its look is the one being made, which brings the window forward', async () => {
    const { linkFound, link: hand } = windowWith(async () => ({ ...task, id: TASK, threadId: 'th_task' }))
    await screen.findByTestId('where')
    hand(link, { hunt: 1, tried: ['local'], nowhere: false, unreached: false, unsearched: false })
    await waitFor(() => expect(where()).toBe('/threads/th_task'))
    expect(linkFound).toHaveBeenCalledWith(1)
  })

  it('opens nothing where a newer link has taken the look over by the time a slow home answers', async () => {
    const { linkFound, link: hand, supersede } = windowWith(async () => ({ ...task, id: TASK, threadId: 'th_task' }))
    await screen.findByTestId('where')
    supersede()
    hand(link, { hunt: 1, tried: ['local'], nowhere: false, unreached: false, unsearched: false })
    await waitFor(() => expect(linkFound).toHaveBeenCalledWith(1))
    await Promise.resolve()
    expect(where()).toBe('/')
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('is passed on to the next home where this one hasn’t the task, saying nothing yet', async () => {
    const { linkMissed, link: hand } = windowWith(async () => Promise.reject(notFound()))
    await screen.findByTestId('where')
    hand(link, { hunt: 1, tried: ['local'], nowhere: false, unreached: false, unsearched: false })
    await waitFor(() => expect(linkMissed).toHaveBeenCalledWith(1, TASK, PROJECT, ['local'], false, false))
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(where()).toBe('/')
  })

  it('passes it on too where a home couldn’t say, keeping that a home couldn’t', async () => {
    const answers = [
      () => Promise.reject(new ApiError({ reason: 'Starting', message: 'Althar is starting again.' })),
      () => Promise.reject(notFound()),
    ]
    const { linkMissed, linkFound, link: hand } = windowWith(() => answers.shift()!())
    await screen.findByTestId('where')
    hand(link, { hunt: 1, tried: ['local'], nowhere: false, unreached: false, unsearched: false })
    await waitFor(() => expect(linkMissed).toHaveBeenCalledWith(1, TASK, PROJECT, ['local'], true, false))
    // A later home that only hasn’t the task passes on what the hunt kept: one before it couldn’t.
    hand(link, { hunt: 1, tried: ['local', 'home_a'], nowhere: false, unreached: true, unsearched: false })
    await waitFor(() => expect(linkMissed).toHaveBeenLastCalledWith(1, TASK, PROJECT, ['local', 'home_a'], true, false))
    expect(linkFound).not.toHaveBeenCalled()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('says it isn’t in Althar where no home has it, with the project’s board where the project is here', async () => {
    const { client, link: hand } = windowWith(async () => Promise.reject(notFound()))
    await screen.findByTestId('where')
    hand(link, { hunt: 1, tried: ['local', 'home_a'], nowhere: true, unreached: false, unsearched: false })
    const dialog = await screen.findByRole('dialog', { name: 'This task isn’t in Althar' })
    expect(client.getTask).not.toHaveBeenCalled()
    await userEvent.click(await within(dialog).findByRole('button', { name: 'Open the board' }))
    await waitFor(() => expect(where()).toBe(`/projects/${PROJECT}`))
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('says it with no board where the project isn’t here either', async () => {
    const { link: hand } = windowWith(async () => Promise.reject(notFound()), [])
    await screen.findByTestId('where')
    hand(link, { hunt: 1, tried: ['local'], nowhere: true, unreached: false, unsearched: false })
    const dialog = await screen.findByRole('dialog', { name: 'This task isn’t in Althar' })
    expect(within(dialog).queryByRole('button', { name: 'Open the board' })).toBeNull()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Close' }))
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('says a home couldn’t be looked on where none has the task, and looks again as Try again asks', async () => {
    const answers = [async () => ({ ...task, threadId: 'th_task' })]
    const { linkMissed, link: hand } = windowWith(() => answers.shift()!())
    await screen.findByTestId('where')
    hand(link, { hunt: 1, tried: ['local', 'home_a'], nowhere: true, unreached: true, unsearched: false })
    const dialog = await screen.findByRole('dialog', { name: 'This task isn’t in Althar' })
    expect(dialog.textContent).toContain('couldn’t look on every computer')
    await userEvent.click(within(dialog).getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(where()).toBe('/threads/th_task'))
    expect(linkMissed).not.toHaveBeenCalled()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('passes it on, keeping that the home couldn’t look it up, where its release has no such call', async () => {
    const calls = SOCKET_CALLS.filter((call) => call !== 'GetTask')
    const { client, linkMissed, link: hand } = windowWith(async () => task, [PROJECT], remoteConnection(calls, ['GetTask']))
    await screen.findByTestId('where')
    hand(link, { hunt: 1, tried: ['local'], nowhere: false, unreached: false, unsearched: false })
    await waitFor(() => expect(linkMissed).toHaveBeenCalledWith(1, TASK, PROJECT, ['local'], false, true))
    expect(client.getTask).not.toHaveBeenCalled()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('says a home that can’t look a task up may have it, where none has it, and offers no Try again', async () => {
    const { link: hand } = windowWith(async () => task)
    await screen.findByTestId('where')
    hand(link, { hunt: 1, tried: ['local'], nowhere: true, unreached: false, unsearched: true })
    const dialog = await screen.findByRole('dialog', { name: 'This task isn’t in Althar' })
    expect(dialog.textContent).toContain('older version')
    expect(within(dialog).queryByRole('button', { name: 'Try again' })).toBeNull()
  })

  it('says why, where main couldn’t read it', async () => {
    const { client, link: hand } = windowWith(async () => task)
    await screen.findByTestId('where')
    hand({ kind: 'task-refused', why: 'unreadable' })
    expect((await screen.findByRole('dialog', { name: 'This link can’t be opened' })).textContent).toContain(
      'holds its task and its project',
    )
    expect(client.getTask).not.toHaveBeenCalled()
    expect(taskLinkOf(TASK, PROJECT)).toContain('althar://task')
  })
})
