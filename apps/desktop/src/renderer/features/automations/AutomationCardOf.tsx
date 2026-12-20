import { words } from '@althar/words'
import {
  type AgentStatus,
  type AutomationDefinition,
  type AutomationStep,
  type HeardAutomationDefinition,
  isKnownSchedule,
  isTimed,
} from '@althar/contracts'
import { AutomationCard, type AutomationCardProps, type AutomationPick } from '@althar/ui/coordinator'

import { ModelChoice } from '../../shared/models/ModelChoice'
import { useModelNames } from '../../shared/models/modelNames'
import {
  endsFor,
  endsValueOf,
  endsWords,
  knownDefinition,
  labelledOf,
  labelOf,
  limitWords,
  nextSlot,
  nextWords,
  onceOf,
  onceSchedule,
  sameSchedule,
  sameStep,
  scheduleOf,
  text,
  timeOf,
  timePassed,
  weeklyOf,
  whenChoices,
  whenValueOf,
  whenWords,
  workOf,
  workOn,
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
 * the default branch or an issue makes a review a task, and Labelled asks for
 * its label in place.
 */

/** The reviewer a run gets once one is added: another agent than its lead's, else its lead's, each on its own model. */
export const reviewerFor = (lead: AutomationStep, agents: ReadonlyArray<AgentStatus>): AutomationStep => ({
  agentId: agents.find((agent) => agent.id !== lead.agentId)?.id ?? lead.agentId,
  model: null,
  effort: null,
})

export interface AutomationCardOfProps extends Pick<
  AutomationCardProps,
  'stage' | 'holds' | 'writing' | 'promptMissing' | 'onTryOnce' | 'onTurnOn' | 'onUndo' | 'onOpen' | 'busy' | 'className'
> {
  definition: HeardAutomationDefinition
  /** What the coordinator changed it from. */
  was?: HeardAutomationDefinition | null
  project: string
  /** When it runs next, as the runtime says. */
  nextAt?: string | null
  /** Where the runtime hasn't said when it runs next, work it out from its schedule: for one not turned on yet. */
  fromSchedule?: boolean
  /** It ran once, and is done: nothing of it starts again on its own. */
  finished?: boolean
  /** It is on: a one-time one whose time has just come has its run on the way, not a time that was missed. */
  on?: boolean
  /** The agents its pickers offer. */
  agents: ReadonlyArray<AgentStatus>
  /** The whole definition, changed. Without it, or on a schedule this window doesn't know, nothing on the card can be changed. */
  onChange?: (definition: AutomationDefinition) => void
  /** Its prompt can be edited, with Edit and Done, or as it is written. */
  editsPrompt?: boolean
}

export function AutomationCardOf({
  definition,
  was = null,
  project,
  nextAt = null,
  fromSchedule = false,
  finished = false,
  on = false,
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
  const nameOf = (step: AutomationStep) => named(step.agentId, step.model).name
  const picker = ({ role, owner }: AutomationPick) => {
    const step = role === 'lead' ? definition.lead : work.kind === 'task' ? work.review : null
    if (step === null) return null
    if (edit === null) return nameOf(step)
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
    was === null || work.kind !== 'task' || was.work.kind !== 'task' || sameStep(was.work.review, work.review)
      ? undefined
      : was.work.review === null
        ? words.app.projects.automationCard.noReviewer
        : nameOf(was.work.review)
  const { schedule } = definition
  // One that runs once says its date in When: nothing comes after it to say as next.
  const once = schedule.every === 'once'
  const next = once
    ? null
    : (nextAt ?? (fromSchedule && isKnownSchedule(schedule) && isTimed(schedule) ? nextSlot(schedule).toISOString() : null))
  return (
    <AutomationCard
      {...rest}
      stage={stage}
      name={definition.name}
      project={project}
      prompt={definition.prompt}
      when={whenChoices(definition.schedule)}
      whenValue={whenValueOf(definition.schedule)}
      {...(next === null ? {} : { next: nextWords(next) })}
      {...(was === null || sameSchedule(was.schedule, definition.schedule) ? {} : { whenWas: whenWords(was.schedule) })}
      {...(finished || on || !timePassed(definition.schedule) ? {} : { whenNote: text.passed })}
      {...(finished ? { text: { holds: () => text.holdsFinished } } : {})}
      picker={picker}
      {...(was === null || sameStep(was.lead, definition.lead) ? {} : { leadWas: nameOf(was.lead) })}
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
      limits={limitWords(definition)}
      {...(edit === null
        ? {}
        : {
            onWhenChange: (value: string) => {
              const chosen = scheduleOf(value, edit.known.schedule)
              edit.change({ ...edit.known, schedule: chosen, work: workOn(chosen, work) })
            },
            time: timeOf(edit.known.schedule),
            once: onceOf(edit.known.schedule),
            onOnceChange: (chosen: { readonly date: string; readonly at: string }) =>
              edit.change({ ...edit.known, schedule: onceSchedule(chosen) }),
            onTimeChange: (time: { readonly days: ReadonlyArray<number>; readonly at: string }) =>
              edit.change({ ...edit.known, schedule: weeklyOf(time) }),
            label: labelOf(edit.known.schedule),
            onLabelChange: (_: string, label: string) => {
              const chosen = labelledOf(label)
              edit.change({ ...edit.known, schedule: chosen, work: workOn(chosen, work) })
            },
            onEndsChange: (value: string) => edit.change({ ...edit.known, work: workOf(value, work) }),
            ...(editsPrompt ? { onPromptChange: (prompt: string) => edit.change({ ...edit.known, prompt }) } : {}),
          })}
    />
  )
}
