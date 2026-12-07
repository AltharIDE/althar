import { useId, type ReactNode, type Ref } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { Model, type ModelInfo } from '../../primitives/Model/Model'
import { TaskStatus } from '../../foundations/vocabulary'
import { stoppedByYou, taskStatusText } from '../../foundations/vocabularyText'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { Tooltip } from '../../primitives/HoverCard/HoverCard'
import { NextStep, NextSteps } from '../../primitives/NextStep/NextStep'
import { StepTrack, trackOf } from '../../primitives/StepTrack/StepTrack'
import { TaskGlyph } from '../../primitives/TaskGlyph/TaskGlyph'
import { IssueRef, type IssueRefProps } from '../Issue/Issue'
import s from './TaskCard.module.css'
import { Rhythm } from '../../lib/dom/rhythm'

/*
 * A task, once it runs: where it is, who leads it, and a way in. There is one
 * live card per task. When its status changes the coordinator posts a new
 * card, and the old one folds into a TaskMark where it was.
 */

export interface TaskCardText {
  status: Record<TaskStatus, string>
  lead: string
  /** For a question: who answered it, where a task has a lead. */
  answeredBy: string
  open: string
  answer: string
}

export const taskCardText: TaskCardText = {
  status: { ...taskStatusText, [TaskStatus.Stopped]: stoppedByYou },
  lead: 'Lead',
  answeredBy: 'Answered by',
  open: 'Open task',
  answer: 'Answer',
}

export type TaskCardProps = RootProps<
  'article',
  {
    task: string
    errands?: readonly string[] | undefined
    title: string
    status: TaskStatus
    /** Its steps, by name, in order. */
    steps: readonly string[]
    /** The step it is on, from 0. */
    at: number
    /** The furthest step it had reached, if it was sent back. */
    seen?: number
    /** What it is doing now, in a line. */
    now?: string
    /** Why it stands where it does, under its title, where a word isn't enough: who stopped it, and why. */
    why?: string
    /** When it started, short: 12m ago. */
    started: string
    lead: ModelInfo
    /** How hard its lead thinks, in the picker's words (High); left out where it isn't known. */
    effort?: string
    /** A question, not a change: its lead is who answered it. */
    question?: boolean
    /**
     * Whether its way in answers what it asks: so by default where it waits on the person. One that waits on them for something
     * else, as failing checks its lead brought to them, opens instead: nothing asks for an answer.
     */
    asks?: boolean
    /** Where it came from. */
    from?: IssueRefProps
    pr?: string
    /** Anything else for the foot, in a few words. */
    meta?: ReactNode
    /** Something offered about the task, quiet at the end of its foot's facts: keeping its parts as a preset. */
    footNote?: ReactNode
    /** Just started: it lands, and its track fills in. */
    fresh?: boolean
    /** Just jumped to: it flashes once. */
    found?: boolean
    onOpen?: (task: string) => void
    ref?: Ref<HTMLDivElement>
    text?: Partial<TaskCardText>
  }
>

export function TaskCard({
  task,
  title,
  status,
  steps,
  at,
  seen = at,
  now,
  why,
  started,
  lead,
  effort,
  question,
  asks,
  from,
  pr,
  meta,
  footNote,
  errands,
  fresh,
  found,
  onOpen,
  ref,
  text,
  className,
  ...rest
}: TaskCardProps) {
  const t = { ...taskCardText, ...text }
  const yours = status === TaskStatus.Yours
  const answers = asks ?? yours
  const titleId = useId()
  return (
    <article
      ref={ref}
      data-task={task}
      data-rhythm={Rhythm.Card}
      className={cx(s.card, s[status], fresh && s.fresh, found && s.found, className)}
      aria-labelledby={titleId}
      {...rest}
    >
      <div className={s.top}>
        <span className={s.status}>
          <TaskGlyph status={status} />
          {t.status[status]}
        </span>
        {now && (
          <span className={s.nowText} title={now}>
            {now}
          </span>
        )}
        {started && <span className={s.at}>{started}</span>}
      </div>
      <p className={s.title} id={titleId}>
        {title}
      </p>
      {why !== undefined && why !== '' && (
        <p className={s.why} title={why}>
          {why}
        </p>
      )}
      {errands?.map((line) => (
        <p className={s.errand} key={line} title={line}>
          {line}
        </p>
      ))}
      {steps.length > 0 && (
        <StepTrack steps={trackOf(steps, at, seen, status === TaskStatus.Done)} status={status} labels fresh={fresh} className={s.track} />
      )}
      <div className={s.foot}>
        <div className={s.facts} data-crowd={(from ? 1 : 0) + (pr || meta ? 1 : 0)}>
          <span className={s.lead}>
            <span className={s.leadLabel}>{question ? t.answeredBy : t.lead}</span>
            <Model model={lead} short className={s.leadModel} />
            {effort !== undefined && <span className={s.effort}>{effort}</span>}
          </span>
          {meta && <span className={s.pr}>{meta}</span>}
          {from && <IssueRef {...from} />}
          {pr && (
            <span className={s.pr} title={pr}>
              <Icon name="pr" size={11} />
              <span className={s.prName}>{pr}</span>
            </span>
          )}
          {footNote}
        </div>
        {onOpen && (
          <NextSteps className={s.next}>
            <NextStep signal={yours} arrow onPress={() => onOpen(task)}>
              {answers ? t.answer : t.open}
            </NextStep>
          </NextSteps>
        )}
      </div>
    </article>
  )
}

export interface TaskMarkText {
  task: (task: string) => string
  now: (step: string) => string
  jump: string
}

export const taskMarkText: TaskMarkText = {
  task: (task) => `Task ${task}`,
  now: (step) => `Now: ${step}`,
  jump: 'Go to the live card',
}

export interface TaskMarkProps {
  task: string
  /** What changed: started, moved to review. */
  verb: string
  detail?: string
  at: string
  steps: readonly string[]
  /** The step it had reached then, from 0. */
  step: number
  seen?: number
  /** Where the task is now. */
  now: string
  /** The most recent mark: says where the task is now without hovering. */
  last?: boolean
  onJump?: () => void
  text?: Partial<TaskMarkText>
}

/**
 * Where a task card used to be: one quiet line saying what changed then, with
 * the step it had reached, and a way down to the live card. Only the most
 * recent line shows where the task is now; older ones show it on hover.
 */
export function TaskMark({ task, verb, detail, at, steps, step, seen = step, now, last, onJump, text }: TaskMarkProps) {
  const t = { ...taskMarkText, ...text }
  return (
    <div className={cx(s.mark, last && s.last)} data-rhythm={Rhythm.Mark}>
      <span className={s.pips} aria-hidden="true">
        {trackOf(steps, step, seen).map((x, i) => (
          <i key={i} className={s[x.state]} />
        ))}
      </span>
      <span className={s.markLabel}>
        <b>{t.task(task)}</b> {verb}
      </span>
      {detail && <span className={s.detail}>{detail}</span>}
      <span className={s.rule} aria-hidden="true" />
      <span className={s.markAt}>{at}</span>
      {onJump && (
        <Tooltip label={t.jump} align="end">
          <ActionButton size="small" flush="end" trailingIcon="down" className={s.go} onClick={onJump}>
            {t.now(now)}
          </ActionButton>
        </Tooltip>
      )}
    </div>
  )
}
