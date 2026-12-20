/*
 * The store's vectors: the TypeScript store (@althar/client-store) run as its oracle test runs it (its
 * tests/sync/oracle.test.ts) — a fake workspace changed at random, the feed sent now and then, reads landing behind it
 * and out of order, logs restarted, the watch refused or broken, the workspace upgraded, the client closed and opened
 * again on what it kept, screens holding and letting go, and presses taken, refused, lost or left unanswered — each seed
 * the same run every time. It records every call that changes the store, with what it was given and what it gave, and
 * after each step what a screen reads of it: what moved in its snapshot, each screen's view that moved, and what it
 * needs. The Rust store (apps/native/crates/store) replays each call and must show the same (tests/vectors.rs).
 *
 * It writes apps/native/crates/store/tests/vectors/seed-NN.json, and with `--check` writes nothing and fails where those
 * files aren't what it would write.
 *
 *   bun apps/native/scripts/storeVectors.ts [--check]
 *
 * What a vector holds, so a reader can follow it:
 *
 * - `table`: every object, positions and item it names, each once, by its index: either `[json]`, or `[base, sets,
 *   dels]`, the entry at `base` with each `[path, value]` set and each path taken away.
 * - `steps`: each `{ calls, obs }`. A call is `[name, args, out]`, with a fourth, the store it was made on, where it was
 *   not the newest (a client closed and opened again keeps hearing from its old store a moment). Collections are named
 *   by `collectionName`, objects by their index in the table, and a change on the feed is an array (`event`). A call that can move the snapshot gives whether it did.
 *   `open` is a store opened on what was kept: `[kept, projections, forgotten]`.
 * - `obs`, after each step, of the newest store: `snap`, its maps whose identity moved since the last step, each as
 *   `{o, s, d}` (an FNV-1a hash of its keys in order, the entries whose identity moved, the keys gone); `v`, each screen's
 *   view whose value is another than at the last step (named in `vn` the first time); and `q`, what it says of itself
 *   where that differs from the last step.
 */

import { readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import {
  type CollectionView,
  type Edit,
  type KeptChanges,
  type KeptCollection,
  type KeptObject,
  type KeptState,
  LET_GO,
  makeSync,
  type Need,
  type Press,
  type Projections,
  screensOf,
  type Snapshot,
  type Store,
  type Sync,
  WAITS,
  GATHER,
} from '@althar/client-store'
import { type FakeWorkspace, makeFakeWorkspace, memoryKept, message, type Random, seeded, wordsOf } from '@althar/client-store/testing'
import {
  ApiError,
  type CollectionAsk,
  type CollectionKey,
  collectionName,
  type CollectionsRead,
  type FeedPositions,
  type HeardEvent,
} from '@althar/contracts'
import { Effect, Exit, Scope } from 'effect'
import { TestClock } from 'effect/testing'

const root = resolve(import.meta.dir, '../../..')
const output = join(root, 'apps/native/crates/store/tests/vectors')
const check = process.argv.includes('--check')

const SEEDS = 50
const STEPS = 100

/* ---- The table: each value once, most as a few changes to one before it --------------------------------------- */

type Path = Array<string | number>

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value)

/** What changes `base` into `next`: each value set, by its path, and each path taken away. */
const diff = (base: unknown, next: unknown, path: Path, sets: Array<[Path, unknown]>, dels: Array<Path>) => {
  if (JSON.stringify(base) === JSON.stringify(next)) return
  if (isObject(base) && isObject(next)) {
    for (const [key, value] of Object.entries(next))
      if (key in base) diff(base[key], value, [...path, key], sets, dels)
      else sets.push([[...path, key], value])
    for (const key of Object.keys(base)) if (!(key in next)) dels.push([...path, key])
    return
  }
  if (Array.isArray(base) && Array.isArray(next) && base.length === next.length) {
    for (const [index, value] of next.entries()) diff(base[index], value, [...path, index], sets, dels)
    return
  }
  sets.push([path, next])
}

/**
 * What a value is a newer version of, and else like: the same object by kind and id, or another of its kind; the same
 * item by id, or another item; or where the logs stood.
 */
const familiesOf = (value: unknown): ReadonlyArray<string> => {
  if (!isObject(value)) return []
  if (typeof value['kind'] === 'string' && typeof value['id'] === 'string' && 'at' in value)
    return [`${value['kind']}:${value['id']}`, `${value['kind']}:*`]
  if (typeof value['id'] === 'string') return [`id:${value['id']}`, 'id:*']
  if (typeof value['workspaceId'] === 'string') return ['positions']
  return []
}

