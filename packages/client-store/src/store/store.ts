import {
  type CardObject,
  type CollectionAsk,
  type CollectionKey,
  collectionName,
  type CollectionPlace,
  type CollectionsRead,
  collectionsOf,
  collectionsTouched,
  comparePlaces,
  type FeedPosition,
  type FeedPositions,
  type HeardEvent,
  type ItemObject,
  memberKind,
  OBJECT_KINDS,
  placeIn,
  type ProjectObject,
} from '@althar/contracts'

import { furtherBack, type Held, heldOf, makePlacement } from './collections'
import { type KeptObject, keyOf, makeSynced, type Moved, type Parent } from './objects'
import { caughtUp, type Edit, editKey, type Holding, type Press, type Said, shown, WAITS, waitedOut } from './presses'
import { type CollectionView, EMPTY, type Snapshot } from './snapshot'

/*
 * The client's store (docs/plans/sync.md, "One store for every client"): the objects as the workspace said them, by kind
 * and id; the collections screens hold, each knowing how much of itself it holds and as of where; the presses held; and
 * where it stands in each of the workspace's logs. A screen reads it at one moment (`getSnapshot`) and hears when it moves
 * (`subscribe`), as React's `useSyncExternalStore` reads a store.
 *
 * Everything the workspace says goes in whole, in one update: a batch of the feed (`heard`), with its objects, the changes
 * it couldn't send objects for marking what they touched out of date, a log the workspace can't go on with truncating its
 * collections, and each press whose cause arrived letting go in the same update; a read of collections (`read`), each
 * part read taking the place of what was held there. Nothing here waits or reads a clock: what drives it
 * (sync/driver.ts) says the time where it matters.
 *
 * TanStack DB keeps its collections the same way (its `CollectionStateManager`, MIT, Copyright (c) 2025 Kyle Mathews):
 * synced rows under the optimistic ones worked out from them, a sync transaction applied whole, a truncate that keeps
 * what is pressed and shows the rows read again in the update that brings them, and a settled press held while the
 * sync that confirms it is on its way, so both show together. The code here is this store's own.
 */

/** The number each kind of object is worked out by, as the workspace said it (`ConnectionInfo.projections`). */
export type Projections = Readonly<Record<string, number>>

/** What a collection needs from the workspace: its newest part, an older page, or what moved in it since it was current. */
export type Need =
  | { readonly key: CollectionKey; readonly want: 'newest' }
  | { readonly key: CollectionKey; readonly want: 'older'; readonly before: CollectionPlace }
  | { readonly key: CollectionKey; readonly want: 'since'; readonly cursor: number; readonly version: number | null }

/** An object as kept between runs, with where it holds for. */
export interface KeptEntry {
  readonly object: KeptObject
  readonly holds: number
}

/** A collection as kept between runs: how much of it was held, and as of where. */
export interface KeptCollection {
  readonly key: CollectionKey
  readonly from: CollectionPlace | null
  readonly version: number | null
  readonly log: string | null
  readonly asOf: number
  readonly staleFrom: number | null
}

/** What the store keeps between runs (kept/kept.ts): where it stood, and what it held there. */
export interface KeptState {
  readonly positions: FeedPositions | null
  readonly cursor: number
  readonly projections: Projections
  readonly objects: ReadonlyArray<KeptEntry>
  readonly collections: ReadonlyArray<KeptCollection>
}

/**
 * What changed of what the store keeps since it was last kept (`keep`): where it stands, and the objects and
 * collections put or gone since, by key and by name. Whole, these are all of it, in place of what was kept: the first
 * time, and after a write that failed.
 */
export interface KeptChanges {
  readonly whole: boolean
  readonly positions: FeedPositions | null
  readonly cursor: number
  readonly projections: Projections
  readonly objects: ReadonlyArray<KeptEntry>
  readonly objectsGone: ReadonlyArray<string>
  readonly collections: ReadonlyArray<KeptCollection>
  readonly collectionsGone: ReadonlyArray<string>
}

/** How many changes the store remembers it couldn't keep collections current through, for a read that lands behind them. */
const REMEMBERED = 4_096

type Range = Extract<CollectionsRead['collections'][number], { _tag: 'Range' }>
type Changes = Extract<CollectionsRead['collections'][number], { _tag: 'Changes' }>
type Changed = Extract<HeardEvent, { _tag: 'Changed' }>
type Restart = Extract<HeardEvent, { _tag: 'SnapshotRequired' }>

const parentFor = (key: CollectionKey): Parent =>
  key.of === 'items' ? { threadId: key.threadId } : key.of === 'projects' ? 'projects' : { projectId: key.projectId }

const kindOfKey = (key: string) => key.slice(0, key.indexOf(':'))
const idOfKey = (key: string) => key.slice(key.indexOf(':') + 1)

const namesOfObject = (object: KeptObject) => collectionsOf(object).map(({ key }) => collectionName(key))

export type Store = ReturnType<typeof makeStore>

