import type { Meta, StoryObj } from '@storybook/react-vite'
import { type ReactNode, useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { Brand } from '../../foundations/brands/brands'
import {
  CLOUD_USE,
  REACH_OTHER_NETWORK,
  WORKER_AT_WORK,
  WORKER_FREE,
  WORKER_FULL,
  WORKER_NEVER,
  WORKER_NOT_READY,
  WORKER_OFFLINE,
  WORKERS,
} from '../../fixtures/setup/computers'
import { AGENTS_BUSY, AGENTS_FEWER, LOAD_BUSY, LOAD_MEMORY_SHORT, LOAD_SLOTS } from '../../fixtures/home/load'
import { AgentsAtOnce, SettingList } from '../Preferences/Preferences'
import { AddWorkerByHandDialog, Computers, type ComputersProps, type ComputerWorker, HOME } from './Computers'

const width = (px: number) => (Story: () => ReactNode) => <div style={{ maxWidth: px }}>{Story()}</div>

const onAdd = fn()
const onRemove = fn()
const onTask = fn()
const onAtOnce = fn()
const onCloud = fn()

/** The workspace's own Agents at once, as Settings passes it to the workspace opened out. */
function AtOnce() {
  const [count, setCount] = useState(5)
  return (
    <SettingList>
      <AgentsAtOnce
        count={count}
        machine={{ count: 4, memory: 32, cores: 10 }}
        fewer={{ atOnce: 1, why: 'memory' }}
        onChange={(n) => setCount(n ?? 4)}
      />
    </SettingList>
  )
}

/** Computers as Settings holds it: what is opened out is its own. */
function Held(props: Omit<ComputersProps, 'opened' | 'onOpen'> & { opened?: string | null }) {
  const [opened, setOpened] = useState<string | null>(props.opened ?? null)
  return <Computers {...props} opened={opened} onOpen={setOpened} />
}

const meta = {
  title: 'Setup/Computers',
  component: Held,
  parameters: { layout: 'padded' },
  decorators: [width(900)],
  args: {
    workspace: { name: 'This Mac', load: LOAD_BUSY, agents: AGENTS_BUSY },
    workers: { enabled: true, list: WORKERS },
    slots: LOAD_SLOTS,
    onAdd,
    onRemove,
    onTask,
    onAtOnce,
    workspaceSettings: <AtOnce />,
  },
} satisfies Meta<typeof Held>
export default meta
type Story = StoryObj<typeof meta>

/** The workspace with its readings, as its load popover has them; its workers, at work, free, full and offline. */
export const Default: Story = {}

/** A workspace with no workers yet: one tile that says what one is and adds one. */
export const NoWorkers: Story = { args: { workers: { enabled: false, list: [] } } }

/** The workspace short of memory: one at a time for now, and what waits says so. */
export const WorkspaceShortOfMemory: Story = {
  args: { workspace: { name: 'This Mac', load: LOAD_MEMORY_SHORT, agents: AGENTS_FEWER }, workers: { enabled: true, list: [WORKER_FREE] } },
}

/** Before the first reading: the workspace and its workers say so, and nothing jumps when they come. */
export const Reading: Story = { args: { workspace: { name: 'This Mac', load: null, agents: null }, workers: null } }

/** A worker opened out: the task it runs, with a way to it, what it has free, what it is; it can't be taken out while at work. */
export const WorkerAtWork: Story = { args: { opened: WORKER_AT_WORK.id } }

/** Offline, it says so in red, with nothing it has reported. */
export const WorkerOffline: Story = { args: { opened: WORKER_OFFLINE.id } }

/** One added that has never connected, told apart from one gone offline: in red, with why in a line. */
export const NeverConnected: Story = {
  args: { workers: { enabled: true, list: [WORKER_NEVER, WORKER_AT_WORK, { ...WORKER_OFFLINE, away: { line: 'Since Fri 09:41' } }] } },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement)
    await expect(page.getByText('Never connected')).toBeVisible()
    await expect(page.getByText('Can’t reach This Mac')).toBeVisible()
    await expect(page.getByText('Since Fri 09:41')).toBeVisible()
  },
}

/**
 * Opened out: what it found of its way back over SSH, at the head of its view: why, the likelier fix first with its
 * line, the other, what it tried folded away, and Check again.
 */
export const NeverConnectedOpened: Story = {
  args: { opened: WORKER_NEVER.id, workers: { enabled: true, list: [WORKER_NEVER] }, onReach: fn() },
  play: async ({ canvasElement, args }) => {
    const page = within(canvasElement)
    await userEvent.click(page.getByRole('button', { name: 'What it tried' }))
    await expect(page.getByText('hermes-box isn’t on Tailscale')).toBeVisible()
    await userEvent.click(page.getByRole('button', { name: 'Check again' }))
    await expect(args.onReach).toHaveBeenCalledWith(WORKER_NEVER.id)
  },
}
export const NeverConnectedOpenedDark: Story = { ...NeverConnectedOpened, play: undefined, globals: { theme: 'dark' } }

