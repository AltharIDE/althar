import { useQuery } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'

import type { AgentStatus, BoardTask, PlanStep, TaskEnd as End } from '@althar/contracts'
import { TeamDialog } from '@althar/ui/coordinator'
import { IconButton, Menu, MenuItem, MenuSeparator } from '@althar/ui/primitives'

import { messageOf } from '../../data/client'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { useEffortNames, useModelNames } from '../../shared/models/modelNames'
import { ModelChoice } from '../../shared/models/ModelChoice'
import type { Choice } from '../../shared/models/models'
import { stepText } from '../../shared/tasks/steps'
import { ENDS, endOf } from '../project/Card'

/*
 * Who does a task whose plan hasn't begun, changed from wherever the task
 * shows: its row up next, its own ⋯ and its composer's model picker. The same
 * plan the coordinator's plan card changes, through the same commands:
 * ChangePlan, then StartPlan for one that starts now. A plan held or on its
 * countdown can change and start; one started whose first step waits for a
 * free agent, nothing of it begun, can still change (`planWaits`), as its
 * card says. Once it has begun, its team still changes until it is settled, through
 * ChangeTeam: its lead from its next turn, its reviewer until its review round
 * starts, from the next round during one, and once a review of it ran to its end or
 * it merged, for what ships next: a review that was skipped, or never planned, is not
 * a done one, and can be added at any time.
 */

export const text = {
  /** A row's menu, named apart from the task's own ⋯ in its header. */
  more: 'The team',
  menu: 'The team',
  start: 'Start',
  hold: 'Hold',
  change: 'Change the team…',
  /** Gives up a row's task, asked first: last in its menu, grey until pointed at, as in a task's own ⋯. */
  abandon: 'Abandon',
  /** The team in a line, at the head of a row's menu: Opus 5.5 · High, GPT-6.1 Sol reviews. */
  team: (lead: string, review: string | null) => (review === null ? lead : `${lead}, ${review}`),
  reviews: (name: string) => `${name} reviews`,
  noReview: 'no review',
  /** The board is being read for the task. */
  reading: 'Reading its team…',
  /** Where the board couldn't be read: Save's words, which read it again. */
  again: 'Try again',
  /** The task is no longer available to change. */
  begun: 'This task is no longer available to change.',
  /** A task that has begun: when each change takes effect. */
  nextTurn: 'From its next turn.',
  nextRound: 'From the next round.',
  /** Its review ran, or it merged: the reviewer named reads what it ships next. */
  nextShip: 'It reads what ships next.',
  /** A review added to a change whose work is up already: it starts on saving. */
  readsNow: 'Its review starts now, on the change as it stands.',
  settled: 'It’s settled, so its team stays.',
}

type Plan = NonNullable<BoardTask['plan']>

/** A task whose team can change, as the board reads it. */
export type Teamed = Pick<
  BoardTask,
  'taskId' | 'title' | 'phase' | 'plan' | 'planWaits' | 'queued' | 'reviewing' | 'kind' | 'change' | 'reviewerChange'
> &
  Partial<Pick<BoardTask, 'holdable'>>

/**
 * Whether its plan can be held, as its card does: on its countdown, or started with its first step still waiting for a free
 * agent or, Local, its checkout, nothing of it begun (`holdable`). Holding takes it out of the line until the person
 * starts it.
 */
export const canHold = (task: Teamed): boolean => task.plan !== null && (task.phase === 'planned' || task.holdable === true)

/** Whether its team changes with it held: a plan on its countdown, or a small change started with its first step still waiting. */
const holdsFor = (task: Teamed): boolean =>
  task.plan !== null && (task.phase === 'planned' || (task.plan.preset === 'Small change' && task.holdable === true))

/**
 * What changing its team does where it stands: `starts`, a plan held or on its countdown, which can start now too; `waits`,
 * started, its first step waiting for a free agent with nothing begun, which only changes; `begun`, at work or after, which
 * changes its lead from its next turn and its reviewer while its review allows. Null where its team can't change: a task
 * settled or abandoned.
 */
