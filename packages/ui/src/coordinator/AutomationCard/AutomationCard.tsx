import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { inOrder } from '../../lib/dom/inOrder'
import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { halfWritten, useHalfWritten } from '../../lib/dom/halfWritten'
import type { RootProps } from '../../lib/dom/props'
import { useUnsent, type Went } from '../../lib/dom/unsent'
import { Rhythm } from '../../lib/dom/rhythm'
import { AskAnswered, AskCard, AskFoot, AskNote } from '../../primitives/Ask/Ask'
import { Button } from '../../primitives/Button/Button'
import { FieldArea, FieldError } from '../../primitives/Field/Field'
import { KeyValues } from '../../primitives/KeyValues/KeyValues'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
// Before the card's own parts, whose styles are laid over the plan card's.
import l from '../TaskLaunch/TaskLaunch.module.css'
import { type AutomationLabel, type AutomationMatch, type AutomationOnly, type AutomationStart, AutomationWhen } from './AutomationWhen'
import { Pick } from './Pick'
import { Row, Was } from './Row'
import s from './AutomationCard.module.css'

/*
 * An automation as one card, the same wherever it shows: in the
 * coordinator's conversation when it proposes or changes one, and on the
 * automation's own page, where it is how you change it. The plan card's own
 * frame, head and foot, with the automation's mark (a turning clock) where a
 * task's card names the task, so it reads at once as not a task. Its rows:
 * when it runs, and what narrows that (AutomationWhen), who leads each run, who reviews it, and what it ends in;
 * what the coordinator changed shows what it was, struck through. In the
 * conversation its foot says where it stands and offers what it can do
 * there; on its page it drops its kicker and its name, its prompt is its
 * head, with Edit. Once it is on, the conversation folds it to a line
 * (AutomationNote); asked to resume it or run it now, it is a small ask
 * (AutomationAsk).
 */

/** One choice of a row's menu: what it is, and the words it shows. */
export interface AutomationChoice {
  value: string
  label: string
  /** Quieter words after it in the menu. */
  hint?: string
  /** It is on a label, asked for beside it as it is picked, and nothing is chosen until it has one (`onLabelChange`). */
  asks?: 'label'
}

/** Days of the week and a time, as "Another time…" sets them: days as ISO numbers them, 1 for Monday; the time on a 24-hour clock, 09:00. */
export interface AutomationTime {
  days: readonly number[]
  at: string
}

/** Who a picker is for: the lead of each run, or its reviewer. */
export interface AutomationPick {
  role: 'lead' | 'review'
  /** Whose pick it is, for the picker's name: Lead for each run. */
  owner: string
}

export type AutomationCardText = Words['kit']['coordinator']['automationCard']

export const automationCardText: AutomationCardText = words.kit.coordinator.automationCard

/** A row's review: none, or a reviewer in the picker; added and skipped where the consumer can. */
export interface AutomationReview {
  on: boolean
  /** What it was, where the coordinator changed it. */
  was?: string
  onAdd?: () => void
  onSkip?: () => void
}

