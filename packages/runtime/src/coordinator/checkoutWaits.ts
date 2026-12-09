import { CheckoutAsk, type CheckoutMidway } from '@althar/contracts'
import { Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { checkoutWaitOf } from '../workflow/runs/runRecords'
import { listed } from '../workspace/worktrees/checkouts'

/*
 * What a Local task waits for before it starts (ADR-091), as read_task says
 * it: the person's answer about their checkout, as its card asks it, or the
 * checkout itself: taken by another task, waiting for the person's commit or
 * for the step of git's they are in the middle of, or for files git doesn't
 * track there that it won't switch over. A task that waits says nothing on
 * its own, so the coordinator, seeing none of it, started another for the
 * same work, which waited on the same card (DEV-322).
 */

/** How many of a checkout's changed files are named, before the rest are counted. */
const NAMED = 5

/** A step of git's, as it is said: `git am` by its name, and one a newer workspace names that this one doesn't know, plainly. */
const stepOf = (midway: CheckoutMidway) => (midway === 'unknown' ? "step of git's" : midway === 'am' ? 'git am' : midway)

/** What the task waits for before it starts, in a few sentences; empty where it waits for nothing of its checkout. */
export const checkoutWaitWords = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [call] = yield* sql<{ payload: string }>`
      SELECT payload FROM attention_requests WHERE task_id = ${taskId} AND kind = 'checkout' AND state = 'open'
      ORDER BY created_at DESC LIMIT 1`
    const asked = call === undefined ? Option.none() : Schema.decodeUnknownOption(Schema.fromJsonString(CheckoutAsk))(call.payload)
    if (Option.isSome(asked)) return askedWords(asked.value)
    const [held] = yield* sql<{ output: string | null }>`
      SELECT a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
      JOIN runs r ON r.id = e.run_id
      WHERE r.task_id = ${taskId} AND r.state = 'running' AND a.state = 'held' AND a.hold_reason = 'checkout' LIMIT 1`
    const waits = held === undefined ? null : checkoutWaitOf(held.output)
    if (waits?.why === 'taken')
      return `It hasn't started: it works Local, and waits for ${waits.by.title}, which works in the person's checkout now. It starts by itself once that is settled.`
    if (waits?.why !== 'changes') return ''
    if (waits.overwrites !== undefined && waits.overwrites.length > 0) {
      const one = waits.overwrites.length === 1
      return `It hasn't started: git won't switch ${waits.repository}'s checkout to the task's branch over ${listed(waits.overwrites)}, which git doesn't track there and the branch has. It starts by itself once ${one ? 'it is' : 'they are'} moved or removed.`
    }
    if (waits.midway !== undefined)
      return `It hasn't started: it waits, as the person chose, until the ${stepOf(waits.midway)} in ${waits.repository}'s checkout is finished. It starts by itself then.`
    return `It hasn't started: it waits, as the person chose, until the changes in ${waits.repository}'s checkout are committed. It starts by itself then.`
  })

/** What its card asks the person, and that it waits for their answer. */
const askedWords = (ask: CheckoutAsk) => {
  const answer = "It starts once they answer: don't start another task for the same work."
  if (ask.holdup === 'branch')
    return `It hasn't started: ${ask.repository}'s checkout is on ${ask.branch ?? 'a commit'}, a branch of the person's, and its card asks them whether to switch it to the task's branch, start from theirs, or start in a worktree. ${answer}`
  const on = ask.branch === null ? '' : ` on ${ask.branch}`
  const named = `${ask.files.slice(0, NAMED).join(', ')}${ask.files.length > NAMED ? ', …' : ''}`
  const files = `${ask.files.length === 1 ? '1 file' : `${ask.files.length} files`} git tracks`
  // In the middle of a step of git's, the card asks whether to wait until it's finished, whatever else changed.
  const midway = ask.midway ?? (ask.files.length === 0 ? 'unknown' : undefined)
  const what =
    midway !== undefined
      ? `is in the middle of a ${stepOf(midway)}${on}${ask.files.length === 0 ? '' : `, with ${files} changed (${named})`}`
      : `has uncommitted changes${on} (${files}: ${named})`
  const until = midway !== undefined ? 'it is finished' : 'they are committed'
  return `It hasn't started: ${ask.repository}'s checkout ${what}, and its card asks the person whether to wait until ${until}, or start in a worktree. ${answer}`
}