export const teamChangeOf = (task: Teamed): 'starts' | 'waits' | 'begun' | null => {
  if (task.plan === null) return null
  if (task.phase === 'planned' || task.phase === 'held') return 'starts'
  if (task.planWaits === true && task.queued !== null) return 'waits'
  return task.phase === 'drafting' || task.phase === 'settled' ? null : 'begun'
}

/** A task of a project's board whose team can change, by its id; null while the board is read, or where it can't, or with no task. */
export const useTeamed = (projectId: string | null, taskId: string | null): Teamed | null => {
  const { client } = useServices()
  const board = useQuery({ ...reads(client).board(projectId ?? ''), enabled: projectId !== null })
  const task = board.data?.tasks.find((one) => one.taskId === taskId)
  return task === undefined || teamChangeOf(task) === null ? null : task
}

/**
 * A task's team dialog, opened from wherever its card or row is: at once, saying it is reading while the board reads, and why
 * where the board can't be read (with another try) or no longer has the task to change. It becomes the team once it has the
 * task, and stays once it has, saying so where the team can no longer change.
 */
export function TeamOf({
  projectId,
  taskId,
  agents,
  onClose,
}: {
  projectId: string
  taskId: string
  agents: ReadonlyArray<AgentStatus>
  onClose: () => void
}) {
  const { client } = useServices()
  const board = useQuery({ ...reads(client).board(projectId) })
  const found = board.data?.tasks.find((one) => one.taskId === taskId)
  const task = found === undefined || teamChangeOf(found) === null ? null : found
  const [opened, setOpened] = useState(false)
  useEffect(() => {
    if (task !== null) setOpened(true)
  }, [task])
  if (opened) return <ChangeTeam projectId={projectId} task={task} agents={agents} onClose={onClose} />
  const failed = board.data === undefined && board.isError
  return (
    <TeamDialog
      task={found?.title ?? ''}
      steps={[]}
      onClose={onClose}
      {...(failed ? { onSave: () => void board.refetch(), text: { save: text.again }, error: messageOf(board.error) } : {})}
      {...(failed ? {} : { settled: board.data === undefined ? text.reading : found?.phase === 'settled' ? text.settled : text.begun })}
    />
  )
}

/** Its team in a line: who leads, how hard, and who reviews. */
const useTeamLine = (plan: Plan) => {
  const named = useModelNames()
  const effortOf = useEffortNames()
  const lead = plan.steps.find((step) => step.key === 'implement')
  const review = plan.steps.find((step) => step.key === 'review')
  if (lead === undefined) return null
  const leadInfo = named(lead.agentId, lead.model)
  const effort = effortOf(lead.agentId, lead.model, lead.effort ?? null)
  const leadWords = `${leadInfo.name}${effort === null ? '' : ` · ${effort}`}`
  return text.team(
    leadWords,
    review === undefined ? null : review.skipped ? text.noReview : text.reviews(named(review.agentId, review.model).name),
  )
}

/** A row's menu, up next: who's on it, then Start where it starts now, Hold where it can be held, Change the team…, and Abandon. */
export function TeamMenu({
  task,
  onStart,
  onHold,
  onChange,
  onAbandon,
}: {
  projectId: string
  task: Teamed
  onStart?: () => void
  onHold?: () => void
  onChange: () => void
  /** Abandons it: the consumer asks first, since it settles the task. */
  onAbandon?: () => void
}) {
  const line = useTeamLine(task.plan!)
  return (
    <Menu
      trigger={<IconButton icon="more" size="small" label={text.more} />}
      label={text.menu}
      align="end"
      width={320}
      {...(line === null ? {} : { note: line })}
    >
      {onStart !== undefined && (
        <MenuItem icon="play" onSelect={onStart}>
          {text.start}
        </MenuItem>
      )}
      {onHold !== undefined && (
        <MenuItem icon="hold" onSelect={onHold}>
          {text.hold}
        </MenuItem>
      )}
      <MenuItem icon="agents" onSelect={onChange}>
        {text.change}
      </MenuItem>
      {onAbandon !== undefined && <MenuSeparator />}
      {onAbandon !== undefined && (
        <MenuItem icon="close" tone="danger" quiet onSelect={onAbandon}>
          {text.abandon}
        </MenuItem>
      )}
    </Menu>
  )
}

