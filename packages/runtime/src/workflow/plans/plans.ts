import { ApiError, automaticWorker, workerModelUnfit, workerName, workerPlanUnfit } from '@althar/contracts'
import { type ActorId, Ids, newId, type PlanState, type ProjectId, type WorksIn } from '@althar/domain'
import { Ledger } from '@althar/persistence-sqlite'
import { Clock, Context, Duration, Effect, Layer, Queue } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { postCard, touchCard } from '../../store/threads/cards'
import { ChangeRefused, NotFound } from '../../kit/errors/errors'
import { backoff, keptGoing } from '../../store/instance/failures'
import type { Accounts } from '../../agents/accounts/accounts'
import { Busy } from '../busy/busy'
import { type Agents, RuntimeConfig } from '../../store/instance/config'
import { withLoads } from '../../workspace/workers/workspaceWorkers'
import { placementRefused, planRefusal, workerRefusalOf, type Placement } from '../../workspace/workers/taskPlaces'
import type { Installs } from '../../agents/installs/installs'
import type { Limits } from '../../agents/accounts/limits'
import type { ModelFacts } from '../../agents/models/modelFacts'
import type { Models } from '../../agents/models/models'
import type { PlanUsage } from '../../agents/accounts/planUsage'
import { presetModels } from '../../agents/models/presetModels'
import type { SignIns } from '../../agents/accounts/signIns'
import { usableModels } from '../../agents/models/usableModels'
import { agentsOff } from '../../agents/models/preferences'
import { countdownNow } from '../../policy/plansAndReviews'
import { Reviews } from '../reviews/reviews'
import { Instance } from '../../store/instance/instance'
import { offerPreset, planFromPreset, presetsIn, reviewerOfPreset } from '../../agents/models/presets'
import { shelve } from '../../workspace/tasks/scratch'
import { change, fact, timestamp } from '../../store/records/records'
import { heldForThem, PlanIsTheirs, theirsIn } from './theirs'
import { movePlanFrom, proposePlan } from '../../store/records/planStates'
import { pointedAt, writeToward } from '../../workspace/projects/towards'
import { Runs } from '../runs/runs'
import type { PlanStep, TaskEnd, TaskEnding } from '../../store/plans/parameters'
import { SLEPT_THROUGH, wallWait } from '../../kit/time/wallWait'
import { blockedIn } from '../../workspace/tasks/waits'
import { beforeFirstStep } from '../runs/runRecords'
import { rewritePlacement } from '../../workspace/workers/taskPlaces'
import { workspaceOnlyOf, workerRequirementsOf } from '../../agents/installs/workerRequirements'

/*
 * A task's plan before it runs (docs/architecture/04): its steps and who does
 * them, and when it starts. The coordinator proposes it; its card shows in
 * the coordinator's thread with the time left; leaving it alone starts it.
 * Held, it waits until the person starts it.
 * The runtime keeps the countdown, so a plan starts with the window closed.
 * A plan whose time came while Althar wasn't running is held, not started
 * unannounced at the next launch.
 * A review of someone else's pull request has a plan too, of its lead alone
 * (`reads`): it has no run, and starting it starts its lead (Reviews.lead);
 * its lead is only ever one its session holds to reading.
 */

/** How long the record's changes are gathered before a plan due that waits for other tasks is looked at again. */
const BLOCKED_GATHER = Duration.millis(300)

type Store =
  | SqlClient.SqlClient
  | Instance
  | Runs
  | Reviews
  | Ledger
  | SecureRandom.SecureRandom
  | RuntimeConfig
  // The models in use now, for the lead and the reviewer a preset names or lacks (agents/models/presetModels.ts).
  | Agents
  | Models
  | ModelFacts
  | SignIns
  | Installs
  | Limits
  | Accounts
  | PlanUsage

