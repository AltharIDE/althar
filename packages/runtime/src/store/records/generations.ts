import { createHash } from 'node:crypto'
import { closeSync, existsSync, fsyncSync, openSync, readFileSync, renameSync, writeSync } from 'node:fs'

import { Ids, newId, now, type ProjectId } from '@althar/domain'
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
 * module (`nodeAttempts.ts`). What a controller writes to its run beside an
 * attempt's state, or decides not to write because the run moved on, asks
 * the same question of the run (`runRefuses`), and a step's report asks it
 * of the session that made it (`sessionRefuses`): a session row is never
 * taken over, its replacement is another row a generation up, so a report
 * from one a later session took the thread from is an older controller's.
 * Each refusal goes one way (`refuse`): said in the log, kept durably, and
 * written to the store as an observation.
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
  /** What it would have written to: a node attempt's state, its run beside that, or a step's report from a session since replaced. */
  readonly subjectType: 'node_attempt' | 'run_attempt' | 'provider_session'
  readonly subjectId: string
  /**
   * What it would have written, with the generation it named and the one that holds now, and an `id` made of them: the
   * same write refused again is the same observation, kept once.
   */
  readonly payload: Readonly<Record<string, unknown>> & { readonly id: string }
  readonly observedAt: string
}

/**
 * Where a refused write is told once it is kept, to be written to the store: the refusal fails its caller's transaction,
 * which would take a row written there back with it, so the observation is written once that transaction is over
 * (`keepRefusals`). Each runtime has its own (`refusalsLayer`, in runtime.ts).
 */
export const Refusals = Context.Reference<Listeners<Refusal>>('@althar/runtime/records/Refusals', {
  defaultValue: () => listeners<Refusal>(),
})

export const refusalsLayer = Layer.sync(Refusals, () => listeners<Refusal>())

/** What a refused write is kept as: an observation about what it would have written, never a change to it (docs/architecture/03). */
export const STALE_WRITE = 'stale_controller_write'

/**
 * Where refusals are kept until the store has them: a file beside the store's own, a line each, on disk before the
 * refusal is said to its caller. The store can't hold it yet, as the caller's transaction holds the writer and is about
 * to be taken back; so a refusal survives that rollback, a quit and a crash, and the next launch writes what this one
 * didn't. A store in memory has no file, and nothing to outlive.
 */
const journals = new WeakMap<object, string | null>()
const journalOf = (sql: SqlClient.SqlClient) =>
  Effect.gen(function* () {
    const known = journals.get(sql)
    if (known !== undefined) return known
    const [main] = yield* sql<{ file: string | null }>`SELECT file FROM pragma_database_list WHERE name = 'main'`
    const journal = main?.file === undefined || main.file === null || main.file === '' ? null : `${main.file}.refused-writes.jsonl`
    journals.set(sql, journal)
    return journal
  })

/**
 * Refuses a write for its generation, for every fence alike: said in the log, put on disk in the store's journal of
 * refusals before this is over, and told to the loop that writes it to the store as an observation. The caller then
 * fails or leaves the write out; nothing of the refusal depends on what becomes of its transaction.
 */
export const refuse = (refused: Omit<Refusal, 'payload' | 'observedAt'> & { readonly payload: Readonly<Record<string, unknown>> }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const id = createHash('sha256').update(JSON.stringify(refused.payload)).digest('hex').slice(0, 32)
    const refusal: Refusal = { ...refused, payload: { ...refused.payload, id }, observedAt: yield* now }
    yield* Effect.logWarning('A write from an older controller generation was refused').pipe(
      Effect.annotateLogs({ subject: refusal.subjectType, ...refusal.payload, id: refusal.subjectId }),
    )
    const journal = yield* journalOf(sql)
    if (journal !== null)
      yield* Effect.try(() => {
        const file = openSync(journal, 'a')
        try {
          writeSync(file, `${JSON.stringify(refusal)}\n`)
          fsyncSync(file)
        } finally {
          closeSync(file)
        }
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep a refused write on disk', cause)))
    yield* (yield* Refusals).tell(refusal)
  })

/**
 * Whether a write to a run made under `generation` is an older controller's: the run has a run attempt a generation
 * above it, as a launch's take-over or a resume leaves it. It is refused then (`refuse`), on the run attempt it was read
 * at, with what `intent` says it would have written; a run that only stopped, or ended, refuses nothing here. Inside the
 * transaction of the write it guards.
 */
export const runRefuses = (
  run: { readonly runId: string; readonly runAttemptId: string; readonly generation: number; readonly projectId: ProjectId },
  intent: Readonly<Record<string, unknown>> & { readonly by: string },
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [held] = yield* sql<{
      current: number | null
    }>`SELECT max(controller_generation) AS current FROM run_attempts WHERE run_id = ${run.runId}`
    const current = held?.current ?? null
    if (current === null || run.generation >= current) return false
    yield* refuse({
      projectId: run.projectId,
      subjectType: 'run_attempt',
      subjectId: run.runAttemptId,
      payload: { ...intent, generation: run.generation, current },
    })
    return true
  })

