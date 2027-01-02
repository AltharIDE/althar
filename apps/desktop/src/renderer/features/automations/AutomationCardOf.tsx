import { words } from '@althar/words'
import { useRef } from 'react'

import {
  type AgentStatus,
  type AutomationDefinition,
  type AutomationStep,
  type AutomationWork,
  type HeardAutomationDefinition,
  isKnownSchedule,
  isTimed,
  type Schedule,
  filtersOf,
  narrowed,
} from '@althar/contracts'
import { AutomationCard, type AutomationCardProps, type AutomationLabel, type AutomationPick } from '@althar/ui/coordinator'

import { ModelChoice } from '../../shared/models/ModelChoice'
import { useEffortNames, useModelNames } from '../../shared/models/modelNames'
import {
  changedLimitWords,
  endsFor,
  endsValueOf,
  endsWords,
  firstOf,
  knownDefinition,
  LABEL_CHOICES,
  labelledOf,
  labelOf,
  limitWords,
  nextSlot,
  nextWords,
  onlyOf,
  sameSchedule,
  sameStep,
  scheduleOf,
  type Start,
  startedBy,
  timeOf,
  weeklyOf,
  whenStarts,
  whenValueOf,
  whenWords,
  workOf,
  workOn,
  wrongOf,
} from './words'

/*
 * An automation's definition as the kit's card draws it: its schedule in
 * the When menu, its lead and reviewer in the window's model picker, what it
 * ends in, and its limits in words. Each change the person makes is the
 * whole definition again, as ChangeAutomation takes it, so one on a
 * schedule a newer workspace has, which this window doesn't know, isn't changed
 * here: it would send another in its place. Where it can't be changed, each
 * row says its value; where the coordinator changed it, what it was, struck
 * through. One that runs as something happens is a task each time, or, on
 * what happens to a pull request, a review of that one: picking an event on
 * the default branch or an issue makes a review a task. What was set under
 * one start (a time of the person's own, an event with its filters) is there
 * again when they come back to it, for as long as the card is open.
 */

/** The reviewer a run gets once one is added: another agent than its lead's, else its lead's, each on its own model. */
export const reviewerFor = (lead: AutomationStep, agents: ReadonlyArray<AgentStatus>): AutomationStep => ({
  agentId: agents.find((agent) => agent.id !== lead.agentId)?.id ?? lead.agentId,
  model: null,
  effort: null,
})

/** What a review becomes on a start that can't have one, and nobody has changed since. */
const isFirst = (work: AutomationWork) => work.kind === 'task' && work.review === null && work.end === null

export interface AutomationCardOfProps extends Pick<
  AutomationCardProps,
  | 'stage'
  | 'holds'
  | 'writing'
  | 'promptMissing'
  | 'whenAsked'
  | 'onUnfinished'
  | 'onTryOnce'
  | 'onTurnOn'
  | 'onUndo'
  | 'onOpen'
  | 'busy'
  | 'className'
  | 'memory'
> {
  definition: HeardAutomationDefinition
  /** What each change is marked against, struck through: what the person last approved, or what the coordinator changed it from. */
  was?: HeardAutomationDefinition | null
  project: string
  /** When it runs next, as the runtime says. */
  nextAt?: string | null
  /** Where the runtime hasn't said when it runs next, work it out from its schedule: for one not turned on yet. */
  fromSchedule?: boolean
  /** The agents its pickers offer. */
  agents: ReadonlyArray<AgentStatus>
  /** The whole definition, changed. Without it, or on a schedule this window doesn't know, nothing on the card can be changed. False where it didn't go through. */
  onChange?: (definition: AutomationDefinition) => void | Promise<boolean>
  /** Its prompt can be edited, with Edit and Done, or as it is written. */
  editsPrompt?: boolean
}

