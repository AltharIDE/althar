import { Fragment, useEffect, useId, useRef, useState, type ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { inOrder } from '../../lib/dom/inOrder'
import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Rhythm } from '../../lib/dom/rhythm'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { AskAnswered, AskCard, AskFoot, AskNote } from '../../primitives/Ask/Ask'
import { Button } from '../../primitives/Button/Button'
import { Field, FieldArea, FieldError } from '../../primitives/Field/Field'
import { KeyValues } from '../../primitives/KeyValues/KeyValues'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Menu, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator } from '../../primitives/Menu/Menu'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { Select } from '../../primitives/Select/Select'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import l from '../TaskLaunch/TaskLaunch.module.css'
import s from './AutomationCard.module.css'

/*
 * An automation as one card, the same wherever it shows: in the
 * coordinator's conversation when it proposes or changes one, and on the
 * automation's own page, where it is how you change it. The plan card's own
 * frame, head and foot, with the automation's mark (a turning clock) where a
 * task's card names the task, so it reads at once as not a task. Its rows:
 * when it runs, who leads each run, who reviews it, and what it ends in;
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
  /** The group it is drawn in, under a small heading of this name, the groups in the order they first come; those in none come first, under the menu's own name. */
  group?: string
  /** Picking it asks for a label first, in place under the row, which it is chosen with (`onLabelChange`); the menu never shows it as the one it is on. */
  asks?: 'label'
}

/** Days of the week and a time, as "Another time…" sets them: days as ISO numbers them, 1 for Monday; the time on a 24-hour clock, 09:00. */
export interface AutomationTime {
  days: readonly number[]
  at: string
}

/**
 * A day of every month and a time, as "Monthly…" sets them: a day of the month
 * (1 to 31, or -1 for the last day), or the nth weekday of it (nth 1 to 4, or
 * -1 for the last; weekday as ISO numbers it, 1 for Monday).
 */
export interface AutomationMonth {
  on: { day: number } | { weekday: number; nth: number }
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
    project: string
    /** What each run is asked, as the person would say it to the coordinator. */
    prompt: string
    /**
     * proposed: in the conversation, nothing runs until it is turned on.
     * changed: the coordinator changed it, each old value struck through.
     * kept: on its own page, where it is changed; no kicker, no name, no foot.
     */
    stage: 'proposed' | 'changed' | 'kept'
    /** Changed, and still on: the change holds from its next run (`next`). Otherwise a changed one waits to be turned on again. */
    holds?: boolean
    /** A new prompt, from Edit and Done on its page. Without it, there is no Edit. */
    onPromptChange?: (prompt: string) => void
    /** The prompt is a field from the start, ready to type, each change said at once: a new automation's. */
    writing?: boolean
    /** The prompt being written says nothing, and must: said under its field, which is marked invalid. */
    promptMissing?: boolean
    /** When it runs: the choices, the one it is on, and what it was. */
    when: readonly AutomationChoice[]
    whenValue: string
    onWhenChange?: (value: string) => void
    /** When it runs next, in words: tomorrow at 9:00. */
    next?: string
    whenWas?: string
    /** Days and a time of the person's own, from "Another time…", starting from these. Without it, the menu doesn't offer one. */
    time?: AutomationTime
    onTimeChange?: (time: AutomationTime) => void
    /** A day of the month or the nth weekday of it and a time, from "Monthly…", starting from these. Without it, the menu doesn't offer one. */
    month?: AutomationMonth
    onMonthChange?: (month: AutomationMonth) => void
    /** A note under When, said where the schedule is set: a monthly day some months lack. */
    whenNote?: string
    /** The label a choice that asks for one (`asks`) starts from: the one it is on. */
    label?: string
    /** A choice that asks for a label, chosen with the label set. Without it, the menu doesn't offer those choices. */
    onLabelChange?: (value: string, label: string) => void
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
    /** Its limits, folded out from the foot: each named, then said. */
    limits?: readonly (readonly [string, ReactNode])[]
    onTryOnce?: () => void
    onTurnOn?: () => void
    onUndo?: () => void
    /** Opens it in the project's Automations. */
    onOpen?: () => void
    /** Something it was asked to do is on its way. */
    busy?: boolean
    text?: Partial<AutomationCardText>
  }
