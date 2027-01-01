import { execFileSync, spawn } from 'node:child_process'
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { backup, DatabaseSync } from 'node:sqlite'
import { hostname } from 'node:os'
import { MessageChannel } from 'node:worker_threads'
import type { Duplex } from 'node:stream'
import { isDeepStrictEqual } from 'node:util'

import { Api, clientProtocol, emitterPort, type PortLike } from '@althar/contracts'
import { assert } from '@effect/vitest'
import { Cause, Duration, Effect, Exit, Layer, Stream } from 'effect'
import { RpcClient } from 'effect/rpc'

import { channelsOver } from '../../desktop/src/runtime/parent/channels'
import { connection, services } from '../../../packages/runtime/src/api/api'
import { Secrets } from '../../../packages/runtime/src/connections/secrets'
import { fakeAgents, fakeConnectors, ROOMY, settle } from '../../../packages/runtime/tests/support/support'
import { folder } from './folders'

/*
 * The two runtimes over one store, and their answers compared: the TypeScript's in process, over a message channel as a
 * window's, and the Rust's as the program the app starts, over its pipe on fd 3 as the app speaks it, each asked through
 * the contract's own client. The harness that holds the whole runtime (docs/plans/native/runtime.md, 4) takes this
 * file's place when it is here: what a test uses is `both`, `same` and `answer` alone.
 */

const APP_VERSION = '0.0.0-test'
const root = join(import.meta.dirname, '../../..')

export const clientOver = (port: PortLike) =>
  Effect.flatMap(Layer.build(clientProtocol(port)), (protocol) => RpcClient.make(Api).pipe(Effect.provideContext(protocol)))

export type Client = Effect.Success<ReturnType<typeof clientOver>>

/** Where a seeded store's artifacts are kept: beside it, as a profile has them. */
export const artifactsOf = (database: string) => join(dirname(database), 'artifacts')

/**
 * What the TypeScript looks at every so often, put off for longer than any comparison takes on a slow machine: what it wrote
 * meanwhile, as an automation's run or a finished task's folder swept, the Rust's own copy wouldn't have.
 */
export const HELD = {
  listenEvery: Duration.hours(1),
  externalWaitEvery: Duration.hours(1),
  mergeLineEvery: Duration.hours(1),
  foldersFirst: Duration.hours(1),
  leftFirst: Duration.hours(1),
  automations: { tick: Duration.hours(1), settle: Duration.hours(1), listen: Duration.hours(1) },
  idle: { compaction: Duration.hours(1), coordinator: Duration.hours(1) },
}

/** The TypeScript runtime over a store, settled, with a window's client of it, until the scope closes, and what waits for it to settle. */
const opened = (database: string, worktreeRoot: string) =>
  Effect.gen(function* () {
    const context = yield* Layer.build(
      services({
        database,
        worktreeRoot,
        appVersion: APP_VERSION,
        deviceName: 'Test Mac',
        // The person's own, with its place for chats with no project, named as the Rust names the computer it runs on.
        ownComputer: { name: hostname() },
        agents: fakeAgents({}),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: folder('accounts'),
        artifactsRoot: artifactsOf(database),
        agentsRoot: folder('agents'),
        busy: { machine: ROOMY, pressure: false },
        checksAppear: Duration.zero,
        ...HELD,
      }),
    )
    yield* settle().pipe(Effect.provideContext(context))
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    yield* Effect.forkScoped(
      Layer.launch(
        connection(
          emitterPort(channel.port1, (data) => data),
          { kind: 'window' },
        ),
      ).pipe(Effect.provideContext(context)),
    )
    const client = yield* clientOver(emitterPort(channel.port2, (data) => data))
    return { client, settled: settle().pipe(Effect.provideContext(context)) }
  })

/** The TypeScript runtime over a store, settled, and a window's client of it, until the scope closes. */
export const typescript = (database: string, worktreeRoot: string) => Effect.map(opened(database, worktreeRoot), ({ client }) => client)

