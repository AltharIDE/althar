import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { type KeptStep, saidOf, walkSteps } from './errandOutcome'
import { UNWATCHED_REASON } from '../../connections/errands/errandNotes'
import { errandWaitKinds } from '../../connections/errands/errandWaits'
import { onceAnHour } from '../../connections/errands/errandWake'
import type { Errands } from '../../connections/errands/errands'

/**
 * A held errand settles by itself, with a line, rather than stay on hold for nothing: done, where each step left was done
 * already (the tag is on its commit, the release published, the pull request merged), or going on held with the next, those
 * done said once; closed, where the next step can't go on (its run failed, its pull request closed); closed too, where it was
 * held for a wait Althar couldn't watch, on the step that has that wait, and every wait of that step has come since (the pull
 * request opened, the merge landed), so that step and those after it are the person's to ask for again. An errand held for
 * any other reason otherwise waits for the person. Each is read at most once an hour, and settled only where nothing moved it
 * while it was read.
 */
export const settleHeldErrands = (projectId: string, errands: typeof Errands.Service) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const held = yield* sql<{ id: string; reason: string | null; revision: number }>`
      SELECT id, reason, revision FROM errands WHERE project_id = ${projectId} AND state = 'paused' ORDER BY created_at, rowid`
    for (const errand of held) {
      if (!(yield* onceAnHour(projectId, 'errand_settle', errand.id))) continue
      yield* Effect.gen(function* () {
        const steps = yield* sql<KeptStep>`SELECT step_key, tool, target, task_id, says, request, waits FROM errand_steps
          WHERE errand_id = ${errand.id} AND state = 'waiting' ORDER BY position`
        const { done, at, next } = yield* walkSteps(projectId, errand.id, steps)
        const closing = { revision: errand.revision, done: done.map((one) => one.key), happened: done.map((one) => one.happened) }
        const step = steps[at]
        if (step === undefined || next.state === 'not') {
          if (done.length > 0) yield* errands.settle(errand.id, { ...closing, left: undefined })
          return
        }
        if (next.state === 'ended')
          return yield* errands.settle(errand.id, {
            ...closing,
            left: { steps: steps.slice(at).map(saidOf), happened: next.happened, can: next.can },
          })
        const unwatched = (JSON.parse(step.waits) as ReadonlyArray<{ kind: string }>).some((wait) => !errandWaitKinds.includes(wait.kind))
        if (next.state === 'met' && unwatched && errand.reason?.startsWith(UNWATCHED_REASON) === true)
          return yield* errands.settle(errand.id, {
            ...closing,
            left: { steps: steps.slice(at).map(saidOf), happened: next.happened },
          })
        if (done.length > 0) yield* errands.settle(errand.id, { ...closing, left: undefined })
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not read a held errand’s steps', cause)))
    }
  })