export type AutomationCardProps = RootProps<
  'div',
  {
    name: string
    /** What it was called, where the coordinator changed it. */
    nameWas?: string
    project: string
    /** What each run is asked, as the person would say it to the coordinator. */
    prompt: string
    promptWas?: string
    /**
     * proposed: in the conversation, nothing runs until it is turned on.
     * changed: the coordinator changed it, each old value struck through.
     * kept: on its own page, where it is changed; no kicker, no name, no foot.
     */
    stage: 'proposed' | 'changed' | 'kept'
    /** Changed, and still on: the change holds from its next run (`next`). Otherwise a changed one waits to be turned on again. */
    holds?: boolean
    /** A new prompt, from Edit and Done on its page. Without it, there is no Edit. */
    onPromptChange?: (prompt: string) => Went
    /** The prompt is a field from the start, ready to type, each change said at once: a new automation's. */
    writing?: boolean
    /** The prompt being written says nothing, and must: said under its field, which is marked invalid. */
    promptMissing?: boolean
    /** When it runs: what can start it, with the choices of each; the choice it is on; and the whole of it in words, which it says where it can't be changed. */
    when: readonly AutomationStart[]
    whenValue: string
    whenWords: string
    onWhenChange?: (value: string) => void
    /** Another start was picked, by its value: the consumer says which of its choices it is on from then. Without it, only the choices of the one it is on. */
    onStartChange?: (start: string) => void
    /** When it runs next, in words: tomorrow at 9:00. */
    next?: string
    whenWas?: string
    /** Days and a time of the person's own, from "Another time…", starting from these. Without it, the menu doesn't offer one. */
    time?: AutomationTime
    onTimeChange?: (time: AutomationTime) => void
    /** The label it is on, where its choice asks for one, and how one can be compared. */
    label?: AutomationLabel
    labelMatches?: readonly AutomationMatch[]
    /** The choice that asks for a label, chosen with it, or its label changed. */
    onLabelChange?: (label: AutomationLabel) => void
    /** What narrows the event it runs on. */
    only?: AutomationOnly
    /** Why what a label or a filter is compared with won't do, in a sentence: a pattern that doesn't read. */
    wrong?: (label: AutomationLabel) => string | undefined
    /** Whether when it runs is half written, so what is kept isn't what the card shows: what turns it on elsewhere asks for the rest first (`whenAsked`). */
    onUnfinished?: (unfinished: boolean) => void
    /** It was asked to turn on while half written: each part says what it lacks. */
    whenAsked?: boolean
    /** Who leads each run, and reviews it: the consumer's model picker. */
    picker: (pick: AutomationPick) => ReactNode
    leadWas?: string
    /** Who reviews each run's work; no row for a run that is itself a review. */
    review?: AutomationReview
    /** What each run ends in: the choices, the one it is on, and what it was. */
    ends: readonly AutomationChoice[]
    endsValue: string
    onEndsChange?: (value: string) => void
    endsWas?: string
    /** Its limits, folded out from the foot: each named, then said, and what it was where that changed, which has them out from the start. */
    limits?: readonly (readonly [string, ReactNode, string?])[]
    onTryOnce?: () => void
    onTurnOn?: () => void
    onUndo?: () => void
    /** Opens it in the project's Automations. */
    onOpen?: () => void
    /** Something it was asked to do is on its way. */
    busy?: boolean
    /** What is half written in it is kept under this name while it isn't drawn, its own among every card's. */
    memory?: string
    text?: Partial<AutomationCardText>
  }
>

