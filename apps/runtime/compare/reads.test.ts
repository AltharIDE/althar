import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import type { CollectionAsk, CollectionPlace } from '@althar/contracts'
import { afterAll, assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { both, type Both, early, same } from './compare'
import { oddItems } from './odd'
import { busy, quiet } from './seeds'

/*
 * What the Rust runtime reads, held to what the TypeScript reads of the same store, call by call, answers whole. A call
 * the Rust serves is asked here in every shape its payload has; `apps/runtime/owed.json` names the rest.
 */

/** How many times each call was compared, said at the end. */
const cases = new Map<string, number>()
const counted = (runtimes: Both) => {
  for (const [call, count] of runtimes.compared) cases.set(call, (cases.get(call) ?? 0) + count)
}
afterAll(() => {
  const all = [...cases.entries()].sort(([a], [b]) => (a < b ? -1 : 1))
  process.stderr.write(`Compared: ${all.map(([call, count]) => `${call} ${count}`).join(', ')}\n`)
})

/** The agents' states come from the agents themselves, which the Rust runtime has none of yet: said as none. */
const withoutAgents = (answer: unknown) => {
  const { answered } = answer as { answered?: Record<string, unknown> }
  return answered === undefined ? answer : { answered: { ...answered, agents: [] } }
}

/** The calls a runtime has are asked for by name, never by place: the Rust says them as the contract's schema lists them. */
const inOrder = (answer: unknown) => {
  const { answered } = answer as { answered?: { has?: ReadonlyArray<string> } }
  return answered === undefined ? answer : { answered: { ...answered, has: [...(answered.has ?? [])].sort() } }
}

/** The calls every store is asked, whatever it holds. */
const workspace = (runtimes: Both) =>
  Effect.gen(function* () {
    yield* same(runtimes, 'GetConnectionInfo', (client) => client.GetConnectionInfo({}), inOrder)
    yield* same(runtimes, 'Status', (client) => client.Status({}), withoutAgents)
  })

/** The feed from each kind of place: where the store stands, behind it, before all it kept, ahead of it, and nowhere of its own. */
const feed = (runtimes: Both) =>
  Effect.gen(function* () {
    const { positions } = yield* runtimes.ts.GetHome({})
    assert.isDefined(positions)
    const from = (logs: typeof positions.logs, workspaceId = positions.workspaceId) =>
      same(runtimes, 'WatchFrom', (client) => early(client.WatchFrom({ positions: { workspaceId, logs } })))
    yield* from(positions.logs)
    yield* from([])
    yield* from(positions.logs.map((log) => ({ ...log, sequence: 0, checkpoint: null })))
    yield* from(positions.logs.map((log) => ({ ...log, sequence: log.sequence + 5 })))
    yield* from(positions.logs.map((log) => ({ ...log, checkpoint: '0'.repeat(32) })))
    yield* from(positions.logs.map((log) => ({ ...log, sequence: Math.max(0, log.sequence - 3) })))
    yield* from(positions.logs.slice(1))
    yield* from(positions.logs, `home_${'0'.repeat(32)}`)
    yield* same(runtimes, 'Watch', (client) => early(client.Watch({})))
    yield* same(runtimes, 'WatchLive', (client) => early(client.WatchLive({})))
  })

/** Where the home reads from before the person ever left it: a day before now, which is each runtime's own moment. */
const withoutNow = (answer: unknown) => {
  const { answered } = answer as { answered?: Record<string, unknown> }
  return answered === undefined || answered.looked !== null ? answer : { answered: { ...answered, since: 'a day ago' } }
}

/**
 * When the clock alone moves a card next: known of a card worked out in this run, which the Rust's never are yet, and
 * null of one read as it was last written.
 */
const withoutTurns = (answer: unknown) =>
  JSON.parse(JSON.stringify(answer), (key, value: unknown) => (key === 'turnsAt' ? 'when it turns' : value)) as unknown

/**
 * Where a board, or a collection, stands in the record. The TypeScript writes down each card it works out, a change of its own, so its
 * record moves on as boards are asked for, and the Rust's, which writes nothing, doesn't: `onlyCards` holds that it is
 * cards alone.
 */
const withoutCursor = (answer: unknown) => {
  const { answered } = answer as { answered?: Record<string, unknown> }
  if (answered === undefined) return answer
  const { positions, ...rest } = answered
  const here = JSON.parse(JSON.stringify(rest), (key, value: unknown) =>
    key === 'at' && typeof value === 'number' ? 'here' : value,
  ) as object
  return { answered: { ...here, cursor: 'here', positions: positions === undefined ? 'none' : 'some' } }
}

/** That all the TypeScript wrote since the stores were made the same is cards. */
const onlyCards = ({ database, profile }: Both) =>
  Effect.sync(() => {
    const [now, then] = [
      new DatabaseSync(database, { readOnly: true }),
      new DatabaseSync(join(profile, 'althar.sqlite'), { readOnly: true }),
    ]
    const last = then.prepare('SELECT max(cursor) AS cursor FROM change_log').get() as { cursor: number }
    const since = now.prepare('SELECT DISTINCT aggregate_type AS type FROM change_log WHERE cursor > ?').all(last.cursor)
    now.close()
    then.close()
    assert.deepStrictEqual(
      since.map(({ type }) => type).filter((type) => type !== 'card'),
      [],
    )
  })

const AGES_AGO = '2000-01-01T00:00:00.000Z'

/** What the window opens on: the projects, the home, and each project's board, its settled tasks paged to their end. */
const screens = (runtimes: Both) =>
  Effect.gen(function* () {
    const now = new Date().toISOString()
    const { answered: list } = yield* same(runtimes, 'ListProjects', (client) => client.ListProjects())
    yield* same(runtimes, 'GetHome', (client) => client.GetHome({}), withoutNow)
    yield* same(runtimes, 'GetHome', (client) => client.GetHome({ cached: true, since: AGES_AGO }))
    yield* same(runtimes, 'GetHome', (client) => client.GetHome({ since: now }))
    for (const { id: projectId } of list?.projects ?? []) {
      yield* same(runtimes, 'GetBoard', (client) => client.GetBoard({ projectId, cached: true }), withoutCursor)
      let last = { before: '9999-01-01T00:00:00.000Z', taskId: '' }
      for (;;) {
        const page = yield* same(runtimes, 'GetOlderSettled', (client) => client.GetOlderSettled({ projectId, ...last }))
        const oldest = page.answered?.tasks.at(-1)
        if (oldest === undefined) break
        last = { before: oldest.settledAt ?? '', taskId: oldest.taskId }
      }
    }
    yield* same(runtimes, 'GetBoard', (client) => client.GetBoard({ projectId: 'project_gone' }), withoutCursor)
    yield* onlyCards(runtimes)
  })

/** A thread, read as a window keeps it: its pages back to its start, each item by itself and all of them at once, and what moved in it. */
const thread = (runtimes: Both, threadId: string) =>
  Effect.gen(function* () {
    const collection = (ask: Partial<CollectionAsk>) =>
      Effect.map(
        same(runtimes, 'GetCollections', (client) =>
          client.GetCollections({ collections: [{ key: { of: 'items', threadId }, ...ask } as CollectionAsk] }),
        ),
        ({ answered }) => answered,
      )
    const newest = yield* collection({})
    yield* collection({ limit: 1 })
    const ids: Array<string> = []
    let before: CollectionPlace | undefined
    for (;;) {
      const page = (yield* collection({ limit: 100, ...(before === undefined ? {} : { before }) } as CollectionAsk))?.collections[0]
      if (page?._tag !== 'Range') return assert.fail(`no page of ${threadId}`)
      ids.push(...page.members.map((member) => member.id))
      if (page.from === null) break
      before = page.from
    }
    for (const itemId of ids.filter((_, index) => index % Math.ceil(ids.length / 40) === 0))
      yield* same(runtimes, 'GetThreadItem', (client) => client.GetThreadItem({ threadId, itemId }))
    yield* same(runtimes, 'GetThreadItem', (client) => client.GetThreadItem({ threadId, itemId: 'item_gone' }))
    yield* same(runtimes, 'GetThreadItems', (client) =>
      client.GetThreadItems({ threadId, itemIds: [...ids.slice(0, 50), 'item_gone', ...ids.slice(0, 3)] }),
    )
    const [read] = newest?.collections ?? []
    if (newest === undefined || read?._tag !== 'Range') return assert.fail('no newest page')
    const { version } = read
    for (const since of [
      { cursor: newest.cursor, version },
      { cursor: Math.max(0, newest.cursor - 25), version },
      { cursor: Math.floor(newest.cursor / 2), version },
      { cursor: 0, version },
      { cursor: newest.cursor + 9, version },
      { cursor: newest.cursor, version: (version ?? 0) + 1 },
    ])
      yield* collection({ since } as Partial<CollectionAsk>)
    return ids.length
  })

/** The collections a window keeps: the projects, and each project's cards, whole, a page at a time, and asked what moved. */
const collections = (runtimes: Both, projects: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const ask = (asks: ReadonlyArray<CollectionAsk>) =>
      Effect.map(
        same(
          runtimes,
          'GetCollections',
          (client) => client.GetCollections({ collections: asks }),
          (answer) => withoutTurns(withoutCursor(answer)),
        ),
        ({ answered }) => answered?.collections ?? [],
      )
    const since = { cursor: 1, version: null }
    yield* ask([{ key: { of: 'projects' } }, { key: { of: 'projects' }, since }])
    for (const projectId of [...projects, 'project_gone']) {
      const [open, settled] = [{ of: 'open', projectId } as const, { of: 'settled', projectId } as const]
      yield* ask([{ key: open }, { key: open, since }, { key: settled, since }])
      yield* ask([{ key: open, before: ['2026-11-01T10:00:00.000Z', 'task_8'] }])
      let before: CollectionPlace | undefined
      for (;;) {
        const [page] = yield* ask([{ key: settled, limit: 20, ...(before === undefined ? {} : { before }) } as CollectionAsk])
        if (page?._tag !== 'Range' || page.from === null) break
        before = page.from
      }
    }
    yield* ask([{ key: { of: 'items', threadId: 'thr_gone' } }])
  })

