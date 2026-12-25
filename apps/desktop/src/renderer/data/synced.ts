import { useCallback, useEffect, useMemo, useRef, useSyncExternalStore } from 'react'

import {
  type CardObject,
  type CollectionKey,
  collectionName,
  type HeardEvent,
  isKnownEvent,
  PAGE,
  refusedAs,
  type WatchEvent,
} from '@althar/contracts'
import {
  type Board,
  type HeldPart,
  type Workspace,
  type HomeScreen,
  type Kept,
  keptInMemory,
  makeSync,
  type Press,
  type Screens,
  screensOf,
  type Sync,
  type View,
} from '@althar/client-store'
import { Cause, Effect, Exit, Scope, Stream } from 'effect'

/*
 * The window's store (@althar/client-store, docs/plans/sync.md 2.4): what it keeps of its workspace, by kind and id, current
 * with it, for every screen that shows a board, Home or a thread. One a workspace connection: it reads what a screen holds
 * that it lacks, watches the workspace's logs from where it stands, with the objects each change moved, and holds each press
 * over what it shows until what the press caused arrives. A screen holds what it shows while it shows it (`useHeld`),
 * and reads its view (`useView`): what the store held shows at once, never empty before it is read.
 *
 * What else the window reads is TanStack Query's (data/reads.ts), kept current by the feed (data/feed.ts), which hears
 * the same changes as the store does, as it hears them (`heard`).
 *
 * Effect stays in here: a screen has promises and subscriptions.
 */

export interface Synced {
  /** Each screen's view of the store: a board, Home, a thread, cards by id, the presses held. */
  readonly screens: Screens
  /** Holds a collection while a screen shows it: settled once what it lacked is read, or the read failed. */
  readonly hold: (key: CollectionKey) => Promise<void>
  /** Lets a collection go: the store keeps it a while, and catches it up when it is held again. */
  readonly release: (key: CollectionKey) => void
  /** Reads the next older page of a collection held: settled once read. */
  readonly older: (key: CollectionKey) => Promise<void>
  /** Reads a collection the window will show soon, as a tab is pointed at: held until read, then let go, and kept. */
  readonly readAhead: (key: CollectionKey) => Promise<void>
  /**
   * Reads a collection a place the window opens on shows (`readAhead`): what it waits on before it shows, settled at
   * once where the store has it read already, kept from before, which it catches up behind the screen.
   */
  readonly opening: (key: CollectionKey) => Promise<void>
  /**
   * Shows a press at once over the store's objects (its `edits`) and sends it, under its command's id: answered with
   * what the call answers, or failing with the call's own failure, so a screen says it through `messageOf` and decides by
   * it through `refusedAs`. What it shows is held until what it caused arrives; taken back where the workspace refused it.
   */
  readonly press: <A>(press: Press, send: () => Promise<A>) => Promise<A>
  /** Why the last read of a collection failed, where it did: what a screen says of one held that shows as failed. */
  readonly why: (key: CollectionKey) => unknown
  /** Where the store stands in the workspace's order: the newest change it heard, or its first read, as of. */
  readonly cursor: () => number
  /** Calls `listener` each time the store has taken in what it heard, though nothing a screen reads moved. */
  readonly onHeard: (listener: () => void) => () => void
  /** Calls `listener` with each change of the workspace's logs as the store hears it, until the returned function is called. */
  readonly heard: (listener: (event: WatchEvent) => void) => () => void
  /** Calls `listener` each time the workspace refuses the watch whole, and the store starts over from a fresh read. */
  readonly refused: (listener: () => void) => () => void
  readonly stop: () => Promise<void>
}

/** Runs an effect and settles with its own failure, not Effect's wrapper around it. */
const settled = <A>(effect: Effect.Effect<A, unknown>): Promise<A> =>
  Effect.runPromiseExit(effect).then((exit) => {
    if (Exit.isSuccess(exit)) return exit.value
    throw Cause.squash(exit.cause)
  })

/**
 * What each workspace's store keeps, by the workspace, for as long as the page lives: one connected again opens on it. A reload is a
 * new page, which starts with none, so it holds one for each workspace this page has been connected to, most often just one.
 */
const keptBy = new Map<string, Kept>()

/** The store kept for a workspace, in memory: kept on disk across reloads (IndexedDB) is for later. */
export const keptFor = (workspaceId: string): Kept => {
  const found = keptBy.get(workspaceId)
  if (found !== undefined) return found
  const made = keptInMemory()
  keptBy.set(workspaceId, made)
  return made
}