>

const DAYS = [1, 2, 3, 4, 5, 6, 7] as const

/** An old value, struck through, said as what it was. */
function Was({ value, t }: { value: string; t: AutomationCardText }) {
  return (
    <s className={s.was}>
      <VisuallyHidden>{t.was} </VisuallyHidden>
      {value}
    </s>
  )
}

/** A row of the card: its mark, its name, who or what, a note, and an action at its end. */
function Row({ icon, label, who, why, act }: { icon: IconName; label: string; who: ReactNode; why?: ReactNode; act?: ReactNode }) {
  return (
    <li className={s.row}>
      <span className={s.rowIcon}>
        <Icon name={icon} size={13} />
      </span>
      <span className={s.label}>{label}</span>
      <span className={s.who}>{who}</span>
      <span className={s.why}>{why}</span>
      <span className={s.act}>{act}</span>
    </li>
  )
}

/** A menu's choices by their group, the groups in the order they first come: those in none first. */
const groupsOf = (options: readonly AutomationChoice[]) => {
  const groups = new Map<string | undefined, AutomationChoice[]>([[undefined, []]])
  for (const option of options) groups.set(option.group, [...(groups.get(option.group) ?? []), option])
  return [...groups].flatMap(([name, choices]) => (choices.length === 0 ? [] : [{ name, choices }]))
}

/**
 * One of a few words, from a menu drawn as the plan card's pickers are; without a way to change it, the words alone.
 * Choices in groups are drawn under a small heading each, apart; one that asks for more, at the end of its group.
 */
function Pick({
  label,
  value,
  options,
  onChange,
  others = [],
  onAsk,
}: {
  label: string
  value: string
  options: readonly AutomationChoice[]
  onChange?: (value: string) => void
  /** Last items that each open something of their own. */
  others?: readonly { readonly label: string; readonly onOpen: () => void }[]
  /** A choice that asks for more was picked: by its value. Without it, those choices aren't offered. */
  onAsk?: (value: string) => void
}) {
  const shown = options.find((option) => option.value === value && option.asks === undefined)?.label ?? value
  // Picking "Another time…", or a choice that asks for more, takes focus on to what it opens, not back to the button.
  const away = useRef(false)
  if (onChange === undefined) return <span className={s.plain}>{shown}</span>
  const opens = (open: () => void) => () => {
    away.current = true
    open()
  }
  return (
    <Menu
      label={label}
      width={320}
      returnFocus={() => {
        const back = !away.current
        away.current = false
        return back
      }}
      trigger={
        <ActionButton className={s.pick} trailingIcon="chevronD">
          {shown}
        </ActionButton>
      }
    >
      {groupsOf(options).map(({ name, choices }, i) => (
        <Fragment key={name ?? ''}>
          {i > 0 && <MenuSeparator />}
          <MenuRadioGroup label={name ?? label} value={value} onChange={onChange}>
            {choices.map((option) =>
              option.asks === undefined ? (
                <MenuRadioItem key={option.value} value={option.value} {...(option.hint === undefined ? {} : { hint: option.hint })}>
                  {option.label}
                </MenuRadioItem>
              ) : (
                onAsk !== undefined && (
                  <MenuItem key={option.value} onSelect={opens(() => onAsk(option.value))}>
                    {option.label}
                  </MenuItem>
                )
              ),
            )}
            {name === undefined &&
              others.map((other) => (
                <MenuItem key={other.label} onSelect={opens(other.onOpen)}>
                  {other.label}
                </MenuItem>
              ))}
          </MenuRadioGroup>
        </Fragment>
      ))}
    </Menu>
  )
}

