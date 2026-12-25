import { cleanup, render, screen, within } from '@testing-library/react'
import { useState } from 'react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { WORKER_FREE } from '../../../src/fixtures/setup/computers'
import { Brand } from '../../../src/foundations/brands/brands'
import { AddWorkerDialog, type AddWorkerDialogProps, type WorkerSetupView } from '../../../src/setup/Computers/AddWorker'
import type { WorkerReachView } from '../../../src/setup/Computers/WorkerReachStrip'
import {
  AddWorkerByHandDialog,
  Computers,
  type ComputersProps,
  type ComputerWorker,
  UNINSTALL,
} from '../../../src/setup/Computers/Computers'

/*
 * Add a worker, and a worker's sheet once added (ADR-103): an SSH address or a code; the steps as they go, a host key
 * to trust, where it stopped and what to do; then its projects picked and its agents signed in, each step said.
 */

const dialog = (props: Partial<AddWorkerDialogProps> = {}) => {
  const handlers = {
    onAdd: vi.fn(),
    onTrust: vi.fn(),
    onAgain: vi.fn(),
    onStop: vi.fn(),
    onClose: vi.fn(),
    onWay: vi.fn(),
    onAddress: vi.fn(),
  }
  function Held() {
    const [address, setAddress] = useState(props.address ?? '')
    return (
      <AddWorkerDialog
        workspace="This Mac"
        way="ssh"
        setup={null}
        code={null}
        {...handlers}
        {...props}
        address={address}
        onAddress={(value) => {
          handlers.onAddress(value)
          setAddress(value)
        }}
      />
    )
  }
  render(<Held />)
  return handlers
}
const running = (change: Partial<WorkerSetupView>): WorkerSetupView => ({ name: 'build-box', phase: 'running', at: 0, ...change })
/** What a worker that can't reach its workspace found, as the window words it. */
const UNREACHED: WorkerReachView = {
  title: 'build-box can’t reach This Mac',
  line: 'It’s on another network, 10.0.4.x, without Tailscale.',
  ways: [
    {
      title: 'Install Tailscale on build-box',
      body: 'Signed in to the same tailnet as This Mac.',
      command: 'curl -fsSL https://tailscale.com/install.sh | sh',
    },
    { title: 'Or put it on This Mac’s network', body: '192.168.1.x, where This Mac is at 192.168.1.24.' },
  ],
  tried: [
    { address: '192.168.1.24:6770', via: 'Local network', said: 'No answer', answered: false },
    { address: '100.88.12.7:6770', via: 'Tailscale', said: 'build-box isn’t on Tailscale', answered: false },
  ],
}