class Table {
  readonly entries: Array<unknown> = []
  private readonly byText = new Map<string, number>()
  private readonly latest = new Map<string, { readonly index: number; readonly value: unknown }>()

  ref(value: unknown): number {
    const text = JSON.stringify(value)
    const known = this.byText.get(text)
    if (known !== undefined) return known
    const index = this.entries.length
    const families = familiesOf(value)
    const base = families.map((family) => this.latest.get(family)).find((one) => one !== undefined)
    let entry: unknown = [value]
    if (base !== undefined) {
      const sets: Array<[Path, unknown]> = []
      const dels: Array<Path> = []
      diff(base.value, value, [], sets, dels)
      const patch = [base.index, sets, dels]
      if (JSON.stringify(patch).length < text.length) entry = patch
    }
    this.entries.push(entry)
    this.byText.set(text, index)
    for (const family of families) this.latest.set(family, { index, value })
    return index
  }
}

/* ---- What the store is given and gives, as the vectors say it ---------------------------------------------------- */

const MOVING = new Set([
  'hold',
  'forget',
  'heard',
  'read',
  'failed',
  'stuck',
  'press',
  'answered',
  'refused',
  'lost',
  'tick',
  'projections',
  'startOver',
  'restore',
])
const CALLS = [...MOVING, 'release', 'mark', 'watching', 'keep', 'keepAgainWhole'] as const

/** A press's edits as the vectors say them, by the press the exporter made. */
type EditSpec =
  | { readonly k: 'card'; readonly id: string; readonly rename: string; readonly until?: string }
  | { readonly k: 'card'; readonly id: string; readonly hide: true }
  | { readonly k: 'item'; readonly id: string; readonly send: number; readonly made: 'cause' | 'words' }

const placeOf = (from: CollectionView['from']) => (from === undefined ? false : from)
const bits = (
  view:
    | { readonly read: boolean; readonly whole: boolean; readonly stale: boolean; readonly failed: boolean; readonly missing: boolean }
    | undefined,
) =>
  view === undefined ? '00000' : [view.read, view.whole, view.stale, view.failed, view.missing].map((one) => (one ? '1' : '0')).join('')

const needOf = (need: Need | undefined): unknown =>
  need === undefined
    ? null
    : need.want === 'newest'
      ? 'newest'
      : need.want === 'older'
        ? ['older', need.before]
        : ['since', need.cursor, need.version]

/** FNV-1a over the keys in order, so the Rust store's maps are held to the same order with a number. */
const orderOf = (keys: ReadonlyArray<string>) => {
  let hash = 0x811c9dc5
  for (const byte of new TextEncoder().encode(keys.join('\n'))) {
    hash ^= byte
    hash = Math.imul(hash, 0x01000193) >>> 0
  }
  return hash >>> 0
}

/** A map of the snapshot that moved: its order, the entries whose identity moved, and the keys gone. */
const delta = <V>(before: ReadonlyMap<string, V>, now: ReadonlyMap<string, V>, encode: (value: V, was: V | undefined) => unknown) => {
  if (before === now) return undefined
  const sets: Record<string, unknown> = {}
  for (const [key, value] of now) if (before.get(key) !== value) sets[key] = encode(value, before.get(key))
  return { o: orderOf([...now.keys()]), s: sets, d: [...before.keys()].filter((key) => !now.has(key)) }
}

const NO_ITEMS: ReadonlyMap<string, KeptObject> = new Map()

/** What one store showed at the last step, and what its screens read then. */
interface Watched {
  readonly store: Store
  snapshot: Snapshot
  readonly views: Map<string, unknown>
  readonly asked: Map<string, string>
  /** What each collection it keeps needed at the last step, by name. */
  held: Map<string, string>
}

class Recorder {
  readonly table = new Table()
  readonly steps: Array<{ calls: Array<unknown>; obs?: unknown }> = [{ calls: [] }]
  readonly stores: Array<Watched> = []
  readonly specs = new WeakMap<Press, ReadonlyArray<EditSpec>>()
  /** The screens' views named so far, by short name. */
  private readonly named = new Set<string>()

  private ref = (value: unknown) => this.table.ref(value)

