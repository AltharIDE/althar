import { COLLECTIONS_AT_ONCE, type CollectionAsk, collectionName } from '@althar/contracts'
import { Clock, Deferred, Effect, Exit } from 'effect'

import type { Need, Store } from '../store/store'
import type { Home } from './home'

/*
 * Collections read as screens need them, gathered: what is asked within a moment of the first goes in one call, as
 * many as a call takes (`COLLECTIONS_AT_ONCE`), so a screen that holds a board, its settled cards and a thread asks the
 * home once. What is asked again while it is read waits for that read, and isn't asked twice. Each answer goes in the
 * store whole, then whoever asked is told.
 */

/** How long what is asked is gathered for, from the first ask, in milliseconds. */
export const GATHER = 20

/** A need as the home is asked it. */
export const askOf = (need: Need): CollectionAsk =>
  need.want === 'newest'
    ? { key: need.key }
    : need.want === 'older'
      ? { key: need.key, before: need.before }
      : { key: need.key, since: { cursor: need.cursor, version: need.version } }

/** One need of a collection at once: its newest part, or what moved in it, and each older page apart. */
const slotOf = (need: Need) => `${collectionName(need.key)}${need.want === 'older' ? ` ${JSON.stringify(need.before)}` : ''}`

export interface Loader {
  /** Reads what is needed, with whatever else is asked within the moment; done once it is in the store, or failed. */
  readonly load: (needs: ReadonlyArray<Need>) => Effect.Effect<void>
  /** Whether it gathers what is asked, waiting out the moment, and whether it reads: what a test waits out. */
  readonly busy: () => { readonly gathering: boolean; readonly reading: boolean }
}

/** `after` hears each read once it is in the store: what it asked, when (`Store.mark`), and whether it failed. */
export const makeLoader = (
  home: Home,
  store: Store,
  after: (needs: ReadonlyArray<Need>, sent: number, failed: boolean) => Effect.Effect<void>,
) =>
  Effect.gen(function* () {
    const scope = yield* Effect.scope
    /** What waits to be asked, by slot, and the read it waits for. */
    let gathered = new Map<string, Need>()
    let gathering: Deferred.Deferred<void> | undefined
    /** What is being read, by slot. */
    const reading = new Map<string, Deferred.Deferred<void>>()

    const readOnce = (needs: ReadonlyArray<Need>, done: Deferred.Deferred<void>) =>
      Effect.gen(function* () {
        const asks = needs.map(askOf)
        const sent = store.mark()
        const answer = yield* Effect.exit(home.getCollections(asks))
        if (Exit.isSuccess(answer)) store.read(asks, answer.value, yield* Clock.currentTimeMillis, sent)
        else store.failed(asks, sent)
        for (const need of needs) reading.delete(slotOf(need))
        Deferred.doneUnsafe(done, Exit.void)
        yield* after(needs, sent, Exit.isFailure(answer))
      })

    /** The gathered needs asked, as many to a call as a call takes, and those that waited told once all are in. */
    const ask = Effect.suspend(() => {
      const needs = [...gathered.values()]
      const done = gathering
      gathered = new Map()
      gathering = undefined
      const calls: Array<readonly [ReadonlyArray<Need>, Deferred.Deferred<void>]> = []
      for (let at = 0; at < needs.length; at += COLLECTIONS_AT_ONCE) {
        const call = needs.slice(at, at + COLLECTIONS_AT_ONCE)
        const read = Deferred.makeUnsafe<void>()
        for (const need of call) reading.set(slotOf(need), read)
        calls.push([call, read])
      }
      return Effect.forEach(calls, ([call, read]) => readOnce(call, read), { concurrency: 'unbounded', discard: true }).pipe(
        Effect.ensuring(Effect.sync(() => done !== undefined && Deferred.doneUnsafe(done, Exit.void))),
      )
    })

    const load = (needs: ReadonlyArray<Need>): Effect.Effect<void> =>
      Effect.suspend(() => {
        const waits = new Set<Deferred.Deferred<void>>()
        let start = false
        for (const need of needs) {
          const slot = slotOf(need)
          const being = reading.get(slot)
          if (being !== undefined) {
            waits.add(being)
            continue
          }
          // Its newest part covers what moved in it.
          if (!gathered.has(slot) || need.want === 'newest') gathered.set(slot, need)
          if (gathering === undefined) {
            gathering = Deferred.makeUnsafe<void>()
            start = true
          }
          waits.add(gathering)
        }
        const begin = start ? Effect.forkIn(Effect.andThen(Effect.sleep(GATHER), ask), scope) : Effect.void
        return Effect.andThen(begin, Effect.forEach(waits, Deferred.await, { discard: true }))
      })

    return { load, busy: () => ({ gathering: gathering !== undefined, reading: reading.size > 0 }) } satisfies Loader
  })
