/*
 * The store's vectors: the TypeScript store (@althar/client-store) run as its oracle test runs it (its
 * tests/sync/oracle.test.ts) — a fake workspace changed at random, the feed sent now and then, reads landing behind it
 * and out of order, logs restarted, the watch refused or broken, the workspace upgraded, the client closed and opened
 * again on what it kept, screens holding and letting go, and presses taken, refused, lost or left unanswered — each seed
 * the same run every time; and a run written out by hand of what those come to rarely or never (`runScripted`). It
 * records every call that changes the store, and what the driver asks of it (whether a read was overtaken), with what
 * it was given and what it gave, and after each step what a screen reads of it: what moved in its snapshot, each
 * screen's view that moved, what it needs, and how often it told its listeners. The Rust store
 * (apps/native/crates/store) replays each call and must show the same (tests/vectors.rs).
 *
 * It writes apps/native/crates/store/tests/vectors/seed-NN.json and scripted.json; the driver's scenarios
 * (scenarios.json) and what the contract's schemas decode (decoded.json, and the shapes the Rust store decodes by,
 * src/wire/shapes.json), each said where it is made below. With `--check` it writes nothing and fails where those files
 * aren't what it would write.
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
 *   where that differs from the last step; `l`, how many times the stores told their listeners since the last step, that
 *   one moved and that one heard the feed, where they did.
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
  makeStore,
  makeSync,
  type Need,
  type Pages,
  type Press,
  type Projections,
  screensOf,
  type Snapshot,
  type Store,
  type Sync,
  WAITS,
  GATHER,
} from '@althar/client-store'
import {
  boardTask,
  type FakeWorkspace,
  listedProject,
  makeFakeWorkspace,
  memoryKept,
  message,
  ownCard,
  type Random,
  seeded,
  taskCard,
  wordsOf,
} from '@althar/client-store/testing'
import {
  ApiError,
  CardObject,
  type CollectionAsk,
  type CollectionKey,
  collectionName,
  CollectionRead,
  type CollectionsRead,
  FeedObjects,
  type FeedObject,
  type FeedPositions,
  GoneObject,
  HeardEvent,
  ItemObject,
  ProjectObject,
  WatchEvent,
} from '@althar/contracts'
import { Arbitrary, Clock, Effect, Exit, Schema, type SchemaAST, Scope } from 'effect'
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
const CALLS = [...MOVING, 'release', 'mark', 'watching', 'keep', 'keepAgainWhole', 'overtaken'] as const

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
  /** How many times the stores told their listeners since the last step: that one moved (`subscribe`), and that one heard the feed (`onHeard`). */
  private told: [number, number] = [0, 0]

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
      case 'overtaken':
        return [collectionName(args[0] as CollectionKey), args[1]]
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
    if (name === 'mark' || name === 'overtaken') return out
    return MOVING.has(name) ? (moved ? 1 : 0) : null
  }

  /** Records every call that changes a store from now on. */
  instrument(store: Store) {
    const index = this.stores.length
    this.stores.push({ store, snapshot: store.getSnapshot(), views: new Map(), asked: new Map(), held: new Map() })
    store.subscribe(() => void (this.told[0] += 1))
    store.onHeard(() => void (this.told[1] += 1))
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

  /** What a store says of a collection, asked outright (`needs`, `older`), as the driver asks it. */
  said(store: Store, name: 'needs' | 'older', key: CollectionKey) {
    const out = needOf(store[name](key))
    this.step().calls.push([name, [collectionName(key)], out])
    return out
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
  observe(fake: Pick<FakeWorkspace, 'projects' | 'threads'>, cards: ReadonlyArray<string>) {
    const watched = this.stores.at(-1)
    if (watched === undefined) return
    const { store } = watched
    const before = watched.snapshot
    const now = store.getSnapshot()
    watched.snapshot = now
    const obs: Record<string, unknown> = {}
    // How many times the stores told their listeners since the last step, where they did.
    if (this.told.some((times) => times > 0)) obs['l'] = this.told
    this.told = [0, 0]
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

/* ---- A run written out: what the random ones come to rarely or never --------------------------------------------- */

/** The fake's ids' digits: 32 hex digits, which a vector writes short. */
const hex = (number: number) => number.toString(16).padStart(32, '0')

/*
 * The store alone, given by hand what the seeded runs come to rarely or never: a change heard again, one after a gap and
 * one of another history at the same place, an event of a kind it doesn't know; a log restarted to no position; more
 * changes than the store remembers, and a read landing behind them all; reads of a collection forgotten meanwhile, of
 * another version, that the workspace has none of, answered in a way the client doesn't know or not at all; presses
 * whose change names them but brings none of what they made, a press sent twice, answered once lost and refused unheld;
 * a project gone, and one whose coordinator goes; and Home's cards made at the same moment, which go by their ids as
 * the person's language sorts them. Written as a seed's run is (`scripted.json`).
 */
const runScripted = () => {
  const recorder = new Recorder()
  const store = makeStore()
  recorder.opened(undefined, undefined, [])
  recorder.instrument(store)
  const workspaceId = `wksp_${hex(1)}`
  const P = `proj_${hex(2)}`
  const Q = `proj_${hex(3)}`
  const T1 = 'thread_one'
  const T2 = 'thread_two'
  const COORD = 'thread_coordinator'
  const world = { projects: () => [P, Q], threads: () => [T1, T2, COORD, 'thread_none'] }
  // Ids Home has made at the same moment, which go as the person's language sorts them, not by their code units: case
  // and accents after the letters, `_` before `-`, digits as text.
  const ids = ['task_b', 'Task_c', 'task_A', 'task-a', 'task_a', 'tâsk_a', 'task_10', 'task_9', 'TASK_B', 'task_ä']
  const cards = [...ids.slice(0, 4), 'task_none']
  const sameMoment = '2026-02-01T00:00:00.000Z'
  let now = 1_000
  const observe = () => {
    recorder.observe(world, cards)
    now += 10
  }

  const itemsOf = (threadId: string): CollectionKey => ({ of: 'items', threadId })
  const openOf = (projectId: string): CollectionKey => ({ of: 'open', projectId })
  const settledOf = (projectId: string): CollectionKey => ({ of: 'settled', projectId })
  const projects: CollectionKey = { of: 'projects' }

  // The workspace's order, and where each log stands.
  let cursor = 10
  const sequences = new Map([
    [workspaceId, 1],
    [P, 1],
    [Q, 1],
  ])
  const positions: FeedPositions = {
    workspaceId,
    logs: [...sequences].map(([log, sequence]) => ({ log, sequence, checkpoint: hex(sequence) })),
  }
  const change = (
    log: string,
    more: {
      readonly type?: string
      readonly id?: string
      readonly projectId?: string | null
      readonly threadId?: string
      readonly objects?: ReadonlyArray<FeedObject>
      readonly command?: string
      readonly sequence?: number
      readonly checkpoint?: string
    } = {},
  ): HeardEvent => {
    const sequence = more.sequence ?? (sequences.get(log) ?? 0) + 1
    sequences.set(log, sequence)
    cursor += 1
    return {
      _tag: 'Changed',
      cursor,
      log,
      sequence,
      checkpoint: more.checkpoint ?? hex(sequence),
      aggregateType: more.type ?? 'task',
      aggregateId: more.id ?? 'task_b',
      projectId: more.projectId === undefined ? (log === workspaceId ? null : log) : more.projectId,
      threadId: more.threadId ?? null,
      ...(more.objects === undefined ? {} : { objects: more.objects }),
      ...(more.command === undefined ? {} : { command: more.command }),
    }
  }
  const answer = (collections: ReadonlyArray<unknown>, at = cursor) => ({ cursor: at, positions, collections }) as CollectionsRead
  // Each read's own objects, as a workspace sends them: the Rust store, given them from JSON, never has the same object twice.
  const range = (
    members: ReadonlyArray<FeedObject>,
    from: ReadonlyArray<string | number> | null = null,
    version: number | null = null,
    log: string | null = null,
  ) => ({
    _tag: 'Range',
    members: members.map((one) => structuredClone(one)),
    from,
    version,
    log,
  })
  const read = (asks: ReadonlyArray<CollectionAsk>, collections: ReadonlyArray<unknown>, at = cursor) =>
    store.read(asks, answer(collections, at), now, store.mark())
  const newest = (...keys: ReadonlyArray<CollectionKey>): ReadonlyArray<CollectionAsk> => keys.map((key) => ({ key }))

  const card = (id: string, projectId: string, at: number, settledAt: string | null = null) =>
    taskCard({ projectId, at, task: boardTask({ id, threadId: `thread_of_${id}`, title: id, createdAt: sameMoment, settledAt }) })
  const projectA = (at: number, coordinatorThreadId: string | null) => listedProject({ id: P, at, name: 'Alpha', coordinatorThreadId })
  const projectB = listedProject({ id: Q, at: 5, name: 'Beta' })
  const first = message({ id: 'item_1', threadId: T1, sequence: 1, at: 5, text: 'hello' })
  const second = message({ id: 'item_2', threadId: T1, sequence: 2, at: 5, text: 'hello again' })
  // At the same place as the second: the two go by their keys.
  const beside = message({ id: 'item_3', threadId: T1, sequence: 2, at: 5, text: 'beside it' })
  const openCards = ids.map((id) => card(id, P, 5))
  const settledCard = card('task_settled', P, 5, '2026-02-02T00:00:00.000Z')
  const qOpen = card('task_q', Q, 5)
  const qSettled = card('task_q_settled', Q, 5, '2026-02-02T00:00:00.000Z')

  let presses = 0
  const pressing = (edit: EditSpec, made?: KeptObject) => {
    presses += 1
    const commandId = `cmd_${hex(presses)}`
    const edits: ReadonlyArray<Edit> =
      edit.k === 'item' && made !== undefined
        ? [
            {
              kind: 'item',
              id: made.id,
              to: () => made,
              made: edit.made === 'words' ? { madeAs: (object) => object.kind === 'item' && wordsOf(object) === wordsOf(made) } : true,
            },
          ]
        : 'rename' in edit
          ? [renaming(edit.id, edit.rename)]
          : [{ kind: 'card', id: edit.id, to: () => null }]
    const press: Press = { commandId, edits }
    recorder.specs.set(press, [edit])
    store.press(press, now)
    return { commandId, press }
  }
  const sending = (threadId: string, text: string, made: 'cause' | 'words') => {
    const mine = message({ id: `item_mine_${presses + 1}`, threadId, sequence: 100 + presses, at: cursor, text })
    return pressing({ k: 'item', id: mine.id, send: recorder.table.ref(mine), made }, mine)
  }

  // Home before anything is held, then every collection held, and the threads the watch follows.
  observe()
  for (const key of [projects, openOf(P), settledOf(P), itemsOf(T1), itemsOf(T2), openOf(Q), settledOf(Q)]) store.hold(key)
  store.watching(new Set([T1, COORD]))
  observe()

  // The first read: where the watch starts.
  read(newest(projects, openOf(P), settledOf(P), itemsOf(T1), openOf(Q), settledOf(Q)), [
    range([projectA(5, COORD), projectB]),
    range([...openCards, ownCard(P, 5)], null, null, P),
    range([settledCard], null, null, P),
    range([first, second, beside], null, 1, P),
    range([qOpen, ownCard(Q, 5)], null, null, Q),
    range([qSettled], null, null, Q),
  ])
  observe()

  // What it needs of a collection it holds and of one it doesn't, and whether a read was overtaken.
  recorder.said(store, 'needs', itemsOf('thread_none'))
  recorder.said(store, 'older', itemsOf(T1))
  store.overtaken(itemsOf('thread_none'), 1)
  store.overtaken(openOf(P), 1)
  observe()

  // The change where it stands, heard again; a project whose coordinator goes, on the workspace's log; one it doesn't know.
  store.heard(
    [
      change(P, { sequence: 1 }),
      change(workspaceId, { type: 'project', id: P, objects: [projectA(cursor + 1, null)] }),
      { _tag: 'Unknown' } as HeardEvent,
    ],
    now,
  )
  observe()
  // Another history at the same place, then a gap: each log read again from where it goes on.
  store.heard([change(Q, { sequence: 1, checkpoint: hex(0xbeef) })], now)
  observe()
  store.heard([change(P, { sequence: 5 })], now)
  observe()
  // A log restarted to no position: the store forgets where it stood there, and takes the next change as where it stands.
  store.heard([{ _tag: 'SnapshotRequired', log: Q, why: 'too_old', position: null }], now)
  store.heard([change(Q, { sequence: 7 })], now)
  observe()

  // Read again after the restart, while the feed brings an item later than the read: it stays.
  {
    const mark = store.mark()
    const at = cursor
    const late = message({ id: 'item_late', threadId: T1, sequence: 4, at: cursor + 1, text: 'late' })
    store.heard([change(P, { type: 'user_input', id: late.id, threadId: T1, objects: [late] })], now)
    store.read(newest(itemsOf(T1)), answer([range([first, second], null, 1, P)], at), now, mark)
  }
  // A read given no mark of its own.
  store.read(
    newest(openOf(P), settledOf(P), projects),
    answer([
      range([...openCards, ownCard(P, 5)], null, null, P),
      range([settledCard], null, null, P),
      range([projectA(cursor, null), projectB]),
    ]),
    now,
  )
  // One forgotten while it was read.
  {
    const mark = store.mark()
    store.release(itemsOf(T2))
    store.forget(itemsOf(T2))
    store.read(
      newest(itemsOf(T2)),
      answer([range([message({ id: 'item_t2', threadId: T2, sequence: 1, at: 5, text: 'two' })], null, 1, P)]),
      now,
      mark,
    )
  }
  observe()

  // Read whole, then its newest page again: it holds all of it still. An older page of another version, and what moved
  // since of another: it is read afresh.
  read(newest(itemsOf(T1)), [range([second], [2], 1, P)])
  observe()
  read([{ key: itemsOf(T1), before: [2] }], [range([first], null, 2, P)])
  observe()
  read(newest(itemsOf(T1)), [range([first, second], null, 2, P)])
  read([{ key: itemsOf(T1), since: { cursor, version: 2 } }], [{ _tag: 'Changes', members: [], version: 3, log: P }])
  observe()
  // An answer this client doesn't know, and one cut short.
  read(newest(openOf(Q), settledOf(Q)), [{ _tag: 'Unknown' }])
  observe()

  // None of it: of one not held, an older page, and one held with its members.
  read(newest(itemsOf('thread_none')), [{ _tag: 'NotFound' }])
  read(newest(itemsOf(T1)), [range([first, second], null, 3, P)])
  read([{ key: itemsOf(T1), before: [2] }], [{ _tag: 'NotFound' }])
  observe()
  read(newest(itemsOf(T1)), [range([first, second], null, 3, P)])
  read(newest(openOf(Q), settledOf(Q)), [range([qOpen, ownCard(Q, 5)], null, null, Q), range([qSettled], null, null, Q)])
  observe()
  read(newest(openOf(Q)), [{ _tag: 'NotFound' }])
  observe()

  // A project gone, then a read landing older than its going, which doesn't bring it back.
  {
    const mark = store.mark()
    const at = cursor
    store.heard([change(workspaceId, { type: 'project', id: Q, objects: [{ kind: 'gone', of: 'project', id: Q, at: cursor + 1 }] })], now)
    store.read(newest(projects), answer([range([projectA(at, null), { kind: 'gone', of: 'project', id: Q, at }])], at), now, mark)
  }
  observe()

  // Presses whose change names them but brings none of what they made: its thread current through that change, a later
  // one moving it after, a thread held but not read, and a message it knows by its words, which comes after.
  {
    const { commandId } = sending(T1, 'mine one', 'cause')
    store.heard(
      [change(P, { type: 'user_input', id: 'item_mine_1', threadId: T1, objects: [card('task_b', P, cursor + 1)], command: commandId })],
      now,
    )
    observe()
  }
  {
    const { commandId } = sending(T1, 'mine two', 'cause')
    store.heard(
      [
        change(P, { type: 'user_input', threadId: T1, objects: [], command: commandId }),
        change(P, { type: 'thread', id: T1, threadId: T1 }),
      ],
      now,
    )
    observe()
  }
  {
    store.hold(itemsOf(T2))
    const { commandId } = sending(T2, 'mine three', 'cause')
    store.heard([change(P, { type: 'user_input', threadId: T2, objects: [], command: commandId })], now)
    observe()
  }
  {
    read(newest(itemsOf(T1)), [range([first, second], null, 3, P)])
    const { commandId } = sending(T1, 'hello again', 'words')
    store.heard([change(P, { type: 'user_input', threadId: T1, objects: [card('task_b', P, cursor + 1)], command: commandId })], now)
    observe()
    const said = message({ id: 'item_said', threadId: T1, sequence: 9, at: cursor + 1, text: 'hello again' })
    store.heard([change(P, { type: 'user_input', id: said.id, threadId: T1, objects: [said] })], now)
    observe()
  }
  // A press sent twice, one answered once it was lost, one refused that the store doesn't hold.
  {
    const edit: EditSpec = { k: 'card', id: 'task_b', rename: 'pressed twice' }
    const { commandId } = pressing(edit)
    const again: Press = { commandId, edits: [renaming('task_b', 'pressed twice')] }
    recorder.specs.set(again, [edit])
    store.press(again, now)
    const lost = pressing({ k: 'card', id: 'task_A', hide: true })
    store.lost(lost.commandId, now)
    store.answered(lost.commandId, now)
    store.refused(`cmd_${hex(0xfff)}`)
    observe()
  }
  // A collection let go that no screen held, one forgotten that a screen holds, and a project's open cards forgotten.
  store.release(itemsOf('thread_none'))
  store.forget(openOf(P))
  store.release(openOf(Q))
  store.forget(openOf(Q))
  observe()

  // More changes than the store remembers, then a read asked before them: it is out of date from just after it.
  {
    const mark = store.mark()
    const at = cursor
    store.heard(
      Array.from({ length: 4_100 }, () => change(P)),
      now,
    )
    observe()
    store.read(newest(openOf(P)), answer([range([...openCards, ownCard(P, 5)], null, null, P)], at), now, mark)
    store.overtaken(openOf(P), mark)
    observe()
  }

  // What it keeps, and all of it again.
  now += LET_GO * 2
  store.tick(now)
  store.keep()
  store.keepAgainWhole()
  store.keep()
  observe()
  const steps = recorder.steps.filter((one) => one.obs !== undefined || one.calls.length > 0)
  return { seed: 0, table: recorder.table.entries, steps }
}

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

/* ---- What the contract's schemas make of an object a newer workspace sends ---------------------------------------- */

/*
 * A client decodes what a workspace sends by the contract's schemas, which make of what a newer workspace says what
 * this client can show (versions/open.ts): a struct keeps only its own fields; an open union's member it doesn't know
 * reads as its fallback, as null (a thread's item, `KnownOrNull`) or is left out of its list (a card's calls,
 * `KnownArray`); open literals' other text reads as their fallback (a gone object's `of`). The Rust store decodes the
 * objects it keeps by the same shapes, worked out here from the schemas (crates/store/src/wire/shapes.json, read by
 * its wire/shapes.rs), and is held to what the schemas decode: objects of each kind as a newer workspace may send them,
 * drawn from the schemas' own encoded side, with a field of their own added to every struct, each beside what the
 * schemas decode it as (tests/vectors/decoded.json, read by tests/decoded.rs).
 */

/*
 * A shape, as the Rust store decodes by it:
 *   '*'                          the value as sent
 *   number                       the shape at that index of the table (a struct, made once)
 *   { o, q?, t? }                a struct: only its fields `o`, each by its shape; `q` those it may leave out; `t` those
 *                                said as literals, which tell it from the others of a union
 *   { r }                        a record: each value by its shape
 *   { a }                        a list: each by its shape
 *   { k, m, f, n?, d? }          an open union by `k`: a member by its tag in `m`; one it doesn't know `{ [k]: f }`, or
 *                                null where `n` (KnownOrNull), or left out of its list where `d` (KnownArray)
 *   { w, c }                     an open union `w` some of whose members a newer workspace may narrow in ways this client
 *                                doesn't know (HeardSchedule): one whose narrowing, by its tag in `c`, doesn't hold reads as
 *                                the union's fallback. Each field's, where it is said: `{ l }`, one of these; or `{ a, m, s, p? }`,
 *                                at most `m` structs, their fields `a` each one of these, and `s`, the field with words, its
 *                                most characters and the match whose words are a pattern (`p`), which must read
 *   { l, f }                     open literals: one of `l`, or `f`
 *   { u }                        a union: the first of `[kind, shape]` the value is of
 */
type Shape = string | number | { readonly [key: string]: unknown }
// The schemas' own nodes, read as plain data: each kind's fields are the AST's (SchemaAST).
// oxlint-disable-next-line typescript/no-explicit-any
type Ast = { readonly _tag: SchemaAST.AST['_tag'] } & Record<string, any>

const shapes = () => {
  const table: Array<Shape> = []
  const made = new Map<unknown, number>()
  const problems: Array<string> = []

  const literals = (ast: Ast): ReadonlyArray<string | number | boolean> | undefined => {
    if (ast._tag === 'Literal') return [ast.literal]
    if (ast._tag === 'Union' && ast.types.every((one: Ast) => one._tag === 'Literal')) return ast.types.map((one: Ast) => one.literal)
    return undefined
  }
  const tagsOf = (ast: Ast, key: string): ReadonlyArray<string> => {
    const field = ast._tag === 'Objects' ? ast.propertySignatures.find((one: Ast) => one.name === key)?.type : undefined
    return (field === undefined ? [] : (literals(field) ?? [])).filter((one): one is string => typeof one === 'string')
  }
  /** OpenUnion's fallback: `{ [key]: fallback }`, decoded from a key none of the members say. */
  const fallbackOf = (ast: Ast): { readonly key: string; readonly fallback: string } | undefined => {
    if (ast._tag !== 'Objects' || ast.encoding === undefined || ast.propertySignatures.length !== 1) return undefined
    const [only] = ast.propertySignatures
    return only.type._tag === 'Literal' ? { key: only.name, fallback: only.type.literal } : undefined
  }
  const kindOf = (ast: Ast): string => {
    switch (ast._tag) {
      case 'Objects':
        return 'o'
      case 'Arrays':
        return 'a'
      case 'String':
      case 'TemplateLiteral':
        return 's'
      case 'Number':
        return 'n'
      case 'Boolean':
        return 'b'
      case 'Null':
        return 'z'
      case 'Undefined':
        return 'v'
      case 'Literal':
        return ast.literal === null ? 'z' : typeof ast.literal === 'string' ? 's' : typeof ast.literal === 'number' ? 'n' : 'b'
      case 'Suspend':
        return kindOf(ast.thunk())
      default:
        return '*'
    }
  }

  const open = (ast: Ast, path: string): { readonly [key: string]: unknown } | undefined => {
    if (ast._tag !== 'Union') return undefined
    const last = fallbackOf(ast.types.at(-1))
    if (last === undefined) return undefined
    const members: Record<string, Shape> = {}
    const each = (one: Ast) => {
      if (one._tag === 'Union') return one.types.forEach(each)
      const shape = of(one, `${path}<${tagsOf(one, last.key).join('|')}>`)
      for (const tag of tagsOf(one, last.key)) members[tag] = shape
      if (tagsOf(one, last.key).length === 0) problems.push(`${path}: a member of an open union says no ${last.key}`)
    }
    ast.types.slice(0, -1).forEach(each)
    return { k: last.key, m: members, f: last.fallback }
  }

  /** A field's own type, where it may be left out. */
  const said = (ast: Ast): Ast => (ast._tag === 'Union' && ast.types.at(-1)._tag === 'Undefined' ? ast.types[0] : ast)
  /** The most a schema's `isMaxLength` lets through. */
  const mostOf = (ast: Ast): number | undefined =>
    ast.checks?.find((one: Ast) => one.annotations?.representation?.id === 'effect/schema/isMaxLength')?.annotations.representation.payload
      .maxLength
  /** What narrows an event, and what it may be: its label's match, and its filters, whose fields its own check says. */
  const narrowing = (member: Ast, path: string): Record<string, unknown> => {
    const by: Record<string, unknown> = {}
    for (const field of member.propertySignatures) {
      const type = said(field.type)
      if (field.name === 'match') by.match = { l: literals(type) }
      if (field.name !== 'only') continue
      const filter: Ast = type.rest[0]
      const part = (name: string): Ast => filter.propertySignatures.find((one: Ast) => one.name === name).type
      const takes = (only: ReadonlyArray<unknown>) => type.checks.every((check: Ast) => check.run(only, type, {}) === undefined)
      const fields = (literals(part('field')) ?? []).filter((name) => takes([{ field: name, match: 'contains', value: 'x' }]))
      const [most, longest] = [mostOf(type), mostOf(part('value'))]
      if (most === undefined || longest === undefined) problems.push(`${path}: filters of any number, or any length`)
      by.only = { a: { field: fields, match: literals(part('match')) }, m: most, s: ['value', longest], p: ['match', 'matches'] }
    }
    return by
  }
  /** An open union, then its members again, narrowed as only a newer workspace does, each decoded as the union's fallback. */
  const narrowed = (ast: Ast, path: string): Shape | undefined => {
    if (ast.types.length !== 2) return undefined
    const union = open(ast.types[0], path)
    const last = fallbackOf(ast.types[0]._tag === 'Union' ? ast.types[0].types.at(-1) : ast)
    const again: ReadonlyArray<Ast> = ast.types[1]._tag === 'Union' ? ast.types[1].types : [ast.types[1]]
    if (union === undefined || last === undefined) return undefined
    if (!again.every((one) => fallbackOf(one)?.key === last.key && fallbackOf(one)?.fallback === last.fallback)) return undefined
    const by: Record<string, unknown> = {}
    const each = (one: Ast) => {
      if (one._tag === 'Union') return one.types.forEach(each)
      const how = narrowing(one, path)
      if (Object.keys(how).length > 0) for (const tag of tagsOf(one, last.key)) by[tag] = how
    }
    ast.types[0].types.slice(0, -1).forEach(each)
    return { w: union, c: by }
  }

  const of = (ast: Ast, path: string): Shape => {
    if (ast._tag === 'Suspend') return of(ast.thunk(), path)
    const known = made.get(ast)
    if (known !== undefined) return known
    if (ast.encoding !== undefined) {
      const from: Ast = ast.encoding.at(-1).to
      // KnownOrNull: anything, from null or an open union.
      if (ast._tag === 'Unknown' && from._tag === 'Union' && from.types.length === 2 && from.types[1]._tag === 'Null') {
        const union = open(from.types[0], path)
        if (union !== undefined) return { ...union, n: 1 }
      }
      // KnownArray: a list of anything, from a list of an open union.
      if (ast._tag === 'Arrays' && from._tag === 'Arrays' && from.elements.length === 0 && from.rest.length === 1) {
        const union = open(from.rest[0], path)
        if (union !== undefined) return { a: { ...union, d: 1 } }
      }
      problems.push(`${path}: ${ast._tag} decoded from ${from._tag}, which the shapes don't say`)
      return '*'
    }
    switch (ast._tag) {
      case 'Objects': {
        if (ast.indexSignatures.length > 0) {
          if (ast.propertySignatures.length > 0) problems.push(`${path}: a record with fields`)
          const value = of(ast.indexSignatures[0].type, `${path}[*]`)
          return value === '*' ? '*' : { r: value }
        }
        // Made once, and named by its place in the table: a struct may hold itself, through a suspended schema.
        const at = table.length
        made.set(ast, at)
        table.push('*')
        const fields: Record<string, Shape> = {}
        const optional: Array<string> = []
        const tags: Record<string, ReadonlyArray<unknown>> = {}
        for (const field of ast.propertySignatures) {
          fields[field.name] = of(field.type, `${path}.${String(field.name)}`)
          if (field.type.context?.isOptional === true) optional.push(field.name)
          const said = literals(field.type)
          if (said !== undefined) tags[field.name] = said
        }
        table[at] = {
          o: fields,
          ...(optional.length > 0 ? { q: optional } : {}),
          ...(Object.keys(tags).length > 0 ? { t: tags } : {}),
        }
        return at
      }
      case 'Arrays': {
        if (ast.elements.length > 0) problems.push(`${path}: a tuple`)
        const each = ast.rest.length === 0 ? '*' : of(ast.rest[0], `${path}[]`)
        return each === '*' ? '*' : { a: each }
      }
      case 'Union': {
        const union = open(ast, path) ?? narrowed(ast, path)
        if (union !== undefined) return union
        // OpenLiterals: the literals, and any other text decoded as the fallback.
        const last: Ast = ast.types.at(-1)
        if (last._tag === 'Literal' && last.encoding !== undefined) {
          const said: Array<unknown> = []
          const each = (one: Ast) => (one._tag === 'Union' ? one.types.forEach(each) : said.push(one.literal))
          ast.types.slice(0, -1).forEach(each)
          return { l: said, f: last.literal }
        }
        // A union within a union is one union, but for an open one, which decodes as its own.
        const flat = (one: Ast): ReadonlyArray<Ast> =>
          one._tag === 'Union' && fallbackOf(one.types.at(-1)) === undefined && one.types.at(-1).encoding === undefined
            ? one.types.flatMap(flat)
            : [one]
        const members = ast.types.flatMap(flat).map((one: Ast, index: number) => [kindOf(one), of(one, `${path}|${index}`)] as const)
        // As sent, but where undefined, which crosses the wire as null, is one where null isn't: it leaves its field out.
        const kinds = members.map(([kind]: readonly [string, Shape]) => kind)
        const leftOut = kinds.includes('v') && !kinds.includes('z') && !kinds.includes('*')
        return !leftOut && members.every(([, shape]: readonly [string, Shape]) => shape === '*') ? '*' : { u: members }
      }
      case 'Declaration':
        problems.push(`${path}: a declaration`)
        return '*'
      default:
        return '*'
    }
  }

  const roots = {
    card: of(CardObject.ast as Ast, 'card'),
    item: of(ItemObject.ast as Ast, 'item'),
    project: of(ProjectObject.ast as Ast, 'project'),
    gone: of(GoneObject.ast as Ast, 'gone'),
  }
  if (problems.length > 0) throw new Error(`The objects' schemas say what the shapes can't:\n${problems.join('\n')}`)
  return { roots, table }
}

/** A value with each half of a surrogate pair alone made U+FFFD, as JSON can carry it to the Rust side. */
const whole = (value: unknown): unknown => {
  const text = (said: string) => said.replace(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g, '\ufffd')
  if (typeof value === 'string') return text(value)
  if (Array.isArray(value)) return value.map(whole)
  if (typeof value === 'object' && value !== null)
    return Object.fromEntries(Object.entries(value).map(([key, one]) => [text(key), whole(one)]))
  return value
}

/** A value with a field of a newer workspace's own added to each object in it. */
const newer = (value: unknown): unknown =>
  Array.isArray(value)
    ? value.map(newer)
    : typeof value === 'object' && value !== null
      ? { ...Object.fromEntries(Object.entries(value).map(([key, one]) => [key, newer(one)])), newer: { said: [1] } }
      : value

/** Values of a schema's encoded side, as a newer workspace may send them, from a fixed seed. */
const drawnSent = (schema: Schema.Top, seed: string, count: number): ReadonlyArray<unknown> =>
  Effect.runSync(Arbitrary.sampleEffect(Arbitrary.schema(Schema.toEncoded(Schema.toCodecJson(schema))), { count, size: 6, seed }))

/** An automation, but for when it runs. */
const DEFINITION = {
  name: 'Morning review',
  prompt: 'Review them.',
  zone: 'Europe/London',
  lead: { agentId: 'claude-code', model: null, effort: null },
  work: { kind: 'review' },
  allowEverything: true,
  minutes: 45,
  late: 'once',
}

/** Objects, reads and the feed's events as a newer workspace sends them, each beside what the contract's schemas decode it as. */
const decodedVectors = () => {
  const objects = Schema.decodeUnknownSync(Schema.toCodecJson(FeedObjects))
  const read = Schema.decodeUnknownSync(Schema.toCodecJson(CollectionRead))
  const event = Schema.decodeUnknownSync(Schema.toCodecJson(HeardEvent))
  type Of = 'object' | 'read' | 'event'
  const decode = (of: Of, sent: unknown) => (of === 'object' ? (objects([sent])[0] ?? null) : of === 'read' ? read(sent) : event(sent))
  const vectors: Array<{ readonly of: Of; readonly sent: unknown; readonly decoded: unknown }> = []
  /** Each as drawn, with a newer workspace's own field in every struct where that still decodes: in a record's values it may not. */
  const add = (of: Of, drawn: ReadonlyArray<unknown>) => {
    for (const one of drawn.map(whole))
      for (const sent of [newer(one), one]) {
        try {
          vectors.push({ of, sent, decoded: decode(of, sent) })
          break
        } catch {
          continue
        }
      }
  }
  for (const [kind, schema] of [
    ['card', CardObject],
    ['item', ItemObject],
    ['project', ProjectObject],
    ['gone', GoneObject],
  ] as const)
    add('object', drawnSent(schema, `decoded:${kind}`, 30))
  // A kind of object this client doesn't know, which its list leaves out, and a gone one of a kind it doesn't know.
  add('object', [
    { kind: 'widget', id: 'widget_1', at: 3 },
    { kind: 'gone', of: 'widget', id: 'widget_1', at: 4 },
  ])
  /*
   * An automation's card, which none drawn is, on each schedule a workspace may send: narrowed as this client knows, or by
   * a field, a match, a number of filters or words it doesn't, which reads as a kind it doesn't know, as one of another
   * kind does; what it was changed from is read the same.
   */
  const [fix, most] = [{ field: 'title', match: 'contains', value: 'fix' }, 11]
  const opened = { every: 'pullRequestOpened' }
  const schedules: ReadonlyArray<Record<string, unknown>> = [
    { every: 'week', days: [1, 5], at: '09:00' },
    opened,
    { ...opened, only: [] },
    { ...opened, only: null },
    { ...opened, only: [fix, { field: 'author', match: 'isNot', value: 'dependabot' }] },
    { every: 'checksFailed', only: [{ field: 'check', match: 'matches', value: '^e2e(?=-)' }] },
    // What its title is compared with isn't said by an event with no title.
    { every: 'branchChecksFailed', only: [fix] },
    { ...opened, only: [{ ...fix, field: 'milestone' }] },
    { ...opened, only: [fix, { ...fix, match: 'startsWith' }] },
    { ...opened, only: [{ ...fix, field: 'check' }] },
    { ...opened, only: Array.from({ length: most }, () => fix) },
    { ...opened, only: [{ ...fix, value: ' \ufeff' }] },
    { ...opened, only: [{ ...fix, value: 'é'.repeat(200) }] },
    { ...opened, only: [{ ...fix, value: '🙂'.repeat(101) }] },
    { ...opened, only: [{ ...fix, match: 'matches', value: '(' }] },
    { every: 'issueLabeled', label: 'bug' },
    { every: 'issueLabeled', label: '^area/', match: 'matches', only: [fix] },
    { every: 'issueLabeled', label: 'bug', match: 'startsWith' },
    { every: 'issueLabeled', label: 'bug', only: [{ ...fix, field: 'milestone' }] },
    { every: 'fullMoon', phase: 1 },
  ]
  const automation = (schedule: unknown, was: unknown) => ({
    kind: 'item',
    id: 'item_1',
    threadId: 'thread_1',
    at: 7,
    item: {
      id: 'item_1',
      turnId: null,
      kind: 'automation',
      agentId: null,
      state: 'completed',
      sequence: 3,
      createdAt: '2026-12-23T09:00:00.000Z',
      content: {
        automationId: 'auto_1',
        definition: { ...DEFINITION, schedule },
        was: was === undefined ? null : { ...DEFINITION, schedule: was },
        ask: null,
        state: 'on',
        nextAt: null,
        revision: 2,
      },
    },
  })
  const cards = schedules.map((schedule, at) => automation(schedule, at % 2 === 0 ? undefined : schedules[at - 1]))
  // Each decodes: one that didn't would be left out unsaid.
  for (const card of cards)
    if ((decode('object', card) as { item: unknown }).item === null) throw new Error('An automation\u2019s card read as none')
  add('object', cards)
  add('read', drawnSent(CollectionRead, 'decoded:read', 12))
  add('read', [
    { _tag: 'Range', members: [], from: null, version: null, log: null, restarted: 'sideways' },
    { _tag: 'Partial', members: [] },
  ])
  // The feed's changes and restarts, the store's of its events; one of another kind, a newer workspace's own and a
  // restart for a reason this client doesn't know.
  const tags = (drawn: ReadonlyArray<unknown>, tag: string) => drawn.filter((one) => (one as { readonly _tag?: unknown })._tag === tag)
  const events = drawnSent(WatchEvent, 'decoded:event', 400)
  add('event', tags(events, 'Changed').slice(0, 16))
  add('event', tags(events, 'SnapshotRequired').slice(0, 8))
  add('event', tags(events, 'Streaming').slice(0, 2))
  add('event', [
    { _tag: 'Rewound', log: 'proj_1' },
    { _tag: 'SnapshotRequired', log: 'proj_1', why: 'sideways', position: null },
  ])
  return vectors
}

/* ---- The driver's scenarios: the store kept current with a fake workspace, step by step ------------------------- */

/*
 * The driver (sync/driver.ts) run through scenarios, each from a workspace with a project, two tasks and a message: a
 * screen holds and lets go, the workspace changes, its feed is sent, reads are held back and let go, fail, and the
 * clock moves. Each traces every read asked, each watch opened and each write of what changed, with when; and at each
 * `obs`, what the store shows and says of itself where it moved since the last. The Rust driver runs the same
 * (tests/scenarios.rs) and must trace the same. The scripted ones are below; the rest are of the random ones a review
 * drew (`drawn`), those where the two once differed.
 */

type Op = ReadonlyArray<unknown>

const SCRIPTED: Record<string, ReadonlyArray<Op>> = {
  // What is asked within a moment goes in one read; what comes after it, in the next.
  gather: [
    ['hold', 'projects'],
    ['adjust', 10],
    ['hold', 'open:0'],
    ['adjust', 9],
    ['hold', 'settled:0'],
    ['adjust', 1],
    ['hold', 'items:1'],
    ['obs'],
    ['adjust', 25],
    ['obs'],
    ['adjust', 100],
    ['obs'],
  ],
  gatherBoundary: [
    ['hold', 'projects'],
    ['adjust', 20],
    ['hold', 'open:0'],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['hold', 'items:1'],
    ['adjust', 19],
    ['hold', 'items:2'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 50],
    ['obs'],
  ],
  // A thread followed a moment after it is let go, then caught up from where it missed.
  letGo: [
    ['hold', 'projects'],
    ['adjust', 50],
    ['hold', 'items:1'],
    ['adjust', 50],
    ['obs'],
    ['release', 'items:1'],
    ['adjust', 4999],
    ['obs'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 1],
    ['obs'],
    ['say', 1, 'x'],
    ['deliver'],
    ['adjust', 10],
    ['obs'],
    ['hold', 'items:1'],
    ['adjust', 50],
    ['obs'],
  ],
  letGoBack: [
    ['hold', 'projects'],
    ['adjust', 50],
    ['hold', 'items:1'],
    ['adjust', 50],
    ['release', 'items:1'],
    ['adjust', 3000],
    ['hold', 'items:1'],
    ['adjust', 3000],
    ['obs'],
    ['release', 'items:1'],
    ['release', 'items:1'],
    ['adjust', 6000],
    ['obs'],
  ],
  holdRelease: [
    ['hold', 'projects'],
    ['hold', 'items:1'],
    ['adjust', 5],
    ['release', 'items:1'],
    ['adjust', 30],
    ['obs'],
    ['adjust', 5000],
    ['obs'],
  ],
  // Presses: taken and named by nothing, taken and named, unheld, never answered, lost, answered and closed, refused, late; a change the workspace can't tell the objects of; read again while reads fail.
  pressSilent: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['press', 0, 'silent'],
    ['obs'],
    ['adjust', 4999],
    ['obs'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 19],
    ['obs'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 100],
    ['obs'],
  ],
  pressOk: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['press', 0, 'ok'],
    ['obs'],
    ['deliver'],
    ['obs'],
    ['adjust', 10],
    ['obs'],
  ],
  pressOkUnheld: [
    ['hold', 'projects'],
    ['adjust', 50],
    ['press', 1, 'ok'],
    ['obs'],
    ['adjust', 5000],
    ['obs'],
    ['deliver'],
    ['adjust', 10],
    ['obs'],
  ],
  pressNever: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['press', 0, 'never'],
    ['obs'],
    ['adjust', 20000],
    ['obs'],
    ['rename', 1, 'x'],
    ['deliver'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 50],
    ['obs'],
    ['adjust', 10000],
    ['obs'],
  ],
  pressLost: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['press', 0, 'lost'],
    ['obs'],
    ['adjust', 5000],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 20],
    ['obs'],
  ],
  pressClosed: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['press', 0, 'closed'],
    ['obs'],
    ['deliver'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 5000],
    ['obs'],
    ['adjust', 50],
    ['obs'],
  ],
  pressRefused: [['hold', 'projects'], ['hold', 'open:0'], ['adjust', 50], ['press', 0, 'refused'], ['obs'], ['adjust', 1], ['obs']],
  pressDelayed: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['press', 0, 'delayed', 3000],
    ['obs'],
    ['adjust', 3000],
    ['obs'],
    ['deliver'],
    ['adjust', 1],
    ['obs'],
  ],
  pressUnknownChange: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['press', 0, 'ok'],
    ['rename', 1, 'y', { unknown: true }],
    ['deliver'],
    ['adjust', 30],
    ['obs'],
    ['adjust', 5000],
    ['obs'],
    ['adjust', 30],
    ['obs'],
  ],
  pressCheckingDown: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['press', 0, 'silent'],
    ['adjust', 4990],
    ['down', true],
    ['adjust', 10],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 1000],
    ['obs'],
    ['adjust', 10000],
    ['obs'],
    ['down', false],
    ['adjust', 1000],
    ['obs'],
  ],
  // Reads that fail show as failed, and are asked again a moment after.
  readsDown: [
    ['down', true],
    ['hold', 'projects'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 999],
    ['obs'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['down', false],
    ['adjust', 1000],
    ['adjust', 20],
    ['obs'],
  ],
  readsDownLater: [
    ['hold', 'projects'],
    ['adjust', 50],
    ['down', true],
    ['hold', 'open:0'],
    ['hold', 'items:1'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 500],
    ['hold', 'settled:0'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 480],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['down', false],
    ['adjust', 1000],
    ['obs'],
  ],
  // What changed is kept a moment after; the watch ends, is refused whole; a log restarts, here or elsewhere; a kind is worked out anew.
  keep: [
    ['kept'],
    ['hold', 'projects'],
    ['adjust', 50],
    ['obs'],
    ['adjust', 1999],
    ['obs'],
    ['adjust', 1],
    ['obs'],
    ['rename', 0, 'z'],
    ['deliver'],
    ['adjust', 1000],
    ['rename', 1, 'w'],
    ['deliver'],
    ['adjust', 1000],
    ['obs'],
    ['adjust', 1000],
    ['obs'],
  ],
  watchEnds: [
    ['hold', 'projects'],
    ['hold', 'items:1'],
    ['adjust', 50],
    ['endWatches'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 998],
    ['obs'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 50],
    ['obs'],
  ],
  watchRefused: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['refuseWatches'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 50],
    ['obs'],
    ['adjust', 1000],
    ['obs'],
    ['adjust', 50],
    ['obs'],
  ],
  restartLog: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['hold', 'items:1'],
    ['adjust', 50],
    ['restartLog', 0, 'moved'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 50],
    ['obs'],
  ],
  restartElsewhere: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['hold', 'items:1'],
    ['adjust', 50],
    ['restartLog', 0, 'elsewhere'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 50],
    ['obs'],
  ],
  projections: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['setProjections', { card: 5, item: 1, project: 1 }],
    ['endWatches'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 1000],
    ['obs'],
    ['adjust', 50],
    ['obs'],
  ],
  // Reads held back and let go out of order; a thread the workspace has none of; a screen holding many.
  pausedReads: [
    ['pauseReads'],
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 30],
    ['rename', 0, 'a'],
    ['deliver'],
    ['adjust', 5],
    ['obs'],
    ['press', 0, 'ok'],
    ['deliver'],
    ['adjust', 5],
    ['obs'],
    ['resumeReads'],
    ['adjust', 5],
    ['obs'],
    ['adjust', 50],
    ['obs'],
  ],
  missing: [
    ['hold', 'projects'],
    ['hold', 'items:9'],
    ['hold', 'open:7'],
    ['adjust', 50],
    ['obs'],
    ['release', 'items:9'],
    ['adjust', 6000],
    ['obs'],
  ],
  manyHolds: [
    ['hold', 'projects'],
    ['hold', 'projects'],
    ['release', 'projects'],
    ['hold', 'open:0'],
    ['release', 'open:0'],
    ['hold', 'settled:0'],
    ['release', 'settled:0'],
    ['hold', 'items:0'],
    ['release', 'items:0'],
    ['hold', 'items:2'],
    ['adjust', 3],
    ['release', 'items:2'],
    ['adjust', 40],
    ['obs'],
    ['adjust', 6000],
    ['obs'],
  ],
  // A read under way that a later settle needs is waited for, never asked again, in whichever order the reads land.
  overlap: [
    ['hold', 'projects'],
    ['adjust', 50],
    ['obs'],
    ['pauseReads'],
    ['hold', 'settled:0'],
    ['adjust', 24],
    ['obs'],
    ['hold', 'open:0'],
    ['adjust', 24],
    ['obs'],
    ['resumeReads'],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 2000],
    ['obs'],
  ],
  overlapReversed: [
    ['hold', 'projects'],
    ['adjust', 50],
    ['obs'],
    ['pauseReads'],
    ['hold', 'settled:0'],
    ['adjust', 24],
    ['obs'],
    ['hold', 'open:0'],
    ['adjust', 24],
    ['obs'],
    ['resumeReversed'],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 2000],
    ['obs'],
  ],
  // A read that lands behind one asked after it isn't stuck: it is asked again at once, and never shows as failed.
  overtaken: [
    ['pauseReads'],
    ['hold', 'settled:0'],
    ['adjust', 24],
    ['obs'],
    ['addTask', 0, 'x'],
    ['deliver'],
    ['hold', 'open:0'],
    ['hold', 'projects'],
    ['adjust', 24],
    ['obs'],
    ['resumeReversed'],
    ['obs'],
    ['adjust', 1],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 2000],
    ['obs'],
  ],
  // A press waits out its time while its board is read: that read can't stand for it, and the board is read again at once.
  checkedWhileRead: [
    ['hold', 'projects'],
    ['hold', 'open:0'],
    ['adjust', 50],
    ['obs'],
    ['press', 0, 'silent'],
    ['adjust', 4970],
    ['pauseReads'],
    ['rename', 1, 'y', { unknown: true }],
    ['deliver'],
    ['adjust', 25],
    ['obs'],
    ['adjust', 15],
    ['obs'],
    ['resumeReads'],
    ['obs'],
    ['adjust', 20],
    ['obs'],
    ['adjust', 2000],
    ['obs'],
  ],
}