/** The prompt: its words, or a field to change them in; one that says nothing where it must is said under its field. */
function Prompt({
  prompt,
  kept,
  writing,
  missing,
  memory,
  onPromptChange,
  t,
}: {
  prompt: string
  memory?: string
  kept: boolean
  writing: boolean
  missing: boolean
  onPromptChange?: (prompt: string) => Went
  t: AutomationCardText
}) {
  const [again] = useState(() => halfWritten<string>(memory))
  const [editing, setEditing] = useState(again !== undefined)
  const [draft, setDraft] = useState(again ?? prompt)
  useHalfWritten(memory, editing && draft !== prompt ? draft : undefined)
  // One that didn't go through is there again to edit.
  const [unsent, follow] = useUnsent()
  // Done on a blank prompt keeps it open, saying why.
  const [blank, setBlank] = useState(false)
  const field = useRef<HTMLTextAreaElement>(null)
  const edit = useRef<HTMLButtonElement>(null)
  const errorId = useId()
  const was = useRef(editing)
  // Come back to, it takes no focus from where the person is.
  const quiet = useRef(again !== undefined)
  useEffect(() => {
    if (quiet.current) quiet.current = false
    else if (editing || writing) field.current?.focus()
    // Done gives focus back to Edit.
    else if (was.current) edit.current?.focus()
    was.current = editing
  }, [editing, writing])
  if (writing && onPromptChange !== undefined)
    return (
      <div className={s.promptWriting}>
        <FieldArea
          ref={field}
          rows={3}
          aria-label={t.promptLabel}
          placeholder={t.promptPlaceholder}
          className={s.area}
          value={prompt}
          invalid={missing}
          aria-describedby={missing ? errorId : undefined}
          onChange={(event) => void onPromptChange(event.target.value)}
        />
        {missing && <FieldError id={errorId}>{t.promptMissing}</FieldError>}
      </div>
    )
  if (editing && onPromptChange !== undefined)
    return (
      <div className={s.promptEdit}>
        <FieldArea
          ref={field}
          rows={3}
          aria-label={t.promptLabel}
          placeholder={t.promptPlaceholder}
          className={s.area}
          value={draft}
          invalid={blank}
          aria-describedby={blank ? errorId : undefined}
          data-own-escape=""
          onChange={(event) => {
            setDraft(event.target.value)
            if (event.target.value.trim() !== '') setBlank(false)
          }}
          onKeyDown={(event) => {
            if (event.key !== 'Escape') return
            event.preventDefault()
            event.stopPropagation()
            setDraft(prompt)
            setBlank(false)
            setEditing(false)
          }}
        />
        {blank && <FieldError id={errorId}>{t.promptMissing}</FieldError>}
        <div className={s.promptButtons}>
          <LinkButton
            onClick={() => {
              if (draft.trim() === '') {
                setBlank(true)
                field.current?.focus()
                return
              }
              if (draft.trim() !== prompt.trim()) follow(draft.trim(), onPromptChange(draft.trim()))
              setEditing(false)
            }}
          >
            {t.done}
          </LinkButton>
        </div>
      </div>
    )
  return (
    <p className={cx(s.prompt, kept && s.promptHead)}>
      {prompt === '' ? <span className={s.placeholder}>{t.promptPlaceholder}</span> : prompt}
      {onPromptChange !== undefined && (
        <>
          {' '}
          <LinkButton
            ref={edit}
            onClick={() => {
              setDraft(unsent ?? prompt)
              setEditing(true)
            }}
          >
            {t.edit}
          </LinkButton>
        </>
      )}
    </p>
  )
}

