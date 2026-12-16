import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { hostname } from 'node:os'
import { join } from 'node:path'
import { decodePairingCode, prepareApprovalKeyEnrollment, preparePermissionApproval, signDeviceMessage } from '@althar/transport-node'
import { ClientIdentity, NewServer, PermissionApproval, RelayNames, SyncedAgent } from '@althar/contracts'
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
import { sshEnvironment, sshProgram } from '@althar/transport-node'

import type { HomeState, WindowHome } from '../../homes/homes'
import { answer, handPort, hear, tell } from '../ipc/ipc'
import { homeController, type HomeUsageEvent } from './controller'
import { editorsOverSsh, isHomePlace, linksOverSsh } from './editors'
import { homeGlances } from './glances'
import { homeAttention, type HomeAttentionEvents } from './attention'
import { ADD, addTo, askDialog, ownSkillsIn, PRESSED_AGAIN, shownOf } from './servers'
import { homePictures } from './pictures'
import { connectHomeProcess, dialed, inspectHomeProcess, pairHomeProcess, relayedDials } from './process'
import { homePartition, homeWindowAllows } from '../ipc/policy'
import { findRelease, findWorkerRelease, HOST_RELEASE_KEYS, newestHostVersion, workerRelease } from './release'
import { canSetUp, homeSetups, nativeSetupSystem, runProgram } from './setup'
import { homeStore, homeTarget, savedHome } from './store'
import { homeUpdates } from './update'
import { startWorkerSetups } from './workerMain'
import type { WorkerLog } from './workerSetup'

