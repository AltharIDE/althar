import type { ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { Context, Effect, Layer, Semaphore } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { Background } from '../kit/background/background'
import { envelope } from '../store/records/envelope'
import { Instance } from '../store/instance/instance'
import { Live, type LiveEvent } from '../store/instance/live'
import { changeOf, sharedPaths, type TaskChange } from '../workspace/worktrees/otherTasks'
import { fact } from '../store/records/records'
import { Sessions } from '../sessions/sessions'
import { onceOf } from '../workflow/tasks/situations'

/*
 * A heads-up for leads whose work meets (docs/architecture/04, "What a lead
 * sees of other tasks"). When a lead changes files another running task of
 * the project is changing too, by the paths in their changes, uncommitted
 * work included (workspace/worktrees/otherTasks.ts), Althar tells it once which task and which
 * files, so it can read that task's work before it builds a conflict; and
 * tells the other lead the same of it. Once for each pair of tasks, for as
 * long as the tasks last: kept in the record (`task.overlap_noticed`), so
 * neither more edits nor a relaunch say it again. The lead hears it as a quiet
 * message; neither task's chat gets a line for it, as it is about another task.
 *
 * It looks as a lead's call that may change files ends, an edit or a
 * command, while the lead is still in its turn; as a turn ends, for the
 * other lead at work; and as a lead's turn starts. Looks wait their turn,
 * one at a time, and a task that asks again while it waits is looked at
 * once: a lead making many edits in a row costs one look, not one for each.
 * A running task is an open one with its lead's session here. A lead is told
 * only while it is in a turn, at work on the task. The heads-up is a note: it
 * starts no turn of its own, nor waits for a place among the agents at work,
 * and the lead reads it with its next turn, whatever starts that. One between
 * turns isn't told until it is in one.
 */

type Store = SqlClient.SqlClient | Instance | Sessions | Ledger | SecureRandom.SecureRandom

/** The calls that may change files, by what their agent said they are: its edits, and its commands, which may write too. */
const CHANGING: ReadonlySet<string> = new Set(['edit', 'delete', 'move', 'execute'])

/** The heads-up a lead gets of another task changing the files it changes. */
export const overlapWords = (other: { readonly slug: string; readonly title: string }, files: ReadonlyArray<string>) => {
  const named = files.slice(0, 8)
  const more = files.length - named.length
  return `Heads-up: another running task, ${other.title} (${other.slug}), is changing ${files.length === 1 ? 'a file' : 'files'} you are changing too: ${named.join(', ')}${more > 0 ? ` and ${more} more` : ''}. Before you go further there, read its work with read_task_diff and read_task (read_thread for what it was asked), so yours doesn't conflict with it. You can't message its lead; where you need it to change course, say so in your report. Althar won't say it again for that task.`
}

export class Overlaps extends Context.Service<
  Overlaps,
  {
    /** Looks at whether a task's change meets another running task's, and tells both leads of a pair once. */
    look(taskId: string): Effect.Effect<void>
  }
>()('@althar/runtime/Overlaps') {
  static readonly layer: Layer.Layer<Overlaps, never, Store | Live> = Layer.effect(
    Overlaps,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const sessions = yield* Sessions
      const live = yield* Live
      const scope = yield* Effect.scope
      const background = yield* Background
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      const one = Semaphore.makeUnsafe(1)
      /** The tasks waiting for a look: one asking again meanwhile is looked at once. */
      const waiting = new Set<string>()
      /** The edits under way, by thread and call: one is looked at as it ends. */
      const editing = new Set<string>()
      const tasks = new Map<string, string | null>()

      /** Whether a task's lead was told of another already. */
      const told = (taskId: string, otherId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ one: number }>`
            SELECT 1 AS one FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ${taskId}
              AND type = 'task.overlap_noticed' AND json_extract(payload, '$.other') = ${otherId} LIMIT 1`
          return row !== undefined
        })

      /** Tells a task's lead, once, of another task changing the files it changes, and keeps that it was told. */
      const tell = (
        to: { readonly id: string; readonly projectId: string; readonly threadId: string },
        about: { readonly id: string; readonly slug: string; readonly title: string; readonly threadId: string },
        files: ReadonlyArray<string>,
      ) =>
        Effect.gen(function* () {
          if (files.length === 0 || (yield* told(to.id, about.id))) return
          // Still in its turn as it is told: reading the changes takes a while, and a turn may have ended meanwhile.
          if (!(yield* sessions.onTasks).some((session) => session.taskId === to.id && !session.reviewer && session.turnRunning)) return
          // Only the lead hears of it, quietly: a task's chat shows what is about that task, and another task's files aren't.
          // A heads-up needs nothing done now: it starts no turn after this one, and waits for no agent's place, but is read
          // with the lead's next turn. Told before it is kept as told, by a command of the pair's, so one that couldn't be is told
          // at a later look, and never twice.
          yield* sessions.send({
            envelope: yield* envelope('thread.send', { threadId: to.threadId }, onceOf('overlap', to.id, about.id), instance.systemId),
            threadId: to.threadId,
            body: overlapWords(about, files),
            quiet: true,
            note: true,
          })
          const sql = yield* SqlClient.SqlClient
          const [task] = yield* sql<{ revision: number }>`SELECT revision FROM tasks WHERE id = ${to.id}`
          yield* fact({
            projectId: to.projectId as ProjectId,
            aggregateType: 'task',
            aggregateId: to.id,
            revision: task?.revision ?? 1,
            type: 'task.overlap_noticed',
            payload: { other: about.id, files },
            actorId: instance.systemId,
          })
        })

      const look = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const leads = (yield* sessions.onTasks).filter((session) => !session.reviewer)
          const running = new Set(leads.map((session) => session.taskId))
          // Told only while in a turn, at work on its task: one between turns would be woken for nothing it is doing.
          const atWork = new Set(leads.flatMap((session) => (session.turnRunning ? [session.taskId] : [])))
          if (!running.has(taskId)) return
          const open = yield* sql<{ id: string; slug: string; title: string; projectId: string; threadId: string }>`
            SELECT k.id, k.slug, k.title, k.project_id, t.id AS thread_id FROM tasks k
            JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            WHERE k.state = 'open' AND k.project_id = (SELECT project_id FROM tasks WHERE id = ${taskId})
            ORDER BY k.created_at, k.rowid`
          const task = open.find((one) => one.id === taskId)
          if (task === undefined) return
          // Only pairs with a lead at work not told yet: nothing is read for the rest.
          const others: Array<{ readonly task: (typeof open)[number]; readonly toMe: boolean; readonly toThem: boolean }> = []
          for (const other of open) {
            if (other.id === taskId || !running.has(other.id)) continue
            const toMe = atWork.has(taskId) && !(yield* told(taskId, other.id))
            const toThem = atWork.has(other.id) && !(yield* told(other.id, taskId))
            if (toMe || toThem) others.push({ task: other, toMe, toThem })
          }
          if (others.length === 0) return
          const mine = yield* changeOf(taskId)
          if (mine.repositories.every((repository) => repository.files.length === 0)) return
          for (const other of others) {
            const theirs: TaskChange | null = yield* changeOf(other.task.id).pipe(Effect.orElseSucceed(() => null))
            if (theirs === null) continue
            const shared = sharedPaths(mine, theirs)
            if (shared.length === 0) continue
            if (other.toMe) yield* tell(task, other.task, shared)
            if (other.toThem) yield* tell(other.task, task, sharedPaths(theirs, mine))
          }
        })

      const looked = (taskId: string) =>
        provide(look(taskId)).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not look at whether a lead’s change meets another task’s', cause)),
        )

      /** Looks at a task once its turn comes; asked again while it waits, still once. By name: what heard it waits for it. */
      const ask = (taskId: string) =>
        Effect.gen(function* () {
          if (waiting.has(taskId)) return
          waiting.add(taskId)
          yield* background.fork(
            'Overlaps.look',
            one.withPermits(1)(
              Effect.suspend(() => {
                waiting.delete(taskId)
                return looked(taskId)
              }),
            ),
            scope,
          )
        })

      const taskOf = (threadId: string) =>
        Effect.gen(function* () {
          if (tasks.has(threadId)) return tasks.get(threadId) ?? null
          const sql = yield* SqlClient.SqlClient
          const [thread] = yield* sql<{ taskId: string }>`SELECT task_id FROM threads WHERE id = ${threadId} AND kind = 'task'`
          tasks.set(threadId, thread?.taskId ?? null)
          return thread?.taskId ?? null
        })

      /**
       * Whether an event is a time to look: a call that may have changed files ended, an edit or a command (one that failed may
       * have written something first), while its lead is still in its turn; a turn ended, for the other lead at work; or a turn
       * started, for a lead that was between turns when its overlap was first seen.
       */
      const ends = (event: LiveEvent) => {
        if (event._tag === 'TurnEnded' || event._tag === 'TurnStarted') return true
        if (event._tag !== 'Agent') return false
        const agent = event.event
        const ended = (status: string | undefined) => status === 'completed' || status === 'failed'
        if (agent._tag === 'ToolCall' && CHANGING.has(agent.kind)) {
          if (ended(agent.status)) return true
          editing.add(`${event.threadId}\u0000${agent.toolCallId}`)
          return false
        }
        return agent._tag === 'ToolCallUpdate' && ended(agent.status) && editing.delete(`${event.threadId}\u0000${agent.toolCallId}`)
      }

      const onLive = (event: LiveEvent) =>
        Effect.gen(function* () {
          if (!ends(event) || !('threadId' in event)) return
          const taskId = yield* taskOf(event.threadId)
          if (taskId !== null) yield* ask(taskId)
        }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not look at whether a lead’s change meets another task’s', cause)))

      const events = yield* live.listen
      yield* background.run('Overlaps.heard', (loop) => provide(loop.stream(events, onLive)))

      return Overlaps.of({ look: (taskId) => one.withPermits(1)(looked(taskId)) })
    }),
  )
}
