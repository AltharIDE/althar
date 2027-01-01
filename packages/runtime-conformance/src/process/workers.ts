import { createECDH, createHash, createPrivateKey, createPublicKey } from 'node:crypto'
import { request as asked } from 'node:https'
import { connect } from 'node:net'
import { setTimeout } from 'node:timers/promises'

import type { WorkerGrant } from '@althar/contracts'
import { connectWorker, type HomeSaid, type WorkerHello, type WorkerSays, type WorkerTarget } from '@althar/worker-protocol/testing'

import { workerFolders } from './workerFolders'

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
   * unless this is why not. One that works does what it is asked: it keeps tasks' folders, and runs what it is told to in them
   * (workerFolders.ts), its agents codex alone unless it says which, with the models each has there.
   */
  | {
      readonly connects: Told<WorkerHello>
      readonly cantFetch?: string
      readonly works?: true | Readonly<Record<string, ReadonlyArray<string>>>
    }
  /** What the workspace has said to it since it was last asked, but for its answers to its heartbeats. */
  | 'heard'
  /** Goes, its connection cut: what it runs goes on. */
  | 'leaves'
  /** Goes, and starts again: what it ran is gone, and its folders stay. */
  | 'restarts'
  /** The files its task folders hold. */
  | 'holds'
  /** Commits files in the one task folder open there, as the task's lead does: by their paths, and in what words. */
  | { readonly commits: Readonly<Record<string, string>>; readonly words: string }
  /** What git keeps of the one task folder open there can't be read (false), or can again. */
  | { readonly reads: boolean }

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

/** The agents a worker runs, each with the models it offers there: none said, it takes any. */
type Runs = Readonly<Record<string, ReadonlyArray<string>>>

/** What the hello of one that works says besides: a worker of now, which runs its agents, a command and a terminal in a task's folder. */
const worksWith = (runs: Runs) => {
  const agents = Object.keys(runs)
  const offered = Object.entries(runs).filter(([, models]) => models.length > 0)
  return {
    capabilities: agents.map((providerId) => ({
      projectId: '*',
      providerId,
      workspaceSetup: true,
      managedCommands: true,
      managedPreview: true,
      workspaceSets: true,
      helperAgents: true,
      skillFiles: true,
      helperSkillFiles: true,
      helperCheckouts: true,
      fileReads: true,
      workspaceIndex: true,
      fileWrites: true,
      manyCommands: true,
      terminals: true,
      folderFiles: true,
      folderRuns: true,
      refPuts: true,
      keptHelpers: true,
      fileParts: true,
    })),
    signedIn: agents,
    readiness: {
      sandboxStarts: true,
      tools: [{ name: 'git', version: '2.43.0' }],
      agents: agents.map((providerId) => ({ providerId, starts: true })),
      models: offered.map(([providerId, models]) => ({ providerId, models: models.map((id) => ({ id, name: id })) })),
    },
    // It keeps no history its workspace knows of: each send carries it whole.
    keepsTaskFolders: true,
    bringsHome: true,
    updatesOnRequest: false,
  } satisfies WorkerHello
}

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

/** The workers of a run, whose agents play the script at a socket. */
export const workersHere = (script: string) => {
  const grants = new Map<string, Omit<WorkerTarget, 'key'> & { readonly workerId: string }>()
  const open = new Map<string, { readonly leave: () => void; readonly heard: Array<HomeSaid>; readonly why: () => string | undefined }>()
  const folders = new Map<string, ReturnType<typeof workerFolders>>()
  let connections = 0
  const leaves = (name: string) => {
    open.get(name)?.leave()
    open.delete(name)
  }
  const comes = async (name: string, asked: WorkerHello, cantFetch: string | undefined, runs: Runs | undefined) => {
    const works = runs !== undefined
    const grant = grants.get(name)
    if (grant === undefined) throw new Error(`No worker is enrolled as ${name}`)
    leaves(name)
    const heard: Array<HomeSaid> = []
    let why: string | undefined
    const target = { ...grant, key: keyOf(name).key }
    const does = works ? (folders.get(name) ?? workerFolders(script)) : undefined
    if (does !== undefined) folders.set(name, does)
    connections += 1
    const ids = {
      workerId: grant.workerId,
      journalId: `wjn_${digits(name)}`,
      connectionId: `wcn_${digits(works ? `${name}, connected ${connections} times` : `${name}, connected`)}`,
    }
    const hello = { ...HELLO, ...(runs === undefined ? {} : worksWith(runs)), ...ids, ...asked }
    const { reportsSignIn } = hello
    const { signedIn, capacity }: WorkerHello = hello
    const streams: Array<{ readonly leave: () => void }> = []
    let waiting: { readonly say: (payload: WorkerSays) => void; sequence: number } | undefined
    let gone = false
    /** Its stream that waits for work: one that works opens the next as this takes some. */
    const waits = () => {
      if (gone) return
      const mine: { said?: ((said: HomeSaid) => void) | undefined } = {}
      const { say, leave, previews, tools } = connectWorker(
        target,
        (said) => {
          if (said.case !== 'heartbeat') heard.push(said)
          if (said.case === 'repositoryCheck')
            say({
              case: 'repositoryChecked',
              value: { checkId: said.value.checkId, fetches: cantFetch === undefined, problem: cantFetch ?? '' },
            })
          // What a command serves on this computer's loopback, reached through its worker.
          if (works && said.case === 'previewOpen') previews(said.value.tunnelId, () => connect(said.value.port, '127.0.0.1'))
          mine.said?.(said)
        },
        (ended) => {
          if (!works) why ??= ended
        },
      )
      const stream = { say, sequence: 0 }
      streams.push({ leave })
      // Beside what it does now: what it answers this one goes first.
      mine.said = does?.serves(say, tools, () => {
        if (waiting === stream) waiting = undefined
        void setTimeout(5).then(waits)
      })
      waiting = stream
      say({ case: 'hello', value: { ...hello, detachedRuns: does?.detached() ?? hello.detachedRuns ?? [] } })
    }
    waits()
    const beats = setInterval(
      () => {
        if (waiting === undefined) return
        const more = { ...(signedIn === undefined ? {} : { signedIn }), ...(capacity === undefined ? {} : { capacity }) }
        waiting.sequence += 1
        waiting.say({ case: 'heartbeat', value: { sequence: waiting.sequence, reportsSignIn, ...more } })
      },
      works ? 500 : BEATS,
    )
    open.set(name, {
      heard,
      why: () => why,
      leave: () => {
        gone = true
        clearInterval(beats)
        does?.away()
        for (const stream of streams) stream.leave()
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
      if (act === 'restarts') {
        leaves(name)
        return folders.get(name)?.restarts()
      }
      if (act === 'holds') return folders.get(name)?.holds() ?? []
      if (typeof act === 'object' && 'commits' in act) return folders.get(name)?.commits(act.commits, act.words)
      if (typeof act === 'object' && 'reads' in act) return folders.get(name)?.reads(act.reads)
      if (act === 'heard') {
        const one = open.get(name)
        const said = (one?.heard.splice(0) ?? []).map(saidOf)
        return { said, ...(one?.why() === undefined ? {} : { ended: one.why() }) }
      }
      if ('connects' in act)
        return await comes(name, act.connects as WorkerHello, act.cantFetch, act.works === true ? { codex: [] } : act.works)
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
      for (const one of folders.values()) one.close()
    },
  }
}