export function AutomationCardOf({
  definition,
  was = null,
  project,
  nextAt = null,
  fromSchedule = false,
  agents,
  onChange,
  editsPrompt = false,
  stage,
  ...rest
}: AutomationCardOfProps) {
  const named = useModelNames()
  const work = definition.work
  // What a change is made from: the definition as the window can send it back, where it can.
  const known = knownDefinition(definition)
  const edit = known === null || onChange === undefined ? null : { known, change: onChange }
  const effortOf = useEffortNames()
  const nameOf = (step: AutomationStep, hard = false) => {
    const { name } = named(step.agentId, step.model)
    if (!hard) return name
    const effort = step.effort ?? null
    const t = words.app.projects.automationCard
    return effort === null ? t.ownEffort(name) : t.atEffort(name, effortOf(step.agentId, step.model, effort) ?? effort)
  }
  const reviewer = work.kind === 'task' ? work.review : null
  const reviewerWas = was?.work.kind === 'task' ? was.work.review : null
  // How hard each thinks is said where a change moved it.
  const effortMoved = (now: AutomationStep | null, then: AutomationStep | null | undefined) =>
    was !== null && now !== null && (now.effort ?? null) !== (then?.effort ?? null)
  const leadHard = effortMoved(definition.lead, was?.lead)
  const reviewHard = effortMoved(reviewer, reviewerWas)
  const picker = ({ role, owner }: AutomationPick) => {
    const step = role === 'lead' ? definition.lead : reviewer
    if (step === null) return null
    if (edit === null) return nameOf(step, role === 'lead' ? leadHard : reviewHard)
    return (
      <ModelChoice
        owner={owner}
        agents={agents}
        value={{ agentId: step.agentId, model: step.model, effort: step.effort ?? null }}
        onChange={(choice) =>
          edit.change(
            role === 'lead'
              ? { ...edit.known, lead: choice }
              : { ...edit.known, work: work.kind === 'task' ? { ...work, review: choice } : work },
          )
        }
        variant="field"
        placement="below"
      />
    )
  }
  const reviewWas =
    was === null || work.kind !== 'task' || sameStep(reviewerWas, reviewer)
      ? undefined
      : reviewerWas === null
        ? words.app.projects.automationCard.noReviewer
        : nameOf(reviewerWas, reviewHard)
  const { schedule } = definition
  // What each start was on when the person picked another, to go back to.
  const left = useRef(new Map<Start, { readonly schedule: Schedule; readonly work: AutomationWork }>())
  const onSchedule = (chosen: Schedule, does: AutomationWork = work) =>
    edit?.change({ ...edit.known, schedule: chosen, work: workOn(chosen, does) })
  const only = edit === null ? undefined : onlyOf(edit.known.schedule, onSchedule)
  const label = labelOf(schedule)
  const next = nextAt ?? (fromSchedule && isKnownSchedule(schedule) && isTimed(schedule) ? nextSlot(schedule).toISOString() : null)
  return (
    <AutomationCard
      {...rest}
      stage={stage}
      name={definition.name}
      project={project}
      {...(was === null || was.name === definition.name ? {} : { nameWas: was.name })}
      prompt={definition.prompt}
      {...(was === null || was.prompt === definition.prompt ? {} : { promptWas: was.prompt })}
      when={whenStarts(schedule)}
      whenValue={whenValueOf(schedule)}
      whenWords={whenWords(schedule)}
      labelMatches={LABEL_CHOICES}
      wrong={wrongOf}
      {...(next === null ? {} : { next: nextWords(next) })}
      {...(was === null || sameSchedule(was.schedule, definition.schedule) ? {} : { whenWas: whenWords(was.schedule) })}
      picker={picker}
      {...(was === null || sameStep(was.lead, definition.lead) ? {} : { leadWas: nameOf(was.lead, leadHard) })}
      {...(work.kind === 'task'
        ? {
            review: {
              on: work.review !== null,
              ...(reviewWas === undefined ? {} : { was: reviewWas }),
              ...(edit === null
                ? {}
                : {
                    onAdd: () => edit.change({ ...edit.known, work: { ...work, review: reviewerFor(definition.lead, agents) } }),
                    onSkip: () => edit.change({ ...edit.known, work: { ...work, review: null } }),
                  }),
            },
          }
        : {})}
      ends={endsFor(schedule)}
      endsValue={endsValueOf(work)}
      {...(was === null || endsValueOf(was.work) === endsValueOf(work) ? {} : { endsWas: endsWords(was.work, was.schedule) })}
      limits={was === null ? limitWords(definition) : changedLimitWords(definition, was)}
      {...(edit === null
        ? {}
        : {
            onWhenChange: (value: string) => onSchedule(scheduleOf(value, edit.known.schedule)),
            onStartChange: (start: string) => {
              const was = left.current.get(start as Start)
              left.current.set(startedBy(edit.known.schedule), { schedule: edit.known.schedule, work })
              // A review only became a task because this start can't have one: back where it can, it is a review again.
              const review = was?.work.kind === 'review' && isFirst(work) ? was.work : work
              void onSchedule(was?.schedule ?? firstOf(start), review)
            },
            time: timeOf(edit.known.schedule),
            onTimeChange: (time: { readonly days: ReadonlyArray<number>; readonly at: string }) => onSchedule(weeklyOf(time)),
            ...(label === undefined ? {} : { label }),
            onLabelChange: (label: AutomationLabel) => onSchedule(narrowed(labelledOf(label), filtersOf(edit.known.schedule))),
            ...(only === undefined ? {} : { only }),
            onEndsChange: (value: string) => edit.change({ ...edit.known, work: workOf(value, work) }),
            ...(editsPrompt ? { onPromptChange: (prompt: string) => edit.change({ ...edit.known, prompt }) } : {}),
          })}
    />
  )
}
