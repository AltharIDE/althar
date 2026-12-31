import { createHash, createPrivateKey, createPublicKey } from 'node:crypto'
import { request as asked } from 'node:https'
import { createServer } from 'node:net'

import {
  Api,
  ClientChallenge,
  clientChallengeMessage,
  clientProtocol,
  type HttpsWorkspaceTarget,
  PairingRegistration,
  pairingRegistrationMessage,
} from '@althar/contracts'
import type { Client } from '@althar/contracts/conformance'
import {
  decodePairingCode,
  type DeviceKey,
  httpsJson,
  openHttpsConnection,
  signDeviceMessage,
  workspaceHttpsAgent,
} from '@althar/transport-node'
import { Clock, Effect, Layer, Schema, type Scope } from 'effect'
import { RpcClient } from 'effect/rpc'

import { overheard } from './processRuntime'

/*
 * A person's other devices, as a phone is: each with a key of its own, paired by a code the runtime made and come in by its
 * HTTPS listener, over the client every device has (`@althar/transport-node`). Its key is made of its name, so two
 * runtimes keep the same one, and its time is the runtime's, which stands still.
 */

/** The name the runtime's listener answers at: a .local one, whose certificate lasts into 2049 on this computer's clock too. */
export const PHONE_HOST = 'althar.local'

/** A port nothing listens on, for a run's own listener. */
export const freePort = Effect.promise(
  () =>
    new Promise<number>((resolve, reject) => {
      const server = createServer()
      server.once('error', reject)
      server.listen(0, '127.0.0.1', () => {
        const address = server.address()
        server.close(() => (typeof address === 'object' && address !== null ? resolve(address.port) : reject(new Error('No port'))))
      })
    }),
)

/** A request a device, or a stranger, makes of the listener by hand: what it says beside what every one says. */
export interface Knock {
  readonly path: string
  /** `GET`, or `POST` where it sends something. */
  readonly method?: string
  readonly headers?: Readonly<Record<string, string>>
  /** What it sends, as JSON, or, as text, just so. */
  readonly sends?: unknown
  /** So many times at once: the statuses they were answered, each with how many were. */
  readonly times?: number
  /** Whose proof it carries: a paired device's, made for it now. */
  readonly provedBy?: string
  /** The proof the knock before carried, sent again. */
  readonly sameProof?: true
}

/** What a request to become the API's WebSocket says. */
const UPGRADE = {
  connection: 'Upgrade',
  upgrade: 'websocket',
  'sec-websocket-version': '13',
  'sec-websocket-key': Buffer.from('a made-up key 16').toString('base64'),
}

/** An Ed25519 key made of a name. */
const keyOf = (name: string): DeviceKey => {
  const seed = createHash('sha256').update(`a device of the harness: ${name}`).digest()
  const der = Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), seed])
  const publicKey = createPublicKey(createPrivateKey({ key: der, format: 'der', type: 'pkcs8' })).export({ format: 'jwk' }).x
  if (publicKey === undefined) throw new Error('An Ed25519 key with no public half')
  return { publicKey, privateKey: der.toString('base64url') }
}

interface Paired {
  readonly key: DeviceKey
  readonly target: HttpsWorkspaceTarget
}