export function AutomationCard({
  name,
  nameWas,
  project,
  prompt,
  promptWas,
  stage,
  holds = false,
  memory,
  onPromptChange,
  writing = false,
  promptMissing = false,
  when,
  whenValue,
  whenWords,
  onWhenChange,
  onStartChange,
  next,
  whenWas,
  time,
  onTimeChange,
  label,
  labelMatches,
  onLabelChange,
  only,
  wrong,
  onUnfinished,
  whenAsked = false,
  picker,
  leadWas,
  review,
  ends,
  endsValue,
  onEndsChange,
  endsWas,
  limits,
  onTryOnce,
  onTurnOn,
  onUndo,
  onOpen,
  busy = false,
  text,
  className,
  ...rest
}: AutomationCardProps) {
  const t = { ...automationCardText, ...text }
  const [limitsShown, setLimitsShown] = useState(() => limits?.some(([, , was]) => was !== undefined) === true)
  // When it runs is half written: turned on or tried from here, it says what it lacks first.
  const [unfinished, setUnfinished] = useState(false)
  const [asked, setAsked] = useState(false)
  if (asked && !unfinished) setAsked(false)
  const said = useCallback(
    (now: boolean) => {
      setUnfinished(now)
      onUnfinished?.(now)
    },
    [onUnfinished],
  )
  const once = (then: () => void) => () => (unfinished ? setAsked(true) : then())
  const kept = stage === 'kept'
  return (
    <div className={cx(l.launch, s.card, className)} data-rhythm={Rhythm.Card} {...rest}>
      <div className={cx(l.head, kept && s.keptHead)}>
        {!kept && (
          <>
            <span className={cx(l.kicker, s.kicker)}>
              <Icon name="automation" size={13} className={s.glyph} />
              {t.kicker(project, stage === 'changed')}
            </span>
            <p className={l.title}>
              {name}
              {nameWas !== undefined && (
                <>
                  {' '}
                  <Was value={nameWas} t={t} />
                </>
              )}
            </p>
          </>
        )}
        <Prompt
          prompt={prompt}
          kept={kept}
          writing={writing}
          missing={promptMissing}
          {...(memory === undefined ? {} : { memory })}
          t={t}
          {...(onPromptChange === undefined ? {} : { onPromptChange })}
        />
        {promptWas !== undefined && (
          <p className={s.prompt}>
            <Was value={promptWas} t={t} />
          </p>
        )}
      </div>
      <ol className={s.rows}>
        <AutomationWhen
          starts={when}
          value={whenValue}
          said={whenWords}
          asked={asked || whenAsked}
          onUnfinished={said}
          t={t}
          {...(onWhenChange === undefined ? {} : { onChange: onWhenChange })}
          {...(onStartChange === undefined ? {} : { onStart: onStartChange })}
          {...(time === undefined ? {} : { time })}
          {...(onTimeChange === undefined ? {} : { onTimeChange })}
          {...(label === undefined ? {} : { label })}
          {...(labelMatches === undefined ? {} : { labelMatches })}
          {...(onLabelChange === undefined ? {} : { onLabelChange })}
          {...(only === undefined ? {} : { only })}
          {...(wrong === undefined ? {} : { wrong })}
          {...(whenWas === undefined ? {} : { was: whenWas })}
          {...(next === undefined ? {} : { next })}
        />
        <Row
          icon="agents"
          label={t.lead}
          who={picker({ role: 'lead', owner: t.leadOwner })}
          why={leadWas === undefined ? undefined : <Was value={leadWas} t={t} />}
        />
        {review !== undefined && (
          <Row
            icon="check"
            label={t.review}
            who={review.on ? picker({ role: 'review', owner: t.reviewOwner }) : <span className={s.none}>{t.none}</span>}
            why={review.was === undefined ? undefined : <Was value={review.was} t={t} />}
            act={
              review.on
                ? review.onSkip !== undefined && (
                    <LinkButton className={s.skip} onClick={review.onSkip}>
                      {t.skip}
                    </LinkButton>
                  )
                : review.onAdd !== undefined && <LinkButton onClick={review.onAdd}>{t.addReviewer}</LinkButton>
            }
          />
        )}
        <Row
          icon="pr"
          label={t.ends}
          who={
            <Pick label={t.endsMenu} value={endsValue} options={ends} {...(onEndsChange === undefined ? {} : { onChange: onEndsChange })} />
          }
          why={endsWas === undefined ? undefined : <Was value={endsWas} t={t} />}
        />
      </ol>
      {limitsShown && limits !== undefined && (
        <div className={s.limits}>
          <KeyValues
            keyWidth={170}
            items={limits.map(([label, said, was]) => [
              label,
              was === undefined ? (
                said
              ) : (
                <>
                  {said} <Was value={was} t={t} />
                </>
              ),
            ])}
          />
        </div>
      )}
      {!kept && (
        <div className={cx(l.foot, s.foot)}>
          <span className={l.estimate}>
            {stage === 'proposed' ? t.proposed : holds ? t.holds(next ?? null) : t.again}
            {limits !== undefined && limits.length > 0 && (
              <>
                <span className={s.dot} aria-hidden="true">
                  {' · '}
                </span>
                <LinkButton aria-expanded={limitsShown} onClick={() => setLimitsShown(!limitsShown)}>
                  {limitsShown ? t.hideLimits : t.limits}
                </LinkButton>
              </>
            )}
          </span>
          {stage === 'changed' && onUndo !== undefined && (
            <Button variant="quiet" onClick={onUndo} disabled={busy}>
              {t.undo}
            </Button>
          )}
          {stage === 'proposed' && onTryOnce !== undefined && (
            <Button variant="quiet" onClick={once(onTryOnce)} disabled={busy}>
              {t.tryOnce}
            </Button>
          )}
          {stage === 'changed' && holds
            ? onOpen !== undefined && (
                <Button variant="quiet" onClick={onOpen}>
                  {t.open}
                </Button>
              )
            : onTurnOn !== undefined && (
                <Button onClick={once(onTurnOn)} busy={busy}>
                  {stage === 'changed' ? t.update : t.turnOn}
                </Button>
              )}
        </div>
      )}
    </div>
  )
}

/* ---- once it is on: a line ----------------------------------------------------------------- */

export type AutomationNoteText = Words['kit']['coordinator']['automationNote']

export const automationNoteText: AutomationNoteText = words.kit.coordinator.automationNote

