import { createECDH, createHash, createPrivateKey, createPublicKey } from 'node:crypto'
import { request as asked } from 'node:https'
import { setTimeout } from 'node:timers/promises'

import type { WorkerGrant } from '@althar/contracts'
import { connectWorker, type HomeSaid, type WorkerHello, type WorkerTarget } from '@althar/worker-protocol/testing'

/*
 * A person's other computers that run tasks, as the workspace's workers are: each with a key of its own, joined by a code the
 * workspace made or signed for by its key, and come in to its worker port over TLS with the certificate it was given. It says
 * what a scenario has it say, and beats as a worker does. Its key is made of its name, so two runtimes sign the same one.
 */

/** What a worker does, by its name. */
export type WorkerAct =
  /** Joins by a code, as a machine without SSH does: what it was answered. */
  | { readonly joins: string; readonly named?: string }
  /** Is handed what the workspace signed for its key. */
  | { readonly granted: unknown }
  /**
   * Comes in, saying this in its hello, and is heard: what the workspace said first. Asked whether it can fetch a repository, it can,
   * unless this is why not.
   */
  | { readonly connects: Told<WorkerHello>; readonly cantFetch?: string }
  /** What the workspace has said to it since it was last asked, but for its answers to its heartbeats. */
  | 'heard'
  /** Goes, its connection cut. */
  | 'leaves'

/** What its hello says of the harness's worker unless a scenario has it otherwise: one of now, set up by its workspace. */
const HELLO = {
  version: 2,
  sideBySide: true,
  anyProject: true,
  reportsSignIn: true,
  updatesOnRequest: true,
  takesNamedRelease: true,
  release: '0.0.1',
} satisfies WorkerHello

/** What a scenario may have a hello say, as data. */
type Told<T> = T extends object ? { readonly [K in keyof T]: Told<T[K]> } : T

/** How often a worker beats, in milliseconds: well within the time a workspace waits for it. */
const BEATS = 2_000
/** How long the workspace is given to say something, in milliseconds. */
const WITHIN = 20_000

const digits = (of: string) => createHash('sha256').update(`a worker of the harness: ${of}`).digest('hex').slice(0, 32)

/** A P-256 key made of a name: its private half, and its public one as a worker sends it. */
const keyOf = (name: string) => {
  const secret = createHash('sha256').update(`a worker of the harness: ${name}`).digest()
  const curve = createECDH('prime256v1')
  curve.setPrivateKey(secret)
  const point = curve.getPublicKey()
  const said = (bytes: Buffer) => bytes.toString('base64url')
  const jwk = { kty: 'EC', crv: 'P-256', d: said(secret), x: said(point.subarray(1, 33)), y: said(point.subarray(33)) }
  const key = createPrivateKey({ key: jwk, format: 'jwk' })
  return {
    key: key.export({ type: 'pkcs8', format: 'pem' }).toString(),
    publicKey: createPublicKey(key).export({ type: 'spki', format: 'der' }).toString('base64url'),
  }
}

/** The public key a worker of this name sends its workspace. */
export const workerKeyOf = (name: string) => keyOf(name).publicKey

interface Code {
  readonly homeId: string
  readonly port: number
  readonly authority: string
  readonly token: string
}

const PEM = 'CERTIFICATE'
const pemOf = (der: string) => {
  const lines =
    Buffer.from(der, 'base64url')
      .toString('base64')
      .match(/.{1,64}/gu) ?? []
  return `-----BEGIN ${PEM}-----\n${lines.join('\n')}\n-----END ${PEM}-----\n`
}

/** The name every workspace's worker certificate carries. */
const SERVER = 'home.althar.invalid'

const enrolls = (code: Code, publicKey: string, name: string | undefined) =>
  new Promise<{ readonly status: number | undefined; readonly says: unknown }>((resolve, reject) => {
    const asking = asked(
      {
        host: '127.0.0.1',
        port: code.port,
        path: '/v1/workers/enroll',
        method: 'POST',
        ca: pemOf(code.authority),
        servername: SERVER,
        agent: false,
        headers: { 'content-type': 'application/json' },
      },
      (response) => {
        const chunks: Array<Buffer> = []
        response.on('data', (chunk: Buffer) => chunks.push(chunk))
        response.once('error', reject)
        response.once('end', () => resolve({ status: response.statusCode, says: JSON.parse(Buffer.concat(chunks).toString('utf8')) }))
      },
    )
    asking.once('error', reject)
    asking.end(JSON.stringify({ token: code.token, publicKey, ...(name === undefined ? {} : { name }) }))
  })

