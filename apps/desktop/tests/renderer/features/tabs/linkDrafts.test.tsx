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
const rootRoute = createRootRoute({
  component: () => (
    <TabsFrame>
      <Outlet />
    </TabsFrame>
  ),
})
const routes = ['/', '/projects/$projectId', '/new', '/threads/$threadId'].map((path) =>
  createRoute({ getParentRoute: () => rootRoute, path, component: Where }),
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
    expect(dialog.textContent).toContain('meridian/checkout Add it as a project, then open the link again.')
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
      'Its task is longer than 8,000 characters.',
    )
    expect(client.findProjects).not.toHaveBeenCalled()
    expect(where()).toBe('/')
  })

  it('looks again, where Althar couldn’t look for its project', async () => {
    let answers = 0
    const { link } = windowWith(async () => {
      answers += 1
      if (answers === 1) throw new Error('The runtime stopped')
      return ['p1']
    })
    await screen.findByTestId('where')
    link({ kind: 'draft', project: 'acme/kestrel', text: 'Fix it' })
    const dialog = await screen.findByRole('dialog', { name: 'This link can’t be opened' })
    expect(dialog.textContent).toContain("Althar's runtime didn't answer.")
    await userEvent.click(within(dialog).getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(where()).toBe(`/projects/p1 ${Room.Talk}`))
    expect(drafted('p1')).toBe('Fix it')
  })
})
