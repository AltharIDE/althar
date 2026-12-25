import { words } from '@althar/words'
import type { DomMessagePort } from '@althar/contracts'

import type { WorkspaceState } from '../../workspaces/workspaces'
import { canCall, type Client, receivePort } from './client'
import type { Host } from './Services'

/**
 * Local-only capabilities cannot interpret paths or localhost URLs originating on a remote workspace, and nothing of this
 * computer's own (its files, its clipboard's tokens) reaches a window drawing what a workspace sends. What works on this
 * computer whatever workspace the window is on stays: dictation, whose words are made here before they're sent.
 */
export const hostForWorkspace = (host: Host, state: WorkspaceState): Host => {
  if (state.current.kind === 'local') return host
  // A folder in a distro is this PC's to offer: a window on another workspace has none of its folders.
  const { pages: _pages, canvases: _canvases, report: _report, reportProblem: _reportProblem, wslFolder: _wslFolder, ...native } = host
  const unavailable = () => Promise.reject(new Error(words.app.shared.workspaceConnection.unavailable))
  return {
    ...native,
    pickFolder: unavailable,
    pickFolders: unavailable,
    pickPlace: unavailable,
    grantDropped: unavailable,
    // A file or folder added to a message says why it isn't, where the window has it: pictures go, read in the window.
    attach: (file) => Promise.resolve({ ok: false, name: file.name, why: 'elsewhere' }),
    attachPasted: unavailable,
    grantFound: unavailable,
    findRepositories: unavailable,
    showBackup: unavailable,
    tryAgain: unavailable,
    clipboardToken: () => Promise.resolve(null),
    editorPicture: () => Promise.resolve(null),
  }
}

/**
 * A window on another computer makes a project from what the workspace finds on
 * its own disk: its repositories, each by a grant the workspace made, which is
 * the id it's found by, and the place a clone or a new repository goes. There
 * is no folder picker there, and nothing dropped from this computer is on it.
 */
export const foldersOnWorkspace = (host: Host, client: Pick<Client, 'findWorkspaceFolders' | 'connection'>): Host => {
  // A workspace from before windows made projects there can't say: it isn't asked, and its window asks for it to be updated.
  const says = canCall(client, 'FindWorkspaceFolders')
  const place = async () => (says ? (await client.findWorkspaceFolders()).place : null)
  return {
    ...host,
    findRepositories: async () => {
      if (!says) return { lookedIn: [], repositories: [] }
      const found = await client.findWorkspaceFolders()
      return { lookedIn: found.lookedIn, repositories: found.repositories.map(({ grant, ...one }) => ({ ...one, id: grant })) }
    },
    grantFound: async (id) => id,
    clonePlace: place,
    pickClonePlace: place,
    pickPlace: async () => (await place())?.grant ?? null,
    openFolderAccess: async () => false,
  }
}

/** Listen before any async metadata read; a fast port or connection failure must not disappear during startup. */
export const receiveWorkspaceConnection = async (
  host: Host,
  target: Pick<Window, 'addEventListener' | 'removeEventListener'> = window,
): Promise<{ port: DomMessagePort; workspace: WorkspaceState }> => {
  const abort = new AbortController()
  let received: DomMessagePort | undefined
  let opened = false
  const given = receivePort(target, abort.signal).then((port) => {
    received = port
    return port
  })
  void given.catch(() => undefined)
  let off = () => {}
  let timeout: ReturnType<typeof setTimeout> | undefined
  let state: WorkspaceState = { current: { kind: 'local' }, connection: 'local' }
  let stop: (reason: Error) => void = () => {}
  const stopped = new Promise<never>((_, reject) => {
    stop = reject
  })
  const deadline = (milliseconds: number) => {
    clearTimeout(timeout)
    timeout = setTimeout(
      () =>
        stop(
          new Error(
            state.current.kind !== 'local'
              ? words.app.shared.workspaceConnection.didNotConnect
              : words.app.shared.workspaceConnection.runtimeDidNotStart,
          ),
        ),
      milliseconds,
    )
  }
  deadline(15_000)
  try {
    const failed = new Promise<never>((_, reject) => {
      off =
        host.workspaces?.onState((state) => {
          if (state.current.kind !== 'local' && state.connection === 'disconnected')
            reject(new Error(state.problem ?? words.app.shared.workspaceConnection.disconnected))
        }) ?? (() => {})
    })
    state = (await Promise.race([host.workspaces?.state(), failed, stopped])) ?? state
    if (state.current.kind !== 'local' && state.connection === 'disconnected')
      throw new Error(state.problem ?? words.app.shared.workspaceConnection.disconnected)
    if (state.current.kind !== 'local') deadline(60_000)
    const port = await Promise.race([given, failed, stopped])
    const workspace = (await Promise.race([host.workspaces?.state(), failed, stopped])) ?? state
    if (workspace.current.kind !== 'local' && (workspace.connection !== 'connected' || workspace.identity === undefined))
      throw new Error(words.app.shared.workspaceConnection.unverified)
    opened = true
    return { port, workspace }
  } finally {
    off()
    clearTimeout(timeout)
    abort.abort()
    if (!opened) received?.postMessage([1])
  }
}