describe('a quiet store of many projects', () => {
  it.live('is read as the TypeScript reads it', () =>
    Effect.gen(function* () {
      const runtimes = yield* both(yield* quiet)
      yield* workspace(runtimes)
      // Before the screens: the TypeScript writes down a card it worked out for one, which moves its record on.
      yield* feed(runtimes)
      yield* screens(runtimes)
      yield* collections(
        runtimes,
        (yield* runtimes.ts.ListProjects()).projects.slice(0, 3).map((project) => project.id),
      )
      counted(runtimes)
    }).pipe(Effect.scoped),
  )
})

describe('a store at work', () => {
  it.live('is read as the TypeScript reads it', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 700, turns: 12, old: 8 })
      const runtimes = yield* both(store)
      yield* workspace(runtimes)
      // Before the screens: the TypeScript writes down a card it worked out for one, which moves its record on.
      yield* feed(runtimes)
      yield* thread(runtimes, store.coordinator)
      for (const { threadId } of store.tasks) yield* thread(runtimes, threadId)
      yield* screens(runtimes)
      yield* collections(runtimes, store.projects)
      counted(runtimes)
    }).pipe(Effect.scoped),
  )
})

describe('a store of what every release may have kept', () => {
  it.live('is read as the TypeScript reads it', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 0, turns: 0, old: 0 })
      const added = oddItems(store.database, store.coordinator, 60)
      const runtimes = yield* both(store)
      assert.isAbove((yield* thread(runtimes, store.coordinator)) ?? 0, added / 4)
      yield* screens(runtimes)
      counted(runtimes)
    }).pipe(Effect.scoped),
  )
})
