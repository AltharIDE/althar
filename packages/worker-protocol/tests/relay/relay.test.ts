import { createHash, randomBytes } from 'node:crypto'
import { once } from 'node:events'
import { readFileSync } from 'node:fs'
import { request } from 'node:https'
import { createServer, type Socket } from 'node:net'

import { afterEach, describe, expect, it } from 'vitest'
import { WebSocket } from 'ws'

import { connectHomeRelay, validateHomeRelay } from '../../src/relay/relayClient.ts'
import { RELAY_READY, relayPath } from '../../src/relay/relayProtocol.ts'
import { bindWorkerRelay } from '../../src/relay/relayServer.ts'

/*
 * The relay pairs a workspace and its worker where neither can reach the other: each dials out to it with its own token for
 * their route, and once both are there it passes what either sends to the other, untouched (their own TLS runs inside).
 * Here on localhost, with a certificate of its own (tests/fixtures/tls).
 */

const certificate = readFileSync(new URL('../fixtures/tls/certificate.pem', import.meta.url))
const key = readFileSync(new URL('../fixtures/tls/key.pem', import.meta.url))
const digest = (token: string) => createHash('sha256').update(token).digest('hex')

/** A route, with its home's and its worker's tokens. */
const routeOf = (digit: string, expiresAt = Date.now() + 60_000) => {
  const home = randomBytes(32).toString('base64url')
  const worker = randomBytes(32).toString('base64url')
  return { home, worker, settings: { id: `wrl_${digit.repeat(32)}`, homeDigest: digest(home), workerDigest: digest(worker), expiresAt } }
}

const closing: Array<() => unknown> = []
afterEach(async () => {
  for (const close of closing.splice(0).reverse()) await close()
})

const relayOf = async (routes: ReadonlyArray<ReturnType<typeof routeOf>>) => {
  const relay = await bindWorkerRelay({ host: '127.0.0.1', port: 0, certificate, key, routes: routes.map((one) => one.settings) })
  closing.push(relay.close)
  const urlOf = (route: ReturnType<typeof routeOf>, role: 'home' | 'worker') =>
    `wss://localhost:${relay.port}/v1/worker-relay/${route.settings.id}/${role}`
  /** A peer on the route, by its token: open, with the relay's word that its other side is there to come. */
  const peer = (route: ReturnType<typeof routeOf>, role: 'home' | 'worker', token?: string, path = urlOf(route, role)) => {
    const socket = new WebSocket(path, {
      ca: certificate,
      ...(token === undefined ? {} : { headers: { Authorization: `Bearer ${token}` } }),
    })
    socket.on('error', () => undefined)
    closing.push(() => socket.terminate())
    const ready = once(socket, 'message')
    void ready.catch(() => undefined)
    return { socket, ready }
  }
  /** Why the relay refused a peer: the status of its answer. */
  const refused = async (...given: Parameters<typeof peer>) => {
    const { socket } = peer(...given)
    const [, response] = (await once(socket, 'unexpected-response')) as [unknown, { statusCode: number }]
    return response.statusCode
  }
  return { ...relay, peer, refused, urlOf }
}

describe('a relay route’s path', () => {
  it('names the route and the side', () => {
    expect(relayPath(`/v1/worker-relay/wrl_${'a'.repeat(32)}/home`)).toEqual({ route: `wrl_${'a'.repeat(32)}`, role: 'home' })
    expect(relayPath(`/v1/worker-relay/wrl_${'a'.repeat(32)}/other`)).toBeUndefined()
    expect(relayPath('/')).toBeUndefined()
  })
})

describe('the workspace’s side of a route', () => {
  const route = routeOf('a')
  const valid = { url: `wss://relay.example/v1/worker-relay/${route.settings.id}/home`, token: route.home, ca: certificate }

  it('dials only a relay’s home path over TLS, with a token and an authority to trust', () => {
    expect(() => validateHomeRelay(valid)).not.toThrow()
    for (const given of [
      { url: valid.url.replace('wss:', 'ws:') },
      { url: valid.url.replace('wss://', 'wss://user:pass@') },
      { url: `${valid.url}?a=1` },
      { url: `${valid.url}#a` },
      { url: valid.url.replace('/home', '/worker') },
      { token: 'short' },
      { ca: Buffer.alloc(0) },
    ])
      expect(() => validateHomeRelay({ ...valid, ...given })).toThrow('Invalid workspace relay endpoint or credential')
  })
})

