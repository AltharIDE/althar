import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { Api, apiLayer, apiVersionRefusal, ClientAuthority, serverProtocol, workspaceVersionRefusal, API_VERSION } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Stream } from 'effect'
import { RpcSchema, RpcServer } from 'effect/rpc'

/*
 * What Effect's RPC server says, message by message, as the runtime serves the API over a port (`serverProtocol`), for
 * the Rust runtime's protocol to say the same (apps/runtime/crates/protocol/tests/frames.rs runs these vectors against
 * it): answers, failures with their code, a handler's death said as the connection's defect, a payload that doesn't
 * check, a request of no version, a stream's chunks one acknowledgement at a time, interrupts, `Eof`, the client closing,
 * and a message that isn't the protocol's closing the port. Each scenario is a connection of its own; each step what the
 * client sends and all the server says before it falls quiet. The handlers are the few below, every other call dying,
 * and the Rust test's are the same. A fiber's id, which only numbers it, is said as 0.
 *
 * ALTHAR_WRITE_VECTORS=1 writes the file; otherwise it is held to what Effect's server says now.
 */
const VECTORS = join(import.meta.dirname, '../../../../../apps/runtime/crates/protocol/tests/vectors/frames.json')
const H = [['x-althar-api-version', String(API_VERSION)]]
const command = `cmd_${'a'.repeat(32)}`

const handlers = new Proxy(
  {
    Status: () => Effect.succeed({ apiVersion: API_VERSION, appVersion: 'vectors', agents: [] }),
    OpenProject: () => Effect.fail(workspaceVersionRefusal(API_VERSION + 1)),
    GetThread: () => Effect.never,
    AbandonTask: () => Effect.void,
    Watch: () =>
      Stream.fromIterable(
        [1, 2, 3].map((at) => ({
          _tag: 'Changed',
          cursor: at,
          log: `proj_${'3'.repeat(32)}`,
          sequence: at,
          checkpoint: '4'.repeat(32),
          aggregateType: 'task',
          aggregateId: `task_${at}`,
          projectId: null,
          threadId: null,
        })),
      ).pipe(Stream.rechunk(2)),
    WatchAttention: () => Stream.fail(workspaceVersionRefusal(API_VERSION + 1)),
  } as Record<string, unknown>,
  {
    get: (target, key) => {
      if (typeof key !== 'string' || key in target) return Reflect.get(target, key)
      const rpc = Api.requests.get(key)
      if (rpc === undefined) return undefined
      return RpcSchema.isStreamSchema(rpc.successSchema) ? () => Stream.die('unused') : () => Effect.die('unused')
    },
  },
)

type Step = { readonly send: unknown; readonly then: ReadonlyArray<unknown>; readonly closed: boolean }
const request = (id: unknown, tag: string, payload: unknown = {}, headers: unknown = H) => [
  0,
  { _tag: 'Request', id, tag, payload, headers },
]

