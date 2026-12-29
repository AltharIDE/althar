import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { assert } from '@effect/vitest'
import { Effect, Layer } from 'effect'

import { startupProfile } from '../../desktop/e2e/startupProfile'
import { Connections } from '../../../packages/runtime/src/connections/connections'
import { Coordinator } from '../../../packages/runtime/src/coordinator/coordinator'
import { Queries } from '../../../packages/runtime/src/read/queries/queries'
import { envelope } from '../../../packages/runtime/src/runtime'
import { Instance } from '../../../packages/runtime/src/store/instance/instance'
import { Folders } from '../../../packages/runtime/src/workspace/projects/folders'
import { Projects } from '../../../packages/runtime/src/workspace/projects/projects'
import { lengthen, onGitHub, ready, settled } from '../../../packages/runtime/tests/real/seed'
import { fakeConnectors, HOST, runtime, settle } from '../../../packages/runtime/tests/support/support'
import type { Seeded } from './compare'
import { folder } from './folders'

/* The stores the two runtimes are asked about. */

/** A person's many projects, none at work: the desktop's own profile for its startup tests, 1,200 tasks in 24 projects. */
export const quiet = Effect.promise(async (): Promise<Seeded> => {
  const home = folder('quiet')
  const profile = await startupProfile(home)
  return { database: join(profile, 'althar.sqlite'), worktreeRoot: join(home, 'worktrees') }
})

/** What a busy store holds, by name, for the calls about one thing. */
export interface Busy extends Seeded {
  readonly projects: ReadonlyArray<string>
  readonly coordinator: string
  /** Led to a draft pull request on a fake GitHub and reviewed, each in a worktree; the first has the long thread. */
  readonly tasks: ReadonlyArray<{ readonly taskId: string; readonly threadId: string }>
}

/**
 * Two projects at work: tasks the coordinator planned and agents led to a pull request, one with a thread of `items`
 * items over `turns` turns, `old` tasks long settled, and one that built nothing.
 */
export const busy = ({ items, turns, old }: { readonly items: number; readonly turns: number; readonly old: number }) =>
  Effect.gen(function* () {
    const home = folder('busy')
    const database = join(home, 'althar.sqlite')
    const { checkouts, github } = onGitHub(() => 0, 2)
    const made = yield* Effect.scoped(
      Effect.gen(function* () {
        const context = yield* Layer.build(
          Layer.provideMerge(
            Layer.mergeAll(Folders.layer, Queries.layer),
            runtime(database, {}, { connectors: fakeConnectors({ github }) }),
          ),
        )
        return yield* Effect.gen(function* () {
          const instance = yield* Instance
          yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
          const projects: Array<string> = []
          for (const path of checkouts) {
            const opened = yield* (yield* Projects).open({ envelope: yield* envelope('project.open', {}), path })
            projects.push(opened.projectId)
          }
          const [first, second] = projects
          if (first === undefined || second === undefined) return assert.fail('no projects')
          const made = [...(yield* ready(first, 3)), ...(yield* ready(second, 1))]
          yield* ready(first, 1, true)
          const [long] = made
          if (long === undefined) return assert.fail('no task')
          yield* lengthen(long.threadId, items, turns)
          yield* settled(long, old)
          yield* settle()
          const coordinator = yield* (yield* Coordinator).thread(first)
          return {
            database,
            worktreeRoot: join(home, 'worktrees'),
            projects,
            coordinator,
            tasks: made.map(({ taskId, threadId }) => ({ taskId, threadId })),
          } satisfies Busy
        }).pipe(Effect.provideContext(context))
      }),
    )
    // Its agents' turns ended a while ago: just ended, their commits are going up, which a card says for a moment only.
    const store = new DatabaseSync(database)
    store.exec(`UPDATE runs SET ended_at = strftime('%Y-%m-%dT%H:%M:%fZ', ended_at, '-1 hour') WHERE ended_at IS NOT NULL`)
    store.exec(`UPDATE turn_deliveries SET ended_at = strftime('%Y-%m-%dT%H:%M:%fZ', ended_at, '-1 hour') WHERE ended_at IS NOT NULL`)
    store.close()
    return made
  })