/** Its check of the way back running again. */
export const NeverConnectedChecking: Story = {
  args: {
    opened: WORKER_NEVER.id,
    workers: {
      enabled: true,
      list: [{ ...WORKER_NEVER, away: { ...WORKER_NEVER.away, reach: { ...REACH_OTHER_NETWORK, checking: true } } }],
    },
    onReach: fn(),
  },
}

/**
 * Added with a code, it reached its workspace once, so it isn't this: one the window can't ask over SSH, gone offline, with
 * since when and the ways back, quiet rather than red, as nothing has been found wrong.
 */
export const OfflineAskedNothing: Story = {
  args: {
    opened: WORKER_OFFLINE.id,
    workers: {
      enabled: true,
      list: [
        {
          ...WORKER_OFFLINE,
          away: {
            line: 'Since Fri 09:41',
            reach: {
              title: 'Linux worker 0fc47e has been offline since Fri 09:41',
              line: 'It may be off, or unable to reach This Mac.',
              tone: 'waiting',
              ways: [
                { title: 'Check it’s on, and its service running', body: 'On it, systemctl --user status althar-worker says.' },
                { title: 'Run Tailscale on both', body: 'Then it reaches This Mac wherever either is.' },
              ],
            },
          },
        },
      ],
    },
  },
}

/** Turned away by their workspace for the Althar they run: which of the two to update, in each one's line. */
export const TurnedAway: Story = {
  args: {
    workers: {
      enabled: true,
      list: [
        { ...WORKER_OFFLINE, away: { line: 'Since Fri 09:41 · Update it to connect' } },
        { ...WORKER_NEVER, away: { never: true, line: 'Update Althar on This Mac to connect' } },
      ],
    },
  },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement)
    await expect(page.getByText('Since Fri 09:41 · Update it to connect')).toBeVisible()
    await expect(page.getByText('Update Althar on This Mac to connect')).toBeVisible()
  },
}

/**
 * One opened out: what to update at the head of its view, said once. The window gives it no update of its own
 * (workerUpdates.ts): it isn't connected to say its release, and its reach already says to update it.
 */
export const TurnedAwayOpened: Story = {
  args: {
    opened: WORKER_OFFLINE.id,
    workers: {
      enabled: true,
      list: [
        {
          ...WORKER_OFFLINE,
          update: undefined,
          away: {
            line: 'Since Fri 09:41 · Update it to connect',
            reach: {
              title: 'Linux worker 0fc47e needs updating',
              line: 'It runs an older Althar than This Mac can talk to.',
              tone: 'failed',
              ways: [
                {
                  title: 'Update Linux worker 0fc47e',
                  body: 'It updates itself within the hour, or the way it was set up, and connects once it has.',
                },
              ],
            },
          },
        },
      ],
    },
  },
}
export const TurnedAwayOpenedDark: Story = { ...TurnedAwayOpened, globals: { theme: 'dark' } }

/** The workspace opened out: its readings beside its memory and its workers, then its Agents at once. */
export const WorkspaceOpened: Story = {
  args: { opened: HOME, workspace: { name: 'This Mac', load: LOAD_MEMORY_SHORT, agents: AGENTS_FEWER } },
}

/** Where the workspace has Althar Cloud: a line for it under Cloud, this month's spend at its end, opening its own page. */
export const WithAltharCloud: Story = { args: { cloud: CLOUD_USE, onCloud } }

/** As narrow as Settings goes: the workers two to a row, then one. */
export const Narrow: Story = { decorators: [width(460)] }

/** A worker opens out from its module and back; a free one is taken out only once the person says so. */
export const OpensAndRemoves: Story = {
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: /Linux worker 98b21d/ }))
    await expect(c.getByRole('heading', { name: 'Linux worker 98b21d' })).toBeInTheDocument()
    await expect(c.getByText('Takes 3 tasks at once')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Remove Linux worker 98b21d' }))
    const page = within(canvasElement.ownerDocument.body)
    await expect(page.getByRole('dialog', { name: 'Remove Linux worker 98b21d?' })).toBeInTheDocument()
    await userEvent.click(page.getByRole('button', { name: 'Remove' }))
    await expect(onRemove).toHaveBeenCalledWith(WORKER_FREE.id, false)
    await userEvent.click(c.getByRole('button', { name: 'Computers' }))
    await expect(c.getByRole('heading', { name: 'Workers' })).toBeInTheDocument()
  },
}

