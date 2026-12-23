import { existsSync } from 'node:fs'
import { realpath } from 'node:fs/promises'
import { dirname, isAbsolute, join, relative, sep } from 'node:path'

import type { FileSide } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import { NotFound } from '../../kit/errors/errors'
import { artifactPath } from '../../kit/files/artifactFiles'
import { ATTACHMENTS } from '../../kit/files/attachments'
import { asHere } from '../../kit/files/separators'
import { commitsOf } from '../../kit/git/git'
import { taskWorker } from '../../store/plans/workerExecution'
import { KEPT } from '../../workspace/worktrees/bringBack'
import { type CodeRoots, codeRootOf } from '../../workspace/worktrees/code'
import { baseOf } from '../../workspace/worktrees/diffs'
import { blobPiece, diskPiece, heldFiles, type PieceAsked } from '../../workspace/worktrees/fileBytes'
import type { Queries } from './queries'
import type { QueriesKit } from './kit'

/**
 * The bytes of the files a thread shows, for the window's viewer (a PDF, a spreadsheet, a video), a piece at a time: one
 * an agent handed back or the task changed, from its folder here as it is now, from its worker where it is open there, or
 * from the commit kept as its folder went (ADR-056); as it was before the task changed it; one on the coordinator's
 * default branch; one sent with a message; and a canvas's.
 */
export const fileReads = (
  { run, onReaders, config, worktreesOf, forkOf }: QueriesKit,
  codeRoots: (threadId: string) => Effect.Effect<CodeRoots, SqlError.SqlError | NotFound>,
) => {
  const held = heldFiles()
  const gone = (path: string) => new NotFound({ kind: 'file', id: path })

  /** A task's worktree a path is in, and its path there: by its whole path, or as the window names a file of several repositories, under its repository's name. */
  const placeIn = (taskId: string, named: string) =>
    Effect.gen(function* () {
      const path = asHere(named)
      const worktrees = yield* worktreesOf(taskId)
      if (isAbsolute(path)) {
        const owner = worktrees.find((one) => path.startsWith(`${one.path}${sep}`))
        return owner === undefined ? null : { owner, path: relative(owner.path, path).split(sep).join('/') }
      }
      const owner = worktrees.length > 1 ? worktrees.find((one) => path.startsWith(`${one.slug}/`)) : worktrees[0]
      return owner === undefined ? null : { owner, path: worktrees.length > 1 ? path.slice(owner.slug.length + 1) : path }
    })

  /** A task's file: as it is now, where its agent works; or as it was where the task's change starts. */
  const ofTask = (taskId: string, asked: string, side: 'now' | 'before', piece: PieceAsked) =>
    Effect.gen(function* () {
      const found = yield* placeIn(taskId, asked)
      if (found === null) return yield* gone(asked)
      const { owner, path } = found
      if (!existsSync(owner.path)) {
        // Its folder went as it finished: what it committed is in the commit kept as it did.
        if (owner.state !== 'cleaned' || owner.root === null) return yield* gone(asked)
        const [kept = null, branch = null, base = null] = yield* commitsOf(owner.root, [
          `${KEPT}${owner.folderId}`,
          `refs/heads/${owner.branch}`,
          owner.baseRef ?? '',
        ])
        const head = kept ?? branch
        if (head === null) return yield* gone(asked)
        if (side === 'now') return yield* blobPiece(held, owner.root, head, path, piece)
        if (owner.baseCommit === null) return yield* gone(asked)
        const { baseCommit } = owner
        const start = yield* forkOf(owner.root, head, base, baseCommit).pipe(Effect.orElseSucceed(() => baseCommit))
        return yield* blobPiece(held, owner.root, start, path, piece)
      }
      if (side === 'before') {
        if (owner.baseCommit === null) return yield* gone(asked)
        return yield* blobPiece(held, owner.path, yield* baseOf(owner.path, owner.baseRef, owner.baseCommit), path, piece)
      }
      // On a worker, and its folder open there: the workspace's copy may be behind it, so what the worker can't give is never taken from it.
      const workerId = yield* taskWorker(taskId)
      const at = { workerId: workerId ?? '', projectId: owner.projectId, worktree: owner.path }
      const read = config.workers?.readFilePart
      if (workerId !== null && read !== undefined && (config.workers?.holds?.(at) ?? true)) {
        const there = yield* read({ ...at, path, offset: piece.offset, length: piece.length })
        if (there === null) return yield* gone(asked)
        return { bytes: there.total, version: there.version, bodyBase64: Buffer.from(there.bytes).toString('base64') }
      }
      return yield* diskPiece(join(owner.path, path), [owner.path], piece)
    })

  /** A file sent with a message of the thread, by its copy's id: where Althar copied it, for its agent to read. */
  const sent = (threadId: string, id: string, piece: PieceAsked) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = id.lastIndexOf(':')
      const [row] = yield* sql<{ path: string }>`
        SELECT f.path FROM user_input_files f JOIN user_inputs i ON i.id = f.user_input_id
        WHERE f.user_input_id = ${id.slice(0, at)} AND f.position = ${Number(id.slice(at + 1))} AND i.thread_id = ${threadId} AND f.kind = 'file'`
      if (row === undefined) return yield* gone(id)
      // Beneath the folder its agent works in, not the copy's own, which the agent could put a link in the place of.
      const kept = row.path.lastIndexOf(`${sep}${ATTACHMENTS}${sep}`)
      return yield* diskPiece(row.path, [kept === -1 ? dirname(row.path) : row.path.slice(0, kept)], piece)
    })

  const filePiece = (threadId: string, path: string, side: FileSide | undefined, piece: PieceAsked) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      if (side === 'sent') return yield* sent(threadId, path, piece)
      const [thread] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM threads WHERE id = ${threadId}`
      if (thread === undefined) return yield* new NotFound({ kind: 'thread', id: threadId })
      if (thread.taskId !== null) return yield* ofTask(thread.taskId, path, side ?? 'now', piece)
      // The coordinator's: its repositories' default branches, which it changes nothing in.
      const found = side === undefined ? codeRootOf(yield* codeRoots(threadId), path) : null
      if (found === null || found.root.commit === null) return yield* gone(path)
      return yield* blobPiece(held, found.root.path, found.root.commit, found.path, piece)
    })

  const canvasPiece = (canvasId: string, number: number, piece: PieceAsked) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ digest: string }>`
        SELECT entry_sha256 AS digest FROM canvas_versions WHERE canvas_id = ${canvasId} AND number = ${number}`
      const root = config.artifactsRoot
      if (row === undefined || root === undefined) return yield* gone(`${canvasId} v${number}`)
      // The profile's own, which no agent writes: one kept elsewhere through a link is followed there.
      const store = yield* Effect.promise(() => realpath(root).catch(() => root))
      return yield* diskPiece(artifactPath(store, row.digest), [store], piece)
    })

  return {
    filePiece: (threadId, path, side, piece) => run(onReaders(filePiece(threadId, path, side, piece))),
    canvasPiece: (canvasId, number, piece) => run(onReaders(canvasPiece(canvasId, number, piece))),
  } satisfies Partial<Queries['Service']>
}
