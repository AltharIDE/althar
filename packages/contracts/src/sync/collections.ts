import { Schema } from 'effect'

import type { Place, Touching } from './touches'
import { touches } from './touches'
import type { FeedObject, ObjectKind } from './objects'

/*
 * Collections (docs/plans/sync.md, "Collections: lists that know what they hold"): every list a screen shows is a
 * parent and its members of one kind, in an order, or a filter over one. A thread's items by their sequence; a
 * project's open cards, oldest first, with its own calls ahead of them; its settled cards, by when each settled; the
 * projects. Home is a filter over every project's cards, and the coordinator's cards are cards by id.
 *
 * One rule says where an object belongs (`collectionsOf`), here, so the workspace that reads a collection and the client
 * that puts an arriving object in it never disagree: the workspace reads members by it, and a client moves a card that
 * settles from the open cards to the head of the settled ones by it, with no read.
 *
 * Every order is total: a place is the object's own (an item's sequence; a card's time, then its id), and no two
 * members share one, so a part of a collection held ends at a place, never inside a tie. A client holds a part from a
 * place to the newest: the feed sends every change of a scope, so a part that reaches the newest stays whole as
 * members arrive, and each older page read takes it further back.
 */

/** A collection by its parent: what a client asks for and keeps it by. */
export const CollectionKey = Schema.Union([
  /** A thread's items, by sequence: what its page shows, but for a message taken back. */
  Schema.Struct({ of: Schema.Literal('items'), threadId: Schema.String }),
  /** A project's open cards, oldest first, after its own card: the calls of no task, which wait in its coordinator's conversation. */
  Schema.Struct({ of: Schema.Literal('open'), projectId: Schema.String }),
  /** A project's settled cards, by when each settled. */
  Schema.Struct({ of: Schema.Literal('settled'), projectId: Schema.String }),
  /** The projects, as listed. */
  Schema.Struct({ of: Schema.Literal('projects') }),
])
export type CollectionKey = typeof CollectionKey.Type

/** The kinds of collection a client asks for, and what it keeps one by. */
export type CollectionKind = CollectionKey['of']

/**
 * A place in a collection's order: its terms compared in turn, a number with a number and text with text, a shorter
 * place before a longer one it begins. An item's is its sequence; a card's the time it was made or settled, then its id;
 * a project's its id.
 */
export const CollectionPlace = Schema.Array(Schema.Union([Schema.String, Schema.Finite])).check(Schema.isMaxLength(4))
export type CollectionPlace = typeof CollectionPlace.Type

/** Where an object belongs: a collection, and its place there. */
export interface Membership {
  readonly key: CollectionKey
  readonly place: CollectionPlace
}

/** The kind of object a collection holds. */
export const memberKind = (key: CollectionKey): ObjectKind => (key.of === 'items' ? 'item' : key.of === 'projects' ? 'project' : 'card')

/** A collection's key as text: the same for the same collection, wherever it is made. */
export const collectionName = (key: CollectionKey): string => {
  switch (key.of) {
    case 'items':
      return `items:${key.threadId}`
    case 'open':
      return `open:${key.projectId}`
    case 'settled':
      return `settled:${key.projectId}`
    case 'projects':
      return 'projects'
  }
}

/**
 * Where an object belongs, each collection once; none for one that shows nowhere. An item is in its thread's, but for
 * one this client can't show and a message taken back, which take no place on a page. A card is in its project's open
 * or settled cards, as the workspace says it shows (`settled`), its project's own card (its id the project's) among the
 * open, ahead of every task; an artifact's own chat only while it is open, as its board shows it (ADR-104). A task's card
 * that waits with calls on a task its board doesn't show is in none: Home reads its calls by id. A project is in the
 * projects. What is gone is in none.
 */
export const collectionsOf = (object: FeedObject): ReadonlyArray<Membership> => {
  switch (object.kind) {
    case 'item': {
      const item = object.item
      if (item === null || (item.kind === 'user_message' && item.input?.state === 'withdrawn')) return []
      return [{ key: { of: 'items', threadId: object.threadId }, place: [item.sequence] }]
    }
    case 'card': {
      const task = object.task
      // A project's own card, by the project's id; a task's card with calls but no task its board shows is on no board.
      if (task === null)
        return object.id === object.projectId ? [{ key: { of: 'open', projectId: object.projectId }, place: ['', object.id] }] : []
      if (task.artifact !== undefined && task.state !== 'open') return []
      return object.settled
        ? [{ key: { of: 'settled', projectId: object.projectId }, place: [task.settledAt ?? task.createdAt, object.id] }]
        : [{ key: { of: 'open', projectId: object.projectId }, place: [task.createdAt, object.id] }]
    }
    case 'project':
      return [{ key: { of: 'projects' }, place: [object.id] }]
    case 'gone':
      return []
  }
}

/** Whether an object belongs in a collection, and where. */
export const placeIn = (key: CollectionKey, object: FeedObject): CollectionPlace | undefined => {
  const name = collectionName(key)
  return collectionsOf(object).find((one) => collectionName(one.key) === name)?.place
}

/** Two places in one order: below zero where `a` comes first. */
export const comparePlaces = (a: CollectionPlace, b: CollectionPlace): number => {
  for (let index = 0; index < Math.min(a.length, b.length); index += 1) {
    const x = a[index] as string | number
    const y = b[index] as string | number
    if (x === y) continue
    if (typeof x === 'number' && typeof y === 'number') return x - y
    // Text before numbers, where a newer workspace's place mixes them: an order all the same.
    if (typeof x !== typeof y) return typeof x === 'string' ? -1 : 1
    return x < y ? -1 : 1
  }
  return a.length - b.length
}

/**
 * The collections a change of the feed moves, from what it touches (`touches`), for one that came without the objects
 * it moved: a thread's items for a thread; a project's cards for its board; the projects for the projects; and, for a
 * project's coordinator, the items of its conversation, where the client knows its thread (`coordinators`, by project).
 * Every project's, for a place of every project. A client marks them out of date from the change.
 */
export const collectionsTouched = (
  change: Touching,
  coordinators: (projectId: string | null) => ReadonlyArray<string>,
): ReadonlyArray<CollectionKey> => {
  const keys: Array<CollectionKey> = []
  const each = (place: Place) => {
    switch (place.place) {
      case 'thread':
        keys.push({ of: 'items', threadId: place.threadId })
        return
      case 'board':
        keys.push({ of: 'open', projectId: place.projectId }, { of: 'settled', projectId: place.projectId })
        return
      case 'projects':
        keys.push({ of: 'projects' })
        return
      case 'coordinator':
        for (const threadId of coordinators(place.projectId)) keys.push({ of: 'items', threadId })
        return
      default:
        return
    }
  }
  for (const place of touches(change)) each(place)
  const seen = new Set<string>()
  return keys.filter((key) => {
    const name = collectionName(key)
    if (seen.has(name)) return false
    seen.add(name)
    return true
  })
}
