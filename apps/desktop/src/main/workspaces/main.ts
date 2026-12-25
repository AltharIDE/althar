import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { hostname } from 'node:os'
import { join } from 'node:path'
import { decodePairingCode, prepareApprovalKeyEnrollment, preparePermissionApproval, signDeviceMessage } from '@althar/transport-node'
import { API_VERSION, ClientIdentity, NewServer, PermissionApproval, RelayNames, SyncedAgent } from '@althar/contracts'
import { connectionCredentials, type ProtectCredential } from './credentials'
import { locale, words } from '@althar/words'
import { Effect, Option, Schema } from 'effect'
import {
  app,
  BrowserWindow,
  dialog,
  MessageChannelMain,
  shell,
  utilityProcess,
  webContents,
  type IpcMainInvokeEvent,
  type WebContents,
} from 'electron'
import { sshEnvironment, sshProgram, wslProgram } from '@althar/transport-node'

import {
  isWslTarget,
  SETUP_ACTIONS,
  type SetupAction,
  type WorkspaceState,
  type WindowWorkspace,
  type WslLook,
} from '../../workspaces/workspaces'
import { answer, handPort, hear, tell } from '../ipc/ipc'
import { workspaceController, type WorkspaceUsageEvent } from './controller'
import { editorsInWsl, editorsOverSsh, isWorkspacePlace, linksInWsl, linksOverSsh } from './editors'
import { workspaceGlances } from './glances'
import { workspaceAttention, type HomeAttentionEvents } from './attention'
import { ADD, addTo, askDialog, ownSkillsIn, PRESSED_AGAIN, shownOf } from './servers'
import { homePictures } from './pictures'
import { connectWorkspaceProcess, dialed, inspectWorkspaceProcess, pairWorkspaceProcess, relayedDials } from './process'
import { workspacePartition, workspaceWindowAllows } from '../ipc/policy'
import { findRelease, findWorkerRelease, HOST_RELEASE_KEYS, newestHostVersion, workerRelease } from './release'
import { canSetUp, workspaceSetups, nativeSetupSystem, runProgram } from './setup'
import { setupTarget, workspaceStore, savedWorkspace } from './store'
import { workspaceUpdates } from './update'
import { workspaceOwners } from './owner'
import { startWorkerSetups } from './workerMain'
import type { WorkerLog } from './workerSetup'
import { lookAtWsl } from './wsl/distros'
import { wslKeepers } from './wsl/keeper'
import type { WslFolders } from './wsl/paths'

/**
 * Where a new workspace's release comes from: the pinned keys, and in a build from source, a release of your own to try
 * (ALTHAR_HOST_RELEASE_KEY, a public key's PEM file, and ALTHAR_HOST_RELEASE_MANIFEST, its manifest's address), and
 * another folder's OpenSSH programs, for setting workspaces up and reaching them, as the end-to-end specs give a server of their
 * own (ALTHAR_SSH_TOOLS).
 */
const sshTools = () => (app.isPackaged ? undefined : process.env.ALTHAR_SSH_TOOLS)
const releaseSource = () => {
  const own = app.isPackaged ? undefined : process.env.ALTHAR_HOST_RELEASE_KEY
  let keys = HOST_RELEASE_KEYS
  try {
    // oxlint-disable-next-line althar/off-the-thread -- not a process: one small file, read once as main starts.
    if (own !== undefined) keys = [...keys, readFileSync(own, 'utf8')]
  } catch {
    // Without it, the pinned keys alone.
  }
  const manifest = app.isPackaged ? undefined : process.env.ALTHAR_HOST_RELEASE_MANIFEST
  const tools = sshTools()
  return { keys, ...(manifest === undefined ? {} : { manifest }), ...(tools === undefined ? {} : { tools }) }
}