/**
 * Where a new home's release comes from: the pinned keys, and in a build from source, a release of your own to try
 * (ALTHAR_HOST_RELEASE_KEY, a public key's PEM file, and ALTHAR_HOST_RELEASE_MANIFEST, its manifest's address), and
 * another folder's OpenSSH programs, for setting homes up and reaching them, as the end-to-end specs give a server of their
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

export const startHomeConnections = ({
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
}: {
  /** Whether a home is reached through Althar's relay too, where its own address doesn't answer: the Accounts flag (dialed). */
  readonly relayed: () => boolean
  /** What each home with a window open says needs the person, for main's notifications and count (attention.ts). */
  readonly attention: Pick<HomeAttentionEvents, 'heard' | 'gone'>
  /**
   * This computer's own MCP servers, as a server is added, and the skills the person added here from GitHub, as its
   * runtime says them: for a window on another home to offer there. Anything, as another process says it, or nothing.
   */
  readonly thisComputer: { readonly servers: () => Promise<unknown>; readonly skills: () => Promise<unknown> }
  /** main.log at each level, for what adding a worker does. */
  readonly logs: WorkerLog
  readonly protect: ProtectCredential
  readonly profile: string
  readonly entry: string
  readonly mine: (contents: WebContents) => boolean
  /** A home's window, in the place of the window that asked or apart (windows/windows.ts, `openHome`). */
  readonly open: (home: WindowHome, projectId: string | undefined, fresh: boolean, from: number, apart: boolean) => void
  readonly log: (message: string) => void
  readonly usage: (event: HomeUsageEvent) => void
}) => {
  const connections = new Map<number, ReturnType<typeof connectHomeProcess>>()
  const approvals = new Map<number, AbortController>()
  /* This computer's servers being added to a window's home, by the window: given up as the window or its connection goes. */
  const adding = new Map<number, AbortController>()
  const children = new Map<Electron.UtilityProcess, Promise<void>>()
  let processes = 0
  const fork = () => {
    if (processes >= 24) throw new Error(words.main.app.homeConnections.severalClosing)
    const child = utilityProcess.fork(entry, [], {
      serviceName: 'Althar home connection',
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
  const tellState = (owner: number, state: HomeState) => {
    if (state.connection !== 'connected') adding.get(owner)?.abort()
    const contents = BrowserWindow.getAllWindows().find((window) => window.webContents.id === owner)?.webContents
    if (contents !== undefined && !contents.isDestroyed()) tell(contents, 'althar:home-state', state)
  }
  const store = homeStore(profile)
  const credentials = connectionCredentials(profile, protect)
  const forgottenKeys = new Map<string, { restore: () => Promise<void>; timer: ReturnType<typeof setTimeout> }>()
  let keyChanges: Promise<unknown> = Promise.resolve()
  let queuedKeyChanges = 0
  const changingKey = <A>(change: () => Promise<A>): Promise<A> => {
    if (queuedKeyChanges >= 16) return Promise.reject(new Error(words.main.app.homeConnections.busy))
    queuedKeyChanges++
    const next = keyChanges.then(change).finally(() => {
      queuedKeyChanges--
    })
    keyChanges = next.catch(() => undefined)
    return next
  }
  // What the chip's menu and Manage homes show, sent to every window at most once a frame however much changed at once.
  let telling: ReturnType<typeof setTimeout> | undefined
  const overviewChanged = () => {
    if (telling !== undefined) return
    telling = setTimeout(() => {
      telling = undefined
      void controller
        .overview()
        .then((overview) => {
          for (const window of BrowserWindow.getAllWindows())
            if (!window.isDestroyed() && mine(window.webContents)) tell(window.webContents, 'althar:homes-overview', overview)
        })
        .catch(() => undefined)
    }, 16)
  }
  const glances = homeGlances({ profile, wanted: () => controller.wanted(), changed: overviewChanged })
  const controller = homeController({
    store,
    pair: async (value, name, signal) => {
      const code = decodePairingCode(value.trim())
      if (code.expiresAt <= Date.now()) throw new Error(words.main.app.homeConnections.codeExpired)
      const used = (await controller.wanted()).ids
      if (signal.aborted) throw new Error(words.main.app.homeConnections.pairingCancelled)
      const pending = await credentials.pending(
        createHash('sha256')
          .update(JSON.stringify(['althar.client.pairing', code.homeId, code.tlsKeyPin, code.token]))
          .digest('hex'),
        code.expiresAt,
        used,
      )
      const target = await pairHomeProcess(
        fork,
        value.trim(),
        pending.key,
        hostname().slice(0, 120) || words.main.app.homeConnections.computerName,
        signal,
      )
      return savedHome({ id: pending.id, name, homeId: code.homeId, https: target })
    },
    inspect: (target, signal) => inspectHomeProcess(fork, target, signal),
    open,
    changed: tellState,
    overviewChanged,
    glances,
    usage,
  })
  // A home being set up over SSH: one for the whole app, told to every window as it goes.
  const source = releaseSource()
  const system = nativeSetupSystem(profile, (arch, signal) => findRelease(arch, source, signal), source.tools)
  const setups = homeSetups(system, (setup) => {
    for (const window of BrowserWindow.getAllWindows())
      if (!window.isDestroyed() && mine(window.webContents)) tell(window.webContents, 'althar:home-setup', setup)
  })
  // Workers added over SSH from Settings › Computers, from the worker's own releases, published beside the home's.
  const workers = startWorkerSetups({
    system: { ...system, release: (arch, signal) => findWorkerRelease(arch, source, signal) },
    tools: source.tools,
    mine,
    // A home reached over the network gives no SSH address this computer's SSH goes to: only its own, or one over SSH.
    reachesOwnHome: (id) => controller.state(id).current.kind !== 'https',
    log: logs,
    release: (signal) => workerRelease(source, signal),
  })
  const owner = (event: IpcMainInvokeEvent) => {
    if (!mine(event.sender) || event.senderFrame !== event.sender.mainFrame)
      throw new Error('Home connections are available only in Althar’s own window.')
    return event.sender.id
  }
  answer('althar:homes-state', (event) => controller.state(owner(event)))
  answer('althar:homes-list', (event) => {
    owner(event)
    return controller.list()
  })
  answer('althar:homes-pairing-info', (event, value: unknown) => {
    owner(event)
    if (typeof value !== 'string') throw new Error(words.main.app.homeConnections.pasteCode)
    const code = decodePairingCode(value.trim())
    if (code.expiresAt <= Date.now()) throw new Error(words.main.app.homeConnections.codeExpired)
    return { origin: code.origin, homeId: code.homeId, expiresAt: code.expiresAt, relayed: (code.relays?.length ?? 0) > 0 }
  })
  answer('althar:homes-pair', (event, code: unknown, name: unknown) => controller.pair(owner(event), code, name))
  const currentHttpsHome = (caller: number) => {
    const state = controller.state(caller)
    if (state.current.kind !== 'https' || state.connection !== 'connected' || state.current.home.https === undefined)
      throw new Error(words.main.app.homeConnections.openPaired)
    return { home: state.current.home, target: state.current.home.https }
  }
  const withApprovalPage = async (
    caller: number,
    prepare: (
      key: Awaited<ReturnType<typeof credentials.load>>,
      target: ReturnType<typeof currentHttpsHome>['target'],
      signal: AbortSignal,
    ) => Promise<{ url: string; wait?: Effect.Effect<void, unknown> }>,
  ) => {
    const { home, target } = currentHttpsHome(caller)
    if (approvals.has(caller)) throw new Error(words.main.app.homeConnections.confirmationOpen)
    const abort = new AbortController()
    approvals.set(caller, abort)
    try {
      const key = await credentials.load(home.id)
      const { url, wait } = await prepare(key, target, abort.signal)
      if (abort.signal.aborted || currentHttpsHome(caller).target !== target)
        throw new Error(words.main.app.homeConnections.connectionChanged)
      await shell.openExternal(url)
      if (wait !== undefined) await Effect.runPromise(wait, { signal: abort.signal })
    } finally {
      if (approvals.get(caller) === abort) approvals.delete(caller)
    }
  }
  answer('althar:homes-answer-permission', (event, input: unknown) => {
    const caller = owner(event)
    const action = Schema.decodeUnknownSync(PermissionApproval)(input)
    return withApprovalPage(caller, (key, target, signal) =>
      Effect.runPromise(
        preparePermissionApproval(target, (message) => signDeviceMessage(key.privateKey, message), action),
        { signal },
      ),
    )
  })
  answer('althar:homes-enroll-approval-key', (event) =>
    withApprovalPage(owner(event), async (key, target, signal) => ({
      url: await Effect.runPromise(
        prepareApprovalKeyEnrollment(target, (message) => signDeviceMessage(key.privateKey, message)),
        { signal },
      ),
    })),
  )
  answer('althar:homes-inspect', (event, target: unknown) => controller.inspect(owner(event), target))
  answer('althar:homes-connect', (event, check: unknown, name: unknown) => controller.connect(owner(event), check, name))
  answer('althar:homes-overview', (event) => {
    owner(event)
    return controller.overview()
  })
  answer('althar:homes-save', (event, check: unknown, name: unknown) => controller.save(owner(event), check, name))
  answer('althar:homes-open', (event, id: unknown, projectId: unknown, fresh: unknown, apart: unknown) =>
    controller.open(owner(event), id, projectId, fresh, apart),
  )
  answer('althar:homes-rename', (event, id: unknown, name: unknown) => controller.rename(owner(event), id, name))
  // The window's home's relay names, as it said them: only its own, and only names a relay would read.
  answer('althar:homes-relays', async (event, names: unknown) => {
    const home = homeOf(event)
    const read = Schema.decodeUnknownOption(RelayNames)(names)
    if (home?.https === undefined || Option.isNone(read)) return
    await store.relayed(home.id, read.value)
  })
  answer('althar:homes-change', (event, id: unknown, check: unknown) => controller.change(owner(event), id, check))
  answer('althar:homes-forget', (event, id: unknown) => {
    const caller = owner(event)
    if (typeof id !== 'string' || !/^remote_[0-9a-f]{32}$/.test(id)) throw new Error(words.main.app.homeConnections.chooseForget)
    return changingKey(async () => {
      const home = (await store.list()).find((one) => one.id === id)
      await controller.forget(caller, id)
      if (home?.https === undefined) return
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
  answer('althar:homes-restore', (event, id: unknown) => {
    const caller = owner(event)
    if (typeof id !== 'string' || !/^remote_[0-9a-f]{32}$/.test(id)) throw new Error(words.main.app.homeConnections.chooseRestore)
    return changingKey(async () => {
      const held = forgottenKeys.get(id)
      if (held !== undefined) await held.restore()
      try {
        await controller.restore(caller, id)
      } catch (error) {
        if (held !== undefined && !(await store.list()).some((home) => home.id === id)) await credentials.forget(id)
        throw error
      }
      if (held !== undefined) clearTimeout(held.timer)
      forgottenKeys.delete(id)
    })
  })
  // A window's projects, as it reads them: a report main can't read, or from anything but Althar's own window, is dropped.
  hear('althar:homes-report', (event, projects: unknown) => {
    try {
      if (!mine(event.sender) || event.senderFrame !== event.sender.mainFrame) return
      controller.report(event.sender.id, projects)
    } catch {
      // Nothing to answer: the window reports again as its projects change.
    }
  })
  answer('althar:homes-setup', (event) => {
    owner(event)
    return setups.state()
  })
  answer('althar:homes-set-up', (event, target: unknown) => {
    owner(event)
    if (!canSetUp()) throw new Error(words.main.app.homeConnections.setUpByHand)
    setups.start(homeTarget(target))
  })
  answer('althar:homes-setup-act', (event, action: unknown) => {
    owner(event)
    if (action !== 'trust' && action !== 'stop' && action !== 'resume' && action !== 'upload' && action !== 'dismiss')
      throw new Error(words.main.app.homeConnections.chooseSetupAction)
    void setups.act(action).catch(() => undefined)
  })
  // A window's home, over SSH, updated by its own updater; the window reconnects once it answers.
  const quitting = new AbortController()
  // By the ssh the window's connection runs (connection/bridge.ts): the Flatpak's way out, or a build's own tools.
  const tools = sshTools()
  const updates = homeUpdates({
    run: runProgram,
    program: sshProgram(tools === undefined || tools === '' ? undefined : join(tools, 'ssh')),
    latest: (arch, signal) => findRelease(arch, source, signal),
    signal: quitting.signal,
    log,
  })
  const sshHome = (event: IpcMainInvokeEvent) => {
    const { current } = controller.state(owner(event))
    if (current.kind !== 'ssh' || current.home.ssh === undefined) throw new Error(words.main.app.homeConnections.onlySsh)
    return current.home
  }
  answer('althar:homes-update', (event, accept: unknown) => updates.update(sshHome(event), typeof accept === 'string' ? accept : undefined))
  answer('althar:homes-update-check', (event) => updates.check(sshHome(event)))
  // The newest host release, for an older home's welcome to offer its update by: asked of GitHub a few minutes apart at
  // most, from here rather than over the home's own network, and afresh on Check again.
  let news: { readonly at: number; readonly newest: Promise<string | null> } | undefined
  answer('althar:homes-release', async (event, fresh: unknown) => {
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
      throw new Error(words.main.app.homeConnections.releaseUnknown)
    }
  })
  answer('althar:homes-cancel', (event) => controller.cancel(owner(event)))
  const stop = (id: number) => {
    approvals.get(id)?.abort()
    approvals.delete(id)
    adding.get(id)?.abort()
    const connection = connections.get(id)
    connections.delete(id)
    return connection === undefined
      ? Promise.resolve()
      : Effect.runPromise(connection.stop).catch(() => {
          log('A home connection did not stop cleanly.')
        })
  }
  // The windows whose home was dialed through Althar's relay too, dialed again without it as Accounts go off.
  const dials = relayedDials()
  const connect = (window: BrowserWindow): boolean => {
    const id = window.webContents.id
    if (controller.state(id).current.kind === 'local') return false
    const { home, generation } = controller.begin(id)
    void stop(id).then(async () => {
      if (window.isDestroyed() || !controller.isCurrent(id, generation)) return
      const { port1, port2 } = new MessageChannelMain()
      let handed = false
      try {
        const key = home.https === undefined ? undefined : await credentials.load(home.id)
        if (window.isDestroyed() || !controller.isCurrent(id, generation)) {
          port1.close()
          port2.close()
          return
        }
        const target = dialed(home, relayed())
        dials.dialed(id, target)
        const connection = connectHomeProcess(
          fork,
          target,
          port1,
          {
            connected: (identity) => {
              if (!window.isDestroyed() && controller.connected(id, generation, identity)) {
                handed = true
                handPort(window.webContents, port2)
                // Its home's calls on the person notify and count here, as this computer's do.
                attention.watch(home.homeId)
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
        )
        connections.set(id, connection)
      } catch {
        port1.close()
        port2.close()
        controller.disconnected(id, generation, home.https === undefined ? undefined : words.main.app.homeConnections.couldNotStart)
      }
    })
    return true
  }
  const previewPort = async (owner: number, signal: AbortSignal): Promise<Electron.MessagePortMain> => {
    const { current, connection, identity } = controller.state(owner)
    if (current.kind === 'local' || connection !== 'connected' || identity === undefined)
      throw new Error(words.main.app.homeConnections.reconnectForPreview)
    const { home } = current
    const key = home.https === undefined ? undefined : await credentials.load(home.id)
    signal.throwIfAborted()
    if (controller.state(owner).identity !== identity) throw new Error(words.main.app.homeConnections.homeChanged)
    const { port1, port2 } = new MessageChannelMain()
    return new Promise((resolve, reject) => {
      try {
        const client = connectHomeProcess(
          fork,
          dialed(home, relayed()),
          port1,
          {
            connected: (value) => {
              const reported = Schema.decodeUnknownSync(ClientIdentity)(value)
              if (reported.homeId !== identity.homeId || reported.deviceId !== identity.deviceId || reported.role !== identity.role)
                throw new Error(words.main.app.homeConnections.previewElsewhere)
              resolve(port2)
            },
            disconnected: (problem) => {
              port2.close()
              reject(new Error(problem))
            },
          },
          key,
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
  /** A connection of its own to a home, opened as a connected window of that home would open one. */
  const homePort = async (homeId: string, signal: AbortSignal) => {
    const owner = [...connections.keys()].find((id) => {
      const state = controller.state(id)
      return state.current.kind !== 'local' && state.current.home.homeId === homeId && state.connection === 'connected'
    })
    if (owner === undefined) throw new Error('No window is connected to this home.')
    return previewPort(owner, signal)
  }
  /* A home's pictures, through a connection of their own. */
  const pictures = homePictures(homePort)
  /* What a home says needs the person, through another, while a window on it is open. */
  const attention = homeAttention(homePort, {
    ...told,
    failed: (homeId, reason) => log(`Couldn't hear what ${homeId} says needs you: ${reason}`),
  })
  /** Whether another window than this one is on the home. */
  const otherOn = (homeId: string, but: number) =>
    BrowserWindow.getAllWindows().some((window) => {
      if (window.isDestroyed() || window.webContents.id === but) return false
      const { current } = controller.state(window.webContents.id)
      return current.kind !== 'local' && current.home.homeId === homeId
    })
  /*
   * This computer's own MCP servers, and the skills the person added here from GitHub, for a window on another computer's
   * home, which offers to add those it hasn't there; none to this computer's own window. A server reaches the window by
   * its name and the variables it reads, never what its settings write out: main adds it to the home itself, through a
   * connection of its own, once the person says so in a dialog of the system's (servers.ts). A skill is public, by where
   * it came from and its commit.
   */
  const homeOf = (event: IpcMainInvokeEvent) => {
    const { current } = controller.state(owner(event))
    return current.kind === 'local' ? null : current.home
  }
  const serversHere = async (): Promise<ReadonlyArray<NewServer>> =>
    Schema.decodeUnknownOption(Schema.Array(NewServer))(await thisComputer.servers()).pipe(
      Option.getOrElse((): ReadonlyArray<NewServer> => []),
    )
  answer('althar:homes-this-computer-servers', async (event) => (homeOf(event) === null ? [] : shownOf(await serversHere())))
  answer('althar:homes-this-computer-skills', async (event) => {
    if (homeOf(event) === null) return []
    // Only as the runtime says them: a list of anything else offers none.
    const skills = ownSkillsIn(await thisComputer.skills())
    if (skills === null) log('This computer’s skills came in a shape they never have: none are offered.')
    return skills ?? []
  })
  /*
   * This computer's editors, opening a folder on the window's home over the SSH the window reaches it by (editors.ts):
   * none where it reaches the home another way. A place the window names is one the home said (`PlaceInTask`), checked
   * again here as a path on the home, and each link is the editor's own.
   */
  const sshOf = (event: IpcMainInvokeEvent) => homeOf(event)?.ssh ?? null
  answer('althar:homes-editors', (event) => (sshOf(event) === null ? [] : editorsOverSsh()))
  answer('althar:homes-open-in-editor', async (event, editor: unknown, folder: unknown, file: unknown, line: unknown) => {
    const ssh = sshOf(event)
    if (ssh === null || typeof editor !== 'string' || !isHomePlace(folder, file)) return false
    if (!editorsOverSsh().some((one) => one.id === editor)) return false
    const at = typeof line === 'number' && Number.isInteger(line) && line > 0 ? line : null
    const links = linksOverSsh(editor, ssh, folder, file as string | null, at)
    for (const link of links) {
      const went = await shell.openExternal(link).then(
        () => true,
        () => false,
      )
      if (!went) return false
    }
    return links.length > 0
  })
  answer('althar:homes-add-this-computer-servers', async (event, names: unknown, agents: unknown) => {
    const home = homeOf(event)
    const window = BrowserWindow.fromWebContents(event.sender)
    if (home === null || window === null || !Array.isArray(names) || !Array.isArray(agents)) return { failed: [] }
    const chosen = (await serversHere()).filter((server) => names.includes(server.name))
    const to = agents.filter(Schema.is(SyncedAgent))
    if (chosen.length === 0 || to.length === 0) return { failed: [] }
    const { response } = await dialog.showMessageBox(
      window,
      askDialog(
        chosen.map((server) => server.name),
        home.name,
      ),
    )
    if (response !== ADD) return { cancelled: true, failed: [] }
    // Within a limit, and given up as the window or its connection goes: the window then says the home didn't answer. Pressed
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
  answer('althar:homes-reconnect', (event) => {
    const id = owner(event)
    if (controller.state(id).current.kind === 'local') return
    // The replacement renderer must not read the previous disconnected state before its port is ready.
    controller.begin(id)
    BrowserWindow.fromWebContents(event.sender)?.webContents.reload()
  })
  return {
    /**
     * Accounts went off: every window whose home was dialed through Althar's relay too, its connection under way or made,
     * is dialed again at the home's own address alone, as Reconnect does. The relay names stay kept with the home.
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
    /** The homes the person has saved, whether a window is open on them or not. */
    saved: () => store.list(),
    register: (window: BrowserWindow, home: WindowHome) => {
      const id = window.webContents.id
      controller.register(id, home)
      window.webContents.on('did-start-navigation', (_event, _url, inPlace, mainFrame) => {
        if (mainFrame && !inPlace) {
          controller.navigating(id)
          void stop(id)
        }
      })
      window.once('closed', () => {
        controller.closed(id)
        void stop(id)
        // Its home's pictures, and what it says needs the person, need no connection once no window is on it.
        if (home.kind !== 'local' && !otherOn(home.home.homeId, id)) {
          pictures.forget(home.home.homeId)
          attention.forget(home.home.homeId)
        }
      })
      if (homePartition(home) !== undefined) {
        window.webContents.session.setPermissionRequestHandler((_contents, permission, reply, details) =>
          reply(homeWindowAllows(permission, 'mediaTypes' in details ? { mediaTypes: details.mediaTypes ?? [] } : {})),
        )
        window.webContents.session.setPermissionCheckHandler((_contents, permission, _origin, details) =>
          homeWindowAllows(permission, details.mediaType === undefined ? {} : { mediaType: details.mediaType }),
        )
      }
    },
    connect,
    previewPort,
    /** A picture the home keeps, by its digest: what main serves a window on the home (pictures.ts). */
    readPicture: pictures.read,
    /** A piece of a file one of the home's threads shows, for the window's viewer. */
    readPiece: pictures.piece,
    stopAll: async () => {
      controller.stopping()
      pictures.stop()
      attention.stop()
      workers.stop()
      quitting.abort()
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
