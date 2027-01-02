import { spawn } from 'node:child_process'
import type { Duplex } from 'node:stream'

import { Api, clientProtocol, type PortLike } from '@althar/contracts'
import type { Client, Who } from '@althar/contracts/conformance'
import { TEST_CONTROL, type TestAnswer, type TestAsk, type TestStart } from '@althar/contracts/testing'
import { FAKE_SCRIPT } from '@althar/provider-adapters/testing'
import { Deferred, Effect, Exit, Layer, type Scope } from 'effect'
import { RpcClient } from 'effect/rpc'

import { channelsOver } from '../../../../apps/desktop/src/runtime/parent/channels'
import type { Home } from './home'
import { FAKE_AGENT, PACKAGES, type Program } from './programs'
import { turnsUnderWay } from './turnsUnderWay'

/*
 * A runtime started as the native app starts it (apps/native/crates/shell/src/runtime/launch.rs): a process whose fd 3
 * is its end of a socket pair, told `ALTHAR_PARENT=pipe`, its control messages and every client's connection framed on
 * that one pipe (apps/desktop/src/runtime/parent/channels.ts, the same framing from either end). Beyond what the app
 * asks, the harness holds its clock and its ids and asks it to settle (`@althar/contracts/testing`, control.ts).
 */

export interface ProcessRuntime {
  /**
   * A client of the API, as `who` has it, the person's window by default, until the scope closes; `heard`, each message
   * the runtime sends it as the wire carries it, before the contract reads it.
   */
  readonly connect: (who?: Who, heard?: (message: unknown) => void) => Effect.Effect<Client, never, Scope.Scope>
  /** Asks what only a harness may, and gives its `value`. */
  readonly ask: (asked: TestAsk) => Effect.Effect<string | null, Error>
  /**
   * Over once nothing it started is under way: what its background registry knows (`settle`), and the turns its agents are
   * in, which the registry doesn't (turnsUnderWay.ts).
   */
  readonly settled: Effect.Effect<void, Error>
  /** The same, but for turns that go on: over once as many agents wait for words in theirs (`steered`). */
  readonly under: Effect.Effect<void, Error>
  /** Tells it whether the computer is online, as the app does. */
  readonly online: (online: boolean) => Effect.Effect<void>
  /** Tells it whether the person's Althar account is on, as the app does. */
  readonly accounts: (on: boolean) => Effect.Effect<void>
  /** Tells it whether the person lets the command line in, as the app does. */
  readonly commandLine: (on: boolean) => Effect.Effect<void>
  /** What it answers the app's main process itself, which no window asks (`AppAsk`). */
  readonly app: (asked: AppAsk) => Effect.Effect<unknown, Error>
  /** What it told the app of itself since this was last asked: usage data, and what came to be over. */
  readonly told: Effect.Effect<ReadonlyArray<unknown>>
  /** What its agents asked of the app since this was last asked, and what they called off or were over with, in order. */
  readonly asked: Effect.Effect<ReadonlyArray<unknown>>
  /** Where its clock stands. */
  readonly now: () => string
  /** Shuts it down as the app does on Quit, and is over once it has exited, its store closed. */
  readonly stop: Effect.Effect<void, Error>
  /** Ends it as a crash does, nothing of it told, and is over once it has gone. */
  readonly crash: Effect.Effect<void>
}

export interface Starting {
  readonly program: Program
  readonly home: Home
  readonly start: TestStart
  /** The socket its agents take their script from (scriptServer.ts); they play from their markers without one. */
  readonly script?: string
  /** How many of its agents wait for words in a turn now. */
  readonly waiting?: () => number
  /** What the app does of what an agent asks of it next: none is never answered. */
  readonly does?: (asked: AgentAsk['type']) => AppDoes | undefined
  /** Where phones reach it once they are let in (devices.ts). */
  readonly phones?: { readonly host: string; readonly port: number }
  /** The root its phones' attestations end in, its DER (approvals.ts). */
  readonly attestationRoot?: Uint8Array
  /** Where Althar Cloud is, faked (cloud.ts); nowhere unless said. */
  readonly cloud?: string
  /** How the computer it is on is pressed; not at all unless said. */
  readonly pressure?: 'memory' | 'cpu'
  /** Its agents are the real ones it finds, against the fake code host; else the fake one. */
  readonly realAgents?: true
}

/** How long a runtime has to stop, of the computer's time. */
const STOPS_WITHIN = '30 seconds'

