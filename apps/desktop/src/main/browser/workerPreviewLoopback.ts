import { randomBytes, timingSafeEqual } from 'node:crypto'
import { Agent, createServer, request, type IncomingHttpHeaders, type IncomingMessage, type ServerResponse } from 'node:http'
import type { AddressInfo } from 'node:net'
import { duplexPair, type Duplex } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import { ApiError, errorWords, type WorkerPreviewResponse } from '@althar/contracts'
import { words } from '@althar/words'

export const PREVIEW_HEADER = 'x-althar-preview-session'
/** What the browser shows where the run on the worker doesn't answer: what to look at. */
const unavailable = () => words.main.app.preview.unavailable

const escaped = (text: string) => text.replace(/[&<>"']/g, (character) => `&#${character.charCodeAt(0)};`)

/** Why a preview didn't open, in a line: the workspace's words where it answered, else that it isn't answering. */
export const reasonOf = (error: unknown): string => (error instanceof ApiError ? errorWords(error) : unavailable())

/** A page of one line, in place of a blank window, saying why the preview isn't there, and a way on from it, where there is one. */
export const reasonPage = (line: string, on?: { readonly label: string; readonly url: string }): string =>
  `<!doctype html><html><head><meta charset="utf-8"><title>${escaped(words.main.app.preview.title)}</title><style>` +
  'html{color-scheme:light dark}body{margin:0;min-height:100vh;display:grid;place-items:center;' +
  'font:14px/1.5 system-ui,-apple-system,sans-serif;color:CanvasText;background:Canvas}' +
  'main{max-width:32rem;margin:24px;text-align:center}p{margin:0 0 12px;opacity:.75}</style></head>' +
  `<body><main><p>${escaped(line)}</p>${on === undefined ? '' : `<a href="${escaped(on.url)}">${escaped(on.label)}</a>`}</main></body></html>`

/** Answers a page that couldn't be reached with why, or, begun already, cuts it off. */
const refuse = (response: ServerResponse, line: string) => {
  if (!response.headersSent && !response.destroyed)
    response.writeHead(502, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' }).end(reasonPage(line))
  else response.destroy()
}

/** How long a run's app may take to start answering a page: a dev server's first build counts, a stalled one doesn't. */
const ANSWER_WITHIN = 60_000
const stalled = () => words.main.app.preview.stalled

/** A redirect the preview won't follow, off this run's own origin: said, rather than an empty page. */
const leaving = (status: number, sent: string | undefined, kept: string | null) => {
  if (sent === undefined || kept !== null || status < 300 || status >= 400) return null
  const where = URL.parse(sent, REMOTE_ORIGIN)?.host
  return words.main.app.preview.sentElsewhere(where ?? '')
}

/** Whether the workspace answered for its own release: one without the socket calls, older, reads a page whole instead. */
const answered = (error: unknown) => error instanceof ApiError && error.code?._tag !== 'WorkspaceLacks'
const REMOTE_ORIGIN = 'http://localhost'
const API_ORIGIN = new URL(REMOTE_ORIGIN)
const HOPS = ['connection', 'keep-alive', 'proxy-authenticate', 'proxy-authorization', 'te', 'trailer', 'transfer-encoding', 'upgrade']
const METHODS = new Set(['GET', 'HEAD', 'POST', 'PUT', 'PATCH', 'DELETE', 'OPTIONS'])

const headersFor = (headers: IncomingHttpHeaders, skip: ReadonlyArray<string>) => {
  const excluded = new Set([
    ...HOPS,
    ...skip,
    ...(headers.connection?.split(',').map((item) => item.trim().toLowerCase()) ?? []),
    PREVIEW_HEADER,
  ])
  return Object.fromEntries(Object.entries(headers).filter(([name]) => !excluded.has(name)))
}

const linkFor = (value: string, origin: string) => {
  const link = URL.parse(value, REMOTE_ORIGIN)
  if (link?.protocol !== 'http:' || !['localhost', '127.0.0.1', '[::1]'].includes(link.hostname) || link.username || link.password)
    return null
  return origin + link.pathname + link.search + link.hash
}

/**
 * Chromium asks for a dev server's modules in bursts. The runtime admits three sockets per run, including
 * the live reload WebSocket. Queue HTTP requests here and hand each socket straight to the next request.
 * Return the stream synchronously so Agent counts opens in flight.
 */
const previewAgent = (connect: (signal: AbortSignal) => Promise<Duplex>, signal: AbortSignal) => {
  const agent = new Agent({ maxSockets: 2, keepAlive: true })
  // These streams have no TCP keep-alive timer. Let the server end idle connections, or give the slot
  // back after a short gap between requests.
  const idle = new WeakMap<Duplex, NodeJS.Timeout>()
  const clearIdle = (socket: Duplex) => {
    clearTimeout(idle.get(socket))
    idle.delete(socket)
  }
  agent.keepSocketAlive = (socket) => {
    idle.set(
      socket,
      setTimeout(() => socket.destroy(), 3_000),
    )
    return true
  }
  agent.createConnection = () => {
    const [client, bridge] = duplexPair()
    const controller = new AbortController()
    client.once('close', () => {
      clearIdle(client)
      controller.abort()
      bridge.destroy()
    })
    void connect(AbortSignal.any([signal, controller.signal])).then(
      (worker) => {
        if (client.destroyed) worker.destroy()
        else void pipeline(bridge, worker, bridge).catch(() => client.destroy())
      },
      (error: unknown) => client.destroy(new OpenFailed(error)),
    )
    // Agent.reuseSocket calls ref() when it takes a stream out of the idle pool.
    return Object.assign(client, { ref: () => clearIdle(client) })
  }
  return agent
}

/** Interpret the workspace's reply here. An HTTP peer's error is never a workspace error to decode. */
class OpenFailed extends Error {
  readonly unreached: boolean
  readonly answered: boolean
  constructor(error: unknown) {
    super(reasonOf(error))
    const code = error instanceof ApiError ? error.code : undefined
    this.unreached = code?._tag === 'LaunchRefused' && code.why === 'preview_unreached'
    this.answered = answered(error)
  }
}

/** A throwaway loopback origin for just one browser partition and one live worker run. */
export const workerPreviewLoopback = async (
  connect: (signal: AbortSignal) => Promise<Duplex>,
  signal: AbortSignal,
  olderWorkspace?: (path: string, method: 'GET' | 'HEAD', signal: AbortSignal) => Promise<WorkerPreviewResponse>,
  { answerWithin = ANSWER_WITHIN }: { readonly answerWithin?: number } = {},
) => {
  signal.throwIfAborted()
  const sockets = new Set<Duplex>()
  const secret = randomBytes(24).toString('hex')
  const bytes = Buffer.from(secret)
  let origin = ''
  let host = ''
  const allowed = (incoming: IncomingMessage) => {
    const credential = incoming.headers[PREVIEW_HEADER]
    const path = incoming.url
    return (
      incoming.headers.host === host &&
      (incoming.headers.origin === undefined || incoming.headers.origin === origin) &&
      typeof credential === 'string' &&
      Buffer.byteLength(credential) === bytes.length &&
      timingSafeEqual(Buffer.from(credential), bytes) &&
      path !== undefined &&
      path.startsWith('/') &&
      !path.startsWith('//') &&
      !path.includes('\\')
    )
  }
  const outgoingHeaders = (incoming: IncomingMessage) => ({
    ...headersFor(incoming.headers, ['host', 'origin', 'referer']),
    host: API_ORIGIN.host,
    ...(incoming.headers.origin === undefined ? {} : { origin: REMOTE_ORIGIN }),
  })
  const agent = previewAgent(connect, signal)
  const used = new WeakSet<Duplex>()
  const local = createServer({ headersTimeout: 5_000, requestTimeout: 30_000, maxHeaderSize: 16 * 1024 }, (incoming, response) => {
    const method = incoming.method
    if (!allowed(incoming) || method === undefined || !METHODS.has(method)) {
      response.writeHead(403, { connection: 'close' }).end()
      return
    }
    const controller = new AbortController()
    response.once('close', () => controller.abort())
    const localSignal = AbortSignal.any([signal, controller.signal])
    const failed = async (error: OpenFailed) => {
      if (olderWorkspace === undefined || error.answered || (method !== 'GET' && method !== 'HEAD')) {
        refuse(response, error.message)
        return
      }
      const cached = await olderWorkspace(incoming.url ?? '/', method, localSignal)
      const location = cached.location === null ? null : linkFor(cached.location, origin)
      const away = leaving(cached.status, cached.location ?? undefined, location)
      if (away !== null) {
        refuse(response, away)
        return
      }
      response.writeHead(cached.status, {
        'content-type': cached.contentType,
        'cache-control': 'no-store',
        ...(location === null ? {} : { location }),
      })
      response.end(method === 'HEAD' ? undefined : Buffer.from(cached.bodyBase64, 'base64'))
    }
    // A worker can still be releasing the previous navigation's sockets, and a dev server can close
    // an idle socket while the next request is on its way. Only retry a bodyless read before any headers.
    const read =
      (method === 'GET' || method === 'HEAD') &&
      incoming.headers['transfer-encoding'] === undefined &&
      (incoming.headers['content-length'] ?? '0') === '0'
    const send = (again: boolean) => {
      // Invalid request options can throw before a ClientRequest exists to emit an error.
      let peer
      try {
        peer = request({
          hostname: API_ORIGIN.hostname,
          path: incoming.url,
          method,
          headers: outgoingHeaders(incoming),
          agent,
          signal: localSignal,
        })
      } catch {
        refuse(response, unavailable())
        return
      }
      // Until the app sends its headers; a page it streams after may take as long as it likes.
      let reused = false
      peer.once('socket', (socket) => {
        reused = used.has(socket)
        used.add(socket)
      })
      const deadline = setTimeout(() => {
        refuse(response, stalled())
        peer.destroy()
      }, answerWithin)
      peer.once('close', () => clearTimeout(deadline))
      peer.on('error', (error) => {
        clearTimeout(deadline)
        if (localSignal.aborted || response.headersSent) return
        if (read && !again && (reused || (error instanceof OpenFailed && error.unreached))) {
          send(true)
          return
        }
        if (error instanceof OpenFailed) void failed(error).catch((cause: unknown) => refuse(response, reasonOf(cause)))
        else refuse(response, unavailable())
      })
      peer.once('response', (result) => {
        clearTimeout(deadline)
        const headers = headersFor(result.headers, ['location', 'set-cookie'])
        const location = result.headers.location === undefined ? null : linkFor(result.headers.location, origin)
        const away = leaving(result.statusCode ?? 502, result.headers.location, location)
        if (away !== null) {
          result.resume()
          refuse(response, away)
          return
        }
        if (location !== null) headers.location = location
        if (result.headers['set-cookie'] !== undefined)
          headers['set-cookie'] = result.headers['set-cookie'].map((cookie) => cookie.replace(/;\s*domain\s*=[^;]*/gi, ''))
        response.writeHead(result.statusCode ?? 502, headers)
        void pipeline(result, response).catch(() => response.destroy())
      })
      if (again) peer.end()
      else incoming.pipe(peer)
    }
    incoming.once('error', () => controller.abort())
    send(false)
  })
  local.maxConnections = 16
  local.on('connection', (socket) => {
    sockets.add(socket)
    socket.once('close', () => sockets.delete(socket))
  })
  local.on('connect', (_request, socket) => socket.destroy())
  local.on('upgrade', (incoming, browser, head) => {
    if (
      !allowed(incoming) ||
      incoming.method !== 'GET' ||
      incoming.headers.upgrade?.toLowerCase() !== 'websocket' ||
      typeof incoming.headers['sec-websocket-key'] !== 'string'
    ) {
      browser.destroy()
      return
    }
    // Node takes its own error listener off an upgraded socket: until the pipeline below has one, an error here (the
    // page going, a reset) would be uncaught in the main process, and take the app down.
    browser.on('error', () => browser.destroy())
    browser.pause()
    const controller = new AbortController()
    browser.once('close', () => controller.abort())
    void connect(AbortSignal.any([signal, controller.signal]))
      .then((worker) => {
        if (browser.destroyed) {
          worker.destroy()
          return
        }
        const headers = { ...outgoingHeaders(incoming), connection: 'Upgrade', upgrade: 'websocket' }
        const serialized = Object.entries(headers).flatMap(([name, values]) =>
          (Array.isArray(values) ? values : [values]).filter((value) => value !== undefined).map((value) => name + ': ' + value),
        )
        worker.write(['GET ' + (incoming.url ?? '/') + ' HTTP/1.1', ...serialized, '', ''].join('\r\n'))
        if (head.byteLength > 0) worker.write(head)
        void pipeline(browser, worker, browser).catch(() => browser.destroy())
      })
      .catch(() => browser.destroy())
  })
  const close = () => {
    agent.destroy()
    local.close()
    for (const socket of sockets) socket.destroy()
  }
  await new Promise<void>((resolve, reject) => {
    local.on('error', reject)
    local.listen(0, '127.0.0.1', resolve)
  })
  signal.addEventListener('abort', close, { once: true })
  if (signal.aborted) {
    close()
    signal.throwIfAborted()
  }
  host = '127.0.0.1:' + (local.address() as AddressInfo).port
  origin = 'http://' + host
  return { origin, host, secret }
}