  private positions = (positions: FeedPositions | null) => (positions === null ? null : this.ref(positions))

  private ask = (ask: CollectionAsk) => ({
    k: collectionName(ask.key),
    ...(ask.limit === undefined ? {} : { limit: ask.limit }),
    ...(ask.before === undefined ? {} : { before: ask.before }),
    ...(ask.since === undefined ? {} : { since: ask.since }),
  })

  /** A change as `[cursor, log, sequence, checkpoint, aggregateType, aggregateId, projectId, threadId, objects, command]`. */
  private event = (event: HeardEvent) =>
    event._tag === 'Changed'
      ? [
          event.cursor,
          event.log,
          event.sequence,
          event.checkpoint,
          event.aggregateType,
          event.aggregateId,
          event.projectId,
          event.threadId,
          event.objects?.map(this.ref) ?? null,
          event.command ?? null,
        ]
      : event

  private answer = (answer: CollectionsRead) => ({
    cursor: answer.cursor,
    positions: this.ref(answer.positions),
    collections: answer.collections.map((one) =>
      one._tag === 'Range' || one._tag === 'Changes' ? { ...one, members: one.members.map(this.ref) } : one,
    ),
  })

  private collection = (one: KeptCollection) => [collectionName(one.key), one.from, one.version, one.log, one.asOf, one.staleFrom]

  kept = (state: KeptState) => ({
    p: this.positions(state.positions),
    c: state.cursor,
    j: state.projections,
    o: state.objects.map(({ object, holds }) => [this.ref(object), holds]),
    cl: state.collections.map(this.collection),
  })

  private changes = (changes: KeptChanges) => ({
    w: changes.whole,
    p: this.positions(changes.positions),
    c: changes.cursor,
    j: changes.projections,
    o: changes.objects.map(({ object, holds }) => [this.ref(object), holds]),
    og: changes.objectsGone,
    cl: changes.collections.map(this.collection),
    cg: changes.collectionsGone,
  })

  private args(name: string, args: ReadonlyArray<unknown>): unknown {
    switch (name) {
      case 'hold':
      case 'release':
      case 'forget':
      case 'stuck':
        return [collectionName(args[0] as CollectionKey)]
      case 'heard':
        return [(args[0] as ReadonlyArray<HeardEvent>).map(this.event), args[1]]
      case 'read':
        return [(args[0] as ReadonlyArray<CollectionAsk>).map(this.ask), this.answer(args[1] as CollectionsRead), args[2], args[3] ?? null]
      case 'failed':
        return [(args[0] as ReadonlyArray<CollectionAsk>).map(this.ask), args[1]]
      case 'watching':
        return [[...(args[0] as ReadonlySet<string>)]]
      case 'press': {
        const press = args[0] as Press
        const specs = this.specs.get(press)
        if (specs === undefined) throw new Error(`A press the exporter didn't make: ${press.commandId}`)
        return [{ c: press.commandId, e: specs }, args[1]]
      }
      case 'restore':
        return [this.kept(args[0] as KeptState)]
      default:
        return args
    }
  }

  private out(name: string, out: unknown, moved: boolean): unknown {
    if (name === 'keep') return this.changes(out as KeptChanges)
    if (name === 'mark') return out
    return MOVING.has(name) ? (moved ? 1 : 0) : null
  }

  /** Records every call that changes a store from now on. */
  instrument(store: Store) {
    const index = this.stores.length
    this.stores.push({ store, snapshot: store.getSnapshot(), views: new Map(), asked: new Map(), held: new Map() })
    const methods = store as unknown as Record<string, (...args: ReadonlyArray<unknown>) => unknown>
    for (const name of CALLS) {
      const original = methods[name]
      if (original === undefined) throw new Error(`The store has no ${name}`)
      methods[name] = (...args) => {
        const encoded = this.args(name, args)
        const before = store.getSnapshot()
        const out = original(...args)
        const call = [name, encoded, this.out(name, out, store.getSnapshot() !== before)]
        this.step().calls.push(index === this.stores.length - 1 ? call : [...call, index])
        return out
      }
    }
  }

  /** A store opened on what was kept: what it was given before anything else heard of it. */
  opened(state: KeptState | undefined, projections: Projections | undefined, forgotten: ReadonlyArray<string>) {
    this.step().calls.push(['open', [state === undefined ? null : this.kept(state), projections ?? null, forgotten], null])
  }

