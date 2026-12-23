import { type FocusEvent, useEffect, useId, useRef, useState } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { Field, FieldError } from '../../primitives/Field/Field'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { Select } from '../../primitives/Select/Select'
import type { AutomationCardText, AutomationChoice, AutomationMonth, AutomationTime } from './AutomationCard'
import { Pick } from './Pick'
import { Row, Was } from './Row'
import s from './AutomationCard.module.css'

/*
 * When an automation runs, as its card's first rows. When reads as a
 * sentence of two picks: what starts it (On a schedule, A pull request), then
 * which of its times or events (opens, gets new commits), so neither menu is
 * long; an event that asks for a label takes it right after. Only if narrows
 * an event: a line each, a field, how it is compared and what with, all of
 * which must hold.
 *
 * The picks always say what was picked last, though it isn't kept yet: a
 * label not named, or a time being set, holds nothing until it is said, and
 * picking anything else drops it. A line half written isn't kept either, and
 * says what it lacks once it is left.
 */

/** What starts an automation, with its times or events: one of these is picked first, then one of its choices. */
export interface AutomationStart {
  value: string
  label: string
  choices: readonly AutomationChoice[]
  /** Its choices are times: it offers Another time… after them, where the card takes one. */
  timed?: boolean
}

/** What a filter compares, by the consumer's own words for the field and the match. */
export interface AutomationFilter {
  field: string
  match: string
  value: string
}

/** A label an event asks for: how it is compared, and what with. */
export type AutomationLabel = Omit<AutomationFilter, 'field'>

/** How something is compared: contains, is, matches regex. */
export interface AutomationMatch {
  value: string
  label: string
  /** What it takes is a pattern: written in mono, and shown an example. */
  pattern?: string
}

/** What narrows an event: the filters it has, and what one can be. */
export interface AutomationOnly {
  filters: readonly AutomationFilter[]
  /** What of the event can be compared: none, and there is nothing to narrow it by. */
  fields: readonly { value: string; label: string }[]
  matches: readonly AutomationMatch[]
  /** How many it takes. */
  most: number
  /** Every filter that says something, changed. */
  onChange: (filters: readonly AutomationFilter[]) => void
}

export interface AutomationWhenProps {
  starts: readonly AutomationStart[]
  /** The choice it is on, of one of its starts. */
  value: string
  /** The whole of it in words, where it can't be changed. */
  said: string
  onChange?: (value: string) => void
  /** Another start was picked: the consumer says which of its choices it is on from then. */
  onStart?: (start: string) => void
  time?: AutomationTime
  onTimeChange?: (time: AutomationTime) => void
  month?: AutomationMonth
  onMonthChange?: (month: AutomationMonth) => void
  /** A note under When: what the schedule it is on does in a short month. */
  note?: string
  /** The label the choice that asks for one is on. */
  label?: AutomationLabel
  labelMatches?: readonly AutomationMatch[]
  onLabelChange?: (label: AutomationLabel) => void
  only?: AutomationOnly
  /** Why what something is compared with won't do, in a sentence: a pattern that doesn't read. */
  wrong?: (label: AutomationLabel) => string | undefined
  was?: string
  /** When it runs next, in words. */
  next?: string
  /** Something was asked of it while it was half written: each part says what it lacks. */
  asked: boolean
  /** Part of it is half written, so what is kept isn't what it shows. */
  onUnfinished: (unfinished: boolean) => void
  t: AutomationCardText
}

const DAYS = [1, 2, 3, 4, 5, 6, 7] as const

/** Days and a time of the person's own, set in place under When: a toggle for each day, the time, and Done. */
function AnotherTime({
  start,
  asked,
  onSet,
  onCancel,
  t,
}: {
  start: AutomationTime
  asked: boolean
  onSet: (time: AutomationTime) => void
  onCancel: () => void
  t: AutomationCardText
}) {
  const [days, setDays] = useState<readonly number[]>(start.days)
  const [at, setAt] = useState(start.at)
  const [missing, setMissing] = useState(false)
  // Done on an empty time keeps the editor open, saying why.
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
  const said = missing ? t.noDays : asked ? t.unset : undefined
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
      <div role="group" aria-label={t.days} aria-describedby={said === undefined ? undefined : errorId} className={s.days}>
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
        invalid={asked || noTime}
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
      {said !== undefined && (
        <span className={s.whenError}>
          <FieldError id={errorId}>{said}</FieldError>
        </span>
      )}
      {noTime && (
        <span className={s.whenError}>
          <FieldError id={timeErrorId}>{t.noTime}</FieldError>
        </span>
      )}
    </li>
  )
}

