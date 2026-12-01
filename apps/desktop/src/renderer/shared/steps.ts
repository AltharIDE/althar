import type { PlanStep, TaskStopped } from '@althar/contracts'
import { TaskStatus, taskStatusText } from '@althar/ui/foundations'
import { type TrackItem, trackOf } from '@althar/ui/primitives'

/*
 * A task's steps as its card and its header show them: the plan's steps,
 * less any it skips, and the one it is on.
 */

export const stepText = {
  label: { implement: 'Implement', review: 'Review' } satisfies Record<PlanStep['key'], string>,
  /** A round of work after its plan, in place of Implement (ADR-034), and what it does there. */
  followUp: 'Follow-up',
  followingUp: 'Following up',
  /** What it does while on a step, by the step's key. */
  now: {
    implement: 'Implementing',
    review: 'Reviewing',
    settle: 'Settling the review',
    publish: 'Opening the pull request',
    // A conflict round's lead, once the task's steps are done: the conflict with its default branch, or the checks on the merge.
    conflict: 'Resolving a conflict',
    checks: 'Fixing the checks',
    // A change while its checks run, whether or not the person has seen it (ADR-040, DEV-173).
    checks_running: 'Checks running',
    // Its commits going up on their own as its lead's turn ends (ADR-072), until they're on its pull request.
    pushing: 'Pushing',
    // Its pull request, as the person pressed Merge, until its host says it merged (data/merges).
    merging: 'Merging',
    // Its pull request in its branch's merge queue, until its host merges it or the queue takes it out (data/merges).
    merge_queue: 'In the merge queue',
  } as Readonly<Record<string, string>>,
  /** Its Ship past its push, its step still the opening of its pull request: the stop it is at, as Ship's button says it. */
  shipAt: { ready: 'Marking ready', merge: 'Merges once checks pass' } satisfies Record<'ready' | 'merge', string>,
  /** Stopped, no agent on it, as its card and its header say it: by what stopped its lead, where something says. */
  stopped: taskStatusText[TaskStatus.Stopped],
  /** Stopped with its pull request ready to merge as it is: the word, and that it can be accepted all the same. */
  stoppedMergeable: 'Stopped, ready to merge',
  stoppedBy: {
    declined: 'Stopped when you declined a command',
    interrupted: 'Stopped when you interrupted it',
    althar: 'Stopped by Althar',
  } satisfies Record<'declined' | 'interrupted' | 'althar', string>,
  /** Who stopped it, where that is on record: a lead by its task's title. */
  stoppedByWho: {
    person: 'Stopped by you',
    coordinator: 'Stopped by the coordinator',
    lead: (task: string) => `Stopped by ${task}`,
    aLead: 'Stopped by another task’s lead',
  },
  /** Its work went on in another task: where, in place of who stopped it. */
  folded: (task: string) => `Folded into ${task}`,
}

/** A reason as it follows who stopped a task: its first letter as written, no full stop of its own. */
const reasonOf = (why: string | undefined) => {
  const said = why?.trim().replace(/\.$/, '') ?? ''
  return said === '' ? '' : `: ${said}`
}

/**
 * What stopped a task, as its card says it: its work folded into another task, where it was; else who stopped it (the person,
 * the coordinator, a lead by its task, Althar) and the reason they gave; else what its lead's turn ended in. Undefined where
 * nothing says.
 */
export const stoppedWords = (stopped: TaskStopped | null | undefined): string | undefined => {
  if (stopped == null) return undefined
  if (stopped.into !== undefined) return stepText.folded(stopped.into.title)
  const who = stepText.stoppedByWho
  const by =
    stopped.who === 'lead'
      ? stopped.lead === undefined
        ? who.aLead
        : who.lead(stopped.lead.title)
      : stopped.who === 'coordinator'
        ? who.coordinator
        : stopped.who === 'person' && stopped.by !== 'declined' && stopped.by !== 'interrupted'
          ? who.person
          : stopped.by === null
            ? undefined
            : stepText.stoppedBy[stopped.by]
  return by === undefined ? undefined : `${by}${reasonOf(stopped.why)}`
}

/** Whether a stopped task's work went on in another: settled in all but name, its card a quiet row. */
export const isFolded = (stopped: TaskStopped | null | undefined): boolean => stopped?.into !== undefined

/** What it does while on a step, in a word; on `publish` with its Ship past its push, the stop it is at. */
export const stepNow = (step: string | null, shipAt?: 'ready' | 'merge' | null): string | undefined =>
  step === null ? undefined : step === 'publish' && shipAt != null ? stepText.shipAt[shipAt] : stepText.now[step]

/** Whether a step comes after the plan's steps: a conflict round's, the checks of a change, its commits going up, or its merge. */
export const afterSteps = (step: string | null) =>
  step === 'conflict' ||
  step === 'checks' ||
  step === 'checks_running' ||
  step === 'pushing' ||
  step === 'merging' ||
  step === 'merge_queue'

/**
 * Whether no agent is on a task's step, as Althar or its code host is: its checks run on the host, its commits go up, or its pull
 * request is merged or waits in its merge queue. Its planned steps are then all done, none on, and its status line says where it is.
 */
export const isAutomatedStep = (step: string | null) =>
  step === 'checks_running' || step === 'pushing' || step === 'merging' || step === 'merge_queue'

/** The names of the steps it takes: on a round of work after its plan (ADR-034), its lead's follow-up in place of Implement. */
export const stepNames = (steps: ReadonlyArray<PlanStep>, followUp = false): ReadonlyArray<string> =>
  steps.filter((step) => !step.skipped).map((step) => (followUp && step.key === 'implement' ? stepText.followUp : stepText.label[step.key]))

/** Which of those it is on, from the step's key: settling a review's findings, and what follows, are part of the review; a conflict round's is the last. */
export const stepIndex = (names: ReadonlyArray<string>, step: string | null): number =>
  step === null || step === 'implement'
    ? 0
    : afterSteps(step)
      ? Math.max(0, names.length - 1)
      : Math.max(0, names.indexOf(stepText.label.review))

/** Its track: every step done once it is, else done up to the one it is on. */
export const trackFor = (steps: ReadonlyArray<PlanStep>, step: string | null, done: boolean, followUp = false): TrackItem[] => {
  const names = stepNames(steps, followUp)
  const at = stepIndex(names, step)
  return trackOf(names, at, at, done || isAutomatedStep(step))
}
