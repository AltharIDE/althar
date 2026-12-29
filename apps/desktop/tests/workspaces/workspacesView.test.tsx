import { StrictMode } from 'react'
import { API_VERSION, SOCKET_CALLS, socketCallsOf } from '@althar/contracts'
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router'
import { act, cleanup, render, renderHook, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'

import type { CheckedWorkspace, WorkspaceState, WorkspacesHost, WorkspacesOverview, RemoteWorkspace } from '../../src/workspaces/workspaces'
import { ConnectWorkspace, useConnect } from '../../src/renderer/features/workspaces/ConnectWorkspace'
import { Chip, HomeButton, WorkspaceConnections } from '../../src/renderer/features/workspaces/WorkspaceConnections'
import { ManageWorkspaces } from '../../src/renderer/features/workspaces/ManageWorkspaces'
import { WorkspaceOpening } from '../../src/renderer/features/workspaces/WorkspaceOpening'
import { WorkspaceReport } from '../../src/renderer/features/workspaces/WorkspaceReport'
import {
  workspaceProblem,
  workspacesUi,
  keyOf,
  livenessOf,
  openedAgo,
  useWorkspaceState,
  useWorkspacesOverview,
} from '../../src/renderer/features/workspaces/useWorkspaces'
import { foldersOnWorkspace, hostForWorkspace, receiveWorkspaceConnection } from '../../src/renderer/data/workspaceConnection'
import { fakeClient, fakeHost, featuresHost, home as snapshot, project, remoteConnection } from '../fixtures'
import type { Host } from '../../src/renderer/data/Services'
import { refusedText } from '../../src/renderer/shared/items/files'
import { servicesFor, withServices } from '../render'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { reads } from '../../src/renderer/data/reads'
import { StartView } from '../../src/renderer/features/start/StartView'
import { useStart } from '../../src/renderer/features/start/useStart'
import { useAccountSignIn } from '../../src/renderer/features/accounts/useAccountSignIn'
import { welcome } from '../../src/renderer/features/start/welcome'

const workspace = { id: `remote_${'1'.repeat(32)}`, name: 'My server', workspaceId: `home_${'2'.repeat(32)}`, ssh: { target: 'fixture' } }
const checked: CheckedWorkspace = {
  checkId: 'opaque-confirmation',
  workspaceId: workspace.workspaceId,
  hostDeviceId: `dev_${'3'.repeat(32)}`,
  version: 'fixture',
  apiVersion: API_VERSION,
  target: 'fixture',
}
const local: WorkspaceState = { current: { kind: 'local' }, connection: 'local' }
const remote: WorkspaceState = {
  current: { kind: 'ssh', workspace },
  connection: 'connected',
  identity: { workspaceId: workspace.workspaceId, actorId: `act_${'4'.repeat(32)}`, deviceId: checked.hostDeviceId, role: 'socket' },
}
const overview: WorkspacesOverview = {
  workspaces: [workspace],
  windows: { local: 'local', [workspace.workspaceId]: 'connected' },
  projects: {
    local: { live: true, list: [{ id: 'prj_althar', name: 'althar', ink: 'clay', working: 0, yours: 0 }] },
    [workspace.workspaceId]: { live: true, list: [{ id: 'prj_ledger', name: 'ledger', ink: 'moss', working: 2, yours: 1 }] },
  },
  opened: {},
}
/** The window's workspace in its bar, at both places the tabs give it: it shows at the one that's right (WorkspaceConnections.tsx). */
/**
 * The window's reads of Home, each of the cached one (data/reads.ts). The store's fake workspace reads Home too, with no
 * payload, to list every project it names (tests/storeWorkspace.ts): that read is the workspace's, not the window's.
 */
const windowReadsOfHome = (client: ReturnType<typeof fakeClient>['client']) =>
  vi.mocked(client.getHome).mock.calls.filter(([payload]) => payload?.cached === true)

const Bar = ({ workspaces }: { workspaces: WorkspacesHost }) => (
  <>
    <Chip workspaces={workspaces} place="start" />
    <Chip workspaces={workspaces} place="end" />
  </>
)

/** The bar's two places with their menus' workers and phones, as the tabs give them. */
const BothButtons = () => (
  <>
    <HomeButton place="start" />
    <HomeButton />
  </>
)

const fixture = () => {
  const listeners = new Set<(state: WorkspaceState) => void>()
  const overviews = new Set<(overview: WorkspacesOverview) => void>()
  const workspaces = {
    state: vi.fn(async () => local),
    list: vi.fn(async () => [workspace]),
    overview: vi.fn(async () => overview),
    inspect: vi.fn(async () => checked),
    connect: vi.fn(async () => {}),
    save: vi.fn(async () => {}),
    open: vi.fn(async () => {}),
    openApart: vi.fn(async () => {}),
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
      return () => {
        listeners.delete(listener)
      }
    },
    onOverview: (listener: (overview: WorkspacesOverview) => void) => {
      overviews.add(listener)
      return () => {
        overviews.delete(listener)
      }
    },
    onOpen: () => () => {},
    onProject: () => () => {},
    onNewProject: () => () => {},
  } satisfies WorkspacesHost
  return {
    workspaces,
    listeners,
    emit: (state: WorkspaceState) => {
      for (const listener of listeners) listener(state)
    },
    tell: (next: WorkspacesOverview) => {
      for (const listener of overviews) listener(next)
    },
  }
}

it('previews a pairing destination, keeps the code private and pairs without SSH discovery', async () => {
  const at = fixture()
  const pair = vi.fn(async () => {})
  const workspaces = {
    ...at.workspaces,
    pair,
    pairingInfo: vi.fn(async () => ({
      origin: 'https://my-vps.test:6769',
      workspaceId: workspace.workspaceId,
      expiresAt: Number.MAX_SAFE_INTEGER,
    })),
  }
  const close = vi.fn()
  render(<ConnectWorkspace workspaces={workspaces} onClose={close} />)
  expect(screen.queryByLabelText('SSH host')).toBeNull()
  await userEvent.type(screen.getByLabelText('Pairing code'), 'opaque-code')
  expect(screen.getByLabelText('Pairing code').getAttribute('type')).toBe('password')
  expect(await screen.findByText('https://my-vps.test:6769')).not.toBeNull()
  await userEvent.clear(screen.getByLabelText('Name'))
  await userEvent.type(screen.getByLabelText('Name'), 'My VPS')
  await userEvent.click(screen.getByRole('button', { name: 'Pair and open' }))
  await waitFor(() => expect(close).toHaveBeenCalledOnce())
  expect(pair).toHaveBeenCalledExactlyOnceWith('opaque-code', 'My VPS')
  expect(at.workspaces.inspect).not.toHaveBeenCalled()
})

it('says a workspace whose code came with relay names is reached away from its network too, and says nothing of one without', async () => {
  const at = fixture()
  const info = { origin: 'https://my-vps.test:6769', workspaceId: workspace.workspaceId, expiresAt: Number.MAX_SAFE_INTEGER }
  const relayed = { ...at.workspaces, pair: vi.fn(async () => {}), pairingInfo: vi.fn(async () => ({ ...info, relayed: true })) }
  const { unmount } = render(<ConnectWorkspace workspaces={relayed} onClose={() => {}} accounts />)
  await userEvent.type(screen.getByLabelText('Pairing code'), 'opaque-code')
  expect(await screen.findByText(/Away from its network, it’s reached through Althar’s relay\./)).not.toBeNull()
  unmount()
  const direct = { ...at.workspaces, pair: vi.fn(async () => {}), pairingInfo: vi.fn(async () => info) }
  const again = render(<ConnectWorkspace workspaces={direct} onClose={() => {}} accounts />)
  await userEvent.type(screen.getByLabelText('Pairing code'), 'opaque-code')
  expect(await screen.findByText('https://my-vps.test:6769')).not.toBeNull()
  expect(screen.queryByText(/Althar’s relay/)).toBeNull()
  again.unmount()
  // Accounts off, as a release has them (their feature flag): the relay isn't said, even of a workspace that came with its names.
  render(<ConnectWorkspace workspaces={relayed} onClose={() => {}} />)
  await userEvent.type(screen.getByLabelText('Pairing code'), 'opaque-code')
  expect(await screen.findByText('https://my-vps.test:6769')).not.toBeNull()
  expect(screen.queryByText(/Althar’s relay/)).toBeNull()
})