/** A day of every month and a time of the person's own, set in place under When: which day, its weekday or number, the time, and Done. */
function AnotherMonth({
  start,
  asked,
  onSet,
  onCancel,
  t,
}: {
  start: AutomationMonth
  asked: boolean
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
        invalid={missing || asked}
        aria-describedby={missing || asked ? errorId : undefined}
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
      {(missing || asked) && (
        <span className={s.whenError}>
          <FieldError id={errorId}>{missing ? t.noTime : t.unset}</FieldError>
        </span>
      )}
      {by === 'day' && day >= 29 && <span className={s.anotherNote}>{t.shortMonth(day)}</span>}
    </li>
  )
}

/** How something is compared, then what with: kept as the match changes, and once the field is left or Enter is pressed. */
function Compared({
  compared,
  matches,
  name,
  placeholder,
  longest,
  invalid,
  errorId,
  focus,
  onDraft,
  onKeep,
  onLeave,
  t,
}: {
  compared: AutomationLabel
  matches: readonly AutomationMatch[]
  /** The field's name: Label, or the filter's own. */
  name: string
  placeholder: string
  /** How long what it is compared with may be. */
  longest: number
  invalid: boolean
  errorId: string
  /** It was just asked for: it takes focus. */
  focus: boolean
  onDraft: (compared: AutomationLabel) => void
  onKeep: (compared: AutomationLabel) => void
  /** The field was left for something else on the page. */
  onLeave: () => void
  t: AutomationCardText
}) {
  const field = useRef<HTMLInputElement>(null)
  const line = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    if (focus) field.current?.focus()
  }, [focus])
  const pattern = matches.find((match) => match.value === compared.match)?.pattern
  return (
    <span ref={line} className={s.compared}>
      <Select
        variant="filled"
        className={s.match}
        label={t.compared(name)}
        value={compared.match}
        options={matches}
        onChange={(match) => onKeep({ ...compared, match })}
      />
      <Field
        ref={field}
        aria-label={name}
        placeholder={pattern ?? placeholder}
        className={cx(s.value, pattern !== undefined && s.pattern)}
        value={compared.value}
        maxLength={longest}
        spellCheck={false}
        invalid={invalid}
        aria-describedby={invalid ? errorId : undefined}
        onChange={(event) => onDraft({ ...compared, value: event.target.value })}
        onBlur={(event: FocusEvent<HTMLInputElement>) => {
          onKeep(compared)
          if (!(line.current?.contains(event.relatedTarget) ?? false)) onLeave()
        }}
        onKeyDown={(event) => {
          if (event.key !== 'Enter') return
          event.preventDefault()
          onKeep(compared)
          onLeave()
        }}
      />
    </span>
  )
}

/** A filter being written: what it says so far, and whether it was left as it is. */
interface Line {
  readonly id: number
  readonly filter: AutomationFilter
  readonly left: boolean
}

const saying = (filters: readonly AutomationFilter[]) => JSON.stringify(filters.map(({ field, match, value }) => [field, match, value]))

/**
 * The filters as they are written: those kept, and a line half written beside them. What they are changed to elsewhere,
 * or as another event is picked, takes their place.
 */
const useLines = (only: AutomationOnly | undefined, on: string, wrong: (line: AutomationLabel) => string | undefined) => {
  const filters = only?.filters ?? []
  const said = `${on} ${saying(filters)}`
  const ids = useRef(0)
  const linesOf = (from: readonly AutomationFilter[], first: number) => from.map((filter, i) => ({ id: first + i, filter, left: true }))
  const [held, setHeld] = useState(() => ({ on, said, lines: linesOf(filters, -filters.length) as readonly Line[] }))
  const lacks = ({ filter }: Line) => wrong(filter)
  const kept = (lines: readonly Line[]) =>
    lines.filter((line) => lacks(line) === undefined).map(({ filter }) => ({ ...filter, value: filter.value.trim() }))
  let lines = held.lines
  if (held.said !== said) {
    // Kept as they were written, they stay as they are, a half written one too; changed by another, they are read again.
    if (held.on !== on || saying(kept(lines)) !== saying(filters)) lines = linesOf(filters, -filters.length)
    setHeld({ on, said, lines })
  }
  const write = (next: readonly Line[], keep: boolean) => {
    setHeld({ on, said, lines: next })
    // One half written over what was kept leaves that as it was: nothing widens it but taking it away.
    if (
      keep &&
      only !== undefined &&
      next.every((line) => lacks(line) === undefined || !line.left) &&
      saying(kept(next)) !== saying(filters)
    )
      only.onChange(kept(next))
  }
  return {
    lines,
    lacks,
    add: (field: string, match: string) =>
      write([...lines, { id: ++ids.current, filter: { field, match, value: '' }, left: false }], false),
    set: (id: number, filter: AutomationFilter, keep: boolean) =>
      write(
        lines.map((line) => (line.id === id ? { ...line, filter } : line)),
        keep && wrong(filter) === undefined,
      ),
    leave: (id: number) =>
      setHeld((was) => ({ ...was, lines: was.lines.map((line) => (line.id === id ? { ...line, left: true } : line)) })),
    remove: (id: number) =>
      write(
        lines.filter((line) => line.id !== id),
        true,
      ),
  }
}