/** The devices of a run, on the listener at `port`, whose clock stands at `now`. */
export const devicesOn = (port: number, now: () => number) => {
  const paired = new Map<string, Paired>()
  let trust: Pick<HttpsWorkspaceTarget, 'origin' | 'tlsKeyPin' | 'tlsCertificate' | 'tlsAuthority'> | undefined
  let proof: string | undefined
  const dial = { host: '127.0.0.1', port }
  /** Work on the runtime's own time, but for what it waits. */
  const timed = <A, Err, R>(work: Effect.Effect<A, Err, R>) =>
    Effect.gen(function* () {
      const clock = yield* Clock.Clock
      const still: Clock.Clock = {
        sleep: (duration) => clock.sleep(duration),
        currentTimeMillis: Effect.sync(now),
        currentTimeMillisUnsafe: now,
        currentTimeNanos: clock.currentTimeNanos,
        currentTimeNanosUnsafe: () => clock.currentTimeNanosUnsafe(),
        monotonicTimeNanos: clock.monotonicTimeNanos,
        monotonicTimeNanosUnsafe: () => clock.monotonicTimeNanosUnsafe(),
      }
      return yield* Effect.provideService(work, Clock.Clock, still)
    })
  const agent = Effect.suspend(() => {
    if (trust?.tlsCertificate === undefined) return Effect.die(new Error('No code was read yet, so the listener can’t be trusted'))
    return workspaceHttpsAgent(trust.origin, { ...trust, tlsCertificate: trust.tlsCertificate }, dial)
  })
  const its = (name: string) => {
    const device = paired.get(name)
    if (device === undefined) throw new Error(`No device is paired as ${name}`)
    return device
  }
  const proofOf = (name: string) =>
    Effect.gen(function* () {
      const { key, target } = its(name)
      const challenge = yield* Schema.decodeUnknownEffect(ClientChallenge)(
        yield* httpsJson(target.origin, '/v1/connections/challenge', yield* agent, {
          homeId: target.workspaceId,
          deviceId: target.deviceId,
        }),
      )
      const signature = yield* signDeviceMessage(key.privateKey, clientChallengeMessage(challenge))
      const said = { challenge: Schema.encodeSync(ClientChallenge)(challenge), signature }
      return `Althar-Device ${Buffer.from(JSON.stringify(said)).toString('base64url')}`
    })
  return {
    /** Reads a code, as a device does: what it says but for what is random. */
    read: (code: string) => {
      const read = decodePairingCode(code)
      trust = read
      const { token: _token, tlsKeyPin: _pin, tlsCertificate: _certificate, tlsAuthority, ...said } = read
      return { ...said, authority: tlsAuthority !== undefined }
    },
    /** What a device sends to pair by a code, `changed` as a scenario has it. */
    claim: (name: string, code: string) =>
      Effect.gen(function* () {
        const read = decodePairingCode(code)
        const key = keyOf(name)
        const input = { workspaceId: read.workspaceId, token: read.token, name, publicKey: key.publicKey }
        const signature = yield* signDeviceMessage(key.privateKey, pairingRegistrationMessage(input))
        return Schema.encodeSync(PairingRegistration)({ ...input, signature })
      }),
    /** Keeps the device a claim paired, to come in as it. */
    keep: (name: string, code: string, deviceId: string) => {
      const { origin, workspaceId, tlsKeyPin, tlsCertificate, tlsAuthority } = decodePairingCode(code)
      const target = { origin, workspaceId, tlsKeyPin, tlsCertificate, deviceId, ...(tlsAuthority === undefined ? {} : { tlsAuthority }) }
      paired.set(name, { key: keyOf(name), target })
    },
    /** Knocks as it is said: what is answered, its body and what it says of itself; or that the connection was dropped. */
    knock: ({ path, method, headers, sends, times, provedBy, sameProof }: Knock) =>
      timed(
        Effect.gen(function* () {
          const dialled = yield* agent
          if (provedBy !== undefined) proof = yield* proofOf(provedBy)
          const carried = provedBy !== undefined || sameProof === true
          const upgrades = path === '/v1/api'
          const body = sends === undefined ? undefined : typeof sends === 'string' ? sends : JSON.stringify(sends)
          const one = Effect.promise(
            () =>
              new Promise<unknown>((resolve) => {
                const asking = asked(
                  new URL(path, trust!.origin),
                  {
                    agent: dialled,
                    method: method ?? (body === undefined ? 'GET' : 'POST'),
                    headers: {
                      ...(upgrades ? UPGRADE : body === undefined ? {} : { 'content-type': 'application/json' }),
                      ...(carried && proof !== undefined ? { authorization: proof } : {}),
                      ...headers,
                    },
                  },
                  (response) => {
                    const chunks: Array<Buffer> = []
                    response.on('data', (chunk: Buffer) => chunks.push(chunk))
                    response.once('error', () => resolve('dropped'))
                    response.once('end', () => {
                      const text = Buffer.concat(chunks).toString('utf8')
                      const said = ['content-type', 'cache-control', 'x-content-type-options', 'sec-websocket-version']
                      resolve({
                        status: response.statusCode,
                        says: text.startsWith('{') ? JSON.parse(text) : text,
                        ...Object.fromEntries(said.flatMap((name) => (name in response.headers ? [[name, response.headers[name]]] : []))),
                      })
                    })
                  },
                )
                asking.once('error', () => resolve('dropped'))
                asking.once('upgrade', (response, socket) => {
                  socket.destroy()
                  resolve({ status: response.statusCode, accept: response.headers['sec-websocket-accept'] })
                })
                asking.end(body)
              }),
          )
          if (times === undefined) return yield* one
          const counted: Record<string, number> = {}
          for (let time = 0; time < times; time += 1) {
            const answered = yield* one
            const status = typeof answered === 'object' && answered !== null && 'status' in answered ? String(answered.status) : 'dropped'
            counted[status] = (counted[status] ?? 0) + 1
          }
          return counted
        }).pipe(Effect.scoped),
      ),
    /** A client of the API, come in as a paired device, and told once the runtime cuts it. */
    connect: (
      name: string,
      heard: (message: unknown) => void,
    ): Effect.Effect<{ client: Client; cut: Effect.Effect<void> }, unknown, Scope.Scope> =>
      timed(
        Effect.gen(function* () {
          const { key, target } = its(name)
          const { host } = new URL(target.origin)
          const { port: opened } = yield* openHttpsConnection(target, (message) => signDeviceMessage(key.privateKey, message), {
            name: host,
            dial,
          })
          const cut = Effect.callback<void>((resume) => {
            const stop = opened.closed(() => resume(Effect.void))
            return Effect.sync(stop)
          })
          const protocol = yield* Layer.build(clientProtocol(overheard(opened, heard)))
          return { client: yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol)), cut }
        }),
      ),
  }
}

export type Devices = ReturnType<typeof devicesOn>