it('discards an obsolete pairing preview and cancels pairing when its form is left', async () => {
  const at = fixture()
  const old = later<{ origin: string; workspaceId: string; expiresAt: number }>()
  const workspaces = { ...at.workspaces, pair: vi.fn(async () => {}), pairingInfo: vi.fn(() => old.promise) }
  render(<ConnectWorkspace workspaces={workspaces} onClose={() => {}} />)
  await userEvent.type(screen.getByLabelText('Pairing code'), 'old-code')
  await userEvent.clear(screen.getByLabelText('Pairing code'))
  await act(async () => old.resolve({ origin: 'https://old.test', workspaceId: workspace.workspaceId, expiresAt: Number.MAX_SAFE_INTEGER }))
  expect(screen.queryByText('https://old.test')).toBeNull()
  expect(screen.getByRole('button', { name: 'Pair and open' }).getAttribute('disabled')).not.toBeNull()
  await userEvent.click(screen.getByRole('radio', { name: 'SSH' }))
  expect(screen.getByLabelText('SSH host')).not.toBeNull()
  expect(at.workspaces.cancelCheck).toHaveBeenCalled()
})
it('keeps what was typed for each way of connecting as the person switches between them, in one dialog', async () => {
  const at = fixture()
  const workspaces = {
    ...at.workspaces,
    pair: vi.fn(async () => {}),
    pairingInfo: vi.fn(async () => ({
      origin: 'https://my-vps.test',
      workspaceId: workspace.workspaceId,
      expiresAt: Number.MAX_SAFE_INTEGER,
    })),
  }
  render(<ConnectWorkspace workspaces={workspaces} onClose={() => {}} />)
  const dialog = screen.getByRole('dialog', { name: 'Connect a workspace' })
  await userEvent.type(screen.getByLabelText('Pairing code'), 'k7Qp-3xWm')
  await userEvent.click(screen.getByRole('radio', { name: 'SSH' }))
  await userEvent.type(screen.getByLabelText('SSH host'), 'deploy@vps.test')
  await userEvent.click(screen.getByRole('radio', { name: 'Pairing code' }))
  expect(screen.getByRole('dialog', { name: 'Connect a workspace' })).toBe(dialog)
  expect((screen.getByLabelText('Pairing code') as HTMLInputElement).value).toBe('k7Qp-3xWm')
  await userEvent.click(screen.getByRole('radio', { name: 'SSH' }))
  expect((screen.getByLabelText('SSH host') as HTMLInputElement).value).toBe('deploy@vps.test')
})
const later = <A,>() => {
  let resolve!: (value: A) => void
  let reject!: (error: Error) => void
  return {
    promise: new Promise<A>((done, fail) => {
      resolve = done
      reject = fail
    }),
    resolve: (value: A) => resolve(value),
    reject: (error: Error) => reject(error),
  }
}

it('checks a host, shows its identity to compare, then connects under the host’s name, including under StrictMode', async () => {
  const at = fixture()
  const close = vi.fn()
  render(
    <StrictMode>
      <ConnectWorkspace workspaces={at.workspaces} onClose={close} />
    </StrictMode>,
  )
  await userEvent.type(screen.getByLabelText('SSH host'), 'me@fixture.example.com')
  expect(screen.queryByRole('button', { name: 'Connect' })).toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Check host' }))
  expect(await screen.findByLabelText(workspace.workspaceId)).not.toBeNull()
  expect(at.workspaces.inspect).toHaveBeenCalledExactlyOnceWith({ target: 'me@fixture.example.com' })
  expect((screen.getByLabelText('Name') as HTMLInputElement).value).toBe('fixture')
  await userEvent.clear(screen.getByLabelText('Name'))
  await userEvent.type(screen.getByLabelText('Name'), 'Production')
  await userEvent.click(screen.getByRole('button', { name: 'Connect' }))
  await waitFor(() => expect(close).toHaveBeenCalledOnce())
  expect(at.workspaces.connect).toHaveBeenCalledExactlyOnceWith('opaque-confirmation', 'Production')
})

it('discards a late check when the host changes, and cancels discovery when the dialog closes', async () => {
  const at = fixture()
  const checkedLater = later<CheckedWorkspace>()
  at.workspaces.inspect.mockImplementation(() => checkedLater.promise)
  const view = render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  await userEvent.type(screen.getByLabelText('SSH host'), 'fixture')
  await userEvent.click(screen.getByRole('button', { name: 'Check host' }))
  expect((screen.getByRole('button', { name: 'Checking…' }) as HTMLButtonElement).disabled).toBe(true)
  await userEvent.type(screen.getByLabelText('SSH host'), '-changed')
  await act(async () => checkedLater.resolve(checked))
  expect(screen.queryByLabelText(workspace.workspaceId)).toBeNull()
  expect(screen.getByRole('button', { name: 'Check host' })).not.toBeNull()
  view.unmount()
  expect(at.workspaces.cancelCheck).toHaveBeenCalled()
})

it('keeps errors at the host and needs a fresh check after a refused confirmation', async () => {
  const at = fixture()
  at.workspaces.inspect.mockRejectedValueOnce(
    new Error("Error invoking remote method 'althar:workspaces-inspect': Error: Host unavailable"),
  )
  at.workspaces.connect.mockRejectedValueOnce(new Error('This workspace check expired.'))
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  await userEvent.type(screen.getByLabelText('SSH host'), 'fixture')
  await userEvent.click(screen.getByRole('button', { name: 'Connection options' }))
  await userEvent.type(screen.getByLabelText('Workspace’s profile on the host'), '/home/fixture/profile')
  await userEvent.click(screen.getByRole('button', { name: 'Check host' }))
  expect((await screen.findByRole('alert')).textContent).toContain('Host unavailable')
  expect((screen.getByLabelText('SSH host') as HTMLInputElement).getAttribute('aria-invalid')).toBe('true')
  await userEvent.click(screen.getByRole('button', { name: 'Check host' }))
  expect(await screen.findByLabelText(workspace.workspaceId)).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Connect' }))
  expect((await screen.findByRole('alert')).textContent).toContain('expired')
  expect(screen.getByRole('button', { name: 'Check host' })).not.toBeNull()
  expect(at.workspaces.inspect).toHaveBeenLastCalledWith({ target: 'fixture', profile: '/home/fixture/profile' })
})

it('keeps a newer connection event when an older initial read arrives, and unsubscribes on unmount', async () => {
  const at = fixture()
  const initial = later<WorkspaceState>()
  at.workspaces.state.mockImplementation(() => initial.promise)
  function State() {
    const state = useWorkspaceState(at.workspaces)
    return <output>{state?.connection}</output>
  }
  const view = render(<State />)
  act(() => at.emit(remote))
  await act(async () => initial.resolve(local))
  expect(screen.getByRole('status').textContent).toBe('connected')
  view.unmount()
  expect(at.listeners.size).toBe(0)
})