/** The random scenarios the Rust driver once differed from this one in: a read joined, or asked again, as it lands. */
const DRAWN = [11, 13, 19, 24, 28, 29, 30, 32, 34, 36, 49, 53, 58, 60, 62, 69, 81, 86, 88, 89, 93, 105, 122, 125, 146, 148, 149]

/** The review's random scenarios, the same every time: 70 steps each, an `obs` after every one. */
const drawn = (count: number): ReadonlyArray<ReadonlyArray<Op>> => {
  let state = 12345
  const next = () => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0
    return state / 2 ** 32
  }
  const below = (n: number) => Math.floor(next() * n)
  const pick = <A>(list: ReadonlyArray<A>) => list[below(list.length)] as A
  const all: Array<ReadonlyArray<Op>> = []
  for (let scenario = 0; scenario < count; scenario += 1) {
    const ops: Array<Op> = []
    if (next() < 0.5) ops.push(['kept'])
    if (next() < 0.5) ops.push(['pages', { items: 1 + below(2), settled: 1, open: next() < 0.3 ? 1 : undefined }])
    let projects = 1
    let threads = 3
    let tasks = 2
    const held: Array<string> = []
    const keys = () => [
      'projects',
      'items:99',
      'open:99',
      ...Array.from({ length: projects }, (_, index) => [`open:${index}`, `settled:${index}`]).flat(),
      ...Array.from({ length: threads }, (_, index) => `items:${index}`),
    ]
    for (let step = 0; step < 70; step += 1) {
      const roll = below(100)
      if (roll < 14) {
        const key = pick(keys())
        held.push(key)
        ops.push(['hold', key])
      } else if (roll < 20 && held.length > 0) ops.push(['release', held.splice(below(held.length), 1)[0]])
      else if (roll < 22 && held.length > 0) ops.push(['older', pick(held)])
      else if (roll < 32) ops.push(['adjust', next() < 0.5 ? below(30) : below(7000)])
      else if (roll < 42) ops.push(['deliver'])
      else if (roll < 47) ops.push(['say', below(threads), `said ${step}`])
      else if (roll < 51) ops.push(['rename', below(tasks), `renamed ${step}`, next() < 0.25 ? { unknown: true } : {}])
      else if (roll < 53) ops.push(['settle', below(tasks)])
      else if (roll < 54) ops.push(['reopen', below(tasks)])
      else if (roll < 55 && tasks > 2) {
        ops.push(['remove', below(tasks)])
        tasks -= 1
      } else if (roll < 56) ops.push(['withdraw', below(threads)])
      else if (roll < 57) ops.push(['hide', below(threads)])
      else if (roll < 58) ops.push(['rewrite', below(threads)])
      else if (roll < 59) ops.push(['touch', below(threads)])
      else if (roll < 61) {
        ops.push(['addTask', below(projects), `task ${step}`])
        tasks += 1
        threads += 1
      } else if (roll < 62) {
        ops.push(['addProject', `project ${step}`])
        projects += 1
        threads += 1
      } else if (roll < 70)
        ops.push(['press', below(tasks), pick(['ok', 'ok', 'ok', 'silent', 'refused', 'lost', 'closed', 'delayed', 'never']), below(6000)])
      else if (roll < 73) ops.push(['down', next() < 0.5])
      else if (roll < 75) ops.push(['endWatches'])
      else if (roll < 76) ops.push(['refuseWatches'])
      else if (roll < 78) ops.push(['restartLog', below(projects), pick(['moved', 'too_old', 'elsewhere'])])
      else if (roll < 82) ops.push(['pauseReads'])
      else if (roll < 85) ops.push(['resumeReads'])
      else if (roll < 87) ops.push(['resumeReversed'])
      else if (roll < 88) {
        ops.push(['setProjections', { card: below(3), item: 1, project: 1 }])
        ops.push(['endWatches'])
      } else if (roll < 89) ops.push(['reopenStore'])
      else ops.push(['adjust', below(25)])
      ops.push(['obs'])
    }
    ops.push(['resumeReads'], ['down', false], ['deliver'], ['adjust', 20000], ['obs'], ['adjust', 20000], ['obs'])
    all.push(ops)
  }
  return all
}

