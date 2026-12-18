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
} from '../../../../src/workspaces/workspaces'
import { ConnectWorkspace } from '../../../../src/renderer/features/workspaces/ConnectWorkspace'
import { troubleOf } from '../../../../src/renderer/features/workspaces/SetUp'
import { Chip } from '../../../../src/renderer/features/workspaces/WorkspaceConnections'
import { workspacesUi } from '../../../../src/renderer/features/workspaces/useWorkspaces'

/* Connect a workspace, set up over SSH: the steps as main runs them, what each press shows at once, and the chip meanwhile. */

const workspaceId = `home_${'2'.repeat(32)}`
const checked: CheckedWorkspace = {
  checkId: 'opaque-confirmation',
  workspaceId,
  hostDeviceId: `dev_${'3'.repeat(32)}`,
  version: '0.14.2',
  apiVersion: API_VERSION,
  target: 'deploy@vps.test',
}
const local: WorkspaceState = { current: { kind: 'local' }, connection: 'local' }
const empty: WorkspacesOverview = { workspaces: [], windows: { local: 'local' }, projects: {}, opened: {} }
const setup = (more: Partial<WorkspaceSetup> = {}): WorkspaceSetup => ({
  target: { target: 'deploy@vps.test' },
  phase: 'running',
  at: 0,
  upload: false,
  madeUser: false,
  log: ['$ ssh deploy@vps.test'],
  ...more,
})
const fixture = (first: WorkspaceSetup | null = null) => {
  const listeners = new Set<(setup: WorkspaceSetup | null) => void>()
  const workspaces = {
    state: vi.fn(async () => local),
    list: vi.fn(async () => []),
    overview: vi.fn(async () => empty),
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
    pair: vi.fn(async () => {}),
    pairingInfo: vi.fn(async () => ({ origin: 'https://vps.test:6769', workspaceId, expiresAt: Number.MAX_SAFE_INTEGER })),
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
const made = { workspaceId, hostDeviceId: checked.hostDeviceId }
const steps = () => within(screen.getByRole('list', { name: /^Setting up / }))
const stateOf = (label: string) => steps().getByText(label).closest('li')?.getAttribute('data-state')

it('opens a first workspace on what a workspace is, then sets it up over SSH, step by step, until it connects', async () => {
  const at = fixture()
  const close = vi.fn()
  render(<ConnectWorkspace workspaces={at.workspaces} first onClose={close} />)
  expect(screen.getByRole('dialog', { name: 'Your first workspace' })).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Set one up' }))
  expect(screen.getByRole('dialog', { name: 'Set up a workspace' })).not.toBeNull()
  expect(screen.getByRole('radio', { name: /Over SSH/ }).getAttribute('aria-checked')).toBe('true')
  await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
  await userEvent.type(screen.getByLabelText('SSH host'), 'deploy@vps.test')
  await userEvent.click(screen.getByRole('button', { name: 'Set it up' }))
  // At once: the steps, on the first, before main says anything.
  expect(at.workspaces.setUp).toHaveBeenCalledExactlyOnceWith({ target: 'deploy@vps.test' })
  expect(stateOf('Reach the server')).toBe('now')
  expect(screen.getByRole('button', { name: 'Setting up…' })).not.toBeNull()
  at.tell(
    setup({ at: 2, facts: { arch: 'x64', freeKiB: 22_020_096, git: true }, progress: { bytes: 20 * 1_048_576, total: 40 * 1_048_576 } }),
  )
  expect(stateOf('Look it over')).toBe('done')
  expect(screen.getByText('Linux · x64 · systemd · 21 GB free')).not.toBeNull()
  expect(screen.getByText('Downloading · 20 of 40 MB')).not.toBeNull()
  at.tell(setup({ phase: 'done', at: 5, version: '0.14.2', linger: 'sudo loginctl enable-linger -- deploy', identity: made }))
  // Set up: its identity is read by the form's own check, and it's named and connected.
  await waitFor(() => expect(at.workspaces.inspect).toHaveBeenCalledExactlyOnceWith({ target: 'deploy@vps.test' }))
  expect(await screen.findByText(/althar-host 0\.14\.2 is running on vps\.test/)).not.toBeNull()
  expect(screen.getByText('sudo loginctl enable-linger -- deploy')).not.toBeNull()
  expect((screen.getByLabelText('Name') as HTMLInputElement).value).toBe('vps')
  await userEvent.click(screen.getByRole('button', { name: 'Connect' }))
  expect(at.workspaces.connect).toHaveBeenCalledExactlyOnceWith('opaque-confirmation', 'vps')
  await waitFor(() => expect(close).toHaveBeenCalledOnce())
  expect(at.workspaces.setupAct).toHaveBeenCalledWith('dismiss')
})

it('says where a setup stopped and what to do, and Try again picks up there', async () => {
  const at = fixture(setup({ phase: 'failed', at: 0, problem: 'AuthFailed' }))
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  expect(await screen.findByText('The server turned down this Mac’s SSH keys.')).not.toBeNull()
  expect(screen.getByText('ssh-copy-id deploy@vps.test')).not.toBeNull()
  expect(stateOf('Reach the server')).toBe('failed')
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
  expect(at.workspaces.setupAct).toHaveBeenCalledExactlyOnceWith('resume')
  expect(stateOf('Reach the server')).toBe('now')
})

it('asks to trust a server’s key the first time, offers to send althar-host from here, and has no Try again where it can’t help', async () => {
  const at = fixture(
    setup({
      phase: 'trust',
      hostKey: { host: 'vps.test', type: 'ED25519', fingerprint: 'SHA256:q7Tf3kVxN2mWc9hZp1RaLd8yGs4uEoBi6tJ0nKvYw5M' },
    }),
  )
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  expect(await screen.findByText('SHA256:q7Tf3kVxN2mWc9hZp1RaLd8yGs4uEoBi6tJ0nKvYw5M')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Trust and continue' }))
  expect(at.workspaces.setupAct).toHaveBeenLastCalledWith('trust')
  at.tell(setup({ phase: 'failed', at: 2, problem: 'CannotDownload' }))
  await userEvent.click(screen.getByRole('button', { name: 'Send it from here' }))
  expect(at.workspaces.setupAct).toHaveBeenLastCalledWith('upload')
  at.tell(setup({ phase: 'failed', at: 1, problem: 'NoSystemd' }))
  expect(screen.getByText('This server can’t keep a workspace running: it has no systemd.')).not.toBeNull()
  expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
})

it('starts over on another host typed after a failure, and Cancel calls the setup off', async () => {
  const at = fixture(setup({ phase: 'failed', at: 0, problem: 'Unreachable' }))
  const close = vi.fn()
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={close} />)
  const field = await screen.findByLabelText('SSH host')
  await waitFor(() => expect((field as HTMLInputElement).value).toBe('deploy@vps.test'))
  await userEvent.clear(field)
  await userEvent.type(field, 'deploy@other.test')
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
  expect(at.workspaces.setUp).toHaveBeenCalledExactlyOnceWith({ target: 'deploy@other.test' })
  expect(at.workspaces.setupAct).not.toHaveBeenCalled()
  at.tell(setup({ target: { target: 'deploy@other.test' }, phase: 'failed', at: 0, problem: 'Unreachable' }))
  await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  expect(at.workspaces.setupAct).toHaveBeenCalledExactlyOnceWith('dismiss')
  expect(close).toHaveBeenCalledOnce()
})

it('won’t connect a workspace its login reaches that isn’t the one it set up', async () => {
  const at = fixture(setup({ phase: 'done', at: 5, version: '0.14.2', identity: made }))
  at.workspaces.inspect.mockResolvedValueOnce({ ...checked, workspaceId: `home_${'9'.repeat(32)}` })
  render(<ConnectWorkspace workspaces={at.workspaces} onClose={() => {}} />)
  expect(await screen.findByText('deploy@vps.test reaches another workspace than the one Althar set up.')).not.toBeNull()
  expect(stateOf('Read its identity')).toBe('failed')
  expect(screen.queryByRole('button', { name: 'Connect' })).toBeNull()
  expect(screen.queryByLabelText('Name')).toBeNull()
  // Read again, and it's the one: named and connected.
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
  expect(await screen.findByRole('button', { name: 'Connect' })).not.toBeNull()
  expect(screen.getByText(/althar-host 0\.14\.2 is running on vps\.test/)).not.toBeNull()
})

it('sets up where althar-host always goes, leaving a launcher or profile typed for connecting out of it', async () => {
  const at = fixture()
  render(<ConnectWorkspace workspaces={at.workspaces} first onClose={() => {}} />)
  await userEvent.click(screen.getByRole('button', { name: 'Set one up' }))
  await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
  await userEvent.type(screen.getByLabelText('SSH host'), 'deploy@vps.test')
  await userEvent.click(screen.getByRole('button', { name: 'Connection options' }))
  await userEvent.type(screen.getByLabelText('althar-host on the host'), '/opt/other/launcher')
  await userEvent.click(screen.getByRole('button', { name: 'Set it up' }))
  expect(at.workspaces.setUp).toHaveBeenCalledExactlyOnceWith({ target: 'deploy@vps.test' })
})

it('sends a server set up by hand to the workspaces docs, from each way that needs it', async () => {
  const byHand = 'https://althar.ai/docs/homes#setting-up'
  const linked = () => screen.getByRole('link', { name: /Set it up by hand/ }).getAttribute('href')
  // Althar from Flathub can't install it over SSH, so that way is by hand too.
  const { setUp: _, ...flathub } = fixture().workspaces
  render(<ConnectWorkspace workspaces={flathub} first onClose={() => {}} />)
  await userEvent.click(screen.getByRole('button', { name: 'Set one up' }))
  expect(linked()).toBe(byHand)
  await userEvent.click(screen.getByRole('radio', { name: /With a pairing code/ }))
  expect(linked()).toBe(byHand)
  // With no release to install, setting it up over SSH stops there too.
  render(<>{troubleOf('NoRelease', setup({ phase: 'failed', at: 2 })).body}</>)
  expect(screen.getByRole('link', { name: 'Set it up on the server by hand' }).getAttribute('href')).toBe(byHand)
})

it('shows a setup under way on the chip while its dialog is closed, and the chip brings it back', async () => {
  const at = fixture(setup({ at: 2, progress: { bytes: 21, total: 50 } }))
  render(<Chip workspaces={at.workspaces} />)
  await userEvent.click(await screen.findByRole('button', { name: 'Setting up vps.test: Getting althar-host · 42%. Show it' }))
  expect(workspacesUi.get().dialog).toBe('connect')
  act(() => workspacesUi.set({ dialog: null }))
  at.tell(setup({ phase: 'trust', at: 0 }))
  expect(screen.getByRole('button', { name: 'Setting up vps.test: Needs you. Show it' })).not.toBeNull()
  at.tell(null)
  expect(screen.queryByRole('button', { name: /^Setting up/ })).toBeNull()
})

it('says for every trouble what happened, and what to run or press to get past it', () => {
  const at = setup({ target: { target: 'deploy@vps.test', port: 2222 }, phase: 'failed', at: 2 })
  const codes = [
    'AuthFailed',
    'Unreachable',
    'Dropped',
    'HostKeyChanged',
    'KeyScanFailed',
    'UnsupportedOS',
    'UnsupportedArchitecture',
    'NoSystemd',
    'NoUserManager',
    'NotEnoughDisk',
    'DiskUnavailable',
    'NoRelease',
    'CannotDownload',
    'UploadFailed',
    'SignatureMismatch',
    'KnownHostsUnwritable',
    'IdentityMismatch',
    'LockHeld',
    'AccountConflict',
    'AccountCreationFailed',
    'NoPublicKey',
  ]
  const troubles = codes.map((code) => troubleOf(code, at))
  // Each says something of its own, about this server.
  expect(new Set(troubles.map((one) => one.title)).size).toBeGreaterThan(15)
  for (const one of troubles) expect(one.title).not.toBe('')
  expect(troubles[0]!.command).toBe('ssh-copy-id -p 2222 deploy@vps.test')
  expect(troubles[1]!.title).toBe('Althar couldn’t reach vps.test over SSH.')
  expect(troubles[2]!.title).toBe('The connection to vps.test keeps dropping.')
  // Where trying again can't help, it doesn't offer to; where sending it from here can, it does.
  expect(troubleOf('NoRelease', at).retry).toBe(false)
  expect(troubleOf('AccountConflict', at).retry).toBe(false)
  expect(troubleOf('CannotDownload', at).other).toBe('upload')
  // One it doesn't know says where it stopped, and where to read why.
  expect(troubleOf('Unheard', at)).toMatchObject({
    title: 'Setting up vps.test stopped at get althar-host.',
    command: expect.stringContaining('journalctl'),
  })
  expect(troubleOf('Unheard', { ...at, at: 99 }).title).toBe('Setting up vps.test stopped at a step.')
})
