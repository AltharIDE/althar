import { Ids, newId, type ProjectId } from '@althar/domain'
import { Context, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Background } from '../../kit/background/background'
import { type Listeners, listeners } from '../../kit/background/listeners'

/*
 * Controller generations (docs/architecture/02, "Controller generation and
 * fencing"). Whoever controls a run attempt or a thread's session holds it
 * under a generation, a number the store keeps beside it
 * (`controller_generation`) and raises each time it is taken over:
 *
 * - a run's first run attempt starts at the first generation, and so does a
 *   thread's first session;
 * - a launch that finds a run attempt still active, left by the launch
 *   before it, takes it over as it reconciles: the attempt's generation goes
 *   up by one and the attempt becomes this launch's (`takeOverRuns`);
 * - resuming a run makes a new run attempt one generation above every
 *   attempt the run had (`nextRunGeneration`);
 * - a session that takes a thread over from one before it, lost with the
 *   launch, failed, ended or superseded by a switch, starts one generation
 *   above every session the thread had (`nextSessionGeneration`).
 *
 * Whatever advances a node attempt says the generation it read its run at,
 * and one older than the run's is refused in one place, the attempt's own
 * module (`nodeAttempts.ts`). A session row is never taken over: its
 * replacement is another row, and the old one ends, which its lifecycle
 * doesn't leave again; so its id is its fence, and its generation says which
 * of its thread's controllers it was, on its turns and processes too.
 *
 * Nothing here leases an attempt to a runner (ADR-103): a later lease issues
 * the same number, raised the same way, with an expiry beside it.
 */

/** The generation a run's first attempt, and a thread's first session, starts at: what every row of an older store holds. */
export const FIRST_GENERATION = 1

/**
 * What a process no attempt or session owns is recorded with: a one-off probe of an agent, a judge's call, a setup, the
 * project run by hand. It is its launch's alone (`runtime_instance_id`), which the next launch stops by; nobody takes
 * it over, so there is no generation for it to be older than, and none is kept.
 */
export const NO_CONTROLLER = null

/** The workspace itself, where it writes on the person's word or its own rules rather than as an attempt's controller. */
export const WORKSPACE = 'workspace'

/** Under whose authority an attempt is written: a controller generation of its run, or the workspace's own. */
export type By = number | typeof WORKSPACE

/**
 * Takes over each run attempt an earlier launch left active, as this one reconciles (store/instance/reconcile.ts): one
 * generation up, and this launch's from now on, so whatever still held it under the old one is refused. Its node
 * attempts keep the generation they were last moved under until this launch moves them. How many it took over.
 */
export const takeOverRuns = (instanceId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const taken = yield* sql<{ id: string; projectId: ProjectId; controllerGeneration: number; revision: number }>`
      UPDATE run_attempts SET controller_generation = controller_generation + 1, controller_instance_id = ${instanceId},
        revision = revision + 1
      WHERE state = 'active' AND controller_instance_id <> ${instanceId}
      RETURNING id, project_id, controller_generation, revision`
    return taken
  })

/** The generation a run's next run attempt starts at, as resuming it makes one: above every attempt it had. In the transaction that makes it. */
export const nextRunGeneration = (runId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [last] = yield* sql<{ n: number | null }>`SELECT max(controller_generation) AS n FROM run_attempts WHERE run_id = ${runId}`
    return (last?.n ?? 0) + 1
  })

/** The generation a thread's next session starts at: the first, or above every session it had. In the transaction that makes it. */
export const nextSessionGeneration = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [last] = yield* sql<{ n: number | null }>`
      SELECT max(controller_generation) AS n FROM provider_sessions WHERE thread_id = ${threadId}`
    return (last?.n ?? 0) + 1
  })

/** The generation a session holds its thread under, for what is recorded as its: a turn, a process. */
export const sessionGeneration = (sessionId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [session] = yield* sql<{ n: number | null }>`SELECT controller_generation AS n FROM provider_sessions WHERE id = ${sessionId}`
    return session?.n ?? FIRST_GENERATION
  })

/** A write refused for its generation: whose it was and what it would have written. */
export interface Refusal {
  readonly projectId: ProjectId | null
  readonly subjectType: 'node_attempt'
  readonly subjectId: string
  /** What it would have written, with the generation it named and the one its run holds. */
  readonly payload: Readonly<Record<string, unknown>>
  readonly observedAt: string
}

/**
 * Where a refused write is told, to be kept: the refusal fails its caller's transaction, which would take a row written
 * there back with it, so it is said here and written once that transaction is over (`keepRefusals`). Each runtime has
 * its own (`refusalsLayer`, in runtime.ts); with nobody listening, as in a test of a store alone, only the log says it.
 */
export const Refusals = Context.Reference<Listeners<Refusal>>('@althar/runtime/records/Refusals', {
  defaultValue: () => listeners<Refusal>(),
})

export const refusalsLayer = Layer.sync(Refusals, () => listeners<Refusal>())

/** What a refused write is kept as: an observation about what it would have written, never a change to it (docs/architecture/03). */
export const STALE_WRITE = 'stale_controller_write'

/**
 * Keeps each refused write as an observation, for as long as the scope lasts: a loop of its own, so it writes outside
 * the transaction the refusal failed. One the store won't take, as for a project since removed, is said in the log.
 */
export const keepRefusals = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const heard = yield* (yield* Refusals).listen
  yield* (yield* Background).run('Generations.refused', (loop) =>
    loop.stream(heard, (refusal) =>
      Effect.gen(function* () {
        yield* sql`INSERT INTO observations ${sql.insert({
          id: yield* newId(Ids.observation),
          projectId: refusal.projectId,
          subjectType: refusal.subjectType,
          subjectId: refusal.subjectId,
          kind: STALE_WRITE,
          payload: JSON.stringify(refusal.payload),
          source: 'althar',
          observedAt: refusal.observedAt,
        })}`
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep a write refused for its generation', cause))),
    ),
  )
})