export class Plans extends Context.Service<
  Plans,
  {
    /** Proposes a task's plan; it starts on its own after the countdown, or at once with `startsIn` zero. */
    propose(input: {
      readonly projectId: ProjectId
      readonly taskId: string
      readonly steps: ReadonlyArray<PlanStep>
      readonly reason: string | null
      readonly actorId: ActorId
      readonly startsIn?: Duration.Duration
      /** What happens when the work is done: a pull request, the branch pushed, or nothing outside (`here`, as `here` says). */
      readonly end?: TaskEnding | null
      /** The ending is the person's own choice, rather than the project's setting. */
      readonly endChosen?: boolean
      /** Held from the start: it waits until someone starts it, with no countdown. */
      readonly held?: boolean
      /** Nothing of it leaves this Mac when it is done, whatever the project's host (`PlanParameters.here`). */
      readonly here?: boolean
      /** Whether it runs only on this workspace, where that isn't as `here` says (`PlanParameters.workspaceOnly`). */
      readonly workspaceOnly?: boolean
      /** A review of someone else's pull request, its one step its lead (`PlanParameters.reads`). */
      readonly reads?: boolean
      /**
       * An aside the person started (`PlanParameters.aside`): no card in the coordinator's conversation, where it has a pill of
       * its own instead, and its first step ends with its lead's turn.
       */
      readonly aside?: boolean
      /** Explicitly chosen after-merge timing (`PlanParameters.reviewAfterMerge`), independent of size. */
      readonly reviewAfterMerge?: boolean
      /** Start without a countdown, independently of its configured review timing. */
      readonly smallChange?: boolean
      /** Where it works (ADR-091), and why, where that isn't the project's default (`PlanParameters.worksIn`). */
      readonly worksIn?: WorksIn
      readonly worksInWhy?: string | null
      /** What the proposing call was, as the coordinator made it: kept with the plan through the person's changes, so a repeat of the call is known for one (`Coordinator.propose`). */
      readonly proposal?: string
      /**
       * Where it runs once it starts, as `place` chooses it: a worker by its id, or `auto` for any free one; null for the workspace.
       * Left out, a plan it replaces keeps where it was placed. One counting down that the place can't take now is held.
       */
      readonly runsOn?: string | null
      /**
       * The preset it is planned from, by its id or name, with the project's ending for one that has none (`applyPreset`): in the
       * plan as it is proposed, so it can't start without it. One that can't be used proposes nothing.
       */
      readonly preset?: { readonly named: string; readonly projectEnd: TaskEnding | null }
      /** Refused (`PlanIsTheirs`), in the same transaction, where the plan it would replace is held or was changed by the person. */
      readonly sparesTheirs?: boolean
      /**
       * Proposed by a tool that starts it right after (`startUnlessTheirs`), which a fact of it says for good: left held where
       * Althar stopped in between, or its run couldn't be made, it is nobody's hold, and the tool called again starts it.
       */
      readonly atOnce?: boolean
    }): Effect.Effect<string, unknown>
    /**
     * Starts a proposed plan now: its first step is under way (`running`), or
     * waits for a place among the agents at work on this machine (`waiting`);
     * null where it no longer stood to start. One accepted whose run was never
     * made, as when Althar stopped in between, runs now.
     */
    start(planId: string, actorId: ActorId, workerId?: string | null): Effect.Effect<'running' | 'waiting' | null, unknown>
    /** The same for a tool that proposed it to start `atOnce`: refused (`PlanIsTheirs`), in the same transaction, where the person held or changed it since. */
    startUnlessTheirs(planId: string, actorId: ActorId): Effect.Effect<'running' | 'waiting' | null, unknown>
    /** The same for a card that shows the plan as it was at `revision`: changed since, it doesn't start, and it is null. */
    startAsShown(planId: string, actorId: ActorId, revision: number): Effect.Effect<'running' | 'waiting' | null, unknown>
    /**
     * Holds a plan until someone starts it: one counting down, or one started whose first step still waits for a place or its
     * checkout, which leaves the line; and one a tool was to start `atOnce`, which it then leaves to them. Whether it was held; a
     * plan under way isn't.
     */
    hold(planId: string, actorId: ActorId): Effect.Effect<boolean, unknown>
    /**
     * Where a plan not yet begun runs (ADR-103), chosen as it counts down or is held: a worker by its id, any free worker
     * (`auto`), or null for the workspace. Its countdown starts it there, as Start does without a worker of its own. One counting
     * down that the chosen place can't take now is held, so it waits for the person rather than failing as its time comes.
     * Whether it was held. With `chosenAt`, when the person chose it, a choice older than the one the plan has changes nothing,
     * so choices that reach it out of order leave the latest. Started here, its first step still waiting for room, a worker
     * takes it now, its waiting step then waiting for that worker; with `lead`, its lead on that model there.
     */
    place(
      planId: string,
      runsOn: string | null,
      actorId: ActorId,
      chosenAt?: number,
      lead?: { readonly model: string },
    ): Effect.Effect<boolean, unknown>
    /** What keeps a plan not yet begun from starting where it is placed, in the words its card says it; undefined where nothing does. */
    problem(planId: string): Effect.Effect<string | undefined, unknown>
    /**
     * Changes a proposed plan's steps (who does them, or which are skipped),
     * and what happens when the work is done; or a started one's, while its
     * first step waits for a place among the agents at work here (ADR-032).
     */
    change(
      planId: string,
      steps: ReadonlyArray<PlanStep>,
      actorId: ActorId,
      end?: TaskEnding | null,
      /** Where it works, until its first step starts (ADR-091); as it was without it. */
      worksIn?: WorksIn,
      /** The branch it works toward, until its first step starts (ADR-093); null for the default branch, as it was without it. */
      toward?: string | null,
    ): Effect.Effect<void, unknown>
    /**
     * Picks another preset for a plan before it starts (a task is a conversation plus parts, "How a task starts"): its parts
     * change to match, by the preset's id or name: its lead and reviewer where it names them, Checked by and when, its ending,
     * where it works and sits, and its brief added to the task's description. A preset with no ending of its own ends the plan
     * as `projectEnd` says, the project's. The preset's name.
     */
    applyPreset(planId: string, preset: string, actorId: ActorId, projectEnd?: TaskEnding | null): Effect.Effect<string, unknown>
  }