/** What the app's main process asks a runtime for itself: before it quits, for a report, or for what it keeps beside a task. */
export type AppAsk =
  | { readonly type: 'work' | 'names' | 'own-servers' | 'own-skills' }
  | { readonly type: 'facts'; readonly threadId: string | null }
  | { readonly type: 'settled-among'; readonly owners: ReadonlyArray<string> }

/** Its answer. */
interface AppAnswer {
  readonly type: AppAsk['type']
  readonly requestId: string
  readonly value?: unknown
  readonly error?: string
}

/** What an agent asks of the app, which has the pages and this computer's apps. */
type AgentAsk =
  | { readonly type: 'screenshot'; readonly requestId: string; readonly shot: unknown }
  | { readonly type: 'page'; readonly requestId: string; readonly owner: unknown; readonly call: unknown }
  | { readonly type: 'computer'; readonly id: string; readonly owner: unknown; readonly call: unknown }

/** What nobody waits for any more, and a turn that is over with the computer. */
type AgentOver =
  | { readonly type: 'page-cancel'; readonly requestId: string }
  | { readonly type: 'computer-cancel'; readonly id: string }
  | { readonly type: 'computer-turn-ended'; readonly owner: unknown }

/** What the app does of what an agent asks of it: what comes of it, or why nothing does. */
export type AppDoes = { readonly asked: AgentAsk['type'] } & ({ readonly value: unknown } | { readonly error: string })

const ANSWERED = { screenshot: 'screenshot-taken', page: 'page-done', computer: 'computer-done' } as const

/** What it tells the app unasked. */
type Told =
  | { readonly type: 'usage'; readonly usage: unknown; readonly usageAt: number }
  | { readonly type: 'settled'; readonly owners: ReadonlyArray<string> }
  /** What failed and was kept to the part that did, or ended it: where, and whose agent's. */
  | { readonly type: 'crash'; readonly crash: { readonly how: string; readonly where?: string; readonly agent?: string } }

/**
 * What it told, in order, but for the agents it found signed in, last and by their names: it looks at them all at once,
 * beside what it tells, so which it hears of first is a matter of time. What failed is after those, each place once, as a loop
 * meets it again as often as it goes round, and without what it says, which is each runtime's own error.
 */
const inOrder = (told: ReadonlyArray<Told>): ReadonlyArray<Told> => {
  const signedIn = (one: Told) => one.type === 'usage' && (one.usage as { readonly name: string }).name === 'agent_signed_in'
  const agents = told.filter(signedIn).map((one) => ({ one, said: JSON.stringify(one) }))
  const failed = told.flatMap((one): ReadonlyArray<Told> => {
    if (one.type !== 'crash') return []
    const { how, where, agent } = one.crash
    return [{ type: 'crash', crash: { how, ...(where === undefined ? {} : { where }), ...(agent === undefined ? {} : { agent }) } }]
  })
  const places = [...new Map(failed.map((one) => [JSON.stringify(one), one])).entries()]
  return [
    ...told.filter((one) => !signedIn(one) && one.type !== 'crash'),
    ...agents.sort((a, b) => (a.said < b.said ? -1 : a.said > b.said ? 1 : 0)).map(({ one }) => one),
    ...places.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([, one]) => one),
  ]
}

/** The last of what the process wrote, for a failure to say. */
const tail = () => {
  let kept = ''
  return { add: (chunk: Buffer) => void (kept = (kept + chunk.toString()).slice(-4_000)), said: () => kept.trim() }
}

/** The runtime closed one of the connections. */
interface Closed {
  readonly type: 'close-window'
  readonly c: number
}

/** A port that tells `heard` each message that comes before it is handed on. */
export const overheard = (port: PortLike, heard: (message: unknown) => void): PortLike => ({
  ...port,
  listen: (handler) =>
    port.listen((message) => {
      heard(message)
      handler(message)
    }),
})

