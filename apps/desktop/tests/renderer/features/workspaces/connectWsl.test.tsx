import { API_VERSION } from '@althar/contracts'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'

import type {
  CheckedWorkspace,
  WorkspaceSetup,
  WorkspaceState,
  WorkspacesHost,
  WorkspacesOverview,
  WslLook,
} from '../../../../src/workspaces/workspaces'
import { ConnectWorkspace } from '../../../../src/renderer/features/workspaces/ConnectWorkspace'

/*
 * Connect a workspace on a PC: WSL is a way in, first, and chosen where a distro can be a workspace. Its distros, WSL's
 * default picked; set up as a server is, by its steps; and Open, once its identity is read. Where WSL has no distro, or
 * a distro can't keep a workspace, it says what to do.
 */

/* The kit reads its system from the preload when it loads: a PC here. */
vi.hoisted(() => {
  ;(window as { althar?: { platform?: string } }).althar = { platform: 'win32' }
})

vi.mock('@althar/ui/foundations', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@althar/ui/foundations')>()
  const { keysFor } = await import('../../../mockKeys')
  return { ...actual, ...keysFor('win32') }
})

vi.mock('../../../../src/renderer/shared/words/device', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../../src/renderer/shared/words/device')>()
  return { ...actual, platform: 'win32', device: actual.deviceWords('win32') }
})

const workspaceId = `home_${'2'.repeat(32)}`
const checked: CheckedWorkspace = {
  checkId: 'opaque-confirmation',
  workspaceId,
  hostDeviceId: `dev_${'3'.repeat(32)}`,
  version: '0.14.2',
  apiVersion: API_VERSION,
  target: 'Ubuntu',
}
const made = { workspaceId, hostDeviceId: checked.hostDeviceId }
const local: WorkspaceState = { current: { kind: 'local' }, connection: 'local' }
const empty: WorkspacesOverview = { workspaces: [], windows: { local: 'local' }, projects: {}, opened: {} }
const distros: WslLook = {
  installed: true,
  distros: [
    { name: 'Ubuntu', version: 2, running: true, default: true },
    { name: 'Debian', version: 2, running: false, default: false },
    { name: 'Legacy', version: 1, running: false, default: false },
  ],
}
const setup = (more: Partial<WorkspaceSetup> = {}): WorkspaceSetup => ({
  target: { distro: 'Ubuntu' },
  phase: 'running',
  at: 0,
  upload: false,
  madeUser: false,
  log: ['$ wsl --distribution Ubuntu'],
  ...more,
})
const fixture = (look: WslLook | (() => Promise<WslLook>) = distros, first: WorkspaceSetup | null = null, overview = empty) => {
  const listeners = new Set<(setup: WorkspaceSetup | null) => void>()
  const workspaces = {
    state: vi.fn(async () => local),
    list: vi.fn(async () => []),
    overview: vi.fn(async () => overview),
    wsl: vi.fn(typeof look === 'function' ? look : async () => look),
    inspect: vi.fn(async () => checked),
    connect: vi.fn(async () => {}),
    save: vi.fn(async () => {}),
    open: vi.fn(async () => {}),
    openNew: vi.fn(async () => {}),
    rename: vi.fn(async () => {}),
    change: vi.fn(async () => {}),
    forget: vi.fn(async () => {}),
    restore: vi.fn(async () => {}),
    cancelCheck: vi.fn(async () => {}),
    reconnect: vi.fn(async () => {}),
    report: vi.fn(),
    onState: () => () => {},
    onOverview: () => () => {},
    onOpen: () => () => {},
    onProject: () => () => {},
    onNewProject: () => () => {},
    setup: vi.fn(async () => first),
    setUp: vi.fn(async () => {}),
    setupAct: vi.fn(async () => {}),
    onSetup: (listener: (setup: WorkspaceSetup | null) => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
  } satisfies WorkspacesHost
  return {
    workspaces,
    tell: (next: WorkspaceSetup | null) =>
      act(() => {
        for (const listener of listeners) listener(next)
      }),
  }
}
const distro = (name: string) =>
  within(screen.getByRole('radiogroup', { name: 'Distro' })).getByRole('radio', { name: new RegExp(`^${name}`) })
const steps = () => within(screen.getByRole('list', { name: /^Setting up / }))
const stateOf = (label: string) => steps().getByText(label).closest('li')?.getAttribute('data-state')

it('chooses WSL on a PC with a distro, picks WSL’s default, sets it up step by step and opens it', async () => {
  const at = fixture()
  const close = vi.fn()
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={close} />)
  await waitFor(() => expect(distro('Ubuntu').getAttribute('aria-checked')).toBe('true'))
  expect(distro('Ubuntu').textContent).toContain('Default')
  expect(distro('Ubuntu').textContent).toContain('WSL 2 · Running')
  expect(screen.queryByLabelText('SSH host')).toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Set it up' }))
  // At once: the steps, on the first, before main says anything.
  expect(at.workspaces.setUp).toHaveBeenCalledExactlyOnceWith({ distro: 'Ubuntu' })
  expect(stateOf('Start Ubuntu')).toBe('now')
  at.tell(setup({ at: 2, upload: true, progress: { bytes: 0, total: 40 * 1_048_576 } }))
  expect(stateOf('Start Ubuntu')).toBe('done')
  expect(stateOf('Look it over')).toBe('done')
  // Main made the distro a user of Althar's own, as its default was root: the workspace runs as it.
  at.tell(setup({ target: { distro: 'Ubuntu', user: 'althar' }, phase: 'done', at: 5, version: '0.14.2', madeUser: true, identity: made }))
  await waitFor(() => expect(at.workspaces.inspect).toHaveBeenCalledExactlyOnceWith({ distro: 'Ubuntu', user: 'althar' }))
  expect(await screen.findByText('althar-host 0.14.2 is running in Ubuntu as althar.')).not.toBeNull()
  expect(screen.getByText(/Ctrl\+Shift\+H goes between This PC and Ubuntu/)).not.toBeNull()
  // A distro's workspace is named after it: there's no name to give.
  expect(screen.queryByLabelText('Name')).toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Open Ubuntu' }))
  expect(at.workspaces.connect).toHaveBeenCalledExactlyOnceWith('opaque-confirmation', 'Ubuntu', undefined)
  await waitFor(() => expect(close).toHaveBeenCalledOnce())
  expect(at.workspaces.setupAct).toHaveBeenCalledWith('dismiss')
})

