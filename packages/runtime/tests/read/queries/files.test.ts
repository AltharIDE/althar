import { execFileSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { mkdirSync, mkdtempSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { AgentRequestFailed } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../../src/kit/errors/errors'
import { artifactPath } from '../../../src/kit/files/artifactFiles'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Setups } from '../../../src/workspace/launches/setups'
import { Projects } from '../../../src/workspace/projects/projects'
import { KEPT } from '../../../src/workspace/worktrees/bringBack'
import { repository, runtime } from '../../support/support'

/*
 * The bytes of the files a thread shows, for the window's viewer, from
 * wherever its agent works: a task's folder as it is now and as it was
 * before the task, its worker, the commit kept once its folder went, the
 * coordinator's default branch, a message's files, and a canvas's.
 */

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

/** The test's runtime, with what screens read. */
const reading = (more: Parameters<typeof runtime>[2] = {}) => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, more)))

const WHOLE = { offset: 0, length: 1024 }
const text = (piece: { readonly bodyBase64: string }) => Buffer.from(piece.bodyBase64, 'base64').toString()

/** A task on a repository whose main has a report already, its folder set up. */
const task = Effect.gen(function* () {
  const root = repository()
  writeFileSync(join(root, 'report.pdf'), 'before')
  git(root, 'add', '.')
  git(root, 'commit', '-q', '-m', 'Report')
  const projects = yield* Projects
  const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
  const made = yield* projects.createTask({
    envelope: yield* Runtime.envelope('task.create', { title: 'Report' }),
    projectId,
    title: 'Report',
  })
  yield* (yield* Setups).ready(made.taskId)
  writeFileSync(join(made.worktree, 'report.pdf'), 'after')
  return { root, projectId, ...made }
})

const refused = <A, E, R>(read: Effect.Effect<A, E, R>) => Effect.map(Effect.flip(read), (error) => assert.instanceOf(error, NotFound))

