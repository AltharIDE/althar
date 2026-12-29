import { type BoardCall, type CardObject, collectionName, type ItemObject, type ThreadItem } from '@althar/contracts'

import type { CollectionView, Snapshot } from '../store/snapshot'
import type { Store } from '../store/store'

/*
 * What a screen reads of the store, worked out from a snapshot and kept while what it is worked out from is the same,
 * so a screen that reads it again finds the same one and draws nothing anew. A selector names its inputs, parts of the
 * snapshot, which a snapshot keeps while they don't change; it is worked out again only when one of them is another.
 * A screen reads one as React reads a store (`useSyncExternalStore(view.subscribe, view.getSnapshot)`), with no React
 * here: `screensOf(store)` gives each screen's view, made once for its key, so a screen that asks for it on each render
 * is given the same one, and reads the same value while the store doesn't move.
 */

/** Worked out from its inputs, and the same while they are. */
export const selector = <const I extends ReadonlyArray<unknown>, A>(
  inputs: (snapshot: Snapshot) => I,
  make: (...inputs: I) => A,
): ((snapshot: Snapshot) => A) => {
  let last: { readonly inputs: I; readonly value: A } | undefined
  return (snapshot) => {
    const now = inputs(snapshot)
    if (last !== undefined && now.length === last.inputs.length && now.every((input, index) => input === last?.inputs[index]))
      return last.value
    const value = make(...now)
    last = { inputs: now, value }
    return value
  }
}

/** A selector as a screen subscribes to it: told when the store moves, and reading the same value while it is. */
export interface View<A> {
  readonly subscribe: (listener: () => void) => () => void
  readonly getSnapshot: () => A
}

export const viewOf = <A>(store: Pick<Store, 'subscribe' | 'getSnapshot'>, select: (snapshot: Snapshot) => A): View<A> => ({
  subscribe: store.subscribe,
  getSnapshot: () => select(store.getSnapshot()),
})

/**
 * How much of a collection a screen has: none read yet, read, all of it, out of date meanwhile, its last read failed (it
 * is asked again in a moment), and whether the home has none of it. One neither read nor missing is drawn as its
 * outline, never as empty.
 */
export interface HeldPart {
  readonly read: boolean
  readonly whole: boolean
  readonly stale: boolean
  readonly failed: boolean
  readonly missing: boolean
}

const standingOf = (view: CollectionView | undefined): HeldPart => ({
  read: view?.read ?? false,
  whole: view?.whole ?? false,
  stale: view?.stale ?? false,
  failed: view?.failed ?? false,
  missing: view?.missing ?? false,
})

/** Several collections' standing as one: read, and whole, where each is; out of date, failed or missing where any is. */
const standingOfAll = (views: ReadonlyArray<CollectionView | undefined>): HeldPart => {
  const each = views.map(standingOf)
  return {
    read: each.every((one) => one.read),
    whole: each.every((one) => one.whole),
    stale: each.some((one) => one.stale),
    failed: each.some((one) => one.failed),
    missing: each.some((one) => one.missing),
  }
}

const cardsIn = (view: CollectionView | undefined) => (view?.members ?? []).flatMap((member) => (member.kind === 'card' ? [member] : []))

/** A project's board: its own calls, its open cards oldest first, its settled cards newest first, and how many settled. */
export interface Board {
  readonly own: CardObject | undefined
  readonly open: ReadonlyArray<CardObject>
  readonly settled: ReadonlyArray<CardObject>
  /** How many tasks it has settled, as its project is listed; null before the projects are read. */
  readonly settledTotal: number | null
  readonly openHeld: HeldPart
  readonly settledHeld: HeldPart
}

/** A project's board, from its open and settled cards held (`{ of: 'open' }`, `{ of: 'settled' }`) and its project. */
export const board = (projectId: string) =>
  selector(
    (snapshot) =>
      [
        snapshot.collections.get(collectionName({ of: 'open', projectId })),
        snapshot.collections.get(collectionName({ of: 'settled', projectId })),
        snapshot.projects.get(projectId),
      ] as const,
    (open, settled, project): Board => {
      const cards = cardsIn(open)
      return {
        // The project's own card has the project's id.
        own: cards.find((card) => card.id === projectId),
        open: cards.filter((card) => card.task !== null),
        // Held oldest first, as every collection is; shown newest first.
        settled: cardsIn(settled).toReversed(),
        settledTotal: project?.settledTotal ?? null,
        openHeld: standingOf(open),
        settledHeld: standingOf(settled),
      }
    },
  )

/** Home: every card held that it shows, across the projects, oldest first, and the calls that wait on the person. */
export interface HomeScreen {
  readonly cards: ReadonlyArray<CardObject>
  /** Each call, with the card it waits on: a task's, or a project's own. */
  readonly calls: ReadonlyArray<{ readonly card: CardObject; readonly call: BoardCall }>
  /** How much of it is held: the projects, and the open cards of each project listed. */
  readonly held: HeldPart
}

