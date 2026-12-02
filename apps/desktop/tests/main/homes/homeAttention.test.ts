// @vitest-environment node
import { MessageChannel } from 'node:worker_threads'

import { AttentionApi, type AttentionEvent, ClientAuthority, emitterPort, serverProtocol } from '@althar/contracts'
import { waitFor } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Queue, Stream } from 'effect'
import { RpcServer } from 'effect/rpc'
import { vi } from 'vitest'

import { homeAttention } from '../../../src/main/homes/attention'

/*
 * What a home says needs the person, heard on this computer while a window
 * on it is open: through one connection of its own, as its pictures are,
 * closed with its last window, and taken out of the count where it drops.
 */

/** A home saying what needs the person over each connection opened to it, what it says given by the test. */
const home = () =>
  Effect.gen(function* () {
    const said = yield* Queue.unbounded<AttentionEvent>()
    const channels: Array<MessageChannel> = []
    const scope = yield* Effect.scope
    const open = vi.fn(async (_homeId: string, signal: AbortSignal) => {
      const channel = new MessageChannel()
      channels.push(channel)
      signal.addEventListener('abort', () => channel.port2.close(), { once: true })
      await Effect.runPromise(
        Effect.forkIn(
          Layer.launch(
            RpcServer.layer(AttentionApi).pipe(
              Layer.provide(AttentionApi.toLayer({ WatchAttention: () => Stream.fromQueue(said) })),
              Layer.provide(Layer.succeed(ClientAuthority, (effect) => effect)),
              Layer.provide(serverProtocol(emitterPort(channel.port1))),
            ),
          ),
          scope,
        ),
      )
      return channel.port2 as unknown as Electron.MessagePortMain
    })
    yield* Effect.addFinalizer(() =>
      Effect.sync(() => {
        for (const channel of channels) {
          channel.port1.close()
          channel.port2.close()
        }
      }),
    )
    return { open, say: (event: AttentionEvent) => Queue.offerUnsafe(said, event) }
  })

const told = () => {
  const heard: Array<[string, AttentionEvent]> = []
  const gone: Array<string> = []
  const failed: Array<string> = []
  return {
    heard,
    gone,
    failed,
    events: {
      heard: (homeId: string, event: AttentionEvent) => heard.push([homeId, event]),
      gone: (homeId: string) => gone.push(homeId),
      failed: (homeId: string) => failed.push(homeId),
    },
  }
}

describe('what a home says needs the person, on this computer', () => {
  it.live('is heard through one connection a home, however many of its windows connect, and stops with its last window', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const there = yield* home()
        const at = told()
        const attention = homeAttention(there.open, at.events)
        yield* Effect.addFinalizer(() => Effect.sync(attention.stop))
        attention.watch('home_1')
        attention.watch('home_1')
        const nudge: AttentionEvent = {
          _tag: 'Nudge',
          kind: 'call',
          key: 'k',
          title: 'meridian',
          body: 'Codex asks to run tests',
          threadId: 'thr_1',
        }
        there.say({ _tag: 'Waiting', count: 2 })
        there.say(nudge)
        yield* Effect.promise(() =>
          waitFor(
            () => at.heard.length,
            (n) => n === 2,
          ),
        )
        assert.deepStrictEqual(at.heard, [
          ['home_1', { _tag: 'Waiting', count: 2 }],
          ['home_1', nudge],
        ])
        assert.strictEqual(there.open.mock.calls.length, 1)
        // Its last window closes: it isn't heard, and what it said waits is taken out of the count.
        attention.forget('home_1')
        assert.deepStrictEqual(at.gone, ['home_1'])
        there.say({ _tag: 'Waiting', count: 5 })
        attention.forget('home_1')
        assert.deepStrictEqual(at.gone, ['home_1'])
        assert.strictEqual(at.heard.length, 2)
        // A window on it again: heard again, on a new connection.
        attention.watch('home_1')
        yield* Effect.promise(() =>
          waitFor(
            () => there.open.mock.calls.length,
            (n) => n === 2,
          ),
        )
      }),
    ),
  )

  it.live('takes a home that can’t be reached out of the count, and hears it again once a window on it connects', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const at = told()
        const open = vi.fn(async () => Promise.reject(new Error('No window is connected to this home.')))
        const attention = homeAttention(open, at.events)
        attention.watch('home_2')
        yield* Effect.promise(() =>
          waitFor(
            () => at.failed.length,
            (n) => n === 1,
          ),
        )
        assert.deepStrictEqual(at.failed, ['home_2'])
        assert.deepStrictEqual(at.gone, ['home_2'])
        attention.watch('home_2')
        yield* Effect.promise(() =>
          waitFor(
            () => open.mock.calls.length,
            (n) => n === 2,
          ),
        )
        attention.stop()
      }),
    ),
  )

  it.live('closes a connection that opens after its home was forgotten', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const at = told()
        const close = vi.fn()
        let opened: (port: Electron.MessagePortMain) => void = () => {}
        const open = vi.fn(() => new Promise<Electron.MessagePortMain>((resolve) => (opened = resolve)))
        const attention = homeAttention(open, at.events)
        attention.watch('home_3')
        attention.forget('home_3')
        opened({ close } as unknown as Electron.MessagePortMain)
        yield* Effect.promise(() =>
          waitFor(
            () => close.mock.calls.length,
            (n) => n === 1,
          ),
        )
        assert.deepStrictEqual(at.heard, [])
      }),
    ),
  )
})
