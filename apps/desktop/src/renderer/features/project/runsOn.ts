import {
  automaticWorker,
  automaticWorkerUnavailable,
  type PlanStep,
  planUnfitWords,
  type ProjectWorker,
  type WorkerPlanRequirements,
  type WorkerUnfit,
  type WorksIn,
  workerName,
  workerNameOf,
  workerPlanUnfit,
  workerModelUnfit,
  workerModelWords,
  workerUnfit,
  workerUnfitWords,
} from '@althar/contracts'
import type { LaunchPlace } from '@althar/ui/coordinator'
import { words } from '@althar/words'

/*
 * Where a plan runs (ADR-103), as its card offers it while it counts down or is held: the home, any free
 * worker, or one of the home's workers, each with where it stands; and what
 * keeps it from starting where it is set to run. The runtime checks the same
 * rules (`@althar/contracts`, workerPlacement) as it starts it.
 */

/** Whichever worker is free, picked as it starts; the home is its own value. */
export const HOME = 'home'
export const ANY = 'auto'

export const runsOnText = words.app.projects.runsOn

export interface Placement {
  /** There is something to choose: the home has workers, and the task may run on one. */
  readonly shown: boolean
  readonly places: ReadonlyArray<LaunchPlace>
  readonly note: string
  /** What keeps it from starting where it is set to run, in a sentence. */
  readonly problem: string | undefined
}

export const placementOf = ({
  workers: listed,
  confirmed = true,
  failed = false,
  selected,
  steps,
  requirements,
  worksIn,
  home,
  agentName,
  modelName = (_agentId, model) => model,
}: {
  /** As last read; null before this computer has read them once. */
  readonly workers: ReadonlyArray<ProjectWorker> | null
  /** As the home said them since this view showed; else the list kept from before, which offers none to pick. */
  readonly confirmed?: boolean
  /** The latest read of them failed. */
  readonly failed?: boolean
  /** HOME, ANY, or a worker's id. */
  readonly selected: string
  readonly steps: ReadonlyArray<PlanStep>
  readonly requirements: WorkerPlanRequirements | undefined
  readonly worksIn: WorksIn | undefined
  /** The home, as the window names it: This Mac, or the home's own name; null until the window knows which. */
  readonly home: string | null
  readonly agentName: (id: string) => string
  /** A model by the name people know it by: claude-opus-5-5 Claude Opus 5.5. */
  readonly modelName?: (agentId: string, model: string) => string
}): Placement => {
  const label = home ?? runsOnText.home
  const workers = listed ?? []
  // Not known yet, or not confirmed: listed as they were, none taken until the home says how they stand.
  const unsure = listed === null || !confirmed
  const unsureHint = failed ? runsOnText.unconfirmed : runsOnText.checking
  const said = home ?? runsOnText.homeSaid
  const repositories = requirements?.repositoryCount
  const best = automaticWorker(workers, steps, repositories)
  const chosen = workers.find((worker) => worker.workerId === selected)
  const plan = workerPlanUnfit(requirements, worksIn, steps)
  const problem = (() => {
    if (selected === HOME) return undefined
    // The worker chosen isn't known yet: the home checks it again as it starts.
    if (listed === null && plan === undefined) return undefined
    if (plan !== undefined) return planUnfitWords(plan, said)
    if (selected === ANY) return best === undefined ? automaticWorkerUnavailable() : undefined
    const unfit = workerUnfit(chosen, steps, repositories, true)
    if (unfit !== undefined) return workerUnfitWords(unfit, chosen === undefined ? workerNameOf(selected) : workerName(chosen))
    // Its agent there doesn't offer the lead's model: the picker offers what it does.
    const model = workerModelUnfit(chosen, steps)
    return model === undefined || chosen === undefined
      ? undefined
      : workerModelWords(workerName(chosen), modelName(model.agentId, model.model))
  })()
  // A task no worker can ever take (one that stays on the home, a review, or a home too old to say) has nothing to choose.
  const never = plan !== undefined && (plan.kind === 'unknown' || plan.kind === 'home' || plan.kind === 'review')
  // Not read yet, it may have workers: the picker shows with the card rather than appearing later.
  const shown = selected !== HOME || ((listed === null || workers.length > 0) && !never)
  const reports = selected === ANY || workers.some((worker) => worker.capacity !== undefined)
  const places: Array<LaunchPlace> = [
    { value: HOME, label, kind: 'home' },
    ...(reports
      ? [
          {
            value: ANY,
            label: runsOnText.any,
            kind: 'any' as const,
            ...(plan !== undefined
              ? { disabled: true }
              : unsure
                ? { disabled: true, hint: unsureHint }
                : best === undefined
                  ? { disabled: true, hint: runsOnText.noneFree }
                  : {}),
          },
        ]
      : []),
    ...workers.map((worker): LaunchPlace => {
      // Picked by name, one with no room now takes it too, which waits for it.
      const unfit = plan === undefined ? workerUnfit(worker, steps, repositories, true) : undefined
      const hint =
        unfit === undefined ? (worker.busy ? runsOnText.queues(worker) : runsOnText.free(worker)) : runsOnText.unfit(unfit, agentName)
      return {
        value: worker.workerId,
        label: workerName(worker),
        kind: 'worker',
        // Where the plan itself keeps every worker out, the note says why once, and no row says how it stands.
        ...(plan !== undefined
          ? { disabled: true }
          : unfit === undefined && unsure
            ? { disabled: true, hint: unsureHint }
            : unfit === undefined
              ? { hint }
              : { disabled: true, ...(hint === undefined ? {} : { hint }) }),
      }
    }),
    // A worker chosen that has gone since: still named, so the button and its problem say which.
    ...(selected !== HOME && selected !== ANY && chosen === undefined
      ? [
          {
            value: selected,
            label: workerNameOf(selected),
            kind: 'worker' as const,
            disabled: true,
            hint: listed === null ? unsureHint : runsOnText.gone,
          },
        ]
      : []),
  ]
  const note =
    plan !== undefined
      ? planUnfitWords(plan, said)
      : listed === null
        ? failed
          ? runsOnText.unread
          : runsOnText.reading
        : runsOnText.note(said)
  return { shown, places, note, problem }
}