/**
 * A workspace whose watch is heard as the store hears it, which the window's other reads follow, and whose reads that fail
 * are kept by what they read, for a screen to say why: the store only marks them failed.
 */
const tapped = (workspace: Workspace) => {
  const listeners = new Set<(event: WatchEvent) => void>()
  const refusals = new Set<() => void>()
  const failures = new Map<string, unknown>()
  const tell = (event: HeardEvent) => {
    if (!isKnownEvent(event)) return
    for (const listener of listeners) listener(event)
  }
  const heard: Workspace = {
    ...workspace,
    getCollections: (asks) =>
      workspace.getCollections(asks).pipe(
        Effect.tapCause((cause) =>
          Effect.sync(() => {
            for (const ask of asks) failures.set(collectionName(ask.key), Cause.squash(cause))
          }),
        ),
        Effect.tap(() =>
          Effect.sync(() => {
            for (const ask of asks) failures.delete(collectionName(ask.key))
          }),
        ),
      ),
    watchFrom: (positions, objects) =>
      workspace.watchFrom(positions, objects).pipe(
        Stream.tap((event) => Effect.sync(() => tell(event))),
        Stream.tapError((failure) =>
          Effect.sync(() => {
            if (refusedAs(failure, 'SnapshotRequired')) for (const listener of refusals) listener()
          }),
        ),
      ),
  }
  return { heard, listeners, refusals, failures }
}

/** The store as the window has it: promises and subscriptions, over the store's driver in its scope. */
const syncedOf = (sync: Sync, scope: Scope.Closeable, tap: ReturnType<typeof tapped>): Synced => {
  const hold = (key: CollectionKey) => settled(sync.hold(key))
  const release = (key: CollectionKey) => void Effect.runFork(sync.release(key))
  const readAhead = (key: CollectionKey) => hold(key).finally(() => release(key))
  return {
    screens: screensOf(sync.store),
    hold,
    release,
    older: (key) => settled(sync.older(key)),
    readAhead,
    opening: (key) => {
      const kept = sync.store.getSnapshot().collections.get(collectionName(key))?.read === true
      const reading = readAhead(key)
      return kept ? Promise.resolve() : reading
    },
    press: (press, send) => settled(sync.press(press, Effect.tryPromise({ try: send, catch: (failure) => failure }))),
    why: (key) => tap.failures.get(collectionName(key)),
    cursor: () => sync.store.cursor(),
    onHeard: (listener) => sync.store.onHeard(listener),
    heard: (listener) => {
      tap.listeners.add(listener)
      return () => void tap.listeners.delete(listener)
    },
    refused: (listener) => {
      tap.refusals.add(listener)
      return () => void tap.refusals.delete(listener)
    },
    stop: () => {
      tap.listeners.clear()
      tap.refusals.clear()
      return Effect.runPromise(Scope.close(scope, Exit.void))
    },
  }
}

/**
 * How the window's store is made: kept where the workspace's is, and a thread's items read as many to a page as a thread's
 * read has always given (`PAGE`), so scrolling back reads as often as it did.
 */
const optionsOf = (kept: Kept | undefined) => ({ pages: { items: PAGE }, ...(kept === undefined ? {} : { kept }) })

/** Starts the window's store on a workspace, in a scope of its own, until `stop`. */
export const startSync = async (workspace: Workspace, kept?: Kept): Promise<Synced> => {
  const tap = tapped(workspace)
  const scope = await Effect.runPromise(Scope.make())
  const sync = await Effect.runPromise(
    makeSync(tap.heard, optionsOf(kept)).pipe(
      Scope.provide(scope),
      Effect.onError(() => Scope.close(scope, Exit.void)),
    ),
  )
  return syncedOf(sync, scope, tap)
}

/** Starts a store at once, on a workspace that answers at once, as a test's does. */
export const startSyncNow = (workspace: Workspace, kept?: Kept): Synced => {
  const tap = tapped(workspace)
  const scope = Effect.runSync(Scope.make())
  const sync = Effect.runSync(makeSync(tap.heard, optionsOf(kept)).pipe(Scope.provide(scope)))
  return syncedOf(sync, scope, tap)
}

