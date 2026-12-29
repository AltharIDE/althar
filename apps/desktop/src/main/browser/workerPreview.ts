import { randomUUID } from 'node:crypto'
import { words } from '@althar/words'
import { BrowserWindow, type MessagePortMain, session } from 'electron'
import { Effect, Exit, Layer, Scope } from 'effect'
import { RpcClient } from 'effect/rpc'
import { clientProtocol, emitterPort, untraced, WorkerPreviewApi, workerPreviewTarget } from '@althar/contracts'
import { reloadingForLanguage, spareFromLanguageReload } from '../preferences/language'
import { PREVIEW_HEADER, reasonOf, reasonPage, workerPreviewLoopback } from './workerPreviewLoopback'
import { workerPreviewTransport } from './workerPreviewTransport'

const LIMIT = 4

export type PreviewTarget = NonNullable<ReturnType<typeof workerPreviewTarget>>

/**
 * A tunnel to one run on a worker: a loopback origin of its own on this computer, which answers only a request that
 * carries its secret, and passes each on to the run through the workspace's connection. It goes with the signal.
 */
export const previewTunnel = async (
  connect: (signal: AbortSignal) => Promise<MessagePortMain>,
  target: Pick<PreviewTarget, 'projectId' | 'id'>,
  signal: AbortSignal,
) => {
  const scope = Effect.runSync(Scope.make())
  signal.addEventListener('abort', () => void Effect.runPromise(Scope.close(scope, Exit.void)).catch(() => undefined), { once: true })
  const opened = Effect.runPromise(
    Effect.gen(function* () {
      const port = yield* Effect.tryPromise(() => connect(signal))
      yield* Effect.addFinalizer(() => Effect.sync(() => port.close()))
      const protocol = yield* Layer.build(clientProtocol(emitterPort(port)))
      return yield* RpcClient.make(WorkerPreviewApi, untraced).pipe(Effect.provideContext(protocol))
    }).pipe(Scope.provide(scope)),
    { signal },
  )
  void opened.catch(() => undefined)
  const run = { projectId: target.projectId, id: target.id }
  return workerPreviewLoopback(
    async (socketSignal) => workerPreviewTransport(await opened, run, socketSignal),
    signal,
    async (path, method, readSignal) =>
      Effect.runPromise((await opened).ReadLaunchPreview({ ...run, path, method }), { signal: readSignal }),
  )
}

/**
 * A preview in a window of its own, for a window on another computer's workspace, which has no page beside its
 * conversations. A native, private browser surface: its session knows exactly one live run.
 */
export const workerPreviews = (connect: (owner: BrowserWindow, signal: AbortSignal) => Promise<Electron.MessagePortMain>) => {
  const windows = new Map<string, BrowserWindow>()
  /** Asked for, not yet open: a second press while it opens is the same preview. */
  const opening = new Set<string>()
  /** The preview of one run, in a window of its own: an ordinary one, not the Althar window's child. */
  const open = (owner: BrowserWindow, target: PreviewTarget, id: string) => {
    opening.delete(id)
    if (owner.isDestroyed()) return
    const controller = new AbortController()
    const browser = session.fromPartition(`worker-preview:${randomUUID()}`)
    let local: Awaited<ReturnType<typeof workerPreviewLoopback>> | undefined
    /** The one page of its own the window may show: why the preview isn't there. */
    let reason: string | undefined
    const say = (page: string) => {
      reason = 'data:text/html;charset=utf-8,' + encodeURIComponent(page)
      return preview.loadURL(reason).catch(() => close())
    }
    const allowed = (value: string) => {
      if (value === reason) return true
      const url = URL.parse(value)
      return (
        local !== undefined &&
        url !== null &&
        url.host === local.host &&
        !url.username &&
        !url.password &&
        (url.protocol === 'http:' || url.protocol === 'ws:')
      )
    }
    browser.setPermissionRequestHandler((_contents, _permission, reply) => reply(false))
    browser.setPermissionCheckHandler(() => false)
    browser.on('will-download', (event) => event.preventDefault())
    browser.webRequest.onBeforeRequest((request, reply) => reply({ cancel: !allowed(request.url) }))
    browser.webRequest.onBeforeSendHeaders((request, reply) => {
      if (request.url === reason) {
        reply({ requestHeaders: request.requestHeaders })
        return
      }
      if (local === undefined || !allowed(request.url)) {
        reply({ cancel: true })
        return
      }
      reply({ requestHeaders: { ...request.requestHeaders, [PREVIEW_HEADER]: local.secret } })
    })
    const preview = new BrowserWindow({
      title: words.main.app.preview.title,
      backgroundColor: '#ffffff',
      width: 1_080,
      height: 740,
      autoHideMenuBar: true,
      webPreferences: { session: browser, sandbox: true, contextIsolation: true, nodeIntegration: false },
    })
    windows.set(id, preview)
    // Reloading the preview would drop the tunnel. The owner's reload is marked, so this window stays with it.
    spareFromLanguageReload(preview.webContents)
    preview.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
    const navigate = (event: { preventDefault(): void }, url: string) => {
      if (!allowed(url)) event.preventDefault()
    }
    preview.webContents.on('will-navigate', navigate)
    preview.webContents.on('will-redirect', navigate)
    const close = () => {
      if (!preview.isDestroyed()) preview.close()
    }
    const documentGone = (_event: unknown, _url: string, inPlace: boolean, mainFrame: boolean) => {
      // The owner loading again for a language change is not the person leaving the page.
      if (reloadingForLanguage(owner.webContents)) return
      if (mainFrame && !inPlace) close()
    }
    // Its page's process went: said in its place, as the page beside a conversation says it, with a way to load it again.
    preview.webContents.on('render-process-gone', (_event, { reason: why }) => {
      if (why === 'clean-exit' || local === undefined || preview.isDestroyed() || controller.signal.aborted) return
      const { gone, reload } = words.app.projects.pageView
      void say(reasonPage(gone, { label: reload, url: local.origin + target.path }))
    })
    owner.once('closed', close)
    owner.webContents.on('did-start-navigation', documentGone)
    preview.on('closed', () => {
      windows.delete(id)
      controller.abort()
      owner.removeListener('closed', close)
      if (!owner.isDestroyed() && !owner.webContents.isDestroyed()) owner.webContents.removeListener('did-start-navigation', documentGone)
      void browser.clearStorageData().catch(() => undefined)
    })
    void previewTunnel((signal) => connect(owner, signal), target, controller.signal)
      .then(async (loopback) => {
        local = loopback
        if (!preview.isDestroyed()) await preview.loadURL(loopback.origin + target.path)
      })
      .catch(async (error: unknown) => {
        // The page going elsewhere before it loaded, or the window closing, is no failure to say.
        const aborted = error instanceof Error && 'code' in error && error.code === 'ERR_ABORTED'
        if (preview.isDestroyed() || controller.signal.aborted || aborted) return
        await say(reasonPage(reasonOf(error)))
      })
  }
  return (owner: BrowserWindow, address: string): boolean => {
    const target = workerPreviewTarget(address)
    if (target === null) return false
    const id = `${owner.webContents.id}:${target.host}`
    const existing = windows.get(id)
    if (existing !== undefined) {
      existing.show()
      existing.focus()
      return true
    }
    if (opening.has(id) || windows.size + opening.size >= LIMIT) return true
    opening.add(id)
    // Not inside the Althar window's own window-open handler, which asked: a window made there, while that one is
    // still answering its page, can take the app down with it.
    setImmediate(() => open(owner, target, id))
    return true
  }
}
