import { COLLECTIONS_AT_ONCE, type CollectionAsk, type CollectionKey, collectionName } from '@althar/contracts'
import { Cause, Clock, Deferred, Effect, Exit } from 'effect'

import type { Need, Store } from '../store/store'
import type { Workspace } from './workspace'

/*
 * Collections read as screens need them, gathered: what is asked within a moment of the first goes in one call, as
 * many as a call takes (`COLLECTIONS_AT_ONCE`), so a screen that holds a board, its settled cards and a thread asks the
 * workspace once. What is asked again while it is read waits for that read, and isn't asked twice. Each answer goes in the
 * store whole, then whoever asked is told.
 */

/** How long what is asked is gathered for, from the first ask, in milliseconds. */
export const GATHER = 20

/**
 * How many members a page of each kind of collection reads, where the client says: as many as its screens draw at once.
 * A kind it doesn't name reads as many as the workspace reads where none is said (`COLLECTION_PAGE`).
 */
export type Pages = { readonly [Of in CollectionKey['of']]?: number }

/** A need as the workspace is asked it: its newest part and each older page as many as its kind's page holds (`Pages`). */
export const askOf = (need: Need, pages: Pages = {}): CollectionAsk => {
  if (need.want === 'since') return { key: need.key, since: { cursor: need.cursor, version: need.version } }
  const limit = pages[need.key.of]
  const page = limit === undefined ? {} : { limit }
  return need.want === 'newest' ? { key: need.key, ...page } : { key: need.key, before: need.before, ...page }
}

/** One need of a collection at once: its newest part, or what moved in it, and each older page apart. */
const slotOf = (need: Need) => `${collectionName(need.key)}${need.want === 'older' ? ` ${JSON.stringify(need.before)}` : ''}`

export interface Loader {
  /**
   * Reads what is needed, with whatever else is asked within the moment; done once it is in the store, or failed with
   * why the workspace couldn't answer, which the store only marks.
   */
  readonly load: (needs: ReadonlyArray<Need>) => Effect.Effect<void, unknown>
  /**
   * Asks for what is needed as `load` does, there and then, without waiting for it: what a read under way already asks
   * waits for that read, and isn't asked again.
   */
  readonly ask: (needs: ReadonlyArray<Need>) => Effect.Effect<void>
  /** Whether it gathers what is asked, waiting out the moment, and whether it reads: what a test waits out. */
  readonly busy: () => { readonly gathering: boolean; readonly reading: boolean }
}

/** A need gathered or under way, and the read whoever asked for it waits on. */
interface Waiting {
  readonly need: Need
  readonly read: Deferred.Deferred<void, unknown>
}

/** `after` hears each read once it is in the store: what it asked, when (`Store.mark`), and whether it failed. */
export const makeLoader = (
  workspace: Workspace,
  store: Store,
  after: (needs: ReadonlyArray<Need>, sent: number, failed: boolean) => Effect.Effect<void>,
  pages: Pages = {},
) =>
  Effect.gen(function* () {
    const scope = yield* Effect.scope
    /** What waits to be asked, by slot, and the read it waits for. */
    let gathered = new Map<string, Waiting>()
    /** Whether the moment is waited out before what is gathered is asked. */
    let gathering = false
    /** What is being read, by slot. */
    const reading = new Map<string, Deferred.Deferred<void, unknown>>()

    /**
     * Whoever waits on what was asked hears how it ended, and each is asked anew next time: a read that is under way no
     * more is no read to wait for.
     */
    const told = (call: ReadonlyArray<Waiting>, how: Exit.Exit<void, unknown>) => {
      for (const one of call) {
        const slot = slotOf(one.need)
        if (reading.get(slot) === one.read) reading.delete(slot)
        Deferred.doneUnsafe(one.read, how)
      }
    }

    const readOnce = (call: ReadonlyArray<Waiting>) => {
      const needs = call.map((one) => one.need)
      const asks = needs.map((need) => askOf(need, pages))
      let sent: number | undefined
      let taken = false
      return Effect.gen(function* () {
        sent = store.mark()
        const answer = yield* Effect.exit(workspace.getCollections(asks))
        if (Exit.isSuccess(answer)) store.read(asks, answer.value, yield* Clock.currentTimeMillis, sent)
        else store.failed(asks, sent)
        taken = true
        // Whoever waits hears why, as a failure, whatever broke.
        told(call, Exit.isSuccess(answer) ? Exit.void : Exit.fail(Cause.squash(answer.cause)))
        yield* after(needs, sent, Exit.isFailure(answer))
      }).pipe(
        // Cut short, as the store stops, or broken taking the answer in: what it asked shows as failed, and whoever waits
        // is told so, never left waiting on a read that is gone.
        Effect.onExit((exit) =>
          Exit.isSuccess(exit)
            ? Effect.void
            : Effect.sync(() => {
                if (!taken && sent !== undefined) store.failed(asks, sent)
                told(call, Exit.fail(Cause.squash(exit.cause)))
              }),
        ),
      )
    }

    /** What was gathered, cut short before it was asked, as the store stops: whoever waits on it is told so. */
    const dropped = Effect.sync(() => {
      if (!gathering) return
      const waiting = [...gathered.values()]
      gathered = new Map()
      gathering = false
      told(waiting, Exit.fail(Cause.squash(Cause.interrupt())))
    })

    /** The gathered needs asked, as many to a call as a call takes. */
    const asked = Effect.suspend(() => {
      const waiting = [...gathered.values()]
      gathered = new Map()
      gathering = false
      const calls: Array<typeof waiting> = []
      for (let at = 0; at < waiting.length; at += COLLECTIONS_AT_ONCE) {
        const call = waiting.slice(at, at + COLLECTIONS_AT_ONCE)
        for (const one of call) reading.set(slotOf(one.need), one.read)
        calls.push(call)
      }
      return Effect.forEach(calls, readOnce, { concurrency: 'unbounded', discard: true })
    })

    /** What is needed, gathered or joined to a read under way as it is asked: the reads whoever asked waits on. */
    const begin = (needs: ReadonlyArray<Need>): Effect.Effect<ReadonlySet<Deferred.Deferred<void, unknown>>> =>
      Effect.suspend(() => {
        const waits = new Set<Deferred.Deferred<void, unknown>>()
        let start = false
        for (const need of needs) {
          const slot = slotOf(need)
          const being = reading.get(slot)
          if (being !== undefined) {
            waits.add(being)
            continue
          }
          const waiting = gathered.get(slot)
          const read = waiting?.read ?? Deferred.makeUnsafe<void, unknown>()
          // Its newest part covers what moved in it.
          if (waiting === undefined || need.want === 'newest') gathered.set(slot, { need, read })
          if (!gathering) {
            gathering = true
            start = true
          }
          waits.add(read)
        }
        if (!start) return Effect.succeed(waits)
        return Effect.as(
          Effect.forkIn(
            Effect.onInterrupt(Effect.andThen(Effect.sleep(GATHER), asked), () => dropped),
            scope,
          ),
          waits,
        )
      })

    const load = (needs: ReadonlyArray<Need>): Effect.Effect<void, unknown> =>
      Effect.flatMap(begin(needs), (waits) => Effect.forEach(waits, Deferred.await, { discard: true }))

    return { load, ask: (needs) => Effect.asVoid(begin(needs)), busy: () => ({ gathering, reading: reading.size > 0 }) } satisfies Loader
  })
