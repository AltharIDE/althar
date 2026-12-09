import type { CardObject, FeedObject, ItemObject, ProjectObject } from '@althar/contracts'

/*
 * The objects as the workspace last said them (docs/plans/sync.md, 1.2): by kind and id, each the newest by where the workspace's
 * order stood as it was made (`at`), a read's members as new as the read. Gone is an object too: what the workspace said is
 * gone is kept as gone from then, so an older read that still had it doesn't bring it back, until no read that old can
 * land (`prune`). Each is found by its parent too, a thread's items by the thread and a project's cards by the project,
 * which a read checks what it no longer has against; and each project's coordinator's thread by its project.
 */

/** An object the store keeps: a card, an item or a project. */
export type KeptObject = CardObject | ItemObject | ProjectObject

/** An object's key: its kind and id. A gone object's is the key of what it was. */
export const objectKey = (kind: string, id: string) => `${kind}:${id}`

export const keyOf = (object: FeedObject) => objectKey(object.kind === 'gone' ? object.of : object.kind, object.id)

/** The parent an object is found by: a thread, for its items; a project, for its cards; or the projects. */
export type Parent = { readonly threadId: string } | { readonly projectId: string } | 'projects'

const parentName = (parent: Parent) =>
  parent === 'projects' ? 'projects' : 'threadId' in parent ? `thread:${parent.threadId}` : `project:${parent.projectId}`

const parentOf = (object: KeptObject): Parent =>
  object.kind === 'item' ? { threadId: object.threadId } : object.kind === 'card' ? { projectId: object.projectId } : 'projects'

/** Two values alike, as the workspace sends them: the same plain data, but for where each was made. */
const alike = (a: unknown, b: unknown, top = true): boolean => {
  if (a === b) return true
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false
  if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((one, index) => alike(one, b[index], false))
  if (Array.isArray(b)) return false
  const keys = Object.keys(a).filter((key) => !(top && key === 'at'))
  const others = Object.keys(b).filter((key) => !(top && key === 'at'))
  return (
    keys.length === others.length &&
    keys.every((key) => alike((a as Record<string, unknown>)[key], (b as Record<string, unknown>)[key], false))
  )
}

/** The keys whose object moved in one update. */
export type Moved = Set<string>

/**
 * An object kept: as the workspace made it; where it holds for, as made or the change it came with where that is later; and
 * where the newest it was said as was made, which an object alike to one kept moves on without taking its place.
 */
interface Entry {
  readonly object: KeptObject
  readonly holds: number
  readonly at: number
}

export type Synced = ReturnType<typeof makeSynced>