it('says a stopped distro starts, and leaves out one that’s a workspace already', async () => {
  const saved = {
    ...empty,
    workspaces: [{ id: `remote_${'5'.repeat(32)}`, name: 'Ubuntu', workspaceId, wsl: { distro: 'Ubuntu', user: 'althar' } }],
  }
  const at = fixture(distros, null, saved)
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  // Ubuntu is a workspace already: it can't be picked, and the first that can be is.
  await waitFor(() => expect(distro('Debian').getAttribute('aria-checked')).toBe('true'))
  expect((distro('Ubuntu') as HTMLButtonElement).disabled).toBe(true)
  expect(distro('Ubuntu').textContent).toContain('A workspace already')
  expect(screen.getByText('Debian is stopped. Setting it up starts it.')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Start it and set it up' }))
  expect(at.workspaces.setUp).toHaveBeenCalledExactlyOnceWith({ distro: 'Debian' })
  at.tell(setup({ target: { distro: 'Debian' }, phase: 'failed', at: 0, problem: 'Unreachable' }))
  await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  expect(at.workspaces.setupAct).toHaveBeenCalledWith('dismiss')
})

it('says how to move a distro on WSL 1 to WSL 2, and won’t set it up until it is', async () => {
  const at = fixture({ installed: true, distros: [{ name: 'Legacy', version: 1, running: false, default: true }] })
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  // Nothing here can be a workspace, so SSH stays the way chosen until WSL is.
  await userEvent.click(await screen.findByRole('radio', { name: 'WSL' }))
  await userEvent.click(distro('Legacy'))
  expect(screen.getByText('Legacy runs WSL 1, which can’t keep a workspace. Change it to WSL 2 in a Windows terminal:')).not.toBeNull()
  expect(screen.getByText('wsl --set-version Legacy 2')).not.toBeNull()
  expect((screen.getByRole('button', { name: 'Set it up' }) as HTMLButtonElement).disabled).toBe(true)
})

it('says how to install a distro, or WSL, and Look again reads them afresh', async () => {
  let look: WslLook = { installed: true, distros: [] }
  const at = fixture(async () => look)
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  await userEvent.click(await screen.findByRole('radio', { name: 'WSL' }))
  expect(
    await screen.findByText('WSL is on This PC, with no Linux distro in it yet. Install one in a Windows terminal, then look again.', {
      exact: false,
    }),
  ).not.toBeNull()
  expect(screen.getByText('wsl --install')).not.toBeNull()
  look = distros
  await userEvent.click(screen.getByRole('button', { name: 'Look again' }))
  expect(at.workspaces.wsl).toHaveBeenLastCalledWith(true)
  await waitFor(() => expect(distro('Ubuntu').getAttribute('aria-checked')).toBe('true'))
})

it('turns systemd on where a distro runs without it, restarts one that hasn’t started it, and offers another distro where it can’t help', async () => {
  const at = fixture(distros, setup({ phase: 'failed', at: 1, problem: 'NoSystemd' }))
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  expect(await screen.findByText('Ubuntu runs without systemd, which a workspace needs.')).not.toBeNull()
  expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Turn on systemd' }))
  expect(at.workspaces.setupAct).toHaveBeenLastCalledWith('systemd')
  expect(stateOf('Look it over')).toBe('now')
  at.tell(setup({ phase: 'failed', at: 1, problem: 'SystemdPending' }))
  expect(screen.getByText('wsl --terminate Ubuntu')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Restart Ubuntu' }))
  expect(at.workspaces.setupAct).toHaveBeenLastCalledWith('systemd')
  at.tell(setup({ phase: 'failed', at: 1, problem: 'AccountConflict' }))
  expect(screen.getByText('Ubuntu already has a user called althar that Althar didn’t make.')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Choose another distro' }))
  expect(at.workspaces.setupAct).toHaveBeenLastCalledWith('dismiss')
})

it('offers no WSL off Windows', async () => {
  const at = fixture()
  const { wsl: _wsl, ...onMac } = at.workspaces
  render(<ConnectWorkspace workspaces={onMac} onClose={() => {}} />)
  expect(await screen.findByLabelText('SSH host')).not.toBeNull()
  expect(screen.queryByRole('radio', { name: 'WSL' })).toBeNull()
  expect(at.workspaces.wsl).not.toHaveBeenCalled()
})