describe('the relay', () => {
  it('starts only from routes it can keep apart, each for a day at most', async () => {
    const now = Date.now()
    const one = routeOf('a').settings
    const invalid = 'Invalid worker relay route or expiry'
    const refusals: Array<[unknown, string]> = [
      [[], 'Expected 1 to 128 worker relay routes'],
      ['routes', 'Expected 1 to 128 worker relay routes'],
      [Array.from({ length: 129 }, () => one), 'Expected 1 to 128 worker relay routes'],
      [[null], 'Invalid worker relay route'],
      [[{ ...one, id: 'wrl_1' }], invalid],
      [[one, { ...routeOf('b').settings, id: one.id }], invalid],
      [[{ ...one, homeDigest: 'x' }], invalid],
      [[{ ...one, workerDigest: one.homeDigest }], invalid],
      [[one, { ...routeOf('b').settings, homeDigest: one.workerDigest }], invalid],
      [[{ ...one, expiresAt: now - 1 }], invalid],
      [[{ ...one, expiresAt: now + 2 * 24 * 60 * 60 * 1000 }], invalid],
      [[{ ...one, expiresAt: now + 0.5 }], invalid],
    ]
    for (const [routes, message] of refusals)
      await expect(bindWorkerRelay({ host: '127.0.0.1', port: 0, certificate, key, routes })).rejects.toThrow(message)
  })

  it('stops where it can’t listen', async () => {
    const relay = await relayOf([routeOf('a')])
    await expect(
      bindWorkerRelay({ host: '127.0.0.1', port: relay.port, certificate, key, routes: [routeOf('b').settings] }),
    ).rejects.toThrow('EADDRINUSE')
  })

  it('pairs a route’s workspace and worker, and passes what either sends to the other', async () => {
    const route = routeOf('a')
    const relay = await relayOf([route])
    const home = relay.peer(route, 'home', route.home)
    await once(home.socket, 'open')
    const worker = relay.peer(route, 'worker', route.worker)
    for (const side of [home, worker]) expect((await side.ready)[0]).toEqual(Buffer.of(RELAY_READY))
    const heard = once(worker.socket, 'message')
    home.socket.send(Buffer.from('hello'))
    expect(Buffer.concat([(await heard)[0] as Buffer]).toString()).toBe('hello')
  })

  it('refuses a peer without its side’s token for a route it has, or a side already there', async () => {
    const a = routeOf('a')
    const b = routeOf('b')
    const relay = await relayOf([a, b])
    expect(await relay.refused(a, 'home')).toBe(401)
    expect(await relay.refused(a, 'home', a.worker)).toBe(401)
    expect(await relay.refused(a, 'worker', b.worker)).toBe(401)
    expect(await relay.refused(a, 'home', 'short')).toBe(401)
    expect(await relay.refused(a, 'home', a.home, relay.urlOf(routeOf('c'), 'home'))).toBe(401)
    expect(await relay.refused(a, 'home', a.home, `wss://localhost:${relay.port}/elsewhere`)).toBe(401)
    const home = relay.peer(a, 'home', a.home)
    await once(home.socket, 'open')
    expect(await relay.refused(a, 'home', a.home)).toBe(409)
  })

  it('answers nothing but a route', async () => {
    const relay = await relayOf([routeOf('a')])
    const answer = request({ host: 'localhost', port: relay.port, path: '/', ca: certificate })
    answer.end()
    const [response] = (await once(answer, 'response')) as [{ statusCode: number; resume: () => void }]
    response.resume()
    expect(response.statusCode).toBe(404)
  })

  it('ends a route where a peer speaks before its other side is there, and takes it again after', async () => {
    const route = routeOf('a')
    const relay = await relayOf([route])
    const early = relay.peer(route, 'home', route.home)
    await once(early.socket, 'open')
    early.socket.send(Buffer.from('too soon'))
    await once(early.socket, 'close')
    const again = relay.peer(route, 'home', route.home)
    await once(again.socket, 'open')
    const worker = relay.peer(route, 'worker', route.worker)
    await worker.ready
    worker.socket.terminate()
    await once(again.socket, 'close')
  })
})

describe('a workspace on a relay', () => {
  it('reaches its own listener once its worker is there, and stops when told', async () => {
    const route = routeOf('a')
    const relay = await relayOf([route])
    const accepted: Socket[] = []
    const listener = createServer((socket) => {
      accepted.push(socket)
      socket.pipe(socket)
    })
    listener.listen(0, '127.0.0.1')
    await once(listener, 'listening')
    closing.push(() => new Promise((resolve) => listener.close(resolve)))
    closing.push(() => accepted.forEach((socket) => socket.destroy()))
    const address = listener.address() as { port: number }
    const stop = connectHomeRelay(
      { url: relay.urlOf(route, 'home'), token: route.home, ca: certificate },
      { host: '127.0.0.1', port: address.port },
    )
    closing.push(stop)
    // Ready once both sides are there, whichever dialed first.
    const worker = relay.peer(route, 'worker', route.worker)
    await worker.ready
    const echoed = once(worker.socket, 'message')
    worker.socket.send(Buffer.from('ping'))
    expect(Buffer.from((await echoed)[0] as Buffer).toString()).toBe('ping')
    stop()
    await once(worker.socket, 'close')
  })
})
