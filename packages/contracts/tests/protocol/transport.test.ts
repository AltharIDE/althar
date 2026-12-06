import { MessageChannel } from 'node:worker_threads'

import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Fiber, Layer, Schema, Scope, Stream } from 'effect'
import { Rpc, RpcClient, RpcGroup, RpcServer } from 'effect/rpc'
import { until } from '@althar/testing/effect'

import {
  clientProtocol,
  type DomMessagePort,
  domPort,
  emitterPort,
  type PortLike,
  serverProtocol,
  untraced,
} from '../../src/protocol/transport'

class Nope extends Schema.TaggedError<Nope>()('Nope', { why: Schema.String }) {}

const Echo = RpcGroup.make(
  Rpc.make('Echo', { payload: { text: Schema.String }, success: Schema.String }),
  Rpc.make('Refuse', { payload: { why: Schema.String }, error: Nope }),
  Rpc.make('Count', { payload: { to: Schema.Number }, success: Schema.Number, stream: true }),
)

const handlers = Echo.toLayer({
  Echo: ({ text }) => Effect.succeed(`echo: ${text}`),
  Refuse: ({ why }) => Effect.fail(new Nope({ why })),
  Count: ({ to }) => Stream.range(1, to),
})

/** A port that says when its listeners come and go. */
const watched = (port: PortLike) => {
  const seen = { listening: 0, watchingClose: 0 }
  return {
    seen,
    port: {
      post: (message: unknown) => port.post(message),
      listen: (handler: (data: unknown) => void) => {
        seen.listening += 1
        const stop = port.listen(handler)
        return () => {
          seen.listening -= 1
          stop()
        }
      },
      closed: (handler: () => void) => {
        seen.watchingClose += 1
        const stop = port.closed?.(handler) ?? (() => {})
        return () => {
          seen.watchingClose -= 1
          stop()
        }
      },
    } satisfies PortLike,
  }
}

/** A server on its own fiber, as the runtime runs one per window: it ends when its client goes. */
const serve = (port: PortLike) =>
  Effect.forkScoped(Layer.launch(RpcServer.layer(Echo).pipe(Layer.provide(handlers), Layer.provide(serverProtocol(port)))))

const client = (port: PortLike) =>
  Effect.gen(function* () {
    const protocol = yield* Layer.build(clientProtocol(port))
    return yield* RpcClient.make(Echo).pipe(Effect.provideContext(protocol))
  })

/** Waits until the check holds (@althar/testing), and says it does. */
const settled = (check: () => boolean) => until(Effect.sync(check), (done) => done)