  private step() {
    const last = this.steps.at(-1)
    if (last === undefined) throw new Error('No step')
    return last
  }

  private view = (view: CollectionView) => [view.members.map(this.ref), placeOf(view.from), bits(view), view.version]

  /** What the newest store shows, and says of itself, after a step, as it moved since the last. */
  observe(fake: FakeWorkspace, cards: ReadonlyArray<string>) {
    const watched = this.stores.at(-1)
    if (watched === undefined) return
    const { store } = watched
    const before = watched.snapshot
    const now = store.getSnapshot()
    watched.snapshot = now
    const obs: Record<string, unknown> = {}
    const snap: Record<string, unknown> = {}
    const objects = (value: KeptObject) => this.ref(value)
    const cardsMoved = delta(before.cards, now.cards, objects)
    if (cardsMoved !== undefined) snap['cards'] = cardsMoved
    const projectsMoved = delta(before.projects, now.projects, objects)
    if (projectsMoved !== undefined) snap['projects'] = projectsMoved
    const itemsMoved = delta(before.items, now.items, (byId, was) => delta(was ?? NO_ITEMS, byId, objects))
    if (itemsMoved !== undefined) snap['items'] = itemsMoved
    const viewsMoved = delta(before.collections, now.collections, this.view)
    if (viewsMoved !== undefined) snap['collections'] = viewsMoved
    if (before.presses !== now.presses) snap['presses'] = now.presses
    if (Object.keys(snap).length > 0) obs['snap'] = snap

    // Each screen's view, by a short name; a new one says what it is of.
    const screens = screensOf(store)
    const names: Record<string, unknown> = {}
    const values: Record<string, unknown> = {}
    const read = <A>(name: string, of: unknown, value: A, encode: (value: A) => unknown) => {
      if (!this.named.has(name)) {
        this.named.add(name)
        names[name] = of
      }
      if (watched.views.get(name) === value) return
      watched.views.set(name, value)
      values[name] = encode(value)
    }
    read('home', null, screens.home().getSnapshot(), (home) => ({
      cards: home.cards.map(this.ref),
      calls: home.calls.map(({ card, call }) => [this.ref(card), call.id]),
      held: bits(home.held),
    }))
    read('presses', null, screens.pressesHeld().getSnapshot(), (presses) => [...presses])
    read('cards', cards, screens.cardsById(cards).getSnapshot(), (list) => list.map((one) => (one === undefined ? null : this.ref(one))))
    for (const [index, projectId] of fake.projects().entries())
      read(`b${index}`, projectId, screens.board(projectId).getSnapshot(), (board) => ({
        own: board.own === undefined ? null : this.ref(board.own),
        open: board.open.map(this.ref),
        settled: board.settled.map(this.ref),
        total: board.settledTotal,
        oh: bits(board.openHeld),
        sh: bits(board.settledHeld),
      }))
    for (const [index, threadId] of fake.threads().entries())
      read(`t${index}`, threadId, screens.thread(threadId).getSnapshot(), (thread) => ({
        items: thread.items.map(this.ref),
        held: bits(thread.held),
        version: thread.version,
        // Its items by id are the snapshot's own, which `snap` holds to the workspace's.
        byId: thread.byId === now.items.get(threadId) ? 1 : thread.byId.size === 0 ? 0 : -1,
      }))
    if (Object.keys(names).length > 0) obs['vn'] = names
    if (Object.keys(values).length > 0) obs['v'] = values

    // What it says of itself: what each collection it keeps needs, its presses' waits, where it stands.
    const keys = [...store.holding(), ...store.kept()]
    const asked: Record<string, unknown> = {
      held: Object.fromEntries(
        keys.map((key) => [collectionName(key), [needOf(store.needs(key)), needOf(store.older(key)), store.holders(key)]]),
      ),
      checks: store.checks().map((need) => [collectionName(need.key), needOf(need)]),
      nextWait: store.nextWait() ?? null,
      holding: store.holding().map(collectionName),
      kept: store.kept().map(collectionName),
      positions: this.positions(store.positions()),
      cursor: store.cursor(),
      keptGone: store.keptGone(),
      unkept: store.unkept(),
      watched: [...store.watched()],
    }
    // Of what each collection needs, only what moved since the last step, and those no longer kept.
    const held = asked['held'] as Record<string, unknown>
    const heldBefore = watched.held
    watched.held = new Map(Object.entries(held).map(([name, value]) => [name, JSON.stringify(value)]))
    const heldMoved = Object.fromEntries(Object.entries(held).filter(([name, value]) => heldBefore.get(name) !== JSON.stringify(value)))
    const heldGone = [...heldBefore.keys()].filter((name) => !(name in held))
    asked['held'] = Object.keys(heldMoved).length === 0 && heldGone.length === 0 ? undefined : { s: heldMoved, d: heldGone }
    const said: Record<string, unknown> = {}
    for (const [name, value] of Object.entries(asked)) {
      if (value === undefined) continue
      const text = JSON.stringify(value)
      if (watched.asked.get(name) === text) continue
      watched.asked.set(name, text)
      said[name] = value
    }
    if (Object.keys(said).length > 0) obs['q'] = said
    this.step().obs = obs
    this.steps.push({ calls: [] })
  }