/** Once a press is let go, what caused it arrived or it was taken back: a card as the workspace then has it, if the store holds it. */
export const settledCard = (synced: Pick<Synced, 'screens'>, commandId: string, id: string): Promise<CardObject | undefined> =>
  new Promise((resolve) => {
    const held = synced.screens.pressesHeld()
    const card = () => synced.screens.cardsById([id]).getSnapshot()[0]
    if (!held.getSnapshot().has(commandId)) return resolve(card())
    const stop = held.subscribe(() => {
      if (held.getSnapshot().has(commandId)) return
      stop()
      resolve(card())
    })
  })

/** How long what is read beside the store waits for it at most: past it, each shows as it has it. */
const CATCH_UP = 2_000

/**
 * Once the store holds a collection read, as current as the changes it heard, and has heard as far as a read beside it
 * was made (`cursor`, the read's place in the workspace's order), or its read failed: what is read beside it, as a thread's
 * head, waits for this, so the two show as of one moment. Given up as `signal` says the wait is for nothing now, as the
 * screen went to another thread or is gone, and after a while all the same.
 */
export const caughtUp = (
  synced: Pick<Synced, 'cursor' | 'onHeard'>,
  view: View<{ readonly held: HeldPart }>,
  { cursor, signal }: { readonly cursor: number; readonly signal?: AbortSignal },
): Promise<void> =>
  new Promise((resolve) => {
    const now = () => {
      const { held } = view.getSnapshot()
      return (held.read && !held.stale && synced.cursor() >= cursor) || held.failed || held.missing
    }
    if (now() || signal?.aborted === true) return resolve()
    const done = () => {
      stopView()
      stopHeard()
      clearTimeout(bound)
      signal?.removeEventListener('abort', done)
      resolve()
    }
    const check = () => {
      if (now()) done()
    }
    const stopView = view.subscribe(check)
    const stopHeard = synced.onHeard(check)
    const bound = setTimeout(done, CATCH_UP)
    signal?.addEventListener('abort', done)
  })

/**
 * Holds collections while the screen that calls it shows, each read if the store lacks it and followed while held, and
 * lets them go as it goes or holds others. None for a screen that holds nothing yet.
 */
export const useHeld = (synced: Synced, ...keys: ReadonlyArray<CollectionKey | null>) => {
  const held = keys.filter((key): key is CollectionKey => key !== null)
  const names = held.map(collectionName).join(' ')
  // The same keys while their names are: held once, however often the screen draws.
  // oxlint-disable-next-line react-hooks/exhaustive-deps -- `names` says the keys
  const kept = useMemo(() => held, [names])
  useEffect(() => {
    for (const key of kept) void synced.hold(key).catch(() => undefined)
    return () => {
      for (const key of kept) synced.release(key)
    }
  }, [synced, kept])
}

/**
 * What a screen reads of the store, drawn again only when it changes (`screensOf`), or, given `same`, only when it
 * changes as the screen draws it.
 */
export const useView = <A>(view: View<A>, same?: (shown: A, now: A) => boolean): A => {
  const shown = useRef<A | undefined>(undefined)
  const snapshot = useCallback(() => {
    const now = view.getSnapshot()
    if (same !== undefined && shown.current !== undefined && same(shown.current, now)) return shown.current
    shown.current = now
    return now
  }, [view, same])
  return useSyncExternalStore(view.subscribe, snapshot)
}

/** The same objects, in the same order. */
const sameObjects = <A>(a: ReadonlyArray<A>, b: ReadonlyArray<A>) => a.length === b.length && a.every((one, at) => one === b[at])

/**
 * How much of a collection is held, alike but for being out of date, which no screen draws: marked as a change
 * arrives, it is read again in a moment, and the screen draws what that read brings.
 */
const sameStanding = (a: HeldPart, b: HeldPart) =>
  a.read === b.read && a.whole === b.whole && a.failed === b.failed && a.missing === b.missing

/** A board drawn alike: its cards, its settled count and how much of each part is held. */
export const sameBoard = (a: Board, b: Board) =>
  a.own === b.own &&
  a.settledTotal === b.settledTotal &&
  sameStanding(a.openHeld, b.openHeld) &&
  sameStanding(a.settledHeld, b.settledHeld) &&
  sameObjects(a.open, b.open) &&
  sameObjects(a.settled, b.settled)

/** Home drawn alike: its cards, its calls and how much of it is held. */
export const sameHome = (a: HomeScreen, b: HomeScreen) =>
  sameStanding(a.held, b.held) &&
  sameObjects(a.cards, b.cards) &&
  a.calls.length === b.calls.length &&
  a.calls.every((one, at) => one.card === b.calls[at]?.card && one.call === b.calls[at]?.call)