/** A program of the Rust's, `name`, built now by cargo from what `of` says of it. */
export const cargoBuilt = (name: string, ...of: ReadonlyArray<string>) => {
  const said = execFileSync('cargo', ['build', '--locked', '--quiet', ...of, '--message-format=json'], {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  })
  let built: string | undefined
  for (const line of said.split('\n')) {
    if (!line.startsWith('{')) continue
    const message = JSON.parse(line) as { reason?: string; target?: { name?: string }; executable?: string | null }
    if (message.reason === 'compiler-artifact' && message.target?.name === name && typeof message.executable === 'string')
      built = message.executable
  }
  if (built === undefined) throw new Error(`cargo built no \`${name}\`.`)
  return built
}

/** The Rust runtime's program: the one ALTHAR_RUNTIME names, else built now. */
export const program = (() => {
  let built: string | undefined
  return () => (built ??= process.env.ALTHAR_RUNTIME ?? cargoBuilt('althar-runtime', '-p', 'althar-runtime'))
})()

/** The program started on a profile as the app starts it: what it says on the control channel, and windows opened to it. */
export const started = (
  profile: string,
  worktreeRoot: string,
  more: Readonly<Record<string, string>> = {},
  [command, ...args]: readonly [string, ...ReadonlyArray<string>] = [program()],
) => {
  const child = spawn(command, args, {
    // On Windows the runtime reads its pipe as the app opens it, for overlapped work; elsewhere this is a pipe as any.
    stdio: ['ignore', 'pipe', 'pipe', 'overlapped'],
    env: {
      PATH: process.env.PATH,
      HOME: process.env.HOME,
      // The day a thing was done is the computer's own, where it is named.
      ...(process.env.TZ === undefined ? {} : { TZ: process.env.TZ }),
      ALTHAR_PARENT: 'pipe',
      ALTHAR_PROFILE: profile,
      ALTHAR_WORKTREES: worktreeRoot,
      ALTHAR_APP_VERSION: APP_VERSION,
      ...more,
    },
  })
  let log = ''
  child.stdout?.on('data', (data: Buffer) => (log += data.toString()))
  child.stderr?.on('data', (data: Buffer) => (log += data.toString()))
  const pipe = child.stdio[3] as Duplex
  const channels = channelsOver({ readable: pipe, writable: pipe })
  const said: Array<{ readonly type: string; readonly [key: string]: unknown }> = []
  const waiting = new Set<() => void>()
  const heard = () => [...waiting].forEach((look) => look())
  channels.control.listen((message) => {
    const one = message as (typeof said)[number]
    // A secret is sealed as it is, where the app's keychain would seal it.
    if (one.type === 'seal' || one.type === 'open')
      return channels.control.post({ type: 'sealed', requestId: one.requestId, value: one.value })
    said.push(one)
    heard()
  })
  const exited = new Promise<number | null>((resolve) =>
    child.once('exit', (code) => {
      resolve(code)
      setImmediate(heard)
    }),
  )
  let connections = 0
  return {
    pid: child.pid ?? 0,
    said,
    log: () => log,
    exited,
    pipe,
    post: (message: unknown) => channels.control.post(message),
    /** The first message of a type it says, or said already. */
    message: (type: string) =>
      new Promise<(typeof said)[number]>((resolve, reject) => {
        const look = () => {
          const found = said.find((message) => message.type === type)
          if (found === undefined && child.exitCode === null) return
          waiting.delete(look)
          if (found !== undefined) resolve(found)
          else reject(new Error(`The runtime ended with no ${type}: ${log}`))
        }
        waiting.add(look)
        look()
      }),
    /** A window's connection, as the app opens one. */
    open: (role: 'window' | 'internal' = 'window') => {
      connections += 1
      channels.control.post({ type: 'open-window', c: connections, role })
      const port = channels.open(connections)
      if (port === undefined) throw new Error('The pipe is closed.')
      return port
    },
  }
}

export type Started = ReturnType<typeof started>