/**
 * A worker its workspace set up takes itself off its computer once removed; offline, it does so once it next connects, and
 * Remove gives the line that does it there now.
 */
export const RemovesAnOfflineWorker: Story = {
  args: { opened: WORKER_OFFLINE.id, workers: { enabled: true, list: [{ ...WORKER_OFFLINE, managed: true }] } },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Remove Linux worker 0fc47e' }))
    const page = within(canvasElement.ownerDocument.body)
    const dialog = within(page.getByRole('dialog', { name: 'Remove Linux worker 0fc47e?' }))
    await expect(dialog.getByText(/takes itself off its computer/)).toBeInTheDocument()
    await expect(dialog.getByText(/althar-worker" uninstall/)).toBeInTheDocument()
    await userEvent.click(dialog.getByRole('button', { name: 'Remove' }))
    await expect(onRemove).toHaveBeenCalledWith(WORKER_OFFLINE.id, false)
  },
}

/**
 * A worker at work on two tasks at once, of the six it takes: each opens from its sheet, and its own Agents at once,
 * worked out from its cores and memory, sits under them.
 */
export const AtWorkOnSeveral: Story = {
  args: { opened: WORKER_AT_WORK.id },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('2 of 6 at work')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Repair token refresh on privilege change · Kestrel' }))
    await expect(onTask).toHaveBeenCalledWith('task_418')
    await expect(c.getByRole('button', { name: 'Sidebar row shows a worker’s load · Halyard' })).toBeInTheDocument()
    await expect(c.getByText('Default for its 64 GB and 16 cores')).toBeInTheDocument()
  },
}

/** The tasks on a worker at work, as its Remove names them: each moves back, and the leads at work there stop first. */
const ON_WORKER = [
  { id: 'task_418', title: 'Repair token refresh on privilege change', project: 'Kestrel', on: 'placed' as const },
  { id: 'task_421', title: 'Sidebar row shows a worker’s load', project: 'Halyard', on: 'placed' as const },
  { id: 'task_430', title: 'Retry the release upload on a dropped connection', project: 'Kestrel', on: 'placed' as const },
  { id: 'task_433', title: 'Move the changelog to the site', project: 'Halyard', on: 'planned' as const },
]

/**
 * Removing a worker at work: Remove names the tasks on it, which move back first, and offers to stop what their leads
 * are doing there rather than refusing.
 */
export const RemovesAWorkerAtWork: Story = {
  args: { opened: WORKER_AT_WORK.id, removeTasks: { state: 'read', tasks: ON_WORKER } },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Remove Linux worker 3c3f9a' }))
    const page = within(canvasElement.ownerDocument.body)
    const dialog = within(page.getByRole('dialog', { name: 'Remove Linux worker 3c3f9a?' }))
    await expect(dialog.getByText('Its tasks move to This Mac first:')).toBeInTheDocument()
    await expect(dialog.getAllByText('At work')).toHaveLength(2)
    await expect(dialog.getByText('Placed')).toBeInTheDocument()
    await expect(dialog.getByText('Planned')).toBeInTheDocument()
    await expect(dialog.getByText('The leads at work there stop first, and pick up on This Mac where they left off.')).toBeInTheDocument()
    await userEvent.click(dialog.getByRole('button', { name: 'Stop its work and remove' }))
    await expect(onRemove).toHaveBeenCalledWith(WORKER_AT_WORK.id, true)
  },
}

/** Remove asked of a worker at work, the dialog open on the tasks that move back. */
export const RemoveAskedAtWork: Story = {
  args: { opened: WORKER_AT_WORK.id, removeTasks: { state: 'read', tasks: ON_WORKER } },
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Remove Linux worker 3c3f9a' }))
    await expect(within(canvasElement.ownerDocument.body).getByRole('button', { name: 'Stop its work and remove' })).toBeInTheDocument()
  },
}

export const RemoveAskedAtWorkDark: Story = { ...RemoveAskedAtWork, globals: { theme: 'dark' } }

/** A free worker with a task placed and one planned on it: both move back, and nothing stops. */
export const RemovesAWorkerWithTasks: Story = {
  args: { opened: WORKER_FREE.id, removeTasks: { state: 'read', tasks: ON_WORKER.slice(2) } },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'Remove Linux worker 98b21d' }))
    const dialog = within(within(canvasElement.ownerDocument.body).getByRole('dialog', { name: 'Remove Linux worker 98b21d?' }))
    await expect(dialog.getByText('Retry the release upload on a dropped connection')).toBeInTheDocument()
    await userEvent.click(dialog.getByRole('button', { name: 'Remove' }))
    await expect(onRemove).toHaveBeenCalledWith(WORKER_FREE.id, false)
  },
}

/**
 * Remove waits for the tasks that move back: while they are found out it can't be pressed, nor where they couldn't be,
 * until they are read again.
 */
