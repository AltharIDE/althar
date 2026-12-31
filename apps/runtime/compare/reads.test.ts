import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import type { CollectionAsk, CollectionPlace } from '@althar/contracts'
import { afterAll, assert, describe, it } from '@effect/vitest'
import { Effect, Stream } from 'effect'

import { both, type Both, early, same } from './compare'
import { keepAll } from './kept'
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
 * When the clock alone moves a card next: known of a card worked out in this run, git asked, and null of one read as it
 * was last written, which each runtime comes to in its own time (`cards.test.ts` holds that they come to the same).
 */
const withoutTurns = (answer: unknown) =>
  JSON.parse(JSON.stringify(answer), (key, value: unknown) => (key === 'turnsAt' ? 'when it turns' : value)) as unknown

/**
 * Where a board, or a collection, stands in the record. Each runtime writes down each card it works out, a change of its own, so its
 * record moves on as boards are asked for: `onlyCards` holds that it is cards alone.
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

/** A thread, with where it stands said as a board's is, and its agents not named: the TypeScript here has fakes of them, which have names of their own. */
const openedThread = (answer: unknown) =>
  JSON.parse(JSON.stringify(withoutCursor(answer)), (key, value: unknown) => (key === 'agentName' ? 'its agent' : value)) as unknown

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

