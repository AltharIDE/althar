import { randomUUID } from 'node:crypto'

import { API_VERSION, ClientDeviceId, ClientIdentity, WorkspaceId, workspaceVersionWords, PAIRING_CODE_MAX_LENGTH } from '@althar/contracts'
import { words } from '@althar/words'
import { Schema } from 'effect'

import {
  isWslTarget,
  kindOf,
  targetName,
  type CheckedWorkspace,
  type SetupTarget,
  type WorkspaceKind,
  type WorkspaceProjects,
  type WorkspaceState,
  type WorkspacesOverview,
  type RemoteWorkspace,
  type WindowWorkspace,
} from '../../workspaces/workspaces'
import { type WorkspaceGlances, reportedProjects } from './glances'
import { setupTarget, workspaceName, type workspaceStore } from './store'

export interface HostStatus {
  readonly workspaceId: string
  readonly hostDeviceId: string
  readonly apiVersion: number
  readonly version: string
}
const statusSchema = Schema.Struct({
  workspaceId: WorkspaceId,
  hostDeviceId: ClientDeviceId,
  apiVersion: Schema.Int,
  version: Schema.String.check(Schema.isMaxLength(128)),
})
interface Pending {
  readonly owner: number
  readonly target: SetupTarget
  readonly status: HostStatus
  readonly expires: number
}
interface WindowState {
  readonly state: WorkspaceState
  readonly generation: number
  readonly page: number
}
export type WorkspaceUsageEvent =
  | { readonly name: 'home_pairing'; readonly properties: { readonly outcome: 'paired' | 'failed' | 'cancelled' } }
  | {
      readonly name: 'home_ssh_check' | 'home_wsl_check'
      readonly properties: { readonly outcome: 'verified' | 'failed' | 'cancelled' }
    }
  | {
      readonly name: 'home_connection'
      readonly properties: { readonly transport: WorkspaceKind; readonly outcome: 'connected' | 'failed' | 'disconnected' }
    }
export interface WorkspaceControllerOptions {
  readonly store: ReturnType<typeof workspaceStore>
  readonly pair?: (code: string, name: string, signal: AbortSignal) => Promise<RemoteWorkspace>
  readonly inspect: (target: SetupTarget, signal: AbortSignal) => Promise<HostStatus>
  /**
   * Its window, in the place of the window that asked (`from`, its web contents' id) or `apart` in one of its own: on a
   * project where one is given, or on New project where `fresh` (windows/windows.ts, `openWorkspace`), with a folder
   * there picked by its path where one is given (a WSL folder picked on this computer).
   */
  readonly open: (
    workspace: WindowWorkspace,
    projectId: string | undefined,
    fresh: boolean,
    from: number,
    apart: boolean,
    folder?: string,
  ) => void
  /**
   * The path in its distro of a WSL folder the window picked, by the id main gave it, where it's in `distro`; undefined for
   * one main didn't give, or in another distro.
   */
  readonly wslFolder?: (id: unknown, distro: string) => string | undefined
  readonly changed: (owner: number, state: WorkspaceState) => void
  /** What the chip's menu and Manage workspaces show changed: the saved workspaces, a window and how it stands, or a workspace's projects. */
  readonly overviewChanged?: () => void
  readonly usage?: (event: WorkspaceUsageEvent) => void
  readonly glances?: WorkspaceGlances
  readonly now?: () => number
}
const notAvailable = () => new Error(words.main.app.workspaces.checkExpired)
const notRestorable = () => new Error(words.main.app.workspaces.notRestorable)
const savedId = /^remote_[0-9a-f]{32}$/
const projectIdOf = (value: unknown): string | undefined => {
  if (value === undefined || value === null) return undefined
  if (typeof value !== 'string' || value.length > 128 || !/^[A-Za-z0-9_-]+$/.test(value))
    throw new Error(words.main.app.workspaces.chooseProject)
  return value
}
/** How a window's connection ranks where several are open on one workspace: the best of them is how the workspace stands. */
const RANK: Record<WorkspaceState['connection'], number> = { local: 3, connected: 2, connecting: 1, disconnected: 0 }
const FORGOTTEN_FOR = 30_000