  /** Begins again for a store opened anew: its screens' views are its own. */
  reset() {
    this.named.clear()
  }
}

/* ---- The run: the oracle's, with more kinds of press ------------------------------------------------------------- */

/** Pages a few members long, so screens read older pages and parts held begin at a place. */
const PAGES = { items: 2, settled: 1 } as const

/** Every collection a screen may hold: the workspace's, and a thread and a project it has none of. */
const keysOf = (fake: FakeWorkspace): ReadonlyArray<CollectionKey> => [
  { of: 'projects' },
  { of: 'items', threadId: 'thread_none' },
  { of: 'open', projectId: 'proj_none' },
  ...fake.projects().flatMap((projectId): ReadonlyArray<CollectionKey> => [
    { of: 'open', projectId },
    { of: 'settled', projectId },
  ]),
  ...fake.threads().map((threadId): CollectionKey => ({ of: 'items', threadId })),
]

interface Run {
  readonly kept: ReturnType<typeof memoryKept>
  sync: Sync
  scope: Scope.Closeable
}

const renaming = (id: string, title: string): Edit => ({
  kind: 'card',
  id,
  to: (synced) => (synced?.kind === 'card' && synced.task !== null ? { ...synced, task: { ...synced.task, title } } : null),
})

/** Waits on the test's clock until the store is current with what the workspace sent (the oracle's `idle`). */
const idle = (sync: Sync, fake: FakeWorkspace) =>
  Effect.gen(function* () {
    let quiet = 0
    for (let round = 0; round < 2_000 && quiet < 8; round += 1) {
      yield* Effect.yieldNow
      const busy = sync.busy()
      if (busy.gathering) {
        quiet = 0
        yield* TestClock.adjust(GATHER)
        continue
      }
      quiet = !busy.reading && fake.drained() ? quiet + 1 : 0
    }
    if (quiet < 8) return yield* Effect.die(new Error('The store never settled'))
  })

/** Opens the store on what was kept, recording what it was given before anything else heard of it. */
const open = (recorder: Recorder, fake: FakeWorkspace, run: Pick<Run, 'kept'>, scope: Scope.Closeable) =>
  Effect.gen(function* () {
    let state: KeptState | undefined
    let said: Projections | undefined
    // The store reads the projections as it opens, and its watch again each time it starts: a second read before the
    // store is instrumented would be a watch that ran before the recorder heard it.
    let reads = 0
    const kept = { ...run.kept, read: Effect.tap(run.kept.read, (read) => Effect.sync(() => void (state = read))) }
    const workspace = {
      ...fake.workspace,
      projections: Effect.tap(fake.workspace.projections, (read) =>
        Effect.sync(() => {
          reads += 1
          if (reads === 1) said = read
        }),
      ),
    }
    const sync = yield* Scope.provide(makeSync(workspace, { kept, pages: PAGES }), scope)
    if (reads !== 1) throw new Error('The store was heard from before it was instrumented')
    const held = new Set([...sync.store.kept(), ...sync.store.holding()].map(collectionName))
    const forgotten = (state?.collections ?? []).map(({ key }) => collectionName(key)).filter((name) => !held.has(name))
    recorder.reset()
    recorder.opened(state, said, forgotten)
    recorder.instrument(sync.store)
    return sync
  })

const hold = (run: Run, holding: Map<string, number>, key: CollectionKey) =>
  Effect.gen(function* () {
    holding.set(collectionName(key), (holding.get(collectionName(key)) ?? 0) + 1)
    yield* Effect.forkChild(run.sync.hold(key))
  })