export const RemoveWaitsForItsTasks: Story = {
  args: { opened: WORKER_FREE.id, removeTasks: { state: 'reading' } },
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Remove Linux worker 98b21d' }))
    const dialog = within(within(canvasElement.ownerDocument.body).getByRole('dialog', { name: 'Remove Linux worker 98b21d?' }))
    await expect(dialog.getByText('Finding the tasks that move with it…')).toBeInTheDocument()
    await expect(dialog.getByRole('button', { name: 'Remove' })).toBeDisabled()
  },
}

const onRetryRemoveTasks = fn()

/** The tasks on it couldn't be read: Remove waits, and they are read again from the dialog. */
export const RemoveCantReadItsTasks: Story = {
  args: { opened: WORKER_FREE.id, removeTasks: { state: 'failed' }, onRetryRemoveTasks },
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Remove Linux worker 98b21d' }))
    const dialog = within(within(canvasElement.ownerDocument.body).getByRole('dialog', { name: 'Remove Linux worker 98b21d?' }))
    await expect(dialog.getByText('Couldn’t find which tasks move with it, so it can’t be removed yet.')).toBeInTheDocument()
    await expect(dialog.getByRole('button', { name: 'Remove' })).toBeDisabled()
    await userEvent.click(dialog.getByRole('button', { name: 'Try again' }))
    await expect(onRetryRemoveTasks).toHaveBeenCalled()
  },
}

/**
 * Its removal was refused as its leads were at work there, though its sheet, read before, showed it free: asked again,
 * the dialog says their work stops, and its button stops it.
 */
export const RemoveAgainAfterRefusedAtWork: Story = {
  args: { opened: WORKER_FREE.id, removeTasks: { state: 'read', tasks: [] }, removeRefusedAtWork: WORKER_FREE.id },
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Remove Linux worker 98b21d' }))
    const dialog = within(within(canvasElement.ownerDocument.body).getByRole('dialog', { name: 'Remove Linux worker 98b21d?' }))
    await expect(dialog.getByText('The leads at work there stop first, and pick up on This Mac where they left off.')).toBeInTheDocument()
    await userEvent.click(dialog.getByRole('button', { name: 'Stop its work and remove' }))
    await expect(onRemove).toHaveBeenCalledWith(WORKER_FREE.id, true)
  },
}

/** Once removed: what came of each worker taking itself off its computer, as found out over SSH. */
export const AfterRemoving: Story = {
  args: {
    workers: { enabled: true, list: [WORKER_FREE] },
    removed: [
      { id: 'wrk_1', name: 'build-box', state: 'asking' },
      { id: 'wrk_2', name: 'hermes-box', state: 'gone' },
      {
        id: 'wrk_3',
        name: 'ubuntu-runner',
        state: 'gone',
        rule: true,
      },
      { id: 'wrk_4', name: 'old-laptop', state: 'off' },
    ],
    onDismissRemoved: fn(),
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Taking build-box off its computer…')).toBeInTheDocument()
    await expect(c.getByText('hermes-box is off its computer')).toBeInTheDocument()
    await expect(c.getByText(/apparmor_parser -R/)).toBeInTheDocument()
    await expect(c.getByText('Couldn’t reach old-laptop over SSH to see it go')).toBeInTheDocument()
  },
}

export const AfterRemovingDark: Story = { ...AfterRemoving, globals: { theme: 'dark' } }

/**
 * Some of a removed worker stays on its computer: what, and the lines that take it off there; one this window can't ask,
 * and one it couldn't tell.
 */
export const AfterRemovingSomeStays: Story = {
  args: {
    workers: { enabled: true, list: [WORKER_FREE] },
    removed: [
      {
        id: 'wrk_5',
        name: 'build-box',
        state: 'stays',
        stays: ['/home/althar/.local/share/althar-worker'],
        rule: true,
      },
      { id: 'wrk_6', name: 'studio-pc', state: 'later' },
      { id: 'wrk_7', name: 'nas', state: 'unknown' },
      { id: 'wrk_8', name: 'spare-box', state: 'elsewhere' },
    ],
    onDismissRemoved: fn(),
  },
}

/** A worker of an older release runs one task at a time: no number of its own, and a line on updating it. */
export const OlderReleaseOneAtATime: Story = {
  args: {
    opened: WORKER_FREE.id,
    workers: { enabled: true, list: [{ ...WORKER_FREE, atOnce: undefined }] },
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Takes 1 task at a time')).toBeInTheDocument()
    await expect(c.getByText('Its release runs one task at a time. Update it to run several side by side.')).toBeInTheDocument()
  },
}

/**
 * Gone offline during a task: it holds that task's folder until it reconnects and says the work stopped, so Remove
 * waits for that, and says how to get there.
 */