/** What narrows the event: none yet, with the way to add one; or a line for each. */
function OnlyIf({
  only,
  model,
  asked,
  t,
}: {
  only: AutomationOnly
  model: ReturnType<typeof useLines>
  asked: boolean
  t: AutomationCardText
}) {
  const id = useId()
  const [added, setAdded] = useState(false)
  const { lines, lacks } = model
  const add = () => {
    setAdded(true)
    // Another field than those compared already, where there is one.
    const field = only.fields.find((one) => !lines.some((line) => line.filter.field === one.value)) ?? only.fields[0]
    const match = only.matches[0]
    if (field !== undefined && match !== undefined) model.add(field.value, match.value)
  }
  const addition = lines.length < only.most && <LinkButton onClick={add}>{t.addFilter}</LinkButton>
  if (lines.length === 0) return <Row icon="filter" label={t.only} who={<span className={s.none}>{t.anything}</span>} act={addition} />
  return (
    <>
      {lines.map((line, i) => {
        const error = asked || line.left ? lacks(line) : undefined
        const name = only.fields.find((field) => field.value === line.filter.field)?.label ?? line.filter.field
        return (
          <li key={line.id} className={cx(s.row, s.filter)}>
            <span className={s.rowIcon}>{i === 0 && <Icon name="filter" size={13} />}</span>
            <span className={i === 0 ? s.label : s.and}>{i === 0 ? t.only : t.and}</span>
            <span className={s.who}>
              <Select
                variant="filled"
                className={s.field}
                label={t.field}
                value={line.filter.field}
                options={only.fields}
                onChange={(field) => model.set(line.id, { ...line.filter, field }, true)}
              />
              <Compared
                compared={line.filter}
                matches={only.matches}
                name={name}
                placeholder={t.filterText}
                longest={200}
                invalid={error !== undefined}
                errorId={`${id}-${line.id}`}
                focus={added && line.id > 0 && i === lines.length - 1}
                onDraft={(compared) => model.set(line.id, { ...line.filter, ...compared }, false)}
                onKeep={(compared) => model.set(line.id, { ...line.filter, ...compared }, true)}
                onLeave={() => model.leave(line.id)}
                t={t}
              />
              <IconButton icon="close" size="small" label={t.removeFilter(name)} onClick={() => model.remove(line.id)} />
            </span>
            {error !== undefined && (
              <span className={s.filterError}>
                <FieldError id={`${id}-${line.id}`}>{error}</FieldError>
              </span>
            )}
          </li>
        )
      })}
      {addition !== false && <li className={cx(s.row, s.filter, s.addition)}>{addition}</li>}
    </>
  )
}

const BLANK: AutomationLabel = { match: 'is', value: '' }