export const makeSynced = () => {
  const objects = new Map<string, Entry>()
  /** Where an object was said gone, by key: how far that holds, and where it was made. None made before is taken. */
  const gone = new Map<string, { readonly holds: number; readonly at: number }>()
  const byParent = new Map<string, Set<string>>()
  /** Each project's coordinator's thread, as its project says it. */
  const coordinators = new Map<string, string>()

  const forget = (key: string, kept: KeptObject) => {
    objects.delete(key)
    byParent.get(parentName(parentOf(kept)))?.delete(key)
    if (kept.kind === 'project') coordinators.delete(kept.id)
  }

  return {
    get: (key: string): KeptObject | undefined => objects.get(key)?.object,
    has: (key: string): boolean => objects.has(key),

    /** Where the store last heard of an object, as it holds or as said gone; undefined where it never did. */
    heardAt: (key: string): number | undefined => objects.get(key)?.holds ?? gone.get(key)?.holds,

    /**
     * Where the newest the workspace said of an object was made: it shows every change up to there (sync/objects.ts). Of one
     * said gone, where its going was made; undefined where the store has neither.
     */
    madeAt: (key: string): number | undefined => objects.get(key)?.at ?? gone.get(key)?.at,

    /** The keys of a thread's items, a project's cards, or the projects. */
    under: (parent: Parent): ReadonlySet<string> => byParent.get(parentName(parent)) ?? new Set(),

    /** The coordinators' threads of a project, or of every project for none, as the projects kept say them. */
    coordinatorsOf: (projectId: string | null): ReadonlyArray<string> => {
      if (projectId === null) return [...coordinators.values()]
      const thread = coordinators.get(projectId)
      return thread === undefined ? [] : [thread]
    },

    /** Every object kept, with where it holds for: what is kept between runs. */
    entries: (): Iterable<{ readonly object: KeptObject; readonly holds: number }> => objects.values(),

    /** One object kept, with where it holds for. */
    entry: (key: string): { readonly object: KeptObject; readonly holds: number } | undefined => objects.get(key),

    /**
     * Keeps an object where it is no older than what is kept of it, or of its going: of two alike, the later. It holds
     * for where it was made, or for the change it came with where that is later (`holds`): the workspace works a card out
     * from the changes before the one that says so (sync/objects.ts), as its own `holdsFor` does.
     */
    put(object: FeedObject, moved: Moved, holds = object.at) {
      const key = keyOf(object)
      const kept = objects.get(key)
      if (kept !== undefined && kept.holds > holds) return
      const was = gone.get(key)
      if (object.kind === 'gone') {
        if (kept === undefined && was !== undefined && was.holds >= holds) return
        gone.set(key, { holds: Math.max(was?.holds ?? 0, holds), at: Math.max(was?.at ?? 0, object.at) })
        if (kept !== undefined) forget(key, kept.object)
        moved.add(key)
        return
      }
      if (was !== undefined && was.holds > holds) return
      // The same as kept: it holds for later, and a screen keeps the one it has.
      if (kept !== undefined && (kept.object === object || alike(kept.object, object))) {
        objects.set(key, { object: kept.object, holds: Math.max(kept.holds, holds), at: Math.max(kept.at, object.at) })
        return
      }
      gone.delete(key)
      objects.set(key, { object, holds, at: object.at })
      const parent = parentName(parentOf(object))
      let under = byParent.get(parent)
      if (under === undefined) byParent.set(parent, (under = new Set()))
      under.add(key)
      if (object.kind === 'project') {
        const thread = object.project.coordinatorThreadId
        if (thread == null) coordinators.delete(object.id)
        else coordinators.set(object.id, thread)
      }
      moved.add(key)
    },

    /**
     * Forgets an object a read no longer had where it was, where it holds for no later than the read. It isn't said gone:
     * it may have moved to another collection, the change that moved it on its way on the feed, which then brings it.
     */
    drop(key: string, at: number, moved: Moved) {
      const kept = objects.get(key)
      if (kept === undefined || kept.holds > at) return
      forget(key, kept.object)
      moved.add(key)
    },

    /** Lets an object go without saying it gone: one a fresh read of its log brings back, wherever that read stood. */
    let(key: string, moved: Moved) {
      const kept = objects.get(key)
      gone.delete(key)
      if (kept === undefined) return
      forget(key, kept.object)
      moved.add(key)
    },

    /** Lets every object of a kind go: what a workspace that works it out anew says differently now. */
    letKind(kind: string, moved: Moved) {
      for (const [key, kept] of objects) {
        if (kept.object.kind !== kind) continue
        forget(key, kept.object)
        moved.add(key)
      }
      for (const key of gone.keys()) if (key.startsWith(`${kind}:`)) gone.delete(key)
    },

    /** Forgets what was said gone before `before`: no read older than it can land now, to bring what went back. */
    prune(before: number) {
      for (const [key, was] of gone) if (was.holds < before) gone.delete(key)
    },

    /**
     * The workspace's order may have gone back (another database's): each object kept holds for nothing in it, so whatever
     * the workspace says of it next takes its place, and what was said gone is forgotten.
     */
    forgetOrder() {
      for (const [key, kept] of objects) objects.set(key, { object: kept.object, holds: 0, at: 0 })
      gone.clear()
    },
    /** How many it keeps as gone. */
    goneCount: (): number => gone.size,
  }
}
