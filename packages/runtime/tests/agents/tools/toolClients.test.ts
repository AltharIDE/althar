import { spawn, type ChildProcess } from 'node:child_process'
import { createInterface } from 'node:readline'

import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'
import { Effect } from 'effect'

import type { ToolRole } from '../../../src/agents/tools/toolServer'
import { recorder, type Passed } from '../../support/toolRecorder'
import { sessionOf, testServer } from '../../support/toolTestServer'

/*
 * Real clients of the tool server: the protocol's own in TypeScript, and its own in Rust, which an agent written in it
 * connects with, each against the TypeScript's server and the Rust's (apps/runtime/crates/tools). What each hears is held
 * to be one thing whichever server it is, and so is every byte that passed (tests/support/toolRecorder.ts), but for when
 * and in how many pieces.
 *
 * ALTHAR_RUST_TOOL_SERVER and ALTHAR_RUST_TOOL_CLIENT name the Rust's, built by `cargo build -p althar-tools --examples`;
 * the Rust workflow builds them and runs these. Without them they are skipped, and say so.
 */

const SERVER = process.env.ALTHAR_RUST_TOOL_SERVER
const CLIENT = process.env.ALTHAR_RUST_TOOL_CLIENT

/** What came of something asked: what was heard, or the client's own words for why nothing was. */
type Came = { readonly heard: unknown } | { readonly failed: string }

interface Granted {
  readonly url: string
  readonly authorization: string
}

/** A server, as a test uses either. */
interface Served {
  readonly port: number
  readonly grant: (role: ToolRole, thread: string) => Promise<Granted>
  readonly end: (granted: Granted) => Promise<void>
  /** Lets a call that waits go on. */
  readonly go: (name: string) => Promise<void>
  /** What the calls that wait have come to. */
  readonly log: () => Promise<ReadonlyArray<string>>
}

/** A client of one session, as a test uses either. */
interface Connected {
  /** `looks`: it asks first whether the server speaks the protocol's later way, where it can. */
  readonly connect: (granted: Granted, looks?: boolean) => Promise<Came>
  readonly list: () => Promise<Came>
  readonly call: (tool: string, input: object) => Promise<Came>
  /** Starts a call, whose end is heard by `finish`. */
  readonly begin: (call: string, tool: string, input: object) => Promise<Came>
  readonly finish: (call: string) => Promise<Came>
  readonly cancel: (call: string) => Promise<Came>
  readonly leave: () => Promise<void>
}

/** A program that answers each line with a line, until the scope closes. */
const talking = (program: string) =>
  Effect.acquireRelease(
    Effect.sync(() => {
      const child: ChildProcess = spawn(program, { stdio: ['pipe', 'pipe', 'inherit'] })
      if (child.stdout === null || child.stdin === null) throw new Error(`${program} can't be talked to.`)
      const { stdin } = child
      const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
      const next = async () => {
        const line = await lines.next()
        if (line.done === true) throw new Error(`${program} ended early.`)
        return JSON.parse(line.value) as unknown
      }
      return {
        next,
        ask: (asked: object) => {
          stdin.write(`${JSON.stringify(asked)}\n`)
          return next()
        },
        exited: new Promise((resolve) => child.once('exit', resolve)),
        end: () => stdin.end(),
      }
    }),
    (one) =>
      Effect.promise(async () => {
        one.end()
        assert.strictEqual(await one.exited, 0)
      }),
  )

const typescriptServer = Effect.gen(function* () {
  const server = yield* testServer
  const ends = new Map<string, Effect.Effect<void>>()
  const first = yield* server.grant(sessionOf('lead'))
  yield* first.end
  const served: Served = {
    port: Number(new URL(first.url).port),
    grant: async (role, thread) => {
      const { end, ...granted } = await Effect.runPromise(server.grant(sessionOf(role, thread)))
      ends.set(granted.authorization, end)
      return granted
    },
    end: ({ authorization }) => Effect.runPromise(ends.get(authorization) ?? Effect.void),
    go: (name) => Effect.runPromise(server.waits.go(name)),
    log: () => Promise.resolve([...server.waits.log]),
  }
  return served
})

const rustServer = Effect.gen(function* () {
  const program = yield* talking(SERVER ?? 'false')
  const { port } = (yield* Effect.promise(program.next)) as { port: number }
  const served: Served = {
    port,
    grant: async (role, thread) => (await program.ask({ do: 'grant', role, thread })) as Granted,
    end: async ({ authorization }) => assert.deepStrictEqual(await program.ask({ do: 'end', authorization }), { ended: true }),
    go: async (name) => void (await program.ask({ do: 'go', name })),
    log: async () => ((await program.ask({ do: 'log' })) as { log: ReadonlyArray<string> }).log,
  }
  return served
})

const came = (asked: Promise<unknown>): Promise<Came> =>
  asked.then(
    (heard) => ({ heard: JSON.parse(JSON.stringify(heard ?? null)) as unknown }),
    (error: unknown) => ({ failed: error instanceof Error ? `${error.name}: ${error.message}` : String(error) }),
  )