export const OfflineDuringATask: Story = {
  args: {
    opened: WORKER_AT_WORK.id,
    workers: {
      enabled: true,
      list: [{ ...WORKER_AT_WORK, state: 'offline', stranded: true, memoryFree: null, diskFree: null, kind: null }],
    },
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Went offline during Repair token refresh on privilege change')).toBeInTheDocument()
    await expect(c.getByRole('button', { name: 'Remove Linux worker 3c3f9a' })).toBeDisabled()
    await expect(c.getByText(/Start it again so it can stop that work/)).toBeInTheDocument()
  },
}

/** A window on a device paired over the network can't take workers out: Remove says who can. */
export const OnAPairedDevice: Story = {
  args: { opened: WORKER_FREE.id, canRemove: false, workspace: { name: 'studio', load: LOAD_BUSY, agents: AGENTS_BUSY } },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('button', { name: 'Remove Linux worker 98b21d' })).toBeDisabled()
    await expect(
      c.getByText('From a paired device, this window can’t remove workers. A window on studio itself, or over SSH, can.'),
    ).toBeInTheDocument()
  },
}

/**
 * Add a worker to a workspace that takes workers only by its operator's certificates: what it takes, and each line to run
 * for it, the worker left running with its agents; the first step only where the workspace takes none yet.
 */
export const AddAWorkerByHand: Story = {
  render: () => <AddWorkerByHandDialog workspace="This Mac" enabled={false} onClose={fn()} />,
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body)
    await expect(page.getByRole('dialog', { name: 'Add a worker to This Mac' })).toBeInTheDocument()
    await expect(page.getByText('Let this workspace take workers, then restart Althar.')).toBeInTheDocument()
    await expect(page.getByText(/althar workers enroll/)).toBeInTheDocument()
    await expect(page.getByText(/agents\.conf --watch$/)).toBeInTheDocument()
  },
}

/** On a Linux workspace of its own: set up there with althar-host. */
export const AddAWorkerByHandToALinuxWorkspace: Story = {
  render: () => <AddWorkerByHandDialog workspace="studio" enabled={false} standalone onClose={fn()} />,
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body)
    await expect(page.getByRole('dialog', { name: 'Add a worker to studio' })).toBeInTheDocument()
    // Bound where a worker on another computer reaches it, and the workspace's ID read from its status: enrolling gives only the worker's.
    await expect(page.getByText(/althar-host configure-workers --listen-address <private-ip>/)).toBeInTheDocument()
    await expect(page.getByText(/althar-host enroll-worker .* && althar-host status --wait --json$/)).toBeInTheDocument()
    await expect(page.getByText(/at a name the workspace’s certificate covers/)).toBeInTheDocument()
    await expect(page.queryByText(/althar workers/)).toBeNull()
  },
}

const PROJECTS = [
  { id: 'proj_kestrel', name: 'kestrel' },
  { id: 'proj_ledger', name: 'ledger-api' },
  { id: 'proj_site', name: 'site' },
]
/** A worker its workspace set up, just added: connected, its agents from its release, one signed in; no project yet. */
const ADDED = {
  ...WORKER_FREE,
  id: 'wrk_build_box',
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

/** A worker just added: its projects picked here, none yet, and its agents each signed in or not, with Sign in. */
export const WorkerJustAdded: Story = {
  args: {
    opened: ADDED.id,
    workers: { enabled: true, list: [ADDED] },
    allProjects: PROJECTS,
    onProjects: fn(),
    onSignIn: fn(),
  },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText(/Pick the projects it works on/)).toBeInTheDocument()
    await userEvent.click(c.getByRole('checkbox', { name: 'kestrel' }))
    await expect(args.onProjects).toHaveBeenCalledWith(ADDED.id, ['proj_kestrel'])
    await expect(c.getByText('Signed in')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Sign in on this worker' }))
    await expect(args.onSignIn).toHaveBeenCalledWith(ADDED.id, 'codex')
  },
}

/** A worker's failed check, with why, provider sign-in and unavailable workspace agent. */
export const WorkerAgentStatus: Story = {
  args: {
    opened: ADDED.id,
    workers: {
      enabled: true,
      list: [
        {
          ...ADDED,
          agents: [
            { ...ADDED.agents[0]!, started: false, problem: 'Invalid API key · Please run /login' },
            { id: 'opencode', name: 'OpenCode', signedIn: false, providerNames: ['OpenCode Go'] },
            { id: 'copilot-direct', name: 'Copilot', unsupported: true },
          ],
        },
      ],
    },
    onSignIn: fn(),
    onCheckWorker: fn(),
  },
}