/**
 * Whether what a session writes is an older controller's: a later session took its thread over, a generation above it,
 * which it does as it connects to its agent (`external_session_id`), not as its row is made. It is refused then (`refuse`), on the session, with what `intent` says it would have written. A session the store
 * holds no generation for, as some tests make, has none to be older than. Inside the transaction of the write it guards.
 */
export const sessionRefuses = (sessionId: string, intent: Readonly<Record<string, unknown>> & { readonly by: string }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    // Only a session that connected took the thread: one made and still starting, or whose start failed, never did, and a
    // failed start hands the thread back to the session before it (docs/architecture/03), which reports as its lead still.
    const [held] = yield* sql<{ projectId: ProjectId | null; generation: number | null; current: number | null }>`
      SELECT s.project_id, s.controller_generation AS generation,
        (SELECT max(o.controller_generation) FROM provider_sessions o
          WHERE o.thread_id = s.thread_id AND o.external_session_id IS NOT NULL) AS current
      FROM provider_sessions s WHERE s.id = ${sessionId}`
    const generation = held?.generation ?? null
    const current = held?.current ?? null
    if (generation === null || current === null || generation >= current) return false
    yield* refuse({
      projectId: held?.projectId ?? null,
      subjectType: 'provider_session',
      subjectId: sessionId,
      payload: { ...intent, generation, current },
    })
    return true
  })

/**
 * Writes each refused write to the store as an observation, for as long as the scope lasts: a loop of its own, so it
 * writes outside the transaction the refusal failed. It starts with what an earlier launch kept on disk and didn't get
 * to write, and after each it hears, writes what the journal holds and takes out of it what the store now has. Written
 * twice, one is there once (`observations_once`). One the store won't take stays in the journal, and is tried again.
 */
export const keepRefusals = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const heard = yield* (yield* Refusals).listen
  /** Whether the store has it now: written, or there already. One the store won't take, as while its project isn't there, is said in the log. */
  const write = (refusal: Refusal) =>
    Effect.gen(function* () {
      yield* sql`INSERT OR IGNORE INTO observations ${sql.insert({
        id: yield* newId(Ids.observation),
        projectId: refusal.projectId,
        subjectType: refusal.subjectType,
        subjectId: refusal.subjectId,
        kind: STALE_WRITE,
        payload: JSON.stringify(refusal.payload),
        source: 'althar',
        observedAt: refusal.observedAt,
      })}`
      return true
    }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not keep a write refused for its generation', cause), false)))
  const journal = yield* journalOf(sql)
  /**
   * What the journal holds goes to the store, and only what the store has leaves the journal: a line it wouldn't take
   * stays for the next round or the next launch, with whatever was refused meanwhile.
   */
  const settle =
    journal === null
      ? Effect.void
      : Effect.gen(function* () {
          const read = () => (existsSync(journal) ? readFileSync(journal, 'utf8') : '')
          const lines = read()
          if (lines === '') return
          const left: Array<string> = []
          for (const line of lines.split('\n')) {
            // A line a crash cut short says nothing whole: left out.
            const refusal = yield* Effect.option(Effect.try(() => JSON.parse(line) as Refusal))
            if (refusal._tag === 'None' || typeof refusal.value?.payload?.id !== 'string') continue
            if (!(yield* write(refusal.value))) left.push(line)
          }
          // Read again and rewritten in one step, with no other fiber between: what was added while these were written is
          // kept after what is left. Written beside it and moved over it, so a crash leaves the journal whole either way.
          const now = read()
          if (!now.startsWith(lines)) return
          const kept = `${left.map((line) => `${line}\n`).join('')}${now.slice(lines.length)}`
          if (kept === now) return
          const beside = `${journal}.next`
          const file = openSync(beside, 'w')
          try {
            writeSync(file, kept)
            fsyncSync(file)
          } finally {
            closeSync(file)
          }
          renameSync(beside, journal)
        }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not read the refused writes kept on disk', cause)))
  yield* settle
  yield* (yield* Background).run('Generations.refused', (loop) => loop.stream(heard, (refusal) => Effect.andThen(write(refusal), settle)))
})
