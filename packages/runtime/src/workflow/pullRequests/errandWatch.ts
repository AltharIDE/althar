import { Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { repositoryOf, viaHost } from './coordinatorPullRequests'
import { approvalOf, type KeptStep, saidOf, waitingGate, walkSteps } from './errandOutcome'
import { errandTaskPulls } from './errandTask'
import { releaseWaitKinds, taskEventWaitKinds, taskWaitsReady } from '../../connections/errands/errandWaits'
import { stepReceipt } from '../../connections/errands/errandReceipts'
import { onceFor, onceIn, recordErrandWake } from '../../connections/errands/errandWake'
import { yoursNote } from '../../connections/errands/errandNotes'
import type { Errands } from '../../connections/errands/errands'
import { checksReady } from '../runs/externalWaits'

/** How often an open errand's release steps are read for what has become of them, whatever their waits say. */
export const OUTCOME_EVERY = Duration.minutes(10)

const isRelease = (step: Pick<KeptStep, 'tool'>) => releaseWaitKinds.has(step.tool)

/** Whether a release step's waits are met, read from its host now. */
const waitsMet = (projectId: string, errandId: string, step: KeptStep) =>
  Effect.gen(function* () {
    const waits = JSON.parse(step.waits) as Array<{ kind: string; target: string }>
    const { host, repository } = yield* repositoryOf(projectId, step.target.split(/ tag | release /)[0]!)
    for (const wait of waits) {
      if (taskEventWaitKinds.includes(wait.kind)) continue
      switch (wait.kind) {
        case 'task_merged': {
          // All of them: a step kept for after a task's merge runs once its last pull request is in.
          const pulls = yield* errandTaskPulls(projectId, wait.target, errandId)
          if (pulls.length === 0 || pulls.some((pull) => pull.change.state !== 'merged')) return false
          break
        }
        case 'checks':
        case 'required-check-missing':
        case 'post-merge':
          if (!checksReady(yield* viaHost(host.checks(repository, wait.target)), 'checks_passed')) return false
          break
        case 'run': {
          // Its own workflow's run, waiting on its gate, which the account may give: one only the person can give is theirs,
          // said once by the outcome read, and wakes no one, who could only be refused.
          const gate = waitingGate(
            yield* viaHost(host.runs(repository, wait.target)),
            approvalOf(JSON.parse(step.request) as Record<string, unknown>),
          )
          if (gate?.gate.approvable !== true) return false
          break
        }
        case 'draft':
          if ((yield* viaHost(host.release(repository, wait.target)))?.state !== 'draft') return false
          break
        default:
          return false
      }
    }
    return true
  })

/**
 * Open errands' release steps (a tag, an approval, publishing), on the merge line's sweep. Every ten minutes each is read for
 * what has become of it, whatever it waits on: done already by someone else, it is done, with a line, and the errand goes on
 * with its next step or ends done; out of reach, the errand closes, saying once why and what the person can do; waiting on
 * an approval only the person can give, it says so once. Otherwise,
 * where its waits are met, its thread is woken to take it, without keeping an agent alive.
 */
export const watchReleaseErrands = (
  projectId: string,
  errands: typeof Errands.Service,
  ready: ReadonlySet<string>,
  wake: (threadId: string, said: string) => void,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const open = yield* sql<{ id: string; threadId: string; revision: number }>`
      SELECT e.id, e.thread_id, e.revision FROM errands e
      WHERE e.project_id = ${projectId} AND e.state = 'open'
        AND EXISTS (SELECT 1 FROM errand_steps s WHERE s.errand_id = e.id AND s.state = 'waiting'
          AND s.tool IN ('push_tag', 'approve_release_run', 'publish_release'))
      ORDER BY e.created_at, e.rowid`
    for (const errand of open) {
      yield* Effect.gen(function* () {
        const steps = yield* sql<KeptStep>`SELECT step_key, tool, target, task_id, says, request, waits FROM errand_steps
          WHERE errand_id = ${errand.id} AND state = 'waiting' ORDER BY position`
        const first = steps[0]
        // Its next step is another's to watch (a merge is the merge line's), or waits on a task's result first.
        if (first === undefined || !isRelease(first) || !taskWaitsReady(ready, { errandId: errand.id, ...first })) return
        const request = JSON.parse(first.request) as Record<string, unknown>
        const where = first.target.split(/ tag | release /)[0]!
        const call = `${first.tool} with ${JSON.stringify({ ...request, repository: where, errand: errand.id, step: first.stepKey })}`
        // Its own call is under way, or its answer was lost (or Althar stopped before it closed the step): only that call
        // finishes it, so, lost, it is woken once to read the host back, whatever its waits say now. An approval clears its
        // gate and publishing ends its draft, so its waits would never wake it again.
        const receipt = yield* stepReceipt(projectId, first)
        if (receipt !== undefined) {
          if (receipt.state === 'intended' || !(yield* onceFor(projectId, 'errand_read_back', receipt.id, receipt.state))) return
          yield* errands.news(errand.id)
          return wake(
            errand.threadId,
            `- Errand ${errand.id}, step ${first.stepKey}: its last call's answer was lost. Take it again now, which reads back what happened and finishes it, doing nothing twice: ${call}.`,
          )
        }
        if (yield* onceIn(projectId, 'errand_outcome', errand.id, OUTCOME_EVERY)) {
          const { done, at, next } = yield* walkSteps(projectId, errand.id, steps, (step) => !isRelease(step))
          const closing = { revision: errand.revision, done: done.map((one) => one.key), happened: done.map((one) => one.happened) }
          if (next.state === 'ended')
            return yield* errands.settle(errand.id, {
              ...closing,
              left: { steps: steps.slice(at).map(saidOf), happened: next.happened, can: next.can },
            })
          if (done.length > 0) {
            yield* errands.settle(errand.id, { ...closing, left: undefined })
            // Its next step is read on the next sweep, from where it stands now.
            return
          }
          // Only the person can give what it waits for: said once for that run's gate, and nothing wakes for it.
          if (next.state === 'yours') {
            if (yield* onceFor(projectId, 'errand_yours', errand.id, next.key))
              yield* errands.tell(errand.id, yoursNote(steps.slice(at).map(saidOf), next.happened, next.can))
            return
          }
        }
        if (!(yield* waitsMet(projectId, errand.id, first))) return
        // A separate observation is not a mutation receipt: only execute can confirm the action.
        if (!(yield* recordErrandWake(projectId, errand.id, first.stepKey))) return
        yield* errands.news(errand.id)
        wake(errand.threadId, `- Errand ${errand.id}, step ${first.stepKey}: its waits are met. Take it now: ${call}.`)
      }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not read a release errand’s steps', cause)))
    }
  })
