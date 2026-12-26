/*
 * A workspace for the native contract's tests (crates/contract/tests/server.rs): the contract's own API served by
 * Effect's RPC server over a private socket, as the runtime serves it (apiSocket.ts), with a few calls answered and
 * every other dying. What it answers is made of the contract's schemas, so the Rust client reads what a workspace
 * really sends, and its streams go as Effect's server sends them, a chunk at a time as each is acknowledged.
 *
 *   bun apps/native/scripts/contractServer.ts <socket> <workspace id> <secret>
 *
 * It says `listening` once it takes connections, and ends when its input closes.
 */
import { createServer } from 'node:net'
import { join } from 'node:path'

const contractsDirectory = join(import.meta.dirname, '../../../packages/contracts')
const transportDirectory = join(import.meta.dirname, '../../../packages/transport-node/src')
const resolve = (name: string) => Bun.resolveSync(name, contractsDirectory)
const { Arbitrary, Duration, Effect, Layer, Stream } = await import(resolve('effect'))
const { RpcServer, RpcSchema } = await import(resolve('effect/rpc'))
const contracts = await import(join(contractsDirectory, 'src/index.ts'))
const { socketPort } = await import(join(transportDirectory, 'stream/socketPort.ts'))
const { AUTH_FRAME_LIMIT, readFrame } = await import(join(transportDirectory, 'stream/authentication.ts'))
const { MAX_SOCKET_FRAME } = await import(join(transportDirectory, 'stream/streamPort.ts'))
const { untilPortCloses } = await import(join(transportDirectory, 'client/lifetime.ts'))

const [address, workspaceId, secret] = process.argv.slice(2)
if (address === undefined || workspaceId === undefined || secret === undefined)
  throw new Error('Give a socket, a workspace id and a secret.')

const identity = { workspaceId, actorId: `act_${'1'.repeat(32)}`, deviceId: `dev_${'2'.repeat(32)}`, role: 'socket' }
/** A call the workspace says it lacks, as one of an older release would: one a socket may make, so its age is why. */
const LACKED = 'GetLoad'
/** How many streams a client has stopped, which `Status` says. */
let stopped = 0

const sampled = (schema: unknown, seed: string, count: number): ReadonlyArray<unknown> =>
  Effect.runSync(Arbitrary.sampleEffect(Arbitrary.schema(schema), { count, size: 5, seed }))
/**
 * A thread made of the contract's schemas, with items made of the items' own, as contractFixtures.ts makes them. It is
 * made once: sampling takes long enough that a thread made for each call would keep the quick calls waiting.
 */
const sampledThread = {
  ...(sampled(contracts.ThreadSnapshot, 'thread', 1)[0] as Record<string, unknown>),
  earlier: false,
  items: sampled(contracts.ThreadItem, 'thread:items', 6),
  reports: [],
  attention: [],
}
const changed = (at: number) => ({
  _tag: 'Changed',
  cursor: at,
  log: `proj_${'3'.repeat(32)}`,
  sequence: at + 1,
  checkpoint: '4'.repeat(32),
  aggregateType: 'task',
  aggregateId: `task_${at}`,
  projectId: null,
  threadId: null,
})

const handlers = new Proxy(
  {
    GetConnectionInfo: () =>
      Effect.succeed({
        identity,
        hostDeviceId: identity.deviceId,
        apiVersion: contracts.API_VERSION,
        appVersion: 'contract-server',
        positions: { workspaceId, logs: [] },
        calls: contracts.SOCKET_CALLS,
        has: contracts.API_CALLS.filter((tag: string) => tag !== LACKED),
      }),
    Status: () => Effect.succeed({ apiVersion: contracts.API_VERSION, appVersion: `stopped:${stopped}`, agents: [] }),
    // A thread named `slow` takes a second, so another asked after it is answered first.
    GetThread: ({ threadId }: { threadId: string }) =>
      Effect.as(Effect.sleep(Duration.millis(threadId === 'slow' ? 1000 : 0)), { ...sampledThread, threadId }),
    // Refused with a code and its facts, as the runtime refuses a client of another version.
    OpenProject: () => Effect.fail(contracts.workspaceVersionRefusal(contracts.API_VERSION + 1)),
    // Fifty changes, each its own chunk, then the end.
    Watch: () => Stream.fromIterable(Array.from({ length: 50 }, (_, at) => changed(at))).pipe(Stream.rechunk(1)),
    // What happens now, an event every 10 milliseconds, until the client stops it: each stop is counted for `Status`.
    WatchLive: () =>
      Stream.fromEffectRepeat(
        Effect.as(Effect.sleep(Duration.millis(10)), { _tag: 'Context', threadId: 'th', size: Number.POSITIVE_INFINITY, used: 1 }),
      ).pipe(Stream.ensuring(Effect.sync(() => (stopped += 1)))),
  } as Record<string, unknown>,
  {
    get: (target, key) => {
      if (typeof key !== 'string' || key in target) return Reflect.get(target, key)
      const rpc = contracts.Api.requests.get(key)
      if (rpc === undefined) return undefined
      return RpcSchema.isStreamSchema(rpc.successSchema) ? () => Stream.die('unused') : () => Effect.die('unused')
    },
  },
)
const serve = (port: { post(message: unknown): void; setFrameLimit(bytes: number): void }) =>
  Effect.gen(function* () {
    const hello = (yield* readFrame(port)) as { type?: string; workspaceId?: string; auth?: { secret?: string } }
    if (hello.type !== 'Hello' || hello.workspaceId !== workspaceId || hello.auth?.secret !== secret) return
    port.setFrameLimit(MAX_SOCKET_FRAME)
    port.post({ type: 'Authenticated', identity, apiVersion: contracts.API_VERSION })
    yield* untilPortCloses(
      port,
      Layer.launch(
        RpcServer.layer(contracts.Api).pipe(
          Layer.provide(
            Layer.succeed(contracts.ClientAuthority, (effect: unknown, { headers }: { headers: Record<string, string> }) => {
              const refusal = contracts.apiVersionRefusal(headers)
              return refusal === undefined ? effect : Effect.fail(refusal)
            }),
          ),
          Layer.provide(contracts.apiLayer(handlers)),
          Layer.provide(contracts.serverProtocol(port)),
        ),
      ),
    )
  })

const server = createServer((socket) => {
  const port = socketPort(socket, AUTH_FRAME_LIMIT)
  Effect.runFork(
    Effect.ensuring(
      serve(port),
      Effect.sync(() => port.close()),
    ),
  )
})
server.listen(address, () => process.stdout.write('listening\n'))
process.stdin.on('end', () => server.close(() => process.exit(0)))
process.stdin.resume()