/** Starts a runtime and waits until it is ready; the scope closing stops it, by force where it hasn't been asked. */
export const processRuntime = ({
  program,
  home,
  start,
  script,
  waiting = () => 0,
  does = () => undefined,
  phones,
  attestationRoot,
  cloud = 'http://127.0.0.1:9',
  pressure,
  realAgents,
}: Starting): Effect.Effect<ProcessRuntime, Error, Scope.Scope> =>
  Effect.gen(function* () {
    const output = tail()
    const child = yield* Effect.acquireRelease(
      Effect.sync(() =>
        spawn(program.command, program.args, {
          stdio: ['ignore', 'pipe', 'pipe', 'pipe'],
          env: {
            ...home.env,
            ALTHAR_PARENT: 'pipe',
            ALTHAR_GIVE_BACK: '{}',
            ALTHAR_NODE: process.execPath,
            ALTHAR_PACKAGES: PACKAGES,
            ALTHAR_APP_VERSION: '0.0.0-test',
            ALTHAR_LOCALE_IN_USE: 'en',
            ALTHAR_ACCOUNTS: '0',
            // Never Althar's own cloud, whatever is turned on: nothing answers where none is faked.
            ALTHAR_CLOUD_ORIGIN: cloud,
            ALTHAR_DEVELOPMENT: '1',
            ALTHAR_REFUSE_FORBIDDEN_MOVES: '1',
            ...(realAgents === true ? { ALTHAR_FAKE_CONNECTORS: 'github' } : { ALTHAR_FAKE_AGENTS: '1', ALTHAR_FAKE_AGENT: FAKE_AGENT }),
            ...(script === undefined ? {} : { [FAKE_SCRIPT]: script }),
            ...(pressure === undefined ? {} : { ALTHAR_FAKE_PRESSURE: pressure }),
            ...(phones === undefined ? {} : { ALTHAR_PHONE_HOST: phones.host, ALTHAR_PHONE_PORT: String(phones.port) }),
            ...(attestationRoot === undefined ? {} : { ALTHAR_FAKE_ATTESTATION_ROOT: Buffer.from(attestationRoot).toString('base64') }),
            [TEST_CONTROL]: JSON.stringify(start),
          },
        }),
      ),
      (running) => Effect.sync(() => void (running.exitCode === null && running.signalCode === null && running.kill('SIGKILL'))),
    )
    child.stdout?.on('data', output.add)
    child.stderr?.on('data', output.add)
    const exited = Deferred.makeUnsafe<number | string>()
    child.once('error', (error) => Deferred.doneUnsafe(exited, Exit.succeed(error.message)))
    child.once('exit', (code, signal) => Deferred.doneUnsafe(exited, Exit.succeed(code ?? signal ?? 'gone')))
    /** What waits on the runtime, failing once it is gone, with the last it said. */
    const orGone = <A>(waiting: Effect.Effect<A, Error>) =>
      Effect.raceFirst(
        waiting,
        Effect.flatMap(Deferred.await(exited), (how) => Effect.fail(new Error(`${program.name} exited (${how})\n${output.said()}`))),
      )

    const pipe = child.stdio[3] as Duplex
    const channels = channelsOver({ readable: pipe, writable: pipe })
    const ready = Deferred.makeUnsafe<void, Error>()
    const asks = new Map<string, Deferred.Deferred<string | null, Error>>()
    const appAsks = new Map<string, Deferred.Deferred<unknown, Error>>()
    let told: ReadonlyArray<Told> = []
    let askedOfApp: ReadonlyArray<unknown> = []
    /** Each ask by its place among them, as its id is any. */
    const placed = new Map<string, number>()
    const hearsAgent = (said: AgentAsk | AgentOver) => {
      const id = 'requestId' in said ? said.requestId : 'id' in said ? said.id : undefined
      if (id !== undefined && !placed.has(id)) placed.set(id, placed.size)
      const { requestId: _request, id: _id, ...what } = { requestId: undefined, id: undefined, ...said }
      askedOfApp = [...askedOfApp, id === undefined ? what : { ...what, ask: placed.get(id) }]
      if (said.type !== 'screenshot' && said.type !== 'page' && said.type !== 'computer') return
      const done = does(said.type)
      if (done === undefined) return
      const { asked: _asked, ...answer } = done
      channels.control.post({ type: ANSWERED[said.type], requestId: id, ...answer })
    }
    channels.control.listen((message) => {
      const said = message as
        | { readonly type: 'runtime-ready' | 'store-failed' | 'profile-in-use' }
        | Closed
        | TestAnswer
        | AppAnswer
        | Told
        | AgentAsk
        | AgentOver
      if (said.type === 'runtime-ready') Deferred.doneUnsafe(ready, Exit.void)
      else if (said.type === 'store-failed' || said.type === 'profile-in-use')
        Deferred.doneUnsafe(ready, Exit.fail(new Error(`${program.name} can't serve the profile: ${JSON.stringify(said)}`)))
      else if (said.type === 'close-window') channels.shut(said.c)
      else if (said.type === 'tested') {
        const asked = asks.get(said.requestId)
        asks.delete(said.requestId)
        if (asked !== undefined) Deferred.doneUnsafe(asked, 'error' in said ? Exit.fail(new Error(said.error)) : Exit.succeed(said.value))
      } else if (said.type === 'usage' || said.type === 'settled' || said.type === 'crash') told = [...told, said]
      else if (
        said.type === 'screenshot' ||
        said.type === 'page' ||
        said.type === 'page-cancel' ||
        said.type === 'computer' ||
        said.type === 'computer-cancel' ||
        said.type === 'computer-turn-ended'
      )
        hearsAgent(said)
      else if ('requestId' in said) {
        const asked = appAsks.get(said.requestId)
        appAsks.delete(said.requestId)
        if (asked !== undefined)
          Deferred.doneUnsafe(asked, said.error === undefined ? Exit.succeed(said.value) : Exit.fail(new Error(said.error)))
      }
    })

    let numbered = 0
    const connect: ProcessRuntime['connect'] = (who = 'person', heard) =>
      Effect.gen(function* () {
        const c = ++numbered
        const port = yield* Effect.acquireRelease(
          Effect.sync(() => channels.open(c)!),
          (opened) => Effect.sync(() => opened.close()),
        )
        channels.control.post({ type: 'open-window', c, role: 'window', ...(who === 'person' ? {} : { as: who }) })
        const protocol = yield* Layer.build(clientProtocol(heard === undefined ? port : overheard(port, heard)))
        return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
      })

    let asked = 0
    let now = Date.parse(start.clock)
    const ask: ProcessRuntime['ask'] = (what) =>
      Effect.suspend(() => {
        if (what.do === 'advance') now += what.ms
        const requestId = String(++asked)
        const answered = Deferred.makeUnsafe<string | null, Error>()
        asks.set(requestId, answered)
        channels.control.post({ type: 'test', requestId, ...what })
        return orGone(Deferred.await(answered))
      })

    const app: ProcessRuntime['app'] = (what) =>
      Effect.suspend(() => {
        const requestId = `app ${++asked}`
        const answered = Deferred.makeUnsafe<unknown, Error>()
        appAsks.set(requestId, answered)
        channels.control.post({ ...what, requestId })
        return orGone(Deferred.await(answered))
      })

    yield* orGone(Deferred.await(ready))
    // The first screen drawn, as the app says once its window has it: what waits for that starts now, and settles.
    channels.control.post({ type: 'first-screen' })
    const settling = (goOn: () => number): ProcessRuntime['settled'] =>
      Effect.gen(function* () {
        for (;;) {
          // The registry on both sides of a look that finds no turn: what the end of the last one set going is its work.
          yield* ask({ do: 'settle' })
          if (turnsUnderWay(home.profile, now) > goOn()) yield* Effect.sleep('10 millis')
          else {
            yield* ask({ do: 'settle' })
            if (turnsUnderWay(home.profile, now) <= goOn()) return
          }
        }
      })
    const settled = settling(() => 0)
    const under = settling(waiting)
    // An agent the launch itself carries on may be waiting for words by now.
    yield* under
    return {
      connect,
      ask,
      app,
      told: Effect.sync(() => {
        const all = inOrder(told)
        told = []
        return all
      }),
      asked: Effect.sync(() => {
        const all = askedOfApp
        askedOfApp = []
        return all
      }),
      settled,
      under,
      online: (online) => Effect.sync(() => channels.control.post({ type: 'online', online })),
      accounts: (on) => Effect.sync(() => channels.control.post({ type: 'accounts', on })),
      commandLine: (on) => Effect.sync(() => channels.control.post({ type: 'command-line', on })),
      now: () => new Date(now).toISOString(),
      crash: Effect.suspend(() => {
        child.kill('SIGKILL')
        return Effect.asVoid(Deferred.await(exited))
      }),
      stop: Effect.suspend(() => {
        channels.control.post({ type: 'shutdown' })
        return Deferred.await(exited).pipe(
          Effect.timeoutOrElse({ duration: STOPS_WITHIN, orElse: () => Effect.succeed('still running') }),
          Effect.flatMap((how) =>
            how === 0 ? Effect.void : Effect.fail(new Error(`${program.name} stopped badly (${how})\n${output.said()}`)),
          ),
        )
      }),
    }
  })
