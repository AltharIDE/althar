import {
  type AttentionEvent,
  type NudgeCopy,
  type NudgeKind,
  nudgeCopyWire,
  nudgeWords,
  plainTitle,
  type ReadyTask,
  readyKindOf,
  type ReviewBrief,
  waitingCount,
  waitingOn,
} from '@althar/contracts'
import { Ledger } from '@althar/persistence-sqlite'
import { Cause, Context, Duration, Effect, Layer, Option, PubSub, Ref, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { Background } from '../../kit/background/background'
import { field, text } from '../../connections/codeHosts/changeSnapshot'
import { Agents } from '../../store/instance/config'
import { Queries } from '../queries/queries'
import { stuckOf } from '../queries/calls'
import { Sessions } from '../../sessions/sessions'
import { programOf } from '../../policy/rules/shellCommands'

/*
 * What reaches the person outside the window, for work that doesn't need
 * you: a nudge each time something comes to need them,
 * a call or a task ready to accept, each said by its
 * kind so the app can keep to what the person wants told; and how many such
 * things wait, for the app's badge. Never for progress. What waits, and how
 * many things that is, is `waitingOn`'s (in contracts), the rule the board's
 * Needs you, the workspace, the edge and the tabs count by, over the cards the
 * card watcher keeps (Queries' `waiting`): so the badge, the menu bar and a
 * notification never say ready what the board shows under way, in its merge
 * queue or its checks running, and never leave out what is back in Needs
 * you. A ready task is said in its card's word (`readyWordOf`). With them,
 * whether any work runs, so the app can keep the Mac awake while it does.
 * Read again whenever a change that can bear on it is recorded, a card
 * coming out different among them; what already waited when Althar started
 * isn't nudged again.
 */

/** How long changes are gathered, so a burst is read once. */
const GATHER = Duration.millis(250)

export type NudgeEvent = AttentionEvent

const clip = (asked: string) => (asked.length > 140 ? `${asked.slice(0, 139)}…` : asked)
const oneLine = (said: string) => said.replace(/\s+/g, ' ').trim()

/**
 * A call, in the sentence a nudge says it: which step stopped, or what the
 * agent asks to do. A notification can show on a locked screen, so a command
 * is named only by what it runs (`vercel deploy`); its arguments, which may
 * hold a secret, stay in the window.
 */
export const callCopy = (
  call: { readonly kind: string; readonly payload: unknown },
  agents: ReadonlyArray<{ readonly definition: { readonly id: string; readonly name: string } }>,
): NudgeCopy => {
  if (call.kind === 'stuck') {
    const stuck = stuckOf(call.payload)
    if (stuck.why === 'usage_limit' && stuck.agentId !== null) {
      const agent = agents.find((entry) => entry.definition.id === stuck.agentId)?.definition.name ?? stuck.agentId
      return { key: 'usage', agent, step: stuck.step }
    }
    // The lead asks, and waits for the answer: the question is what the person sees first.
    if (stuck.why === 'waiting_on_person') return { key: 'waiting', asked: clip(oneLine(stuck.detail ?? '')) }
    return { key: 'stuck', step: stuck.step }
  }
  if (call.kind === 'question') {
    const fields = field(call.payload, 'fields')
    const asks: ReadonlyArray<unknown> = Array.isArray(fields) ? fields : []
    const asked = clip(oneLine(text(asks[0], 'question') || text(call.payload, 'message')))
    return { key: 'question', asked, more: Math.max(0, asks.length - 1) }
  }
  // One that contradicts itself has no program to name: what it was said to be stays on its card.
  const program =
    text(call.payload, 'kind') === 'execute' && text(call.payload, 'said') === '' ? programOf(text(call.payload, 'command')) : undefined
  if (program !== undefined) return { key: 'command', program }
  return { key: 'reason', reason: text(call.payload, 'reason') }
}

/** A call, in the words a nudge says it. */
export const callWords = (
  call: { readonly kind: string; readonly payload: unknown },
  agents: ReadonlyArray<{ readonly definition: { readonly id: string; readonly name: string } }>,
): string => nudgeWords(callCopy(call, agents))

/** A task ready to accept, in the words a nudge says it: what its lead last said it did. */
export const readyWords = (summary: string): string => nudgeWords({ key: 'ready', said: summary.trim().split('\n', 1).join('').trim() })

/** What a lead left for the person on a tracker, in the words a nudge says it: issues to file, else changes to its issue. */
export const issuesWords = (issues: { readonly drafts: number; readonly changes: number } | undefined): string =>
  nudgeWords({ key: 'issues', drafts: issues?.drafts ?? 0, changes: issues?.changes ?? 0 })

/**
 * A ready task, in the sentence its nudge says it: its card's word (`readyKindOf`), so a notification never says ready
 * what its card says isn't; where that is plainly ready, or finished, what its lead last said it did; a review drafted, whose.
 */
export const readyCopy = (
  task: ReadyTask & { readonly summary: string | null; readonly reviewing?: ReviewBrief | null | undefined },
): NudgeCopy => {
  const word = readyKindOf(task)
  if (word.key === 'drafted' && task.reviewing != null)
    return { key: 'drafted', number: task.reviewing.number, author: task.reviewing.author }
  if (word.key === 'ready' || word.key === 'finished')
    return { key: 'ready', said: (task.summary ?? '').trim().split('\n', 1).join('').trim() }
  return { key: 'word', word }
}

/** A ready task, in the words its nudge says it. */
export const readyBody = (
  task: ReadyTask & { readonly summary: string | null; readonly reviewing?: ReviewBrief | null | undefined },
): string => nudgeWords(readyCopy(task))

export class Nudges extends Context.Service<
  Nudges,
  {
    /** How many things wait on the person now and whether work runs, then each nudge and each change of either, as they come. */
    readonly events: Stream.Stream<NudgeEvent>
  }
>()('@althar/runtime/Nudges') {
  static readonly layer: Layer.Layer<Nudges, never, SqlClient.SqlClient | Ledger | Sessions | Agents | Queries> = Layer.effect(
    Nudges,
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const ledger = yield* Ledger
      const sessions = yield* Sessions
      const agents = yield* Agents
      const queries = yield* Queries
      const published = yield* PubSub.unbounded<NudgeEvent>()
      const waiting = yield* Ref.make(0)
      const working = yield* Ref.make(false)

      /**
       * Everything that needs the person now, by a key that stays the same
       * while it does, and how many things that is, as the board's Needs you
       * counts them (`waitingOn`): read from the cards the card watcher
       * keeps, none worked out here. Each call is said as it comes, though a
       * task that waits on several is one thing; a task whose lead stopped
       * is held Up next and not counted: the person stopped it, or saw
       * it stop where they were.
       */
      const needs = Effect.gen(function* () {
        const found = new Map<string, Extract<NudgeEvent, { _tag: 'Nudge' }>>()
        const { tasks, calls } = yield* queries.waiting
        const on = waitingOn(tasks, calls)
        // Each says its body in the workspace's words, and which sentence that is, so the app says it in its own (`NudgeCopy`).
        const nudge = (key: string, kind: NudgeKind, title: string, copy: NudgeCopy, threadId: string) =>
          found.set(key, { _tag: 'Nudge', kind, key, title, body: nudgeWords(copy), threadId, copy: nudgeCopyWire(copy) })
        for (const call of calls)
          nudge(
            `call:${call.id}`,
            call.kind === 'stuck' ? 'stopped' : 'call',
            plainTitle(call.title),
            callCopy({ kind: call.kind, payload: call.payload }, agents.list),
            call.threadId,
          )
        // Issues a lead drafted, or changes it proposed to its issue, for the person: one nudge for a task, whatever the number.
        for (const task of on.issues)
          nudge(
            `issues:${task.threadId}`,
            'call',
            task.title,
            { key: 'issues', drafts: task.issues?.drafts ?? 0, changes: task.issues?.changes ?? 0 },
            task.threadId,
          )
        // A plan that waits for a task that was abandoned: the person's to start anyway, reopen it, or stop waiting.
        for (const task of on.abandoned) {
          const gone = task.waitsFor?.find((one) => one.stands === 'abandoned')
          nudge(`abandoned:${task.taskId}`, 'call', task.title, { key: 'abandoned', title: gone?.title }, task.threadId)
        }
        for (const task of on.ready) nudge(`ready:${task.taskId}`, 'ready', task.title, readyCopy(task), task.threadId)
        return { found, count: waitingCount(on) }
      })

      /**
       * Whether any work runs, as the workspace counts it: an agent on a task's
       * step, or on its way to one, a step held until a usage limit resets,
       * which starts again by itself, or a plan counting down to its start;
       * or an agent mid-turn on any thread, as when the person talks to a
       * lead after its run, or to a coordinator, and while it waits on them
       * for a permission. A task stopped, or stuck on the person, runs no more.
       */
      const runs = Effect.gen(function* () {
        const [waiting] = yield* sql<{ id: string }>`
          SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            JOIN runs r ON r.id = e.run_id JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = k.project_id AND p.archived_at IS NULL
          WHERE r.state IN ('admitted', 'running') AND k.state NOT IN ('done', 'abandoned')
            AND (a.state IN ('admitted', 'held') OR (a.state = 'running' AND EXISTS (SELECT 1 FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
              WHERE h.task_id = k.id AND s.state IN ('starting', 'active', 'waiting_approval', 'cancelling'))))
          UNION ALL
          SELECT t.id FROM task_plans t JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = k.project_id AND p.archived_at IS NULL
          WHERE t.state = 'proposed' AND t.starts_at IS NOT NULL AND k.state NOT IN ('done', 'abandoned')
          UNION ALL
          SELECT id FROM provider_sessions WHERE state = 'starting'
          LIMIT 1`
        if (waiting !== undefined) return true
        const threads = yield* sql<{ threadId: string }>`
          SELECT DISTINCT thread_id FROM provider_sessions WHERE state IN ('active', 'waiting_approval', 'cancelling')`
        for (const { threadId } of threads)
          if (Option.exists(yield* sessions.running(threadId), (session) => session.turnRunning)) return true
        return false
      })

      const latest = Effect.map(sql<{ cursor: number }>`SELECT coalesce(max(cursor), 0) AS cursor FROM change_log`, (rows) =>
        Math.max(0, ...rows.map((row) => row.cursor)),
      )

      /**
       * Whether a change after `cursor` bears on what needs the person: a call,
       * a task's card coming out different (its checks, say), the task, its
       * plan or run, a step, a session starting, a turn ending, a review or an
       * issue drafted, posted, filed or dropped. A thread's items, most of what
       * is recorded, never do.
       */
      const movedSince = (cursor: number) =>
        Effect.map(
          sql<{ moved: number }>`
            SELECT EXISTS (SELECT 1 FROM change_log WHERE cursor > ${cursor} AND aggregate_type IN ('attention_request', 'card', 'project', 'task',
              'task_plan', 'run', 'node_attempt', 'provider_session', 'turn_delivery', 'review_draft', 'issue_draft')) AS moved`,
          (rows) => rows.some((row) => row.moved === 1),
        )

      // What needs the person is read again whenever a change that bears on it is recorded, and what is new is said once.
      yield* (yield* Background).run('Nudges.read', (loop) =>
        Effect.gen(function* () {
          const grown = yield* ledger.listen
          // Its first read comes before it listens: what grows the record meanwhile is its work already.
          yield* loop.claim(grown)
          let seen: ReadonlyMap<string, unknown> | undefined
          // Where the record stood as it was last read: none before the first read, or after one that couldn't be.
          let cursor: number | undefined
          const read = Effect.gen(function* () {
            const from = yield* latest
            const { found: now, count } = yield* needs
            if (seen !== undefined) for (const [key, nudge] of now) if (!seen.has(key)) yield* PubSub.publish(published, nudge)
            if ((yield* Ref.getAndSet(waiting, count)) !== count || seen === undefined)
              yield* PubSub.publish(published, { _tag: 'Waiting', count })
            const busy = yield* runs
            if ((yield* Ref.getAndSet(working, busy)) !== busy || seen === undefined)
              yield* PubSub.publish(published, { _tag: 'Working', working: busy })
            seen = now
            cursor = from
          })
          // Changes are gathered for a moment, so a burst is read once, and read only where one bears on it; after a read
          // that failed, the next change is read at once. From the change that woke it, its round.
          const round = Effect.gen(function* () {
            if (cursor !== undefined) {
              yield* loop.sleep(GATHER)
              if (!(yield* movedSince(cursor))) return
            }
            yield* read
          })
          // Read at once, then as the record grows.
          let first = true
          yield* Effect.forever(
            Effect.gen(function* () {
              if (!first) yield* loop.listen(grown)
              first = false
              yield* loop.round(round).pipe(
                // Stopping isn't a failure to read: an interrupt ends it, rather than leaving a warning in the log on every quit.
                Effect.catchCause((cause) =>
                  Cause.hasInterruptsOnly(cause)
                    ? Effect.interrupt
                    : Effect.andThen(
                        Effect.logWarning('Could not read what needs the person', cause),
                        Effect.sync(() => void (cursor = undefined)),
                      ),
                ),
              )
            }),
          )
        }),
      )

      return Nudges.of({
        events: Stream.unwrap(
          Effect.gen(function* () {
            const subscription = yield* PubSub.subscribe(published)
            const now: ReadonlyArray<NudgeEvent> = [
              { _tag: 'Waiting', count: yield* Ref.get(waiting) },
              { _tag: 'Working', working: yield* Ref.get(working) },
            ]
            // The count and whether work runs are said to each only where they changed from what it was told last: told where
            // things stand as it starts, it would hear it again from a first read, or from one made as it started.
            const told = new Map<'Waiting' | 'Working', number | boolean>()
            return Stream.concat(Stream.fromIterable(now), Stream.fromSubscription(subscription)).pipe(
              Stream.filter((event) => {
                if (event._tag !== 'Waiting' && event._tag !== 'Working') return true
                const value = event._tag === 'Waiting' ? event.count : event.working
                if (told.get(event._tag) === value) return false
                told.set(event._tag, value)
                return true
              }),
            )
          }),
        ),
      })
    }),
  )
}