const scenarios = (): Record<string, ReadonlyArray<Op>> => {
  const random = drawn(Math.max(...DRAWN) + 1)
  return { ...SCRIPTED, ...Object.fromEntries(DRAWN.map((index) => [`random${index}`, random[index] as ReadonlyArray<Op>])) }
}

/** What a scenario does, traced: each read with when and what it asks, each watch, each write, and what moved at each `obs`. */
const runScenario = (ops: ReadonlyArray<Op>) =>
  Effect.gen(function* () {
    const trace: Array<unknown> = []
    const fake = makeFakeWorkspace()
    const projectId = fake.addProject('P')
    fake.addTask(projectId, 'first')
    fake.addTask(projectId, 'second')
    fake.say(fake.threads()[1] ?? '', 'hello')
    fake.deliver()
    let down = false
    const keyOf = (name: string): CollectionKey => {
      const [of, index] = name.split(':')
      if (of === 'projects') return { of: 'projects' }
      if (of === 'items') return { of: 'items', threadId: fake.threads()[Number(index)] ?? 'thread_none' }
      return { of: of === 'open' ? 'open' : 'settled', projectId: fake.projects()[Number(index)] ?? 'proj_none' }
    }
    const nth = (list: ReadonlyArray<string>, index: unknown) => list[Number(index) % Math.max(1, list.length)] ?? ''
    const workspace: FakeWorkspace['workspace'] = {
      ...fake.workspace,
      getCollections: (asks) =>
        Effect.flatMap(Clock.currentTimeMillis, (now) => {
          const how = (ask: CollectionAsk) =>
            ask.since !== undefined ? `since ${ask.since.cursor}` : ask.before === undefined ? 'newest' : 'older'
          trace.push(['get', now, asks.map((ask) => [collectionName(ask.key), how(ask)])])
          return down ? Effect.fail(new Error('down')) : fake.workspace.getCollections(asks)
        }),
      watchFrom: (positions, wanted) => {
        trace.push(['watch', fake.cursor(), (wanted.threads ?? []).map((threadId) => fake.threads().indexOf(threadId))])
        return fake.workspace.watchFrom(positions, wanted)
      },
    }
    const memory = memoryKept()
    const kept = {
      ...memory,
      write: (changes: KeptChanges) =>
        Effect.flatMap(Clock.currentTimeMillis, (now) => {
          trace.push(['write', now, changes.whole, changes.objects.length, changes.collections.length])
          return memory.write(changes)
        }),
    }
    const pages = ops.find((op) => op[0] === 'pages')?.[1] as Pages | undefined
    const options = { ...(ops.some((op) => op[0] === 'kept') ? { kept } : {}), ...(pages === undefined ? {} : { pages }) }
    let scope = yield* Scope.make()
    let sync = yield* Scope.provide(makeSync(workspace, options), scope)
    let presses = 0
    // What the last `obs` said, so each says only what moved.
    const said = new Map<string, string>()
    for (const op of ops) {
      switch (op[0]) {
        case 'kept':
        case 'pages':
          break
        case 'hold':
          yield* Effect.forkChild(sync.hold(keyOf(String(op[1]))))
          break
        case 'release':
          yield* Effect.forkChild(sync.release(keyOf(String(op[1]))))
          break
        case 'older':
          yield* Effect.forkChild(Effect.exit(sync.older(keyOf(String(op[1])))))
          break
        case 'adjust':
          yield* TestClock.adjust(Number(op[1]))
          break
        case 'deliver':
          fake.deliver()
          break
        case 'say':
          fake.say(nth(fake.threads(), op[1]), String(op[2]))
          break
        case 'rename':
          fake.rename(nth(fake.tasks(), op[1]), String(op[2]), (op[3] ?? {}) as { readonly unknown?: boolean })
          break
        case 'down':
          down = op[1] === true
          break
        case 'endWatches':
          fake.endWatches()
          break
        case 'refuseWatches':
          fake.refuseWatches()
          break
        case 'restartLog':
          fake.restartLog(nth(fake.projects(), op[1]), op[2] as 'moved' | 'too_old' | 'elsewhere')
          break
        case 'addProject':
          fake.addProject(String(op[1]))
          break
        case 'addTask':
          fake.addTask(nth(fake.projects(), op[1]), String(op[2]))
          break
        case 'settle':
          fake.settle(nth(fake.tasks(), op[1]))
          break
        case 'reopen':
          fake.reopen(nth(fake.tasks(), op[1]))
          break
        case 'remove':
          fake.remove(nth(fake.tasks(), op[1]))
          break
        case 'withdraw':
        case 'hide': {
          const one = fake.itemsOf(nth(fake.threads(), op[1]))[0]
          if (one !== undefined && op[0] === 'withdraw') fake.withdraw(one)
          else if (one !== undefined) fake.hide(one)
          break
        }
        case 'rewrite':
          fake.rewrite(nth(fake.threads(), op[1]))
          break
        case 'touch':
          fake.touch(nth(fake.threads(), op[1]))
          break
        case 'pauseReads':
          fake.pauseReads()
          break
        case 'resumeReads':
          fake.resumeReads()
          break
        case 'resumeReversed':
          fake.resumeReads((held) => [...held].reverse())
          break
        case 'setProjections':
          fake.setProjections(op[1] as Projections)
          break
        case 'reopenStore':
          yield* Scope.close(scope, Exit.void)
          scope = yield* Scope.make()
          sync = yield* Scope.provide(makeSync(workspace, options), scope)
          break
        case 'press': {
          presses += 1
          const commandId = `cmd_${presses}`
          const task = nth(fake.tasks(), op[1])
          const title = `pressed ${presses}`
          const runIt = () => fake.rename(task, title, { command: commandId })
          const sends: Record<string, Effect.Effect<void, unknown>> = {
            ok: Effect.sync(runIt),
            silent: Effect.void,
            refused: Effect.fail(refusal()),
            lost: Effect.fail('lost'),
            closed: Effect.andThen(Effect.sync(runIt), Effect.fail(closed())),
            delayed: Effect.andThen(Effect.sleep(Number(op[3])), Effect.sync(runIt)),
          }
          const press: Press = { commandId, edits: [renaming(task, title)] }
          yield* Effect.forkChild(Effect.exit(sync.press(press, sends[String(op[2])] ?? Effect.never)))
          break
        }
        case 'obs': {
          const snapshot = sync.store.getSnapshot()
          const now = {
            presses: snapshot.presses,
            views: [...snapshot.collections]
              .map(([name, view]): [string, number, string] => [name, view.members.length, bits(view)])
              .toSorted((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)),
            followed: fake.followed().map((list) => list.map((threadId) => fake.threads().indexOf(threadId))),
            asked: fake.asked().length,
            busy: sync.busy(),
            holding: sync.store.holding().map(collectionName),
            kept: sync.store.kept().map(collectionName),
            nextWait: sync.store.nextWait() ?? null,
          }
          const moved: Record<string, unknown> = {}
          for (const [name, value] of Object.entries(now)) {
            const text = JSON.stringify(value)
            if (said.get(name) === text) continue
            said.set(name, text)
            moved[name] = value
          }
          trace.push(['obs', yield* Clock.currentTimeMillis, moved])
          break
        }
        default:
          throw new Error(`No such step: ${String(op[0])}`)
      }
      for (let turn = 0; turn < 8; turn += 1) yield* Effect.yieldNow
    }
    yield* Scope.close(scope, Exit.void)
    return trace
  })