const SCENARIOS: ReadonlyArray<{ readonly name: string; readonly steps: ReadonlyArray<unknown> }> = [
  {
    name: 'answers',
    steps: [
      request(1, 'Status'),
      request('two', 'Status'),
      request(3, 'OpenProject', { commandId: command, grant: 'g' }),
      request(4, 'GetMachine'),
      request(5, 'Teleport'),
      request(6, 'GetThread', { threadId: 't', limit: 501 }),
      request(7, 'Status', {}, []),
      request(8, 'Status', {}, [['x-althar-api-version', '1']]),
      request(9, 'Status', null),
      request(10, 'Status', { more: 1 }),
      request(11, 'AbandonTask', { commandId: command, taskId: 'task_1' }),
      request(12, 'Status', {}, [['X-Althar-Api-Version', String(API_VERSION)]]),
      [0, { _tag: 'Ping' }],
      [0, { _tag: 'Ack', requestId: 77 }],
      [0, { _tag: 'Interrupt', requestId: 78 }],
    ],
  },
  {
    // What a payload is checked against, beside its type: a pattern, and a length counted in UTF-16 units.
    name: 'checks',
    steps: [
      request(1, 'CancelWorkerUpdate', { commandId: command, workerId: 'wrk_1' }),
      request(2, 'FindProjects', { named: '😀'.repeat(151) }),
      request(3, 'FindProjects', { named: '😀'.repeat(150) }),
      request(4, 'GetThread', { threadId: 't', limit: -1 }),
    ],
  },
  {
    name: 'interrupts',
    steps: [
      request(1, 'GetThread', { threadId: 'never' }),
      request(1, 'Status'),
      [0, { _tag: 'Interrupt', requestId: 1 }],
      request(1, 'Status'),
      request(2, 'GetThread', { threadId: 'never' }),
      request('three', 'GetThread', { threadId: 'never' }),
      [1],
    ],
  },
  {
    name: 'streams',
    steps: [
      request(1, 'Watch'),
      [0, { _tag: 'Ack', requestId: 1 }],
      [0, { _tag: 'Ack', requestId: 1 }],
      request(2, 'Watch'),
      [0, { _tag: 'Interrupt', requestId: 2 }],
      [0, { _tag: 'Ack', requestId: 2 }],
      request(3, 'WatchLive'),
      request(4, 'WatchAttention'),
    ],
  },
  {
    name: 'eof',
    steps: [
      request(1, 'GetThread', { threadId: 'never' }),
      [0, { _tag: 'Eof' }],
      request(2, 'Status'),
      [0, { _tag: 'Ping' }],
      [0, { _tag: 'Interrupt', requestId: 1 }],
      request(3, 'Status'),
    ],
  },
  { name: 'not the protocol: no envelope', steps: [request(1, 'Status'), { _tag: 'Ping' }, request(2, 'Status')] },
  { name: 'not the protocol: a negative id', steps: [request(-1, 'Status'), request(2, 'Status')] },
  { name: 'not the protocol: a message it has not', steps: [[0, { _tag: 'Teleport' }], request(2, 'Status')] },
  {
    name: 'not the protocol: a header that is no pair',
    steps: [request(1, 'Status', {}, [['x-althar-api-version']]), request(2, 'Status')],
  },
  { name: 'not the protocol: a close with more', steps: [[1, {}], request(2, 'Status')] },
]

/** A fiber's id said as 0: it only numbers the fiber. */
const unnumbered = (message: unknown): unknown =>
  JSON.parse(JSON.stringify(message), (key, value: unknown) => (key === 'fiberId' ? 0 : value))

/** One scenario against Effect's server over a port that records what it posts, and whether it was closed. */
const record = (steps: ReadonlyArray<unknown>) =>
  Effect.gen(function* () {
    const posted: Array<unknown> = []
    let listener: ((data: unknown) => void) | undefined
    let closed = false
    const port = {
      post: (message: unknown) => void (closed || posted.push(unnumbered(message))),
      listen: (handler: (data: unknown) => void) => {
        listener = handler
        return () => {
          listener = undefined
        }
      },
      close: () => {
        closed = true
      },
    }
    yield* Effect.forkScoped(
      Layer.launch(
        RpcServer.layer(Api).pipe(
          Layer.provide(
            Layer.succeed(ClientAuthority, (effect, { headers }) => {
              const refusal = apiVersionRefusal(headers)
              return refusal === undefined ? effect : Effect.fail(refusal)
            }),
          ),
          Layer.provide(apiLayer(handlers as never)),
          Layer.provide(serverProtocol(port)),
        ),
      ),
    )
    /** Waits until the server falls quiet, and takes what it said. */
    const said = Effect.gen(function* () {
      let seen = -1
      while (seen !== posted.length) {
        seen = posted.length
        yield* Effect.sleep('40 millis')
      }
      return posted.splice(0)
    })
    // It says it is ready first, however long this computer takes to start it.
    while (posted.length === 0) yield* Effect.sleep('10 millis')
    const ready = yield* said
    const recorded: Array<Step> = []
    for (const send of steps) {
      if (closed) break
      listener?.(structuredClone(send))
      recorded.push({ send, then: yield* said, closed })
    }
    return { ready, steps: recorded }
  })

describe("Effect's RPC server, frame by frame", () => {
  it.live('says what the Rust protocol is held to', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const scenarios = []
        for (const { name, steps } of SCENARIOS) scenarios.push({ name, ...(yield* Effect.scoped(record(steps))) })
        const now = { apiVersion: API_VERSION, scenarios }
        if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(VECTORS, `${JSON.stringify(now, null, 2)}\n`)
        assert.deepStrictEqual(
          JSON.parse(readFileSync(VECTORS, 'utf8')),
          JSON.parse(JSON.stringify(now)),
          'Run this test with ALTHAR_WRITE_VECTORS=1 to write the vectors again, and review their diff.',
        )
      }),
    ),
  )
})