/** Its agent signing in, with a one-time code to enter on the provider's page. */
export const WorkerSigningIn: Story = {
  args: {
    opened: ADDED.id,
    workers: { enabled: true, list: [{ ...ADDED, projects: ['kestrel'], projectIds: ['proj_kestrel'] }] },
    allProjects: PROJECTS,
    onProjects: fn(),
    onSignIn: fn(),
    onCancelSignIn: fn(),
    onOpenLink: fn(),
    signingIn: {
      workerId: ADDED.id,
      agent: 'codex',
      step: { kind: 'code', code: 'K7QF-2MXD', page: 'https://auth.openai.com/codex/device' },
    },
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('K7QF-2MXD')).toBeInTheDocument()
    await expect(c.getByText('Enter this code at auth.openai.com/codex/device')).toBeInTheDocument()
  },
}

/** Signing Codex in on a worker that hasn't its program yet: it downloads to the worker first. */
export const WorkerAgentDownloading: Story = {
  args: {
    opened: ADDED.id,
    workers: { enabled: true, list: [{ ...ADDED, projects: ['kestrel'], projectIds: ['proj_kestrel'] }] },
    allProjects: PROJECTS,
    onProjects: fn(),
    onSignIn: fn(),
    onCancelSignIn: fn(),
    onOpenLink: fn(),
    signingIn: { workerId: ADDED.id, agent: 'codex', step: { kind: 'getting', percent: 42 } },
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Downloading to the worker')).toBeInTheDocument()
    await expect(c.getByText('42%')).toBeInTheDocument()
  },
}

/** Signing OpenCode in on a worker: its sign-in is its own command, run on the worker from a terminal here, then Check. */
export const WorkerAgentSignsInInATerminal: Story = {
  args: {
    opened: ADDED.id,
    workers: {
      enabled: true,
      list: [
        {
          ...ADDED,
          projects: ['kestrel'],
          projectIds: ['proj_kestrel'],
          agents: [...ADDED.agents, { id: 'opencode', name: 'OpenCode', mark: Brand.OpenCode, signedIn: false }],
        },
      ],
    },
    allProjects: PROJECTS,
    onProjects: fn(),
    onSignIn: fn(),
    onCheckSignIn: fn(),
    onCancelSignIn: fn(),
    onOpenLink: fn(),
    signingIn: {
      workerId: ADDED.id,
      agent: 'opencode',
      step: {
        kind: 'terminal',
        command: "ssh -t althar@build-box '~/.local/share/althar-worker/programs/opencode/current/opencode auth login --standalone'",
        notYet: true,
      },
    },
  },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText(/ssh -t althar@build-box '.*opencode auth login --standalone'/u)).toBeInTheDocument()
    await expect(c.getByText('Not signed in yet')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Check' }))
    await expect(args.onCheckSignIn).toHaveBeenCalled()
  },
}

/** A worker added with a code whose check found newer Ubuntu keeps its sandbox from starting: what to run there, to copy. */
export const WorkerNotReady: Story = {
  args: {
    opened: ADDED.id,
    workers: {
      enabled: true,
      list: [
        {
          ...ADDED,
          state: 'unready',
          reachable: false,
          projects: ['kestrel'],
          projectIds: ['proj_kestrel'],
          unready: {
            title: 'Its agents’ sandbox can’t start.',
            body: 'This Linux lets only programs it names make the namespaces it needs. Have its administrator run this once there:',
            command:
              'sudo sh -c \'printf "%s\\n" "abi <abi/4.0>," "include <tunables/global>" "profile althar-worker-bwrap /home/althar/.local/share/althar-worker-program/bundle-*/**/bwrap flags=(unconfined) {" "  userns," "}" > /etc/apparmor.d/althar-worker-bwrap && apparmor_parser -r /etc/apparmor.d/althar-worker-bwrap\'',
          },
        },
      ],
    },
    allProjects: PROJECTS,
    onProjects: fn(),
  },
}

export const WorkerNotReadyDark: Story = { ...WorkerNotReady, globals: { theme: 'dark' } }

const SANDBOX_FIX =
  'sudo sh -c \'printf "%s\\n" "abi <abi/4.0>," "include <tunables/global>" "profile althar-worker-bwrap /home/ubuntu/.local/share/althar-worker-program/bundle-*/**/bwrap flags=(unconfined) {" "  userns," "  include if exists <local/althar-worker-bwrap>" "}" > /etc/apparmor.d/althar-worker-bwrap && apparmor_parser -r /etc/apparmor.d/althar-worker-bwrap\''

const BLOCKED: ComputerWorker = {
  ...ADDED,
  name: 'cloud-ubuntu',
  state: 'unready',
  projects: ['kestrel'],
  projectIds: ['proj_kestrel'],
  unready: {
    title: 'Its agents’ sandbox can’t start.',
    body: 'This Linux lets only programs it names make the namespaces it needs. Have its administrator run this once there:',
    command: SANDBOX_FIX,
  },
}