const byMade = (a: CardObject, b: CardObject) =>
  (a.task?.createdAt ?? '').localeCompare(b.task?.createdAt ?? '') || a.id.localeCompare(b.id)

/**
 * Home, from the projects and the cards of every project whose open cards are held: a task's card where the workspace says
 * Home shows it (`onHome`); the calls of those, and of each card of no task, the projects' own and those that wait on a
 * task no board shows, which the workspace never puts on Home itself.
 */
export const home = () =>
  selector(
    (snapshot) => {
      const projects = snapshot.collections.get(collectionName({ of: 'projects' }))
      const opens = (projects?.members ?? []).map((member) =>
        snapshot.collections.get(collectionName({ of: 'open', projectId: member.id })),
      )
      return [snapshot.cards, projects, ...opens] as const
    },
    (cards, projects, ...opens): HomeScreen => {
      const all = [...cards.values()].toSorted(byMade)
      return {
        cards: all.filter((card) => card.onHome && card.task !== null),
        calls: all.filter((card) => card.onHome || card.task === null).flatMap((card) => card.calls.map((call) => ({ card, call }))),
        held: standingOfAll([projects, ...opens]),
      }
    },
  )

/** A thread's items, in order: those this client can show, from where what is held begins. */
export interface Thread {
  readonly items: ReadonlyArray<ThreadItem>
  readonly held: HeldPart
  /** The conversation's version, as read: a page read at another is of another conversation. */
  readonly version: number | null
  /**
   * Every item of it the store has, by id, held or not: what a screen shows past the part held, as a coordinator's view
   * its own pages read, is kept current by it as each change arrives with the item.
   */
  readonly byId: ReadonlyMap<string, ItemObject>
}

const NO_ITEMS: ReadonlyMap<string, ItemObject> = new Map()

/** A thread, from its items held (`{ of: 'items' }`). */
export const thread = (threadId: string) =>
  selector(
    (snapshot) => [snapshot.collections.get(collectionName({ of: 'items', threadId })), snapshot.items.get(threadId)] as const,
    (view, byId): Thread => ({
      items: (view?.members ?? []).flatMap((member) => (member.kind === 'item' && member.item !== null ? [member.item] : [])),
      held: standingOf(view),
      version: view?.version ?? null,
      byId: byId ?? NO_ITEMS,
    }),
  )

/**
 * Cards by id, as a coordinator's conversation shows each task it made: whichever the store holds, from any project's
 * collection; undefined for one it holds none of.
 */
export const cardsById = (ids: ReadonlyArray<string>) =>
  selector(
    (snapshot) => ids.map((id) => snapshot.cards.get(id)),
    (...cards): ReadonlyArray<CardObject | undefined> => cards,
  )

/** The presses held, by command: a screen that shows a press as on its way reads it. */
export const pressesHeld = () =>
  selector(
    (snapshot) => [snapshot.presses] as const,
    (presses): ReadonlySet<string> => new Set(presses),
  )

/** How many views of each store are kept made: past these, the one asked for longest ago is made again when asked. */
const VIEWS_KEPT = 256

/** Each screen's view of a store, made once for its key. */
export interface Screens {
  readonly board: (projectId: string) => View<Board>
  readonly home: () => View<HomeScreen>
  readonly thread: (threadId: string) => View<Thread>
  readonly cardsById: (ids: ReadonlyArray<string>) => View<ReadonlyArray<CardObject | undefined>>
  readonly pressesHeld: () => View<ReadonlySet<string>>
}

const screens = new WeakMap<Pick<Store, 'subscribe' | 'getSnapshot'>, Screens>()

/** The views of a store's screens, each made once for its key and kept while the store is, the same each time it is asked. */
export const screensOf = (store: Pick<Store, 'subscribe' | 'getSnapshot'>): Screens => {
  const made = screens.get(store)
  if (made !== undefined) return made
  const views = new Map<string, View<unknown>>()
  const once = <A>(name: string, make: () => (snapshot: Snapshot) => A): View<A> => {
    let view = views.get(name) as View<A> | undefined
    if (view === undefined) view = viewOf(store, make())
    // The newest asked last, so the one asked for longest ago goes first.
    views.delete(name)
    views.set(name, view)
    for (const [oldest] of views) {
      if (views.size <= VIEWS_KEPT) break
      views.delete(oldest)
    }
    return view
  }
  const each: Screens = {
    board: (projectId) => once(`board ${projectId}`, () => board(projectId)),
    home: () => once('home', home),
    thread: (threadId) => once(`thread ${threadId}`, () => thread(threadId)),
    cardsById: (ids) => once(`cards ${ids.join(' ')}`, () => cardsById(ids)),
    pressesHeld: () => once('presses', pressesHeld),
  }
  screens.set(store, each)
  return each
}