describe('the transport', () => {
  it.live('ends a connection with malformed envelope metadata and releases its listeners', () =>
    Effect.scoped(
      Effect.gen(function* () {
        for (const message of [
          null,
          [0, null],
          [0, { _tag: 'Unknown' }],
          [0, { _tag: 'Request', id: {}, tag: 'Echo', headers: [] }],
          [0, { _tag: 'Request', id: '1', tag: 'Echo', headers: 'forged' }],
        ]) {
          const channel = new MessageChannel()
          yield* Effect.addFinalizer(() => Effect.sync(() => channel.port2.close()))
          const server = watched(emitterPort(channel.port1))
          const serving = yield* serve(server.port)
          assert.isTrue(yield* settled(() => server.seen.listening === 1))
          channel.port2.postMessage(message)
          yield* Fiber.await(serving)
          assert.deepStrictEqual(server.seen, { listening: 0, watchingClose: 0 })
        }
      }),
    ),
  )

  it.live('fails a pending call when its connection disappears', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port2.close()))
        channel.port1.postMessage([0])
        const echo = yield* client(emitterPort(channel.port2))
        const pending = yield* Effect.forkChild(echo.Echo({ text: 'unanswered' }))
        channel.port1.close()
        assert.isTrue(Exit.isFailure(yield* Fiber.await(pending)))
      }),
    ),
  )

  it.live('carries a call, a typed failure and a stream over a message port', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
        yield* serve(emitterPort(channel.port1, (data) => data))
        const echo = yield* client(emitterPort(channel.port2, (data) => data))
        assert.strictEqual(yield* echo.Echo({ text: 'hi' }), 'echo: hi')
        const refused = yield* Effect.flip(echo.Refuse({ why: 'not today' }))
        assert.instanceOf(refused, Nope)
        assert.strictEqual(refused.why, 'not today')
        assert.deepStrictEqual(yield* Stream.runCollect(echo.Count({ to: 3 })), [1, 2, 3])
        // A stream that stays open doesn't hold up other calls.
        const open = yield* Effect.forkChild(Stream.runDrain(echo.Count({ to: 1_000_000 })))
        assert.strictEqual(yield* echo.Echo({ text: 'still here' }), 'echo: still here')
        yield* Fiber.interrupt(open)
      }),
    ),
  )

  it.live("speaks to a window's DOM port, and unwraps an Electron port's events", () =>
    Effect.scoped(
      Effect.gen(function* () {
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
        // Node's ports emit the message itself, which the default reads as is: the protocol's messages are arrays.
        yield* serve(emitterPort(channel.port1))
        const echo = yield* client(domPort(channel.port2 as unknown as DomMessagePort))
        assert.strictEqual(yield* echo.Echo({ text: 'from the window' }), 'echo: from the window')

        // Electron's ports emit an event with the message in `.data`.
        const heard: Array<unknown> = []
        const electron = {
          postMessage: () => {},
          on: (_: string, listener: (event: unknown) => void) => listener({ data: [1] }),
          off: () => {},
        }
        emitterPort(electron).listen((data) => heard.push(data))
        assert.deepStrictEqual(heard, [[1]])
      }),
    ),
  )

  it.live('stops serving a client once it closes, or once its port goes', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // The client closes: it says so, and the server stops listening and ends.
        const first = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => first.port1.close()))
        const server = watched(emitterPort(first.port1, (data) => data))
        const serving = yield* serve(server.port)
        const clientScope = yield* Scope.make()
        const echo = yield* client(emitterPort(first.port2, (data) => data)).pipe(Scope.provide(clientScope))
        assert.strictEqual(yield* echo.Echo({ text: 'hi' }), 'echo: hi')
        yield* Scope.close(clientScope, Exit.void)
        yield* Fiber.await(serving)
        assert.deepStrictEqual(server.seen, { listening: 0, watchingClose: 0 })

        // The other end goes without a word, as a window does when it reloads.
        const second = new MessageChannel()
        const gone = watched(emitterPort(second.port1, (data) => data))
        const abandoned = yield* serve(gone.port)
        assert.isTrue(yield* settled(() => gone.seen.listening === 1))
        second.port2.close()
        yield* Fiber.await(abandoned)
        assert.deepStrictEqual(gone.seen, { listening: 0, watchingClose: 0 })
      }),
    ),
  )

  it.live('makes no span of the client’s own for a call, while the server’s call keeps one by its name', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const Spans = RpcGroup.make(Rpc.make('Named', { success: Schema.String }))
        const named = Spans.toLayer({
          Named: () => Effect.map(Effect.currentSpan, (span) => span.name).pipe(Effect.orElseSucceed(() => 'none')),
        })
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
        yield* Effect.forkScoped(
          Layer.launch(RpcServer.layer(Spans).pipe(Layer.provide(named), Layer.provide(serverProtocol(emitterPort(channel.port1))))),
        )
        // What the client posts, as it goes.
        const sent: Array<unknown> = []
        const port = emitterPort(channel.port2)
        const protocol = yield* Layer.build(clientProtocol({ ...port, post: (message) => (sent.push(message), port.post(message)) }))
        const calls = yield* RpcClient.make(Spans, untraced).pipe(Effect.provideContext(protocol))
        assert.strictEqual(yield* calls.Named(), 'Named')
        const [, request] = (sent.find((message) => Array.isArray(message) && message[0] === 0) ?? []) as [number, Record<string, unknown>]
        assert.strictEqual(request?._tag, 'Request')
        assert.isUndefined(request?.spanId)
        assert.isUndefined(request?.traceId)
      }),
    ),
  )
})
