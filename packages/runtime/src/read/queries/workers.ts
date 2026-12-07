import type { HomeWorkers, ProjectWorker } from '@althar/contracts'
import { Database } from '@althar/persistence-sqlite'
import { Clock, Effect } from 'effect'
import type { SqlError } from 'effect/sql'

import { Background } from '../../kit/background/background'
import { Busy } from '../../workflow/busy/busy'
import { checkoutNeeds, type Need, withNeeds } from '../../workspace/launches/toolNeeds'
import { homeWorkers, offlineWorkers, withLoads } from '../../workspace/workers/homeWorkers'
import type { QueriesKit } from './kit'

/*
 * The home's workers as Settings › Computers and the load popover list them, and a project's as Runs on does: what
 * everything that shows workers reads again every few seconds. Each runs on the store's readers, how busy each worker is
 * among it (Busy's `workers`), so none waits for a write under way nor holds the thread that answers the person, as each
 * did on the writer. What a project's files need, for what each worker lacks of it, is kept between reads: read from its
 * checkouts the first time, and once it is old, again behind the read that answers with it.
 */

/** How long what a project's checkouts need stands before a read of its workers reads it again, behind it. */
export const NEEDS_READ_AGAIN = 30_000

export const workerReads = ({ run, onReaders, config }: QueriesKit) =>
  Effect.gen(function* () {
    const scope = yield* Effect.scope
    const background = yield* Background
    /** What each project's checkouts here said they need, and when; and the projects whose needs are being read again. */
    const kept = new Map<string, { readonly at: number; readonly needs: ReadonlyArray<Need> }>()
    const reading = new Set<string>()
    const readNeeds = (projectId: string) =>
      Effect.gen(function* () {
        const needs = yield* checkoutNeeds(projectId).pipe(Effect.orElseSucceed((): ReadonlyArray<Need> => []))
        kept.set(projectId, { at: yield* Clock.currentTimeMillis, needs })
        return needs
      })
    /** A project's needs as last read: read now only where they never were, and once old, again behind this read. */
    const needsOf = (projectId: string) =>
      Effect.gen(function* () {
        const was = kept.get(projectId)
        if (was === undefined) return yield* readNeeds(projectId)
        if ((yield* Clock.currentTimeMillis) - was.at >= NEEDS_READ_AGAIN && !reading.has(projectId)) {
          reading.add(projectId)
          yield* background.fork(
            'Queries.workerNeeds',
            run(onReaders(readNeeds(projectId))).pipe(
              Effect.provideService(Database.ReadPriority, 'background'),
              Effect.ensuring(Effect.sync(() => reading.delete(projectId))),
            ),
            scope,
          )
        }
        return was.needs
      })

    return {
      workers: run(
        onReaders(
          Effect.gen(function* () {
            return yield* homeWorkers(config.workers, yield* (yield* Busy).workers)
          }),
        ),
      ),
      projectWorkers: (projectId: string) =>
        run(
          onReaders(
            Effect.gen(function* () {
              // Each that runs tasks side by side says how busy it is against its own number, and is busy once full.
              const workers = withLoads(config.workers?.list(projectId) ?? [], yield* (yield* Busy).workers)
              // Those allowed on it and not connected now, so the window says so rather than leaving them out: never placed on.
              const away = offlineWorkers(config.workers, projectId, workers)
              // What the project's files need that each lacks, for a worker that has checked itself.
              if (workers.every((worker) => worker.readiness === undefined)) return [...workers, ...away]
              return [...withNeeds(workers, yield* needsOf(projectId)), ...away]
            }),
          ),
        ),
    } satisfies {
      readonly workers: Effect.Effect<HomeWorkers, SqlError.SqlError>
      readonly projectWorkers: (projectId: string) => Effect.Effect<ReadonlyArray<ProjectWorker>, SqlError.SqlError>
    }
  })