/** The protocol's own client in TypeScript. */
const typescriptClient = Effect.sync(() => {
  const clients: Array<Client> = []
  return (): Connected => {
    const client = new Client({ name: 'a-test', version: '1.0.0' })
    clients.push(client)
    const calls = new Map<string, { readonly ends: Promise<Came>; readonly stop: AbortController }>()
    return {
      connect: async ({ url, authorization }) => {
        // It opens a stream for what the server says by itself once it is let in, in its own time: waited for, so what passed
        // is the same however quickly the client leaves.
        let listening = () => {}
        const listens = new Promise<void>((resolve) => (listening = resolve))
        const transport = new StreamableHTTPClientTransport(new URL(url), {
          requestInit: { headers: { Authorization: authorization } },
          fetch: async (asked, init) => {
            const answer = await fetch(asked, init)
            if (init?.method === 'GET') listening()
            return answer
          },
        })
        const begun = await came(
          client.connect(transport as never).then(() => ({ server: client.getServerVersion(), can: client.getServerCapabilities() })),
        )
        if ('heard' in begun) await listens
        return begun
      },
      list: () => came(client.listTools()),
      call: (name, input) => came(client.callTool({ name, arguments: input as Record<string, unknown> })),
      begin: async (call, name, input) => {
        const stop = new AbortController()
        const asked = client.callTool({ name, arguments: input as Record<string, unknown> }, undefined, { signal: stop.signal })
        calls.set(call, { ends: came(asked), stop })
        return { heard: 'begun' }
      },
      finish: (call) => calls.get(call)?.ends ?? Promise.resolve({ failed: 'no such call' }),
      cancel: async (call) => {
        calls.get(call)?.stop.abort('No longer wanted')
        return (await calls.get(call)?.ends) ?? { failed: 'no such call' }
      },
      leave: () => client.close(),
    }
  }
})

/** The protocol's own client in Rust. */
const rustClient = Effect.gen(function* () {
  const program = yield* talking(CLIENT ?? 'false')
  let made = 0
  return (): Connected => {
    const client = `client ${(made += 1)}`
    const ask = (asked: object) => program.ask({ client, ...asked }) as Promise<Came>
    return {
      connect: (granted, looks = false) => ask({ do: 'connect', ...granted, looks }),
      list: () => ask({ do: 'list' }),
      call: (tool, input) => ask({ do: 'call', tool, input }),
      begin: (call, tool, input) => ask({ do: 'begin', call, tool, input }),
      finish: (call) => ask({ do: 'finish', call }),
      cancel: (call) => ask({ do: 'cancel', call }),
      leave: async () => void (await ask({ do: 'leave' })),
    }
  }
})

/** Waits until a call that waits has come to something. */
const logged = (served: Served, line: string) => until(Effect.promise(served.log), (log) => log.includes(line))

/** What a test asks of a server through a client, and all that it heard, in order. */
type Asks = (at: {
  readonly served: Served
  readonly client: () => Connected
  /** A session in a role, reached through what keeps its bytes. */
  readonly session: (role: ToolRole, thread?: string) => Promise<Granted>
  /** What passed so far. */
  readonly passed: () => ReadonlyArray<Passed>
}) => Effect.Effect<ReadonlyArray<unknown>>

