import { type CollectionKey, collectionName, OBJECT_KINDS, refusalOf, refusedAs } from '@althar/contracts'
import { Cause, Clock, Effect, Exit, Fiber, Option, Semaphore, Stream } from 'effect'

import type { Kept } from '../kept/kept'
import type { Press } from '../store/presses'
import { makeStore, type Need, type Store } from '../store/store'
import type { Workspace } from './workspace'
import { askOf, makeLoader, type Pages } from './loader'

/*
 * What keeps the store current with its workspace (docs/plans/sync.md, 2.2): it opens on what was kept, watches the feed
 * from where the store stands, asking for the objects of every kind and the items of the threads screens hold, reads
 * what a collection held needs as it needs it, and holds each press until what it caused arrives.
 *
 * A screen holds a collection while it shows it (`hold`, `release`). What the store kept of it shows at once; what
 * it lacks, or missed, is read, gathered with what else is asked within the moment. A thread's items are followed while
 * held, the watch asking for them, and for a moment after the last screen lets them go, so a screen that comes back
 * finds them current (TanStack DB's `gcTime`); then the watch asks for them no more, and they are kept, out of date
 * from their next change, and catch up from there (`since`) when held again. Of the collections kept unheld, boards and
 * threads alike, the ones let go longest ago go first, past a number.
 */

/** How long a thread's items are followed after the last screen lets them go, in milliseconds. */
export const LET_GO = 5_000
/** How many collections are kept, unheld, before those let go longest ago go: threads' items and boards alike. */
export const KEPT_UNHELD = 16
/** How long the watch waits to start again when it ends or breaks, and a read that failed or changed nothing waits. */
export const AGAIN = 1_000
/** How long the store waits before keeping what changed (`Kept`). */
export const KEEP_AFTER = 2_000
/** The most threads a watch follows (`ObjectsWanted.threads`): past these, the rest catch up as they change. */
const FOLLOWED_AT_ONCE = 200

