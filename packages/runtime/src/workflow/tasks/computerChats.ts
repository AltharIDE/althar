import { existsSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'

import { Clock, Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { ToolServer } from '../../agents/tools/toolServer'
import { Background } from '../../kit/background/background'
import { RuntimeConfig } from '../../store/instance/config'
import { contained } from '../../store/instance/failures'
import { Instance } from '../../store/instance/instance'
import { envelope } from '../../store/records/envelope'
import { makeRepository } from '../../workspace/projects/newRepository'
import { quietChat } from '../../workspace/tasks/kinds'
import { Projects } from '../../workspace/projects/projects'
import { Tasks } from './tasks'

/*
 * The person's chats with no project, on a workspace that is their own computer (`HostConfig.ownComputer`): a place of this
 * device's, a project to the store, which is none of the person's projects. Its repository is one Althar makes in the
 * profile, an empty first commit on main and no remote, so each chat is an aside in a copy of it, a folder of its own
 * that nothing fetches into. Its rules allow everything (policy/policies.ts, `seedRules`), as the person works on their own
 * computer: what can't be undone, as deleting or moving away what isn't the chat's own, still asks, and secrets are refused.
 *
 * Its chats have no board: they stay on Scratch whatever they do (workspace/tasks/scratch.ts), are given only the tools
 * about no project (`inChat`), and once one has been quiet a week, unpinned, its lead at no turn and nothing of it waiting on
 * the person, it is settled as Done (`Tasks.putAway`), all of that read again where it is written, so a chat said to or
 * pinned since the sweep found it stays, and nothing is let go or stopped. Writing to it again brings it back, as it brings
 * back any task settled so.
 */

/** How long a chat with no project is quiet before it is put away. */
export const QUIET = Duration.days(7)

/** How often the chats are looked at for one that has been quiet that long. */
const EVERY = Duration.hours(1)

/** The longest making the place may hold the runtime's start. */
const MAKING = Duration.seconds(10)

/** Where the place's repository goes: in the profile, beside the store; a folder of its own for a store in memory, as a test's. */
const folderOf = (database: string) =>
  database === ':memory:' ? join(mkdtempSync(join(tmpdir(), 'althar-profile-')), 'computer') : join(dirname(database), 'computer')

/** The place, for a runtime whose store is `database`. */
export const computerChats = (database: string) =>
  Layer.effectDiscard(
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const config = yield* RuntimeConfig
      const instance = yield* Instance
      const projects = yield* Projects
      const tasks = yield* Tasks
      const toolServer = yield* ToolServer

      /** This device's place as the store has it, with where its repository is: made by an earlier launch, or none yet. */
      const kept = Effect.map(
        sql<{ id: string; name: string; path: string | null }>`
          SELECT p.id, p.name, (SELECT l.path FROM repository_locations l WHERE l.project_id = p.id AND l.device_id = ${instance.deviceId}
            ORDER BY l.created_at LIMIT 1) AS path
          FROM projects p WHERE p.kind = 'computer' AND p.device_id = ${instance.deviceId}`,
        ([row]) => row,
      )

      /**
       * Made once, where the computer is the person's own: its repository, unless it is there, and the place through
       * Projects.open, which finds it where an earlier launch made it. A folder the person took away is made again where it
       * was, and a computer they renamed renames it. What fails is said in the log and starts nothing less: the workspace has no
       * place for chats until a launch makes it. Nor does it hold the start for long: what it waits on past a few seconds,
       * as git asking a remote waits for the window, which opens only once the runtime has started, leaves it for the next.
       */
      const make = (name: string) =>
        Effect.gen(function* () {
          const before = yield* kept
          const folder = before?.path ?? folderOf(database)
          if (!existsSync(join(folder, '.git'))) yield* makeRepository(dirname(folder), basename(folder))
          if (before !== undefined) {
            if (before.name !== name) yield* projects.rename(before.id, name)
            return before.id
          }
          const opened = yield* projects.open({
            envelope: yield* envelope('project.open', { place: 'computer' }, undefined, instance.systemId),
            path: folder,
            name,
            place: 'computer',
          })
          return opened.projectId
        }).pipe(
          Effect.timeout(MAKING),
          Effect.catchCause((cause) =>
            Effect.as(Effect.logWarning('Could not make the place for chats with no project', cause), undefined),
          ),
        )

      const place = config.ownComputer === undefined ? (yield* kept)?.id : yield* make(config.ownComputer.name)

      // A chat with no project is given only Althar's tools about no project: a page, a picture, the computer. Listed or not,
      // the rest are refused it, whatever is added later.
      if (place !== undefined)
        yield* toolServer.guard(['coordinator', 'lead', 'reviewer'], (tool, access) =>
          Effect.succeed(
            access.projectId !== place || tool.inChat === true
              ? null
              : `This is a chat with no project: ${tool.name} isn't one of its tools.`,
          ),
        )

      /** Each open chat in this device's place quiet since before `before` and at rest: the candidates, each read again as it goes. */
      const quiet = (before: string) =>
        sql<{ id: string }>`
          SELECT k.id FROM tasks k JOIN projects p ON p.id = k.project_id AND p.kind = 'computer' AND p.device_id = ${instance.deviceId}
          WHERE k.shelf = 'scratch' AND k.state IN ('open', 'draft') AND ${sql.unsafe(quietChat('k'))}
            AND coalesce((SELECT max(i.created_at) FROM thread_items i JOIN threads t ON t.id = i.thread_id WHERE t.task_id = k.id),
              k.created_at) < ${before}`

      // Every hour, a chat quiet a week is put away, one at a time, each read again where it is settled: one that fails stays for the next.
      const archive = Effect.gen(function* () {
        const before = new Date((yield* Clock.currentTimeMillis) - Duration.toMillis(QUIET)).toISOString()
        for (const chat of yield* quiet(before))
          yield* Effect.gen(function* () {
            const said = yield* envelope('task.mark_done', { taskId: chat.id }, undefined, instance.systemId)
            yield* tasks.putAway({ envelope: said, taskId: chat.id, quietSince: before })
          }).pipe(contained('ComputerChats.archive', () => undefined))
      })
      yield* (yield* Background).every('ComputerChats.archive', EVERY, archive.pipe(contained('ComputerChats.archive', () => undefined)), {
        first: Duration.minutes(5),
      })
    }),
  )