it('connects the first workspace from a visible chip, and names a remote workspace in its own window', async () => {
  const at = fixture()
  at.workspaces.overview.mockResolvedValue({ ...overview, workspaces: [] })
  const view = render(
    <>
      <Bar workspaces={at.workspaces} />
      <WorkspaceConnections host={{ ...fakeHost(), workspaces: at.workspaces }} />
    </>,
  )
  await userEvent.click(await screen.findByRole('button', { name: 'Computers' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Connect a workspace…' }))
  // A first workspace opens on what a workspace is.
  expect(await screen.findByRole('dialog', { name: 'Your first workspace' })).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Not now' }))
  act(() => at.tell(overview))
  expect(await screen.findByRole('button', { name: /Computers/ })).not.toBeNull()
  view.unmount()
  at.workspaces.state.mockResolvedValue(remote)
  render(<Bar workspaces={at.workspaces} />)
  expect(await screen.findByRole('button', { name: 'My server, over SSH. Computers' })).not.toBeNull()
})

it('shows a dropped connection in the chip, readable, with an explicit Reconnect', async () => {
  const at = fixture()
  at.workspaces.state.mockResolvedValue(remote)
  render(<Bar workspaces={at.workspaces} />)
  await screen.findByRole('button', { name: 'My server, over SSH. Computers' })
  act(() => at.emit({ ...remote, connection: 'disconnected', problem: 'Network closed' }))
  expect(await screen.findByText('Disconnected')).not.toBeNull()
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(at.workspaces.reconnect).not.toHaveBeenCalled()
  await userEvent.click(screen.getByRole('button', { name: 'Reconnect' }))
  expect(at.workspaces.reconnect).toHaveBeenCalledOnce()
})

const paired: RemoteWorkspace = {
  id: `remote_${'5'.repeat(32)}`,
  name: 'Secure server',
  workspaceId: workspace.workspaceId,
  https: {
    origin: 'https://home.test:6769',
    workspaceId: workspace.workspaceId,
    deviceId: `dev_${'6'.repeat(32)}`,
    tlsKeyPin: '7'.repeat(64),
    tlsCertificate: 'certificate',
  },
}

it('names a paired workspace in the chip and keeps an HTTPS disconnect explicit', async () => {
  const at = fixture()
  const state: WorkspaceState = { ...remote, current: { kind: 'https', workspace: paired } }
  at.workspaces.state.mockResolvedValue(state)
  at.workspaces.overview.mockResolvedValue({ ...overview, workspaces: [paired] })
  render(<Bar workspaces={at.workspaces} />)
  expect(await screen.findByRole('button', { name: 'Secure server, connected. Computers' })).not.toBeNull()
  act(() => at.emit({ ...state, connection: 'disconnected', problem: 'Host stopped' }))
  expect(await screen.findByRole('button', { name: 'Secure server, disconnected. Computers' })).not.toBeNull()
  expect(at.workspaces.reconnect).not.toHaveBeenCalled()
  await userEvent.click(screen.getByRole('button', { name: 'Reconnect' }))
  expect(at.workspaces.reconnect).toHaveBeenCalledOnce()
})

it('offers Pair a phone… where the window may pair one with its workspace, and not where it was paired over the network', async () => {
  const at = fixture()
  const state: WorkspaceState = { ...remote, current: { kind: 'https', workspace: paired } }
  at.workspaces.state.mockResolvedValue(state)
  at.workspaces.overview.mockResolvedValue({ ...overview, workspaces: [paired] })
  // As its workspace answers each: one paired over the network isn't told it may pair devices, and one over SSH is.
  for (const [calls, offered] of [
    [socketCallsOf(false), false],
    [SOCKET_CALLS, true],
  ] as const) {
    const { client } = fakeClient({ connection: remoteConnection(calls) })
    const router = createRouter({ routeTree: createRootRoute({ component: BothButtons }), history: createMemoryHistory() })
    const view = render(
      <ServicesProvider value={servicesFor(client, fakeHost({ workspaces: at.workspaces }))}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    await userEvent.click(await screen.findByRole('button', { name: 'Secure server, connected. Computers' }))
    expect(await screen.findByRole('menuitem', { name: 'Connect a workspace…' })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: 'Pair a phone…' }) !== null).toBe(offered)
    act(() => workspacesUi.set({ menu: false }))
    view.unmount()
  }
})

it('opens the chip’s menu from File › Computers… where there is a chip, and Connect a workspace where there is none', async () => {
  const at = fixture()
  at.workspaces.overview.mockResolvedValue({ ...overview, workspaces: [] })
  render(<WorkspaceConnections host={{ ...fakeHost(), workspaces: at.workspaces }} />)
  await act(async () => {})
  act(() => {
    window.dispatchEvent(new Event('althar:show-workspaces'))
  })
  expect(await screen.findByRole('dialog', { name: 'Your first workspace' })).not.toBeNull()
  act(() => workspacesUi.set({ dialog: null }))
})

const manage = (at: ReturnType<typeof fixture>, given: WorkspacesOverview = overview, here: WorkspaceState | null = local) => {
  const close = vi.fn()
  const view = render(<ManageWorkspaces workspaces={at.workspaces} overview={given} here={here} onClose={close} onConnect={() => {}} />)
  return { close, view }
}

it('opens security key setup from the current paired workspace and says where it opened', async () => {
  const at = fixture()
  const enrollApprovalKey = vi.fn(async () => {})
  const here: WorkspaceState = { ...remote, current: { kind: 'https', workspace: paired } }
  const workspaces = { ...at.workspaces, enrollApprovalKey }
  const result = manage({ ...at, workspaces }, { ...overview, workspaces: [paired] }, here)
  await userEvent.click(await screen.findByRole('button', { name: 'Secure server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Set up a security key…' }))
  expect(enrollApprovalKey).toHaveBeenCalledOnce()
  expect(await screen.findByText('Finish setting up the key in your browser.')).not.toBeNull()
  expect(result.close).not.toHaveBeenCalled()
})

it('says why a security key couldn’t be set up, under the workspace, and tries again from there', async () => {
  const at = fixture()
  const enrollApprovalKey = vi.fn(async () => {}).mockRejectedValueOnce(new Error('The workspace didn’t answer.'))
  const here: WorkspaceState = { ...remote, current: { kind: 'https', workspace: paired } }
  const workspaces = { ...at.workspaces, enrollApprovalKey }
  manage({ ...at, workspaces }, { ...overview, workspaces: [paired] }, here)
  await userEvent.click(await screen.findByRole('button', { name: 'Secure server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Set up a security key…' }))
  expect((await screen.findByRole('alert')).textContent).toContain('The workspace didn’t answer.')
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
  expect(enrollApprovalKey).toHaveBeenCalledTimes(2)
  expect(await screen.findByText('Finish setting up the key in your browser.')).not.toBeNull()
})

it('shows each workspace by its projects, live while its window is connected, and opens one there', async () => {
  const at = fixture()
  const { close } = manage(at)
  const dialog = await screen.findByRole('dialog', { name: 'Workspaces' })
  expect(within(dialog).getByText('This computer')).not.toBeNull()
  expect(within(dialog).getByText('2 running, needs you')).not.toBeNull()
  expect(within(dialog).getByText('Open')).not.toBeNull()
  await userEvent.click(within(dialog).getByRole('button', { name: /ledger/ }))
  expect(at.workspaces.open).toHaveBeenCalledExactlyOnceWith(workspace.id, 'prj_ledger')
  expect(close).toHaveBeenCalledOnce()
})

it('offers New project after each workspace’s projects, opening that workspace’s window on it', async () => {
  const at = fixture()
  const { close } = manage(at)
  const dialog = await screen.findByRole('dialog', { name: 'Workspaces' })
  const [here, there] = within(dialog).getAllByRole('button', { name: 'New project' })
  await userEvent.click(there!)
  await waitFor(() => expect(at.workspaces.openNew).toHaveBeenCalledExactlyOnceWith(workspace.id))
  expect(close).toHaveBeenCalledOnce()
  await userEvent.click(here!)
  await waitFor(() => expect(at.workspaces.openNew).toHaveBeenLastCalledWith('local'))
  expect(at.workspaces.open).not.toHaveBeenCalled()
})

it('manages paired workspaces by their origin and offers a new pairing instead of SSH edits', async () => {
  const at = fixture()
  manage(at, { ...overview, workspaces: [paired] })
  expect(await screen.findByText(paired.https!.origin)).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Secure server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Edit connection' }))
  expect(screen.queryByLabelText('SSH host')).toBeNull()
  expect(screen.getByText(paired.workspaceId)).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Pair a new connection…' }))
  expect(workspacesUi.get().dialog).toBe('connect')
  expect(at.workspaces.change).not.toHaveBeenCalled()
  act(() => workspacesUi.set({ dialog: null }))
})

it('shows a resting workspace’s projects quietly, as last read, with when it was last opened', async () => {
  const at = fixture()
  manage(at, {
    ...overview,
    opened: { [workspace.id]: Date.now() - 40 * 60_000 },
    windows: { local: 'local' },
    projects: {
      ...overview.projects,
      [workspace.workspaceId]: { live: false, list: [{ id: 'prj_ledger', name: 'ledger', ink: 'moss', working: 0, yours: 0 }] },
    },
  })
  const ledger = await screen.findByRole('button', { name: 'ledger' })
  expect(ledger.textContent).toBe('ledger')
  expect(screen.getByText('40 minutes ago')).not.toBeNull()
})

it('forgets a workspace at once, and Undo puts it back', async () => {
  const at = fixture()
  manage(at)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Forget' }))
  expect(screen.queryByText('My server')).toBeNull()
  expect(at.workspaces.forget).toHaveBeenCalledExactlyOnceWith(workspace.id)
  expect(screen.getByText('Forgot My server.')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
  expect(screen.getByText('My server')).not.toBeNull()
  await waitFor(() => expect(at.workspaces.restore).toHaveBeenCalledExactlyOnceWith(workspace.id))
})

it('closes Manage workspaces at once on project press but waits for Undo to finish before opening the restored connection', async () => {
  const at = fixture()
  const restoring = later<void>()
  at.workspaces.restore.mockImplementation(() => restoring.promise)
  const { close } = manage(at)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Forget' }))
  await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
  await userEvent.click(screen.getByRole('button', { name: /ledger/ }))
  expect(close).toHaveBeenCalledOnce()
  expect(at.workspaces.open).not.toHaveBeenCalled()
  await act(async () => restoring.resolve(undefined))
  await waitFor(() => expect(at.workspaces.open).toHaveBeenCalledExactlyOnceWith(workspace.id, 'prj_ledger'))
})

it('renames a workspace in place, at once, and puts the old name back where main refuses it', async () => {
  const at = fixture()
  at.workspaces.rename.mockRejectedValueOnce(new Error('Give the workspace a name of at most 120 characters, without control characters.'))
  manage(at)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
  const field = await screen.findByLabelText('Name')
  await userEvent.clear(field)
  await userEvent.type(field, 'Hetzner box{Enter}')
  expect(at.workspaces.rename).toHaveBeenCalledExactlyOnceWith(workspace.id, 'Hetzner box')
  expect((await screen.findByRole('alert')).textContent).toContain('120 characters')
  expect(screen.getByText('My server')).not.toBeNull()
})

it('keeps a changed connection only where the check finds the same workspace, and offers another workspace as a new one', async () => {
  const at = fixture()
  manage(at)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Edit connection' }))
  const field = await screen.findByLabelText('SSH host')
  await userEvent.clear(field)
  await userEvent.type(field, 'root@fixture.example.com{Enter}')
  expect(await screen.findByText('Same workspace as before')).not.toBeNull()
  expect(at.workspaces.change).toHaveBeenCalledExactlyOnceWith(workspace.id, 'opaque-confirmation')
  at.workspaces.inspect.mockResolvedValueOnce({
    ...checked,
    checkId: 'other-check',
    workspaceId: `home_${'9'.repeat(32)}`,
    target: 'other-box',
  })
  await userEvent.clear(field)
  await userEvent.type(field, 'other-box{Enter}')
  expect(await screen.findByText('other-box has a different workspace. My server stays on fixture.')).not.toBeNull()
  expect(at.workspaces.change).toHaveBeenCalledOnce()
  await userEvent.click(screen.getByRole('button', { name: 'Save as a new workspace' }))
  expect(at.workspaces.save).toHaveBeenCalledExactlyOnceWith('other-check', 'other-box')
})

it('removes desktop-local capabilities from a remote window without calling native helpers', async () => {
  const original = fakeHost({ dictation: {} as NonNullable<Host['dictation']> })
  const localHost = hostForWorkspace(original, local)
  expect(localHost).toBe(original)
  const host = hostForWorkspace(original, remote)
  expect(host.pages).toBeUndefined()
  expect(host.canvases).toBeUndefined()
  await expect(host.pickFolder()).rejects.toThrow('not available')
  await expect(host.attachPasted()).rejects.toThrow('not available')
  expect(original.pickFolder).not.toHaveBeenCalled()
  // What works on this computer whatever workspace the window is on stays: dictation. Its clipboard's tokens don't.
  expect(host.dictation).toBe(original.dictation)
  expect(await host.clipboardToken()).toBeNull()
  expect(original.clipboardToken).not.toHaveBeenCalled()
  // A file added to a message says why it isn't, where the window has it, in words: pictures go, files don't yet.
  const file = await host.attach(new File(['# notes'], 'notes.md'))
  expect(file).toEqual({ ok: false, name: 'notes.md', why: 'elsewhere' })
  expect(file !== null && !file.ok ? refusedText(file) : null).toBe(
    'notes.md wasn’t added: a message to a workspace on another computer carries pictures, not files, for now.',
  )
  expect(original.attach).not.toHaveBeenCalled()
})
it('catches a fast port while metadata is pending, and cleans listeners after a connection failure', async () => {
  const at = fixture()
  const host = { ...fakeHost(), workspaces: at.workspaces }
  const initial = later<WorkspaceState>()
  at.workspaces.state.mockReturnValueOnce(initial.promise).mockResolvedValue(remote)
  const target = new EventTarget()
  const port = {} as MessagePort
  const opening = receiveWorkspaceConnection(host, target as unknown as Window)
  target.dispatchEvent(new MessageEvent('message', { data: 'althar:port', ports: [port] }))
  initial.resolve(remote)
  expect(await opening).toEqual({ port, workspace: remote })
  expect(at.listeners.size).toBe(0)
  at.workspaces.state.mockResolvedValue(remote)
  const failing = receiveWorkspaceConnection(host, target as unknown as Window)
  at.emit({ ...remote, connection: 'disconnected', problem: 'Lost SSH' })
  await expect(failing).rejects.toThrow('Lost SSH')
  expect(at.listeners.size).toBe(0)
})

it('fails startup on disconnect even if the initial metadata read never answers', async () => {
  const at = fixture()
  at.workspaces.state.mockReturnValue(new Promise(() => {}))
  const target = new EventTarget()
  const opening = receiveWorkspaceConnection({ ...fakeHost(), workspaces: at.workspaces }, target as unknown as Window)
  at.emit({ ...remote, connection: 'disconnected', problem: 'Host went away' })
  await expect(opening).rejects.toThrow('Host went away')
  expect(at.listeners.size).toBe(0)
})

it('shows the connecting route before a remote API is ready, then offers retry and closing without local helpers', async () => {
  const at = fixture()
  at.workspaces.state.mockResolvedValue({ ...remote, connection: 'connecting' })
  const host = fakeHost()
  const view = render(<WorkspaceOpening host={host} workspaces={at.workspaces} workspace={workspace} problem={null} />)
  expect(screen.getByText('Connecting over SSH…')).not.toBeNull()
  expect(screen.getByText('fixture')).not.toBeNull()
  at.workspaces.reconnect.mockRejectedValueOnce(new Error('Still offline'))
  view.rerender(<WorkspaceOpening host={host} workspaces={at.workspaces} workspace={workspace} problem="The host is offline." />)
  expect(screen.getByRole('alert').textContent).toContain('The host is offline.')
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
  expect(at.workspaces.reconnect).toHaveBeenCalledOnce()
  // Back to the window it took the place of: main closes it where it opened apart.
  await userEvent.click(screen.getByRole('button', { name: 'Go back' }))
  expect(host.window).toHaveBeenCalledExactlyOnceWith('back')
  expect(host.pickFolder).not.toHaveBeenCalled()
})

it('names HTTPS in the opening screen without inventing SSH connection settings', async () => {
  const at = fixture()
  at.workspaces.state.mockResolvedValue({ current: { kind: 'https', workspace: paired }, connection: 'connecting' })
  render(<WorkspaceOpening host={fakeHost()} workspaces={at.workspaces} workspace={paired} problem={null} />)
  expect(screen.getByText('Connecting securely…')).not.toBeNull()
  expect(screen.getByText(paired.https!.origin)).not.toBeNull()
  expect(screen.queryByText('Connecting over SSH…')).toBeNull()
})

it('reports the project snapshot and live attention counts, and sends only changed glances to main', async () => {
  const at = fixture()
  const call = {
    id: 'ask_1',
    kind: 'permission' as const,
    title: 'Publish',
    reason: 'Publishing asks.',
    command: 'npm publish',
    stuck: null,
    createdAt: '2026-10-07T09:10:00.000Z',
    projectId: project.id,
    taskId: null,
    threadId: 'coordinator',
    taskTitle: null,
    taskSlug: null,
  }
  const second = { ...project, id: 'p2', name: 'second', ink: 'moss' as const, working: 0 }
  const { client } = fakeClient({
    listProjects: vi.fn(async () => ({ cursor: 3, projects: [{ ...project, working: 2 }, second] })),
    getHome: vi.fn(async () => snapshot({ calls: [call] })),
    // Where their code is is told too: none here, for what this test is about.
    getRepositories: vi.fn(async () => []),
  })
  const services = servicesFor(client, fakeHost({ workspaces: at.workspaces }))
  render(
    <ServicesProvider value={services}>
      <WorkspaceReport />
    </ServicesProvider>,
  )
  await waitFor(() =>
    expect(at.workspaces.report).toHaveBeenLastCalledWith([
      { id: project.id, name: project.name, ink: project.ink, working: 2, yours: 1 },
      { id: second.id, name: second.name, ink: second.ink, working: 0, yours: 0 },
    ]),
  )
  const before = at.workspaces.report.mock.calls.length
  act(() => {
    services.cache.setQueryData(reads(client).projects().queryKey, { cursor: 4, projects: [{ ...project, working: 2 }, { ...second }] })
  })
  await act(async () => {})
  expect(at.workspaces.report).toHaveBeenCalledTimes(before)
  act(() => {
    services.cache.setQueryData(reads(client).projects().queryKey, { cursor: 5, projects: [{ ...project, working: 3 }] })
  })
  await waitFor(() =>
    expect(at.workspaces.report).toHaveBeenLastCalledWith([{ id: project.id, name: project.name, ink: project.ink, working: 3, yours: 1 }]),
  )
})

it('tells main where this computer’s projects’ code is, by each one’s page on its host, and nothing of another workspace’s', async () => {
  const at = fixture()
  const repositories = await fakeClient().client.getRepositories({ projectId: project.id })
  const { client } = fakeClient({ listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })) })
  render(
    <ServicesProvider value={servicesFor(client, fakeHost({ workspaces: at.workspaces }))}>
      <WorkspaceReport />
    </ServicesProvider>,
  )
  const pages = repositories.flatMap((one) => (one.host?.url?.startsWith('https://') === true ? [one.host.url] : []))
  expect(pages.length).toBeGreaterThan(0)
  await waitFor(() => expect(at.workspaces.report.mock.lastCall?.[0]?.[0]?.remotes?.map((one: { url: string }) => one.url)).toEqual(pages))
  cleanup()
  // A window on another computer's workspace: its projects are there already, and their code isn't asked for.
  const away = fixture()
  const remote = fakeClient({ listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })), connection: remoteConnection() })
  render(
    <ServicesProvider value={servicesFor(remote.client, fakeHost({ workspaces: away.workspaces }))}>
      <WorkspaceReport />
    </ServicesProvider>,
  )
  await waitFor(() => expect(away.workspaces.report).toHaveBeenCalled())
  expect(away.workspaces.report.mock.lastCall?.[0]?.[0]?.remotes).toBeUndefined()
  expect(remote.client.getRepositories).not.toHaveBeenCalled()
})

