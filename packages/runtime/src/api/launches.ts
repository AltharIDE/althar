import { lstatSync, realpathSync } from 'node:fs'
import { basename, dirname, isAbsolute, join, type posix, relative, resolve, sep } from 'node:path'

import { type ApiHandlers, codedError } from '@althar/contracts'
import { Effect, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { taskWorker } from '../store/plans/workerExecution'
import { codeRootOf, namedIn } from '../workspace/worktrees/code'
import { NotFound } from '../kit/errors/errors'
import { RuntimeConfig } from '../store/instance/config'
import { Instance } from '../store/instance/instance'
import { Fetches } from '../connections/codeHosts/fetches'
import { Launches } from '../workspace/launches/launches'
import { Terminals } from '../workspace/launches/terminals'
import { Queries } from '../read/queries/queries'
import { Sessions } from '../sessions/sessions'
import type { ApiKit } from './kit'

/** Whether something is at a path, a link to nothing included. */
const isThere = (path: string) => {
  try {
    lstatSync(path)
    return true
  } catch {
    return false
  }
}

/**
 * Where a path really is, links followed: for one not there yet, its nearest
 * folder that is, and the rest after it. A link to nothing is nowhere: the
 * empty path, which is inside no folder.
 */
const realOf = (path: string): string => {
  let at = path
  const rest: string[] = []
  while (!isThere(at) && dirname(at) !== at) {
    rest.unshift(basename(at))
    at = dirname(at)
  }
  try {
    return join(realpathSync(at), ...rest)
  } catch {
    return ''
  }
}

/** Whether a file is in a folder, as this system writes paths (`C:\\…` on Windows): not the folder itself, nor out of it by `..`. */
export const isInside = (
  folder: string,
  file: string,
  paths: Pick<typeof posix, 'relative' | 'isAbsolute' | 'sep'> = { relative, isAbsolute, sep },
) => {
  const within = paths.relative(folder, file)
  return within !== '' && within !== '..' && !within.startsWith(`..${paths.sep}`) && !paths.isAbsolute(within)
}

/**
 * What Althar runs or opens on this computer for a project: runnables, scripts, launches and their output, terminals.
 * What a session left running in the background, and opening a task's files in an editor.
 */
export const launchesHandlers = ({ actorId, api, holdingFolder }: ApiKit) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const launches = yield* Launches
    const terminals = yield* Terminals
    const fetches = yield* Fetches
    const queries = yield* Queries
    const instance = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const openingFolder = (taskId: string) => holdingFolder(taskId, Effect.void)
    const config = yield* RuntimeConfig
    /**
     * Where a task's folder is, and one of its files where a path is given: its worktree, or with several the folder that
     * holds them, which its changes' paths start from. A path from its changes, never one that leaves the folder, by `..`
     * or by a link. Null where the task works on a worker, or the path leaves it.
     */
    const placeInTask = (taskId: string, path: string | undefined) =>
      Effect.gen(function* () {
        if ((yield* taskWorker(taskId)) !== null) return null
        yield* openingFolder(taskId)
        const worktrees = yield* sql<{ path: string }>`
              SELECT path FROM folders WHERE task_id = ${taskId} AND device_id = ${instance.deviceId} ORDER BY created_at, rowid`
        const [first] = worktrees
        if (first === undefined) return yield* new NotFound({ kind: 'task worktree', id: taskId })
        const folder = yield* Effect.sync(() => realOf(worktrees.length > 1 ? dirname(first.path) : first.path))
        const file = path === undefined ? null : yield* Effect.sync(() => realOf(resolve(folder, path)))
        return file !== null && !isInside(folder, file) ? null : { folder, file }
      })
    /**
     * A file an agent named: a task's in its folder, as a task's folder is found, with several worktrees the one that holds
     * them; the coordinator's in the person's own checkout of its repository. Never a path that leaves the folder, by `..`
     * or by a link; the folder alone where the file isn't there, as on another branch. Null where it names none there. A file
     * handed back is named by its whole path.
     */
    const placeOfCode = (threadId: string, asked: string) =>
      Effect.gen(function* () {
        const [thread] = yield* sql<{ taskId: string | null }>`SELECT task_id FROM threads WHERE id = ${threadId}`
        if (thread?.taskId != null) {
          if ((yield* taskWorker(thread.taskId)) !== null) return null
          yield* openingFolder(thread.taskId)
        }
        const place = yield* queries.codeRoots(threadId)
        const path = namedIn(place, asked)
        const found = codeRootOf(place, path)
        if (found === null) return null
        const whole = place.kind === 'task' && place.roots.length > 1
        const folder = yield* Effect.sync(() => realOf(whole ? dirname(found.root.editor) : found.root.editor))
        const file = yield* Effect.sync(() => realOf(resolve(folder, whole ? path : found.path)))
        if (!isInside(folder, file)) return null
        return { folder, file: isThere(file) ? file : null }
      })
    return {
      ListEditors: () => Effect.succeed(config.editors?.list() ?? []),
      OpenInEditor: ({ taskId, editor, path, line }) =>
        api(
          Effect.gen(function* () {
            const open = config.editors?.open
            if (open === undefined) return false
            const place = yield* placeInTask(taskId, path)
            return place === null ? false : yield* open(editor, place.folder, place.file, line ?? null)
          }),
        ),
      OpenCode: ({ threadId, editor, path, line }) =>
        api(
          Effect.gen(function* () {
            const open = config.editors?.open
            if (open === undefined) return false
            const place = yield* placeOfCode(threadId, path)
            return place === null ? false : yield* open(editor, place.folder, place.file, place.file === null ? null : (line ?? null))
          }),
        ),
      // Where the same would open, for a window on another computer that opens it in an editor of its own.
      PlaceInTask: ({ taskId, path }) => api(placeInTask(taskId, path)),
      PlaceOfCode: ({ threadId, path }) => api(placeOfCode(threadId, path)),
      StopBackground: ({ threadId, id }) => api(sessions.stopBackground(threadId, id)),
      ReadBackgroundOutput: ({ threadId, id }) => api(sessions.backgroundOutput(threadId, id)),
      ClearBackground: ({ threadId, id }) => api(sessions.clearBackground(threadId, id)),
      RunProject: ({ projectId, taskId, threadId, runnableId, branch, pullRequest, repository }) =>
        api(
          launches.start({
            projectId,
            taskId,
            threadId,
            ...(runnableId === undefined ? {} : { runnableId }),
            ...(repository === undefined ? {} : { repository }),
            ...(branch !== undefined
              ? { ref: { kind: 'branch' as const, name: branch } }
              : pullRequest !== undefined
                ? { ref: { kind: 'pull_request' as const, which: pullRequest } }
                : {}),
          }),
        ),
      GetRunnableRefs: ({ projectId, text }) => api(fetches.offered(projectId, text)),
      KeepRunnable: ({ projectId, id, name, command, repository }) =>
        api(
          Effect.map(
            launches.keepRunnable({
              projectId,
              ...(id === undefined ? {} : { id }),
              name,
              command,
              ...(repository === undefined ? {} : { repository }),
              actorId: actorId,
            }),
            (kept) => ({ id: kept.id }),
          ),
        ),
      DropRunnable: ({ projectId, id }) => api(launches.dropRunnable({ projectId, id, actorId: actorId })),
      OrderRunnables: ({ projectId, ids }) => api(launches.orderRunnables({ projectId, ids, actorId: actorId })),
      GetRepositoryScripts: ({ projectId }) => api(launches.scripts(projectId)),
      StopLaunch: ({ id }) => api(launches.stop(id)),
      ClearLaunch: ({ id }) => api(launches.clear(id)),
      ReadLaunchOutput: ({ id }) => api(launches.output(id)),
      OpenTerminal: ({ commandId: _commandId, ...input }) =>
        api(
          terminals.open({
            id: input.id,
            projectId: input.projectId,
            taskId: input.taskId,
            cols: input.cols,
            rows: input.rows,
            ...(input.launchId === undefined ? {} : { launchId: input.launchId }),
            ...(input.repository === undefined ? {} : { repository: input.repository }),
            ...(input.checkedOut === undefined ? {} : { checkedOut: input.checkedOut }),
          }),
        ),
      // A terminal is the person's own shell, on the computer whose window or paired window opens it: a workspace runs it where its files are.
      ListTerminals: ({ projectId }) => api(terminals.ofProject(projectId)),
      ListLaunches: ({ projectId }) => api(launches.ofProject(projectId)),
      AttachTerminal: ({ id }) =>
        Stream.mapError(terminals.attach(id), (error) => codedError({ _tag: 'NotFound', what: 'terminal', name: error.id })),
      // Each key as it is pressed: straight to the shell, not through the call log a command keeps.
      WriteTerminal: ({ id, data }) => api(terminals.write(id, data)),
      ResizeTerminal: ({ id, cols, rows }) => api(terminals.resize(id, cols, rows)),
      CloseTerminal: ({ id }) => api(terminals.close(id)),
    } satisfies Partial<ApiHandlers>
  })