export interface Sync {
  readonly store: Store
  /** A screen holds a collection: done once what it lacked is read, or the read failed. */
  readonly hold: (key: CollectionKey) => Effect.Effect<void>
  /** A screen lets a collection go. */
  readonly release: (key: CollectionKey) => Effect.Effect<void>
  /**
   * A screen reaches the end of what is held: its next older page, done once read, or failed with why the workspace couldn't
   * read it, for the screen to say.
   */
  readonly older: (key: CollectionKey) => Effect.Effect<void, unknown>
  /**
   * Shows a press at once, before anything waits, and sends it where it is run: its answer is the send's own. It is let
   * go as what it caused arrives; taken back where the workspace refuses it by a code; and where the send fails otherwise, or
   * is interrupted, held until it is named or its time is out (store/presses.ts).
   */
  readonly press: <A, E, R>(press: Press, send: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>
  /** Whether reads are gathered or under way: what a test waits out. */
  readonly busy: () => { readonly gathering: boolean; readonly reading: boolean }
}

/**
 * Whether a send failed as the workspace's word that it took nothing: a code, but not one that says the connection under the
 * call closed, or that the workspace lost track of the command, which say nothing of whether it ran.
 */
const refusedByWorkspace = (cause: Cause.Cause<unknown>) => {
  const failure = Cause.findErrorOption(cause)
  if (Option.isNone(failure)) return false
  const error = failure.value
  return refusalOf(error) !== undefined && !refusedAs(error, 'ConnectionClosed') && !refusedAs(error, 'CommandRefused', 'outcome_unknown')
}

export const makeSync = (workspace: Workspace, options: { readonly kept?: Kept; readonly pages?: Pages } = {}) =>
  Effect.gen(function* () {
    const scope = yield* Effect.scope
    const store = makeStore()
    const { kept, pages } = options
    const state = kept === undefined ? undefined : yield* Effect.orElseSucceed(kept.read, () => undefined)
    if (state !== undefined) store.restore(state)
    // A kind the workspace works out anew is let go before anything is shown of it; and again each time the watch starts.
    const said = yield* Effect.orElseSucceed(workspace.projections, () => undefined)
    if (said !== undefined) store.projections(said)

    /** The threads followed though no screen holds them, each until its wait is out. */
    const lingering = new Map<string, Fiber.Fiber<void>>()
    let watch: Fiber.Fiber<void> | undefined
    let watchingFor: string | undefined
    /** One watch at once: what screens follow is watched for by one, the one before closed first. */
    const watching = Semaphore.makeUnsafe(1)
    let timer: Fiber.Fiber<void> | undefined
    /**
     * The collections whose last read failed, or left them needing what it asked, and when: asked again at once, a workspace
     * that can't answer, or answers in a way this client doesn't know, would be asked for ever. They wait a moment.
     */
    const stuck = new Map<string, number>()
    let again: Fiber.Fiber<void> | undefined
    /** Whether keeping what changed waits its moment. */
    let keeping = false

    const followed = () => {
      const threads = new Set<string>(lingering.keys())
      for (const key of store.holding()) if (key.of === 'items') threads.add(key.threadId)
      return [...threads].toSorted().slice(0, FOLLOWED_AT_ONCE)
    }

    /**
     * Everything held that isn't current asks the workspace, and what the presses that waited out their time need read again;
     * the next press to wait out its time is waited for; and what changed is kept.
     */
    const settle: Effect.Effect<void> = Effect.suspend(() =>
      Effect.gen(function* () {
        const now = yield* Clock.currentTimeMillis
        const needs: Array<Need> = []
        let waits = false
        const wanted = [...store.holding().flatMap((key) => store.needs(key) ?? []), ...store.checks()]
        for (const need of wanted) {
          const since = stuck.get(collectionName(need.key))
          if (since !== undefined && now - since < AGAIN) {
            waits = true
            continue
          }
          needs.push(need)
        }
        // Asked now, as they stand: what a read under way already asks waits for it. A read that fails shows as failed in
        // the store, and is asked again.
        if (needs.length > 0) yield* loader.ask(needs)
        if (waits && again === undefined)
          again = yield* Effect.forkIn(
            Effect.andThen(
              Effect.sleep(AGAIN),
              Effect.suspend(() => {
                again = undefined
                return settle
              }),
            ),
            scope,
          )
        yield* arm
        yield* keep
        if (watch === undefined) yield* rewatch
      }),
    )

    const loader = yield* makeLoader(
      workspace,
      store,
      (asked, sent, failed) =>
        Effect.gen(function* () {
          const now = yield* Clock.currentTimeMillis
          for (const need of asked) {
            const still = store.needs(need.key)
            const same = still !== undefined && JSON.stringify(askOf(still, pages)) === JSON.stringify(askOf(need, pages))
            if (failed || (same && !store.overtaken(need.key, sent))) {
              stuck.set(collectionName(need.key), now)
              if (!failed) store.stuck(need.key)
            } else stuck.delete(collectionName(need.key))
          }
          yield* settle
        }),
      pages,
    )

    /** What changed is kept a moment after, once for whatever changes meanwhile: all of it again where a write failed. */
    const keep = Effect.suspend(() => {
      if (kept === undefined || keeping || !store.unkept()) return Effect.void
      keeping = true
      return Effect.asVoid(
        Effect.forkIn(
          Effect.andThen(
            Effect.sleep(KEEP_AFTER),
            Effect.suspend(() => {
              keeping = false
              return Effect.catchCause(kept.write(store.keep()), () => Effect.sync(() => store.keepAgainWhole()))
            }),
          ),
          scope,
        ),
      )
    })

    /** Waits for the next press to wait out its time; then what it needs read again is asked. */
    const arm: Effect.Effect<void> = Effect.suspend(() => {
      const before = timer
      timer = undefined
      const next = store.nextWait()
      return Effect.gen(function* () {
        if (next !== undefined) {
          const now = yield* Clock.currentTimeMillis
          timer = yield* Effect.forkIn(
            Effect.gen(function* () {
              yield* Effect.sleep(Math.max(0, next - now))
              timer = undefined
              store.tick(yield* Clock.currentTimeMillis)
              yield* settle
            }),
            scope,
          )
        }
        if (before !== undefined) yield* Fiber.interrupt(before)
      })
    })

    /**
     * The feed, from where the store stands, until it ends or breaks; refused whole, the store starts over. The numbers
     * each kind is worked out by are read first, each time: a workspace upgraded since works a kind out anew, which is let go
     * before anything is heard of it.
     */
    const watchOnce = (threads: ReadonlyArray<string>) =>
      Effect.gen(function* () {
        const said = yield* Effect.orElseSucceed(workspace.projections, () => undefined)
        if (said !== undefined) store.projections(said)
        yield* settle
        const positions = store.positions()
        if (positions === null) return
        yield* Stream.runForEachArray(workspace.watchFrom(positions, { kinds: [...OBJECT_KINDS], threads }), (events) =>
          Effect.gen(function* () {
            store.heard(events, yield* Clock.currentTimeMillis)
            yield* settle
          }),
        ).pipe(
          Effect.catch((failure) =>
            refusedAs(failure, 'SnapshotRequired')
              ? Effect.andThen(
                  Effect.sync(() => store.startOver()),
                  settle,
                )
              : Effect.void,
          ),
        )
      })

    /** Watches for what screens follow now: the watch before is closed first, so none of its changes come after. */
    const rewatch: Effect.Effect<void> = Semaphore.withPermit(
      watching,
      Effect.gen(function* () {
        const threads = followed()
        const text = threads.join(' ')
        if (watch !== undefined && text === watchingFor) return
        if (store.positions() === null) return
        if (watch !== undefined) yield* Fiber.interrupt(watch)
        watchingFor = text
        store.watching(new Set(threads))
        watch = yield* Effect.forkIn(Effect.forever(Effect.andThen(watchOnce(threads), Effect.sleep(AGAIN))), scope)
      }),
    )

    /** Past the number kept unheld, the collections let go longest ago go: boards and threads alike, but the projects. */
    const prune = Effect.sync(() => {
      const unheld = store.kept().filter((key) => key.of !== 'projects' && !(key.of === 'items' && lingering.has(key.threadId)))
      for (const key of unheld.slice(0, Math.max(0, unheld.length - KEPT_UNHELD))) store.forget(key)
    })

    yield* Effect.addFinalizer(() => (kept === undefined || !store.unkept() ? Effect.void : Effect.ignore(kept.write(store.keep()))))
    yield* prune
    yield* rewatch

    const sync: Sync = {
      store,
      busy: loader.busy,
      hold: (key) =>
        Effect.gen(function* () {
          store.hold(key)
          if (key.of === 'items') {
            const waiting = lingering.get(key.threadId)
            lingering.delete(key.threadId)
            if (waiting !== undefined) yield* Fiber.interrupt(waiting)
            yield* rewatch
          }
          const need = store.needs(key)
          if (need === undefined) return
          // Its screen reads a failure from the store, which marks it.
          yield* Effect.ignore(loader.load([need]))
        }),
      release: (key) =>
        Effect.gen(function* () {
          store.release(key)
          if (store.holders(key) > 0) return
          if (key.of === 'items' && !lingering.has(key.threadId)) {
            const threadId = key.threadId
            lingering.set(
              threadId,
              yield* Effect.forkIn(
                Effect.gen(function* () {
                  yield* Effect.sleep(LET_GO)
                  lingering.delete(threadId)
                  yield* rewatch
                  yield* prune
                }),
                scope,
              ),
            )
          }
          yield* prune
        }),
      older: (key) =>
        Effect.suspend(() => {
          const need = store.older(key)
          return need === undefined ? Effect.void : loader.load([need])
        }),
      press: (press, send) =>
        Effect.uninterruptibleMask((restore) =>
          Effect.andThen(
            Effect.flatMap(Clock.currentTimeMillis, (now) => Effect.sync(() => store.press(press, now))),
            restore(send),
          ).pipe(
            Effect.onExit((exit) =>
              Effect.gen(function* () {
                const now = yield* Clock.currentTimeMillis
                if (Exit.isSuccess(exit)) store.answered(press.commandId, now)
                else if (refusedByWorkspace(exit.cause)) store.refused(press.commandId)
                else store.lost(press.commandId, now)
                yield* settle
              }),
            ),
          ),
        ),
    }
    return sync
  })
