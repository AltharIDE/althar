import { afterAll, assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { both, type Both, early, same } from './compare'
import { quiet } from './seeds'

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

describe('a quiet store of many projects', () => {
  it.live('is read as the TypeScript reads it', () =>
    Effect.gen(function* () {
      const runtimes = yield* both(yield* quiet)
      yield* workspace(runtimes)
      yield* feed(runtimes)
      counted(runtimes)
    }).pipe(Effect.scoped),
  )
})
