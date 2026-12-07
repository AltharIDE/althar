import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useParams,
  useRouterState,
} from '@tanstack/react-router'
import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { DraftLink, ProjectSummary } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import { TabsFrame } from '../../../../src/renderer/features/tabs/TabsFrame'
import {
  draftKey,
  draftOf,
  forgetDrafts,
  setDraftText,
  takeDraftFocus,
  wantsDraftFocus,
} from '../../../../src/renderer/shared/composer/drafts'
import { useCoordinatorWanted } from '../../../../src/renderer/shared/composer/openCoordinator'
import { fakeClient, fakeHost, project } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A link that opens Althar on a project with a task drafted (althar://new),
 * as main hands it to the window: its words go under what the project's
 * composer holds, never over it, the project opens on its conversation with
 * the composer taking the focus, and nothing is sent. A link Althar can't
 * follow as it is says why over the window, in plain words.
 */

const halyard: ProjectSummary = { ...project, id: 'p2', name: 'halyard', slug: 'halyard', running: 0, working: 0, yours: 0 }

function Where() {
  const location = useRouterState({ select: (state) => state.location })
  const room = (location.search as { room?: string }).room
  return <p data-testid="where">{room === undefined ? location.pathname : `${location.pathname} ${room}`}</p>
}
/** What a project's view takes of an ask for its coordinator's conversation, over any aside open there. */
const coordinatorShown = vi.fn<(projectId: string) => void>()
function Project() {
  const { projectId } = useParams({ strict: false })
  useCoordinatorWanted(projectId ?? null, () => coordinatorShown(projectId ?? ''))
  return <Where />
}
const rootRoute = createRootRoute({
  component: () => (
    <TabsFrame>
      <Outlet />
    </TabsFrame>
  ),
})
const routes = ['/', '/projects/$projectId', '/new', '/threads/$threadId'].map((path) =>
  createRoute({ getParentRoute: () => rootRoute, path, component: path === '/projects/$projectId' ? Project : Where }),
)

/** The window at home, a link to come as main would hand it, and what the home finds for one. */
const windowWith = (findProjects: (named: string) => Promise<ReadonlyArray<string>>) => {
  let hand: (link: DraftLink) => void = () => undefined
  const host = fakeHost({
    onDraftLink: vi.fn((listener: (link: DraftLink) => void) => {
      hand = listener
      return () => undefined
    }),
  })
  const { client } = fakeClient({
    listProjects: vi.fn(async () => ({ cursor: 3, projects: [project, halyard] })),
    findProjects: vi.fn(({ named }: { named: string }) => findProjects(named)),
  })
  const router = createRouter({ routeTree: rootRoute.addChildren(routes), history: createMemoryHistory({ initialEntries: ['/'] }) })
  withServices(<RouterProvider router={router} />, client, host)
  return { client, link: (link: DraftLink) => hand(link) }
}

const where = () => screen.getByTestId('where').textContent
const drafted = (projectId: string) => draftOf(draftKey.coordinator(projectId)).text

beforeEach(() => {
  window.localStorage.clear()
  forgetDrafts()
  coordinatorShown.mockClear()
})

describe('a link that drafts a task', () => {
  it('puts its words under what the project’s composer holds, and opens it there, sending nothing', async () => {
    const { client, link } = windowWith(async (named) => (named === 'acme/kestrel' || named === 'p1' ? ['p1'] : []))
    await screen.findByTestId('where')
    setDraftText(draftKey.coordinator('p1'), 'Half a thought I was writing')
    link({ kind: 'draft', project: 'acme/kestrel', text: 'Fix the flaky checkout test' })
    await waitFor(() => expect(where()).toBe(`/projects/p1 ${Room.Talk}`))
    expect(drafted('p1')).toBe('Half a thought I was writing\n\nFix the flaky checkout test')
    expect(wantsDraftFocus(draftKey.coordinator('p1'))).toBe(true)
    // Its coordinator's conversation, over any aside open there, where the composer it drafted in is.
    await waitFor(() => expect(coordinatorShown).toHaveBeenCalledWith('p1'))
    expect(client.findProjects).toHaveBeenCalledWith({ named: 'acme/kestrel' })
    expect(client.send).not.toHaveBeenCalled()

    // Another link to it goes under both; one with no words only opens it.
    link({ kind: 'draft', project: 'acme/kestrel', text: 'And the one after' })
    await waitFor(() => expect(drafted('p1')).toBe('Half a thought I was writing\n\nFix the flaky checkout test\n\nAnd the one after'))
    takeDraftFocus(draftKey.coordinator('p1'))
    link({ kind: 'draft', project: 'p1', text: '' })
    await waitFor(() => expect(wantsDraftFocus(draftKey.coordinator('p1'))).toBe(true))
    expect(drafted('p1')).toBe('Half a thought I was writing\n\nFix the flaky checkout test\n\nAnd the one after')
  })

  it('drafts its words once, where the same link is opened again', async () => {
    const { link } = windowWith(async () => ['p1'])
    await screen.findByTestId('where')
    setDraftText(draftKey.coordinator('p1'), 'Mine')
    link({ kind: 'draft', project: 'acme/kestrel', text: 'Fix it' })
    await waitFor(() => expect(drafted('p1')).toBe('Mine\n\nFix it'))
    takeDraftFocus(draftKey.coordinator('p1'))
    link({ kind: 'draft', project: 'acme/kestrel', text: 'Fix it' })
    await waitFor(() => expect(wantsDraftFocus(draftKey.coordinator('p1'))).toBe(true))
    expect(drafted('p1')).toBe('Mine\n\nFix it')
    // Words that only end the same, or a draft that is the link's alone, are no different.
    link({ kind: 'draft', project: 'acme/kestrel', text: 'it' })
    await waitFor(() => expect(drafted('p1')).toBe('Mine\n\nFix it\n\nit'))
    setDraftText(draftKey.coordinator('p1'), 'Fix it')
    link({ kind: 'draft', project: 'acme/kestrel', text: 'Fix it' })
    await waitFor(() => expect(coordinatorShown).toHaveBeenCalledTimes(4))
    expect(drafted('p1')).toBe('Fix it')
  })

  it('is the composer’s whole draft where it held nothing', async () => {
    const { link } = windowWith(async () => ['p2'])
    await screen.findByTestId('where')
    setDraftText(draftKey.coordinator('p2'), '  \n')
    link({ kind: 'draft', project: 'acme/halyard', text: 'Write the release notes' })
    await waitFor(() => expect(where()).toBe(`/projects/p2 ${Room.Talk}`))
    expect(drafted('p2')).toBe('Write the release notes')
  })

  it('drafts each of two links that come at once, whichever is found first', async () => {
    const found: Record<string, (ids: ReadonlyArray<string>) => void> = {}
    const { link } = windowWith((named) => new Promise((resolve) => void (found[named] = resolve)))
    await screen.findByTestId('where')
    link({ kind: 'draft', project: 'acme/kestrel', text: 'The first' })
    link({ kind: 'draft', project: 'acme/halyard', text: 'The second' })
    await waitFor(() => expect(Object.keys(found)).toEqual(['acme/kestrel', 'acme/halyard']))
    found['acme/halyard']?.(['p2'])
    await waitFor(() => expect(drafted('p2')).toBe('The second'))
    found['acme/kestrel']?.(['p1'])
    await waitFor(() => expect(drafted('p1')).toBe('The first'))
  })

  it('says so for a project Althar hasn’t, and offers to add it, drafting nothing', async () => {
    const { link } = windowWith(async () => [])
    await screen.findByTestId('where')
    link({ kind: 'draft', project: 'meridian/checkout', text: 'Fix it' })
    const dialog = await screen.findByRole('dialog', { name: 'This project isn’t in Althar' })
    expect(dialog.textContent).toContain('Add meridian/checkout as a project, then open the link again.')
    await userEvent.click(within(dialog).getByRole('button', { name: 'New project' }))
    await waitFor(() => expect(where()).toBe('/new'))
    expect(screen.queryByRole('dialog', { name: 'This project isn’t in Althar' })).toBeNull()
    expect(drafted('p1')).toBe('')
    expect(drafted('p2')).toBe('')
  })

  it('asks which project, where the repository it names is in several', async () => {
    const { link } = windowWith(async () => ['p2', 'p1'])
    await screen.findByTestId('where')
    setDraftText(draftKey.coordinator('p2'), 'Mine')
    link({ kind: 'draft', project: 'acme/api', text: 'Bump the API' })
    const dialog = await screen.findByRole('dialog', { name: 'Which project is it for?' })
    expect(
      within(dialog)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['halyard', 'kestrel'])
    expect(where()).toBe('/')
    await userEvent.click(within(dialog).getByRole('button', { name: 'halyard' }))
    await waitFor(() => expect(where()).toBe(`/projects/p2 ${Room.Talk}`))
    expect(drafted('p2')).toBe('Mine\n\nBump the API')
    expect(drafted('p1')).toBe('')
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('says why, where main couldn’t read it', async () => {
    const { client, link } = windowWith(async () => ['p1'])
    await screen.findByTestId('where')
    link({ kind: 'refused', why: 'no-project' })
    expect((await screen.findByRole('dialog', { name: 'This link can’t be opened' })).textContent).toContain(
      'It doesn’t say which project the task is for.',
    )
    await userEvent.click(screen.getByRole('button', { name: 'Close' }))
    expect(screen.queryByRole('dialog')).toBeNull()
    link({ kind: 'refused', why: 'too-long' })
    expect((await screen.findByRole('dialog', { name: 'This link can’t be opened' })).textContent).toContain(
      'a task may be at most 8,000 characters.',
    )
    await userEvent.click(screen.getByRole('button', { name: 'Close' }))
    link({ kind: 'refused', why: 'command' })
    expect((await screen.findByRole('dialog', { name: 'This link can’t be opened' })).textContent).toContain(
      'Its task starts with a command',
    )
    expect(client.findProjects).not.toHaveBeenCalled()
    expect(where()).toBe('/')
    expect(drafted('p1')).toBe('')
  })

  it('looks again, where Althar couldn’t look for its project, saying so until it finds it', async () => {
    const answers: Array<{ resolve: (ids: ReadonlyArray<string>) => void; reject: (error: Error) => void }> = []
    const { link } = windowWith(() => new Promise((resolve, reject) => void answers.push({ resolve, reject })))
    await screen.findByTestId('where')
    link({ kind: 'draft', project: 'acme/kestrel', text: 'Fix it' })
    await waitFor(() => expect(answers).toHaveLength(1))
    answers[0]?.reject(new Error('The runtime stopped'))
    const dialog = await screen.findByRole('dialog', { name: 'This link can’t be opened' })
    expect(dialog.textContent).toContain("Althar's runtime didn't answer.")
    await userEvent.click(within(dialog).getByRole('button', { name: 'Try again' }))
    // Still up while it looks, Try again saying so.
    expect(within(dialog).getByRole('button', { name: 'Try again' }).getAttribute('aria-busy')).toBe('true')
    await waitFor(() => expect(answers).toHaveLength(2))
    answers[1]?.reject(new Error('The runtime stopped'))
    await waitFor(() => expect(within(dialog).getByRole('button', { name: 'Try again' }).getAttribute('aria-busy')).toBeNull())
    await userEvent.click(within(dialog).getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(answers).toHaveLength(3))
    answers[2]?.resolve(['p1'])
    await waitFor(() => expect(where()).toBe(`/projects/p1 ${Room.Talk}`))
    expect(drafted('p1')).toBe('Fix it')
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('closes on the link it says, still saying a newer one’s, and finds nothing more for one closed as it looked', async () => {
    const answers: Record<string, Array<(ids: ReadonlyArray<string> | Error) => void>> = {}
    const { link } = windowWith(
      (named) =>
        new Promise((resolve, reject) => {
          answers[named] = [...(answers[named] ?? []), (ids) => (ids instanceof Error ? reject(ids) : resolve(ids))]
        }),
    )
    await screen.findByTestId('where')
    link({ kind: 'draft', project: 'acme/kestrel', text: 'The first' })
    await waitFor(() => expect(answers['acme/kestrel']).toHaveLength(1))
    answers['acme/kestrel']?.[0]?.(new Error('The runtime stopped'))
    const first = await screen.findByRole('dialog', { name: 'This link can’t be opened' })

    // Tried again, then closed as it looks: what it finds then is neither drafted nor said.
    await userEvent.click(within(first).getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(answers['acme/kestrel']).toHaveLength(2))
    await userEvent.click(within(first).getByRole('button', { name: 'Close' }))
    expect(screen.queryByRole('dialog')).toBeNull()

    // A newer link, still looked for as the person closes the first's dialog, is said once its answer comes.
    link({ kind: 'draft', project: 'meridian/checkout', text: 'The second' })
    await waitFor(() => expect(answers['meridian/checkout']).toHaveLength(1))
    answers['acme/kestrel']?.[1]?.(['p1'])
    answers['meridian/checkout']?.[0]?.([])
    expect(await screen.findByRole('dialog', { name: 'This project isn’t in Althar' })).toBeTruthy()
    expect(drafted('p1')).toBe('')
    expect(where()).toBe('/')
  })
})