const refusal = () => new ApiError({ reason: 'NotFound', message: 'No such task.', code: { _tag: 'NotFound' } })
const closed = () => new ApiError({ reason: 'ConnectionClosed', message: 'Closed.', code: { _tag: 'ConnectionClosed' } })

/** Sends a press: taken, refused by a code, lost on the way and never run, or run with its answer lost. */
const sending = (random: Random, run: () => void): Effect.Effect<void, unknown> => {
  const how = random.below(10)
  return how < 7
    ? Effect.sync(run)
    : how < 8
      ? Effect.fail(refusal())
      : how < 9
        ? Effect.fail('lost')
        : Effect.andThen(Effect.sync(run), Effect.fail(closed()))
}

/**
 * A press of one of four kinds: a rename, whose change the workspace may not tell the objects of; a rename that waits
 * until it shows; a message sent; a card hidden.
 */
const pressing = (recorder: Recorder, random: Random, fake: FakeWorkspace, run: Run, count: { presses: number }, task: string) =>
  Effect.gen(function* () {
    count.presses += 1
    const commandId = `cmd_${count.presses.toString(16).padStart(32, '0')}`
    const kind = random.below(20)
    const threadId = random.pick(fake.threads())
    let press: Press
    let specs: ReadonlyArray<EditSpec>
    let send: Effect.Effect<void, unknown>
    if (kind < 12 || (kind < 17 && threadId === undefined)) {
      const title = `pressed ${count.presses}`
      press = { commandId, edits: [renaming(task, title)] }
      specs = [{ k: 'card', id: task, rename: title }]
      // Now and then the change it causes is one the workspace can't tell the objects of: the press waits for its card
      // to be read as new as that change.
      const unknown = random.chance(0.25)
      send = sending(random, () => fake.rename(task, title, { command: commandId, unknown }))
    } else if (kind < 14) {
      const title = `pressed ${count.presses}`
      press = {
        commandId,
        edits: [{ ...renaming(task, title), until: (synced) => synced.kind === 'card' && synced.task?.title === title }],
      }
      specs = [{ k: 'card', id: task, rename: title, until: title }]
      send = sending(random, () => fake.rename(task, title, { command: commandId }))
    } else if (kind < 17 && threadId !== undefined) {
      const text = `sent ${count.presses}`
      const mine = message({
        id: `item_mine_${count.presses}`,
        threadId,
        sequence: 1_000 + count.presses,
        at: run.sync.store.cursor(),
        text,
      })
      const byWords = random.chance(0.5)
      press = {
        commandId,
        edits: [
          {
            kind: 'item',
            id: mine.id,
            to: () => mine,
            made: byWords ? { madeAs: (object) => object.kind === 'item' && wordsOf(object) === text } : true,
          },
        ],
      }
      specs = [{ k: 'item', id: mine.id, send: recorder.table.ref(mine), made: byWords ? 'words' : 'cause' }]
      send = sending(random, () => void fake.say(threadId, text, { command: commandId }))
    } else {
      press = { commandId, edits: [{ kind: 'card', id: task, to: () => null }] }
      specs = [{ k: 'card', id: task, hide: true }]
      send = sending(random, () => fake.remove(task, { command: commandId }))
    }
    recorder.specs.set(press, specs)
    yield* Effect.exit(run.sync.press(press, send))
  })