/** Days and a time of the person's own, set in place under When: a toggle for each day, the time, and Done. */
function AnotherTime({
  start,
  onSet,
  onCancel,
  t,
}: {
  start: AutomationTime
  onSet: (time: AutomationTime) => void
  onCancel: () => void
  t: AutomationCardText
}) {
  const [days, setDays] = useState<readonly number[]>(start.days)
  const [at, setAt] = useState(start.at)
  const [missing, setMissing] = useState(false)
  const [noTime, setNoTime] = useState(false)
  const time = useRef<HTMLInputElement>(null)
  const timeErrorId = useId()
  const first = useRef<HTMLButtonElement>(null)
  const errorId = useId()
  useEffect(() => {
    first.current?.focus()
  }, [])
  const toggle = (day: number) => {
    const next = days.includes(day) ? days.filter((one) => one !== day) : [...days, day].toSorted((a, b) => a - b)
    setDays(next)
    if (next.length > 0) setMissing(false)
  }
  return (
    <li
      className={s.another}
      /* its Escape, not a panel's round it */
      data-own-escape=""
      onKeyDown={(event) => {
        if (event.key !== 'Escape') return
        event.preventDefault()
        event.stopPropagation()
        onCancel()
      }}
    >
      <div role="group" aria-label={t.days} aria-describedby={missing ? errorId : undefined} className={s.days}>
        {DAYS.map((day, i) => (
          <button
            key={day}
            ref={i === 0 ? first : undefined}
            type="button"
            className={s.day}
            aria-pressed={days.includes(day)}
            aria-label={t.dayNames[i]}
            onClick={() => toggle(day)}
          >
            {t.dayShort[i]}
          </button>
        ))}
      </div>
      <span className={s.at} aria-hidden="true">
        {t.at}
      </span>
      <Field
        ref={time}
        type="time"
        aria-label={t.time}
        className={s.time}
        value={at}
        invalid={noTime}
        aria-describedby={noTime ? timeErrorId : undefined}
        onChange={(event) => {
          setAt(event.target.value)
          if (event.target.value !== '') setNoTime(false)
        }}
        required
      />
      <span className={s.anotherEnd}>
        <LinkButton onClick={onCancel}>{t.cancel}</LinkButton>
        <Button
          size="small"
          onClick={() => {
            if (days.length === 0) {
              setMissing(true)
              first.current?.focus()
              return
            }
            if (at === '') {
              setNoTime(true)
              time.current?.focus()
              return
            }
            onSet({ days, at })
          }}
        >
          {t.set}
        </Button>
      </span>
      {missing && (
        <span className={s.anotherError}>
          <FieldError id={errorId}>{t.noDays}</FieldError>
        </span>
      )}
      {noTime && (
        <span className={s.anotherError}>
          <FieldError id={timeErrorId}>{t.noTime}</FieldError>
        </span>
      )}
    </li>
  )
}