/** The scenarios as written: one line for each scenario's steps and for each line of its trace. */
const writeScenarios = (
  runs: ReadonlyArray<{ readonly name: string; readonly ops: ReadonlyArray<Op>; readonly trace: ReadonlyArray<unknown> }>,
) =>
  `[\n${runs
    .map(
      ({ name, ops, trace }) =>
        `{"name":${JSON.stringify(name)},\n"ops":${JSON.stringify(ops)},\n"trace":[\n${trace.map((one) => JSON.stringify(one)).join(',\n')}\n]}`,
    )
    .join(',\n')}\n]\n`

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

{
  const text = write(runScripted())
  bytes += text.length
  const file = join(output, 'scripted.json')
  let before: string | undefined
  try {
    before = readFileSync(file, 'utf8')
  } catch {
    before = undefined
  }
  if (before !== text) {
    stale.push(file)
    if (!check) writeFileSync(file, text)
  }
}

{
  const generated: ReadonlyArray<readonly [string, string]> = [
    [join(root, 'apps/native/crates/store/src/wire/shapes.json'), `${JSON.stringify(shapes())}\n`],
    [
      join(output, 'decoded.json'),
      // A number that isn't finite as the wire says it, which JSON can't: what was left out (undefined) is left out.
      `[\n${decodedVectors()
        .map((one) =>
          JSON.stringify(one, (_, value: unknown) => (typeof value === 'number' && !Number.isFinite(value) ? String(value) : value)),
        )
        .join(',\n')}\n]\n`,
    ],
  ]
  for (const [file, text] of generated) {
    bytes += text.length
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
}

{
  const runs = []
  for (const [name, ops] of Object.entries(scenarios()))
    runs.push({ name, ops, trace: await Effect.runPromise(Effect.provide(Effect.scoped(runScenario(ops)), TestClock.layer())) })
  const text = short(writeScenarios(runs))
  bytes += text.length
  const file = join(output, 'scenarios.json')
  let before: string | undefined
  try {
    before = readFileSync(file, 'utf8')
  } catch {
    before = undefined
  }
  if (before !== text) {
    stale.push(file)
    if (!check) writeFileSync(file, text)
  }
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