/** One thing the workspace, the feed, the client or a screen does: the oracle's step. */
const step = (
  recorder: Recorder,
  random: Random,
  fake: FakeWorkspace,
  run: Run,
  holding: Map<string, number>,
  count: { presses: number; projections: number },
) =>
  Effect.gen(function* () {
    const options = random.chance(0.1) ? { unknown: true } : {}
    const projectId = random.pick(fake.projects())
    const task = random.pick(fake.tasks())
    const threadId = random.pick(fake.threads())
    const roll = random.below(100)
    if (roll < 3) fake.addProject(`project ${roll}`, options)
    else if (roll < 12 && projectId !== undefined) fake.addTask(projectId, `task ${random.below(1000)}`, options)
    else if (roll < 18 && task !== undefined) fake.rename(task, `renamed ${random.below(1000)}`, options)
    else if (roll < 22 && task !== undefined) fake.settle(task, options)
    else if (roll < 25 && task !== undefined) fake.reopen(task, options)
    else if (roll < 27 && task !== undefined) fake.remove(task, options)
    else if (roll < 40 && threadId !== undefined) fake.say(threadId, `said ${random.below(1000)}`, options)
    else if (roll < 43 && threadId !== undefined) {
      const one = random.pick(fake.itemsOf(threadId))
      if (one !== undefined) fake.withdraw(one, options)
    } else if (roll < 45 && threadId !== undefined) {
      const one = random.pick(fake.itemsOf(threadId))
      if (one !== undefined) fake.hide(one, options)
    } else if (roll < 46 && threadId !== undefined) {
      const one = random.pick(fake.itemsOf(threadId))
      if (one !== undefined) fake.edit(one, `edited ${random.below(1000)}`, options)
    } else if (roll < 47 && threadId !== undefined) fake.rewrite(threadId, options)
    else if (roll < 50 && threadId !== undefined) fake.touch(threadId)
    else if (roll < 52 && projectId !== undefined) fake.renameProject(projectId, `project ${random.below(1000)}`, options)
    else if (roll < 65) fake.deliver()
    else if (roll < 72) {
      const key = random.pick(keysOf(fake))
      if (key !== undefined) yield* hold(run, holding, key)
    } else if (roll < 77) {
      const name = random.pick([...holding.keys()])
      const key = keysOf(fake).find((one) => collectionName(one) === name)
      if (name !== undefined && key !== undefined) {
        const left = (holding.get(name) ?? 1) - 1
        if (left === 0) holding.delete(name)
        else holding.set(name, left)
        yield* run.sync.release(key)
      }
    } else if (roll < 80) {
      // A screen reaches the end of what it holds: one that holds a part from a place, where one does.
      const views = run.sync.store.getSnapshot().collections
      const paged = [...holding.keys()].filter((name) => Array.isArray(views.get(name)?.from))
      const name = random.pick(paged.length > 0 ? paged : [...holding.keys()])
      const key = keysOf(fake).find((one) => collectionName(one) === name)
      if (key !== undefined) yield* Effect.forkChild(run.sync.older(key))
    } else if (roll < 85 && task !== undefined) yield* pressing(recorder, random, fake, run, count, task)
    else if (roll < 88) fake.pauseReads()
    else if (roll < 91) fake.resumeReads(random.chance(0.5) ? random.shuffle : undefined)
    else if (roll < 92 && projectId !== undefined) fake.restartLog(projectId)
    else if (roll < 96) yield* TestClock.adjust(random.below(LET_GO * 1.5))
    else if (roll < 97) for (const key of keysOf(fake)) yield* hold(run, holding, key)
    else if (roll < 98) {
      count.projections += 1
      fake.setProjections({ card: count.projections, item: 1, project: 1 })
      fake.endWatches()
    } else if (roll < 99) {
      if (random.chance(0.5) && projectId !== undefined) fake.restartLog(projectId, 'elsewhere')
      else fake.refuseWatches()
    } else yield* reopen(recorder, run, fake, holding)
    for (let turn = 0; turn < 4; turn += 1) yield* Effect.yieldNow
    yield* TestClock.adjust(random.below(30))
  })

/** The client closes, keeping what it holds, and opens again on it; its screens hold what they held. */
const reopen = (recorder: Recorder, run: Run, fake: FakeWorkspace, holding: Map<string, number>) =>
  Effect.gen(function* () {
    yield* Scope.close(run.scope, Exit.void)
    run.scope = yield* Scope.make()
    run.sync = yield* open(recorder, fake, run, run.scope)
    yield* Effect.forkChild(run.sync.hold({ of: 'projects' }))
    for (const [name, times] of holding) {
      const key = keysOf(fake).find((one) => collectionName(one) === name)
      if (key !== undefined) for (let time = 0; time < times; time += 1) yield* Effect.forkChild(run.sync.hold(key))
    }
  })