/** What the workspace said, but for what a frame holds nothing of. */
const saidOf = (said: HomeSaid) => {
  const { $typeName: _type, ...value } = (said.value ?? { $typeName: '' }) as { readonly $typeName: string }
  return { says: said.case, ...value }
}

/** The workers of a run. */
export const workersHere = () => {
  const grants = new Map<string, Omit<WorkerTarget, 'key'> & { readonly workerId: string }>()
  const open = new Map<string, { readonly leave: () => void; readonly heard: Array<HomeSaid>; readonly why: () => string | undefined }>()
  const leaves = (name: string) => {
    open.get(name)?.leave()
    open.delete(name)
  }
  const comes = async (name: string, hello: WorkerHello, cantFetch: string | undefined) => {
    const grant = grants.get(name)
    if (grant === undefined) throw new Error(`No worker is enrolled as ${name}`)
    leaves(name)
    const heard: Array<HomeSaid> = []
    let why: string | undefined
    const target = { ...grant, key: keyOf(name).key }
    const { say, leave } = connectWorker(
      target,
      (said) => {
        if (said.case !== 'heartbeat') heard.push(said)
        if (said.case !== 'repositoryCheck') return
        const { checkId } = said.value
        say({ case: 'repositoryChecked', value: { checkId, fetches: cantFetch === undefined, problem: cantFetch ?? '' } })
      },
      (ended) => (why ??= ended),
    )
    const ids = { workerId: grant.workerId, journalId: `wjn_${digits(name)}`, connectionId: `wcn_${digits(`${name}, connected`)}` }
    say({ case: 'hello', value: { ...HELLO, ...ids, ...hello } })
    let sequence = 0
    const { reportsSignIn, signedIn, capacity } = { ...HELLO, ...hello }
    const beats = setInterval(() => {
      const more = { ...(signedIn === undefined ? {} : { signedIn }), ...(capacity === undefined ? {} : { capacity }) }
      say({ case: 'heartbeat', value: { sequence: ++sequence, reportsSignIn, ...more } })
    }, BEATS)
    open.set(name, {
      heard,
      why: () => why,
      leave: () => {
        clearInterval(beats)
        leave()
      },
    })
    const from = Date.now()
    while (heard.length === 0 && why === undefined) {
      if (Date.now() - from > WITHIN) throw new Error(`The workspace never answered ${name}`)
      await setTimeout(10)
    }
    const first = heard.shift()
    return first === undefined ? { ended: why } : saidOf(first)
  }
  return {
    act: async (name: string, act: WorkerAct): Promise<unknown> => {
      if (act === 'leaves') return leaves(name)
      if (act === 'heard') {
        const one = open.get(name)
        const said = (one?.heard.splice(0) ?? []).map(saidOf)
        return { said, ...(one?.why() === undefined ? {} : { ended: one.why() }) }
      }
      if ('connects' in act) return await comes(name, act.connects as WorkerHello, act.cantFetch)
      if ('granted' in act) {
        const { port, authority, certificate, serverName, workerId } = act.granted as WorkerGrant
        return void grants.set(name, { port, authority, certificate, serverName, workerId })
      }
      const { homeId, port, authority, token, ...said } = JSON.parse(
        Buffer.from(act.joins.slice('althar-worker1.'.length), 'base64url').toString('utf8'),
      ) as Code
      const answered = await enrolls({ homeId, port, authority, token }, workerKeyOf(name), act.named)
      if (answered.status === 200) {
        const grant = answered.says as Omit<WorkerGrant, 'workspaceId'>
        grants.set(name, grant)
      }
      return { code: { homeId, keys: Object.keys(said).toSorted() }, answered }
    },
    close: () => {
      for (const one of open.values()) one.leave()
      open.clear()
    },
  }
}