/**
 * A worker reached over SSH whose sandbox an administrator has just let start: Check again runs its check now, says so at
 * once, and its problem goes as soon as the check says the sandbox starts, without waiting for the hourly one.
 */
function CheckAgain(props: Parameters<typeof Held>[0]) {
  const [worker, setWorker] = useState<ComputerWorker>(BLOCKED)
  return (
    <Held
      {...props}
      workers={{ enabled: true, list: [worker] }}
      onCheckWorker={(id) => {
        props.onCheckWorker?.(id)
        setWorker((was) => (was.unready === undefined ? was : { ...was, unready: { ...was.unready, checking: true } }))
        setTimeout(() => {
          const { unready: _cleared, ...ready } = BLOCKED
          setWorker({ ...ready, state: 'free' })
        }, 400)
      }}
    />
  )
}

/** Its sandbox can't start, with Check again under the command for once its administrator has run it. */
export const SandboxCheckAgain: Story = {
  args: { opened: BLOCKED.id, allProjects: PROJECTS, onProjects: fn(), onSignIn: fn(), onCheckWorker: fn() },
  render: (args) => <CheckAgain {...args} />,
}

/** Check again pressed after the fix: Checking… at once, then the problem gone and the worker ready for a task. */
export const SandboxCleared: Story = {
  ...SandboxCheckAgain,
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Can’t take a task yet')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Check again' }))
    await expect(args.onCheckWorker).toHaveBeenCalledWith(BLOCKED.id)
    await expect(c.getByRole('button', { name: 'Checking…' })).toBeDisabled()
    await expect(await c.findByText('Takes 3 tasks at once')).toBeInTheDocument()
    await expect(c.queryByText('Its agents’ sandbox can’t start.')).not.toBeInTheDocument()
  },
}

/** Checked again before the fix took: it still can't start, said beside Check again, with the check's own command. */
export const SandboxStillFails: Story = {
  args: {
    opened: BLOCKED.id,
    workers: { enabled: true, list: [{ ...BLOCKED, unready: { ...BLOCKED.unready!, note: 'Checked again: it still can’t start.' } }] },
    allProjects: PROJECTS,
    onProjects: fn(),
    onCheckWorker: fn(),
  },
}

export const SandboxStillFailsDark: Story = { ...SandboxStillFails, globals: { theme: 'dark' } }

/** Its one agent signed in there couldn't start: it takes no task, which its tile says, in the danger colour, and why. */
export const AgentCantStartWorker: Story = {
  args: { workers: { enabled: true, list: [WORKER_AT_WORK, WORKER_NOT_READY, WORKER_FULL, WORKER_OFFLINE] } },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Not ready')).toBeInTheDocument()
    await expect(c.getByText('Claude Code couldn’t start')).toBeInTheDocument()
    await expect(c.queryByText('Takes 3 tasks at once')).not.toBeInTheDocument()
  },
}

/**
 * Opened: why it couldn't start, in the agent's own words, under it; Sign in again, for a sign-in that ended, and Check
 * again, for one put right on the worker itself, each from its row.
 */
export const AgentCouldNotStart: Story = {
  args: {
    opened: WORKER_NOT_READY.id,
    workers: { enabled: true, list: [WORKER_NOT_READY] },
    onSignIn: fn(),
    onCheckWorker: fn(),
  },
  play: async ({ canvasElement, args }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Couldn’t start')).toBeInTheDocument()
    await expect(c.getByText('Invalid API key · Please run /login')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Sign in again' }))
    await expect(args.onSignIn).toHaveBeenCalledWith(WORKER_NOT_READY.id, 'claude-code')
    await userEvent.click(c.getByRole('button', { name: 'Check again' }))
    await expect(args.onCheckWorker).toHaveBeenCalledWith(WORKER_NOT_READY.id)
  },
}

export const AgentCouldNotStartDark: Story = { ...AgentCouldNotStart, play: undefined, globals: { theme: 'dark' } }

/** Checked again, and it still couldn't start: said beside Check again, its words as the check found them. */
export const AgentStillCouldNotStart: Story = {
  args: {
    opened: WORKER_NOT_READY.id,
    workers: {
      enabled: true,
      list: [
        {
          ...WORKER_NOT_READY,
          agents: [{ ...WORKER_NOT_READY.agents[0]!, note: 'Checked again: it still can’t start.' }],
        },
      ],
    },
    onSignIn: fn(),
    onCheckWorker: fn(),
  },
}

/** Checking it now: Checking… at once, held until the check says. */
export const AgentChecking: Story = {
  args: {
    opened: WORKER_NOT_READY.id,
    workers: {
      enabled: true,
      list: [{ ...WORKER_NOT_READY, agents: [{ ...WORKER_NOT_READY.agents[0]!, checking: true }] }],
    },
    onSignIn: fn(),
    onCheckWorker: fn(),
  },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByRole('button', { name: 'Checking…' })).toBeDisabled()
  },
}

