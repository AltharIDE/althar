import { useQuery } from '@tanstack/react-query'
import { useState, useSyncExternalStore } from 'react'
import type { WorkspaceUpdateOffer, WorkspaceUpdateRun } from '@althar/ui/screens'
import { words } from '@althar/words'

import {
  LAST_WITHOUT_MAKING_PROJECTS,
  releaseBrings,
  type WorkspaceSetup,
  type WorkspaceUpdateCheck,
  type WorkspacesHost,
  type WorkspacesOverview,
  type RemoteWorkspace,
  type WindowWorkspace,
} from '../../../workspaces/workspaces'

import { useServices } from '../../data/Services'
import { device } from '../../shared/words/device'
import { useFollowed, useWorkspaceName, useWorkspaceState } from '../../shared/words/workspaceName'

/*
 * What the window's workspaces share: where its own workspace stands, what main knows
 * of every workspace (kept current as main says it changes), and what is open over
 * the window: the chip's menu, Connect a workspace, or Manage workspaces.
 */

const text = words.app.connections.useWorkspaces

export const workspaceProblem = (error: unknown) =>
  error instanceof Error ? error.message.replace(/^Error invoking remote method '[^']+': (?:Error: )?/, '') : text.unchanged

// The window's own workspace, by its state and its name: what several features say of where things are (shared/words/workspaceName.ts).
export { useWorkspaceName, useWorkspaceState }

/** The launcher a workspace's SSH connection runs where none is saved for it (transport-node's sshArguments): where Althar installs one. */
export const USUAL_LAUNCHER = '"${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher"'

const quoted = (value: string) => `'${value.replaceAll("'", "'\\''")}'`

/**
 * How the window's workspace updates, run there (apps/host/README.md, Managed
 * releases and updates), and how sure the window is of it. Over SSH, by the
 * launcher and profile its connection runs, so it's the very installation
 * the window talks to: `known` where that's where Althar installs one,
 * `custom` where it's one saved for the workspace, which may be a source
 * checkout's. In WSL, Althar installed it, where it always does: `known`.
 * Paired, or before the window knows, the window can't see how it was
 * installed: `unknown`, by where Althar installs one.
 */
export interface WorkspaceUpdate {
  readonly command: string
  readonly installed: 'known' | 'custom' | 'unknown'
}

export const updateOf = (current: WindowWorkspace | undefined): WorkspaceUpdate => {
  const ssh = current === undefined || current.kind === 'local' ? undefined : current.workspace.ssh
  const launcher = ssh?.launcher === undefined ? USUAL_LAUNCHER : quoted(ssh.launcher)
  const profile = ssh?.profile === undefined ? '' : ` --profile ${quoted(ssh.profile)}`
  return {
    command: `sh ${launcher} update --apply --wait${profile}`,
    installed:
      current !== undefined && current.kind === 'wsl'
        ? 'known'
        : ssh === undefined
          ? 'unknown'
          : ssh.launcher === undefined
            ? 'known'
            : 'custom',
  }
}

/** Where a saved workspace is, under its name: its SSH target, its address, or WSL on this PC. */
export const whereOf = (workspace: RemoteWorkspace) =>
  workspace.wsl !== undefined ? words.app.connections.wsl.where(device.this) : (workspace.ssh?.target ?? workspace.https?.origin ?? '')

/** A saved workspace's glyph: a terminal for a distro in WSL on this PC, a home for another computer's. */
export const glyphOf = (workspace: RemoteWorkspace) => (workspace.wsl !== undefined ? ('terminal' as const) : ('home' as const))

/** How the workspace the window is on updates, as its connection says. */
export const useWorkspaceUpdate = (): WorkspaceUpdate => {
  const { host } = useServices()
  return updateOf(useWorkspaceState(host.workspaces)?.current)
}

type Running = 'idle' | 'running' | 'done' | { readonly problem: string } | { readonly confirm: WorkspaceUpdateCheck }