export const makeStore = () => {
  const synced = makeSynced()
  const held = new Map<string, Held>()
  const placement = makePlacement()
  /** Where each object shown is placed, by key: the collections and places it was put in. */
  const placedOf = new Map<string, ReadonlyArray<{ readonly name: string; readonly place: CollectionPlace }>>()
  /** The thread each item shown is in, by key. */
  const threadOf = new Map<string, string>()
  const holdings = new Map<string, Holding>()
  /** How many presses held change each object, by key. */
  const pressed = new Map<string, number>()
  const positions = new Map<string, Omit<FeedPosition, 'log'>>()
  let workspaceId: string | null = null
  /** The newest change the feed brought, or a read said the workspace stood at as the store took its place from it. */
  let cursor = 0
  /** The threads whose items the watch the store hears from sends: the rest are marked out of date as they change. */
  let watched: ReadonlySet<string> = new Set()
  /** The changes it couldn't keep collections current through, by cursor, the newest last, from `rememberedFrom` on. */
  let touches: Array<{ readonly cursor: number; readonly names: ReadonlyArray<string> }> = []
  let rememberedFrom = 0
  let projections: Projections = {}
  /** Counts the collections let go, in the order they were: which was let go longest ago. */
  let letGoes = 0
  /** Counts the reads asked and the logs restarted, in the order they were: which came first. */
  let marks = 0
  /** The reads under way, by mark, with where the feed stood as each was asked: none lands older than that. */
  const inFlight = new Map<number, number>()
  /** How far what was said gone is forgotten: no read that lands can be older. */
  let pruned = 0
  /** The collections the workspace has none of, by name: a change that touches one has it read again. */
  const missing = new Set<string>()

  // What changed since it was last kept: all of it, until it is kept once or put back from what was.
  let keepWhole = true
  let unkeptStanding = true
  const unkeptObjects = new Set<string>()
  const unkeptCollections = new Set<string>()
  /** Each collection as it was last kept, so that one shown again, or held as it was, isn't written again. */
  const keptAs = new Map<string, KeptCollection>()

  let snapshot: Snapshot = EMPTY
  const listeners = new Set<() => void>()
  /** Who waits for the store to go on in the feed, whatever it moves. */
  const heardListeners = new Set<() => void>()

  // What moved in the update under way.
  let moved: Moved = new Set()
  let dirty = new Set<string>()
  let pressesMoved = false

  /** Whether the feed sends what moves a collection, where it sends objects at all. */
  const covers = (key: CollectionKey) => key.of !== 'items' || watched.has(key.threadId)

  /** Whether the watch follows every thread a change can move the items of: its own, and its project's coordinator's. */
  const followsAll = (event: Changed) =>
    (event.threadId === null || watched.has(event.threadId)) &&
    synced.coordinatorsOf(event.projectId).every((threadId) => watched.has(threadId))

  const collection = (key: CollectionKey) => {
    const name = collectionName(key)
    let one = held.get(name)
    if (one === undefined) held.set(name, (one = heldOf(key)))
    return one
  }

  /** The log whose changes move a collection: a thread's project's, or the workspace's for a thread of none. */
  const logOf = (one: Held) =>
    one.key.of === 'items' ? (one.log ?? workspaceId) : one.key.of === 'projects' ? workspaceId : one.key.projectId

  /** Out of date from a change it missed, where it held what was before it. */
  const outOfDate = (one: Held, at: number) => {
    if (one.from === undefined || one.staleFrom !== null || at <= one.asOf) return
    one.staleFrom = at
    dirty.add(one.name)
  }

  /** What was held of a collection goes: it is read afresh, and shows its outline meanwhile. */
  const unread = (one: Held) => {
    one.from = undefined
    one.staleFrom = null
    one.truncated = null
    one.version = null
    dirty.add(one.name)
  }

  const found = (one: Held) => {
    if (!one.missing) return
    one.missing = false
    missing.delete(one.name)
    dirty.add(one.name)
  }

  /** A read of it failed, or answered what this client can't use, or left it needing what it asked. */
  const failing = (key: CollectionKey) => {
    const one = held.get(collectionName(key))
    if (one === undefined || one.failed) return
    one.failed = true
    dirty.add(one.name)
  }

  /**
   * A read that lands behind the feed: of the changes between that the feed couldn't keep it current through, the first
   * leaves it out of date; where the store remembers none so far back, it is out of date from just after the read.
   */
  const behind = (one: Held, at: number) => {
    if (at >= cursor) return false
    const first = at + 1 < rememberedFrom ? at + 1 : touches.find((touch) => touch.cursor > at && touch.names.includes(one.name))?.cursor
    if (first === undefined) return false
    one.staleFrom = first
    dirty.add(one.name)
    return true
  }

  /**
   * What a collection needs: its newest part where none is read, or its log restarted; what it missed, where it is out of
   * date or a press waits to see it read again; else nothing, nor for one the workspace has none of.
   */
  const needsOf = (one: Held): Need | undefined => {
    const { key } = one
    if (one.missing) return undefined
    if (one.from === undefined || one.truncated !== null) return { key, want: 'newest' }
    if (one.staleFrom === null && one.readAfter > one.checkAfter) return undefined
    const from = one.staleFrom ?? one.asOf + 1
    return key.of === 'items' ? { key, want: 'since', cursor: from - 1, version: one.version } : { key, want: 'newest' }
  }

  const takeBack = (commandId: string) => {
    const holding = holdings.get(commandId)
    if (holding === undefined) return
    holdings.delete(commandId)
    for (const edit of holding.press.edits) {
      const key = editKey(edit)
      const count = (pressed.get(key) ?? 1) - 1
      if (count <= 0) pressed.delete(key)
      else pressed.set(key, count)
      moved.add(key)
    }
    pressesMoved = true
  }

  /** The collections a press shows in: where each object it changes is, as synced and as shown, and where what it made goes. */
  const namesOfPress = (press: Press) => {
    const names = new Set<string>()
    for (const edit of press.edits) {
      const was = synced.get(editKey(edit))
      for (const object of [was, edit.to(was), edit.made === undefined ? undefined : edit.to(undefined)])
        if (object != null) for (const name of namesOfObject(object)) names.add(name)
    }
    return names
  }

  /** Whether each collection held of these is current through a change, or shows nothing yet. */
  const currentThrough = (names: ReadonlyArray<string>, at: number) =>
    names.every((name) => {
      const one = held.get(name)
      return one === undefined || one.from === undefined || one.staleFrom === null || one.staleFrom > at
    })

  /** Whether the workspace's own of what a press made is here, as new as the change at `at` that named the press (presses.ts). */
  const madeHere = (edit: Edit, holding: Holding, at: number) => {
    const made = edit.to(undefined)
    if (made === null) return true
    const names = namesOfObject(made)
    for (const key of holding.caused) {
      const object = synced.get(key)
      if (object !== undefined && object.kind === made.kind && namesOfObject(object).some((name) => names.includes(name))) return true
    }
    if (edit.made === undefined || edit.made === true) return currentThrough(names, at)
    const { madeAs } = edit.made
    // Shown nowhere yet: nothing shows it in the workspace's own place either.
    if (names.every((name) => held.get(name)?.from === undefined)) return true
    return collectionsOf(made).some(({ key }) =>
      [...synced.under(parentFor(key))].some((one) => {
        const object = synced.get(one)
        return object !== undefined && madeAs(object) && (synced.madeAt(one) ?? 0) >= at
      }),
    )
  }

  const said: Said = { madeAt: synced.madeAt, object: synced.get, madeHere }

  /**
   * A press that waited out its time without its cause arriving: each collection held that it shows in is marked out of
   * date and read again, and it goes in the update that brings that read. One shown in none goes now.
   */
  const check = (commandId: string, holding: Holding, now: number) => {
    const names = [...namesOfPress(holding.press)].filter((name) => held.get(name)?.from !== undefined)
    if (names.length === 0) return takeBack(commandId)
    for (const name of names) {
      const one = held.get(name) as Held
      one.checkAfter = Math.max(one.checkAfter, marks)
      if (one.staleFrom !== null) continue
      one.staleFrom = one.asOf + 1
      dirty.add(name)
    }
    holding.standing = { at: 'checking', after: marks, names, since: now }
  }

  /** Whether each collection a press waits to see read again was read by a read asked since, or shows nothing now. */
  const checked = (standing: Extract<Holding['standing'], { at: 'checking' }>) =>
    standing.names.every((name) => {
      const one = held.get(name)
      return one === undefined || one.from === undefined || one.readAfter > standing.after
    })

  /** Lets go each press whose cause arrived, or whose collections were read again once its time was out. */
  const letGo = (now: number) => {
    for (const [commandId, holding] of holdings) {
      if (caughtUp(holding, said)) takeBack(commandId)
      else if (holding.standing.at === 'checking') {
        if (checked(holding.standing) || waitedOut(holding, now)) takeBack(commandId)
      } else if (waitedOut(holding, now)) check(commandId, holding, now)
    }
  }

  const changed = (event: Changed, now: number) => {
    const position = positions.get(event.log)
    if (position !== undefined) {
      // The one where the store stands, heard again from a watch begun there: passed over.
      if (event.sequence === position.sequence && event.checkpoint === position.checkpoint) return
      // Any but the one after: the log went on without the store, or back under it, or is another history at the same
      // place. Its collections are read again from that change, as where the workspace says it can't go on with the log.
      if (event.sequence !== position.sequence + 1)
        return restart({
          _tag: 'SnapshotRequired',
          log: event.log,
          why: event.sequence > position.sequence ? 'moved' : 'mismatch',
          position: { log: event.log, sequence: event.sequence, checkpoint: event.checkpoint },
        })
    }
    positions.set(event.log, { sequence: event.sequence, checkpoint: event.checkpoint })
    unkeptStanding = true
    cursor = Math.max(cursor, event.cursor)
    for (const object of event.objects ?? []) synced.put(object, moved, Math.max(object.at, event.cursor))
    if (event.command !== undefined) {
      const holding = holdings.get(event.command)
      if (holding !== undefined) {
        for (const object of event.objects ?? []) holding.caused.add(keyOf(object))
        if (holding.standing.at !== 'named') holding.standing = { at: 'named', cursor: event.cursor, since: now }
      }
    }
    // What it touched that no object it came with says: all of it where it came with none (the workspace couldn't tell, or
    // sent none of what was asked); with objects, only a thread's items the watch doesn't follow, worked out only where
    // it may touch one.
    const sent = event.objects !== undefined
    const touched = !sent || !followsAll(event) || missing.size > 0 ? collectionsTouched(event, synced.coordinatorsOf) : []
    const missed = touched.filter((key) => !sent || !covers(key))
    // A change to the thread itself can move its conversation's version, which no object says.
    if (event.aggregateType === 'thread') missed.push({ of: 'items', threadId: event.aggregateId })
    const names = [...new Set(missed.map(collectionName))]
    if (names.length > 0) {
      touches.push({ cursor: event.cursor, names })
      if (touches.length > REMEMBERED) rememberedFrom = (touches.shift()?.cursor ?? 0) + 1
    }
    for (const name of names) {
      const one = held.get(name)
      if (one !== undefined) outOfDate(one, event.cursor)
    }
    // One the workspace had none of may be there now.
    if (missing.size > 0)
      for (const key of touched) {
        const one = held.get(collectionName(key))
        if (one !== undefined) found(one)
      }
  }

  /**
   * A log the workspace can't go on with from where the store stood: each collection it moves shows what it held, out of date,
   * until its newest part is read again, which takes the place of all of it. One from another database may be of an
   * order gone back: every collection is read again, and what the store remembers by the order goes.
   */
  const restart = (event: Restart) => {
    if (event.position === null) positions.delete(event.log)
    else positions.set(event.log, { sequence: event.position.sequence, checkpoint: event.position.checkpoint })
    unkeptStanding = true
    truncate(event.why === 'elsewhere' ? undefined : event.log)
  }

  /** Truncates the collections a log moves; every one, where the order itself may have gone back (no log). */
  const truncate = (log: string | undefined) => {
    marks += 1
    if (log === undefined) {
      cursor = 0
      touches = []
      rememberedFrom = 0
      pruned = 0
      synced.forgetOrder()
    }
    for (const one of held.values()) {
      // The projects count each project's settled cards, which the log moves; a thread not read yet may be of the log.
      const moves = log === undefined || one.key.of === 'projects' || logOf(one) === log || (one.from === undefined && one.log === null)
      if (!moves) continue
      // Read before, or being read: a read asked before now can't stand for what the log missed.
      one.truncated = { after: marks }
      if (one.from !== undefined && one.staleFrom === null) one.staleFrom = one.asOf + 1
      if (log === undefined) one.asOf = 0
      found(one)
      dirty.add(one.name)
    }
  }

  /** A part of a collection read: it takes the place of what was held there, and what it no longer has goes. */
  const range = (ask: CollectionAsk, read: Range, at: number, mark: number) => {
    const one = held.get(collectionName(ask.key))
    // Forgotten while it was read.
    if (one === undefined) return
    const newest = ask.before === undefined
    if (!newest && (one.from === undefined || one.truncated !== null || read.version !== one.version)) {
      // An older page of what is held no more, or of another version: what it needs is its newest.
      if (one.from !== undefined && read.version !== one.version) unread(one)
      return
    }
    if (newest && one.truncated !== null) {
      // Asked before the log restarted: it can't stand for what the log missed.
      if (mark <= one.truncated.after) return
      // Read again whole: what it held goes as what it holds now arrives, but what the feed brought since the read.
      for (const key of Array.from(synced.under(parentFor(ask.key)))) {
        const object = synced.get(key)
        if (object === undefined || placeIn(ask.key, object) === undefined) continue
        if ((synced.heardAt(key) ?? 0) <= at) synced.let(key, moved)
      }
      one.from = undefined
      one.truncated = null
      one.asOf = 0
    }
    if (one.from !== undefined && read.version !== one.version) unread(one)
    const movedOn = one.from === undefined || at > one.asOf
    const afresh = one.from === undefined || read.restarted !== undefined || one.staleFrom !== null
    for (const member of read.members) synced.put(member, moved, Math.max(member.at, at))
    // What the part read no longer has, where it holds for no later than the read, goes.
    const kept = new Set(read.members.map(keyOf))
    for (const key of Array.from(synced.under(parentFor(ask.key)))) {
      const object = synced.get(key)
      if (kept.has(key) || object === undefined) continue
      const place = placeIn(ask.key, object)
      if (place === undefined) continue
      if (read.from !== null && comparePlaces(place, read.from) < 0) continue
      if (ask.before !== undefined && comparePlaces(place, ask.before) >= 0) continue
      synced.drop(key, at, moved)
    }
    one.from = (newest && afresh) || one.from === undefined ? read.from : furtherBack(one.from, read.from)
    one.version = read.version
    one.log = read.log
    one.failed = false
    found(one)
    if (newest) {
      one.staleFrom = null
      one.asOf = Math.max(one.asOf, at)
      one.readAfter = Math.max(one.readAfter, mark)
      if (behind(one, at) && movedOn) one.behindAfter = mark
    }
    dirty.add(one.name)
  }

  /** What moved in a collection since it was current: each member as it is now, and it is current again. */
  const caughtUpTo = (ask: CollectionAsk, read: Changes, at: number, mark: number) => {
    const one = held.get(collectionName(ask.key))
    // Let go or truncated meanwhile: what it needs is its newest.
    if (one === undefined || one.from === undefined || one.truncated !== null) return
    if (read.version !== one.version) {
      unread(one)
      return
    }
    for (const member of read.members) synced.put(member, moved, Math.max(member.at, at))
    const movedOn = at > one.asOf
    one.staleFrom = null
    one.asOf = Math.max(one.asOf, at)
    one.readAfter = Math.max(one.readAfter, mark)
    one.failed = false
    if (behind(one, at) && movedOn) one.behindAfter = mark
    dirty.add(one.name)
  }

  /**
   * The workspace has no such thread or project: what was held of it goes, and it shows as not read, asked again only once a
   * screen holds it anew or a change touches it. Never as empty: an empty one is one the workspace has.
   */
  const notFound = (ask: CollectionAsk, at: number, mark: number) => {
    const one = held.get(collectionName(ask.key))
    if (one === undefined) return
    // An older page of one gone: its newest read says so.
    if (ask.before !== undefined) return unread(one)
    if (one.truncated !== null && mark <= one.truncated.after) return
    for (const key of Array.from(synced.under(parentFor(ask.key)))) {
      const object = synced.get(key)
      if (object !== undefined && placeIn(ask.key, object) !== undefined) synced.drop(key, at, moved)
    }
    unread(one)
    one.missing = true
    missing.add(one.name)
    one.failed = false
    one.readAfter = Math.max(one.readAfter, mark)
  }

  /** The update made: what is shown worked out again where it moved, the snapshot made anew where it changed, and told. */
  const commit = () => {
    const keys = moved
    const names = dirty
    const pressesChanged = pressesMoved
    moved = new Set()
    dirty = new Set()
    pressesMoved = false
    // What was said gone is forgotten as far as no read under way can land older.
    let floor = cursor
    for (const at of inFlight.values()) floor = Math.min(floor, at)
    if (floor > pruned) {
      synced.prune(floor + 1)
      pruned = floor
    }
    if (keys.size === 0 && names.size === 0 && !pressesChanged) return
    for (const key of keys) unkeptObjects.add(key)
    for (const name of names) {
      const one = held.get(name)
      if (sameKept(keptAs.get(name), one === undefined ? undefined : keptOf(one))) unkeptCollections.delete(name)
      else unkeptCollections.add(name)
    }

    // Each map is copied once, the first time it changes in the update, and a thread's items the same.
    let cards = snapshot.cards as Map<string, CardObject>
    let projects = snapshot.projects as Map<string, ProjectObject>
    let items = snapshot.items as Map<string, ReadonlyMap<string, ItemObject>>
    let collections = snapshot.collections as Map<string, CollectionView>
    const copied = new Set<string>()
    const writable = <A>(map: Map<string, A>, name: string) => {
      if (copied.has(name)) return map
      copied.add(name)
      return new Map(map)
    }
    const thread = (threadId: string) => {
      items = writable(items, 'items')
      if (!copied.has(`thread:${threadId}`)) {
        copied.add(`thread:${threadId}`)
        items.set(threadId, new Map(items.get(threadId) ?? []))
      }
      return items.get(threadId) as Map<string, ItemObject>
    }
    const shownNow = (key: string) => {
      const kind = kindOfKey(key)
      const id = idOfKey(key)
      return kind === 'card' ? cards.get(id) : kind === 'project' ? projects.get(id) : items.get(threadOf.get(key) ?? '')?.get(id)
    }

    for (const key of keys) {
      const kind = kindOfKey(key)
      const id = idOfKey(key)
      const next = pressed.has(key) ? shown(key, synced.get(key), holdings.values()) : synced.get(key)
      if (next === shownNow(key)) continue
      if (kind === 'card') {
        cards = writable(cards, 'cards')
        if (next?.kind === 'card') cards.set(id, next)
        else cards.delete(id)
      } else if (kind === 'project') {
        projects = writable(projects, 'projects')
        if (next?.kind === 'project') projects.set(id, next)
        else projects.delete(id)
      } else {
        const was = threadOf.get(key)
        if (was !== undefined && (next?.kind !== 'item' || next.threadId !== was)) {
          thread(was).delete(id)
          threadOf.delete(key)
        }
        if (next?.kind === 'item') {
          thread(next.threadId).set(id, next)
          threadOf.set(key, next.threadId)
        }
      }
      for (const { name, place } of placedOf.get(key) ?? []) {
        placement.remove(name, { place, key })
        names.add(name)
      }
      const places = next === undefined ? [] : collectionsOf(next).map((one) => ({ name: collectionName(one.key), place: one.place }))
      for (const { name, place } of places) {
        placement.add(name, { place, key })
        names.add(name)
      }
      if (places.length === 0) placedOf.delete(key)
      else placedOf.set(key, places)
    }
    for (const name of copied) {
      const threadId = name.startsWith('thread:') ? name.slice('thread:'.length) : undefined
      if (threadId !== undefined && items.get(threadId)?.size === 0) items.delete(threadId)
    }

    for (const name of names) {
      const one = held.get(name)
      if (one === undefined) {
        if (collections.has(name)) {
          collections = writable(collections, 'collections')
          collections.delete(name)
        }
        continue
      }
      const view: CollectionView = {
        key: one.key,
        members:
          one.from === undefined
            ? []
            : placement.from(name, one.from).flatMap((placed) => {
                const object = shownNow(placed.key)
                return object === undefined ? [] : [object]
              }),
        from: one.from,
        read: one.from !== undefined,
        whole: one.from === null,
        stale: one.staleFrom !== null,
        failed: one.failed,
        missing: one.missing,
        version: one.version,
      }
      const before = collections.get(name)
      if (before !== undefined && alike(before, view)) continue
      collections = writable(collections, 'collections')
      collections.set(name, view)
    }

    const presses = pressesChanged ? [...holdings.keys()] : snapshot.presses
    if (
      cards === snapshot.cards &&
      projects === snapshot.projects &&
      items === snapshot.items &&
      collections === snapshot.collections &&
      presses === snapshot.presses
    )
      return
    snapshot = { cards, projects, items, collections, presses }
    for (const listener of listeners) listener()
  }

  const positionsNow = (): FeedPositions | null =>
    workspaceId === null
      ? null
      : { workspaceId, logs: [...positions].map(([log, place]) => ({ log, sequence: place.sequence, checkpoint: place.checkpoint })) }

  /** A collection as kept between runs; none for one that must be read again whatever it held. */
  const keptOf = (one: Held): KeptCollection | undefined =>
    one.from === undefined || one.truncated !== null
      ? undefined
      : { key: one.key, from: one.from, version: one.version, log: one.log, asOf: one.asOf, staleFrom: one.staleFrom }

  const entryOf = (key: string): KeptEntry | undefined => {
    const entry = synced.entry(key)
    return entry === undefined ? undefined : { object: entry.object, holds: entry.holds }
  }

  return {
    subscribe(listener: () => void) {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    getSnapshot: (): Snapshot => snapshot,

    /**
     * Calls `listener` each time the store has taken in a batch of the feed, though nothing a screen reads moved: what
     * waits for the store to stand as far on as a read beside it (`cursor`) hears it go on.
     */
    onHeard(listener: () => void) {
      heardListeners.add(listener)
      return () => void heardListeners.delete(listener)
    },

    /** A batch of the feed, whole: its objects, what it couldn't send objects for, the logs restarted and the presses it let go. */
    heard(events: ReadonlyArray<HeardEvent>, now: number) {
      for (const event of events) {
        if (event._tag === 'Changed') changed(event, now)
        else if (event._tag === 'SnapshotRequired') restart(event)
      }
      letGo(now)
      commit()
      for (const listener of heardListeners) listener()
    },

    /**
     * Where the store stands as a read is asked, which it is given back with the answer: a read asked before a log
     * restarted can't stand for what the log missed, wherever the workspace's order stood as it was read. Until it lands or
     * fails, nothing said gone since the feed stood here is forgotten: it may land that old.
     */
    mark: () => {
      marks += 1
      inFlight.set(marks, cursor)
      return marks
    },

    /**
     * Collections read, whole, as asked (`sent`, its mark; a mark of its own where none is given): each part takes the
     * place of what was held there. One the workspace has none of shows as not read; one answered in a way this client
     * doesn't know, as failed.
     */
    read(asks: ReadonlyArray<CollectionAsk>, answer: CollectionsRead, now: number, sent?: number) {
      const mark = sent ?? (marks += 1)
      inFlight.delete(mark)
      // The first read says where the watch starts, and the store stands there: a read that lands older is behind it,
      // and out of date from just after where it was made. A later one says nothing of it: a log begun since comes on the
      // feed from its start, and one the store holds no place in is read again (`unheld`).
      if (workspaceId === null) {
        workspaceId = answer.positions.workspaceId
        for (const position of answer.positions.logs)
          positions.set(position.log, { sequence: position.sequence, checkpoint: position.checkpoint })
        cursor = Math.max(cursor, answer.cursor)
        rememberedFrom = Math.max(rememberedFrom, answer.cursor + 1)
        unkeptStanding = true
      }
      for (const [index, ask] of asks.entries()) {
        const one = answer.collections[index]
        if (one?._tag === 'Range') range(ask, one, answer.cursor, mark)
        else if (one?._tag === 'Changes') caughtUpTo(ask, one, answer.cursor, mark)
        else if (one?._tag === 'NotFound') notFound(ask, answer.cursor, mark)
        else failing(ask.key)
      }
      letGo(now)
      commit()
    },

    /** A read that never landed: what it asked waits to be asked again, and shows as failed meanwhile. */
    failed(asks: ReadonlyArray<CollectionAsk>, sent: number) {
      inFlight.delete(sent)
      for (const ask of asks) failing(ask.key)
      commit()
    },

    /** A read landed and left a collection needing what it asked: it waits to be asked again, and shows as failed meanwhile. */
    stuck(key: CollectionKey) {
      failing(key)
      commit()
    },

    /** The threads whose items the watch it hears from now on sends. */
    watching(threads: ReadonlySet<string>) {
      watched = new Set(threads)
    },
    watched: (): ReadonlySet<string> => watched,

    /** Shows a press at once, over what the workspace last said, until what it caused arrives. */
    press(press: Press, now: number) {
      if (holdings.has(press.commandId)) return
      holdings.set(press.commandId, { press, standing: { at: 'sent', since: now }, caused: new Set() })
      for (const edit of press.edits) {
        const key = editKey(edit)
        pressed.set(key, (pressed.get(key) ?? 0) + 1)
        moved.add(key)
      }
      pressesMoved = true
      commit()
    },

    /** The workspace took a press: it waits for what it caused or, named by nothing, for its time. */
    answered(commandId: string, now: number) {
      const holding = holdings.get(commandId)
      if (holding?.standing.at === 'sent') holding.standing = { at: 'answered', since: now }
      letGo(now)
      commit()
    },

    /** The workspace refused a press, by a code: what it showed is taken back at once. */
    refused(commandId: string) {
      takeBack(commandId)
      commit()
    },

    /** A press lost on the way, whether the workspace has it unknown: it stays, until it is named or its time is out. */
    lost(commandId: string, now: number) {
      const holding = holdings.get(commandId)
      if (holding?.standing.at === 'sent') holding.standing = { at: 'lost', since: now }
      letGo(now)
      commit()
    },

    /** The time passed: each press that waited out its time has its collections read again, or goes. */
    tick(now: number) {
      letGo(now)
      commit()
    },

    /** When the next press held waits out its time, if one waits. */
    nextWait(): number | undefined {
      let next: number | undefined
      for (const { standing } of holdings.values()) next = Math.min(next ?? Number.POSITIVE_INFINITY, standing.since + WAITS[standing.at])
      return next
    },

    /** What the presses that waited out their time need read again, of the collections no screen holds now. */
    checks(): ReadonlyArray<Need> {
      const names = new Set<string>()
      for (const { standing } of holdings.values()) if (standing.at === 'checking') for (const name of standing.names) names.add(name)
      return [...names].flatMap((name) => {
        const one = held.get(name)
        const need = one === undefined || one.holders > 0 ? undefined : needsOf(one)
        return need === undefined ? [] : [need]
      })
    },

    /** A screen holds a collection, which is shown from then, read or not; one the workspace had none of is asked again. */
    hold(key: CollectionKey) {
      const one = collection(key)
      one.holders += 1
      if (one.holders === 1) {
        found(one)
        dirty.add(one.name)
        commit()
      }
    },
    /** A screen lets a collection go: it is kept, as it was, until it is held again or forgotten. */
    release(key: CollectionKey) {
      const one = held.get(collectionName(key))
      if (one === undefined || one.holders === 0) return
      one.holders -= 1
      one.usedAt = letGoes += 1
    },
    /**
     * A kept collection goes, with the objects only it held: a thread's items, all of them; a project's cards, those in
     * it and in no other collection kept. Those the feed brought of no collection stay, as Home reads its calls.
     */
    forget(key: CollectionKey) {
      const name = collectionName(key)
      const one = held.get(name)
      if (one === undefined || one.holders > 0) return
      held.delete(name)
      missing.delete(name)
      for (const objectKey of Array.from(synced.under(parentFor(key)))) {
        const object = synced.get(objectKey)
        if (object === undefined) continue
        const names = namesOfObject(object)
        if (key.of === 'items' || (names.includes(name) && !names.some((other) => other !== name && held.has(other))))
          synced.let(objectKey, moved)
      }
      dirty.add(name)
      commit()
    },

    /** What a collection needs from the workspace to be current: nothing, where it is, or the workspace has none of it. */
    needs(key: CollectionKey): Need | undefined {
      const one = held.get(collectionName(key))
      return one === undefined ? { key, want: 'newest' } : needsOf(one)
    },
    /** What its next older page needs: none where it holds all of it, or holds none yet. */
    older(key: CollectionKey): Need | undefined {
      const one = held.get(collectionName(key))
      if (one === undefined || one.from === undefined || one.from === null || one.truncated !== null) return undefined
      return { key, want: 'older', before: one.from }
    },

    /**
     * Whether a read of a collection asked at `sent` (`mark`) was overtaken by the time it landed, so that what it still
     * needs isn't the same asked again: its log restarted since, which the read can't stand for; a press that waited out
     * its time asked for it read again since; or the read moved it on, but landed behind where the store stood, out of
     * date from a change it came before.
     */
    overtaken: (key: CollectionKey, sent: number): boolean => {
      const one = held.get(collectionName(key))
      if (one === undefined) return false
      return (one.truncated !== null && one.truncated.after >= sent) || one.checkAfter >= sent || one.behindAfter >= sent
    },

    /** How many screens hold a collection. */
    holders: (key: CollectionKey): number => held.get(collectionName(key))?.holders ?? 0,

    /**
     * The workspace refused where the store stands whole, its places another workspace's or another database's: it starts over,
     * every collection showing what it held until it is read again, and the watch goes on from where those reads stand.
     */
    startOver() {
      workspaceId = null
      positions.clear()
      unkeptStanding = true
      truncate(undefined)
      commit()
    },

    /** The collections screens hold. */
    holding: (): ReadonlyArray<CollectionKey> => [...held.values()].filter((one) => one.holders > 0).map((one) => one.key),
    /** The collections kept that no screen holds, let go longest ago first. */
    kept: (): ReadonlyArray<CollectionKey> =>
      [...held.values()]
        .filter((one) => one.holders === 0)
        .toSorted((a, b) => a.usedAt - b.usedAt)
        .map((one) => one.key),

    /** Where the store stands in each of the workspace's logs; none before anything was read. */
    positions: positionsNow,
    cursor: () => cursor,
    /** How many objects it keeps as gone, for a read that may land older: what a test holds to forgetting them. */
    keptGone: () => synced.goneCount(),

    /** The numbers each kind is worked out by, as the workspace says them: a kind whose number moved is let go, and read afresh. */
    projections(said: Projections) {
      for (const kind of OBJECT_KINDS) {
        const was = projections[kind]
        if (was === undefined || said[kind] === undefined || was === said[kind]) continue
        synced.letKind(kind, moved)
        for (const one of held.values()) if (memberKind(one.key) === kind) unread(one)
      }
      if (OBJECT_KINDS.some((kind) => said[kind] !== undefined && said[kind] !== projections[kind])) unkeptStanding = true
      projections = { ...projections, ...said }
      commit()
    },

    /** Whether anything changed since it was last kept. */
    unkept: (): boolean => keepWhole || unkeptStanding || unkeptObjects.size > 0 || unkeptCollections.size > 0,

    /** What changed since it was last kept, which is then kept: all of it, the first time and after a write that failed. */
    keep(): KeptChanges {
      const whole = keepWhole
      const objects: Array<KeptEntry> = []
      const objectsGone: Array<string> = []
      const collections: Array<KeptCollection> = []
      const collectionsGone: Array<string> = []
      if (whole) {
        keptAs.clear()
        for (const entry of synced.entries()) objects.push({ object: entry.object, holds: entry.holds })
        for (const one of held.values()) {
          const kept = keptOf(one)
          if (kept === undefined) continue
          collections.push(kept)
          keptAs.set(one.name, kept)
        }
      } else {
        for (const key of unkeptObjects) {
          const entry = entryOf(key)
          if (entry === undefined) objectsGone.push(key)
          else objects.push(entry)
        }
        for (const name of unkeptCollections) {
          const one = held.get(name)
          const kept = one === undefined ? undefined : keptOf(one)
          if (kept === undefined) {
            collectionsGone.push(name)
            keptAs.delete(name)
          } else {
            collections.push(kept)
            keptAs.set(name, kept)
          }
        }
      }
      keepWhole = false
      unkeptStanding = false
      unkeptObjects.clear()
      unkeptCollections.clear()
      return { whole, positions: positionsNow(), cursor, projections, objects, objectsGone, collections, collectionsGone }
    },

    /** The last write of what changed failed: the next keeps all of it. */
    keepAgainWhole() {
      keepWhole = true
    },

    /** What was kept, put back before anything is heard: what changed since, the feed says from where it stood. */
    restore(state: KeptState) {
      workspaceId = state.positions?.workspaceId ?? null
      for (const position of state.positions?.logs ?? [])
        positions.set(position.log, { sequence: position.sequence, checkpoint: position.checkpoint })
      cursor = state.cursor
      rememberedFrom = state.cursor + 1
      projections = state.projections
      for (const { object, holds } of state.objects) synced.put(object, moved, holds)
      for (const kept of state.collections) {
        const one = collection(kept.key)
        keptAs.set(one.name, kept)
        one.from = kept.from
        one.version = kept.version
        one.log = kept.log
        one.asOf = kept.asOf
        one.staleFrom = kept.staleFrom
        dirty.add(one.name)
      }
      commit()
      // What is kept is what was put back.
      keepWhole = false
      unkeptStanding = false
      unkeptObjects.clear()
      unkeptCollections.clear()
    },
  }
}

/** A collection kept as it stands: where it was read from, of which version and log, and as of when. */
const sameKept = (before: KeptCollection | undefined, now: KeptCollection | undefined) =>
  before === now ||
  (before !== undefined &&
    now !== undefined &&
    before.version === now.version &&
    before.log === now.log &&
    before.asOf === now.asOf &&
    before.staleFrom === now.staleFrom &&
    (before.from === now.from ||
      (before.from !== null &&
        now.from !== null &&
        before.from.length === now.from.length &&
        before.from.every((one, i) => one === now.from?.[i]))))

/** Two views alike, which a screen then keeps the first of: the same members, by object, and the same standing. */
const alike = (before: CollectionView, view: CollectionView) =>
  before.from === view.from &&
  before.read === view.read &&
  before.whole === view.whole &&
  before.stale === view.stale &&
  before.failed === view.failed &&
  before.missing === view.missing &&
  before.version === view.version &&
  before.members.length === view.members.length &&
  before.members.every((member, index) => member === view.members[index])