/**
 * Added with a code, out of this window's reach over SSH: it signs in on the worker itself, and checks again by itself,
 * or now with the line it shows to run there.
 */
export const AgentCouldNotStartOutOfReach: Story = {
  args: {
    opened: WORKER_NOT_READY.id,
    workers: { enabled: true, list: [{ ...WORKER_NOT_READY, reachable: false }] },
    onSignIn: fn(),
    onCheckWorker: fn(),
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByRole('button', { name: 'Check again' })).not.toBeInTheDocument()
    await expect(c.getByText(/It checks again by itself within 15 minutes/u)).toBeInTheDocument()
    await expect(c.getByText('systemctl --user start althar-worker-check.service')).toBeInTheDocument()
    await expect(c.getByText('Sign in on the worker itself: this window can’t reach it over SSH.')).toBeInTheDocument()
  },
}

const behind = (worker: ComputerWorker, update: NonNullable<ComputerWorker['update']>): ComputerWorker => ({
  ...worker,
  release: '0.2.2',
  update,
})

/** A newer release out: Workers leads with it, one press for all; a module says only what differs, as the one at work. */
export const WorkersCanUpdate: Story = {
  args: {
    onUpdate: fn(),
    newest: '0.3.0',
    workers: {
      enabled: true,
      list: [
        behind(WORKER_AT_WORK, { state: 'offer', to: '0.3.0' }),
        behind(WORKER_FREE, { state: 'offer', to: '0.3.0' }),
        behind(WORKER_FULL, { state: 'byItself', to: '0.3.0' }),
        WORKER_OFFLINE,
      ],
    },
  },
}

/** Under way: Updating where Free was, how many are done of all, the one at work after its task. */
export const WorkersUpdating: Story = {
  args: {
    onUpdate: fn(),
    newest: '0.3.0',
    workers: {
      enabled: true,
      list: [
        behind(WORKER_AT_WORK, { state: 'afterTask', to: '0.3.0' }),
        behind(WORKER_FREE, { state: 'running', to: '0.3.0', step: 'restarting' }),
        { ...WORKER_FULL, release: '0.3.0', update: { state: 'done', version: '0.3.0' } },
        WORKER_OFFLINE,
      ],
    },
  },
}

/** One that waits for its task to move to its workspace's release: Cancel, or Update anyway, which stops that task. */
export const WorkerWaitsForItsTask: Story = {
  args: {
    onUpdate: fn(),
    onCancelUpdate: fn(),
    onUpdateAnyway: fn(),
    newest: '0.3.0',
    workers: { enabled: true, list: [behind(WORKER_AT_WORK, { state: 'afterTask', to: '0.3.0' }), WORKER_FREE] },
  },
}

/** One opened out whose update failed: why, Try again, the command to run there folded under it, its release beside the newest. */
export const WorkerUpdateFailed: Story = {
  args: {
    opened: WORKER_FREE.id,
    onUpdate: fn(),
    newest: '0.3.0',
    workers: {
      enabled: true,
      list: [
        behind(WORKER_FREE, {
          state: 'failed',
          to: '0.3.0',
          message: '0.3.0 didn’t start there, so it went back to 0.2.2 and takes tasks as before.',
        }),
      ],
    },
  },
}

/**
 * A worker whose git can't fetch a project's repository from its code host: git's own words, then the commands that sign
 * its git in there, each to copy; it checks again by itself once they've run.
 */
export const CantFetch: Story = {
  args: {
    opened: ADDED.id,
    workers: {
      enabled: true,
      list: [
        {
          ...ADDED,
          name: 'hermes-box',
          state: 'unready',
          projects: ['kestrel'],
          projectIds: ['proj_kestrel'],
          cantFetch: [
            {
              repository: 'meridian/kestrel',
              host: 'GitHub',
              problem: 'fatal: could not read Username for ‘https://github.com’: terminal prompts disabled',
              signIn: ['gh auth login', 'gh auth setup-git'],
            },
          ],
        },
      ],
    },
    allProjects: PROJECTS,
    onProjects: fn(),
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Can’t fetch meridian/kestrel')).toBeInTheDocument()
    await expect(c.getByText('Can’t fetch meridian/kestrel from GitHub')).toBeInTheDocument()
    await expect(c.getByText('gh auth setup-git')).toBeInTheDocument()
  },
}

export const CantFetchDark: Story = { ...CantFetch, globals: { theme: 'dark' } }