export const startWorkspaceConnections = ({
  profile,
  entry,
  mine,
  open,
  log,
  logs,
  protect,
  usage,
  attention: told,
  thisComputer,
  relayed,
  wslFolders,
}: {
  /** The WSL folders picked or dropped on New project in this run, by the ids their windows hold them by (places/folders.ts). */
  readonly wslFolders: WslFolders
  /** Whether a workspace is reached through Althar's relay too, where its own address doesn't answer: the Accounts flag (dialed). */
  readonly relayed: () => boolean
  /** What each workspace with a window open says needs the person, for main's notifications and count (attention.ts). */
  readonly attention: Pick<HomeAttentionEvents, 'heard' | 'gone'>
  /**
   * This computer's own MCP servers, as a server is added, and the skills the person added here from GitHub, as its
   * runtime says them: for a window on another workspace to offer there. Anything, as another process says it, or nothing.
   */
  readonly thisComputer: { readonly servers: () => Promise<unknown>; readonly skills: () => Promise<unknown> }
  /** main.log at each level, for what adding a worker does. */
  readonly logs: WorkerLog
  readonly protect: ProtectCredential
  readonly profile: string
  readonly entry: string
  readonly mine: (contents: WebContents) => boolean
  /** A workspace's window, in the place of the window that asked or apart (windows/windows.ts, `openWorkspace`). */
  readonly open: (
    workspace: WindowWorkspace,
    projectId: string | undefined,
    fresh: boolean,
    from: number,
    apart: boolean,
    folder?: string,
  ) => void
  readonly log: (message: string) => void
  readonly usage: (event: WorkspaceUsageEvent) => void
}) => {
  const connections = new Map<number, ReturnType<typeof connectWorkspaceProcess>>()
  const approvals = new Map<number, AbortController>()
  /* This computer's servers being added to a window's workspace, by the window: given up as the window or its connection goes. */
  const adding = new Map<number, AbortController>()
  const children = new Map<Electron.UtilityProcess, Promise<void>>()
  let processes = 0
  const fork = () => {
    if (processes >= 24) throw new Error(words.main.app.workspaceConnections.severalClosing)
    const child = utilityProcess.fork(entry, [], {
      serviceName: 'Althar workspace connection',
      stdio: 'pipe',
      env: {
        ...sshEnvironment(process.env),
        ALTHAR_LOCALE_IN_USE: locale,
        ...(process.env.FLATPAK_ID === undefined ? {} : { FLATPAK_ID: process.env.FLATPAK_ID }),
        ...(sshTools() === undefined ? {} : { ALTHAR_SSH_TOOLS: sshTools() }),
      },
    })
    processes++
    children.set(
      child,
      new Promise((resolve) => {
        child.once('exit', () => {
          processes--
          children.delete(child)
          resolve()
        })
      }),
    )
    // The worker exposes only bounded public errors. Never copy its raw output or SSH diagnostics into app logs.
    child.stdout?.resume()
    child.stderr?.resume()
    return child
  }
  const tellState = (owner: number, state: WorkspaceState) => {
    if (state.connection !== 'connected') adding.get(owner)?.abort()
    const contents = BrowserWindow.getAllWindows().find((window) => window.webContents.id === owner)?.webContents
    if (contents !== undefined && !contents.isDestroyed()) tell(contents, 'althar:workspace-state', state)
  }
  const store = workspaceStore(profile)
  // The distros with a workspace Althar set up or opened in this run, kept running while it's open (wsl/keeper.ts).
  const keepers = wslKeepers()
  const credentials = connectionCredentials(profile, protect)
  const forgottenKeys = new Map<string, { restore: () => Promise<void>; timer: ReturnType<typeof setTimeout> }>()
  let keyChanges: Promise<unknown> = Promise.resolve()
  let queuedKeyChanges = 0
  const changingKey = <A>(change: () => Promise<A>): Promise<A> => {
    if (queuedKeyChanges >= 16) return Promise.reject(new Error(words.main.app.workspaceConnections.busy))
    queuedKeyChanges++
    const next = keyChanges.then(change).finally(() => {
      queuedKeyChanges--
    })
    keyChanges = next.catch(() => undefined)
    return next
  }
  // What the chip's menu and Manage workspaces show, sent to every window at most once a frame however much changed at once.
  let telling: ReturnType<typeof setTimeout> | undefined
  const overviewChanged = () => {
    if (telling !== undefined) return
    telling = setTimeout(() => {
      telling = undefined
      void controller
        .overview()
        .then((overview) => {
          for (const window of BrowserWindow.getAllWindows())
            if (!window.isDestroyed() && mine(window.webContents)) tell(window.webContents, 'althar:workspaces-overview', overview)
        })
        .catch(() => undefined)
    }, 16)
  }
  const glances = workspaceGlances({ profile, wanted: () => controller.wanted(), changed: overviewChanged })
  const controller = workspaceController({
    store,
    pair: async (value, name, signal) => {
      const code = decodePairingCode(value.trim())
      if (code.expiresAt <= Date.now()) throw new Error(words.main.app.workspaceConnections.codeExpired)
      const used = (await controller.wanted()).ids
      if (signal.aborted) throw new Error(words.main.app.workspaceConnections.pairingCancelled)
      const pending = await credentials.pending(
        createHash('sha256')
          .update(JSON.stringify(['althar.client.pairing', code.workspaceId, code.tlsKeyPin, code.token]))
          .digest('hex'),
        code.expiresAt,
        used,
      )
      const target = await pairWorkspaceProcess(
        fork,
        value.trim(),
        pending.key,
        hostname().slice(0, 120) || words.main.app.workspaceConnections.computerName,
        signal,
      )
      return savedWorkspace({ id: pending.id, name, workspaceId: code.workspaceId, https: target })
    },
    inspect: (target, signal) => inspectWorkspaceProcess(fork, target, signal),
    open,
    wslFolder: (id, distro) => {
      const folder = wslFolders.of(id)
      return folder?.distro === distro ? folder.path : undefined
    },
    changed: tellState,
    overviewChanged,
    glances,
    usage,
  })
  // By the ssh the window's connection runs (connection/bridge.ts): the Flatpak's way out, or a build's own tools.
  const tools = sshTools()
  const ssh = sshProgram(tools === undefined || tools === '' ? undefined : join(tools, 'ssh'))
  // The person's window made the owner of each workspace it sets up or updates over SSH, by that same ssh.
  const owners = workspaceOwners({
    credentials,
    run: (args, options) => runProgram(ssh, args, options),
    name: hostname().slice(0, 120) || words.main.app.workspaceConnections.computerName,
    log,
  })
  // A workspace being set up over SSH: one for the whole app, told to every window as it goes.
  const source = releaseSource()
  const system = nativeSetupSystem(profile, (arch, signal) => findRelease(arch, source, signal, API_VERSION), source.tools)
  const setups = workspaceSetups({ ...system, keep: keepers.keep, letGo: keepers.release, claim: owners.claim }, (setup) => {
    for (const window of BrowserWindow.getAllWindows())
      if (!window.isDestroyed() && mine(window.webContents)) tell(window.webContents, 'althar:workspace-setup', setup)
  })
  // Workers added over SSH from Settings › Computers, from the worker's own releases, published beside the workspace's.
  const workers = startWorkerSetups({
    system: { ...system, release: (arch, signal) => findWorkerRelease(arch, source, signal) },
    tools: source.tools,
    mine,
    // A workspace reached over the network gives no SSH address this computer's SSH goes to: only its own, or one over SSH.
    // One in a WSL distro is behind this PC's own network, where no other computer reaches it.
    reachesOwnWorkspace: (id) => {
      const { kind } = controller.state(id).current
      return kind === 'local' || kind === 'ssh'
    },
    log: logs,
    release: (signal) => workerRelease(source, signal),
  })
  const owner = (event: IpcMainInvokeEvent) => {
    if (!mine(event.sender) || event.senderFrame !== event.sender.mainFrame)
      throw new Error('Workspace connections are available only in Althar’s own window.')
    return event.sender.id
  }
  answer('althar:workspaces-state', (event) => controller.state(owner(event)))
  answer('althar:workspaces-list', (event) => {
    owner(event)
    return controller.list()
  })
  answer('althar:workspaces-pairing-info', (event, value: unknown) => {
    owner(event)
    if (typeof value !== 'string') throw new Error(words.main.app.workspaceConnections.pasteCode)
    const code = decodePairingCode(value.trim())
    if (code.expiresAt <= Date.now()) throw new Error(words.main.app.workspaceConnections.codeExpired)
    return { origin: code.origin, workspaceId: code.workspaceId, expiresAt: code.expiresAt, relayed: (code.relays?.length ?? 0) > 0 }
  })
  answer('althar:workspaces-pair', (event, code: unknown, name: unknown) => controller.pair(owner(event), code, name))
  const currentHttpsWorkspace = (caller: number) => {
    const state = controller.state(caller)
    if (state.current.kind !== 'https' || state.connection !== 'connected' || state.current.workspace.https === undefined)
      throw new Error(words.main.app.workspaceConnections.openPaired)
    return { workspace: state.current.workspace, target: state.current.workspace.https }
  }
  const withApprovalPage = async (
    caller: number,
    prepare: (
      key: Awaited<ReturnType<typeof credentials.load>>,
      target: ReturnType<typeof currentHttpsWorkspace>['target'],
      signal: AbortSignal,
    ) => Promise<{ url: string; wait?: Effect.Effect<void, unknown> }>,
  ) => {
    const { workspace, target } = currentHttpsWorkspace(caller)
    if (approvals.has(caller)) throw new Error(words.main.app.workspaceConnections.confirmationOpen)
    const abort = new AbortController()
    approvals.set(caller, abort)
    try {
      const key = await credentials.load(workspace.id)
      const { url, wait } = await prepare(key, target, abort.signal)
      if (abort.signal.aborted || currentHttpsWorkspace(caller).target !== target)
        throw new Error(words.main.app.workspaceConnections.connectionChanged)
      await shell.openExternal(url)
      if (wait !== undefined) await Effect.runPromise(wait, { signal: abort.signal })
    } finally {
      if (approvals.get(caller) === abort) approvals.delete(caller)
    }
  }
  answer('althar:workspaces-answer-permission', (event, input: unknown) => {
    const caller = owner(event)
    const action = Schema.decodeUnknownSync(PermissionApproval)(input)
    return withApprovalPage(caller, (key, target, signal) =>
      Effect.runPromise(
        preparePermissionApproval(target, (message) => signDeviceMessage(key.privateKey, message), action),
        { signal },
      ),
    )
  })
  answer('althar:workspaces-enroll-approval-key', (event) =>
    withApprovalPage(owner(event), async (key, target, signal) => ({
      url: await Effect.runPromise(
        prepareApprovalKeyEnrollment(target, (message) => signDeviceMessage(key.privateKey, message)),
        { signal },
      ),
    })),
  )
  answer('althar:workspaces-inspect', (event, target: unknown) => controller.inspect(owner(event), target))
  answer('althar:workspaces-connect', (event, check: unknown, name: unknown, folder: unknown) =>
    controller.connect(owner(event), check, name, folder),
  )
  // WSL on this PC and its distros, read a few seconds apart at most, or afresh on Look again: Windows' alone.
  let seen: { readonly at: number; readonly look: Promise<WslLook> } | undefined
  answer('althar:workspaces-wsl', async (event, fresh: unknown) => {
    owner(event)
    if (fresh === true || seen === undefined || Date.now() - seen.at > 5_000) {
      const look = lookAtWsl(runProgram, AbortSignal.any([quitting.signal, AbortSignal.timeout(20_000)])).catch((): WslLook => ({
        installed: false,
        distros: [],
      }))
      seen = { at: Date.now(), look }
    }
    return seen.look
  })
  answer('althar:workspaces-overview', (event) => {
    owner(event)
    return controller.overview()
  })
  answer('althar:workspaces-save', (event, check: unknown, name: unknown) => controller.save(owner(event), check, name))
  answer('althar:workspaces-open', (event, id: unknown, projectId: unknown, fresh: unknown, apart: unknown, folder: unknown) =>
    controller.open(owner(event), id, projectId, fresh, apart, folder),
  )
  answer('althar:workspaces-rename', (event, id: unknown, name: unknown) => controller.rename(owner(event), id, name))
  // The window's workspace's relay names, as it said them: only its own, and only names a relay would read.
  answer('althar:workspaces-relays', async (event, names: unknown) => {
    const workspace = workspaceOf(event)
    const read = Schema.decodeUnknownOption(RelayNames)(names)
    if (workspace?.https === undefined || Option.isNone(read)) return
    await store.relayed(workspace.id, read.value)
  })
  answer('althar:workspaces-change', (event, id: unknown, check: unknown) => controller.change(owner(event), id, check))
  answer('althar:workspaces-forget', (event, id: unknown) => {
    const caller = owner(event)
    if (typeof id !== 'string' || !/^remote_[0-9a-f]{32}$/.test(id)) throw new Error(words.main.app.workspaceConnections.chooseForget)
    return changingKey(async () => {
      const workspaces = await store.list()
      const workspace = workspaces.find((one) => one.id === id)
      await controller.forget(caller, id)
      // Its distro isn't kept running for it any more, unless another saved workspace is there.
      const distro = workspace?.wsl?.distro
      if (distro !== undefined && !workspaces.some((one) => one.id !== id && one.wsl?.distro === distro)) keepers.release(distro)
      if (workspace?.https === undefined) return
      let restore: (() => Promise<void>) | undefined
      try {
        restore = await credentials.forget(id)
      } catch (error) {
        await controller.restore(caller, id)
        throw error
      }
      const previous = forgottenKeys.get(id)
      if (previous !== undefined) clearTimeout(previous.timer)
      if (restore !== undefined)
        forgottenKeys.set(id, {
          restore,
          timer: setTimeout(() => forgottenKeys.delete(id), 30_000),
        })
    })
  })
  answer('althar:workspaces-restore', (event, id: unknown) => {
    const caller = owner(event)
    if (typeof id !== 'string' || !/^remote_[0-9a-f]{32}$/.test(id)) throw new Error(words.main.app.workspaceConnections.chooseRestore)
    return changingKey(async () => {
      const held = forgottenKeys.get(id)
      if (held !== undefined) await held.restore()
      try {
        await controller.restore(caller, id)
      } catch (error) {
        if (held !== undefined && !(await store.list()).some((workspace) => workspace.id === id)) await credentials.forget(id)
        throw error
      }
      if (held !== undefined) clearTimeout(held.timer)
      forgottenKeys.delete(id)
    })
  })
  // A window's projects, as it reads them: a report main can't read, or from anything but Althar's own window, is dropped.
  hear('althar:workspaces-report', (event, projects: unknown) => {
    try {
      if (!mine(event.sender) || event.senderFrame !== event.sender.mainFrame) return
      controller.report(event.sender.id, projects)
    } catch {
      // Nothing to answer: the window reports again as its projects change.
    }
  })
  answer('althar:workspaces-setup', (event) => {
    owner(event)
    return setups.state()
  })
  answer('althar:workspaces-set-up', (event, target: unknown) => {
    owner(event)
    if (!canSetUp()) throw new Error(words.main.app.workspaceConnections.setUpByHand)
    const where = setupTarget(target)
    // A distro is WSL's, on Windows alone.
    if (isWslTarget(where) && process.platform !== 'win32') throw new Error(words.main.app.workspaceStore.distro)
    setups.start(where)
  })
  answer('althar:workspaces-setup-act', (event, action: unknown) => {
    owner(event)
    if (!SETUP_ACTIONS.includes(action as SetupAction)) throw new Error(words.main.app.workspaceConnections.chooseSetupAction)
    void setups.act(action as SetupAction).catch(() => undefined)
  })
  // A window's workspace, over SSH, updated by its own updater; the window reconnects once it answers, as the person.
  const quitting = new AbortController()
  const updates = workspaceUpdates({
    run: runProgram,
    program: ssh,
    ...(process.platform === 'win32' ? { wsl: wslProgram() } : {}),
    latest: (arch, signal) => findRelease(arch, source, signal),
    signal: quitting.signal,
    log,
    claim: (workspace, signal) => owners.claim(workspace.ssh, workspace.workspaceId, signal),
  })
  /** The window's workspace, where its window updates it: over SSH, or in a WSL distro. */
  const updatable = (event: IpcMainInvokeEvent) => {
    const workspace = workspaceOf(event)
    if (workspace?.ssh !== undefined) return { ...workspace, ssh: workspace.ssh }
    if (workspace?.wsl !== undefined) return { ...workspace, wsl: workspace.wsl }
    throw new Error(words.main.app.workspaceConnections.onlySsh)
  }
  answer('althar:workspaces-update', (event, accept: unknown) =>
    updates.update(updatable(event), typeof accept === 'string' ? accept : undefined),
  )
  answer('althar:workspaces-update-check', (event) => updates.check(updatable(event)))
  // The newest host release, for an older workspace's welcome to offer its update by: asked of GitHub a few minutes apart at
  // most, from here rather than over the workspace's own network, and afresh on Check again.
  let news: { readonly at: number; readonly newest: Promise<string | null> } | undefined
  answer('althar:workspaces-release', async (event, fresh: unknown) => {
    owner(event)
    if (fresh === true || news === undefined || Date.now() - news.at > 10 * 60_000) {
      const newest = newestHostVersion(source, AbortSignal.any([quitting.signal, AbortSignal.timeout(20_000)]))
      news = { at: Date.now(), newest }
      // A failed look isn't kept: the next asks again.
      newest.catch(() => {
        if (news?.newest === newest) news = undefined
      })
    }
    try {
      return { newest: await news.newest }
    } catch (error) {
      log(`The newest host release couldn’t be found: ${error instanceof Error ? error.message : String(error)}`)
      throw new Error(words.main.app.workspaceConnections.releaseUnknown)
    }
  })
  answer('althar:workspaces-cancel', (event) => controller.cancel(owner(event)))
  // A distro already running with a saved workspace in it is kept running as Althar starts, so its tasks go on; a stopped
  // one is left stopped until the person opens its workspace.
  if (process.platform === 'win32')
    void store
      .list()
      .then(async (saved) => {
        const distros = new Set(saved.flatMap((one) => (one.wsl === undefined ? [] : [one.wsl.distro])))
        if (distros.size === 0) return
        const look = await lookAtWsl(runProgram, AbortSignal.any([quitting.signal, AbortSignal.timeout(20_000)]))
        for (const one of look.distros) if (one.running && distros.has(one.name)) keepers.keep(one.name)
      })
      .catch(() => undefined)
  const stop = (id: number) => {
    approvals.get(id)?.abort()
    approvals.delete(id)
    adding.get(id)?.abort()
    const connection = connections.get(id)
    connections.delete(id)
    return connection === undefined
      ? Promise.resolve()
      : Effect.runPromise(connection.stop).catch(() => {
          log('A workspace connection did not stop cleanly.')
        })
  }
  // The windows whose workspace was dialed through Althar's relay too, dialed again without it as Accounts go off.
  const dials = relayedDials()
  const connect = (window: BrowserWindow): boolean => {
    const id = window.webContents.id
    if (controller.state(id).current.kind === 'local') return false
    const { workspace, generation } = controller.begin(id)
    void stop(id).then(async () => {
      if (window.isDestroyed() || !controller.isCurrent(id, generation)) return
      const { port1, port2 } = new MessageChannelMain()
      let handed = false
      try {
        const key = workspace.https === undefined ? undefined : await credentials.load(workspace.id)
        // Over SSH, as the person where the workspace took this window as its owner; else, or where its key can't be opened, as the SSH account's socket.
        const owner = workspace.ssh === undefined ? undefined : await credentials.owner(workspace.workspaceId).catch(() => undefined)
        if (window.isDestroyed() || !controller.isCurrent(id, generation)) {
          port1.close()
          port2.close()
          return
        }
        const target = dialed(workspace, relayed())
        dials.dialed(id, target)
        const connection = connectWorkspaceProcess(
          fork,
          target,
          port1,
          {
            connected: (identity) => {
              if (!window.isDestroyed() && controller.connected(id, generation, identity, owner?.deviceId)) {
                handed = true
                handPort(window.webContents, port2)
                // Its distro runs while Althar is open, so its tasks go on with no window on it.
                if (workspace.wsl !== undefined) keepers.keep(workspace.wsl.distro)
                // Its workspace's calls on the person notify and count here, as this computer's do.
                attention.watch(workspace.workspaceId)
              } else {
                port2.close()
                void stop(id)
              }
            },
            disconnected: (problem) => {
              if (!handed) port2.close()
              controller.disconnected(id, generation, problem)
            },
          },
          key,
          owner,
        )
        connections.set(id, connection)
      } catch {
        port1.close()
        port2.close()
        controller.disconnected(
          id,
          generation,
          workspace.https === undefined ? undefined : words.main.app.workspaceConnections.couldNotStart,
        )
      }
    })
    return true
  }
  const previewPort = async (owner: number, signal: AbortSignal): Promise<Electron.MessagePortMain> => {
    const { current, connection, identity } = controller.state(owner)
    if (current.kind === 'local' || connection !== 'connected' || identity === undefined)
      throw new Error(words.main.app.workspaceConnections.reconnectForPreview)
    const { workspace } = current
    const key = workspace.https === undefined ? undefined : await credentials.load(workspace.id)
    // As the window's own connection is: the person's, where it is the workspace's owner.
    const asOwner =
      workspace.ssh === undefined || identity.role !== 'paired_device'
        ? undefined
        : await credentials.owner(workspace.workspaceId).catch(() => undefined)
    signal.throwIfAborted()
    if (controller.state(owner).identity !== identity) throw new Error(words.main.app.workspaceConnections.workspaceChanged)
    const { port1, port2 } = new MessageChannelMain()
    return new Promise((resolve, reject) => {
      try {
        const client = connectWorkspaceProcess(
          fork,
          dialed(workspace, relayed()),
          port1,
          {
            connected: (value) => {
              const reported = Schema.decodeUnknownSync(ClientIdentity)(value)
              if (
                reported.workspaceId !== identity.workspaceId ||
                reported.deviceId !== identity.deviceId ||
                reported.role !== identity.role
              )
                throw new Error(words.main.app.workspaceConnections.previewElsewhere)
              resolve(port2)
            },
            disconnected: (problem) => {
              port2.close()
              reject(new Error(problem))
            },
          },
          key,
          asOwner,
        )
        signal.addEventListener(
          'abort',
          () => {
            port2.close()
            void Effect.runPromise(client.stop).catch(() => undefined)
            reject(signal.reason)
          },
          { once: true },
        )
      } catch (error) {
        port1.close()
        port2.close()
        reject(error)
      }
    })
  }
  /** A connection of its own to a workspace, opened as a connected window of that workspace would open one. */
  const workspacePort = async (workspaceId: string, signal: AbortSignal) => {
    const owner = [...connections.keys()].find((id) => {
      const state = controller.state(id)
      return state.current.kind !== 'local' && state.current.workspace.workspaceId === workspaceId && state.connection === 'connected'
    })
    if (owner === undefined) throw new Error('No window is connected to this workspace.')
    return previewPort(owner, signal)
  }
  /* A workspace's pictures, through a connection of their own. */
  const pictures = homePictures(workspacePort)
  /* What a workspace says needs the person, through another, while a window on it is open. */
  const attention = workspaceAttention(workspacePort, {
    ...told,
    failed: (workspaceId, reason) => log(`Couldn't hear what ${workspaceId} says needs you: ${reason}`),
  })
  /** Whether another window than this one is on the workspace. */
  const otherOn = (workspaceId: string, but: number) =>
    BrowserWindow.getAllWindows().some((window) => {
      if (window.isDestroyed() || window.webContents.id === but) return false
      const { current } = controller.state(window.webContents.id)
      return current.kind !== 'local' && current.workspace.workspaceId === workspaceId
    })
  /*
   * This computer's own MCP servers, and the skills the person added here from GitHub, for a window on another computer's
   * workspace, which offers to add those it hasn't there; none to this computer's own window. A server reaches the window by
   * its name and the variables it reads, never what its settings write out: main adds it to the workspace itself, through a
   * connection of its own, once the person says so in a dialog of the system's (servers.ts). A skill is public, by where
   * it came from and its commit.
   */
  const workspaceOf = (event: IpcMainInvokeEvent) => {
    const { current } = controller.state(owner(event))
    return current.kind === 'local' ? null : current.workspace
  }
  const serversHere = async (): Promise<ReadonlyArray<NewServer>> =>
    Schema.decodeUnknownOption(Schema.Array(NewServer))(await thisComputer.servers()).pipe(
      Option.getOrElse((): ReadonlyArray<NewServer> => []),
    )
  answer('althar:workspaces-this-computer-servers', async (event) => (workspaceOf(event) === null ? [] : shownOf(await serversHere())))
  answer('althar:workspaces-this-computer-skills', async (event) => {
    if (workspaceOf(event) === null) return []
    // Only as the runtime says them: a list of anything else offers none.
    const skills = ownSkillsIn(await thisComputer.skills())
    if (skills === null) log('This computer’s skills came in a shape they never have: none are offered.')
    return skills ?? []
  })
  /*
   * This computer's editors, opening a folder on the window's workspace over the SSH the window reaches it by (editors.ts):
   * none where it reaches the workspace another way. A place the window names is one the workspace said (`PlaceInTask`), checked
   * again here as a path on the workspace, and each link is the editor's own.
   */
  const sshOf = (event: IpcMainInvokeEvent) => workspaceOf(event)?.ssh ?? null
  const wslOf = (event: IpcMainInvokeEvent) => workspaceOf(event)?.wsl ?? null
  answer('althar:workspaces-editors', (event) => (sshOf(event) !== null ? editorsOverSsh() : wslOf(event) !== null ? editorsInWsl() : []))
  answer('althar:workspaces-open-in-editor', async (event, editor: unknown, folder: unknown, file: unknown, line: unknown) => {
    const ssh = sshOf(event)
    const wsl = wslOf(event)
    if ((ssh === null && wsl === null) || typeof editor !== 'string' || !isWorkspacePlace(folder, file)) return false
    if (!(ssh !== null ? editorsOverSsh() : editorsInWsl()).some((one) => one.id === editor)) return false
    const at = typeof line === 'number' && Number.isInteger(line) && line > 0 ? line : null
    const links =
      ssh !== null
        ? linksOverSsh(editor, ssh, folder, file as string | null, at)
        : linksInWsl(editor, wsl!, folder, file as string | null, at)
    for (const link of links) {
      const went = await shell.openExternal(link).then(
        () => true,
        () => false,
      )
      if (!went) return false
    }
    return links.length > 0
  })
  answer('althar:workspaces-add-this-computer-servers', async (event, names: unknown, agents: unknown) => {
    const workspace = workspaceOf(event)
    const window = BrowserWindow.fromWebContents(event.sender)
    if (workspace === null || window === null || !Array.isArray(names) || !Array.isArray(agents)) return { failed: [] }
    const chosen = (await serversHere()).filter((server) => names.includes(server.name))
    const to = agents.filter(Schema.is(SyncedAgent))
    if (chosen.length === 0 || to.length === 0) return { failed: [] }
    const { response } = await dialog.showMessageBox(
      window,
      askDialog(
        chosen.map((server) => server.name),
        workspace.name,
      ),
    )
    if (response !== ADD) return { cancelled: true, failed: [] }
    // Within a limit, and given up as the window or its connection goes: the window then says the workspace didn't answer. Pressed
    // again meanwhile, the first add is given up quietly: the new one says what came of it.
    const caller = event.sender.id
    adding.get(caller)?.abort(PRESSED_AGAIN)
    const abort = new AbortController()
    adding.set(caller, abort)
    try {
      return { failed: await addTo((signal) => previewPort(caller, signal), chosen, to, abort.signal) }
    } finally {
      if (adding.get(caller) === abort) adding.delete(caller)
    }
  })
  answer('althar:workspaces-reconnect', (event) => {
    const id = owner(event)
    if (controller.state(id).current.kind === 'local') return
    // The replacement renderer must not read the previous disconnected state before its port is ready.
    controller.begin(id)
    BrowserWindow.fromWebContents(event.sender)?.webContents.reload()
  })
  return {
    /**
     * Accounts went off: every window whose workspace was dialed through Althar's relay too, its connection under way or made,
     * is dialed again at the workspace's own address alone, as Reconnect does. The relay names stay kept with the workspace.
     */
    relaysOff: () => {
      for (const id of dials.take()) {
        const contents = webContents.fromId(id)
        if (contents === undefined || contents.isDestroyed() || controller.state(id).current.kind === 'local') continue
        controller.begin(id)
        contents.reload()
      }
    },
    state: controller.state,
    /** The workspaces the person has saved, whether a window is open on them or not. */
    saved: () => store.list(),
    register: (window: BrowserWindow, workspace: WindowWorkspace) => {
      const id = window.webContents.id
      controller.register(id, workspace)
      window.webContents.on('did-start-navigation', (_event, _url, inPlace, mainFrame) => {
        if (mainFrame && !inPlace) {
          controller.navigating(id)
          void stop(id)
        }
      })
      window.once('closed', () => {
        controller.closed(id)
        void stop(id)
        // Its workspace's pictures, and what it says needs the person, need no connection once no window is on it.
        if (workspace.kind !== 'local' && !otherOn(workspace.workspace.workspaceId, id)) {
          pictures.forget(workspace.workspace.workspaceId)
          attention.forget(workspace.workspace.workspaceId)
        }
      })
      if (workspacePartition(workspace) !== undefined) {
        window.webContents.session.setPermissionRequestHandler((_contents, permission, reply, details) =>
          reply(workspaceWindowAllows(permission, 'mediaTypes' in details ? { mediaTypes: details.mediaTypes ?? [] } : {})),
        )
        window.webContents.session.setPermissionCheckHandler((_contents, permission, _origin, details) =>
          workspaceWindowAllows(permission, details.mediaType === undefined ? {} : { mediaType: details.mediaType }),
        )
      }
    },
    connect,
    previewPort,
    /** A picture the workspace keeps, by its digest: what main serves a window on the workspace (pictures.ts). */
    readPicture: pictures.read,
    /** A piece of a file one of the workspace's threads shows, for the window's viewer. */
    readPiece: pictures.piece,
    stopAll: async () => {
      controller.stopping()
      pictures.stop()
      attention.stop()
      workers.stop()
      quitting.abort()
      keepers.stop()
      await setups.stop()
      await keyChanges
      for (const held of forgottenKeys.values()) clearTimeout(held.timer)
      forgottenKeys.clear()
      clearTimeout(telling)
      const kept = glances.flush().catch(() => undefined)
      const stopped = Promise.all([...connections.keys()].map(stop))
      for (const child of children.keys()) {
        try {
          child.postMessage({ type: 'disconnect' })
        } catch {
          child.kill()
        }
      }
      await Effect.runPromise(Effect.promise(() => Promise.all(children.values())).pipe(Effect.timeoutOption('12 seconds')))
      for (const child of children.keys()) child.kill()
      await Promise.all([stopped, kept])
    },
  }
}