/** A day of every month and a time of the person's own, set in place under When: which day, its weekday or number, the time, and Done. */
function AnotherMonth({
  start,
  onSet,
  onCancel,
  t,
}: {
  start: AutomationMonth
  onSet: (month: AutomationMonth) => void
  onCancel: () => void
  t: AutomationCardText
}) {
  const [by, setBy] = useState<'day' | 'weekday'>('day' in start.on ? 'day' : 'weekday')
  const [day, setDay] = useState('day' in start.on ? start.on.day : 1)
  const [nth, setNth] = useState('weekday' in start.on ? start.on.nth : 1)
  const [weekday, setWeekday] = useState('weekday' in start.on ? start.on.weekday : 1)
  const [at, setAt] = useState(start.at)
  // Done on an empty time keeps the editor open, saying why.
  const [missing, setMissing] = useState(false)
  const time = useRef<HTMLInputElement>(null)
  const errorId = useId()
  const first = useRef<HTMLDivElement>(null)
  useEffect(() => {
    first.current?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"]')?.focus()
  }, [])
  const days = [...Array.from({ length: 31 }, (_, i) => i + 1), -1].map((one) => ({ value: String(one), label: t.dayOfMonth(one) }))
  const nths = [1, 2, 3, 4, -1].map((one, i) => ({ value: String(one), label: t.nths[i] ?? '' }))
  const weekdays = t.dayNames.map((label, i) => ({ value: String(i + 1), label }))
  return (
    <li
      className={s.another}
      /* its Escape, not a panel's round it */
      data-own-escape=""
      onKeyDown={(event) => {
        if (event.key !== 'Escape') return
        event.preventDefault()
        event.stopPropagation()
        onCancel()
      }}
    >
      <div ref={first} className={s.monthBy}>
        <Segmented
          className={s.monthSegment}
          label={t.monthBy}
          value={by}
          onChange={setBy}
          options={[
            { value: 'day', label: t.byDay },
            { value: 'weekday', label: t.byWeekday },
          ]}
        />
      </div>
      {by === 'day' ? (
        <Select
          label={t.monthDay}
          variant="filled"
          width={110}
          options={days}
          value={String(day)}
          onChange={(value) => setDay(Number(value))}
        />
      ) : (
        <>
          <Select
            label={t.monthNth}
            variant="filled"
            width={96}
            options={nths}
            value={String(nth)}
            onChange={(value) => setNth(Number(value))}
          />
          <Select
            label={t.monthWeekday}
            variant="filled"
            width={128}
            options={weekdays}
            value={String(weekday)}
            onChange={(value) => setWeekday(Number(value))}
          />
        </>
      )}
      <span className={s.at} aria-hidden="true">
        {t.at}
      </span>
      <Field
        ref={time}
        type="time"
        aria-label={t.time}
        className={s.time}
        value={at}
        invalid={missing}
        aria-describedby={missing ? errorId : undefined}
        onChange={(event) => {
          setAt(event.target.value)
          if (event.target.value !== '') setMissing(false)
        }}
        required
      />
      <span className={s.anotherEnd}>
        <LinkButton onClick={onCancel}>{t.cancel}</LinkButton>
        <Button
          size="small"
          onClick={() => {
            if (at === '') {
              setMissing(true)
              time.current?.focus()
              return
            }
            onSet({ on: by === 'day' ? { day } : { weekday, nth }, at })
          }}
        >
          {t.set}
        </Button>
      </span>
      {missing && (
        <span className={s.anotherError}>
          <FieldError id={errorId}>{t.noTime}</FieldError>
        </span>
      )}
      {by === 'day' && day >= 29 && <span className={s.anotherNote}>{t.shortMonth(day)}</span>}
    </li>
  )
}

/** A label of the person's own, for a choice that asks one, set in place under When: the label, and Done. */
function AnotherLabel({
  start,
  onSet,
  onCancel,
  t,
}: {
  start: string
  onSet: (label: string) => void
  onCancel: () => void
  t: AutomationCardText
}) {
  const [label, setLabel] = useState(start)
  const [missing, setMissing] = useState(false)
  const field = useRef<HTMLInputElement>(null)
  const errorId = useId()
  useEffect(() => {
    field.current?.focus()
  }, [])
  const set = () => {
    if (label.trim() === '') {
      setMissing(true)
      field.current?.focus()
      return
    }
    onSet(label.trim())
  }
  return (
    <li
      className={s.another}
      /* its Escape, not a panel's round it */
      data-own-escape=""
      onKeyDown={(event) => {
        if (event.key !== 'Escape') return
        event.preventDefault()
        event.stopPropagation()
        onCancel()
      }}
    >
      <Field
        ref={field}
        aria-label={t.label}
        placeholder={t.label}
        className={s.labelField}
        value={label}
        maxLength={100}
        invalid={missing}
        aria-describedby={missing ? errorId : undefined}
        onChange={(event) => {
          setLabel(event.target.value)
          if (event.target.value.trim() !== '') setMissing(false)
        }}
        onKeyDown={(event) => {
          if (event.key !== 'Enter') return
          event.preventDefault()
          set()
        }}
      />
      <span className={s.anotherEnd}>
        <LinkButton onClick={onCancel}>{t.cancel}</LinkButton>
        <Button size="small" onClick={set}>
          {t.set}
        </Button>
      </span>
      {missing && (
        <span className={s.anotherError}>
          <FieldError id={errorId}>{t.noLabel}</FieldError>
        </span>
      )}
    </li>
  )
}

