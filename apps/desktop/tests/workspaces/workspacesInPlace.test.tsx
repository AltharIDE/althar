import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { WorkspaceState, WorkspacesHost, WorkspacesOverview, RemoteWorkspace } from '../../src/workspaces/workspaces'
import { HomeView } from '../../src/renderer/features/home/HomeView'
import { useHome } from '../../src/renderer/features/home/useHome'
import { Chip, standingOf } from '../../src/renderer/features/workspaces/WorkspaceConnections'
import { ManageWorkspaces } from '../../src/renderer/features/workspaces/ManageWorkspaces'
import { goesElsewhere, othersOf } from '../../src/renderer/shared/computers/otherWorkspaces'
import { workspacesUi, openedAgo } from '../../src/renderer/features/workspaces/useWorkspaces'
import { useStart } from '../../src/renderer/features/start/useStart'
import { fakeClient, fakeHost, home as snapshot } from '../fixtures'
import { withServices } from '../render'

/*
 * Going from workspace to workspace in the same window: the workspace it's on leading the
 * bar, what waits in the others, going to one at once, or apart in a window of
 * its own, from the menu, Manage workspaces and the workspace's own screen.
 */

const studio: RemoteWorkspace = {
  id: `remote_${'1'.repeat(32)}`,
  name: 'studio',
  workspaceId: `home_${'2'.repeat(32)}`,
  ssh: { target: 'ana@studio.local' },
}
const cloud: RemoteWorkspace = {
  id: `remote_${'3'.repeat(32)}`,
  name: 'Althar Cloud',
  workspaceId: `home_${'4'.repeat(32)}`,
  ssh: { target: 'ana@cloud.example' },
}
const local: WorkspaceState = { current: { kind: 'local' }, connection: 'local' }
const onStudio: WorkspaceState = { current: { kind: 'ssh', workspace: studio }, connection: 'connected' }
const one = (id: string, working: number, yours: number) => ({ id, name: id, ink: 'clay', working, yours })

/** studio with a call and work under way, read now; the cloud last read a while ago; this computer quiet. */
const busy: WorkspacesOverview = {
  workspaces: [studio, cloud],
  windows: { local: 'local', [studio.workspaceId]: 'connected' },
  projects: {
    local: { live: true, list: [one('althar', 0, 0)] },
    [studio.workspaceId]: { live: true, list: [one('ledger', 2, 1), one('tessera', 0, 1)] },
    [cloud.workspaceId]: { live: false, list: [one('kestrel', 3, 4)] },
  },
  opened: { [cloud.id]: Date.now() - 3 * 24 * 60 * 60_000 },
}