/** The Rust runtime over a profile, ready and past its first screen, and a window's client of it, until the scope closes. */
export const rust = (profile: string, worktreeRoot: string) =>
  Effect.gen(function* () {
    const runtime = yield* Effect.acquireRelease(
      Effect.sync(() => started(profile, worktreeRoot)),
      (one) =>
        Effect.promise(async () => {
          one.post({ type: 'shutdown' })
          assert.strictEqual(await one.exited, 0, one.log())
        }),
    )
    yield* Effect.promise(() => runtime.message('runtime-ready'))
    runtime.post({ type: 'first-screen' })
    return { runtime, client: yield* clientOver(runtime.open()) }
  })

/** A store to be read by both: its file, and where its tasks' folders go. */
export interface Seeded {
  readonly database: string
  readonly worktreeRoot: string
}

/**
 * The token of each connection the store has, kept where the Rust's keeps it: it asks a connection's real service, where the
 * TypeScript here asks a fake that takes any, and finding no token it would say the connection needs signing in again.
 */
const signedIn = (profile: string) => {
  const store = new DatabaseSync(join(profile, 'althar.sqlite'), { readOnly: true })
  const kept = store.prepare('SELECT credential_ref AS name FROM connections').all() as Array<{ name: string }>
  store.close()
  mkdirSync(join(profile, 'secrets'), { recursive: true })
  for (const { name } of kept)
    writeFileSync(join(profile, 'secrets', name), JSON.stringify({ kind: 'token', token: 't', user: null, key: null }), { mode: 0o600 })
}

/**
 * Finished tasks' folders are kept: the two share them, and each clears those due two minutes in, so one read a while in
 * would find a folder there and the other the same one gone.
 */
const foldersStay = (database: string) => {
  const store = new DatabaseSync(database)
  store.exec('PRAGMA busy_timeout = 5000')
  store
    .prepare(
      `INSERT INTO settings (key, value, updated_at) VALUES ('folder_wait', 'never', ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value`,
    )
    .run(new Date().toISOString())
  store.close()
}

/**
 * Both runtimes over the store as the TypeScript leaves it: opened there first, which migrates it, says who the
 * workspace is, puts right what an earlier launch left and looks at each card its boards show, then copied page by page to
 * a profile of the Rust's own, with every card as written what it comes to now, so neither has one to say again. The two
 * then stand on the same rows, in the same places, but for what `behind` does to the Rust's.
 */
export const both = (seeded: Seeded, behind: (database: string) => void = () => {}) =>
  Effect.gen(function* () {
    const { client: ts, settled } = yield* opened(seeded.database, seeded.worktreeRoot)
    for (const { id: projectId } of (yield* ts.ListProjects()).projects) yield* ts.GetBoard({ projectId, cached: true })
    yield* settled
    yield* Effect.sync(() => foldersStay(seeded.database))
    const profile = folder('profile')
    yield* Effect.promise(async () => {
      const from = new DatabaseSync(seeded.database, { readOnly: true })
      await backup(from, join(profile, 'althar.sqlite'))
      from.close()
      const artifacts = artifactsOf(seeded.database)
      if (existsSync(artifacts)) cpSync(artifacts, artifactsOf(join(profile, 'althar.sqlite')), { recursive: true })
      signedIn(profile)
      behind(join(profile, 'althar.sqlite'))
    })
    const { runtime, client } = yield* rust(profile, seeded.worktreeRoot)
    return { ts, rs: client, runtime, profile, database: seeded.database, compared: new Map<string, number>() }
  })

export type Both = Effect.Success<ReturnType<typeof both>>

/** What one answer came to: what it gave, or how it was refused, as a client reads it. */
export const answer = <A, E>(asked: Effect.Effect<A, E>): Effect.Effect<unknown> =>
  Effect.map(Effect.exit(asked), (exit) => {
    if (Exit.isSuccess(exit)) return { answered: plain(exit.value) }
    const failure = Cause.squash(exit.cause)
    return { refused: plain(failure instanceof Error ? { ...failure, message: failure.message, name: failure.name } : failure) }
  })