/**
 * An older workspace's update, for its window to offer: run by the window itself where it reaches the workspace over SSH by the
 * launcher Althar installs (`known`), each step as it really stands (the release coming down while the connection
 * holds, the workspace restarting once it drops), and the window reconnecting onto the new release once it answers; where
 * the window can't, the command to run there and Check again. `onDone` goes just before the window reconnects.
 *
 * Only where a published release would help: the newest is looked for first, and where it's no newer than the last
 * without making projects, the workspace is told none is out yet (`release: 'unreleased'`), with Check again looking anew.
 * A workspace run from its own launcher may be a source checkout's, which pulling brings it, so it isn't asked; where the
 * newest can't be found out, the update is offered, and says itself how it went.
 *
 * Where the newest release moves the workspace's data to a new format (a migration, nearly every release), it's asked
 * about first, in a word: the window looks at what the update changes as it's offered, so the press asks at once, and
 * where it hadn't yet, main answers that it needs asking. Accepted, it goes for that release only.
 */
export const useWorkspaceUpdating = (
  older: boolean,
  onDone?: () => void,
  /** The last release without what the workspace lacks: its update is offered only once a release past it is out. */
  since: string = LAST_WITHOUT_MAKING_PROJECTS,
): {
  readonly offer: WorkspaceUpdateOffer
  readonly onUpdate?: () => void
  readonly onCancelUpdate?: () => void
  readonly onCheckAgain: () => void
} => {
  const { host } = useServices()
  const workspaces = host.workspaces
  const state = useWorkspaceState(workspaces)
  const overview = useWorkspacesOverview(workspaces)
  const { command, installed } = updateOf(state?.current)
  const [running, setRunning] = useState<Running>('idle')
  const asked = workspaces?.release
  const [fresh, setFresh] = useState(0)
  const news = useQuery({
    queryKey: ['workspaces', 'hostRelease', fresh],
    queryFn: () => asked?.(fresh > 0) ?? Promise.resolve(null),
    enabled: older && asked !== undefined && installed !== 'custom' && state !== null,
    staleTime: 5 * 60_000,
    retry: false,
    placeholderData: (previous) => previous,
  })
  // Its restart stops what's running there: the tasks this window, or another on the workspace, last counted.
  const workspace = state !== null && state.current.kind !== 'local' ? state.current.workspace.workspaceId : null
  const busy = workspace === null ? 0 : (overview?.projects[workspace]?.list.reduce((sum, one) => sum + one.working, 0) ?? 0)
  const connected = state?.connection === 'connected'
  const reconnect = () => void workspaces?.reconnect().catch(() => undefined)
  const update = workspaces?.update
  const asking = workspaces?.updateCheck
  const checked = useQuery({
    queryKey: ['workspaces', 'updateCheck', workspace],
    queryFn: () => asking?.() ?? Promise.reject(new Error('No check')),
    enabled: older && asking !== undefined && update !== undefined && installed === 'known' && workspace !== null,
    staleTime: 5 * 60_000,
    retry: false,
  }).data
  const moving = checked?.change === 'data' ? checked : undefined
  if (asked !== undefined && installed !== 'custom' && running === 'idle') {
    if (news.isPending || news.isFetching) return { offer: { command, installed, release: 'checking' }, onCheckAgain: reconnect }
    if (news.data != null && !releaseBrings(news.data, since))
      return { offer: { command, installed, release: 'unreleased' }, onCheckAgain: () => setFresh((at) => at + 1) }
  }
  if (update === undefined || installed !== 'known') return { offer: { command, installed }, onCheckAgain: reconnect }
  const run: WorkspaceUpdateRun =
    running === 'idle'
      ? { state: 'idle', ...(busy > 0 ? { busy } : {}), ...(moving === undefined ? {} : { moves: true }) }
      : typeof running === 'object' && 'confirm' in running
        ? { state: 'confirm', from: running.confirm.from, to: running.confirm.to, ...(busy > 0 ? { busy } : {}) }
        : running === 'running' || running === 'done'
          ? {
              state: 'running',
              step: running === 'done' ? 'reconnecting' : connected ? 'getting' : 'restarting',
            }
          : // The connection dropped on the way: the workspace may be serving its old release again, for a Reconnect.
            { state: 'failed', problem: running.problem, ...(connected ? {} : { offline: true }) }
  return {
    offer: { command, installed, run },
    // oxlint-disable-next-line althar/press-at-once -- Long work, shown under way from the press (running): what it did is only the workspace's to say.
    onUpdate: () => {
      if (running === 'running' || running === 'done') return
      const accepted = typeof running === 'object' && 'confirm' in running ? running.confirm.to : undefined
      // Known to move its data: asked at once, before anything runs.
      if (accepted === undefined && moving !== undefined) return setRunning({ confirm: moving })
      setRunning('running')
      update(accepted).then(
        (updated) => {
          if (updated.state === 'confirm') return setRunning({ confirm: updated.check })
          setRunning('done')
          onDone?.()
          reconnect()
        },
        (error: unknown) => setRunning({ problem: workspaceProblem(error) }),
      )
    },
    onCancelUpdate: () => setRunning('idle'),
    onCheckAgain: reconnect,
  }
}