const fixture = (state: WorkspaceState = local, overview: WorkspacesOverview = busy) => {
  const listeners = new Set<(state: WorkspaceState) => void>()
  const workspaces = {
    state: vi.fn(async () => state),
    list: vi.fn(async () => overview.workspaces),
    overview: vi.fn(async () => overview),
    inspect: vi.fn(),
    connect: vi.fn(async () => {}),
    save: vi.fn(async () => {}),
    open: vi.fn(async (_id: string, _projectId?: string) => {}),
    openApart: vi.fn(async (_id: string) => {}),
    openNew: vi.fn(async () => {}),
    rename: vi.fn(async () => {}),
    change: vi.fn(async () => {}),
    forget: vi.fn(async () => {}),
    restore: vi.fn(async () => {}),
    cancelCheck: vi.fn(async () => {}),
    reconnect: vi.fn(async () => {}),
    report: vi.fn(),
    onState: (listener: (state: WorkspaceState) => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    onOverview: () => () => {},
    onOpen: () => () => {},
    onProject: () => () => {},
    onNewProject: () => () => {},
  } satisfies WorkspacesHost
  return { workspaces, emit: (next: WorkspaceState) => listeners.forEach((listener) => listener(next)) }
}

const Bar = ({ workspaces }: { workspaces: WorkspacesHost }) => (
  <header>
    <span data-testid="start">
      <Chip workspaces={workspaces} place="start" />
    </span>
    <span data-testid="end">
      <Chip workspaces={workspaces} place="end" />
    </span>
  </header>
)

afterEach(() => workspacesUi.set({ menu: false, dialog: null, going: null, problem: null }))

describe('the workspace the window is on, in its bar', () => {
  it('leads the bar where there is another workspace to go to, and is the plug at its end where there is none', async () => {
    const at = fixture(local, { ...busy, workspaces: [], projects: {} })
    const { unmount } = render(<Bar workspaces={at.workspaces} />)
    expect(await within(screen.getByTestId('end')).findByRole('button', { name: 'Computers' })).not.toBeNull()
    expect(within(screen.getByTestId('start')).queryByRole('button')).toBeNull()
    unmount()
    const again = fixture()
    render(<Bar workspaces={again.workspaces} />)
    const chip = await within(screen.getByTestId('start')).findByRole('button', { name: 'This Mac. Computers' })
    expect(chip.textContent).toContain('This Mac')
    expect(within(screen.getByTestId('end')).queryByRole('button')).toBeNull()
  })

  it('says something waits in another workspace, by the dot and to a screen reader, and nothing where nothing does', async () => {
    const at = fixture()
    const { unmount } = render(<Bar workspaces={at.workspaces} />)
    const chip = await screen.findByRole('button', { name: 'This Mac. Computers' })
    const described = chip.getAttribute('aria-describedby')
    expect(described === null ? null : document.getElementById(described)?.textContent).toBe('Something needs you in another workspace')
    unmount()
    const quiet = fixture(local, {
      ...busy,
      projects: { ...busy.projects, [studio.workspaceId]: { live: true, list: [one('ledger', 2, 0)] } },
    })
    render(<Bar workspaces={quiet.workspaces} />)
    expect((await screen.findByRole('button', { name: 'This Mac. Computers' })).getAttribute('aria-describedby')).toBeNull()
  })

  it('lists every workspace with what waits there, what runs, or when it was last opened, this window’s first', async () => {
    const at = fixture()
    render(<Bar workspaces={at.workspaces} />)
    await userEvent.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    const menu = within(await screen.findByRole('menu', { name: 'Computers' }))
    const items = menu.getAllByRole('menuitem').slice(0, 3)
    expect(items.map((item) => item.textContent)).toEqual([
      'This MacThis window',
      'studioana@studio.local2 things need you',
      'Althar Cloudana@cloud.example3 days ago',
    ])
  })

  it('goes to a workspace in place: its name and a spinner on the chip at once, until the window is hidden', async () => {
    const at = fixture()
    render(<Bar workspaces={at.workspaces} />)
    await userEvent.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'studio' }))
    expect(at.workspaces.open).toHaveBeenCalledExactlyOnceWith(studio.id)
    expect(screen.getByRole('button', { name: 'studio. Computers' })).not.toBeNull()
    expect(screen.queryByRole('menu')).toBeNull()
    // Its window took this one's place: this one hidden, nothing is under way here any more.
    const hidden = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    act(() => void document.dispatchEvent(new Event('visibilitychange')))
    hidden.mockRestore()
    expect(await screen.findByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
  })

  it('settles going when another window comes to the front instead, or after a while where none says so', async () => {
    const at = fixture()
    render(<Bar workspaces={at.workspaces} />)
    await userEvent.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Althar Cloud' }))
    expect(screen.getByRole('button', { name: 'Althar Cloud. Computers' })).not.toBeNull()
    // Still in front, and shown: nothing yet.
    act(() => void document.dispatchEvent(new Event('visibilitychange')))
    expect(screen.getByRole('button', { name: 'Althar Cloud. Computers' })).not.toBeNull()
    act(() => void window.dispatchEvent(new Event('blur')))
    expect(await screen.findByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
    vi.useFakeTimers()
    try {
      act(() => workspacesUi.set({ going: 'studio' }))
      expect(screen.getByRole('button', { name: 'studio. Computers' })).not.toBeNull()
      act(() => void vi.advanceTimersByTime(20_000))
      expect(screen.getByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })

  it('opens a workspace apart, in a window of its own, picked with ⌘ held; in place where the window can’t', async () => {
    const at = fixture()
    const user = userEvent.setup()
    const { unmount } = render(<Bar workspaces={at.workspaces} />)
    await user.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    await user.keyboard('{Meta>}')
    await user.click(await screen.findByRole('menuitem', { name: 'studio' }))
    await user.keyboard('{/Meta}')
    expect(at.workspaces.openApart).toHaveBeenCalledExactlyOnceWith(studio.id)
    expect(at.workspaces.open).not.toHaveBeenCalled()
    // Nothing goes on in this window: the chip stays as it was.
    expect(screen.getByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
    unmount()
    const older = fixture()
    const workspaces: WorkspacesHost = { ...older.workspaces, openApart: undefined }
    render(<Bar workspaces={workspaces} />)
    await user.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
    await user.keyboard('{Meta>}')
    await user.click(await screen.findByRole('menuitem', { name: 'studio' }))
    await user.keyboard('{/Meta}')
    expect(older.workspaces.open).toHaveBeenCalledExactlyOnceWith(studio.id)
  })

  it('names the workspace in a workspace’s window, and this computer in its menu, a press away', async () => {
    const at = fixture(onStudio)
    render(<Bar workspaces={at.workspaces} />)
    await userEvent.click(await screen.findByRole('button', { name: 'studio, over SSH. Computers' }))
    const menu = within(await screen.findByRole('menu', { name: 'Computers' }))
    expect(menu.getAllByRole('menuitem').map((item) => item.textContent?.split('ana@')[0])).toContain('This Mac')
    await userEvent.click(menu.getByRole('menuitem', { name: 'This Mac' }))
    expect(at.workspaces.open).toHaveBeenCalledExactlyOnceWith('local')
    expect(screen.getByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
  })
})

describe('the window’s workspaces, as the menu and Home say them', () => {
  it('leaves out the window’s own workspace, and counts only what a window on a workspace reads now', () => {
    const others = othersOf(onStudio, busy)
    expect(others.map((workspace) => [workspace.name, workspace.yours, workspace.working, workspace.live])).toEqual([
      ['This Mac', 0, 0, true],
      ['Althar Cloud', 0, 0, false],
    ])
    expect(othersOf(local, null).map((workspace) => workspace.name)).toEqual([])
  })

  it('has somewhere else to go with a saved workspace, or from a workspace’s window, and nowhere from this computer alone', () => {
    expect(goesElsewhere(local, busy)).toBe(true)
    expect(goesElsewhere(local, { ...busy, workspaces: [] })).toBe(false)
    expect(goesElsewhere(local, null)).toBe(false)
    expect(goesElsewhere(onStudio, { ...busy, workspaces: [] })).toBe(true)
  })

  it('says how each stands: its calls, what runs, a dropped connection, or when it was last opened', () => {
    const [here, studioWorkspace, cloudHome] = [
      { id: 'local', key: 'local', name: 'This Mac', local: true, yours: 0, working: 0, live: true },
      { id: studio.id, key: studio.workspaceId, name: 'studio', local: false, yours: 0, working: 2, live: true },
      { id: cloud.id, key: cloud.workspaceId, name: 'Althar Cloud', local: false, yours: 0, working: 0, live: false },
    ] as const
    expect(standingOf({ ...studioWorkspace, yours: 3 }, busy, openedAgo)).toBe(3)
    expect(standingOf(studioWorkspace, busy, openedAgo)).toBe('2 running')
    expect(standingOf(here, busy, openedAgo)).toBeNull()
    expect(standingOf(cloudHome, busy, openedAgo)).toBe('3 days ago')
    expect(standingOf(cloudHome, { ...busy, windows: { [cloud.workspaceId]: 'disconnected' } }, openedAgo)).toBe('Disconnected')
  })
})

describe('Manage workspaces', () => {
  it('opens a workspace in this window’s place, or in a window of its own from its menu or with ⌘ held', async () => {
    const at = fixture()
    const user = userEvent.setup()
    const onClose = vi.fn()
    const { rerender } = render(
      <ManageWorkspaces workspaces={at.workspaces} overview={busy} here={local} onClose={onClose} onConnect={vi.fn()} />,
    )
    await user.click(screen.getByRole('button', { name: 'studio, more' }))
    await user.click(await screen.findByRole('menuitem', { name: 'Open in a new window' }))
    await waitFor(() => expect(at.workspaces.openApart).toHaveBeenCalledExactlyOnceWith(studio.id))
    expect(onClose).toHaveBeenCalled()
    rerender(<ManageWorkspaces workspaces={at.workspaces} overview={busy} here={local} onClose={onClose} onConnect={vi.fn()} />)
    await user.click(screen.getByRole('button', { name: 'Althar Cloud, more' }))
    await user.keyboard('{Control>}')
    await user.click(await screen.findByRole('menuitem', { name: 'Open' }))
    await user.keyboard('{/Control}')
    await waitFor(() => expect(at.workspaces.openApart).toHaveBeenLastCalledWith(cloud.id))
    rerender(<ManageWorkspaces workspaces={at.workspaces} overview={busy} here={local} onClose={onClose} onConnect={vi.fn()} />)
    await user.click(screen.getByRole('button', { name: 'studio, more' }))
    await user.click(await screen.findByRole('menuitem', { name: 'Open' }))
    await waitFor(() => expect(at.workspaces.open).toHaveBeenCalledWith(studio.id, undefined))
  })

  it('opens it in place where the window can’t open one apart, and offers neither for the window’s own workspace', async () => {
    const at = fixture(onStudio)
    const workspaces: WorkspacesHost = { ...at.workspaces, openApart: undefined }
    render(<ManageWorkspaces workspaces={workspaces} overview={busy} here={onStudio} onClose={vi.fn()} onConnect={vi.fn()} />)
    await userEvent.click(screen.getByRole('button', { name: 'studio, more' }))
    expect(screen.queryByRole('menuitem', { name: 'Open in a new window' })).toBeNull()
    await userEvent.keyboard('{Escape}')
    await userEvent.click(screen.getByRole('button', { name: 'Althar Cloud, more' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Open in a new window' }))
    await waitFor(() => expect(at.workspaces.open).toHaveBeenCalledWith(cloud.id))
  })
})

describe('Home, over the workspace the window is on', () => {
  function Screen() {
    return <HomeView model={useHome()} start={useStart()} onProject={vi.fn()} onTalk={vi.fn()} onTask={vi.fn()} />
  }

  it('names the other workspaces where something waits, each a press from going there', async () => {
    const at = fixture()
    const { client } = fakeClient({ getHome: vi.fn(async () => snapshot()) })
    withServices(<Screen />, client, fakeHost({ workspaces: at.workspaces }))
    const line = within(await screen.findByRole('navigation', { name: 'In your other workspaces' }))
    expect(line.getAllByRole('button').map((button) => button.getAttribute('aria-label'))).toEqual(['studio, 2 things need you there'])
    await userEvent.click(line.getByRole('button', { name: 'studio, 2 things need you there' }))
    expect(at.workspaces.open).toHaveBeenCalledExactlyOnceWith(studio.id)
  })

  it('says nothing of other workspaces where nothing waits there, or where the window has no workspaces', async () => {
    const { client } = fakeClient({ getHome: vi.fn(async () => snapshot()) })
    withServices(<Screen />, client)
    await screen.findByRole('heading', { name: 'Home', level: 1 })
    expect(screen.queryByRole('navigation', { name: 'In your other workspaces' })).toBeNull()
  })
})
