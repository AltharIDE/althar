import { createHash } from 'node:crypto'
import type { CommandEnvelope, ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { Clock, Context, Duration, Effect, Layer, Option } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { Background } from '../../kit/background/background'
import { envelope } from '../../store/records/envelope'
import { type CallClosed, FollowUps } from '../../store/records/followUps'
import { Instance } from '../../store/instance/instance'
import { Permissions } from '../../policy/permissions/permissions'
import { answeredOnce, answerEnvelope, earlierWords, type QuestionPayload } from '../../policy/permissions/questions'
import { fact } from '../../store/records/records'
import { Runs } from '../runs/runs'
import { waitsForAgent } from '../../sessions/input/waiting'
import { Sessions } from '../../sessions/sessions'

/*
 * What Althar tells a thread of the work around it (docs/decisions/097,
 * "Situations"), apart from the lead's own: a task a lead started that ended
 * without reaching it, and a call set aside while the person is away.
 *
 * A child that ends. A task a lead started (it has a parent) that is settled
 * without a change, failed, or stopped by the person doesn't reach its parent
 * by itself. Once, Althar gives the parent's lead the news, which starts it if
 * it stopped, as message_lead does. The parent's chat has no line for it: its
 * one line about the child is where the lead started it. Kept in the record
 * (`task.parent_told`) so neither a later look nor a relaunch says it again.
 *
 * A call that waits while the person is away. A permission that reached a
 * paired device (Permissions.reached) and has waited past `AWAY_AFTER` since
 * doesn't hold its lead's turn: the lead is refused the call with a word
 * saying the person is away, goes on with what doesn't need it, and is told
 * when the person answers. Allowed, the call goes through once it is made
 * again.
 */

type Store = SqlClient.SqlClient | Instance | Sessions | Ledger | SecureRandom.SecureRandom | Permissions | FollowUps | Runs

/** How long a request waits after it reached the person's device before its lead is let go on without it. */
export const AWAY_AFTER = Duration.minutes(3)

/** How often Althar looks at both. */
const LOOK_EVERY = Duration.seconds(15)

/** How a child ended, as its parent's line and news say it. */
export type Ended = 'unchanged' | 'failed' | 'stopped'

/** What the child's report said, in a line: its first sentence, cut short. */
export const reportLine = (summary: string | undefined): string | undefined => {
  const first = summary
    ?.replace(/\s+/g, ' ')
    .trim()
    .split(/(?<=[.!?])\s/)[0]
  if (first === undefined || first === '') return undefined
  return first.length > 160 ? `${first.slice(0, 157).trimEnd()}…` : first
}

/** The command of something Althar tells a lead once, by what it is and whom it is of: told again, it is the same message. */
export const onceOf = (what: string, ...of: ReadonlyArray<string>) =>
  `cmd_${createHash('sha256')
    .update([what, ...of].join('\u0000'))
    .digest('hex')
    .slice(0, 32)}`

/** What the parent's lead is told: the child, how it ended, its report. */
export const endedNews = (child: { readonly title: string; readonly slug: string }, how: Ended, why?: string): string => {
  const ended = how === 'stopped' ? 'was stopped by the person' : how === 'failed' ? 'failed' : 'is settled without a change'
  return `News from Althar: ${child.title} (${child.slug}), the task you started, ${ended}.${why === undefined ? '' : ` Its report: ${why}`} read_task shows the rest. Take it into your work, and say in your report what it means for it.`
}

export class Situations extends Context.Service<
  Situations,
  {
    /** Looks at the children that ended and the calls that wait, now. */
    look(): Effect.Effect<void>
  }
>()('@althar/runtime/Situations') {
  static readonly layer: Layer.Layer<Situations, never, Store> = Layer.effect(
    Situations,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const sessions = yield* Sessions
      const permissions = yield* Permissions
      const runs = yield* Runs
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)

      interface Child {
        readonly id: string
        readonly slug: string
        readonly title: string
        readonly threadId: string
        readonly projectId: string
        readonly revision: number
        readonly how: Ended
        readonly parentId: string
        readonly parentThreadId: string
        readonly parentOpen: boolean
      }

      /** The children that ended and whose parent hasn't been told, by how. */
      const ended = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const rows = yield* sql<{
          id: string
          slug: string
          title: string
          threadId: string
          projectId: string
          revision: number
          state: string
          runState: string | null
          changes: number
          parentId: string
          parentThreadId: string
          parentState: string
          stoppedBy: string | null
        }>`
          SELECT k.id, k.slug, k.title, t.id AS thread_id, k.project_id, k.revision, k.state,
            (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run_state,
            (SELECT count(*) FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change') AS changes,
            k.parent_task_id AS parent_id, pt.id AS parent_thread_id, p.state AS parent_state,
            (SELECT actor_id FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.abandoned'
              ORDER BY e.sequence DESC LIMIT 1) AS stopped_by
          FROM tasks k
          JOIN tasks p ON p.id = k.parent_task_id
          JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
          JOIN threads pt ON pt.task_id = p.id AND pt.kind = 'task'
          WHERE k.parent_task_id IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.parent_told')`
        return rows.flatMap((row): ReadonlyArray<Child> => {
          const how: Ended | null =
            row.state === 'abandoned'
              ? row.stoppedBy === instance.personId
                ? 'stopped'
                : null
              : row.state === 'done'
                ? row.changes === 0
                  ? 'unchanged'
                  : null
                : row.runState === 'failed'
                  ? 'failed'
                  : null
          return how === null
            ? []
            : [
                {
                  id: row.id,
                  slug: row.slug,
                  title: row.title,
                  threadId: row.threadId,
                  projectId: row.projectId,
                  revision: row.revision,
                  how,
                  parentId: row.parentId,
                  parentThreadId: row.parentThreadId,
                  parentOpen: row.parentState === 'open',
                },
              ]
        })
      })

      /** What a child's last report said: its summary. */
      const reportOf = (threadId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ summary: string | null }>`
            SELECT json_extract(content, '$.summary') AS summary FROM thread_items
            WHERE thread_id = ${threadId} AND kind = 'step_result' ORDER BY sequence DESC LIMIT 1`
          return reportLine(row?.summary ?? undefined)
        })

      const tellParent = (child: Child) =>
        Effect.gen(function* () {
          const why = yield* reportOf(child.threadId)
          const lead = yield* sessions.running(child.parentThreadId)
          // News that wakes the parent's lead, as message_lead does: after its turn, starting it if it stopped. Its chat has its
          // one line about the child where it was started; the child's end isn't a second one. Told before it is kept as told, by
          // a command of the child's, so one that couldn't be is told at the next look, and never twice.
          if (child.parentOpen)
            yield* sessions.send({
              envelope: yield* envelope(
                'thread.send',
                { threadId: child.parentThreadId },
                onceOf('parent_told', child.id, child.parentId),
                instance.systemId,
              ),
              threadId: child.parentThreadId,
              body: endedNews(child, child.how, why),
              disposition: 'after_current',
              quiet: true,
            })
          yield* fact({
            projectId: child.projectId as ProjectId,
            aggregateType: 'task',
            aggregateId: child.id,
            revision: child.revision,
            type: 'task.parent_told',
            payload: { how: child.how, parent: child.parentId },
            actorId: instance.systemId,
          })
          if (child.parentOpen && Option.isNone(lead)) yield* sessions.startLast(child.parentThreadId)
        })

      /** Lets the leads of requests that reached the person's device, and waited, go on without the answer. */
      const away = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const rows = yield* sql<{ id: string; reachedAt: string | null }>`
          SELECT id, json_extract(payload, '$.reached.at') AS reached_at FROM attention_requests
          WHERE kind = 'permission' AND state = 'open' AND coalesce(json_extract(payload, '$.setAside'), 0) != 1
            AND json_extract(payload, '$.reached.at') IS NOT NULL`
        const now = yield* Clock.currentTimeMillis
        for (const row of rows) {
          const at = row.reachedAt === null ? Number.NaN : Date.parse(row.reachedAt)
          if (Number.isNaN(at) || now - at < Duration.toMillis(AWAY_AFTER)) continue
          yield* permissions.setAside(row.id)
        }
      })

      const look = Effect.gen(function* () {
        // Each on its own: one whose lead can't be told, or started, keeps none of the others waiting.
        for (const child of yield* provide(ended))
          yield* provide(tellParent(child)).pipe(
            Effect.catchCause((cause) => Effect.logWarning('Could not tell a lead how a task it started ended', cause)),
          )
        yield* provide(away)
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not look at the work around a thread', cause)))

      /**
       * Tells a lead what the person answered. Its session may have ended since: a task still open has its lead started again to
       * read it, in its place among the agents at work (Runs.answered); a stopped or settled task is left as it is, the answer
       * queued for when it goes on. After a restart, which may find it in the queue already (`toldAs`), it starts only where
       * nothing else carries it on (Runs.readOwed), and only while the answer waits: one read since, or stopped, starts none.
       */
      const tellLead = (
        said: { readonly envelope: CommandEnvelope; readonly threadId: string; readonly body: string; readonly answers?: string },
        afterRestart: boolean,
        toldAs?: string,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [on] = yield* sql<{ kind: string; state: string }>`
            SELECT t.kind, k.state FROM threads t LEFT JOIN tasks k ON k.id = t.task_id WHERE t.id = ${said.threadId}`
          const gone = on?.kind === 'task' && on.state === 'open' && Option.isNone(yield* sessions.running(said.threadId))
          if (!afterRestart && gone) return yield* runs.answered(said)
          const inputId = toldAs ?? (yield* sessions.send({ ...said, disposition: 'after_current', quiet: true })).inputId
          if (gone && (yield* waitsForAgent(inputId))) yield* runs.readOwed(said.threadId)
        })

      /**
       * The answer to a question whose agent had gone, which the launch it was given to had no time to tell, or couldn't: a
       * coordinator starts again to read it, as the person can't answer again; a task's lead has it as any call's answer. Read
       * by one started since, or stopped by the person as one started, it is owed no more.
       */
      const answerOwed = ({ threadId, attentionId }: CallClosed, afterRestart: boolean) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [question] = yield* sql<{ taskId: string | null; payload: string }>`
            SELECT task_id, payload FROM attention_requests WHERE id = ${attentionId} AND kind = 'question' AND state = 'answered'`
          if (question === undefined) return
          const payload = JSON.parse(question.payload) as QuestionPayload
          const said = {
            envelope: yield* answerEnvelope(threadId, attentionId),
            threadId,
            body: earlierWords(payload),
            answers: attentionId,
          }
          // Put in the queue before its telling was over, it waits there, or was read.
          if (question.taskId !== null) return yield* tellLead(said, afterRestart, payload.toldAs)
          const inputId =
            payload.toldAs ?? (yield* sessions.send({ ...said, disposition: 'after_current', quiet: true, wakes: true })).inputId
          // One started meanwhile, as what else waited is carried on, reads it too.
          if (Option.isNone(yield* sessions.running(threadId)) && (yield* waitsForAgent(inputId)))
            yield* sessions.startLast(threadId).pipe(Effect.catchTag('SessionRunning', () => Effect.void))
        })

      /**
       * The lead of a call it went on without is told what the person answered, as what follows from the answer (store/records/followUps.ts):
       * once, as told again it is the same message, by the call. After a restart it only waits on the thread, for what carries
       * the lead on then to read: the restart's own carrying on, or the lead's next turn.
       */
      const answered = (event: CallClosed, afterRestart: boolean) =>
        Effect.gen(function* () {
          if (event.setAside === undefined) return yield* answerOwed(event, afterRestart)
          const { title, decision } = event.setAside
          const body =
            decision === 'allow'
              ? `The person allowed what you set aside: ${title}. Make the call again; it goes through.`
              : `The person declined what you set aside: ${title}. Don't make it again; do it another way, or say in your report what it needed.`
          const once = answeredOnce(event.attentionId)
          const said = yield* envelope('thread.send', { threadId: event.threadId, body }, once, instance.systemId)
          yield* tellLead({ envelope: said, threadId: event.threadId, body }, afterRestart)
        })

      const background = yield* Background
      yield* background.every('Situations.look', LOOK_EVERY, look, { first: 'now' })
      // One that fails is said, and kept with what followed (store/records/followUps.ts).
      yield* (yield* FollowUps).after('Situations.answered', ['AttentionClosed'], (closed, { afterRestart }) =>
        provide(answered(closed, afterRestart)),
      )

      return Situations.of({ look: () => look })
    }),
  )
}