const CASES: Readonly<Record<string, Asks>> = {
  'begins, lists its tools and calls them, well and wrongly': ({ client, session }) =>
    Effect.promise(async () => {
      const heard: Array<unknown> = []
      for (const role of ['coordinator', 'lead', 'reviewer'] as const) {
        const one = client()
        heard.push(await one.connect(await session(role)), await one.list())
        for (const [tool, input] of [
          ['who_calls', {}],
          ['say_back', { words: 'Größe “12” 👋', times: 2 }],
          ['say_back', { words: 7 }],
          ['say_back', { times: 0 }],
          ['draw', {}],
          ['go_wrong', { how: 'refused' }],
          ['go_wrong', { how: 'host' }],
          ['go_wrong', { how: 'died' }],
          ['ask_for', { target: 'a merge' }],
          ['ask_for', { target: 'nothing' }],
          ['finish_step', {}],
          ['no_such_tool', {}],
        ] as const)
          heard.push(await one.call(tool, input))
        await one.leave()
      }
      return heard
    }),
  'asks first for the protocol’s later way': ({ client, session }) =>
    Effect.promise(async () => {
      const one = client()
      const heard = [await one.connect(await session('lead'), true), await one.list(), await one.call('who_calls', {})]
      await one.leave()
      return heard
    }),
  // The Rust's client never hears of the refusal, which names no call of its (its id is null): both servers' words for it
  // are looked for where they passed, and the client is asked to go on.
  'sends as much as is taken, and more': ({ client, session, passed }) =>
    Effect.gen(function* () {
      const one = client()
      const count = (letters: number) => ['count_letters', { text: 'x'.repeat(letters) }] as const
      const heard: Array<unknown> = []
      yield* Effect.promise(async () => {
        heard.push(await one.connect(await session('lead')), await one.call(...count(3_000_000)))
        heard.push(await one.begin('more', ...count(5_000_000)))
      })
      yield* until(Effect.sync(passed), (all) => all.some(({ head }) => head[0]?.includes(' 413 ') === true))
      yield* Effect.promise(async () => {
        heard.push(await one.call('who_calls', {}))
        await one.leave()
      })
      return heard
    }),
  'is let in by a token it has, until its session ends': ({ client, served, session }) =>
    Effect.promise(async () => {
      const granted = await session('lead')
      const stranger = client()
      const heard = [await stranger.connect({ ...granted, authorization: 'Bearer made-up-for-a-test' })]
      const one = client()
      heard.push(await one.connect(granted), await one.call('who_calls', {}))
      await served.end(granted)
      heard.push(await one.call('who_calls', {}), await one.list())
      const late = client()
      heard.push(await late.connect(granted))
      await one.leave()
      return heard
    }),
  'calls side by side, in two sessions': ({ client, served, session }) =>
    Effect.gen(function* () {
      const [one, two] = [client(), client()]
      const heard: Array<unknown> = []
      yield* Effect.promise(async () => {
        heard.push(await one.connect(await session('lead', 'first')), await two.connect(await session('reviewer', 'second')))
        heard.push(await one.begin('held', 'wait_on', { name: 'held' }))
      })
      yield* logged(served, 'held began')
      heard.push(yield* Effect.promise(() => two.begin('too', 'wait_on', { name: 'too' })))
      yield* logged(served, 'too began')
      yield* Effect.promise(async () => {
        heard.push(await one.call('who_calls', {}), await two.call('who_calls', {}))
        await served.go('too')
        heard.push(await two.finish('too'))
        await served.go('held')
        heard.push(await one.finish('held'))
        await one.leave()
        await two.leave()
      })
      return heard
    }),
  'leaves half way, and what stops with it stops': ({ client, served, session }) =>
    Effect.gen(function* () {
      const one = client()
      const heard: Array<unknown> = []
      yield* Effect.promise(async () => {
        heard.push(await one.connect(await session('lead')))
        heard.push(await one.begin('with', 'wait_with', { name: 'with' }))
      })
      yield* logged(served, 'with began')
      yield* Effect.promise(() => one.begin('on', 'wait_on', { name: 'on' }))
      yield* logged(served, 'on began')
      yield* Effect.promise(one.leave)
      yield* logged(served, 'with stopped')
      yield* Effect.promise(() => served.go('on'))
      yield* logged(served, 'on ended')
      return heard
    }),
  'calls off a call, and goes on': ({ client, served, session }) =>
    Effect.gen(function* () {
      const one = client()
      const heard: Array<unknown> = []
      yield* Effect.promise(async () => {
        heard.push(await one.connect(await session('lead')))
        heard.push(await one.begin('with', 'wait_with', { name: 'with' }))
      })
      yield* logged(served, 'with began')
      yield* Effect.promise(async () => {
        heard.push(await one.cancel('with'), await one.call('who_calls', {}))
        await one.leave()
      })
      yield* logged(served, 'with stopped')
      return heard
    }),
}

/** What a case came to on a server: what its client heard, what the calls came to, and each request with its raw answer. */
const cameTo = (server: Effect.Effect<Served, never, never>, clients: Effect.Effect<() => Connected>, asks: Asks) =>
  Effect.gen(function* () {
    const served = yield* server
    const client = yield* clients
    const kept = yield* Effect.acquireRelease(
      Effect.promise(() => recorder(served.port)),
      (one) => Effect.promise(one.close),
    )
    const heard = yield* asks({
      served,
      client,
      passed: kept.passed,
      session: async (role, thread = 'thread') => {
        const { url, authorization } = await served.grant(role, thread)
        return { url: url.replace(String(served.port), String(kept.port)), authorization }
      },
    })
    const said = JSON.stringify(heard).replaceAll(String(kept.port), 'its port')
    return { heard: JSON.parse(said) as unknown, log: yield* Effect.promise(served.log), passed: kept.passed() }
  }).pipe(Effect.scoped)

describe.skipIf(SERVER === undefined || CLIENT === undefined)('a real client of the tool server', () => {
  for (const [who, clients] of [
    ['the TypeScript’s', typescriptClient],
    ['the Rust’s', rustClient],
  ] as const)
    for (const [what, asks] of Object.entries(CASES))
      it.live(`${who} hears one thing of both servers as it ${what}`, () =>
        Effect.gen(function* () {
          const ts = yield* cameTo(typescriptServer as never, clients as never, asks)
          const rs = yield* cameTo(rustServer as never, clients as never, asks)
          assert.deepStrictEqual(rs, ts)
          assert.isNotEmpty(ts.passed)
        }),
      )
})