describe('the bytes of a file a thread shows', () => {
  it.live('are the task’s as they are now, by its whole path or from its repository, and as they were before it', () =>
    Effect.gen(function* () {
      const { threadId, worktree } = yield* task
      const queries = yield* Queries
      for (const path of ['report.pdf', join(worktree, 'report.pdf')]) {
        assert.strictEqual(text(yield* queries.filePiece(threadId, path, undefined, WHOLE)), 'after')
        assert.strictEqual(text(yield* queries.filePiece(threadId, path, 'before', WHOLE)), 'before')
      }
      writeFileSync(join(worktree, 'new.pdf'), 'new')
      yield* refused(queries.filePiece(threadId, 'new.pdf', 'before', WHOLE))
      for (const path of ['gone.pdf', '/etc/hosts', '../../x.pdf']) yield* refused(queries.filePiece(threadId, path, undefined, WHOLE))
      yield* refused(queries.filePiece(`thr_${'0'.repeat(32)}`, 'report.pdf', undefined, WHOLE))
    }).pipe(Effect.provide(reading())),
  )

  it.live('are what it committed once its folder went, and what it started from', () =>
    Effect.gen(function* () {
      const { root, taskId, threadId, worktree } = yield* task
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      git(worktree, 'add', '.')
      git(worktree, 'commit', '-q', '-m', 'After')
      const [folder] = yield* sql<{ id: string }>`SELECT id FROM folders WHERE task_id = ${taskId}`
      git(root, 'update-ref', `${KEPT}${folder?.id ?? ''}`, git(worktree, 'rev-parse', 'HEAD'))
      rmSync(worktree, { recursive: true, force: true })
      // Gone while its task still works there, it is nowhere to read.
      yield* refused(queries.filePiece(threadId, 'report.pdf', undefined, WHOLE))
      yield* sql`UPDATE folders SET state = 'cleaned' WHERE task_id = ${taskId}`
      assert.strictEqual(text(yield* queries.filePiece(threadId, join(worktree, 'report.pdf'), undefined, WHOLE)), 'after')
      assert.strictEqual(text(yield* queries.filePiece(threadId, 'report.pdf', 'before', WHOLE)), 'before')
    }).pipe(Effect.provide(reading())),
  )

  it.live('are the default branch’s for the coordinator, which has no version before', () =>
    Effect.gen(function* () {
      const { projectId } = yield* task
      const queries = yield* Queries
      const { threadId } = yield* queries.coordinator(projectId)
      assert.strictEqual(text(yield* queries.filePiece(threadId, 'report.pdf', undefined, WHOLE)), 'before')
      yield* refused(queries.filePiece(threadId, 'report.pdf', 'before', WHOLE))
      yield* refused(queries.filePiece(threadId, '../report.pdf', undefined, WHOLE))
    }).pipe(Effect.provide(reading())),
  )

  it.live(
    'come from the task’s worker a part at a time while its folder is open there, and from the workspace’s copy once it isn’t',
    () => {
      const reads: Array<readonly [string, number, number]> = []
      let open = true
      const bytes = new TextEncoder().encode('on the worker')
      const workers = {
        holds: () => open,
        readFilePart: ({ path, offset, length }: { readonly path: string; readonly offset: number; readonly length: number }) =>
          Effect.suspend(() => {
            reads.push([path, offset, length])
            if (path === 'gone.pdf') return Effect.succeed(null)
            return path === 'report.pdf'
              ? Effect.succeed({ bytes: bytes.subarray(offset, offset + length), total: bytes.length, version: 'v1' })
              : Effect.fail(new AgentRequestFailed({ method: 'workspace/file', failure: 'transient', message: 'The worker went away.' }))
          }),
      } as unknown as NonNullable<NonNullable<Parameters<typeof runtime>[2]>['workers']>
      return Effect.gen(function* () {
        const { taskId, threadId, worktree } = yield* task
        const queries = yield* Queries
        const sql = yield* SqlClient.SqlClient
        const at = '2026-11-01T00:00:00.000Z'
        const version = `wver_${'a'.repeat(32)}`
        yield* sql`INSERT INTO workflow_definitions (id, name, created_at) VALUES (${`wdef_${'a'.repeat(32)}`}, 'placed', ${at})`
        yield* sql`INSERT INTO workflow_versions (id, definition_id, version, content_hash, definition, created_at)
        VALUES (${version}, ${`wdef_${'a'.repeat(32)}`}, 1, ${'0'.repeat(64)}, '{}', ${at})`
        yield* sql`INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, parameters, proposed_by_actor_id, state, proposed_at, decided_at)
        SELECT ${`plan_${'a'.repeat(32)}`}, project_id, id, ${version}, ${JSON.stringify({ workerId: `wrk_${'a'.repeat(32)}`, steps: [] })},
          (SELECT id FROM actors LIMIT 1), 'accepted', ${at}, ${at} FROM tasks WHERE id = ${taskId}`
        const first = yield* queries.filePiece(threadId, 'report.pdf', undefined, { offset: 0, length: 6 })
        const rest = yield* queries.filePiece(threadId, 'report.pdf', undefined, { offset: 6, length: 20, version: first.version })
        assert.deepStrictEqual([text(first), text(rest), first.bytes], ['on the', ' worker', 13])
        // Only what was asked for crosses the network.
        assert.deepStrictEqual(reads, [
          ['report.pdf', 0, 6],
          ['report.pdf', 6, 20],
        ])
        // What came back of it earlier never stands for what the worker has now: it says it can't be read, or is gone.
        for (const name of ['large.mp4', 'gone.pdf']) writeFileSync(join(worktree, name), 'copy')
        assert.instanceOf(yield* Effect.flip(queries.filePiece(threadId, 'large.mp4', undefined, WHOLE)), AgentRequestFailed)
        yield* refused(queries.filePiece(threadId, 'gone.pdf', undefined, WHOLE))
        open = false
        assert.strictEqual(text(yield* queries.filePiece(threadId, 'report.pdf', undefined, WHOLE)), 'after')
      }).pipe(Effect.provide(reading({ workers })))
    },
  )

  it.live('are a message’s file by its copy’s id, on its own thread alone, never a folder’s', () =>
    Effect.gen(function* () {
      const { projectId, threadId, worktree } = yield* task
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const inputId = `input_${'a'.repeat(32)}`
      const path = join(worktree, '.althar/attachments/one/spec.pdf')
      mkdirSync(dirname(path), { recursive: true })
      writeFileSync(path, 'the spec')
      const [actor] = yield* sql<{ id: string }>`SELECT id FROM actors LIMIT 1`
      const at = '2026-11-01T00:00:00.000Z'
      yield* sql`INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, disposition, body, author_actor_id, state, accepted_at)
        VALUES (${inputId}, ${projectId}, ${threadId}, 900, ${`cmd_${randomBytes(16).toString('hex')}`}, 'after_current', 'Read it', ${actor?.id ?? ''}, 'queued', ${at})`
      yield* sql`INSERT INTO user_input_files (project_id, user_input_id, position, name, kind, media_type, bytes, entries, path)
        VALUES (${projectId}, ${inputId}, 1, 'spec.pdf', 'file', 'application/pdf', 8, NULL, ${path}),
          (${projectId}, ${inputId}, 2, 'one', 'folder', NULL, 8, 1, ${dirname(path)})`
      assert.strictEqual(text(yield* queries.filePiece(threadId, `${inputId}:1`, 'sent', WHOLE)), 'the spec')
      const coordinator = yield* queries.coordinator(projectId)
      yield* refused(queries.filePiece(coordinator.threadId, `${inputId}:1`, 'sent', WHOLE))
      for (const id of [`${inputId}:2`, `${inputId}:3`, 'spec.pdf']) yield* refused(queries.filePiece(threadId, id, 'sent', WHOLE))
      // Nor what an agent's link puts in its folder's place, out of the task's own.
      const outside = mkdtempSync(join(tmpdir(), 'althar-outside-'))
      writeFileSync(join(outside, 'spec.pdf'), 'secret')
      for (const folder of [dirname(path), dirname(dirname(path))]) {
        renameSync(folder, `${folder}-kept`)
        mkdirSync(join(outside, 'one'), { recursive: true })
        writeFileSync(join(outside, 'one', 'spec.pdf'), 'secret')
        symlinkSync(outside, folder)
        yield* refused(queries.filePiece(threadId, `${inputId}:1`, 'sent', WHOLE))
        unlinkSync(folder)
        renameSync(`${folder}-kept`, folder)
      }
      assert.strictEqual(text(yield* queries.filePiece(threadId, `${inputId}:1`, 'sent', WHOLE)), 'the spec')
    }).pipe(Effect.provide(reading())),
  )

  it.live('are a canvas version’s entry, from the artifact store', () => {
    const root = mkdtempSync(join(tmpdir(), 'althar-artifacts-'))
    return Effect.gen(function* () {
      const { projectId, threadId } = yield* task
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const digest = createHash('sha256').update('a deck').digest('hex')
      const path = artifactPath(root, digest)
      mkdirSync(dirname(path), { recursive: true })
      writeFileSync(path, 'a deck')
      const canvasId = `cnv_${'a'.repeat(32)}`
      const [actor] = yield* sql<{ id: string }>`SELECT id FROM actors LIMIT 1`
      const at = '2026-11-01T00:00:00.000Z'
      yield* sql`INSERT INTO canvases (id, project_id, name, title, kind, created_by_actor_id, created_at)
        VALUES (${canvasId}, ${projectId}, 'deck', 'Deck', 'picture', ${actor?.id ?? ''}, ${at})`
      yield* sql`INSERT INTO canvas_versions (canvas_id, number, base, manifest, entry, entry_sha256, kind, title, files, bytes, actor_id, thread_id, created_at)
        VALUES (${canvasId}, 1, NULL, ${digest}, 'deck.pptx', ${digest}, 'picture', 'Deck', 1, 6, ${actor?.id ?? ''}, ${threadId}, ${at})`
      assert.strictEqual(text(yield* queries.canvasPiece(canvasId, 1, WHOLE)), 'a deck')
      yield* refused(queries.canvasPiece(canvasId, 2, WHOLE))
    }).pipe(Effect.provide(reading({ artifactsRoot: root })))
  })
})