describe('adding a worker', () => {
  it('takes an SSH address, as for a workspace, and adds it on Enter', async () => {
    const { onAdd, onWay } = dialog()
    const box = screen.getByRole('dialog', { name: 'Add a worker to This Mac' })
    expect(within(box).getByRole('button', { name: 'Add worker' }).hasAttribute('disabled')).toBe(true)
    await userEvent.type(within(box).getByLabelText('SSH address'), 'build@build-box{Enter}')
    expect(onAdd).toHaveBeenCalledOnce()
    await userEvent.click(within(box).getByRole('radio', { name: 'With a code' }))
    expect(onWay).toHaveBeenCalledWith('code')
  })

  it('offers Althar’s relay at its foot over SSH, not with a code, which a worker uses at the workspace’s own address', () => {
    dialog({ relay: <p>The relay’s line</p> })
    expect(screen.getByText('The relay’s line')).toBeVisible()
    cleanup()
    dialog({ way: 'code', relay: <p>The relay’s line</p> })
    expect(screen.queryByText('The relay’s line')).toBeNull()
  })

  it('says what is wrong with the address at its field', () => {
    dialog({ addressError: 'That isn’t an SSH address.' })
    expect(screen.getByLabelText('SSH address').getAttribute('aria-invalid')).toBe('true')
    expect(screen.getByRole('alert').textContent).toContain('That isn’t an SSH address.')
  })

  it('shows its steps: what each did, the release coming, and Stop while it goes', async () => {
    const { onStop } = dialog({
      setup: running({ at: 2, facts: 'Linux · arm64 · 62 GB free', progress: { fraction: 0.5, megabytes: 148, sending: true } }),
    })
    expect(screen.getByText('build-box')).toBeTruthy()
    expect(screen.getByText('Linux · arm64 · 62 GB free')).toBeTruthy()
    expect(screen.getByText('Sending from this computer · 74 of 148 MB')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Stop' }))
    expect(onStop).toHaveBeenCalledOnce()
  })

  it('downloads on the machine', () => {
    dialog({ setup: running({ at: 2, progress: { fraction: 0.25, megabytes: 100, sending: false } }) })
    expect(screen.getByText('Downloading · 25 of 100 MB')).toBeTruthy()
  })

  it('asks to trust the machine’s key the first time, with where to read it there', async () => {
    const { onTrust } = dialog({ setup: running({ phase: 'trust', hostKey: { fingerprint: 'SHA256:abc' } }) })
    expect(screen.getByText('Is this build-box’s key?')).toBeTruthy()
    expect(screen.getByText('ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Trust and go on' }))
    expect(onTrust).toHaveBeenCalledOnce()
  })

  it('names the key file of the type the machine offered', () => {
    dialog({ setup: running({ phase: 'trust', hostKey: { fingerprint: 'SHA256:abc', type: 'ECDSA' } }) })
    expect(screen.getByText('ssh-keygen -lf /etc/ssh/ssh_host_ecdsa_key.pub')).toBeTruthy()
  })

  it('says where it stopped and what to do; Try again only where it can help', async () => {
    const { onAgain } = dialog({
      setup: running({
        phase: 'failed',
        at: 0,
        problem: {
          title: 'Couldn’t sign in to build-box over SSH.',
          body: 'Check that this works:',
          command: 'ssh build-box',
          retry: true,
        },
      }),
    })
    expect(screen.getByText('Couldn’t sign in to build-box over SSH.')).toBeTruthy()
    expect(screen.getByText('ssh build-box')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onAgain).toHaveBeenCalledOnce()
  })

  it('offers no Try again where nothing can be installed yet', () => {
    dialog({ setup: running({ phase: 'failed', at: 2, problem: { title: 'There’s no Althar release to install yet.', retry: false } }) })
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Close' })).toBeTruthy()
  })

  it('once started and checked, waits for it to connect, its last step', () => {
    dialog({ setup: running({ phase: 'done', at: 6, version: '0.11.0', checked: 'Its sandbox starts, and Codex started.' }) })
    expect(screen.getByText('0.11.0, signature checked')).toBeTruthy()
    expect(screen.getByText('Signed by This Mac')).toBeTruthy()
    expect(screen.getByText('Starts with the machine, updates as it connects')).toBeTruthy()
    expect(screen.getByText('Its sandbox starts, and Codex started.')).toBeTruthy()
    const step = screen.getByText('Connect to This Mac').closest('li')
    expect(step?.dataset.state).toBe('now')
    expect(within(step!).getByText('Waiting for it to connect')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Close' })).toBeTruthy()
  })

  it('says it is finding out whether it reaches its workspace, where it hasn’t connected yet', () => {
    dialog({ setup: running({ phase: 'done', at: 6, connect: { reaching: true } }) })
    expect(screen.getByText('Not connected yet: checking whether it reaches This Mac')).toBeTruthy()
  })

  it('fails its last step where it can’t reach its workspace: why, what to do, what it tried, and Check again', async () => {
    const onReach = vi.fn()
    dialog({
      setup: running({
        phase: 'done',
        at: 6,
        checked: 'Its sandbox starts.',
        connect: { reach: UNREACHED, failed: 'It can’t reach This Mac.' },
      }),
      onReach,
    })
    expect(screen.getByText('Connect to This Mac').closest('li')?.dataset.state).toBe('failed')
    expect(screen.getByText('It can’t reach This Mac.')).toBeTruthy()
    // What the other steps did gives way to what this one found.
    expect(screen.queryByText('Its sandbox starts.')).toBeNull()
    expect(screen.getByRole('region', { name: 'build-box can’t reach This Mac' })).toBeTruthy()
    expect(screen.getByText('It’s on another network, 10.0.4.x, without Tailscale.')).toBeTruthy()
    expect(screen.getByText('curl -fsSL https://tailscale.com/install.sh | sh')).toBeTruthy()
    expect(screen.getByText('It stays added, and connects by itself once it can.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'What it tried' }))
    expect(screen.getByText('build-box isn’t on Tailscale')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Check again' }))
    expect(onReach).toHaveBeenCalledOnce()
  })

  it('keeps its last step to come where its check stopped it', () => {
    dialog({ setup: running({ phase: 'done', at: 5, problem: { title: 'Its agents’ sandbox can’t start on box.', retry: true } }) })
    expect(screen.getByText('Connect to This Mac').closest('li')?.dataset.state).toBe('later')
  })

  it('stops at its check where it found what stops a task, with what lets it, Check again and Allow with sudo', async () => {
    const onAllow = vi.fn()
    const onCheckWorker = vi.fn()
    dialog({
      setup: running({
        phase: 'done',
        at: 5,
        canAllow: true,
        problem: {
          title: 'Its agents’ sandbox can’t start on box.',
          body: 'Allow the worker’s once:',
          command: 'sudo sh -c x',
          retry: true,
        },
      }),
      onAllow,
      onCheckWorker,
    })
    expect(screen.getByText('Its agents’ sandbox can’t start on box.')).toBeTruthy()
    expect(screen.getByText('sudo sh -c x')).toBeTruthy()
    expect(screen.queryByText('Waiting for it to connect')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Allow with sudo' }))
    expect(onAllow).toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Check again' }))
    expect(onCheckWorker).toHaveBeenCalled()
  })

  it('gives a code’s line, how long it works, and says when the workspace couldn’t make one', () => {
    const { unmount } = render(
      <AddWorkerDialog
        workspace="studio"
        way="code"
        onWay={vi.fn()}
        address=""
        onAddress={vi.fn()}
        onAdd={vi.fn()}
        setup={null}
        onTrust={vi.fn()}
        onAgain={vi.fn()}
        onStop={vi.fn()}
        code={{ command: null }}
        onClose={vi.fn()}
      />,
    )
    expect(screen.getByText('Making a code…')).toBeTruthy()
    unmount()
    dialog({ way: 'code', code: { command: "curl … | sh -s -- join 'althar-worker1.x'" } })
    expect(screen.getByText("curl … | sh -s -- join 'althar-worker1.x'")).toBeTruthy()
    // Only what the person needs: the line, not how long it lasts or where the worker will show.
    expect(screen.queryByText(/Works for|once it connects/)).toBeNull()
    expect(screen.getByText('Waiting for it to connect…')).toBeTruthy()
  })

  it('says the ways a machine reaches its workspace once nothing has used the code in a while', () => {
    dialog({
      way: 'code',
      code: {
        command: "curl … | sh -s -- join 'althar-worker1.x'",
        waited: {
          title: 'Nothing has used the code yet',
          line: 'If the line says it can’t reach This Mac:',
          tone: 'waiting',
          ways: UNREACHED.ways,
        },
      },
    })
    expect(screen.getByRole('region', { name: 'Nothing has used the code yet' })).toBeTruthy()
    expect(screen.getByText('Install Tailscale on build-box')).toBeTruthy()
    // Nothing to check again from here: the machine says why itself.
    expect(screen.queryByRole('button', { name: 'Check again' })).toBeNull()
  })

  it('without SSH here, offers only the code', () => {
    dialog({ ssh: false, code: { command: null, failed: 'The workspace couldn’t make a code.' } })
    expect(screen.queryByRole('radio', { name: 'Over SSH' })).toBeNull()
    expect(screen.getByText('The workspace couldn’t make a code.')).toBeTruthy()
  })

  it('by hand, for a workspace that takes workers by its operator’s certificates', () => {
    render(<AddWorkerByHandDialog workspace="studio" enabled standalone onClose={vi.fn()} />)
    expect(screen.getByText(/althar-host enroll-worker/)).toBeTruthy()
    expect(screen.queryByText(/configure-workers/)).toBeNull()
  })
})

const ADDED: ComputerWorker = {
  ...WORKER_FREE,
  id: 'wrk_box',
  name: 'build-box',
  managed: true,
  reachable: true,
  projects: [],
  projectIds: [],
  agents: [
    { id: 'claude-code', name: 'Claude Code', mark: Brand.ClaudeCode, signedIn: true },
    { id: 'codex', name: 'Codex', mark: Brand.Codex, signedIn: false },
  ],
}
const sheet = (props: Partial<ComputersProps> = {}) =>
  render(
    <Computers
      workspace={{ name: 'This Mac', load: null, agents: null }}
      workers={{ enabled: true, list: [ADDED] }}
      opened={ADDED.id}
      onOpen={vi.fn()}
      onAdd={vi.fn()}
      onRemove={vi.fn()}
      allProjects={[
        { id: 'proj_m', name: 'kestrel' },
        { id: 'proj_s', name: 'site' },
      ]}
      {...props}
    />,
  )

describe('a worker’s sheet', () => {
  it('says one that never connected apart from one gone offline, and why at the head of its view, with Check again', async () => {
    const onReach = vi.fn()
    const never: ComputerWorker = {
      ...ADDED,
      state: 'offline',
      memoryFree: null,
      diskFree: null,
      away: { never: true, line: 'Can’t reach This Mac', reach: UNREACHED },
    }
    const { unmount } = sheet({ workers: { enabled: true, list: [never] }, opened: null })
    expect(screen.getByText('Never connected')).toBeTruthy()
    expect(screen.getByText('Can’t reach This Mac')).toBeTruthy()
    unmount()
    sheet({ workers: { enabled: true, list: [never] }, onReach })
    expect(screen.getByRole('region', { name: 'build-box can’t reach This Mac' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Check again' }))
    expect(onReach).toHaveBeenCalledWith(ADDED.id)
  })

  it('says Offline, and since when, for one that went offline; and no strip once it is back', () => {
    const gone: ComputerWorker = { ...ADDED, state: 'offline', away: { line: 'Since 09:41' } }
    const { unmount } = sheet({ workers: { enabled: true, list: [gone] }, opened: null })
    expect(screen.getByText('Offline')).toBeTruthy()
    expect(screen.getByText('Since 09:41')).toBeTruthy()
    unmount()
    sheet({ workers: { enabled: true, list: [{ ...ADDED, away: { never: true, reach: UNREACHED } }] } })
    expect(screen.queryByRole('region', { name: 'build-box can’t reach This Mac' })).toBeNull()
  })

  it('picks its projects, and signs an agent in that isn’t', async () => {
    const onProjects = vi.fn()
    const onSignIn = vi.fn()
    sheet({ onProjects, onSignIn })
    expect(screen.getByText('Pick the projects it works on. It takes no tasks until one is picked.')).toBeTruthy()
    await userEvent.click(screen.getByRole('checkbox', { name: 'site' }))
    expect(onProjects).toHaveBeenCalledWith(ADDED.id, ['proj_s'])
    expect(screen.getByText('Signed in')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Sign in on this worker' }))
    expect(onSignIn).toHaveBeenCalledWith(ADDED.id, 'codex')
  })

  it('names its projects where this connection can’t pick them', () => {
    sheet({ workers: { enabled: true, list: [{ ...ADDED, projects: ['kestrel'], projectIds: ['proj_m'] }] } })
    expect(screen.queryByRole('checkbox')).toBeNull()
    expect(screen.getByText('kestrel')).toBeTruthy()
  })

  it('says each step of a sign-in, a code to enter, a page and a code to paste back, and why it stopped', async () => {
    const onPaste = vi.fn()
    const onCancel = vi.fn()
    const onOpenLink = vi.fn()
    const base = { onSignIn: vi.fn(), onPaste, onCancelSignIn: onCancel, onOpenLink }
    const { rerender } = sheet({ ...base, signingIn: { workerId: ADDED.id, agent: 'codex', step: { kind: 'starting' } } })
    expect(screen.getByText('Starting its sign-in…')).toBeTruthy()
    const at = (step: NonNullable<ComputersProps['signingIn']>['step']) =>
      rerender(
        <Computers
          workspace={{ name: 'This Mac', load: null, agents: null }}
          workers={{ enabled: true, list: [ADDED] }}
          opened={ADDED.id}
          onOpen={vi.fn()}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          {...base}
          signingIn={{ workerId: ADDED.id, agent: 'codex', step }}
        />,
      )
    at({ kind: 'code', code: 'K7QF-2MXD', page: 'https://auth.openai.com/codex/device' })
    expect(screen.getByText('Enter this code at auth.openai.com/codex/device')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Open the page' }))
    expect(onOpenLink).toHaveBeenCalledWith('https://auth.openai.com/codex/device')
    at({ kind: 'browser', link: 'https://claude.ai/oauth', paste: true, refused: 'That code didn’t work.' })
    await userEvent.click(screen.getByRole('button', { name: 'Open the page' }))
    expect(onOpenLink).toHaveBeenCalledWith('https://claude.ai/oauth')
    expect(screen.getByText('That code didn’t work.')).toBeTruthy()
    await userEvent.type(screen.getByLabelText('Code from the page'), ' abc123 ')
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(onPaste).toHaveBeenCalledWith('abc123')
    // Nothing to paste: approving it is all; where this computer couldn't listen, the address it ended on.
    at({ kind: 'browser', link: 'https://accounts.google.com/auth', paste: false })
    expect(screen.getByText('Approve it in your browser.')).toBeTruthy()
    at({ kind: 'browser', link: 'https://accounts.google.com/auth', paste: true, address: true })
    await userEvent.type(screen.getByLabelText('Address your browser ended on'), 'http://127.0.0.1:54761/?code=x')
    await userEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(onPaste).toHaveBeenLastCalledWith('http://127.0.0.1:54761/?code=x')
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(onCancel).toHaveBeenCalledOnce()
    at({ kind: 'failed', message: 'The worker couldn’t be reached over SSH.' })
    expect(screen.getByText('The worker couldn’t be reached over SSH.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull()
  })

  it('says to sign in on the worker itself where this window can’t reach it', () => {
    sheet({ onSignIn: vi.fn(), workers: { enabled: true, list: [{ ...ADDED, reachable: false }] } })
    expect(screen.queryByRole('button', { name: 'Sign in on this worker' })).toBeNull()
    expect(screen.getByText('Sign in on the worker itself: this window can’t reach it over SSH.')).toBeTruthy()
  })

  it('says, at Remove, that it takes itself off its computer, and offline, the line that does it there now', async () => {
    const onRemove = vi.fn()
    const { unmount } = sheet({ onRemove })
    await userEvent.click(screen.getByRole('button', { name: 'Remove build-box' }))
    const online = within(screen.getByRole('dialog', { name: 'Remove build-box?' }))
    expect(online.getByText(/takes itself off its computer: its service, its checkouts and its releases/)).toBeTruthy()
    expect(online.queryByText(UNINSTALL)).toBeNull()
    await userEvent.click(online.getByRole('button', { name: 'Remove' }))
    expect(onRemove).toHaveBeenCalledWith(ADDED.id)
    unmount()

    sheet({ workers: { enabled: true, list: [{ ...ADDED, state: 'offline' }] } })
    await userEvent.click(screen.getByRole('button', { name: 'Remove build-box' }))
    const offline = within(screen.getByRole('dialog', { name: 'Remove build-box?' }))
    expect(offline.getByText('It’s offline, so it does that once it next reaches This Mac. To do it now, run this on it:')).toBeTruthy()
    expect(offline.getByText(UNINSTALL)).toBeTruthy()
  })

  it('says only that a worker set up by hand gets no more tasks', async () => {
    sheet({ workers: { enabled: true, list: [{ ...ADDED, managed: false, state: 'offline' }] } })
    await userEvent.click(screen.getByRole('button', { name: 'Remove build-box' }))
    const asked = within(screen.getByRole('dialog', { name: 'Remove build-box?' }))
    expect(asked.getByText(/its key isn’t accepted again/)).toBeTruthy()
    expect(asked.queryByText(UNINSTALL)).toBeNull()
  })
})
