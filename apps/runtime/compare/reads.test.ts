import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { afterAll, assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { both, type Both, early, same } from './compare'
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
  const all = [...cases.entries()].sort()
  process.stderr.write(`Compared: ${all.map(([call, count]) => `${call} ${count}`).join(', ')}\n`)
})

/** The agents' states come from the agents themselves, which the Rust runtime has none of yet: said as none. */
const withoutAgents = (answer: unknown) => {
  const { answered } = answer as { answered?: Record<string, unknown> }
  return answered === undefined ? answer : { answered: { ...answered, agents: [] } }
}

/** The calls every store is asked, whatever it holds. */
const workspace = (runtimes: Both) =>
  Effect.gen(function* () {
    yield* same(runtimes, 'GetConnectionInfo', (client) => client.GetConnectionInfo())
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
 * Where a board stands in the record. The TypeScript writes down each card it works out, a change of its own, so its
 * record moves on as boards are asked for, and the Rust's, which writes nothing, doesn't: `onlyCards` holds that it is
 * cards alone.
 */
const withoutCursor = (answer: unknown) => {
  const { answered } = answer as { answered?: Record<string, unknown> }
  return answered === undefined ? answer : { answered: { ...answered, cursor: 'here' } }
}

/** That all the TypeScript wrote since the stores were made the same is cards. */
const onlyCards = ({ database, profile }: Both) =>
  Effect.sync(() => {
    const [now, then] = [new DatabaseSync(database, { readOnly: true }), new DatabaseSync(join(profile, 'althar.sqlite'), { readOnly: true })]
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

describe('a quiet store of many projects', () => {
  it.live('is read as the TypeScript reads it', () =>
    Effect.gen(function* () {
      const runtimes = yield* both(yield* quiet)
      yield* workspace(runtimes)
      // Before the screens: the TypeScript writes down a card it worked out for one, which moves its record on.
      yield* feed(runtimes)
      yield* screens(runtimes)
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
      yield* screens(runtimes)
      counted(runtimes)
    }).pipe(Effect.scoped),
  )
})