/** A task's thread as its screen opens on it: its newest page, no page, one item, each page of what came before back to its start, and asked anew. */
const opens = (runtimes: Both, threadId: string) =>
  Effect.gen(function* () {
    const read = (page: { readonly before?: number; readonly limit?: number; readonly fresh?: boolean }) =>
      Effect.map(
        same(runtimes, 'GetThread', (client) => client.GetThread({ threadId, ...page }), openedThread),
        ({ answered }) => answered,
      )
    yield* read({ limit: 0 })
    yield* read({ limit: 1 })
    yield* read({ fresh: true })
    let page = yield* read({})
    let pages = 1
    while (page?.earlier === true) {
      const [first] = page.items.filter((item) => item.kind !== 'small_change')
      if (first === undefined) return assert.fail(`no page of ${threadId}`)
      page = yield* read({ before: first.sequence, limit: 40 })
      pages += 1
    }
    return pages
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

/** What people type to find a task: words of its title, whatever their case and accents, a pull request, a file, and what the index has a syntax for. */
const TYPED = [
  '',
  '  ',
  '--',
  'a',
  'the',
  'fix',
  'ADD',
  'àdd',
  'task 1',
  '"',
  'a"b',
  'NEAR(',
  'a AND b',
  '#1',
  '1',
  '.ts',
  'zzz',
  'Old task',
  'web#1 task',
]

/** What each project's own screens ask, of these projects, and one that isn't there. */
const settings = (runtimes: Both, projects: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    yield* same(runtimes, 'GetInstructions', (client) => client.GetInstructions({}))
    for (const projectId of [...projects, 'project_gone']) {
      yield* same(runtimes, 'ListTasks', (client) => client.ListTasks({ projectId }), withoutCursor)
      yield* same(runtimes, 'GetPins', (client) => client.GetPins({ projectId }))
      yield* same(runtimes, 'GetProjectPulse', (client) => client.GetProjectPulse({ projectId }))
      yield* same(runtimes, 'GetProjectRules', (client) => client.GetProjectRules({ projectId }))
      yield* same(runtimes, 'GetProjectNotes', (client) => client.GetProjectNotes({ projectId }))
      yield* same(runtimes, 'GetProjectTracker', (client) => client.GetProjectTracker({ projectId }))
      yield* same(runtimes, 'GetInstructions', (client) => client.GetInstructions({ projectId }))
      yield* same(runtimes, 'GetAutomations', (client) => client.GetAutomations({ projectId }), withoutCursor)
      yield* same(runtimes, 'ListCanvases', (client) => client.ListCanvases({ projectId }))
      yield* same(runtimes, 'ListCanvases', (client) => client.ListCanvases({ projectId, archived: true }))
      for (const text of TYPED) yield* same(runtimes, 'SearchTasks', (client) => client.SearchTasks({ projectId, text }))
    }
    for (const text of TYPED)
      for (const limit of [undefined, 3, 50])
        yield* same(runtimes, 'SearchTasks', (client) => client.SearchTasks({ text, ...(limit === undefined ? {} : { limit }) }))
    yield* same(runtimes, 'ListClientDevices', (client) => client.ListClientDevices({}))
  })

describe('a call not served yet', () => {
  it.live('is refused by its name, whichever it is, and never answered with less', () =>
    Effect.gen(function* () {
      const { rs } = yield* both(yield* busy({ items: 0, turns: 0, old: 0 }))
      const { calls: owed } = JSON.parse(readFileSync(join(import.meta.dirname, '../owed.json'), 'utf8')) as {
        calls: ReadonlyArray<string>
      }
      const refused = (call: string, asked: Effect.Effect<unknown, unknown>) =>
        Effect.map(Effect.flip(asked), (error) => {
          assert.include(error as object, { _tag: 'ApiError', reason: 'NotYetServed', detail: call })
        })
      // One that answers once and one that streams, for as long as each is owed.
      const asked: Readonly<Record<string, Effect.Effect<unknown, unknown>>> = {
        GetWorkers: rs.GetWorkers({}),
        WatchAttention: Stream.runDrain(rs.WatchAttention({})),
      }
      for (const call of owed) if (asked[call] !== undefined) yield* refused(call, asked[call])
    }).pipe(Effect.scoped),
  )
})

describe('a quiet store of many projects', () => {
  it.live('is read as the TypeScript reads it', () =>
    Effect.gen(function* () {
      const runtimes = yield* both(yield* quiet)
      yield* workspace(runtimes)
      // Before the screens: the TypeScript writes down a card it worked out for one, which moves its record on.
      yield* feed(runtimes)
      yield* screens(runtimes)
      const some = (yield* runtimes.ts.ListProjects()).projects.slice(0, 3).map((project) => project.id)
      yield* collections(runtimes, some)
      yield* settings(runtimes, some)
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
      const pages = []
      for (const { threadId } of store.tasks) pages.push(yield* opens(runtimes, threadId))
      assert.isAbove(Math.max(...pages), 1)
      // The coordinator's own thread is another call's, and one gone is nobody's.
      for (const threadId of [store.coordinator, 'thr_gone'])
        yield* same(runtimes, 'GetThread', (client) => client.GetThread({ threadId }), openedThread)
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

describe('a store of what each project keeps beside its tasks', () => {
  it.live('is read as the TypeScript reads it', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 0, turns: 0, old: 4 })
      // Written behind the runtime's back, with no change said: the kept cards know nothing of it, so none is asked for here.
      const kept = keepAll(store)
      const runtimes = yield* both(store)
      const [first = ''] = store.projects
      const { days } = yield* runtimes.ts.GetProjectPulse({ projectId: first })
      assert.strictEqual(
        days.reduce((all, { merged }) => all + merged, 0),
        2,
      )
      assert.lengthOf((yield* runtimes.ts.GetAutomations({ projectId: first })).automations, 5)
      assert.lengthOf(yield* runtimes.ts.ListCanvases({ projectId: first }), 2)
      yield* settings(runtimes, store.projects)
      for (const automationId of [...kept.automations, 'auto_gone'])
        yield* same(runtimes, 'GetAutomation', (client) => client.GetAutomation({ automationId }), withoutCursor)
      for (const canvasId of [...kept.canvases, 'cnv_gone']) yield* same(runtimes, 'GetCanvas', (client) => client.GetCanvas({ canvasId }))
      const versions = [...Array.from({ length: 15 }, (_, index) => index + 1), 0, 1.5, -1, 1e21]
      for (const [canvasId, version] of [
        ...versions.map((version) => [kept.canvases[0] ?? '', version] as const),
        ...kept.canvases.map((canvasId) => [canvasId, 2] as const),
        ['cnv_gone', 1] as const,
      ])
        yield* same(runtimes, 'ReadCanvasText', (client) => client.ReadCanvasText({ canvasId, version }))
      for (const itemId of [...kept.outputs, 'item_gone'])
        for (const threadId of [store.coordinator, 'thr_gone'])
          yield* same(runtimes, 'ReadOutput', (client) => client.ReadOutput({ threadId, itemId }))
      for (const limit of [1, 2, 5, 100]) yield* same(runtimes, 'ListClientDevices', (client) => client.ListClientDevices({ limit }))
      for (const after of kept.devices)
        yield* same(runtimes, 'ListClientDevices', (client) => client.ListClientDevices({ after: after as never, limit: 2 }))
      counted(runtimes)
    }).pipe(Effect.scoped),
  )
})
