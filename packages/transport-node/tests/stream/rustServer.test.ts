import { spawn, type ChildProcess } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { API_VERSION, ApiError, type HeardEvent, type ThreadSnapshot } from '@althar/contracts'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit, Fiber, Stream } from 'effect'

import { apiClient } from '../../src/client/client'
import { AUTH_FRAME_LIMIT, authenticateApiClient } from '../../src/stream/authentication'
import { openApiSocket } from '../../src/stream/socket'
import { MAX_SOCKET_FRAME } from '../../src/stream/streamPort'

/*
 * The TypeScript client, `clientProtocol` over `streamPort` as the command line and a workspace's window connect, against
 * the runtime's protocol in Rust (apps/runtime/crates/protocol): its contract server, which answers as
 * apps/native/scripts/contractServer.ts does, so the cases are those the native client's tests make of either
 * (apps/native/crates/contract/tests/server.rs). ALTHAR_RUST_CONTRACT_SERVER names the program, built by
 * `cargo build -p althar-protocol --example contract_server`; the Rust workflow builds it and runs these. Without it
 * they are skipped, and say so.
 */

const program = process.env.ALTHAR_RUST_CONTRACT_SERVER
const HOME = `home_${'0'.repeat(31)}1`
const SECRET = '0123456789abcdef'.repeat(4)

/** The Rust server on a socket of its own, until the scope closes. */
const served = Effect.acquireRelease(
  Effect.promise(
    () =>
      new Promise<{ readonly child: ChildProcess; readonly directory: string; readonly address: string }>((resolve, reject) => {
        const directory = mkdtempSync(join(tmpdir(), 'althar-rust-server-'))
        const address = join(directory, 'api.sock')
        const child = spawn(program ?? 'false', [address, HOME, SECRET], { stdio: ['pipe', 'pipe', 'inherit'] })
        child.once('error', reject)
        child.stdout?.once('data', (said: Buffer) =>
          said.toString().trim() === 'listening' ? resolve({ child, directory, address }) : reject(new Error(`said ${said.toString()}`)),
        )
      }),
  ),
  ({ child, directory }) =>
    Effect.sync(() => {
      child.kill()
      rmSync(directory, { recursive: true, force: true })
    }),
)

/** A client of it, as the command line makes one: authenticated with the socket's secret, then the API over its port. */
const client = Effect.gen(function* () {
  const { address } = yield* served
  const port = yield* openApiSocket(address)
  port.setFrameLimit(AUTH_FRAME_LIMIT)
  const identity = yield* authenticateApiClient(port, HOME, { kind: 'secret', secret: SECRET })
  port.setFrameLimit(MAX_SOCKET_FRAME)
  return yield* apiClient({ port, identity })
})

describe.skipIf(program === undefined)('the TypeScript client on the Rust protocol', () => {
  it.live('reads what the workspace says it is and has', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { info } = yield* client
        assert.strictEqual(info.identity.workspaceId, HOME)
        assert.strictEqual(info.identity.role, 'socket')
        assert.strictEqual(info.appVersion, 'contract-server')
        assert.strictEqual(info.apiVersion, API_VERSION)
      }),
    ),
  )

  it.live('reads a thread as the contract makes one', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* client
        const thread: ThreadSnapshot = yield* api.GetThread({ threadId: 'th_1', limit: 100 })
        assert.strictEqual(thread.threadId, 'th_1')
        assert.isFalse(thread.earlier)
        assert.strictEqual(thread.items.length, 6)
      }),
    ),
  )

  it.live('answers a call asked later first where it is ready first', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* client
        const slow = yield* Effect.forkScoped(api.GetThread({ threadId: 'slow' }))
        const fast = yield* Effect.forEach(
          Array.from({ length: 20 }, (_, at) => `fast_${at}`),
          (threadId) => api.GetThread({ threadId }),
          {
            concurrency: 'unbounded',
          },
        )
        assert.deepStrictEqual(
          fast.map((thread) => thread.threadId),
          Array.from({ length: 20 }, (_, at) => `fast_${at}`),
        )
        assert.isUndefined(slow.pollUnsafe(), 'the quick ones waited on the slow one')
        assert.strictEqual((yield* Fiber.join(slow)).threadId, 'slow')
      }),
    ),
  )

  it.live('fails with the code the workspace gives, and goes on past a call that dies', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* client
        const refused = yield* Effect.flip(api.OpenProject({ commandId: `cmd_${'a'.repeat(32)}`, grant: 'g' }))
        assert.instanceOf(refused, ApiError)
        assert.strictEqual(refused.reason, 'ApiVersionMismatch')
        assert.strictEqual(refused.runtimeVersion, API_VERSION + 1)
        assert.deepStrictEqual(refused.code, { _tag: 'ApiVersionMismatch', runtimeVersion: API_VERSION + 1, clientVersion: API_VERSION })
        const died = yield* Effect.exit(api.GetMachine({}))
        assert.isTrue(Exit.isFailure(died) && Cause.hasDies(died.cause), String(died))
        const status = yield* api.Status({})
        assert.strictEqual(status.apiVersion, API_VERSION)
      }),
    ),
  )

  it.live('refuses a call the workspace lacks before it goes', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* client
        const lacked = yield* Effect.flip(api.GetLoad({}))
        assert.strictEqual(lacked.reason, 'WorkspaceLacks')
      }),
    ),
  )

  it.live('streams every change a chunk at a time', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* client
        const events: ReadonlyArray<HeardEvent> = yield* Stream.runCollect(api.Watch({}))
        assert.deepStrictEqual(
          events.map((event) => (event._tag === 'Changed' ? event.cursor : -1)),
          Array.from({ length: 50 }, (_, at) => at),
        )
      }),
    ),
  )

  it.live('stops a stream it stops taking', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* client
        const live = yield* Stream.runCollect(Stream.take(api.WatchLive({}), 3))
        assert.strictEqual(live.length, 3)
        for (const event of live) assert.isTrue(event._tag === 'Context' && event.size === Number.POSITIVE_INFINITY, JSON.stringify(event))
        // The workspace stops the stream as the client stops taking it, which its status counts.
        const status = yield* until(api.Status({}), (status) => status.appVersion === 'stopped:1', 'the workspace stopping the stream')
        assert.strictEqual(status.appVersion, 'stopped:1')
      }),
    ),
  )
})
