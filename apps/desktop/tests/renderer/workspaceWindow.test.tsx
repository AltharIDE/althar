import { createMemoryHistory, createRoute, createRouter, RouterProvider } from '@tanstack/react-router'
import { render, screen, waitFor, within } from '@testing-library/react'
import { useState } from 'react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { Api, SOCKET_CALLS, socketCallsOf } from '@althar/contracts'

import { ServicesProvider } from '../../src/renderer/data/Services'
import { AutomationsView } from '../../src/renderer/features/automations/AutomationsView'
import { WorkspaceHolds } from '../../src/renderer/features/workspaces/WorkspaceHolds'
import { projectRoute } from '../../src/renderer/features/project/route'
import { SettingsPage } from '../../src/renderer/features/settings/SettingsPage'
import { OpenIn } from '../../src/renderer/shared/code/OpenIn'
import { type Section, SECTIONS } from '../../src/renderer/features/settings/setting/sections'
import { useStart } from '../../src/renderer/features/start/useStart'
import { rootRoute } from '../../src/renderer/root'
import { agents, fakeHost, onWorkspaceWindow, onLinuxWorkspace } from '../fixtures'
import { servicesFor } from '../render'

/*
 * A window on another computer's workspace (runner-1, over SSH) meets every screen of Settings, a project's settings and
 * Automations with what that workspace lets it call: each shows what it can, or says calmly what stays on the workspace and
 * why, and none waits on a read that won't come, or says a word of the API's own.
 */

const runner = onLinuxWorkspace('runner-1')
/** The one line over what a workspace's window shows but can't change. */
const CANT = 'This window can’t change these on runner-1 yet.'
const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: '/', component: () => <p>The home</p> })

/** The screen: no placeholder left waiting, no refusal said as an error, no word of the API's own. */
const settled = async () => {
  await waitFor(() => expect(document.querySelector('output[aria-label]:has([class*="skeleton" i])')).toBeNull())
  expect(screen.queryByText(/trusted|person client|couldn’t be read|PersonRequired|WorkspaceKeeps/)).toBeNull()
  expect(screen.queryByRole('alert')).toBeNull()
}

const projectAt = (section: string) => {
  const fake = onWorkspaceWindow()
  const services = servicesFor(fake.client, fakeHost({ workspaces: runner.workspaces }))
  const router = createRouter({
    routeTree: rootRoute.addChildren([homeRoute, projectRoute]),
    history: createMemoryHistory({ initialEntries: [`/projects/p1?room=settings&section=${section}`] }),
    context: { client: fake.client, cache: services.cache, synced: services.synced },
  })
  render(
    <ServicesProvider value={services}>
      <RouterProvider router={router} />
    </ServicesProvider>,
  )
  return fake
}