export function AutomationWhen({
  starts,
  value,
  said,
  onChange,
  onStart,
  time,
  onTimeChange,
  month,
  onMonthChange,
  note: scheduleNote,
  label,
  labelMatches = [],
  onLabelChange,
  only,
  wrong,
  was,
  next,
  asked,
  onUnfinished,
  t,
}: AutomationWhenProps) {
  // What was picked and isn't kept yet: a time being set, or the choice that asks for a label, until it has one.
  const [pending, setPending] = useState<'time' | 'month' | { readonly asks: string } | null>(null)
  if (typeof pending === 'object' && pending !== null && pending.asks === value) setPending(null)
  const asks = typeof pending === 'object' && pending !== null && pending.asks !== value ? pending.asks : null
  const settingTime = pending === 'time' && time !== undefined && onTimeChange !== undefined
  const settingMonth = pending === 'month' && month !== undefined && onMonthChange !== undefined
  const setting = settingTime || settingMonth
  const on = asks ?? value

  // A label as it is written: what is kept, until it is changed here, or elsewhere.
  const keptLabel = asks === null ? (label ?? BLANK) : BLANK
  const labelSaid = JSON.stringify([on, asks === null, keptLabel])
  const [held, setHeld] = useState({ said: labelSaid, draft: keptLabel, left: false })
  if (held.said !== labelSaid) setHeld({ said: labelSaid, draft: keptLabel, left: false })
  const drafted = held.said === labelSaid ? held : { said: labelSaid, draft: keptLabel, left: false }

  const lacks = (compared: AutomationLabel) => (compared.value.trim() === '' ? t.noFilter : wrong?.(compared))
  const model = useLines(asks === null ? only : undefined, on, lacks)

  const start = starts.find((one) => one.choices.some((choice) => choice.value === on)) ?? starts[0]
  const choice = start?.choices.find((one) => one.value === on)
  const labelled = choice?.asks === 'label' && onLabelChange !== undefined
  const labelLacks = !labelled ? undefined : drafted.draft.value.trim() === '' ? t.noLabel : wrong?.(drafted.draft)
  const labelError = asked || drafted.left ? labelLacks : undefined
  const errorId = useId()

  const unfinished = setting || labelLacks !== undefined || model.lines.some((line) => model.lacks(line) !== undefined)
  useEffect(() => {
    onUnfinished(unfinished)
  }, [unfinished, onUnfinished])

  // Changed, it says what it was, and still when it first runs on the new one.
  const coming = next === undefined ? undefined : t.next(t.untimed(next, said))
  const note =
    was === undefined ? (
      coming
    ) : (
      <>
        <Was value={was} t={t} />
        {coming !== undefined && ` · ${coming}`}
      </>
    )
  const short = scheduleNote === undefined ? undefined : <li className={s.whenNote}>{scheduleNote}</li>
  if (onChange === undefined || start === undefined)
    return (
      <>
        <Row icon="clock" label={t.when} who={<span className={s.plain}>{said}</span>} why={note} />
        {short}
      </>
    )

  const keepLabel = (compared: AutomationLabel) => {
    setHeld({ ...drafted, draft: compared })
    const changed = { ...compared, value: compared.value.trim() }
    if (lacks(changed) !== undefined || JSON.stringify(changed) === JSON.stringify(keptLabel)) return
    onLabelChange?.(changed)
  }
  // A schedule's times end in two of the person's own: days and a time, or a day of the month.
  const others = [
    ...(start.timed === true && time !== undefined && onTimeChange !== undefined
      ? [{ label: t.another, onOpen: () => setPending('time') }]
      : []),
    ...(start.timed === true && month !== undefined && onMonthChange !== undefined
      ? [{ label: t.monthly, onOpen: () => setPending('month') }]
      : []),
  ]
  return (
    <>
      <li
        className={cx(s.row, s.whenRow)}
        {...(asks === null
          ? {}
          : {
              /* its Escape, not a panel's round it: what was picked is dropped */
              'data-own-escape': '',
              onKeyDown: (event) => {
                if (event.key !== 'Escape' || !(event.target instanceof HTMLInputElement)) return
                event.preventDefault()
                event.stopPropagation()
                setPending(null)
              },
            })}
      >
        <span className={s.rowIcon}>
          <Icon name="clock" size={13} />
        </span>
        <span className={s.label}>{t.when}</span>
        <span className={s.who}>
          {onStart !== undefined && starts.length > 1 && (
            <Pick
              label={t.startMenu}
              value={start.value}
              options={starts}
              onChange={(picked) => {
                setPending(null)
                if (picked !== start.value) onStart(picked)
              }}
            />
          )}
          <Pick
            label={t.whenMenu}
            value={setting ? '' : on}
            {...(setting ? { shown: settingMonth ? t.monthly : t.another } : {})}
            options={start.choices}
            onChange={(picked) => {
              const asking = start.choices.find((one) => one.value === picked)?.asks !== undefined && picked !== value
              setPending(asking ? { asks: picked } : null)
              if (!asking && picked !== value) onChange(picked)
            }}
            others={others}
          />
          {labelled && (
            <Compared
              compared={drafted.draft}
              matches={labelMatches}
              name={t.label}
              placeholder={t.label}
              longest={100}
              invalid={labelError !== undefined}
              errorId={errorId}
              focus={asks !== null}
              onDraft={(draft) => setHeld({ ...drafted, draft })}
              onKeep={keepLabel}
              onLeave={() => setHeld((was) => ({ ...was, left: true }))}
              t={t}
            />
          )}
        </span>
        {/* When it runs next is of what is kept, not of what is being picked. */}
        <span className={s.why}>{asks === null && !setting ? note : undefined}</span>
        {labelError !== undefined && (
          <span className={s.filterError}>
            <FieldError id={errorId}>{labelError}</FieldError>
          </span>
        )}
      </li>
      {asks === null && !setting && short}
      {settingTime && (
        <AnotherTime
          start={time}
          asked={asked}
          t={t}
          onCancel={() => setPending(null)}
          onSet={(chosen) => {
            setPending(null)
            onTimeChange(chosen)
          }}
        />
      )}
      {settingMonth && (
        <AnotherMonth
          start={month}
          asked={asked}
          t={t}
          onCancel={() => setPending(null)}
          onSet={(chosen) => {
            setPending(null)
            onMonthChange(chosen)
          }}
        />
      )}
      {asks === null && only !== undefined && only.fields.length > 0 && <OnlyIf only={only} model={model} asked={asked} t={t} />}
    </>
  )
}
