import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'

/*
 * A small proxy on this computer, as an office's is: it says which hosts it was asked for and lets none out, so a spec sees what
 * would go through it with nothing leaving. One with a password asks for it (Basic) before anything else.
 */

export interface SmallProxy {
  readonly port: number
  /** Whether a host was asked of it, with the password where it has one. */
  readonly asked: (host: string) => boolean
  /** Whether a host was asked of it and turned away for the password. */
  readonly turnedAway: (host: string) => boolean
  /** Forgets what it was asked. */
  readonly forget: () => void
  readonly close: () => void
}

/** Starts one, `password` as `name:password` where it asks for one. */
export const smallProxy = async (password?: string): Promise<SmallProxy> => {
  const asked = new Set<string>()
  const turnedAway = new Set<string>()
  const wanted = password === undefined ? undefined : `Basic ${Buffer.from(password).toString('base64')}`
  const answer = (host: string, given: string | undefined) => {
    const passes = wanted === undefined || given === wanted
    ;(passes ? asked : turnedAway).add(host)
    return passes
  }
  const ASKS = 'Basic realm="Kestrel"'
  const server = createServer((request, response) => {
    const { hostname } = new URL(request.url ?? '', 'http://none')
    if (answer(hostname, request.headers['proxy-authorization'])) response.writeHead(502).end()
    else response.writeHead(407, { 'proxy-authenticate': ASKS }).end()
  })
  server.on('connect', (request, socket) => {
    const host = (request.url ?? '').replace(/:\d+$/, '')
    socket.on('error', () => socket.destroy())
    if (answer(host, request.headers['proxy-authorization'])) socket.end('HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n')
    else socket.end(`HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: ${ASKS}\r\nContent-Length: 0\r\n\r\n`)
  })
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening))
  return {
    port: (server.address() as AddressInfo).port,
    asked: (host) => asked.has(host),
    turnedAway: (host) => turnedAway.has(host),
    forget: () => {
      asked.clear()
      turnedAway.clear()
    },
    close: () => {
      server.closeAllConnections()
      server.close()
    },
  }
}