describe('a window on another computer’s workspace', () => {
  it.each([
    ['general', 'Where it lives'],
    ['tasks', 'New tasks start in'],
    ['rules', 'Rules'],
    ['code', 'Repositories'],
    ['running', 'What Run starts'],
    ['notes', 'Notes'],
  ])('shows and changes the project’s %s on the home, as this computer’s window does', async (section, shown) => {
    projectAt(section)
    expect((await screen.findAllByText(shown)).length).toBeGreaterThan(0)
    await settled()
    expect(screen.queryByText(CANT)).toBeNull()
    expect(screen.queryByText(/stays? on runner-1 for now|Update runner-1/)).toBeNull()
  })

  it('shows the person’s instructions for the project on the home as they stand, held', async () => {
    projectAt('instructions')
    expect((await screen.findAllByText('For this project')).length).toBeGreaterThan(0)
    expect(await screen.findByText(CANT)).toBeTruthy()
  })

  it('shows the person’s instructions for every project on the home as they stand, held', async () => {
    const fake = onWorkspaceWindow()
    function Page() {
      return <SettingsPage start={useStart({ recheck: true })} section="instructions" onSection={() => {}} />
    }
    render(
      <ServicesProvider value={servicesFor(fake.client, fakeHost({ workspaces: runner.workspaces }))}>
        <Page />
      </ServicesProvider>,
    )
    expect((await screen.findAllByText('For every project')).length).toBeGreaterThan(0)
    expect(await screen.findByText(CANT)).toBeTruthy()
    await settled()
    expect(fake.client.getInstructions).toHaveBeenCalled()
  })

  it('changes the project’s rules on the home, loosening them too, as this computer’s window does', async () => {
    const { client } = projectAt('rules')
    await settled()
    expect(client.getProjectRules).toHaveBeenCalled()
    expect(screen.queryByRole('group', { name: /held/i })).toBeNull()
    expect(document.querySelector('fieldset[disabled]')).toBeNull()
  })

  it('names the workspace, not this Mac, where the project’s repositories are', async () => {
    projectAt('code')
    // The repositories here are listed as on the home, never on this Mac.
    expect(await screen.findByRole('list', { name: 'On runner-1' })).toBeTruthy()
    expect(screen.queryByRole('list', { name: /this Mac/ })).toBeNull()
    expect(screen.queryByText(/On this Mac/)).toBeNull()
  })

  it('offers to update a workspace of an older release where it hasn’t a call a part needs, and says why not otherwise', async () => {
    // A part the window reads with GetMachine and changes with GetPlaces: a workspace that has neither, being older; one that
    // has a call it doesn't list for this window yet; and one without a call no window on another computer may make.
    const without = (tags: ReadonlyArray<string>, gone: ReadonlyArray<string>) => tags.filter((tag) => !gone.includes(tag))
    const part = (fake: ReturnType<typeof onWorkspaceWindow>, reads: ReadonlyArray<string>, changes: ReadonlyArray<string>) =>
      render(
        <ServicesProvider value={servicesFor(fake.client, fakeHost({ workspaces: runner.workspaces }))}>
          <WorkspaceHolds
            reads={reads}
            changes={changes}
            unshown={{ icon: 'home', title: (workspace) => `Its computer stays on ${workspace}`, line: 'Far.' }}
          >
            <p>The part</p>
          </WorkspaceHolds>
        </ServicesProvider>,
      )
    const every = [...Api.requests.keys()]
    const older = onWorkspaceWindow({}, without(SOCKET_CALLS, ['GetMachine', 'GetPlaces']), without(every, ['GetMachine', 'GetPlaces']))
    const shown = part(older, ['GetMachine'], [])
    expect(await screen.findByText(/Update runner-1 to show this here|This shows here with runner-1’s next update/)).toBeTruthy()
    expect(screen.queryByText('The part')).toBeNull()
    shown.unmount()
    const held = part(older, [], ['GetPlaces'])
    expect(
      await screen.findByText(/Update runner-1 to change these from here|Changing these from here comes with runner-1’s next update/),
    ).toBeTruthy()
    expect(screen.getByText('The part')).toBeTruthy()
    held.unmount()
    // So does one that has a call yet, of a release before a window on another computer could make it, doesn't list it.
    const before = onWorkspaceWindow({}, without(SOCKET_CALLS, ['SetProjectRules']), every)
    const rules = part(before, [], ['SetProjectRules'])
    expect(
      await screen.findByText(/Update runner-1 to change these from here|Changing these from here comes with runner-1’s next update/),
    ).toBeTruthy()
    expect(screen.queryByText(CANT)).toBeNull()
    rules.unmount()
    // A call no window on another computer may make is kept on the workspace, whatever its age: updating it wouldn't give it.
    const neither = onWorkspaceWindow({}, SOCKET_CALLS, without(every, ['ListEditors']))
    part(neither, ['ListEditors'], [])
    expect(await screen.findByText('Its computer stays on runner-1')).toBeTruthy()
    expect(screen.getByText('Far.')).toBeTruthy()
    expect(screen.queryByText(/Update runner-1/)).toBeNull()
  })

  it('shows a project’s automations as they stand on the home, under one line where they can’t be changed from here', async () => {
    const fake = onWorkspaceWindow()
    function Room() {
      const [open, setOpen] = useState<string | null>(null)
      return (
        <AutomationsView
          projectId="p1"
          project="kestrel"
          agents={agents.slice(0, 2)}
          lead={{ agentId: 'claude-code', model: null, effort: null }}
          open={open}
          onOpen={setOpen}
          onTask={() => {}}
        />
      )
    }
    render(
      <ServicesProvider value={servicesFor(fake.client, fakeHost({ workspaces: runner.workspaces }))}>
        <Room />
      </ServicesProvider>,
    )
    expect(await screen.findByText(CANT)).toBeTruthy()
    await settled()
    expect(fake.client.getAutomations).toHaveBeenCalled()
  })

  it('says under Phones where they’re paired, in a window paired over the network, and asks the workspace for none', async () => {
    // As its home answers it: pairing devices isn't among what it may call. A window over SSH, its operator, may.
    for (const [calls, pairs] of [
      [socketCallsOf(false), false],
      [SOCKET_CALLS, true],
    ] as const) {
      const fake = onWorkspaceWindow({}, calls)
      function Page() {
        return <SettingsPage start={useStart({ recheck: true })} section="computers" onSection={() => {}} />
      }
      const view = render(
        <ServicesProvider value={servicesFor(fake.client, fakeHost({ workspaces: runner.workspaces }))}>
          <Page />
        </ServicesProvider>,
      )
      const phones = await within(screen.getByRole('main')).findByRole('region', { name: 'Phones' })
      // Where it may pair: a tile to pair one, as none is paired yet.
      expect(within(phones).queryByRole('button', { name: /^Pair a phone/ }) !== null).toBe(pairs)
      if (pairs) await waitFor(() => expect(fake.client.listClientDevices).toHaveBeenCalled())
      else {
        expect(within(phones).getByText('Pair and remove devices from a window over SSH, or on the workspace itself.')).toBeTruthy()
        await settled()
        expect(fake.client.listClientDevices).not.toHaveBeenCalled()
      }
      view.unmount()
    }
  })

  it('opens the home’s files in an editor on this Mac, over SSH, where the workspace says they are', async () => {
    const fake = onWorkspaceWindow({ placeInTask: async () => ({ folder: '/srv/althar/t1', file: '/srv/althar/t1/src/app.ts' }) })
    render(
      <ServicesProvider value={servicesFor(fake.client, fakeHost({ workspaces: runner.workspaces }))}>
        <OpenIn taskId="t1" path="src/app.ts" line={12} />
      </ServicesProvider>,
    )
    await userEvent.click(await screen.findByRole('button', { name: 'Open in Cursor' }))
    await waitFor(() =>
      expect(runner.workspaces.openInEditor).toHaveBeenCalledWith('cursor', '/srv/althar/t1', '/srv/althar/t1/src/app.ts', 12),
    )
    expect(fake.client.listEditors).not.toHaveBeenCalled()
    expect(fake.client.openInEditor).not.toHaveBeenCalled()
  })

  it('lists under Editor the editors here that open the home’s files, and offers an older workspace’s update instead', async () => {
    function Page() {
      return <SettingsPage start={useStart({ recheck: true })} section="editor-and-browser" onSection={() => {}} />
    }
    const page = (fake: ReturnType<typeof onWorkspaceWindow>) =>
      render(
        <ServicesProvider value={servicesFor(fake.client, fakeHost({ workspaces: runner.workspaces }))}>
          <Page />
        </ServicesProvider>,
      )
    const view = page(onWorkspaceWindow())
    const editors = await screen.findByRole('radiogroup', { name: 'Open files in' })
    expect(within(editors).getByRole('radio', { name: 'Cursor' })).toBeTruthy()
    expect(screen.queryByText('No editor found')).toBeNull()
    view.unmount()
    const every = [...Api.requests.keys()]
    page(
      onWorkspaceWindow(
        {},
        SOCKET_CALLS.filter((tag) => tag !== 'PlaceInTask'),
        every.filter((tag) => tag !== 'PlaceInTask'),
      ),
    )
    expect(
      await screen.findByText(/Update runner-1 to open its files in an editor here|Opening runner-1’s files in an editor here comes/),
    ).toBeTruthy()
    expect(screen.queryByText('No editor found')).toBeNull()
  })

  it.each(SECTIONS.map((section) => [section]))('loads Settings › %s, with what it can show', async (section) => {
    const fake = onWorkspaceWindow()
    function Page() {
      return <SettingsPage start={useStart({ recheck: true })} section={section as Section} onSection={() => {}} />
    }
    render(
      <ServicesProvider value={servicesFor(fake.client, fakeHost({ workspaces: runner.workspaces }))}>
        <Page />
      </ServicesProvider>,
    )
    const page = screen.getByRole('main')
    await waitFor(() => expect(within(page).getByRole('heading', { level: 1 })).toBeTruthy())
    await settled()
    // Something under the heading: a setting, a list, or a calm line on what stays on the workspace.
    await waitFor(() => expect((page.textContent ?? '').length).toBeGreaterThan(40))
  })
})