/** Every workspace, as main knows it; null until first read. */
export const useWorkspacesOverview = (workspaces: WorkspacesHost | undefined): WorkspacesOverview | null =>
  useFollowed(workspaces?.overview, workspaces?.onOverview)

/** A workspace being set up over SSH, as main tells it; null while there's none, and until first read. */
export const useWorkspaceSetup = (workspaces: WorkspacesHost | undefined): WorkspaceSetup | null =>
  useFollowed(workspaces?.setup, workspaces?.onSetup)

/** Asks the window to show its workspaces, as File › Computers… does: the chip's menu, or Connect a workspace where there's no chip yet. */
export const showWorkspaces = () => window.dispatchEvent(new Event('althar:show-workspaces'))

export type WorkspacesDialog = 'connect' | 'manage' | 'phones' | null
interface WorkspacesUi {
  readonly menu: boolean
  readonly dialog: WorkspacesDialog
  /** How many chips are drawn: with none, there's no menu to open. */
  readonly chips: number
  /** Add a worker…, asked from the menu: Settings › Computers opens it as it shows. */
  readonly addWorker: boolean
  /** A workspace the window is going to, by its name, until its window takes this one's place (otherWorkspaces.ts). */
  readonly going: string | null
  /** Why the window couldn't go to a workspace, said at the menu's top until it's opened again. */
  readonly problem: string | null
}
let ui: WorkspacesUi = { menu: false, dialog: null, chips: 0, addWorker: false, going: null, problem: null }
const listeners = new Set<() => void>()
/** What is open over this window for its workspaces. Each window is its own page, so this is the window's own. */
export const workspacesUi = {
  get: () => ui,
  set: (next: Partial<WorkspacesUi>) => {
    ui = { ...ui, ...next }
    for (const listener of listeners) listener()
  },
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => void listeners.delete(listener)
  },
}
export const useWorkspacesUi = () => useSyncExternalStore(workspacesUi.subscribe, workspacesUi.get)

/** The key main files a workspace's window and projects under: `local`, or the workspace's identity. */
export const keyOf = (workspace: { readonly id: string; readonly workspaceId?: string } | 'local') =>
  workspace === 'local' || workspace.id === 'local' ? 'local' : (workspace.workspaceId ?? workspace.id)

/** How a workspace's window stands: connected, on its way, dropped, or none open. This computer is always here. */
export type Liveness = 'live' | 'connecting' | 'down' | 'rest'
export const livenessOf = (overview: WorkspacesOverview | null, workspace: RemoteWorkspace | 'local'): Liveness => {
  if (workspace === 'local') return 'live'
  const connection = overview?.windows[workspace.workspaceId]
  return connection === 'connected' ? 'live' : connection === 'connecting' ? 'connecting' : connection === 'disconnected' ? 'down' : 'rest'
}

/** "40 minutes ago", "Yesterday", "6 days ago": when a workspace was last opened. */
export const openedAgo = (at: number | undefined, now = Date.now()) => {
  if (at === undefined) return text.notOpened
  const minutes = Math.max(0, Math.round((now - at) / 60_000))
  if (minutes < 2) return text.justNow
  if (minutes < 60) return text.minutesAgo(minutes)
  if (minutes < 60 * 24) return text.hoursAgo(Math.round(minutes / 60))
  if (minutes < 60 * 48) return text.yesterday
  return text.daysAgo(Math.round(minutes / 60 / 24))
}

/** The host, without its user. */
export const hostOf = (target: string) => target.split('@').at(-1) ?? target
/** A name to start from: the host, without its user or domain. */
export const nameFrom = (target: string) => hostOf(target.trim()).replace(/\..*$/, '')
