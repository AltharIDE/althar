import { Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Busy } from '../workflow/busy/busy'
import { RuntimeConfig } from '../store/instance/config'
import { enrolledName } from '../workspace/workers/homeWorkers'
import { Sessions } from '../sessions/sessions'

/**
 * Where a task waits in Up next for a place among the agents at work, and what holds it, as `read_task` says it to an
 * agent (DEV-323): the worker it waits for and the tasks at work there, or this computer's places, how many are taken and
 * by whom, a task kept only by what it left running with what that is, and whether memory or the CPU holds it back; with
 * what starts it. None where nothing of it waits, or an agent of it is at work, where what else of it waits goes on
 * beside that; nor where it can't be read, which is logged.
 */
export const upNextWords = (task: { readonly id: string; readonly projectId: string }) =>
  Effect.gen(function* () {
    const busy = yield* Busy
    if (!(yield* busy.order).some((one) => one.taskId === task.id)) return ''
    const now = yield* busy.now
    if (now.holders.some((holder) => holder.taskId === task.id && !holder.kept)) return ''
    const nth = (yield* busy.line(task.projectId)).order.indexOf(task.id)
    const place = nth < 0 ? 'It waits in Up next' : `It is ${nth === 0 ? 'first' : `number ${nth + 1}`} in Up next`
    const worker = (yield* busy.waitsForWorker).get(task.id)
    const held = (yield* busy.held).get(task.id)
    const holders = now.holders.filter((holder) => holder.workerId === worker)
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    const ids = [...new Set(holders.map((holder) => holder.taskId))]
    const slugs = ids.length === 0 ? [] : yield* sql<{ id: string; slug: string }>`SELECT id, slug FROM tasks WHERE id IN ${sql.in(ids)}`
    const named = new Map(slugs.map((row) => [row.id, row.slug]))
    const who = yield* Effect.forEach(holders, (holder) =>
      Effect.gen(function* () {
        const name = named.get(holder.taskId) ?? holder.taskId
        if (!holder.kept) {
          const role = holder.helper !== undefined ? 'a helper' : holder.review === true ? 'its reviewer' : 'its lead'
          return `${name} (${role}, ${holder.reason === 'turn' ? 'in a turn' : 'starting'})`
        }
        const live = holder.threadId === null ? Option.none() : yield* sessions.running(holder.threadId)
        const left = Option.isSome(live)
          ? live.value.background.flatMap((one) => (one.ended === null ? [one.name ?? one.label ?? one.command] : []))
          : []
        return `${name} (only by what it left running${left.length === 0 ? '' : `: ${left.join(', ')}`})`
      }),
    )
    if (worker !== undefined) {
      const load = (yield* busy.workers).get(worker)
      const name = enrolledName((yield* RuntimeConfig).workers, worker)
      return `${place}, waiting for ${name}: ${load?.running.length ?? ids.length} of the ${load?.atOnce.count ?? 1} it runs at once are at work there${who.length === 0 ? '' : `, taken by ${who.join('; ')}`}. It starts there once ${name} has room.`
    }
    if (now.offline) return `${place}, waiting for this computer to be back online.`
    const runs =
      now.atOnce < now.configured
        ? `this computer lets ${now.atOnce} work at once for now, of the person's ${now.configured}`
        : `this computer runs ${now.atOnce} at once`
    const places = `${runs}, and ${now.busy} ${now.busy === 1 ? 'place is' : 'places are'} taken${who.length === 0 ? '' : `: by ${who.join('; ')}`}`
    return held !== undefined
      ? `${place}, held back until ${held === 'memory' ? 'memory' : 'the CPU'} frees up: ${places}. It starts as that frees up; start_anyway starts it now.`
      : `${place}, waiting for a free agent: ${places}. It starts by itself as one of them is done.`
  }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not read what a task waits for in Up next', cause), '')))
