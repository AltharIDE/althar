import { existsSync, realpathSync } from 'node:fs'
import { join } from 'node:path'

import type { LineComment } from '@althar/contracts'
import { Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { baseOf, changedFiles, fileDiff, unchangedFileDiff } from '../../workspace/worktrees/diffs'
import { taskFindingsOf } from '../../workspace/worktrees/taskFindings'
import { keepLineComments, lineCommentsOf } from '../../connections/codeHosts/lineComments'
import { type CodeRoot, type CodeRoots, findCode, readCode, readCodeImage } from '../../workspace/worktrees/code'
import { NotFound } from '../../kit/errors/errors'
import { commitOf } from '../../kit/git/git'
import type { Queries } from './queries'
import type { QueriesKit } from './kit'

/** A task's changes and the code a thread names: one file's diff, what its reviews found, the comments on its lines, and the files where its agent works. */
export const codeReads = ({ run, onReaders, instance, config, worktreesOf, removedDiff }: QueriesKit) => {
  /** One file a task changed, as a diff from its base to its worktree on this device; in several repositories, named under its repository's. */
  const diffOf = (taskId: string, path: string, untouched = false) =>
    Effect.gen(function* () {
      const worktrees = yield* worktreesOf(taskId)
      const slash = path.indexOf('/')
      const named = worktrees.length > 1 ? worktrees.find((worktree) => worktree.slug === path.slice(0, slash)) : worktrees[0]
      const inside = worktrees.length > 1 ? path.slice(slash + 1) : path
      if (named === undefined || named.baseCommit === null) return yield* new NotFound({ kind: 'task’s worktree', id: taskId })
      const kept = () => removedDiff(named, inside)
      const local = untouched
        ? unchangedFileDiff(named.path, inside)
        : Effect.flatMap(baseOf(named.path, named.baseRef, named.baseCommit), (base) => fileDiff(named.path, base, inside))
      // Cleanup can take the checkout while Git is reading it.
      const diff = yield* existsSync(named.path)
        ? local.pipe(Effect.catch((error) => (existsSync(named.path) ? Effect.fail(error) : kept())))
        : kept()
      return worktrees.length > 1
        ? {
            ...diff,
            file: {
              ...diff.file,
              path: `${named.slug}/${diff.file.path}`,
              from: diff.file.from === null ? null : `${named.slug}/${diff.file.from}`,
            },
          }
        : diff
    })

  /** What a task's reviews found, placed in its worktrees here as they are now. */
  const findingsOf = (taskId: string, review?: string) =>
    Effect.gen(function* () {
      const worktrees = (yield* worktreesOf(taskId)).filter((worktree) => worktree.baseCommit !== null && existsSync(worktree.path))
      const placed = yield* Effect.forEach(
        worktrees,
        (worktree) =>
          Effect.gen(function* () {
            const base = yield* baseOf(worktree.path, worktree.baseRef, worktree.baseCommit ?? '')
            const changed = yield* changedFiles(worktree.path, base).pipe(Effect.orElseSucceed(() => []))
            return {
              slug: worktree.slug,
              path: worktree.path,
              workspaceId: worktree.workspaceId,
              changed: new Set(changed.map((file) => file.path)),
            }
          }),
        { concurrency: 'unbounded' },
      )
      return yield* taskFindingsOf(taskId, placed, review)
    })

  /** A task's worktrees here, by their slugs, as its comments name their files. */
  const commentedWorktrees = (taskId: string) =>
    Effect.map(worktreesOf(taskId), (worktrees) =>
      worktrees.filter((worktree) => existsSync(worktree.path)).map((worktree) => ({ slug: worktree.slug, path: worktree.path })),
    )

  const keptComments = (threadId: string, comments: ReadonlyArray<LineComment>) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [thread] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM threads WHERE id = ${threadId}`
      const worktrees = thread?.taskId == null ? [] : yield* commentedWorktrees(thread.taskId)
      return yield* keepLineComments(worktrees, comments)
    })

  /** Where a folder really is, as an agent may write it: its links followed. */
  const realOrNot = (path: string) => {
    try {
      return [realpathSync(path)].filter((real) => real !== path)
    } catch {
      return []
    }
  }

  /**
   * Where a thread's agent works, for the code it names (code.ts): its
   * task's worktrees on this device, as they are; or for the coordinator,
   * each of the project's repositories here at its default branch, as this
   * device last fetched it (the coordinator's own copy is made from it), or
   * as the branch is here when it never was.
   */
  const codeRoots = (threadId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [thread] = yield* sql<{ taskId: string | null; projectId: string; project: string }>`
        SELECT t.task_id, t.project_id, p.slug AS project FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.id = ${threadId}`
      if (thread === undefined) return yield* new NotFound({ kind: 'thread', id: threadId })
      if (thread.taskId !== null) {
        const worktrees = (yield* worktreesOf(thread.taskId)).filter((worktree) => existsSync(worktree.path))
        const roots = yield* Effect.forEach(worktrees, (worktree) =>
          Effect.map(
            worktree.baseCommit === null ? Effect.succeed(null) : baseOf(worktree.path, worktree.baseRef, worktree.baseCommit),
            (base): CodeRoot => ({
              slug: worktree.slug,
              name: worktree.name,
              branch: worktree.branch,
              path: worktree.path,
              commit: null,
              base,
              within: null,
              seen: realOrNot(worktree.path),
              editor: worktree.path,
            }),
          ),
        )
        return { kind: 'task', roots } satisfies CodeRoots
      }
      const bindings = yield* sql<{ slug: string; name: string; base: string | null; within: string | null; repository: string }>`
        SELECT b.slug, b.display_name AS name, b.default_base_ref AS base, b.folder AS within, l.path AS repository
        FROM repository_bindings b
        JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
        WHERE b.project_id = ${thread.projectId} AND b.detached_at IS NULL
        ORDER BY b.created_at, b.rowid`
      const roots = yield* Effect.forEach(bindings, (binding) =>
        Effect.gen(function* () {
          const branch = binding.base ?? 'main'
          const commit = yield* commitOf(binding.repository, `origin/${branch}`).pipe(
            Effect.catch(() => commitOf(binding.repository, branch)),
            Effect.option,
          )
          if (Option.isNone(commit)) return []
          const copy = join(config.worktreeRoot, thread.project, '.coordinator', binding.slug)
          const root: CodeRoot = {
            slug: binding.slug,
            name: binding.name,
            branch,
            path: binding.repository,
            commit: commit.value,
            base: null,
            within: binding.within,
            seen: [copy, ...realOrNot(copy), ...realOrNot(binding.repository)],
            editor: binding.repository,
          }
          return [root]
        }),
      )
      return { kind: 'default', roots: roots.flat() } satisfies CodeRoots
    })

  /** What the names in a thread's messages name, where its agent works; a coordinator's message, from its default branch as it was when said. */
  const codeFound = (
    threadId: string,
    messages: ReadonlyArray<{ readonly itemId?: string | undefined; readonly names: ReadonlyArray<string> }>,
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const place = yield* codeRoots(threadId)
      const ids = [...new Set(messages.flatMap((message) => (message.itemId === undefined ? [] : [message.itemId])))]
      const said =
        place.kind === 'default' && ids.length > 0
          ? new Map(
              (yield* sql<{ id: string; createdAt: string }>`
                SELECT id, created_at FROM thread_items WHERE thread_id = ${threadId} AND id IN ${sql.in(ids)}`).map((row) => [
                row.id,
                row.createdAt,
              ]),
            )
          : new Map<string, string>()
      const found = yield* findCode(
        place,
        messages.map((message) => ({
          at: message.itemId === undefined ? null : (said.get(message.itemId) ?? null),
          names: message.names,
        })),
      )
      return {
        place: { kind: place.kind, repositories: place.roots.map(({ slug, name, branch }) => ({ slug, name, branch })) },
        messages: found.map((one) => ({ found: one })),
      }
    })

  return {
    fileDiff: (taskId, path, untouched) => run(onReaders(diffOf(taskId, path, untouched))),
    findings: (taskId, review) => run(onReaders(findingsOf(taskId, review))),
    lineComments: (taskId) => run(onReaders(Effect.flatMap(commentedWorktrees(taskId), (worktrees) => lineCommentsOf(taskId, worktrees)))),
    // What a message sends with it, read as the person sends it: a command's, not a screen's.
    keepLineComments: (threadId, comments) => run(keptComments(threadId, comments)),
    codeRoots: (threadId) => run(onReaders(codeRoots(threadId))),
    findCode: (threadId, messages) => run(onReaders(codeFound(threadId, messages))),
    readCode: (threadId, path, commit, line) =>
      run(onReaders(Effect.flatMap(codeRoots(threadId), (place) => readCode(place, path, commit, line)))),
    readCodeImage: (threadId, path) => run(onReaders(Effect.flatMap(codeRoots(threadId), (place) => readCodeImage(place, path)))),
  } satisfies Partial<Queries['Service']>
}