it('does not publish an unread project list, and reports an empty workspace without asking for a task snapshot', async () => {
  const at = fixture()
  const waiting = later<{ cursor: number; projects: (typeof project)[] }>()
  const { client } = fakeClient({ listProjects: vi.fn(() => waiting.promise) })
  const services = servicesFor(client, fakeHost({ workspaces: at.workspaces }))
  render(
    <ServicesProvider value={services}>
      <WorkspaceReport />
    </ServicesProvider>,
  )
  expect(at.workspaces.report).not.toHaveBeenCalled()
  expect(client.getHome).not.toHaveBeenCalled()
  await act(async () => waiting.resolve({ cursor: 1, projects: [] }))
  await waitFor(() => expect(at.workspaces.report).toHaveBeenCalledExactlyOnceWith([]))
  expect(windowReadsOfHome(client)).toEqual([])
})

it('allows the same project reporting component without a native workspaces bridge', async () => {
  const { client } = fakeClient()
  const services = servicesFor(client, fakeHost())
  render(
    <ServicesProvider value={services}>
      <WorkspaceReport />
    </ServicesProvider>,
  )
  await waitFor(() => expect(client.getHome).toHaveBeenCalled())
})

it('keeps a newer overview event when an old read completes, and stops listening on unmount', async () => {
  const at = fixture()
  const initial = later<WorkspacesOverview>()
  at.workspaces.overview.mockReturnValueOnce(initial.promise)
  const hook = renderHook(() => useWorkspacesOverview(at.workspaces))
  expect(hook.result.current).toBeNull()
  const next = { ...overview, workspaces: [{ ...workspace, name: 'Renamed elsewhere' }] }
  act(() => at.tell(next))
  await act(async () => initial.resolve(overview))
  expect(hook.result.current).toBe(next)
  hook.unmount()
  act(() => at.tell(overview))
  expect(hook.result.current).toBe(next)
})