>()('@althar/runtime/Plans') {
  static readonly layer: Layer.Layer<Plans, never, Store | Busy> = Layer.effect(
    Plans,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const instance = yield* Instance
      const runs = yield* Runs
      const reviews = yield* Reviews
      // The person's setting (policy/plansAndReviews.ts), read as each plan is proposed; a test's own takes its place.
      const config = yield* RuntimeConfig
      const busy = yield* Busy
      const testCountdown = config.countdown
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      /** Wakes the countdown when a plan changes. */
      const wake = yield* Queue.sliding<void>(1)
      const ledger = yield* Ledger

      const load = (planId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [plan] = yield* sql<{
            projectId: ProjectId
            taskId: string
            state: PlanState
            parameters: string
            startsAt: string | null
            revision: number
          }>`
            SELECT project_id, task_id, state, parameters, starts_at, revision FROM task_plans
            WHERE id = ${planId} AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)`
          return plan === undefined ? yield* new NotFound({ kind: 'plan', id: planId }) : plan
        })

      type PlanRow = Effect.Success<ReturnType<typeof load>>

      /**
       * Changes a plan if it still stands as `when` needs, checked and changed
       * in one transaction, so a start and a hold, or two starts, can't both
       * happen: its state, where `set` moves it, from where it was read
       * (`movePlanFrom`). Then tells its card and wakes the countdown. Whether
       * it changed.
       */
      const transition = (
        planId: string,
        when: (plan: PlanRow) => boolean,
        set: (plan: PlanRow) => Readonly<Record<string, unknown>> & { readonly state?: PlanState },
        type: string,
        actorId: ActorId,
        before?: (plan: PlanRow) => Effect.Effect<Readonly<Record<string, unknown>>, unknown, SqlClient.SqlClient | Ledger | Instance>,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const changed = yield* sql.withTransaction(
            Effect.gen(function* () {
              const plan = yield* load(planId)
              if (!when(plan)) return undefined
              const placement = before === undefined ? {} : yield* before(plan)
              const { state, ...rest } = { ...set(plan), ...placement }
              const said = { projectId: plan.projectId, type, actorId }
              if (state === undefined) {
                const revision = yield* change('task_plans', planId, rest)
                yield* fact({ ...said, aggregateType: 'task_plan', aggregateId: planId, revision })
              } else if ((yield* movePlanFrom(planId, { from: plan.state, to: state, set: rest, by: `Plans.${type}` }, said)) === undefined)
                return undefined
              return plan
            }),
          )
          if (changed === undefined) return false
          yield* touchCard(changed.taskId)
          yield* Queue.offer(wake, undefined)
          return true
        })

      const parametersOf = (plan: PlanRow) =>
        JSON.parse(plan.parameters) as {
          steps: ReadonlyArray<PlanStep>
          reason?: string | null
          end?: TaskEnd | null
          endChosen?: boolean
          here?: boolean
          workspaceOnly?: boolean
          aside?: boolean
          reads?: boolean
          worksIn?: WorksIn
          worksInWhy?: string | null
          proposal?: string
          preset?: string
          reviewAfterMerge?: boolean
          smallChange?: boolean
          workerId?: string
          /** Where it runs, chosen before it starts (`place`): a worker's id or `auto`; absent for the workspace. */
          runsOn?: string
          /** When the person chose `runsOn`, as their window said (`place`). */
          runsOnChosenAt?: number
        }

      /** Whether a plan still counts down. */
      const counting = (plan: PlanRow) => plan.state === 'proposed' && plan.startsAt !== null

      /** A preset by its id or name, for a plan with these parameters, with the models it picks from; refused where it can't be. */
      const presetFor = (projectId: ProjectId, asked: string, before: ReturnType<typeof parametersOf>) =>
        Effect.gen(function* () {
          const presets = yield* presetsIn(projectId)
          const preset = presets.find((one) => one.id === asked || one.name.toLowerCase() === asked.trim().toLowerCase())
          if (preset === undefined) return yield* new NotFound({ kind: 'preset', id: asked })
          // A review of someone's pull request is its own: a plan of work doesn't become one, nor one of those work.
          if ((preset.parts.reviews === true) !== (before.reads === true))
            return yield* ChangeRefused.of({
              _tag: 'ChangeRefused',
              why: before.reads === true ? 'review_stays' : 'review_from_pull_request',
            })
          // The models as the agents list them, for a lead and a reviewer the preset names, and a reviewer it lacks.
          const models = presetModels(yield* usableModels(projectId).pipe(Effect.orElseSucceed(() => [])), yield* agentsOff)
          // Its review is what the preset promises: with no model but the lead's own to give it, nothing changes.
          if (preset.parts.checked !== 'none' && reviewerOfPreset(before, preset.parts, models) === null)
            return yield* ChangeRefused.of({
              _tag: 'ChangeRefused',
              why: 'no_reviewer_model',
              name: preset.name,
            })
          const steps = planFromPreset(before, preset.parts, models).steps
          if (before.reads === true) for (const step of steps) if (!step.skipped) yield* reviews.canLead(step.agentId)
          return {
            preset,
            /** A plan's parameters, as the preset has them. */
            over: (now: ReturnType<typeof parametersOf>, projectEnd: TaskEnding | null | undefined) => ({
              ...planFromPreset(now, preset.parts, models, projectEnd),
              smallChange: preset.id === 'builtin:small-change',
              // Its card names the preset it was planned from, rather than guessing it from the parts.
              preset: preset.name,
            }),
          }
        })

      /** Where a task planned from a preset sits, and a few lines for its lead, as the preset has them. */
      const seated = (
        plan: { readonly projectId: ProjectId; readonly taskId: string },
        preset: Effect.Success<ReturnType<typeof presetFor>>['preset'],
        actorId: ActorId,
      ) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* shelve(plan.taskId, preset.parts.shelf === 'scratch' ? 'scratch' : null, actorId)
          const brief = preset.parts.brief.trim()
          if (brief === '') return
          const [task] = yield* sql<{
            description: string
          }>`SELECT description FROM tasks WHERE id = ${plan.taskId}`
          if (task === undefined || task.description.includes(brief)) return
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const revision = yield* change('tasks', plan.taskId, {
                description: task.description.trim() === '' ? brief : `${task.description.trim()}\n\n${brief}`,
              })
              yield* fact({
                projectId: plan.projectId,
                aggregateType: 'task',
                aggregateId: plan.taskId,
                revision,
                type: 'task.described',
                payload: { preset: preset.name },
                actorId,
              })
            }),
          )
        })

      const propose: Plans['Service']['propose'] = (input) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const given = (runsOn: string | null) => ({
              steps:
                input.reviewAfterMerge === true
                  ? input.steps.map((step) => (step.key === 'review' ? { ...step, skipped: true } : step))
                  : input.steps,
              reason: input.reason,
              // Kept on this Mac is `here`, as a quick task's is: nothing goes up until the person ships it.
              end: input.end === 'here' ? null : (input.end ?? null),
              ...(input.endChosen === true ? { endChosen: true } : {}),
              ...(input.here === true || input.end === 'here' ? { here: true } : {}),
              ...(input.workspaceOnly === undefined ? {} : { workspaceOnly: input.workspaceOnly }),
              ...(input.aside === true ? { aside: true } : {}),
              ...(input.reads === true ? { reads: true } : {}),
              ...(input.reviewAfterMerge === true ? { reviewAfterMerge: true } : {}),
              ...(input.smallChange !== undefined
                ? { smallChange: input.smallChange }
                : input.reviewAfterMerge === true
                  ? { smallChange: false }
                  : {}),
              ...(input.worksIn === undefined ? {} : { worksIn: input.worksIn }),
              ...(input.worksInWhy == null || input.worksInWhy.trim() === '' ? {} : { worksInWhy: input.worksInWhy.trim() }),
              ...(input.proposal === undefined ? {} : { proposal: input.proposal }),
              ...(runsOn === null ? {} : { runsOn }),
            })
            // Found before anything is written, and in the plan as it is made: a small change may start at once.
            const from = input.preset === undefined ? undefined : yield* presetFor(input.projectId, input.preset.named, given(null))
            const planId = yield* newId(Ids.taskPlan)
            const workflowVersionId = yield* runs.workflowVersion
            const at = yield* timestamp
            const countdown = input.startsIn ?? testCountdown ?? (yield* countdownNow)
            const countdownEnds = new Date(Date.parse(at) + Duration.toMillis(countdown)).toISOString()
            let startsAt: string | null = null
            let placed = false
            yield* sql.withTransaction(
              Effect.gen(function* () {
                // A task has one plan waiting: a new proposal replaces the one before.
                const earlier = yield* sql<{
                  id: string
                  held: number
                  runsOn: string | null
                }>`
                  SELECT p.id, ${yield* heldForThem(instance)} AS held, json_extract(p.parameters, '$.runsOn') AS runs_on FROM task_plans p
                  WHERE p.task_id = ${input.taskId} AND p.state = 'proposed'`
                if (input.sparesTheirs === true) {
                  const theirs = yield* theirsIn({ taskId: input.taskId }, instance)
                  if (theirs !== undefined) return yield* new PlanIsTheirs(theirs)
                }
                // Where it runs: as asked now, else where the plan it replaces was placed.
                const runsOn = input.runsOn === undefined ? (earlier.find((plan) => plan.runsOn !== null)?.runsOn ?? null) : input.runsOn
                placed = runsOn !== null
                // A plan the person held stays held when it is re-planned, unless this one is to start at once or says how soon.
                const keepsHold = input.held === undefined && input.startsIn === undefined && earlier.some((plan) => plan.held === 1)
                startsAt = input.held === true || keepsHold ? null : countdownEnds
                for (const plan of earlier)
                  yield* movePlanFrom(
                    plan.id,
                    {
                      from: 'proposed',
                      to: 'replaced',
                      set: { decidedAt: at },
                      by: 'Plans.propose',
                    },
                    {
                      projectId: input.projectId,
                      type: 'task_plan.replaced',
                      actorId: input.actorId,
                    },
                  )
                const as = given(runsOn)
                const parameters = from === undefined ? as : from.over(as, input.preset?.projectEnd)
                yield* proposePlan(
                  {
                    id: planId,
                    projectId: input.projectId,
                    taskId: input.taskId,
                    workflowVersionId,
                    parameters: JSON.stringify(parameters),
                    proposedByActorId: input.actorId,
                    proposedAt: at,
                    startsAt,
                  },
                  {
                    projectId: input.projectId,
                    type: 'task_plan.proposed',
                    payload: {
                      steps: from === undefined ? input.steps : parameters.steps,
                      reason: input.reason,
                      end: parameters.end,
                      startsAt,
                    },
                    actorId: input.actorId,
                  },
                )
                if (input.atOnce === true)
                  yield* fact({
                    projectId: input.projectId,
                    aggregateType: 'task_plan',
                    aggregateId: planId,
                    revision: 1,
                    type: 'task_plan.starts_at_once',
                    actorId: input.actorId,
                  })
                if (from !== undefined) yield* seated(input, from.preset, input.actorId)
              }),
            )
            if (input.aside !== true) yield* postCard(input.projectId, input.taskId)
            // Placed where it can't start now, it waits for the person, as a place chosen on its card does.
            if (placed) yield* holdIfUnfit(planId, input.actorId)
            yield* Queue.offer(wake, undefined)
            return planId
          }),
        )

      /** An acceptance with no run is not work under way: keep it as a held plan, atomically with that check. */
      const holdUnstarted = (planId: string | null) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const held = yield* sql.withTransaction(
            Effect.gen(function* () {
              const plans = yield* sql<{ id: string; taskId: string; projectId: ProjectId }>`
                SELECT p.id, p.task_id, p.project_id FROM task_plans p
                JOIN tasks k ON k.id = p.task_id AND k.state IN ('draft', 'open')
                JOIN projects o ON o.id = p.project_id AND o.archived_at IS NULL
                WHERE p.state = 'accepted' AND (${planId} IS NULL OR p.id = ${planId})
                  AND coalesce(json_extract(p.parameters, '$.reads'), 0) = 0
                  AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.plan_id = p.id)`
              for (const plan of plans)
                yield* movePlanFrom(
                  plan.id,
                  {
                    from: 'accepted',
                    to: 'proposed',
                    set: { startsAt: null, decidedAt: null },
                    by: 'Plans.holdUnstarted',
                  },
                  { projectId: plan.projectId, type: 'task_plan.held', actorId: instance.systemId },
                )
              return plans
            }),
          )
          for (const plan of held) yield* touchCard(plan.taskId)
          if (held.length > 0) yield* Queue.offer(wake, undefined)
        })

      /**
       * Starts a proposed plan: when the person says, or, `due`, when its countdown has ended, it isn't held, and nothing it
       * waits for is open (workspace/tasks/waits.ts). The person's own start doesn't wait.
       */
      const placeOn = (asked: string | null | undefined) => (plan: PlanRow) =>
        Effect.gen(function* () {
          const { runsOn, ...kept } = parametersOf(plan)
          // A start that names no place runs where the person chose as it counted down or was held; one that names one keeps it.
          const workerId = asked === null ? undefined : (asked ?? runsOn)
          const parameters = workerId === undefined ? kept : { ...kept, runsOn: workerId }
          if (workerId === undefined) {
            // A plan brought back to Hold may still hold its previous acceptance's placement.
            const { workerId: previous, ...onWorkspace } = parameters
            return previous === undefined && runsOn === undefined ? {} : { parameters: JSON.stringify(onWorkspace) }
          }
          const requirements = yield* workerRequirementsOf(plan.taskId, {
            workspaceOnly: workspaceOnlyOf(parameters),
            readOnly: parameters.reads === true,
          })
          // Judged as Runs on judges them: a side-by-side worker at its number takes no pick of any free worker.
          const available = withLoads(config.workers?.list(plan.projectId) ?? [], yield* busy.workers.pipe(Effect.orDie))
          const worker =
            workerId === 'auto'
              ? automaticWorker(available, parameters.steps, requirements.repositoryCount)
              : available.find((one) => one.workerId === workerId)
          const unfit = workerPlanUnfit(requirements, parameters.worksIn, parameters.steps)
          const refusal: Placement | undefined =
            unfit !== undefined
              ? planRefusal(unfit)
              : workerId === 'auto' && worker === undefined
                ? { why: 'none_free' }
                : // Picked by name, a worker with no room now takes it anyway: it waits in Up next for the worker.
                  workerRefusalOf(worker, parameters.steps, requirements.repositoryCount, workerId !== 'auto')
          if (worker === undefined || refusal !== undefined) return yield* placementRefused(refusal ?? { why: 'none_free' })
          // Its agent there doesn't offer the lead's model: the person picks one it does.
          const model = workerModelUnfit(worker, parameters.steps)
          if (model !== undefined)
            return yield* placementRefused({
              why: 'model',
              name: workerName(worker),
              model: model.model,
            })
          return { parameters: JSON.stringify({ ...parameters, workerId: worker.workerId }) }
        })

      /**
       * Holds a plan counting down whose place can no longer take it, as a change to it or the place chosen made it: unless it
       * changed again since it was looked at, when the change after holds it or not. Whether it was held.
       */
      const holdIfUnfit = (planId: string, actorId: ActorId) =>
        Effect.gen(function* () {
          const plan = yield* load(planId)
          if (!counting(plan) || parametersOf(plan).runsOn === undefined) return false
          const fits = yield* placeOn(undefined)(plan).pipe(
            Effect.as(true),
            Effect.catch((error) => (error instanceof ApiError ? Effect.succeed(false) : Effect.fail(error))),
          )
          if (fits) return false
          return yield* transition(
            planId,
            (now) => counting(now) && now.revision === plan.revision,
            () => ({ startsAt: null }),
            'task_plan.held',
            actorId,
          )
        })

      const start = (planId: string, actorId: ActorId, due = false, workerId?: string | null, sparing = false, revision?: number) =>
        Effect.gen(function* () {
          const at = yield* timestamp
          if (due) {
            const sql = yield* SqlClient.SqlClient
            const [blocked] = yield* sql<{ id: string }>`
              SELECT p.id FROM task_plans p WHERE p.id = ${planId} AND ${sql.unsafe(blockedIn('p'))}`
            if (blocked !== undefined) return null
          }
          // The plan as it was when its place turned it down, so only that version of it is held.
          let tried: number | undefined
          const accepting = transition(
            planId,
            (plan) =>
              due
                ? counting(plan) && plan.startsAt !== null && plan.startsAt <= at
                : plan.state === 'proposed' && (revision === undefined || plan.revision === revision),
            () => ({ state: 'accepted', startsAt: null, decidedAt: at }),
            'task_plan.accepted',
            actorId,
            (plan) =>
              Effect.gen(function* () {
                const theirs = sparing ? yield* theirsIn({ planId }, instance) : undefined
                if (theirs !== undefined) return yield* new PlanIsTheirs(theirs)
                tried = plan.revision
                return yield* placeOn(workerId)(plan)
              }),
          )
          // Due on a worker that can't take it now, it is held for the person, its card saying why, rather than tried again.
          const accepted = yield* due
            ? accepting.pipe(
                Effect.catch((error) =>
                  error instanceof ApiError
                    ? Effect.as(
                        transition(
                          planId,
                          (now) => counting(now) && now.revision === tried,
                          () => ({ startsAt: null }),
                          'task_plan.held',
                          actorId,
                        ),
                        false,
                      )
                    : Effect.fail(error),
                ),
              )
            : accepting
          if (!accepted && workerId != null) return yield* placementRefused({ why: 'started' })
          const plan = yield* load(planId)
          const parameters = parametersOf(plan)
          // Parts the person set up themselves, alike a few times: its card offers them as a preset, once (a task is a conversation plus parts).
          if (accepted)
            yield* offerPreset({
              projectId: plan.projectId,
              taskId: plan.taskId,
              personId: instance.personId,
              actorId: instance.coordinatorId,
            }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not offer a preset', cause)))
          if (parameters.reads === true) {
            // A review's lead starts in its thread; accepted before, it started then, or its thread says why it couldn't.
            const [lead] = parameters.steps
            if (!accepted || lead === undefined) return null
            yield* reviews.lead(plan.taskId, lead, actorId)
            return 'running' as const
          }
          // Accepted, but Althar stopped before its run was made: an explicit start can admit it now. A stale countdown
          // that didn't accept this plan must leave another start's acceptance alone.
          if (!accepted && (due || plan.state !== 'accepted')) return null
          const started = yield* runs.run(planId).pipe(
            // A failure before the run was recorded leaves a visible, startable plan, without masking the failure.
            Effect.onError(() =>
              holdUnstarted(planId).pipe(
                Effect.catchCause((cause) => Effect.logWarning('Could not hold a plan whose run was not made', cause)),
              ),
            ),
          )
          if (started === null) yield* holdUnstarted(planId)
          return started
        })

      /**
       * Holds a plan that hasn't begun: one counting down stops counting. One started, its first step waiting for a place among
       * the agents at work here or for its checkout, goes back to a plan the person starts: its waiting step
       * leaves the line, and a start makes its run anew. One a tool was to start at once, and hasn't, is theirs from now on.
       * Whether it was held.
       */
      const hold = (planId: string, actorId: ActorId) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          if (yield* transition(planId, counting, () => ({ startsAt: null }), 'task_plan.held', actorId)) return true
          const taken = yield* sql.withTransaction(
            Effect.gen(function* () {
              const plan = yield* load(planId)
              if (plan.state === 'proposed' && (yield* theirsIn({ planId }, instance)) === undefined) {
                const revision = yield* change('task_plans', planId, { startsAt: null })
                const said = { projectId: plan.projectId, type: 'task_plan.held', actorId }
                yield* fact({ ...said, aggregateType: 'task_plan', aggregateId: planId, revision })
                return plan
              }
              if (plan.state !== 'accepted' || !(yield* runs.unstart(plan.taskId, actorId))) return undefined
              yield* movePlanFrom(
                planId,
                {
                  from: 'accepted',
                  to: 'proposed',
                  set: { startsAt: null, decidedAt: null },
                  by: 'Plans.hold',
                },
                { projectId: plan.projectId, type: 'task_plan.held', actorId },
              )
              return plan
            }),
          )
          if (taken === undefined) return false
          yield* touchCard(taken.taskId)
          yield* Queue.offer(wake, undefined)
          return true
        })

      const place = (planId: string, runsOn: string | null, actorId: ActorId, chosenAt?: number, lead?: { readonly model: string }) =>
        Effect.gen(function* () {
          const later = (plan: PlanRow) => {
            const before = parametersOf(plan).runsOnChosenAt
            return chosenAt === undefined || before === undefined || chosenAt > before
          }
          const placed = yield* transition(
            planId,
            (plan) => plan.state === 'proposed' && later(plan),
            (plan) => {
              const { runsOn: _was, runsOnChosenAt: _then, ...rest } = parametersOf(plan)
              return {
                parameters: JSON.stringify({
                  ...rest,
                  ...(runsOn === null ? {} : { runsOn }),
                  ...(chosenAt === undefined ? {} : { runsOnChosenAt: chosenAt }),
                }),
              }
            },
            'task_plan.changed',
            actorId,
          )
          // A choice made before the one it has, reaching it after: the later one stands.
          if (!placed && (yield* load(planId)).state === 'proposed') return false
          if (!placed && runsOn !== null && (yield* moveOut(planId, runsOn, actorId, chosenAt, lead)) !== 'begun') return false
          if (!placed) return yield* placementRefused({ why: 'started' })
          return yield* holdIfUnfit(planId, actorId)
        })

      /**
       * Started here, its first step waiting for room among the agents at work on this computer (held back for its memory or
       * CPU, or every agent busy): placed on a worker, it waits for that worker instead, and starts there as soon as it has
       * room, at once where it is free. Checked as a start is, before anything moves; one the worker can't take stays where it
       * waits, and the person reads why. Its waiting step stays as it is: only where its run and plan say it runs changes, in
       * one write, so nothing is lost between two places if Althar stops. A pick made before the plan's last choice changes
       * nothing, as for a plan not begun. The lead's model, where given, is the one checked there and kept. Whether it moved:
       * false where it had begun, or already runs on a worker.
       */
      const moveOut = (
        planId: string,
        runsOn: string,
        actorId: ActorId,
        chosenAt?: number,
        lead?: { readonly model: string },
      ): Effect.Effect<'moved' | 'stale' | 'begun', unknown, SqlClient.SqlClient | Ledger | SecureRandom.SecureRandom> =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const moved = yield* sql.withTransaction(
            Effect.gen(function* () {
              const plan = yield* load(planId)
              const { runsOn: _was, runsOnChosenAt: before, ...rest } = parametersOf(plan)
              if (plan.state !== 'accepted' || rest.workerId !== undefined) return 'begun' as const
              if (chosenAt !== undefined && before !== undefined && chosenAt <= before) return 'stale' as const
              if (!(yield* beforeFirstStep(plan.taskId))) return 'begun' as const
              const steps = rest.steps.map((step) =>
                step.key === 'implement' && lead !== undefined ? { ...step, model: lead.model } : step,
              )
              const placing = { ...rest, steps, runsOn, ...(chosenAt === undefined ? {} : { runsOnChosenAt: chosenAt }) }
              // The same checks as its start makes, which name the worker where any free one was asked for.
              const placed = yield* placeOn(undefined)({ ...plan, parameters: JSON.stringify(placing) })
              const workerId = (JSON.parse(placed.parameters ?? '{}') as { workerId?: string }).workerId
              if (workerId === undefined) return 'begun' as const
              yield* rewritePlacement(
                plan.taskId,
                (now) => ({
                  ...now,
                  workerId,
                  ...(now.steps === undefined
                    ? {}
                    : {
                        steps: (now.steps as ReadonlyArray<PlanStep>).map((step) =>
                          step.key === 'implement' && lead !== undefined ? { ...step, model: lead.model } : step,
                        ),
                      }),
                  runsOn,
                  ...(chosenAt === undefined ? {} : { runsOnChosenAt: chosenAt }),
                }),
                actorId,
              )
              return { taskId: plan.taskId, workerId }
            }),
          )
          if (typeof moved === 'string') return moved
          const folders = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${moved.taskId} AND access = 'write'`
          config.workers?.placed?.({ worktrees: folders.map((folder) => folder.path), workerId: moved.workerId })
          yield* touchCard(moved.taskId)
          yield* busy.wake
          return 'moved' as const
        })

      /** Plans that couldn't start when their time came, each waiting a while before it is tried again. */
      const tries = backoff()

      // The countdown: the next plan due starts when its time comes, or sooner if a plan changes. One that couldn't start
      // is due again once it has waited, and the others start in their time meanwhile. One that waits for a task still open
      // is looked at again when its time comes, and once its time came, whenever the record changes (a merge, a wait taken
      // off), as nothing else says so. One whose time went by while the computer slept waits for the person, as one that came
      // due while Althar was closed does.
      const grown = Queue.take(yield* ledger.listen)
      const wait = wallWait()
      /** Since when the computer slept, until what came due meanwhile is held. */
      let slept: number | undefined
      const countdown = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        for (;;) {
          slept ??= yield* wait.slept
          const plans = yield* sql<{ id: string; startsAt: string; blocked: number }>`
            SELECT p.id, p.starts_at, ${sql.unsafe(blockedIn('p'))} AS blocked
            FROM task_plans p WHERE p.state = 'proposed' AND p.starts_at IS NOT NULL`
          const now = yield* Clock.currentTimeMillis
          if (slept !== undefined) {
            for (const { id, startsAt, blocked } of plans) {
              const at = Date.parse(startsAt)
              if (blocked === 1 || at <= slept || now - at <= SLEPT_THROUGH) continue
              const stands = (plan: PlanRow) => counting(plan) && plan.startsAt === startsAt
              yield* transition(id, stands, () => ({ startsAt: null }), 'task_plan.held', instance.systemId)
            }
            slept = undefined
            continue
          }
          const blocked = plans.filter((plan) => plan.blocked === 1).map((plan) => Date.parse(plan.startsAt))
          const waiting = blocked.some((at) => at <= now)
          const [next] = plans
            .filter((plan) => plan.blocked !== 1)
            .map((plan) => ({
              id: plan.id,
              at: Math.max(Date.parse(plan.startsAt), tries.until(plan.id)),
            }))
            .toSorted((a, b) => a.at - b.at)
          if (next !== undefined && next.at <= now) {
            yield* tries.attempt(next.id, 'Plans.start', start(next.id, instance.systemId, true))
            continue
          }
          // The record changing, gathered for a moment, while a plan due waits for another task.
          const changed = waiting ? Effect.andThen(grown, Effect.sleep(BLOCKED_GATHER)) : Effect.never
          // The soonest time to look again: the next plan's, or a blocked one's yet to come.
          const at = Math.min(next?.at ?? Infinity, ...blocked.filter((one) => one > now))
          const timer = Number.isFinite(at) ? [wait.until(at)] : []
          yield* Effect.raceAll([Queue.take(wake), changed, ...timer])
        }
      })

      // What came due while Althar was closed waits for the person, rather than starting unannounced.
      yield* provide(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          // One that waits for another task still does: it starts by itself once they have merged, not unannounced now.
          const overdue = yield* sql<{ id: string }>`
            SELECT p.id FROM task_plans p WHERE p.state = 'proposed' AND p.starts_at IS NOT NULL AND p.starts_at < ${yield* timestamp}
              AND NOT ${sql.unsafe(blockedIn('p'))}`
          for (const plan of overdue) yield* transition(plan.id, counting, () => ({ startsAt: null }), 'task_plan.held', instance.systemId)
          // Acceptance and run admission are separate durable writes: a crash between them is held as an overdue plan is.
          yield* holdUnstarted(null)
        }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not hold the plans that came due while Althar was closed', cause))),
      )
      yield* Effect.forkScoped(provide(keptGoing('Plans.countdown', countdown)))

      return Plans.of({
        propose,
        start: (planId, actorId, workerId) => provide(start(planId, actorId, false, workerId)),
        startUnlessTheirs: (planId, actorId) => provide(start(planId, actorId, false, undefined, true)),
        startAsShown: (planId, actorId, revision) => provide(start(planId, actorId, false, undefined, false, revision)),
        hold: (planId, actorId) => provide(hold(planId, actorId)),
        place: (planId, runsOn, actorId, chosenAt, lead) => provide(place(planId, runsOn, actorId, chosenAt, lead)),
        problem: (planId) =>
          provide(
            Effect.gen(function* () {
              const plan = yield* load(planId)
              if (plan.state !== 'proposed') return undefined
              return yield* placeOn(undefined)(plan).pipe(
                Effect.as(undefined),
                Effect.catch((error) => (error instanceof ApiError ? Effect.succeed(error.message) : Effect.fail(error))),
              )
            }),
          ),
        change: (planId, steps, actorId, end, worksIn, toward) =>
          provide(
            Effect.gen(function* () {
              const changed = (plan: PlanRow) => {
                const before = parametersOf(plan)
                const where = worksIn ?? before.worksIn
                // The person's choice of where it works is theirs: the coordinator's reason for its own no longer says why.
                const why = worksIn === undefined || worksIn === before.worksIn ? before.worksInWhy : undefined
                // Kept on this Mac is `here`; another ending for its host takes it off again, but for an aside, whose work never leaves.
                const was: TaskEnding | null = before.end ?? (before.here === true ? 'here' : null)
                const here = end == null ? before.here === true : end === 'here' || before.aside === true
                return JSON.stringify({
                  steps,
                  reason: before.reason ?? null,
                  end: end === undefined ? (before.end ?? null) : end === 'here' ? null : end,
                  // A card sends the ending it shows with every change: only another one than the plan had is the person's choice.
                  ...(before.endChosen === true || (end !== undefined && (end ?? (here ? 'here' : null)) !== was)
                    ? { endChosen: true }
                    : {}),
                  ...(here ? { here: true } : {}),
                  ...(before.workspaceOnly === undefined ? {} : { workspaceOnly: before.workspaceOnly }),
                  ...(before.aside === true ? { aside: true } : {}),
                  ...(before.reads === true ? { reads: true } : {}),
                  ...(where === undefined ? {} : { worksIn: where }),
                  ...(why == null ? {} : { worksInWhy: why }),
                  ...(before.proposal === undefined ? {} : { proposal: before.proposal }),
                  ...(before.reviewAfterMerge === true ? { reviewAfterMerge: true } : {}),
                  ...(before.smallChange === undefined ? {} : { smallChange: before.smallChange }),
                  ...(before.workerId === undefined ? {} : { workerId: before.workerId }),
                  ...(before.runsOn === undefined ? {} : { runsOn: before.runsOn }),
                  ...(before.runsOnChosenAt === undefined ? {} : { runsOnChosenAt: before.runsOnChosenAt }),
                  // The preset it was planned from: its card names it while its parts still have that preset's shape.
                  ...(before.preset === undefined ? {} : { preset: before.preset }),
                })
              }
              // Any agent Althar has may lead a review.
              if (parametersOf(yield* load(planId)).reads === true)
                for (const step of steps) if (!step.skipped) yield* reviews.canLead(step.agentId)
              yield* reshape(planId, changed, actorId, toward, worksIn !== undefined)
            }),
          ),
        applyPreset: (planId, asked, actorId, projectEnd) =>
          provide(
            Effect.gen(function* () {
              const plan = yield* load(planId)
              const { preset, over } = yield* presetFor(plan.projectId, asked, parametersOf(plan))
              const reshaped = yield* reshape(
                planId,
                (now) => JSON.stringify(over(parametersOf(now), projectEnd)),
                actorId,
                undefined,
                true,
              )
              // Begun meanwhile, it stays as it is, all of it.
              if (!reshaped) return preset.name
              yield* seated(plan, preset, actorId)
              yield* touchCard(plan.taskId)
              return preset.name
            }),
          ),
      })

      /**
       * Rewrites a plan's parameters before it starts: proposed, or started with its first step waiting for a place, whose
       * run is changed with it. One that has begun stays as it is, and so does the branch it works toward. Whether it changed.
       */
      function reshape(
        planId: string,
        changed: (plan: PlanRow) => string,
        actorId: ActorId,
        toward: string | null | undefined,
        moved: boolean,
      ) {
        return Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const plan = yield* load(planId)
          if (plan.state !== 'proposed' && plan.state !== 'accepted') return false
          // Asked of git before anything is written: a branch the remote doesn't have changes nothing of the plan. It may have
          // started, or be held, by the time git answers, so how it stands is read where it is written.
          const pointed = toward === undefined ? undefined : yield* Effect.result(pointedAt(plan.taskId, toward))
          const points =
            pointed === undefined ? Effect.void : Effect.flatMap(Effect.fromResult(pointed), (next) => writeToward(plan.taskId, next))
          const proposed = yield* transition(
            planId,
            (now) => now.state === 'proposed',
            (now) => ({ parameters: changed(now) }),
            'task_plan.changed',
            actorId,
            () => Effect.as(points, {}),
          )
          if (proposed) {
            // Changed so that the place chosen for it can't take it (Local, an agent the worker lacks), its countdown stops.
            yield* holdIfUnfit(planId, actorId)
            return true
          }
          // Started, it can still be changed while its first step waits for a place, nothing of it begun: its run with it.
          const done = yield* sql.withTransaction(
            Effect.gen(function* () {
              const now = yield* load(planId)
              if (now.state !== 'accepted') return false
              const parameters = changed(now)
              const { workerId } = parametersOf(now)
              if (workerId !== undefined) yield* placeOn(workerId)({ ...now, parameters })
              if (!(yield* runs.changeWaiting(now.taskId, parameters, actorId))) return false
              yield* points
              const revision = yield* change('task_plans', planId, { parameters })
              yield* fact({
                projectId: now.projectId,
                aggregateType: 'task_plan',
                aggregateId: planId,
                revision,
                type: 'task_plan.changed',
                actorId,
              })
              return true
            }),
          )
          if (done) {
            yield* touchCard(plan.taskId)
            // Moved between a worktree and its checkout as it waits: placed again now (ADR-091).
            if (moved) yield* runs.checkoutsMoved
          }
          return done
        })
      }
    }),
  )
}
