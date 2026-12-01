import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Database } from '@althar/persistence-sqlite'
import { removeTreeSync } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Projects } from '../src/Projects'
import { Queries } from '../src/Queries'
import * as Runtime from '../src/Runtime'
import { Setups } from '../src/Setups'
import { repository, runtime } from './support'

/*
 * What a screen reads runs on the store's readers (queries/kit.ts `onReaders`), off the thread that answers the person.
 * Its statements read what was committed, so none waits for a write under way, and a read after a command has what the
 * command did.
 * However many reads come at once, each is answered: past what a reader holds, a statement waits for room.
 */

/** The runtime over a store on disk, which has readers, in a folder removed after. */
const onDisk = <A, E>(use: Effect.Effect<A, E, Layer.Success<ReturnType<typeof layerIn>>>) => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-screen-reads-'))
  return use.pipe(Effect.provide(layerIn(folder)), Effect.ensuring(Effect.sync(() => removeTreeSync(folder))))
}
const layerIn = (folder: string) => Queries.layer.pipe(Layer.provideMerge(runtime(join(folder, 'profile.sqlite'))))

/** A project with tasks of these titles, each its id and its thread's, their worktrees set up. */
const tasks = (...titles: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const made = yield* Effect.forEach(titles, (title) =>
      Effect.flatMap(Runtime.envelope('task.create', { title }), (envelope) =>
        projects.createTask({ envelope, projectId, title, plain: true }),
      ),
    )
    const setups = yield* Setups
    yield* Effect.forEach(made, (one) => setups.ready(one.taskId))
    return { projectId, made }
  })

describe('a screen’s reads', () => {
  it.live('answer while the writer is held, with what was committed, and have what a command did once it is', () =>
    onDisk(
      Effect.gen(function* () {
        const queries = yield* Queries
        const sql = yield* SqlClient.SqlClient
        // Made by a command, a task is on the list read straight after.
        const { projectId, made } = yield* tasks('Before')
        const [task] = made
        assert.deepEqual(
          (yield* queries.tasks(projectId)).tasks.map((one) => one.title),
          ['Before'],
        )
        // The writer held by a transaction that renamed it and hasn't committed: a read doesn't wait for it, nor see it.
        const wrote = yield* Deferred.make<void>()
        const commit = yield* Deferred.make<void>()
        const holding = yield* Effect.forkChild(
          sql.withTransaction(
            Effect.gen(function* () {
              yield* sql`UPDATE tasks SET title = 'After' WHERE id = ${task!.taskId}`
              yield* Deferred.succeed(wrote, undefined)
              yield* Deferred.await(commit)
            }),
          ),
        )
        yield* Deferred.await(wrote)
        assert.strictEqual((yield* queries.task(task!.taskId)).title, 'Before')
        yield* Deferred.succeed(commit, undefined)
        yield* Fiber.join(holding)
        // Committed, the next read has it.
        assert.strictEqual((yield* queries.task(task!.taskId)).title, 'After')
      }),
    ),
  )

  it.live('are each answered, however many the window asks for at once', () =>
    onDisk(
      Effect.gen(function* () {
        const queries = yield* Queries
        const { projectId, made } = yield* tasks('One', 'Two', 'Three', 'Four')
        // Each thread read eight times over, with the board, the home and the projects: far more statements at once than a
        // reader holds, every one of them the window's, which it waits on.
        const reads = Array.from({ length: 8 }, () => [
          ...made.map((one) => Effect.map(queries.thread(one.threadId), (thread) => thread.task.title)),
          Effect.map(queries.board(projectId), (board) => board.tasks.length),
          Effect.map(queries.home(), (home) => home.projects.length),
          Effect.map(queries.projects, (list) => list.projects.length),
        ]).flat()
        const answers = yield* Effect.all(reads, { concurrency: 'unbounded' }).pipe(
          Effect.provideService(Database.ReadPriority, 'interactive'),
        )
        assert.deepEqual(answers.slice(0, 7), ['One', 'Two', 'Three', 'Four', 4, 1, 1])
        assert.lengthOf(answers, 56)
      }),
    ),
  )
})