/** Window-scoped, one-use confirmation. A renderer never chooses a workspace identity or claims paired authority. */
export const workspaceController = ({
  store,
  inspect,
  pair,
  open,
  changed,
  overviewChanged = () => {},
  usage = () => {},
  glances,
  wslFolder = () => undefined,
  now = Date.now,
}: WorkspaceControllerOptions) => {
  let accepting = true
  const available = () => {
    if (!accepting) throw new Error(words.main.app.workspaces.closing)
  }
  const windows = new Map<number, WindowState>()
  const checks = new Map<string, Pending>()
  const inspecting = new Map<number, AbortController>()
  const activeInspections = new Set<AbortController>()
  /** Workspaces forgotten a moment ago, by id, held in main so Undo never takes a workspace's identity from a window. */
  const forgotten = new Map<string, { readonly workspace: RemoteWorkspace; readonly index: number; readonly expires: number }>()
  const restorable = () => {
    for (const [id, one] of forgotten) if (one.expires <= now()) forgotten.delete(id)
    return [...forgotten.values()].map((one) => one.workspace)
  }
  const keyOf = (workspace: WindowWorkspace) => (workspace.kind === 'local' ? 'local' : workspace.workspace.workspaceId)
  const state = (owner: number): WorkspaceState => windows.get(owner)?.state ?? { current: { kind: 'local' }, connection: 'local' }
  const cancelCheck = (owner: number) => {
    inspecting.get(owner)?.abort()
    inspecting.delete(owner)
    for (const [id, check] of checks) if (check.owner === owner) checks.delete(id)
  }
  const update = (owner: number, state: WorkspaceState, generation: number) => {
    windows.set(owner, { state, generation, page: windows.get(owner)?.page ?? 0 })
    changed(owner, state)
    overviewChanged()
  }
  /** Every window on a saved workspace takes its new name or connection: the chip says it, and a reconnect uses it. */
  const resaved = (workspace: RemoteWorkspace) => {
    for (const [owner, one] of windows) {
      const { current } = one.state
      if (current.kind !== 'local' && current.workspace.id === workspace.id)
        update(owner, { ...one.state, current: { kind: kindOf(workspace), workspace } }, one.generation)
    }
  }
  const checkOf = (owner: number, checkId: unknown) => {
    const pending = typeof checkId === 'string' ? checks.get(checkId) : undefined
    if (pending === undefined || pending.owner !== owner || pending.expires <= now() || !windows.has(owner)) throw notAvailable()
    checks.delete(checkId as string)
    return pending
  }
  const savedOf = (id: unknown) => {
    if (typeof id !== 'string' || !savedId.test(id)) throw new Error(words.main.app.workspaces.chooseSaved)
    return id
  }
  const opening = (workspace: RemoteWorkspace) => {
    glances?.opened(workspace.id)
  }
  /** A checked workspace as it's saved: reached as it was checked, over SSH or in its distro. */
  const checkedAs = (pending: Pending, name: string): RemoteWorkspace => {
    const base = { id: `remote_${randomUUID().replaceAll('-', '')}`, name, workspaceId: pending.status.workspaceId }
    return isWslTarget(pending.target) ? { ...base, wsl: pending.target } : { ...base, ssh: pending.target }
  }
  return {
    state,
    stopping: () => {
      accepting = false
      for (const stop of activeInspections) stop.abort()
      inspecting.clear()
      checks.clear()
    },
    list: store.list,
    overview: async (): Promise<WorkspacesOverview> => {
      const workspaces = await store.list()
      const windowsBy: Record<string, WorkspaceState['connection']> = {}
      for (const { state } of windows.values()) {
        const key = keyOf(state.current)
        const was = windowsBy[key]
        if (was === undefined || RANK[state.connection] > RANK[was]) windowsBy[key] = state.connection
      }
      const live = (owner: number) => {
        const connection = windows.get(owner)?.state.connection
        return connection === 'local' || connection === 'connected'
      }
      const projects: Record<string, WorkspaceProjects> = {}
      for (const key of new Set(['local', ...workspaces.map((workspace) => workspace.workspaceId), ...(glances?.keys() ?? [])])) {
        const known = glances?.projectsOf(key, live)
        if (known !== undefined) projects[key] = known
      }
      return { workspaces, windows: windowsBy, projects, opened: glances?.openedAt() ?? {} }
    },
    /** Saved ids and identities still wanted in the glances' cache: the saved workspaces', and those that can be put back. */
    wanted: async () => {
      const workspaces = [...(await store.list()), ...restorable()]
      return {
        ids: new Set(workspaces.map((workspace) => workspace.id)),
        keys: new Set(workspaces.map((workspace) => workspace.workspaceId)),
      }
    },
    register: (owner: number, workspace: WindowWorkspace) => {
      available()
      if (windows.has(owner)) throw new Error('This window already belongs to a workspace.')
      windows.set(owner, {
        state: { current: workspace, connection: workspace.kind === 'local' ? 'local' : 'connecting' },
        generation: 0,
        page: 0,
      })
      if (workspace.kind !== 'local') opening(workspace.workspace)
      overviewChanged()
    },
    pair: async (owner: number, code: unknown, name: unknown) => {
      available()
      const label = workspaceName(name)
      if (pair === undefined || typeof code !== 'string' || code.length > PAIRING_CODE_MAX_LENGTH || !windows.has(owner))
        throw new Error(words.main.app.workspaces.usePairingCode)
      if (activeInspections.size >= 8) throw new Error(words.main.app.workspaces.severalPairing)
      cancelCheck(owner)
      const page = windows.get(owner)?.page
      const stop = new AbortController()
      inspecting.set(owner, stop)
      activeInspections.add(stop)
      let paired = false
      try {
        const workspace = await pair(code, label, stop.signal)
        await store.save(workspace)
        paired = true
        overviewChanged()
        if (accepting && !stop.signal.aborted && windows.get(owner)?.page === page)
          open({ kind: 'https', workspace }, undefined, false, owner, false)
      } finally {
        activeInspections.delete(stop)
        if (inspecting.get(owner) === stop) inspecting.delete(owner)
        usage({ name: 'home_pairing', properties: { outcome: paired ? 'paired' : stop.signal.aborted ? 'cancelled' : 'failed' } })
      }
    },
    inspect: async (owner: number, value: unknown): Promise<CheckedWorkspace> => {
      available()
      if (!windows.has(owner)) throw new Error(words.main.app.workspaces.windowGone)
      for (const [id, check] of checks) if (check.expires <= now()) checks.delete(id)
      if (activeInspections.size >= 8) throw new Error(words.main.app.workspaces.severalChecking)
      cancelCheck(owner)
      const target = setupTarget(value)
      const stop = new AbortController()
      inspecting.set(owner, stop)
      activeInspections.add(stop)
      let verified = false
      try {
        const status = Schema.decodeUnknownSync(statusSchema)(await inspect(target, stop.signal))
        if (stop.signal.aborted || !windows.has(owner)) throw notAvailable()
        // A workspace of another major version says which of the two to update.
        if (status.apiVersion !== API_VERSION) throw new Error(workspaceVersionWords(status.apiVersion))
        const checkId = randomUUID()
        checks.set(checkId, { owner, target, status, expires: now() + 5 * 60_000 })
        verified = true
        return { checkId, ...status, target: targetName(target) }
      } finally {
        activeInspections.delete(stop)
        if (inspecting.get(owner) === stop) inspecting.delete(owner)
        usage({
          name: isWslTarget(target) ? 'home_wsl_check' : 'home_ssh_check',
          properties: { outcome: verified ? 'verified' : stop.signal.aborted ? 'cancelled' : 'failed' },
        })
      }
    },
    /** A checked workspace, saved and opened in the window's place: on New project, with a WSL folder picked there, where one is given. */
    connect: async (owner: number, checkId: unknown, name: unknown, folder?: unknown) => {
      available()
      const label = workspaceName(name)
      const pending = checkOf(owner, checkId)
      const page = windows.get(owner)?.page
      const workspace = await store.save(checkedAs(pending, label))
      overviewChanged()
      const path = folder === undefined || !isWslTarget(pending.target) ? undefined : wslFolder(folder, pending.target.distro)
      // Saving settings may outlive its window, but cannot open a replacement window after the caller closed.
      if (accepting && windows.get(owner)?.page === page) {
        opening(workspace)
        open({ kind: kindOf(workspace), workspace }, undefined, path !== undefined, owner, false, path)
      }
    },
    /** A checked workspace saved beside the others, as Manage workspaces offers for a host with another workspace on it: no window opens. */
    save: async (owner: number, checkId: unknown, name: unknown) => {
      available()
      const label = workspaceName(name)
      const pending = checkOf(owner, checkId)
      await store.save(checkedAs(pending, label))
      overviewChanged()
    },
    /** A workspace, from a window: in its place, or `apart` in a window of its own. */
    open: async (owner: number, id: unknown, project?: unknown, fresh?: unknown, apart?: unknown, folder?: unknown) => {
      available()
      if (!windows.has(owner)) throw new Error(words.main.app.workspaces.windowGone)
      const projectId = projectIdOf(project)
      const page = windows.get(owner)?.page
      if (id === 'local') {
        open({ kind: 'local' }, projectId, fresh === true, owner, apart === true)
        return
      }
      const workspace = (await store.list()).find((one) => one.id === id)
      if (workspace === undefined) throw new Error(words.main.app.workspaces.forgotten)
      // A WSL folder picked on this computer opens on New project with it, in its distro's workspace only.
      const path = folder === undefined || workspace.wsl === undefined ? undefined : wslFolder(folder, workspace.wsl.distro)
      if (accepting && windows.get(owner)?.page === page) {
        opening(workspace)
        open({ kind: kindOf(workspace), workspace }, projectId, fresh === true || path !== undefined, owner, apart === true, path)
      }
    },
    rename: async (owner: number, id: unknown, name: unknown) => {
      available()
      if (!windows.has(owner)) throw new Error(words.main.app.workspaces.windowGone)
      const renamed = await store.rename(savedOf(id), workspaceName(name))
      resaved(renamed)
      overviewChanged()
    },
    /** A saved workspace's connection, from this window's check of the new one: kept only where the host has the same workspace. */
    change: async (owner: number, id: unknown, checkId: unknown) => {
      available()
      const saved = savedOf(id)
      const pending = checkOf(owner, checkId)
      const workspace = (await store.list()).find((one) => one.id === saved)
      if (workspace === undefined) throw new Error(words.main.app.workspaces.forgotten)
      if (isWslTarget(pending.target) || workspace.ssh === undefined) throw new Error(words.main.app.workspaceStore.newCode)
      if (pending.status.workspaceId !== workspace.workspaceId)
        throw new Error(words.main.app.workspaces.otherWorkspace(pending.target.target))
      resaved(await store.change(saved, pending.target))
      overviewChanged()
    },
    forget: async (owner: number, id: unknown) => {
      available()
      if (!windows.has(owner) || typeof id !== 'string' || !savedId.test(id)) throw new Error(words.main.app.workspaces.chooseForget)
      const workspaces = await store.list()
      const index = workspaces.findIndex((one) => one.id === id)
      await store.forget(id)
      if (index >= 0) forgotten.set(id, { workspace: workspaces[index]!, index, expires: now() + FORGOTTEN_FOR })
      overviewChanged()
    },
    /** Undo: a workspace this app forgot a moment ago, back where it was, as main held it. */
    restore: async (owner: number, id: unknown) => {
      available()
      if (!windows.has(owner)) throw new Error(words.main.app.workspaces.windowGone)
      restorable()
      const held = typeof id === 'string' ? forgotten.get(id) : undefined
      if (held === undefined) throw notRestorable()
      forgotten.delete(held.workspace.id)
      await store.restore(held.workspace, held.index)
      overviewChanged()
    },
    /** The projects a window reads on its own workspace: by the workspace main gave the window, never one the window names. */
    report: (owner: number, value: unknown) => {
      const window = windows.get(owner)
      if (window === undefined) return
      glances?.report(owner, keyOf(window.state.current), reportedProjects(value))
    },
    begin: (owner: number): { readonly workspace: RemoteWorkspace; readonly generation: number } => {
      available()
      const previous = windows.get(owner)
      if (previous === undefined || previous.state.current.kind === 'local') throw new Error('This window uses its local runtime.')
      const generation = previous.generation + 1
      update(owner, { current: previous.state.current, connection: 'connecting' }, generation)
      return { workspace: previous.state.current.workspace, generation }
    },
    /**
     * The window's connection is made, as who its workspace says: the socket it reaches it by, or, over SSH, the person's
     * device it signed in as, given as the workspace's owner (`ownerDevice`), and no other.
     */
    connected: (owner: number, generation: number, value: unknown, ownerDevice?: string): boolean => {
      const previous = windows.get(owner)
      if (!accepting || previous === undefined || previous.generation !== generation || previous.state.current.kind === 'local')
        return false
      const identity = Schema.decodeUnknownSync(ClientIdentity)(value)
      const { workspace } = previous.state.current
      if (
        identity.workspaceId !== workspace.workspaceId ||
        (identity.role === 'paired_device'
          ? workspace.ssh === undefined || ownerDevice === undefined || identity.deviceId !== ownerDevice
          : identity.role !== 'socket') ||
        (workspace.https !== undefined && identity.deviceId !== workspace.https.deviceId)
      )
        throw new Error(words.main.app.workspaces.unexpectedIdentity)
      update(owner, { current: previous.state.current, connection: 'connected', identity }, generation)
      if (previous.state.connection === 'connecting')
        usage({ name: 'home_connection', properties: { transport: previous.state.current.kind, outcome: 'connected' } })
      return true
    },
    disconnected: (owner: number, generation: number, problem = words.main.app.workspaces.disconnected) => {
      const previous = windows.get(owner)
      if (previous === undefined || previous.generation !== generation || previous.state.current.kind === 'local') return
      update(owner, { current: previous.state.current, connection: 'disconnected', problem }, generation)
      if (accepting && (previous.state.connection === 'connecting' || previous.state.connection === 'connected'))
        usage({
          name: 'home_connection',
          properties: {
            transport: previous.state.current.kind,
            outcome: previous.state.connection === 'connecting' ? 'failed' : 'disconnected',
          },
        })
    },
    isCurrent: (owner: number, generation: number) => accepting && windows.get(owner)?.generation === generation,
    /** The window's check is called off: the form changed, or closed. What it reads of its workspace stays live. */
    cancel: (owner: number) => {
      cancelCheck(owner)
      const previous = windows.get(owner)
      if (previous !== undefined) windows.set(owner, { ...previous, page: previous.page + 1 })
    },
    /** The window loads its page again: its check is called off, and what it reported of its workspace isn't live until it reads again. */
    navigating: (owner: number) => {
      cancelCheck(owner)
      glances?.drop(owner)
      const previous = windows.get(owner)
      if (previous !== undefined) windows.set(owner, { ...previous, page: previous.page + 1 })
    },
    closed: (owner: number) => {
      cancelCheck(owner)
      glances?.drop(owner)
      if (windows.delete(owner)) overviewChanged()
    },
  }
}
