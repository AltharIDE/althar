import { spawn } from 'node:child_process'
import type { Duplex } from 'node:stream'

import { Api, clientProtocol } from '@althar/contracts'
import type { Client, Who } from '@althar/contracts/conformance'
import { TEST_CONTROL, type TestAnswer, type TestAsk, type TestStart } from '@althar/contracts/testing'
import { FAKE_SCRIPT } from '@althar/provider-adapters/testing'
import { Deferred, Effect, Exit, Layer, type Scope } from 'effect'
import { RpcClient } from 'effect/rpc'

import { channelsOver } from '../../../../apps/desktop/src/runtime/parent/channels'
import type { Home } from './home'
import { FAKE_AGENT, type Program } from './programs'

/*
 * A runtime started as the native app starts it (apps/native/crates/shell/src/runtime/launch.rs): a process whose fd 3
 * is its end of a socket pair, told `ALTHAR_PARENT=pipe`, its control messages and every client's connection framed on
 * that one pipe (apps/desktop/src/runtime/parent/channels.ts, the same framing from either end). Beyond what the app
 * asks, the harness holds its clock and its ids and asks it to settle (`@althar/contracts/testing`, control.ts).
 */

export interface ProcessRuntime {
  /** A client of the API, as `who` has it, the person's window by default, until the scope closes. */
  readonly connect: (who?: Who) => Effect.Effect<Client, never, Scope.Scope>
  /** Asks what only a harness may, and gives its `value`. */
  readonly ask: (asked: TestAsk) => Effect.Effect<string | null, Error>
  /** Shuts it down as the app does on Quit, and is over once it has exited, its store closed. */
  readonly stop: Effect.Effect<void, Error>
}

export interface Starting {
  readonly program: Program
  readonly home: Home
  readonly start: TestStart
  /** The socket its agents take their script from (scriptServer.ts); they play from their markers without one. */
  readonly script?: string
}

/** The last of what the process wrote, for a failure to say. */
const tail = () => {
  let kept = ''
  return { add: (chunk: Buffer) => void (kept = (kept + chunk.toString()).slice(-4_000)), said: () => kept.trim() }
}

/** Starts a runtime and waits until it is ready; the scope closing stops it, by force where it hasn't been asked. */
export const processRuntime = ({ program, home, start, script }: Starting): Effect.Effect<ProcessRuntime, Error, Scope.Scope> =>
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
            ALTHAR_APP_VERSION: '0.0.0-test',
            ALTHAR_LOCALE_IN_USE: 'en',
            ALTHAR_ACCOUNTS: '0',
            ALTHAR_DEVELOPMENT: '1',
            ALTHAR_REFUSE_FORBIDDEN_MOVES: '1',
            ALTHAR_FAKE_AGENTS: '1',
            ALTHAR_FAKE_AGENT: FAKE_AGENT,
            ...(script === undefined ? {} : { [FAKE_SCRIPT]: script }),
            [TEST_CONTROL]: JSON.stringify(start),
          },
        }),
      ),
      (running) => Effect.sync(() => void (running.exitCode === null && running.signalCode === null && running.kill('SIGKILL'))),
    )
    child.stdout.on('data', output.add)
    child.stderr.on('data', output.add)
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
    channels.control.listen((message) => {
      const said = message as { readonly type?: string; readonly c?: number } & Partial<TestAnswer>
      if (said.type === 'runtime-ready') Deferred.doneUnsafe(ready, Exit.void)
      else if (said.type === 'store-failed' || said.type === 'profile-in-use')
        Deferred.doneUnsafe(ready, Exit.fail(new Error(`${program.name} can't serve the profile: ${JSON.stringify(said)}`)))
      else if (said.type === 'close-window' && said.c !== undefined) channels.shut(said.c)
      else if (said.type === 'tested' && said.requestId !== undefined) {
        const asked = asks.get(said.requestId)
        asks.delete(said.requestId)
        if (asked !== undefined)
          Deferred.doneUnsafe(asked, 'error' in said ? Exit.fail(new Error(said.error)) : Exit.succeed(said.value ?? null))
      }
    })

    let numbered = 0
    const connect: ProcessRuntime['connect'] = (who = 'person') =>
      Effect.gen(function* () {
        const c = ++numbered
        const port = yield* Effect.acquireRelease(
          Effect.sync(() => channels.open(c)!),
          (opened) => Effect.sync(() => opened.close()),
        )
        channels.control.post({ type: 'open-window', c, role: 'window', ...(who === 'person' ? {} : { as: who }) })
        const protocol = yield* Layer.build(clientProtocol(port))
        return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
      })

    let asked = 0
    const ask: ProcessRuntime['ask'] = (what) =>
      Effect.suspend(() => {
        const requestId = String(++asked)
        const answered = Deferred.makeUnsafe<string | null, Error>()
        asks.set(requestId, answered)
        channels.control.post({ type: 'test', requestId, ...what })
        return orGone(Deferred.await(answered))
      })

    yield* orGone(Deferred.await(ready))
    // The first screen drawn, as the app says once its window has it: what waits for that starts now, and settles.
    channels.control.post({ type: 'first-screen' })
    yield* ask({ do: 'settle' })
    return {
      connect,
      ask,
      stop: Effect.suspend(() => {
        channels.control.post({ type: 'shutdown' })
        return Effect.flatMap(Deferred.await(exited), (how) =>
          how === 0 ? Effect.void : Effect.fail(new Error(`${program.name} stopped badly (${how})\n${output.said()}`)),
        )
      }),
    }
  })
