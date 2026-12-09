import { randomUUID } from 'node:crypto'

import { API_VERSION, ClientDeviceId, ClientIdentity, WorkspaceId, workspaceVersionWords, PAIRING_CODE_MAX_LENGTH } from '@althar/contracts'
import { Schema } from 'effect'

import type {
  CheckedWorkspace,
  WorkspaceProjects,
  WorkspaceState,
  WorkspacesOverview,
  RemoteWorkspace,
  SshWorkspaceTarget,
  WindowWorkspace,
} from '../../workspaces/workspaces'
import { type WorkspaceGlances, reportedProjects } from './glances'
import { workspaceName, workspaceTarget, type workspaceStore } from './store'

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
  readonly target: SshWorkspaceTarget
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
  | { readonly name: 'home_ssh_check'; readonly properties: { readonly outcome: 'verified' | 'failed' | 'cancelled' } }
  | {
      readonly name: 'home_connection'
      readonly properties: { readonly transport: 'ssh' | 'https'; readonly outcome: 'connected' | 'failed' | 'disconnected' }
    }
export interface WorkspaceControllerOptions {
  readonly store: ReturnType<typeof workspaceStore>
  readonly pair?: (code: string, name: string, signal: AbortSignal) => Promise<RemoteWorkspace>
  readonly inspect: (target: SshWorkspaceTarget, signal: AbortSignal) => Promise<HostStatus>
  /**
   * Its window, in the place of the window that asked (`from`, its web contents' id) or `apart` in one of its own: on a
   * project where one is given, or on New project where `fresh` (windows/windows.ts, `openWorkspace`).
   */
  readonly open: (workspace: WindowWorkspace, projectId: string | undefined, fresh: boolean, from: number, apart: boolean) => void
  readonly changed: (owner: number, state: WorkspaceState) => void
  /** What the chip's menu and Manage workspaces show changed: the saved workspaces, a window and how it stands, or a workspace's projects. */
  readonly overviewChanged?: () => void
  readonly usage?: (event: WorkspaceUsageEvent) => void
  readonly glances?: WorkspaceGlances
  readonly now?: () => number
}
const notAvailable = () => new Error('This workspace check expired or belongs to another window. Check the host again.')
const notRestorable = () => new Error('This workspace can’t be put back now. Check its host to connect again.')
const savedId = /^remote_[0-9a-f]{32}$/
const projectIdOf = (value: unknown): string | undefined => {
  if (value === undefined || value === null) return undefined
  if (typeof value !== 'string' || value.length > 128 || !/^[A-Za-z0-9_-]+$/.test(value))
    throw new Error('Choose a project on the workspace.')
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
  now = Date.now,
}: WorkspaceControllerOptions) => {
  let accepting = true
  const available = () => {
    if (!accepting) throw new Error('Althar is closing its workspace connections.')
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
        update(owner, { ...one.state, current: { kind: workspace.https === undefined ? 'ssh' : 'https', workspace } }, one.generation)
    }
  }
  const checkOf = (owner: number, checkId: unknown) => {
    const pending = typeof checkId === 'string' ? checks.get(checkId) : undefined
    if (pending === undefined || pending.owner !== owner || pending.expires <= now() || !windows.has(owner)) throw notAvailable()
    checks.delete(checkId as string)
    return pending
  }
  const savedOf = (id: unknown) => {
    if (typeof id !== 'string' || !savedId.test(id)) throw new Error('Choose a saved workspace.')
    return id
  }
  const opening = (workspace: RemoteWorkspace) => {
    glances?.opened(workspace.id)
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
        throw new Error('Use a pairing code from the host in an open Althar window.')
      if (activeInspections.size >= 8) throw new Error('Several workspaces are being connected. Try again shortly.')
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
      if (!windows.has(owner)) throw new Error('This window is no longer open.')
      for (const [id, check] of checks) if (check.expires <= now()) checks.delete(id)
      if (activeInspections.size >= 8) throw new Error('Several hosts are being checked. Try again shortly.')
      cancelCheck(owner)
      const target = workspaceTarget(value)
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
        return { checkId, ...status, target: target.target }
      } finally {
        activeInspections.delete(stop)
        if (inspecting.get(owner) === stop) inspecting.delete(owner)
        usage({ name: 'home_ssh_check', properties: { outcome: verified ? 'verified' : stop.signal.aborted ? 'cancelled' : 'failed' } })
      }
    },
    connect: async (owner: number, checkId: unknown, name: unknown) => {
      available()
      const label = workspaceName(name)
      const pending = checkOf(owner, checkId)
      const page = windows.get(owner)?.page
      const workspace = await store.save({
        id: `remote_${randomUUID().replaceAll('-', '')}`,
        name: label,
        workspaceId: pending.status.workspaceId,
        ssh: pending.target,
      })
      overviewChanged()
      // Saving settings may outlive its window, but cannot open a replacement window after the caller closed.
      if (accepting && windows.get(owner)?.page === page) {
        opening(workspace)
        open({ kind: workspace.https === undefined ? 'ssh' : 'https', workspace }, undefined, false, owner, false)
      }
    },
    /** A checked workspace saved beside the others, as Manage workspaces offers for a host with another workspace on it: no window opens. */
    save: async (owner: number, checkId: unknown, name: unknown) => {
      available()
      const label = workspaceName(name)
      const pending = checkOf(owner, checkId)
      await store.save({
        id: `remote_${randomUUID().replaceAll('-', '')}`,
        name: label,
        workspaceId: pending.status.workspaceId,
        ssh: pending.target,
      })
      overviewChanged()
    },
    /** A workspace, from a window: in its place, or `apart` in a window of its own. */
    open: async (owner: number, id: unknown, project?: unknown, fresh?: unknown, apart?: unknown) => {
      available()
      if (!windows.has(owner)) throw new Error('This window is no longer open.')
      const projectId = projectIdOf(project)
      const page = windows.get(owner)?.page
      if (id === 'local') {
        open({ kind: 'local' }, projectId, fresh === true, owner, apart === true)
        return
      }
      const workspace = (await store.list()).find((one) => one.id === id)
      if (workspace === undefined) throw new Error('This saved workspace was forgotten. Check its host to connect again.')
      if (accepting && windows.get(owner)?.page === page) {
        opening(workspace)
        open({ kind: workspace.https === undefined ? 'ssh' : 'https', workspace }, projectId, fresh === true, owner, apart === true)
      }
    },
    rename: async (owner: number, id: unknown, name: unknown) => {
      available()
      if (!windows.has(owner)) throw new Error('This window is no longer open.')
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
      if (workspace === undefined) throw new Error('This saved workspace was forgotten. Check its host to connect again.')
      if (pending.status.workspaceId !== workspace.workspaceId) throw new Error(`${pending.target.target} has a different workspace.`)
      resaved(await store.change(saved, pending.target))
      overviewChanged()
    },
    forget: async (owner: number, id: unknown) => {
      available()
      if (!windows.has(owner) || typeof id !== 'string' || !savedId.test(id)) throw new Error('Choose a saved workspace to forget.')
      const workspaces = await store.list()
      const index = workspaces.findIndex((one) => one.id === id)
      await store.forget(id)
      if (index >= 0) forgotten.set(id, { workspace: workspaces[index]!, index, expires: now() + FORGOTTEN_FOR })
      overviewChanged()
    },
    /** Undo: a workspace this app forgot a moment ago, back where it was, as main held it. */
    restore: async (owner: number, id: unknown) => {
      available()
      if (!windows.has(owner)) throw new Error('This window is no longer open.')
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
    connected: (owner: number, generation: number, value: unknown): boolean => {
      const previous = windows.get(owner)
      if (!accepting || previous === undefined || previous.generation !== generation || previous.state.current.kind === 'local')
        return false
      const identity = Schema.decodeUnknownSync(ClientIdentity)(value)
      if (
        identity.workspaceId !== previous.state.current.workspace.workspaceId ||
        identity.role !== 'socket' ||
        (previous.state.current.workspace.https !== undefined && identity.deviceId !== previous.state.current.workspace.https.deviceId)
      )
        throw new Error('The workspace returned an unexpected identity or authority.')
      update(owner, { current: previous.state.current, connection: 'connected', identity }, generation)
      if (previous.state.connection === 'connecting')
        usage({ name: 'home_connection', properties: { transport: previous.state.current.kind, outcome: 'connected' } })
      return true
    },
    disconnected: (owner: number, generation: number, problem = 'The workspace disconnected. Reconnect to see its latest state.') => {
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