it('stays usable without a native workspaces bridge or when its initial state read fails', async () => {
  const absent = renderHook(() => useWorkspaceState(undefined))
  expect(absent.result.current).toBeNull()
  absent.unmount()
  const at = fixture()
  at.workspaces.state.mockRejectedValueOnce(new Error('Window closed'))
  const hook = renderHook(() => useWorkspaceState(at.workspaces))
  await act(async () => {})
  expect(hook.result.current).toBeNull()
  act(() => at.emit(local))
  expect(hook.result.current).toBe(local)
  hook.unmount()
  expect(at.listeners.size).toBe(0)
})

it.each([
  [undefined, 'Not opened yet'],
  [0, 'Just now'],
  [3, '3 minutes ago'],
  [60, 'An hour ago'],
  [120, '2 hours ago'],
  [25 * 60, 'Yesterday'],
  [3 * 24 * 60, '3 days ago'],
  [-10, 'Just now'],
] as const)('describes when a workspace was last opened (%s minutes) as %s', (minutes, words) => {
  const now = Date.UTC(2026, 10, 17, 12)
  expect(openedAgo(minutes === undefined ? undefined : now - minutes * 60_000, now)).toBe(words)
})

it('keeps public workspace keys stable and describes connection status independently of saved connection ids', () => {
  expect(keyOf('local')).toBe('local')
  expect(keyOf({ id: 'local', workspaceId: workspace.workspaceId })).toBe('local')
  expect(keyOf(workspace)).toBe(workspace.workspaceId)
  expect(keyOf({ id: 'legacy' })).toBe('legacy')
  expect(livenessOf(null, 'local')).toBe('live')
  expect(livenessOf(null, workspace)).toBe('rest')
  for (const [connection, status] of [
    ['connected', 'live'],
    ['connecting', 'connecting'],
    ['disconnected', 'down'],
    ['local', 'rest'],
  ] as const)
    expect(livenessOf({ ...overview, windows: { [workspace.workspaceId]: connection } }, workspace)).toBe(status)
  expect(workspaceProblem(new Error("Error invoking remote method 'althar:workspaces-connect': Error: Host is offline"))).toBe(
    'Host is offline',
  )
  expect(workspaceProblem(new Error('Still offline'))).toBe('Still offline')
  expect(workspaceProblem(null)).toContain('could not be changed')
})

it('keeps malformed or expired pairing codes out of a connection, and accepts a replacement code', async () => {
  const at = fixture()
  const pair = vi.fn(async () => {})
  const pairingInfo = vi.fn(async () => ({
    origin: 'https://replacement.test',
    workspaceId: workspace.workspaceId,
    expiresAt: Number.MAX_SAFE_INTEGER,
  }))
  pairingInfo.mockRejectedValueOnce(new Error('This pairing code expired.'))
  render(<ConnectWorkspace workspaces={{ ...at.workspaces, pair, pairingInfo }} onClose={() => {}} />)
  await userEvent.type(screen.getByLabelText('Pairing code'), 'x')
  expect((await screen.findByRole('alert')).textContent).toContain('expired')
  expect(screen.getByRole('button', { name: 'Pair and open' }).getAttribute('disabled')).not.toBeNull()
  expect(pair).not.toHaveBeenCalled()
  await userEvent.clear(screen.getByLabelText('Pairing code'))
  await userEvent.type(screen.getByLabelText('Pairing code'), 'new-code')
  expect(await screen.findByText('https://replacement.test')).not.toBeNull()
  await userEvent.clear(screen.getByLabelText('Name'))
  await userEvent.type(screen.getByLabelText('Name'), 'My VPS')
  expect(screen.queryByRole('alert')).toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Pair and open' }))
  await waitFor(() => expect(pair).toHaveBeenCalledExactlyOnceWith('new-code', 'My VPS'))
})

it('retains the private pairing code and name on failure, shows busy immediately, and retries explicitly', async () => {
  const at = fixture()
  let reject!: (error: Error) => void
  const pending = new Promise<void>((_resolve, refuse) => {
    reject = refuse
  })
  const pair = vi.fn(async () => {}).mockImplementationOnce(() => pending)
  const close = vi.fn()
  const pairingInfo = vi.fn(async () => ({
    origin: 'https://home.test',
    workspaceId: workspace.workspaceId,
    expiresAt: Number.MAX_SAFE_INTEGER,
  }))
  render(<ConnectWorkspace workspaces={{ ...at.workspaces, pair, pairingInfo }} onClose={close} />)
  await userEvent.type(screen.getByLabelText('Pairing code'), 'same-code')
  await screen.findByText('https://home.test')
  await userEvent.clear(screen.getByLabelText('Name'))
  await userEvent.type(screen.getByLabelText('Name'), 'My VPS')
  await userEvent.click(screen.getByRole('button', { name: 'Pair and open' }))
  expect(screen.getByLabelText('Pairing code').getAttribute('disabled')).not.toBeNull()
  expect(screen.getByLabelText('Name').getAttribute('disabled')).not.toBeNull()
  await act(async () => reject(new Error('Unlock the keyring.')))
  expect((await screen.findByRole('alert')).textContent).toContain('Unlock the keyring')
  expect((screen.getByLabelText('Pairing code') as HTMLInputElement).value).toBe('same-code')
  expect((screen.getByLabelText('Name') as HTMLInputElement).value).toBe('My VPS')
  expect(close).not.toHaveBeenCalled()
  await userEvent.click(screen.getByRole('button', { name: 'Pair and open' }))
  await waitFor(() => expect(close).toHaveBeenCalledOnce())
  expect(pair).toHaveBeenNthCalledWith(2, 'same-code', 'My VPS')
})

it('cancels an in-flight pairing when the dialog closes and ignores its late reply', async () => {
  const at = fixture()
  const waiting = later<void>()
  const close = vi.fn()
  const pair = vi.fn(() => waiting.promise)
  const pairingInfo = vi.fn(async () => ({
    origin: 'https://home.test',
    workspaceId: workspace.workspaceId,
    expiresAt: Number.MAX_SAFE_INTEGER,
  }))
  const view = render(<ConnectWorkspace workspaces={{ ...at.workspaces, pair, pairingInfo }} onClose={close} />)
  await userEvent.type(screen.getByLabelText('Pairing code'), 'pending-code')
  await screen.findByText('https://home.test')
  await userEvent.click(screen.getByRole('button', { name: 'Pair and open' }))
  await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  view.unmount()
  await act(async () => waiting.resolve(undefined))
  expect(close).toHaveBeenCalledOnce()
  expect(at.workspaces.cancelCheck).toHaveBeenCalled()
})

it('brings a workspace back after Forget fails and does not pretend it was removed', async () => {
  const at = fixture()
  at.workspaces.forget.mockRejectedValueOnce(new Error('Saved connections are read-only.'))
  manage(at)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Forget' }))
  expect((await screen.findByRole('alert')).textContent).toContain('read-only')
  expect(screen.getByText('My server')).not.toBeNull()
  expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull()
})

it('keeps a failed Undo forgotten after the committed removal is reported', async () => {
  const at = fixture()
  at.workspaces.restore.mockRejectedValueOnce(new Error('The connection key could not be restored.'))
  const { view } = manage(at)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Forget' }))
  view.rerender(
    <ManageWorkspaces
      workspaces={at.workspaces}
      overview={{ ...overview, workspaces: [] }}
      here={local}
      onClose={() => {}}
      onConnect={() => {}}
    />,
  )
  await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
  expect((await screen.findByRole('alert')).textContent).toContain('could not be restored')
  expect(screen.queryByText('My server')).toBeNull()
})

it('preserves the order of Forget, Undo and Forget again while persistence is held', async () => {
  const at = fixture()
  const writing = later<void>()
  const restoring = later<void>()
  const order: string[] = []
  at.workspaces.forget
    .mockImplementationOnce(() => {
      order.push('forget')
      return writing.promise
    })
    .mockImplementation(async () => {
      order.push('forget')
    })
  at.workspaces.restore.mockImplementation(() => {
    order.push('restore')
    return restoring.promise
  })
  manage(at)
  const forget = async () => {
    await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Forget' }))
  }
  await forget()
  await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
  await forget()
  expect(order).toEqual(['forget'])
  await act(async () => writing.resolve(undefined))
  expect(order).toEqual(['forget', 'restore'])
  await act(async () => restoring.resolve(undefined))
  await waitFor(() => expect(order).toEqual(['forget', 'restore', 'forget']))
  expect(screen.queryByText('My server')).toBeNull()
})