const runSeed = (seed: number) =>
  Effect.gen(function* () {
    const recorder = new Recorder()
    const random = seeded(seed)
    const fake = makeFakeWorkspace()
    for (let project = 0; project < 5; project += 1) {
      const projectId = fake.addProject(`project ${project}`)
      for (let task = 0; task < 4; task += 1) fake.addTask(projectId, `task ${project}.${task}`)
    }
    // Longer than a page: threads with a few messages, and boards with a task or two settled.
    for (const threadId of fake.threads()) for (let said = 0; said < 3; said += 1) fake.say(threadId, `first ${said}`)
    for (const [index, task] of fake.tasks().entries()) if (index % 3 === 0) fake.settle(task)
    // The cards a coordinator's conversation reads by id: four of the first, and one no workspace has.
    const cards = [...fake.tasks().slice(0, 4), 'task_none']
    fake.setProjections({ card: 0, item: 1, project: 1 })
    fake.deliver()
    const kept = memoryKept()
    const scope = yield* Scope.make()
    const run: Run = { kept, scope, sync: yield* open(recorder, fake, { kept }, scope) }
    const holding = new Map<string, number>()
    const count = { presses: 0, projections: 0 }
    fake.pauseReads()
    yield* Effect.forkChild(run.sync.hold({ of: 'projects' }))
    for (let first = 0; first < 3; first += 1) {
      const key = random.pick(keysOf(fake))
      if (key !== undefined) yield* hold(run, holding, key)
      yield* TestClock.adjust(GATHER)
      fake.rename(random.pick(fake.tasks()) ?? '', `renamed cold ${first}`)
      fake.deliver()
    }
    fake.resumeReads(random.shuffle)
    recorder.observe(fake, cards)
    for (let at = 0; at < STEPS; at += 1) {
      yield* step(recorder, random, fake, run, holding, count)
      recorder.observe(fake, cards)
    }
    // Everything sent and read, every press done with by its cause or its time, and every collection caught up.
    fake.resumeReads()
    fake.deliver()
    yield* idle(run.sync, fake)
    recorder.observe(fake, cards)
    for (let round = 0; round < 20 && run.sync.store.getSnapshot().presses.length > 0; round += 1) {
      yield* TestClock.adjust(WAITS.sent / 10)
      yield* idle(run.sync, fake)
      recorder.observe(fake, cards)
    }
    yield* TestClock.adjust(LET_GO * 2)
    yield* idle(run.sync, fake)
    recorder.observe(fake, cards)
    yield* Scope.close(run.scope, Exit.void)
    const steps = recorder.steps.filter((one) => one.obs !== undefined || one.calls.length > 0)
    return { seed, table: recorder.table.entries, steps }
  })

/**
 * The fake workspace's ids and checkpoints are 32 hex digits, mostly zeros: each is written `~` and its digits without
 * the zeros before them (`proj_~1f` for `proj_0000…001f`), and read back by padding them again. Nothing else the fake
 * says has a `~` in it.
 */
const short = (text: string) => {
  if (text.includes('~')) throw new Error('A vector with a ~ in it, which a short id would be read as')
  return text.replaceAll(/(?<![0-9a-f])[0-9a-f]{32}(?![0-9a-f])/g, (hex) => `~${hex.replace(/^0+(?=.)/, '')}`)
}

/** A vector as written: one line for each entry of its table and each step, so a change reads as lines. */
const write = (vector: { readonly seed: number; readonly table: ReadonlyArray<unknown>; readonly steps: ReadonlyArray<unknown> }) =>
  short(
    [
      `{"seed":${vector.seed},`,
      `"table":[\n${vector.table.map((one) => JSON.stringify(one)).join(',\n')}\n],`,
      `"steps":[\n${vector.steps.map((one) => JSON.stringify(one)).join(',\n')}\n]}`,
      '',
    ].join('\n'),
  )

const stale: Array<string> = []
let bytes = 0
for (let seed = 1; seed <= SEEDS; seed += 1) {
  const vector = await Effect.runPromise(Effect.provide(Effect.scoped(runSeed(seed)), TestClock.layer()))
  const text = write(vector)
  bytes += text.length
  const file = join(output, `seed-${String(seed).padStart(2, '0')}.json`)
  let before: string | undefined
  try {
    before = readFileSync(file, 'utf8')
  } catch {
    before = undefined
  }
  if (before === text) continue
  stale.push(file)
  if (!check) writeFileSync(file, text)
}

if (check && stale.length > 0) {
  process.stderr.write(
    `store-vectors: ${stale.length} vectors are stale; run bun apps/native/scripts/storeVectors.ts\n${stale.join('\n')}\n`,
  )
  process.exit(1)
}
process.stdout.write(
  `store-vectors: ${SEEDS} seeds, ${(bytes / 1_048_576).toFixed(2)} MB${check ? ', current' : `; ${stale.length} files written`}\n`,
)