const choiceOf = (step: PlanStep): Choice => ({ agentId: step.agentId, model: step.model, effort: step.effort ?? null })

/** What the person changed of each step, laid on the plan as it is now: what someone else changed meanwhile stays. */
type Edits = Partial<Record<PlanStep['key'], Partial<PlanStep>>>
const withEdits = (steps: ReadonlyArray<PlanStep>, edits: Edits) => steps.map((step) => ({ ...step, ...edits[step.key] }))

/**
 * The team, in a dialog: each step's picker, the composer's own, and how the work ends, kept until the person saves. A plan
 * held or on its countdown can start with it at once; one on its countdown is held as the dialog opens, so it doesn't start
 * with the team it had while the person changes it. `task` is the task as its board reads it now, null once its team can't
 * change: then it says so, rather than going with what the person picked.
 */
export function ChangeTeam({
  projectId,
  task,
  agents,
  onClose,
  onSaved,
  leadOnly: only = false,
}: {
  projectId: string
  task: Teamed | null
  agents: ReadonlyArray<AgentStatus>
  onClose: () => void
  /** The steps the person changed, once saved: where the task is shown, its team reads them at once. */
  onSaved?: (changed: ReadonlyArray<PlanStep>) => void
  /** Only the lead changes here: its review reads when it does by another choice (a small change's, after its merge), and isn't shown. */
  leadOnly?: boolean
}) {
  const { client, cache } = useServices()
  // The task as it opened: what the dialog shows once it can no longer change.
  const [first] = useState(task)
  const [edits, setEdits] = useState<Edits>({})
  const [end, setEnd] = useState<End | null | undefined>(undefined)
  const [busy, setBusy] = useState<'save' | 'start' | null>(null)
  const saving = useRef(false)
  const holding = useRef<Promise<void> | null>(null)
  // Whether its hold took: the task may have begun between the board's reading and the hold reaching the runtime.
  const [hold, setHold] = useState<'held' | 'lost' | null>(null)
  const lost = useRef(false)
  const [error, setError] = useState<string | null>(null)
  const firstPlan = first?.plan ?? null
  useEffect(() => {
    // Its countdown stops while its team is changed, and a small change's wait for a free agent or its checkout with it: held, it
    // starts when the person says. Where the hold finds it begun already, its team changes as a running task's does.
    if (first !== null && firstPlan !== null && holdsFor(first) && holding.current === null) {
      holding.current = client.holdPlan({ planId: firstPlan.id }).then((held) => {
        lost.current = held === false
        setHold(held === false ? 'lost' : 'held')
      })
      void holding.current.catch((failure: unknown) => setError(messageOf(failure)))
    }
  }, [client, first, firstPlan])
  if (first === null || firstPlan === null) return null
  const now = task ?? first
  const plan = now.plan ?? firstPlan
  // A small change whose review reads after its merge keeps that timing: its review is changed from its Review stop, not here.
  const leadOnly = only || (plan.preset === 'Small change' && plan.reviewAfterMerge === true)
  const read = task === null ? null : teamChangeOf(task)
  // What this dialog holds (or is holding) is a held plan, though the board still reads it as at work: a small change waiting for
  // a place or, Local, its checkout, which the board calls begun. It starts with its new team, and saves as a plan. Found begun
  // by the hold, it only changes.
  const heldHere = holdsFor(first) && hold !== 'lost'
  const how =
    read === null
      ? null
      : hold === 'lost'
        ? 'begun'
        : heldHere && (read === 'waits' || (read === 'begun' && task?.holdable === true))
          ? 'starts'
          : read
  // A task that has begun changes through ChangeTeam, until it is merged or settled.
  const begun = how === 'begun' || (teamChangeOf(first) === 'begun' && !heldHere)
  const gone = how === null
  // A plan made with no review has no review step: a change that can still have one shows it, off, for the person to add.
  const lead = plan.steps.find((step) => step.key === 'implement')
  const addable = begun && !leadOnly && now.kind === 'change' && now.reviewing == null && !plan.steps.some((step) => step.key === 'review')
  const given: ReadonlyArray<PlanStep> =
    addable && lead !== undefined
      ? [
          ...plan.steps,
          {
            key: 'review',
            agentId: agents.map((one) => one.id).find((id) => id !== lead.agentId) ?? lead.agentId,
            model: null,
            skipped: true,
          },
        ]
      : plan.steps
  const steps = withEdits(given, edits)
  // Its review was skipped or never planned: adding one now reads the change as it stands.
  const wasUnreviewed = plan.steps.find((step) => step.key === 'review')?.skipped !== false
  const ending = end === undefined ? plan.end : end
  const put = (key: PlanStep['key'], patch: Partial<PlanStep>) => setEdits((was) => ({ ...was, [key]: { ...was[key], ...patch } }))
  const save = async (andStart: boolean) => {
    if (saving.current) return
    saving.current = true
    setBusy(andStart ? 'start' : 'save')
    setError(null)
    try {
      // Opening the dialog pauses its countdown. That hold must finish before this Start can run.
      await holding.current
      if (begun || lost.current) {
        // A live session may have moved since this dialog opened. Only the steps the person touched are a new choice.
        const changed = steps.filter((step) => edits[step.key] !== undefined)
        if (changed.length > 0) {
          await client.changeTeam({ taskId: now.taskId, steps: changed })
          onSaved?.(changed)
        }
      } else {
        await client.changePlan({ planId: plan.id, steps, end: ending })
        if (andStart) await client.startPlan({ planId: plan.id })
      }
      void cache.invalidateQueries({ queryKey: keys.board(projectId) })
      onClose()
    } catch (failure) {
      setError(messageOf(failure))
      setBusy(null)
    } finally {
      saving.current = false
    }
  }
  // A review its task has, or a change that can still have one; a plain task or a review shows only what it has.
  const reviewShown = (step: PlanStep) => !begun || (now.reviewing == null && (!step.skipped ? true : now.kind === 'change'))
  const reviews = now.reviewing != null
  const label = (key: PlanStep['key']) => stepText.label[reviews ? 'review' : key]
  return (
    <TeamDialog
      task={now.title}
      steps={steps
        .filter((step) => step.key !== 'review' || (!leadOnly && reviewShown(step)))
        .map((step) => {
          return {
            id: step.key,
            label: label(step.key),
            picker: (
              <ModelChoice
                owner={label(step.key)}
                agents={agents}
                projectId={projectId}
                value={choiceOf(step)}
                onChange={(choice) => put(step.key, { ...choice, skipped: false })}
                {...(step.key === 'review' ? { onRemove: () => put('review', { skipped: true }) } : {})}
                variant="field"
                placement="below"
              />
            ),
            ...(begun
              ? {
                  why:
                    step.key === 'implement'
                      ? text.nextTurn
                      : now.reviewerChange === 'next_round'
                        ? text.nextRound
                        : now.reviewerChange === 'next_ship' || now.change?.state === 'merged'
                          ? text.nextShip
                          : step.key === 'review' && !step.skipped && wasUnreviewed && now.change?.state === 'open'
                            ? text.readsNow
                            : undefined,
                }
              : step.key === 'implement' && plan.reason !== null
                ? { why: plan.reason }
                : {}),
            skipped: step.skipped,
            ...(step.key === 'review' ? { onAdd: () => put('review', { skipped: false }) } : {}),
          }
        })}
      // Where the repository's host isn't connected, the task ends on its branch, and there is no ending to pick; a task
      // that has begun keeps the ending it has.
      {...(ending === null || begun ? {} : { end: { value: ENDS[ending], onChange: (next) => setEnd(endOf(next)) } })}
      {...(gone && busy === null ? {} : { onSave: () => void save(false) })}
      {...((!gone && how === 'starts') || busy === 'start' ? { onStart: () => void save(true) } : {})}
      onClose={onClose}
      busy={busy}
      // A task no longer available is said quietly; starting it ourselves is still in progress.
      {...(how === null && busy === null ? { settled: begun ? text.settled : text.begun } : { error })}
    />
  )
}