export type AutomationNoteProps = RootProps<
  'p',
  {
    name: string
    /** On, paused, or deleted since. */
    state: 'on' | 'paused' | 'deleted'
    /** When it runs next, in words: tomorrow at 9:00. */
    next?: string
    /** Opens it in the project's Automations. */
    onOpen?: () => void
    onTurnOff?: () => void
    onTurnOn?: () => void
    text?: Partial<AutomationNoteText>
  }
>

/** An automation the conversation made, once it is on, paused or deleted: one line, with what can still be done to it. */
export function AutomationNote({ name, state, next, onOpen, onTurnOff, onTurnOn, text, className, ...rest }: AutomationNoteProps) {
  const t = { ...automationNoteText, ...text }
  const named = <b className={cx(s.name, state === 'deleted' && s.gone)}>{name}</b>
  const line = state === 'on' ? t.on(named, next ?? null) : state === 'paused' ? t.paused(named) : t.deleted(named)
  return (
    <p className={cx(s.folded, className)} data-rhythm={Rhythm.Fold} {...rest}>
      <Icon name="automation" size={14} className={s.glyph} />
      <span>{inOrder(line)}</span>
      {state !== 'deleted' && onOpen !== undefined && <LinkButton onClick={onOpen}>{t.open}</LinkButton>}
      {state === 'on' && onTurnOff !== undefined && <LinkButton onClick={onTurnOff}>{t.turnOff}</LinkButton>}
      {state === 'paused' && onTurnOn !== undefined && <LinkButton onClick={onTurnOn}>{t.turnOn}</LinkButton>}
    </p>
  )
}

/* ---- the coordinator asks: resume it, or run it now ----------------------------------------- */

export type AutomationAskText = Words['kit']['coordinator']['automationAsk']

export const automationAskText: AutomationAskText = words.kit.coordinator.automationAsk

export type AutomationAskProps = RootProps<
  'div',
  {
    name: string
    project: string
    /** What the coordinator asks: to resume it, or to run it once now. Both spend, so the person says. */
    ask: 'resume' | 'run'
    /** When it runs, in words: Every weekday at 9:00. */
    schedule: string
    /** The person said yes: it folds to a line. */
    done: boolean
    /** It changed since it was asked, so nothing is: the way to it is offered instead. */
    changed?: boolean
    /** Opens it in the project's Automations. */
    onOpen?: () => void
    onAnswer?: () => void
    /** The answer is on its way. */
    busy?: boolean
    text?: Partial<AutomationAskText>
  }
>

/** The coordinator asking the person to resume an automation or run it now, in its conversation: one button; once said, one line. */
export function AutomationAsk({
  name,
  project,
  ask,
  schedule,
  done,
  changed = false,
  onOpen,
  onAnswer,
  busy = false,
  text,
  className,
  ...rest
}: AutomationAskProps) {
  const t = { ...automationAskText, ...text }
  // Answered here, focus goes on to the line it folds to.
  const [answered, setAnswered] = useState(false)
  if (done)
    return (
      <AskAnswered
        className={className}
        data-rhythm={Rhythm.Fold}
        said={ask === 'resume' ? t.resumed : t.started}
        focusOnMount={answered}
        {...rest}
      >
        <AskNote>
          {name} · {schedule}
        </AskNote>
      </AskAnswered>
    )
  const named = <b>{name}</b>
  return (
    <AskCard
      icon="automation"
      kicker={t.kicker(project)}
      what={inOrder(ask === 'resume' ? t.resume(named) : t.run(named))}
      quiet={changed}
      className={className}
      data-rhythm={Rhythm.Card}
      {...rest}
    >
      <p className={s.askWhen}>{changed ? t.changed : schedule}</p>
      {changed && onOpen !== undefined && (
        <AskFoot>
          <Button variant="quiet" onClick={onOpen}>
            {t.open}
          </Button>
        </AskFoot>
      )}
      {!changed && onAnswer !== undefined && (
        <AskFoot>
          <Button
            variant="signal"
            busy={busy}
            onClick={() => {
              setAnswered(true)
              onAnswer()
            }}
          >
            {ask === 'resume' ? t.resumeButton : t.runButton}
          </Button>
        </AskFoot>
      )}
    </AskCard>
  )
}
