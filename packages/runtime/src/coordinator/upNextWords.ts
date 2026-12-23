import { Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Busy, type Holder } from '../workflow/busy/busy'
import { RuntimeConfig } from '../store/instance/config'
import { automatedTasks } from '../workspace/tasks/automated'
import { enrolledName } from '../workspace/workers/workspaceWorkers'
import { Sessions } from '../sessions/sessions'

/** A list as a sentence says it: a, b and c. */
const listed = (parts: ReadonlyArray<string>) =>
  parts.length < 2 ? (parts[0] ?? '') : `${parts.slice(0, -1).join(', ')} and ${parts.at(-1) ?? ''}`

/**
 * Where a task waits in Up next for a place among the agents at work, and what holds it, as `read_task` says it to an
 * agent (DEV-323): the worker it waits for, and why that worker has no room; or how many this computer lets work at a time,
 * of the person's number, and whether memory or the CPU holds it back; with the agents at work, a task that keeps a place
 * only by what it left running named apart, with what that is; and what starts it. None where nothing of it waits, or an
 * agent of it is at work, where what else of it waits goes on beside that; nor where it can't be read, which is logged.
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
    const load = worker === undefined ? undefined : (yield* busy.workers).get(worker)
    const holders = now.holders.filter((holder) => holder.workerId === worker)
    const automated = yield* automatedTasks
    // An automation's run waits for the others' at work, which take one place at a time, wherever they are.
    const automations = automated.has(task.id)
      ? now.holders.filter((holder) => holder.taskId !== task.id && automated.has(holder.taskId))
      : []
    const sql = yield* SqlClient.SqlClient
    const ids = [...new Set([...now.holders.map((holder) => holder.taskId), ...(load?.holds == null ? [] : [load.holds])])]
    const slugs = ids.length === 0 ? [] : yield* sql<{ id: string; slug: string }>`SELECT id, slug FROM tasks WHERE id IN ${sql.in(ids)}`
    const named = new Map(slugs.map((row) => [row.id, row.slug]))
    const nameOf = (taskId: string) => named.get(taskId) ?? taskId
    const sessions = yield* Sessions
    /** Who holds the places: each agent at work, then each task that keeps one only by what it left running, with what. */
    const whoOf = (some: ReadonlyArray<Holder>) =>
      Effect.forEach([...some.filter((holder) => !holder.kept), ...some.filter((holder) => holder.kept)], (holder) =>
        Effect.gen(function* () {
          if (!holder.kept) {
            const role = holder.helper !== undefined ? 'helper' : holder.review === true ? 'reviewer' : 'lead'
            return `${nameOf(holder.taskId)}'s ${role} is ${holder.reason === 'turn' ? 'in a turn' : 'starting'}`
          }
          const live = holder.threadId === null ? Option.none() : yield* sessions.running(holder.threadId)
          const left = Option.isSome(live)
            ? live.value.background.flatMap((one) => (one.ended === null ? [one.name ?? one.label ?? one.command] : []))
            : []
          return `${nameOf(holder.taskId)} keeps a place only by what it left running${left.length === 0 ? '' : ` (${left.join(', ')})`}`
        }),
      )
    const who = listed(yield* whoOf(holders))
    if (worker !== undefined) {
      const name = enrolledName((yield* RuntimeConfig).workers, worker)
      if (load?.updating === true) return `${place}, waiting for ${name}, which is updating. It starts there once ${name} is back.`
      const there = load?.running.length ?? 0
      if (load !== undefined && !load.sideBySide && there === 0 && load.holds !== undefined && load.holds !== task.id)
        return `${place}, waiting for ${name}, an older release that runs one task at a time: ${
          load.holds === null
            ? "it says it is busy, though with none of this workspace's tasks"
            : `it still holds ${nameOf(load.holds)}'s folder, until that task's run ends`
        }. It starts there once ${name} lets it go.`
      const atOnce = load?.atOnce.count ?? 1
      return `${place}, waiting for ${name}: ${there} of the ${atOnce} it runs at once ${there === 1 ? 'is' : 'are'} at work there${who === '' ? '' : `: ${who}`}. It starts there once ${name} has room.`
    }
    if (now.offline) return `${place}, waiting for this computer to be back online.`
    const held = (yield* busy.held).get(task.id)
    if (held === undefined && automations.length > 0)
      return `${place}, waiting for another automation's run, as automations' runs work one at a time: ${listed(yield* whoOf(automations))}. It starts by itself once that is done.`
    const time =
      now.atOnce < now.configured
        ? `this computer lets ${now.atOnce} of the person's ${now.configured} at a time for now`
        : `this computer runs ${now.atOnce} at a time`
    const at = `${time}.${who === '' ? '' : ` ${who}.`}`
    return held !== undefined
      ? `${place}, held back until ${held === 'memory' ? 'memory' : 'the CPU'} frees up: ${at} It starts as that frees up; start_anyway starts it now.`
      : `${place}, waiting for a free agent: ${at} It starts by itself as one of them is done.`
  }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not read what a task waits for in Up next', cause), '')))