/** The answer as its JSON has it: what is left out and what is undefined are the same on the wire. */
const plain = (value: unknown): unknown => (value === undefined ? null : JSON.parse(JSON.stringify(value)))

/**
 * The keys the contract may leave out or send as null, as its schema has them: not required, and null twice, as itself
 * and as what is left out. The Rust's generated types can't hold such a null apart from the key left out (`Option` is
 * both), so it leaves the key out, which every client reads the same way: the wire's generator is where that would be
 * put right. No other null may go.
 */
const NULL_LEFT_OUT = (() => {
  const found = new Set<string>()
  const look = (shape: unknown): void => {
    if (typeof shape !== 'object' || shape === null) return
    const { properties, required = [] } = shape as {
      properties?: Record<string, { anyOf?: Array<{ type?: string }> }>
      required?: string[]
    }
    for (const [key, one] of Object.entries(properties ?? {}))
      if (!required.includes(key) && (one.anyOf ?? []).filter(({ type }) => type === 'null').length > 1) found.add(key)
    Object.values(shape).forEach(look)
  }
  look(JSON.parse(readFileSync(join(root, 'packages/contracts/api.schema.json'), 'utf8')))
  return found
})()

/** An answer without the nulls the other leaves out, where the wire can't say them. */
export const but = (value: unknown, other: unknown): unknown => {
  if (Array.isArray(value)) return value.map((one, at) => but(one, Array.isArray(other) ? other[at] : undefined))
  if (typeof value !== 'object' || value === null) return value
  const its = (typeof other === 'object' && other !== null ? other : {}) as Record<string, unknown>
  return Object.fromEntries(
    Object.entries(value).flatMap(([key, one]) =>
      one === null && NULL_LEFT_OUT.has(key) && !(key in its) ? [] : [[key, but(one, its[key])]],
    ),
  )
}

/** The same call of both runtimes, and that they answer the same, but for what `except` puts aside as known to differ. */
export const same = <A, E>(
  runtimes: Both,
  call: string,
  ask: (client: Client) => Effect.Effect<A, E>,
  except: (answer: unknown) => unknown = (all) => all,
) =>
  Effect.gen(function* () {
    const ts = yield* answer(ask(runtimes.ts))
    const first = yield* answer(ask(runtimes.rs))
    // A stream that had said nothing yet, on a busy computer, is listened to again: it says the same from its start.
    const rs = isDeepStrictEqual(first, { answered: [] }) && !isDeepStrictEqual(ts, first) ? yield* answer(ask(runtimes.rs)) : first
    yield* Effect.try({
      try: () => assert.deepStrictEqual(except(rs), but(except(ts), except(rs)), call),
      // With what the Rust last logged, which nothing else shows: as git not answering it, read as nothing there.
      catch: (error) => {
        console.error(`The Rust runtime's log ends so:\n${runtimes.runtime.log().slice(-6_000)}`)
        return error
      },
    }).pipe(Effect.orDie)
    // Two refusals alike are said as that: a call asked wrongly is refused by both, and shows nothing of what it reads.
    const said = 'refused' in (ts as object) ? `${call} (refused)` : call
    runtimes.compared.set(said, (runtimes.compared.get(said) ?? 0) + 1)
    return ts as { readonly answered?: A; readonly refused?: { readonly message: string } }
  })

/** A profile's folder holding a copy of a store and nothing else, for a start of its own. */
export const profileOf = (database: string) => {
  const profile = folder('profile')
  mkdirSync(profile, { recursive: true })
  if (existsSync(database)) copyFileSync(database, join(profile, 'althar.sqlite'))
  return profile
}

/** What a stream says in its first moments, each message in the order it came: one that says nothing is none. */
export const early = <A, E>(stream: Stream.Stream<A, E>) => {
  const said: Array<A> = []
  return Effect.as(
    Effect.timeoutOrElse(
      Stream.runForEach(stream, (message) => Effect.sync(() => void said.push(message))),
      { duration: Duration.millis(1_500), orElse: () => Effect.void },
    ),
    said,
  )
}
