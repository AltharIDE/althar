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

/*
 * Where a plan runs (ADR-103), as its card offers it while it counts down or is held: the workspace, any free
 * worker, or one of the workspace's workers, each with where it stands; and what
 * keeps it from starting where it is set to run. The runtime checks the same
 * rules (`@althar/contracts`, workerPlacement) as it starts it.
 */

/** Whichever worker is free, picked as it starts; the workspace is its own value. */
export const HOME = 'workspace'
export const ANY = 'auto'

const memoryOf = (mib: number) => (mib >= 1024 ? `${Math.round(mib / 1024)} GB` : `${mib} MB`)

export const runsOnText = {
  any: 'Any free worker',
  noneFree: 'None free',
  gone: 'Not connected',
  /** With room for this task: how busy it is against its number, where it runs any, and what it has free. */
  free: (worker: Pick<ProjectWorker, 'capacity' | 'load'>) =>
    [
      ...(worker.load === undefined || worker.load.running === 0 ? [] : [`${worker.load.running} of ${worker.load.atOnce} at work`]),
      worker.capacity === undefined ? 'Free' : `${memoryOf(worker.capacity.freeMemoryMib)} free`,
    ].join(' · '),
  /** With no room now (at its number, or an older release's one task), it can still be picked: the task waits for it in Up next. */
  queues: (worker: Pick<ProjectWorker, 'load'>) =>
    worker.load === undefined
      ? 'At work · this waits for it'
      : `${worker.load.running} of ${worker.load.atOnce} at work · this waits for it`,
  /** A worker's state, as Settings › Computers says it: At work, Full; and what it lacks for this task. */
  unfit: (unfit: WorkerUnfit, agentName: (id: string) => string): string | undefined => {
    switch (unfit.kind) {
      case 'gone':
        return runsOnText.gone
      case 'busy':
        return 'At work'
      case 'full':
        return 'Full'
      case 'lead':
        return undefined
      case 'agent':
        return `No ${agentName(unfit.agentId)}`
      case 'signedOut':
        return `${agentName(unfit.agentId)} signed out`
      case 'unchecked':
        return 'Not checked yet'
      case 'agentStarts':
        return unfit.problem === undefined ? `${agentName(unfit.agentId)} isn’t ready` : `${agentName(unfit.agentId)} couldn’t start`
      case 'sandbox':
        return 'Sandbox can’t start'
      case 'disk':
        return `Only ${(unfit.freeMib / 1024).toFixed(1)} GB free`
      case 'git':
        return 'No git'
      case 'repositories':
        return unfit.count === 0 ? 'No repository' : unfit.limit === 1 ? 'One repository' : `Up to ${unfit.limit} repositories`
      case 'fetch':
        return `Can’t fetch ${unfit.repository}`
    }
  },
  /** What a ready worker leaves to the lead to set up for this project's files; what it installs itself goes unsaid. */
  needs: (worker: ProjectWorker) => {
    const named = (name: string) => ({ bun: 'Bun', node: 'Node', python3: 'Python', go: 'Go' })[name] ?? name
    const lead = (worker.needs ?? []).filter((need) => !need.installs).map((need) => named(need.name))
    return lead.length > 0 ? `Needs ${lead.join(', ')}` : undefined
  },
  note: (workspace: string) => `The setup and lead run on the worker, the review on ${workspace}.`,
  /** The workspace, until the window has read which it is: a remote window mustn't say This Mac meanwhile. */
  workspace: 'This workspace',
  workspaceSaid: 'this workspace',
  useHome: 'Use this workspace',
  /** Before the workspace has said which workers this computer has: never read here, the read on its way or failed. */
  reading: 'Reading this workspace’s workers…',
  unread: 'Couldn’t read this workspace’s workers. Trying again.',
  /** As last read, not yet confirmed by the workspace since this view showed: none taken until it is. */
  checking: 'Checking…',
  unconfirmed: 'Can’t check it now',
}

export interface Placement {
  /** There is something to choose: the workspace has workers, and the task may run on one. */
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
  workspace,
  agentName,
  modelName = (_agentId, model) => model,
}: {
  /** As last read; null before this computer has read them once. */
  readonly workers: ReadonlyArray<ProjectWorker> | null
  /** As the workspace said them since this view showed; else the list kept from before, which offers none to pick. */
  readonly confirmed?: boolean
  /** The latest read of them failed. */
  readonly failed?: boolean
  /** HOME, ANY, or a worker's id. */
  readonly selected: string
  readonly steps: ReadonlyArray<PlanStep>
  readonly requirements: WorkerPlanRequirements | undefined
  readonly worksIn: WorksIn | undefined
  /** The workspace, as the window names it: This Mac, or the workspace's own name; null until the window knows which. */
  readonly workspace: string | null
  readonly agentName: (id: string) => string
  /** A model by the name people know it by: claude-opus-5-5 Claude Opus 5.5. */
  readonly modelName?: (agentId: string, model: string) => string
}): Placement => {
  const label = workspace ?? runsOnText.workspace
  const workers = listed ?? []
  // Not known yet, or not confirmed: listed as they were, none taken until the workspace says how they stand.
  const unsure = listed === null || !confirmed
  const unsureHint = failed ? runsOnText.unconfirmed : runsOnText.checking
  const said = workspace ?? runsOnText.workspaceSaid
  const repositories = requirements?.repositoryCount
  const best = automaticWorker(workers, steps, repositories)
  const chosen = workers.find((worker) => worker.workerId === selected)
  const plan = workerPlanUnfit(requirements, worksIn, steps)
  const problem = (() => {
    if (selected === HOME) return undefined
    // The worker chosen isn't known yet: the workspace checks it again as it starts.
    if (listed === null && plan === undefined) return undefined
    if (plan !== undefined) return planUnfitWords(plan, said)
    if (selected === ANY) return best === undefined ? automaticWorkerUnavailable : undefined
    const unfit = workerUnfit(chosen, steps, repositories, true)
    if (unfit !== undefined) return workerUnfitWords(unfit, chosen === undefined ? workerNameOf(selected) : workerName(chosen))
    // Its agent there doesn't offer the lead's model: the picker offers what it does.
    const model = workerModelUnfit(chosen, steps)
    return model === undefined || chosen === undefined
      ? undefined
      : workerModelWords(workerName(chosen), modelName(model.agentId, model.model))
  })()
  // A task no worker can ever take (one that stays on the workspace, a review, or a workspace too old to say) has nothing to choose.
  const never = plan !== undefined && (plan.kind === 'unknown' || plan.kind === 'workspace' || plan.kind === 'review')
  // Not read yet, it may have workers: the picker shows with the card rather than appearing later.
  const shown = selected !== HOME || ((listed === null || workers.length > 0) && !never)
  const reports = selected === ANY || workers.some((worker) => worker.capacity !== undefined)
  const places: Array<LaunchPlace> = [
    { value: HOME, label, kind: 'workspace' },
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
      const needs = runsOnText.needs(worker)
      const hint =
        unfit === undefined
          ? [worker.busy ? runsOnText.queues(worker) : runsOnText.free(worker), ...(needs === undefined ? [] : [needs])].join(' · ')
          : runsOnText.unfit(unfit, agentName)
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