it('cancels a rename on Escape and ignores an empty name on blur', async () => {
  const at = fixture()
  const { close } = manage(at)
  const rename = async () => {
    await userEvent.click(screen.getByRole('button', { name: 'My server, more' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
  }
  await rename()
  await userEvent.type(await screen.findByLabelText('Name'), 'discard{Escape}')
  expect(at.workspaces.rename).not.toHaveBeenCalled()
  expect(close).not.toHaveBeenCalled()
  await rename()
  await userEvent.clear(await screen.findByLabelText('Name'))
  await userEvent.click(screen.getByRole('heading', { name: 'Workspaces' }))
  expect(at.workspaces.rename).not.toHaveBeenCalled()
  expect(screen.getByText('My server')).not.toBeNull()
})

it('settles an optimistic rename when main reports it and opens this computer’s own project on its workspace', async () => {
  const at = fixture()
  const { view, close } = manage(at)
  await userEvent.click(screen.getByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
  const name = await screen.findByLabelText('Name')
  await userEvent.clear(name)
  await userEvent.type(name, 'Saved server{Enter}')
  view.rerender(
    <ManageWorkspaces
      workspaces={at.workspaces}
      overview={{ ...overview, workspaces: [{ ...workspace, name: 'Saved server' }] }}
      here={local}
      onClose={close}
      onConnect={() => {}}
    />,
  )
  expect(screen.getByText('Saved server')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: /althar/ }))
  await waitFor(() => expect(at.workspaces.open).toHaveBeenCalledExactlyOnceWith('local', 'prj_althar'))
})

it.each(['connecting', 'disconnected', 'connected'] as const)(
  'shows a saved workspace as %s while its projects have not been read',
  async (connection) => {
    const at = fixture()
    manage(at, { ...overview, windows: { [workspace.workspaceId]: connection }, projects: {} }, null)
    expect(
      screen.getByText(connection === 'connecting' ? 'Connecting…' : connection === 'disconnected' ? 'Disconnected' : 'Open'),
    ).not.toBeNull()
    expect(screen.getByText('Open it to see its projects here.')).not.toBeNull()
    expect(screen.getByText('Its projects show here once a window on it opens.')).not.toBeNull()
  },
)

it('offers New project on an empty shelf, opening that workspace’s window on its welcome, and Connect a workspace without a folder', async () => {
  const at = fixture()
  const connect = vi.fn()
  render(
    <ManageWorkspaces
      workspaces={at.workspaces}
      overview={{ ...overview, projects: { local: { live: true, list: [] }, [workspace.workspaceId]: { live: true, list: [] } } }}
      here={local}
      onClose={() => {}}
      onConnect={connect}
    />,
  )
  expect(screen.getAllByText('No projects yet.')).toHaveLength(2)
  const [here, there] = screen.getAllByRole('button', { name: 'New project' })
  await userEvent.click(there!)
  await waitFor(() => expect(at.workspaces.open).toHaveBeenCalledWith(workspace.id, undefined))
  expect(here).toBeDefined()
  await userEvent.click(screen.getByRole('button', { name: 'Connect a workspace' }))
  expect(connect).toHaveBeenCalledOnce()
})

it.each([
  [0, 1, 'Needs you'],
  [0, 0, 'Nothing running'],
  [3, 0, '3 running'],
] as const)('reports a live project with %s working and %s waiting as %s', (working, yours, words) => {
  const at = fixture()
  manage(at, {
    ...overview,
    projects: { [workspace.workspaceId]: { live: true, list: [{ id: 'p', name: 'A project', ink: 'clay', working, yours }] } },
  })
  expect(screen.getByText(words)).not.toBeNull()
})

it('keeps a stale workspace-menu selection from becoming an unhandled native rejection', async () => {
  const at = fixture()
  at.workspaces.open.mockRejectedValueOnce(new Error('This saved workspace was forgotten.'))
  render(
    <>
      <Bar workspaces={at.workspaces} />
      <WorkspaceConnections host={{ ...fakeHost(), workspaces: at.workspaces }} />
    </>,
  )
  await userEvent.click(await screen.findByRole('button', { name: 'This Mac. Computers' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'My server' }))
  await waitFor(() => expect(at.workspaces.open).toHaveBeenCalledExactlyOnceWith(workspace.id))
  // Why it couldn't go there, at the top of the menu opened again; the window as it was.
  expect((await screen.findByRole('alert')).textContent).toBe('This saved workspace was forgotten.')
  expect(screen.getByRole('button', { name: 'This Mac. Computers' })).not.toBeNull()
  await userEvent.keyboard('{Escape}')
  await userEvent.click(screen.getByRole('button', { name: 'This Mac. Computers' }))
  expect(screen.queryByRole('alert')).toBeNull()
})

it('opens management through the native Workspaces action before a chip is mounted and lets the person connect another workspace', async () => {
  const at = fixture()
  const opened = new Set<() => void>()
  const workspaces = {
    ...at.workspaces,
    onOpen: (listener: () => void) => {
      opened.add(listener)
      return () => void opened.delete(listener)
    },
  }
  const view = render(<WorkspaceConnections host={{ ...fakeHost(), workspaces }} />)
  await act(async () => {})
  act(() => {
    for (const listener of opened) listener()
  })
  const dialog = await screen.findByRole('dialog', { name: 'Workspaces' })
  await userEvent.click(within(dialog).getByRole('button', { name: 'Connect a workspace' }))
  expect(await screen.findByRole('dialog', { name: 'Connect a workspace' })).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  view.unmount()
  expect(opened.size).toBe(0)
})

it('renders no connection controls without a native workspaces bridge', () => {
  const view = render(<WorkspaceConnections host={fakeHost()} />)
  expect(view.container.textContent).toBe('')
})

it.each([false, true])(
  'keeps the correct saved target after a connection edit fails (another window changed it: %s)',
  async (changedElsewhere) => {
    const at = fixture()
    let refuse!: (error: Error) => void
    at.workspaces.change.mockImplementationOnce(
      () =>
        new Promise<void>((_resolve, reject) => {
          refuse = reject
        }),
    )
    const { view } = manage(at)
    await userEvent.click(screen.getByRole('button', { name: 'My server, more' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Edit connection' }))
    const field = await screen.findByLabelText('SSH host')
    await userEvent.clear(field)
    await userEvent.type(field, 'new-host{Enter}')
    await screen.findByText('Same workspace as before')
    if (changedElsewhere)
      view.rerender(
        <ManageWorkspaces
          workspaces={at.workspaces}
          overview={{ ...overview, workspaces: [{ ...workspace, ssh: { target: 'external-host' } }] }}
          here={local}
          onClose={() => {}}
          onConnect={() => {}}
        />,
      )
    await act(async () => refuse(new Error('The connection could not be saved.')))
    expect((await screen.findByRole('alert')).textContent).toContain('could not be saved')
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect((screen.getByLabelText('SSH host') as HTMLInputElement).value).toBe(changedElsewhere ? 'external-host' : 'fixture')
    expect(screen.queryByRole('alert')).toBeNull()
  },
)

it('keeps the original workspace when saving another checked workspace fails', async () => {
  const at = fixture()
  at.workspaces.inspect.mockResolvedValueOnce({ ...checked, workspaceId: `home_${'9'.repeat(32)}`, target: 'other-host' })
  at.workspaces.save.mockRejectedValueOnce(new Error('Saved connections are full.'))
  manage(at)
  await userEvent.click(screen.getByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Edit connection' }))
  const field = await screen.findByLabelText('SSH host')
  await userEvent.clear(field)
  await userEvent.type(field, 'other-host{Enter}')
  await userEvent.click(await screen.findByRole('button', { name: 'Save as a new workspace' }))
  expect((await screen.findByRole('alert')).textContent).toContain('connections are full')
  expect((screen.getByLabelText('SSH host') as HTMLInputElement).value).toBe('fixture')
  expect(screen.getByText('My server')).not.toBeNull()
  expect(at.workspaces.change).not.toHaveBeenCalled()
})

it('closes an early port when the final workspace state is not authenticated', async () => {
  const at = fixture()
  at.workspaces.state
    .mockResolvedValueOnce({ ...remote, connection: 'connecting' })
    .mockResolvedValueOnce({ ...remote, identity: undefined })
  const postMessage = vi.fn()
  const port = { postMessage } as unknown as MessagePort
  const target = new EventTarget()
  const opening = receiveWorkspaceConnection({ ...fakeHost(), workspaces: at.workspaces }, target as unknown as Window)
  target.dispatchEvent(new MessageEvent('message', { data: 'althar:port', ports: [port] }))
  await expect(opening).rejects.toThrow('verified connection')
  expect(postMessage).toHaveBeenCalledWith([1])
  expect(at.listeners.size).toBe(0)
})

it('receives a local runtime without a native workspaces bridge', async () => {
  const port = {} as MessagePort
  const target = new EventTarget()
  const opening = receiveWorkspaceConnection(fakeHost(), target as unknown as Window)
  target.dispatchEvent(new MessageEvent('message', { data: 'althar:port', ports: [port] }))
  expect(await opening).toEqual({ port, workspace: local })
})

it.each([false, true])('bounds startup when a runtime never sends its port (remote: %s)', async (away) => {
  vi.useFakeTimers()
  try {
    const at = fixture()
    at.workspaces.state.mockResolvedValue(away ? remote : local)
    const opening = receiveWorkspaceConnection({ ...fakeHost(), workspaces: at.workspaces }, new EventTarget() as unknown as Window)
    const failure = expect(opening).rejects.toThrow(away ? 'service and network' : 'runtime didn’t start')
    await vi.advanceTimersByTimeAsync(away ? 60_000 : 15_000)
    await failure
    expect(at.listeners.size).toBe(0)
  } finally {
    vi.useRealTimers()
  }
})

function RemoteStart({ onNew = () => {} }: { onNew?: () => void }) {
  const model = useStart()
  return (
    <StartView
      model={model}
      accounts={useAccountSignIn(model)}
      onProject={() => {}}
      onNew={onNew}
      home={() => <p>Projects on the remote workspace</p>}
    />
  )
}

it.each([remote, { current: { kind: 'https' as const, workspace: paired }, connection: 'connected' as const }])(
  'names an empty remote workspace, then opens its projects without running local onboarding (%s)',
  async (here) => {
    const at = fixture()
    at.workspaces.state.mockResolvedValue(here)
    const listed = later<{ cursor: number; projects: (typeof project)[] }>()
    const { client } = fakeClient({
      connection: {
        identity: remote.identity!,
        hostDeviceId: checked.hostDeviceId,
        apiVersion: API_VERSION,
        appVersion: 'test',
        positions: { workspaceId: workspace.workspaceId, logs: [{ log: workspace.workspaceId, sequence: 0, checkpoint: null }] },
        calls: SOCKET_CALLS,
      },
      listProjects: vi.fn(() => listed.promise),
    })
    const host = fakeHost({ workspaces: at.workspaces })
    // As the window makes them on another computer's workspace: its folders are the workspace's.
    const services = servicesFor(client, foldersOnWorkspace(host, client))
    // A local welcome left on show must not replace the remote host’s first screen.
    welcome.begin()
    render(
      <ServicesProvider value={services}>
        <RemoteStart />
      </ServicesProvider>,
    )
    expect(screen.queryByText('Projects on the remote workspace')).toBeNull()
    expect(screen.queryByRole('heading', { name: /^This is/ })).toBeNull()
    await act(async () => listed.resolve({ cursor: 0, projects: [] }))
    const name = here.current.kind === 'local' ? '' : here.current.workspace.name
    expect(await screen.findByRole('heading', { name: `This is ${name}` })).not.toBeNull()
    // What the workspace found on its own disk, never this computer's.
    await waitFor(() => expect(client.findWorkspaceFolders).toHaveBeenCalled())
    expect(host.findRepositories).not.toHaveBeenCalled()
    expect(host.pickFolders).not.toHaveBeenCalled()
    act(() => {
      services.cache.setQueryData(reads(client).projects().queryKey, { cursor: 1, projects: [project] })
    })
    expect(await screen.findByText('Projects on the remote workspace')).not.toBeNull()
    expect(screen.queryByRole('heading', { name: /^This is/ })).toBeNull()
  },
)

it('rolls back a refused Forget and a refused Undo, keeping the error visible', async () => {
  const at = fixture()
  at.workspaces.forget.mockRejectedValueOnce(new Error('Cannot forget'))
  const { view } = manage(at)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Forget' }))
  expect((await screen.findByRole('alert')).textContent).toContain('Cannot forget')
  expect(screen.getByText('My server')).not.toBeNull()
  expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull()
  view.unmount()
  at.workspaces.restore.mockRejectedValueOnce(new Error('Undo expired'))
  const next = manage(at)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Forget' }))
  next.view.rerender(
    <ManageWorkspaces
      workspaces={at.workspaces}
      overview={{ ...overview, workspaces: [] }}
      here={local}
      onClose={() => {}}
      onConnect={() => {}}
    />,
  )
  await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
  expect((await screen.findByRole('alert')).textContent).toContain('Undo expired')
  expect(screen.queryByText('My server')).toBeNull()
})

it('keeps renames on blur, cancels with Escape, ignores blank names and settles an acknowledged rename', async () => {
  const at = fixture()
  const { view } = manage(at)
  const rename = async () => {
    await userEvent.click(screen.getByRole('button', { name: /, more/ }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    return screen.findByLabelText('Name')
  }
  const field = await rename()
  await userEvent.type(field, 'New name{Escape}')
  expect(screen.getByText(workspace.name)).not.toBeNull()
  expect(at.workspaces.rename).not.toHaveBeenCalled()
  await userEvent.clear(await rename())
  await userEvent.keyboard('{Enter}')
  expect(at.workspaces.rename).not.toHaveBeenCalled()
  const production = await rename()
  await userEvent.clear(production)
  await userEvent.type(production, 'Production')
  await userEvent.tab()
  expect(at.workspaces.rename).toHaveBeenCalledExactlyOnceWith(workspace.id, 'Production')
  expect(screen.getByText('Production')).not.toBeNull()
  view.rerender(
    <ManageWorkspaces
      workspaces={at.workspaces}
      overview={{ ...overview, workspaces: [{ ...workspace, name: 'Production' }] }}
      here={local}
      onClose={() => {}}
      onConnect={() => {}}
    />,
  )
  expect(screen.getByText('Production')).not.toBeNull()
})

it.each(['connecting', 'disconnected', 'connected'] as const)(
  'shows %s workspaces and opens them without a project from their menu',
  async (connection) => {
    const at = fixture()
    const { close } = manage(at, { ...overview, windows: { [workspace.workspaceId]: connection } })
    expect(
      await screen.findByText(connection === 'connecting' ? 'Connecting…' : connection === 'disconnected' ? 'Disconnected' : 'Open'),
    ).not.toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'My server, more' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Open' }))
    await waitFor(() => expect(at.workspaces.open).toHaveBeenCalledExactlyOnceWith(workspace.id, undefined))
    expect(close).toHaveBeenCalledOnce()
  },
)

it('identifies its own remote window and offers Connect even when projects are not known yet', async () => {
  const at = fixture()
  const connect = vi.fn()
  render(
    <ManageWorkspaces
      workspaces={at.workspaces}
      overview={{ ...overview, projects: {} }}
      here={remote}
      onClose={() => {}}
      onConnect={connect}
    />,
  )
  expect(screen.getByText('This window')).not.toBeNull()
  expect(screen.getByText('Its projects show here once a window on it opens.')).not.toBeNull()
  expect(screen.getByText('Open it to see its projects here.')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'My server, more' }))
  expect(screen.queryByRole('menuitem', { name: 'Open' })).toBeNull()
  await userEvent.keyboard('{Escape}')
  await userEvent.click(screen.getByRole('button', { name: 'Connect a workspace' }))
  expect(connect).toHaveBeenCalledOnce()
})

it('distinguishes empty workspaces and live projects that are idle, running, or waiting on the person', async () => {
  const at = fixture()
  const { view } = manage(at, {
    ...overview,
    projects: { local: { live: true, list: [] }, [workspace.workspaceId]: { live: true, list: [] } },
  })
  expect(screen.getAllByText('No projects yet.')).toHaveLength(2)
  view.rerender(
    <ManageWorkspaces
      workspaces={at.workspaces}
      overview={{
        ...overview,
        projects: {
          local: {
            live: true,
            list: [
              { id: 'idle', name: 'Idle', ink: 'clay', working: 0, yours: 0 },
              { id: 'running', name: 'Running', ink: 'clay', working: 2, yours: 0 },
              { id: 'waiting', name: 'Waiting', ink: 'clay', working: 0, yours: 1 },
            ],
          },
        },
      }}
      here={local}
      onClose={() => {}}
      onConnect={() => {}}
    />,
  )
  expect(screen.getByText('Nothing running')).not.toBeNull()
  expect(screen.getByText('2 running')).not.toBeNull()
  expect(screen.getByText('Needs you')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: /Idle/ }))
  await waitFor(() => expect(at.workspaces.open).toHaveBeenCalledWith('local', 'idle'))
})

it('cancels connection edits, and rolls back a refused change or saving another workspace', async () => {
  const at = fixture()
  at.workspaces.change.mockRejectedValueOnce(new Error('Change refused'))
  manage(at)
  await userEvent.click(screen.getByRole('button', { name: 'My server, more' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: 'Edit connection' }))
  const field = await screen.findByLabelText('SSH host')
  await userEvent.type(field, '-edited')
  await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  expect((field as HTMLInputElement).value).toBe('fixture')
  await userEvent.type(field, '-new{Enter}')
  expect((await screen.findByRole('alert')).textContent).toContain('Change refused')
  expect(screen.getByRole('button', { name: 'Check and save' })).not.toBeNull()
  at.workspaces.inspect.mockResolvedValueOnce({ ...checked, workspaceId: 'other-workspace' })
  await userEvent.click(screen.getByRole('button', { name: 'Check and save' }))
  await screen.findByRole('button', { name: 'Save as a new workspace' })
  at.workspaces.save.mockRejectedValueOnce(new Error('Save refused'))
  await userEvent.click(screen.getByRole('button', { name: 'Save as a new workspace' }))
  expect((await screen.findByRole('alert')).textContent).toContain('Save refused')
  await userEvent.click(screen.getByRole('button', { name: 'Close' }))
  expect(screen.queryByLabelText('SSH host')).toBeNull()
})

it('shows connection progress, then the failure with explicit retry and close actions', async () => {
  const at = fixture()
  const host = { ...fakeHost(), workspaces: at.workspaces }
  const view = render(<WorkspaceOpening host={host} workspaces={at.workspaces} workspace={workspace} problem={null} />)
  expect(screen.getByText('Connecting over SSH…')).not.toBeNull()
  expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
  view.rerender(<WorkspaceOpening host={host} workspaces={at.workspaces} workspace={workspace} problem="SSH refused" />)
  expect(screen.getByText('SSH refused')).not.toBeNull()
  at.workspaces.reconnect.mockRejectedValueOnce(new Error('Still down'))
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
  expect(at.workspaces.reconnect).toHaveBeenCalledOnce()
  await userEvent.click(screen.getByRole('button', { name: 'Go back' }))
  expect(host.window).toHaveBeenCalledWith('back')
})

it('reports known project activity to the other workspace windows, after its project read answers', async () => {
  const at = fixture()
  const projects = later<Awaited<ReturnType<ReturnType<typeof fakeClient>['client']['listProjects']>>>()
  const { client } = fakeClient({ listProjects: vi.fn(() => projects.promise), getHome: vi.fn(async () => snapshot()) })
  const host = { ...fakeHost(), workspaces: at.workspaces }
  withServices(<WorkspaceReport />, client, host)
  expect(at.workspaces.report).not.toHaveBeenCalled()
  await act(async () => projects.resolve({ cursor: 3, projects: [{ ...project, working: 2 }] }))
  await waitFor(() =>
    expect(at.workspaces.report).toHaveBeenCalledWith([{ id: project.id, name: project.name, ink: project.ink, working: 2, yours: 0 }]),
  )
  expect(client.getHome).toHaveBeenCalled()
})

it('reports an empty workspace without reading its task activity', async () => {
  const at = fixture()
  const { client } = fakeClient({ listProjects: vi.fn(async () => ({ cursor: 3, projects: [] })) })
  withServices(<WorkspaceReport />, client, { ...fakeHost(), workspaces: at.workspaces })
  await waitFor(() => expect(at.workspaces.report).toHaveBeenCalledWith([]))
  expect(windowReadsOfHome(client)).toEqual([])
})

it('opens local and saved workspaces from the menu, and reaches Manage and Connect from File › Computers', async () => {
  const at = fixture()
  render(
    <>
      <Bar workspaces={at.workspaces} />
      <WorkspaceConnections host={{ ...fakeHost(), workspaces: at.workspaces }} />
    </>,
  )
  const show = async () => {
    act(() => {
      window.dispatchEvent(new Event('althar:show-workspaces'))
    })
    await screen.findByRole('menuitem', { name: /This Mac/ })
  }
  await screen.findByRole('button', { name: 'This Mac. Computers' })
  await show()
  // This window's own workspace: picked, the menu closes, and nothing opens.
  await userEvent.click(screen.getByRole('menuitem', { name: /This Mac/ }))
  expect(screen.queryByRole('menu')).toBeNull()
  expect(at.workspaces.open).not.toHaveBeenCalled()
  await show()
  await userEvent.click(screen.getByRole('menuitem', { name: /My server/ }))
  expect(at.workspaces.open).toHaveBeenCalledWith(workspace.id)
  await show()
  await userEvent.click(screen.getByRole('menuitem', { name: 'Manage workspaces…' }))
  await screen.findByRole('dialog', { name: 'Workspaces' })
  await userEvent.click(screen.getByRole('button', { name: 'Connect a workspace' }))
  await screen.findByRole('dialog', { name: 'Connect a workspace' })
  await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  expect(screen.queryByRole('dialog')).toBeNull()
})

it('keeps a forgotten workspace in its own window’s menu while reconnecting and disconnected', async () => {
  const at = fixture()
  at.workspaces.state.mockResolvedValue({ ...remote, connection: 'connecting' })
  at.workspaces.overview.mockResolvedValue({ ...overview, workspaces: [], windows: {} })
  render(<Bar workspaces={at.workspaces} />)
  await userEvent.click(await screen.findByRole('button', { name: 'My server, reconnecting. Computers' }))
  expect(await screen.findByRole('menuitem', { name: /My server/ })).not.toBeNull()
  expect(screen.getByText('This window')).not.toBeNull()
  await userEvent.keyboard('{Escape}')
  act(() => at.emit({ ...remote, connection: 'disconnected', problem: 'SSH lost' }))
  await userEvent.click(screen.getByRole('button', { name: 'My server, disconnected. Computers' }))
  await userEvent.click(await screen.findByRole('menuitem', { name: /Reconnect/ }))
  expect(at.workspaces.reconnect).toHaveBeenCalledOnce()
})

it('opens Manage from File › Workspaces when saved workspaces exist but no chip is drawn', async () => {
  const at = fixture()
  render(<WorkspaceConnections host={{ ...fakeHost(), workspaces: at.workspaces }} />)
  await act(async () => {})
  act(() => {
    window.dispatchEvent(new Event('althar:show-workspaces'))
  })
  await screen.findByRole('dialog', { name: 'Workspaces' })
  await userEvent.click(screen.getByRole('button', { name: 'Done' }))
  expect(screen.queryByRole('dialog')).toBeNull()
})

it('holds the host and the method while it connects, and closes once the workspace connects', async () => {
  const at = fixture()
  const connecting = later<void>()
  at.workspaces.connect.mockImplementationOnce(() => connecting.promise)
  const close = vi.fn()
  const workspaces = {
    ...at.workspaces,
    pair: vi.fn(async () => {}),
    pairingInfo: vi.fn(async () => ({
      origin: 'https://my-vps.test',
      workspaceId: workspace.workspaceId,
      expiresAt: Number.MAX_SAFE_INTEGER,
    })),
  }
  render(<ConnectWorkspace workspaces={workspaces} onClose={close} />)
  await userEvent.click(screen.getByRole('radio', { name: 'SSH' }))
  await userEvent.type(screen.getByLabelText('SSH host'), 'fixture')
  await userEvent.click(screen.getByRole('button', { name: 'Check host' }))
  await userEvent.click(await screen.findByRole('button', { name: 'Connect' }))
  await userEvent.type(screen.getByLabelText('SSH host'), '-other')
  expect((screen.getByLabelText('SSH host') as HTMLInputElement).value).toBe('fixture')
  expect(screen.getByRole('radio', { name: 'Pairing code' }).hasAttribute('disabled')).toBe(true)
  await act(async () => connecting.resolve())
  // Connected shows for a moment, as its window opens, and then the dialog goes.
  expect(screen.getByRole('button', { name: 'Connecting…' })).not.toBeNull()
  await waitFor(() => expect(close).toHaveBeenCalledOnce())
})

it('lets a connection abandoned by an edit come to nothing in the form', async () => {
  const at = fixture()
  const first = later<void>()
  const second = later<void>()
  at.workspaces.connect.mockImplementationOnce(() => first.promise).mockImplementationOnce(() => second.promise)
  const done = vi.fn()
  const { result } = renderHook(() => useConnect(at.workspaces, done))
  act(() => result.current.setTarget('fixture'))
  act(() => result.current.check())
  await waitFor(() => expect(result.current.phase).toBe('checked'))
  act(() => result.current.connect())
  act(() => result.current.setTarget('fixture-2'))
  await act(async () => first.reject(new Error('The workspace check was cancelled.')))
  expect(result.current.problem).toBeNull()
  expect(result.current.phase).toBe('idle')
  act(() => result.current.check())
  await waitFor(() => expect(result.current.phase).toBe('checked'))
  act(() => result.current.connect())
  act(() => result.current.setTarget('fixture-3'))
  await act(async () => second.resolve())
  expect(done).not.toHaveBeenCalled()
})

it('keeps focus on the method switch as an arrow key chooses another', async () => {
  const at = fixture()
  const workspaces = {
    ...at.workspaces,
    pair: vi.fn(async () => {}),
    pairingInfo: vi.fn(async () => ({
      origin: 'https://my-vps.test',
      workspaceId: workspace.workspaceId,
      expiresAt: Number.MAX_SAFE_INTEGER,
    })),
  }
  render(<ConnectWorkspace workspaces={workspaces} onClose={() => {}} />)
  expect(document.activeElement).toBe(screen.getByLabelText('Pairing code'))
  screen.getByRole('radio', { name: 'Pairing code' }).focus()
  // Radix moves focus on a timeout and chooses only while the arrow is held, as a person's key is: press, wait, release.
  const arrow = async (key: 'ArrowRight' | 'ArrowLeft') => {
    await userEvent.keyboard(`{${key}>}`)
    await new Promise((resolve) => setTimeout(resolve, 30))
    await userEvent.keyboard(`{/${key}}`)
  }
  await arrow('ArrowRight')
  await waitFor(() => expect(screen.getByRole('radio', { name: 'SSH' }).getAttribute('aria-checked')).toBe('true'))
  expect(screen.getByLabelText('SSH host')).not.toBeNull()
  expect(document.activeElement).toBe(screen.getByRole('radio', { name: 'SSH' }))
  await arrow('ArrowLeft')
  await waitFor(() => expect(screen.getByRole('radio', { name: 'Pairing code' }).getAttribute('aria-checked')).toBe('true'))
  expect(document.activeElement).toBe(screen.getByRole('radio', { name: 'Pairing code' }))
})

it('says the relay in Connect a workspace only while accounts are on, following the flag as it changes in any window', async () => {
  const at = fixture()
  const info = { origin: 'https://my-vps.test:6769', workspaceId: workspace.workspaceId, expiresAt: Number.MAX_SAFE_INTEGER, relayed: true }
  const workspaces = { ...at.workspaces, pair: vi.fn(async () => {}), pairingInfo: vi.fn(async () => info) }
  const features = featuresHost({}, true)
  render(<WorkspaceConnections host={{ ...fakeHost({ features }), workspaces }} />)
  await act(async () => {})
  act(() => workspacesUi.set({ dialog: 'connect' }))
  await userEvent.type(await screen.findByLabelText('Pairing code'), 'opaque-code')
  expect(await screen.findByText('https://my-vps.test:6769')).not.toBeNull()
  expect(screen.queryByText(/Althar’s relay/)).toBeNull()
  await act(() => features.set?.('accounts', true))
  expect(await screen.findByText(/Away from its network, it’s reached through Althar’s relay\./)).not.toBeNull()
  await act(() => features.set?.('accounts', false))
  expect(screen.queryByText(/Althar’s relay/)).toBeNull()
  act(() => workspacesUi.set({ dialog: null }))
})