/** The prompt: its words, or a field to change them in; one that says nothing where it must is said under its field. */
function Prompt({
  prompt,
  kept,
  writing,
  missing,
  onPromptChange,
  t,
}: {
  prompt: string
  kept: boolean
  writing: boolean
  missing: boolean
  onPromptChange?: (prompt: string) => void
  t: AutomationCardText
}) {
  const [editing, setEditing] = useState(false)
  const [draft, setDraft] = useState(prompt)
  // Done on a blank prompt keeps it open, saying why.
  const [blank, setBlank] = useState(false)
  const field = useRef<HTMLTextAreaElement>(null)
  const edit = useRef<HTMLButtonElement>(null)
  const errorId = useId()
  const was = useRef(editing)
  useEffect(() => {
    if (editing || writing) field.current?.focus()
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
          onChange={(event) => onPromptChange(event.target.value)}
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
              if (draft.trim() !== prompt.trim()) onPromptChange(draft.trim())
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
              setDraft(prompt)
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
  project,
  prompt,
  stage,
  holds = false,
  onPromptChange,
  writing = false,
  promptMissing = false,
  when,
  whenValue,
  onWhenChange,
  next,
  whenWas,
  time,
  onTimeChange,
  month,
  onMonthChange,
  whenNote,
  label,
  onLabelChange,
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
  const [limitsShown, setLimitsShown] = useState(false)
  // What opens in place under When: days and a time, a day of the month, or a label for the choice that asks one, by its value.
  const [another, setAnother] = useState<'time' | 'month' | null>(null)
  const [asking, setAsking] = useState<string | null>(null)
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
            <p className={l.title}>{name}</p>
          </>
        )}
        <Prompt
          prompt={prompt}
          kept={kept}
          writing={writing}
          missing={promptMissing}
          t={t}
          {...(onPromptChange === undefined ? {} : { onPromptChange })}
        />
      </div>
      <ol className={s.rows}>
        <Row
          icon="clock"
          label={t.when}
          who={
            <Pick
              label={t.whenMenu}
              value={whenValue}
              options={when}
              {...(onWhenChange === undefined ? {} : { onChange: onWhenChange })}
              others={[
                ...(onTimeChange === undefined || time === undefined
                  ? []
                  : [
                      {
                        label: t.another,
                        onOpen: () => {
                          setAsking(null)
                          setAnother('time')
                        },
                      },
                    ]),
                ...(onMonthChange === undefined || month === undefined
                  ? []
                  : [
                      {
                        label: t.monthly,
                        onOpen: () => {
                          setAsking(null)
                          setAnother('month')
                        },
                      },
                    ]),
              ]}
              {...(onLabelChange === undefined
                ? {}
                : {
                    onAsk: (value: string) => {
                      setAnother(null)
                      setAsking(value)
                    },
                  })}
            />
          }
          why={
            whenWas !== undefined ? (
              <>
                <Was value={whenWas} t={t} />
                {next !== undefined && (
                  <>
                    {' · '}
                    {t.next(t.untimed(next, when.find((option) => option.value === whenValue)?.label ?? whenValue))}
                  </>
                )}
              </>
            ) : next !== undefined ? (
              t.next(t.untimed(next, when.find((option) => option.value === whenValue)?.label ?? whenValue))
            ) : undefined
          }
        />
        {another === 'time' && time !== undefined && onTimeChange !== undefined && (
          <AnotherTime
            start={time}
            t={t}
            onCancel={() => setAnother(null)}
            onSet={(chosen) => {
              setAnother(null)
              onTimeChange(chosen)
            }}
          />
        )}
        {another === 'month' && month !== undefined && onMonthChange !== undefined && (
          <AnotherMonth
            start={month}
            t={t}
            onCancel={() => setAnother(null)}
            onSet={(chosen) => {
              setAnother(null)
              onMonthChange(chosen)
            }}
          />
        )}
        {whenNote !== undefined && another === null && asking === null && <li className={s.whenNote}>{whenNote}</li>}
        {asking !== null && onLabelChange !== undefined && (
          <AnotherLabel
            start={label ?? ''}
            t={t}
            onCancel={() => setAsking(null)}
            onSet={(chosen) => {
              setAsking(null)
              onLabelChange(asking, chosen)
            }}
          />
        )}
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
          <KeyValues keyWidth={170} items={limits} />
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
            <Button variant="quiet" onClick={onTryOnce} disabled={busy}>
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
                <Button onClick={onTurnOn} busy={busy}>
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
      className={className}
      data-rhythm={Rhythm.Card}
      {...rest}
    >
      <p className={s.askWhen}>{schedule}</p>
      {onAnswer !== undefined && (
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
