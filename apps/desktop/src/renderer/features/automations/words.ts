import { datesIn, words } from '@althar/words'
import {
  type AutomationDefinition,
  type AutomationEvent,
  type AutomationRun,
  type AutomationStep,
  type AutomationWork,
  BRANCH_EVENTS,
  EventFilter,
  type EventSubject,
  FILTER_MATCHES,
  FILTERS_MOST,
  type FilterField,
  type FilterMatch,
  fieldsOf,
  filtersOf,
  type HeardAutomationDefinition,
  type HeardAutomationSummary,
  type HeardSchedule,
  ISSUE_EVENTS,
  isKnownSchedule,
  isTimed,
  type Nth,
  LABEL_MATCHES,
  narrowed,
  patternOf,
  PULL_REQUEST_EVENTS,
  type Schedule,
  scheduleWords,
  shortMonthsApply,
  subjectOf,
  type TimedSchedule,
  type Weekday,
} from '@althar/contracts'
import {
  type AutomationChoice,
  type AutomationFilter,
  type AutomationLabel,
  type AutomationMatch,
  type AutomationMonth,
  type AutomationOnly,
  type AutomationStart,
  automationCardText,
} from '@althar/ui/coordinator'
import { Option, Schema } from 'effect'
import { AutomationRunState } from '@althar/ui/foundations'
import type { AutomationTone, AutomationTrigger } from '@althar/ui/screens'

import { device } from '../../shared/words/device'

/*
 * What every part says about an automation, the same wherever it shows: when
 * it can run and what it can end in, as the card's menus offer them; when it
 * runs next and when each run was, as the person reads a clock, or that it
 * runs as something happens to a pull request, the default branch or an
 * issue; what came of each run; where it stands; and its limits, in words. A
 * run on an event, narrowed by the filters on it, is a task of its own, or, on a pull request's, a review of
 * that one. A schedule of a kind a newer workspace has, which this window
 * doesn't know, is said as a newer kind, and nothing of its automation is
 * changed here.
 */

export const text = {
  ...words.app.projects.automationWords,
  missed: words.app.projects.automationWords.missed(device.the),
  endNone: words.app.projects.automationWords.endNone(device.this),
  asleep: words.app.projects.automationWords.asleep(device.the),
}

/* ---- when it runs ------------------------------------------------------------------- */

const WEEKDAYS: ReadonlyArray<Weekday> = [1, 2, 3, 4, 5]
const EVERY_DAY: ReadonlyArray<Weekday> = [1, 2, 3, 4, 5, 6, 7]

/** The times the When menu offers, each by a word of its own and in the words it shows. */
export const PRESETS: ReadonlyArray<{ readonly value: string; readonly label: string; readonly schedule: Schedule }> = [
  { value: 'weekdays', label: text.presets.weekdays, schedule: { every: 'week', days: WEEKDAYS, at: '09:00' } },
  { value: 'daily', label: text.presets.daily, schedule: { every: 'week', days: EVERY_DAY, at: '09:00' } },
  { value: 'monday', label: text.presets.monday, schedule: { every: 'week', days: [1], at: '09:00' } },
  { value: 'friday', label: text.presets.friday, schedule: { every: 'week', days: [5], at: '16:00' } },
  { value: 'nightly', label: text.presets.nightly, schedule: { every: 'week', days: EVERY_DAY, at: '02:00' } },
  { value: 'hourly', label: text.presets.hourly, schedule: { every: 'hour', minute: 0 } },
]

/** A schedule a new automation starts on: every weekday at 9:00. */
export const FIRST_SCHEDULE: Schedule = { every: 'week', days: WEEKDAYS, at: '09:00' }

/** What each run of a new automation does: a task of its own, ending on this computer, with no reviewer. */
export const FIRST_WORK: AutomationWork = { kind: 'task', review: null, end: null }

/** An event that is all its schedule says. */
type PlainEvent = Exclude<AutomationEvent, 'issueLabeled'>

const isPlain = (event: AutomationEvent): event is PlainEvent => event !== 'issueLabeled'

/** On an issue as it comes to have a label: the one named, or as it is compared. */
export const labelledOf = (label: AutomationLabel): Schedule => {
  const match = LABEL_MATCHES.find((one) => one === label.match) ?? 'is'
  return { every: 'issueLabeled', label: label.value.trim(), ...(match === 'is' ? {} : { match }) }
}

/** The label an issue comes to have, and how it is compared, on one that runs as one does: none on any other. */
export const labelOf = (schedule: HeardSchedule): AutomationLabel | undefined =>
  schedule.every === 'issueLabeled' ? { match: schedule.match ?? 'is', value: schedule.label } : undefined

/** What an event happens to, or a time: what When picks first. */
export type Start = EventSubject | 'time'

/** What starts one on a schedule, as When picks it. One it doesn't know, a time. */
export const startedBy = (schedule: HeardSchedule): Start =>
  isKnownSchedule(schedule) && !isTimed(schedule) ? subjectOf(schedule.every) : 'time'

const EVENTS = { pullRequest: PULL_REQUEST_EVENTS, branch: BRANCH_EVENTS, issue: ISSUE_EVENTS } as const satisfies Record<
  EventSubject,
  ReadonlyArray<AutomationEvent>
>

/** The events that are all their schedule says, short of what narrows them: labelled needs its label. */
const PLAIN = [...PULL_REQUEST_EVENTS, ...BRANCH_EVENTS, ...ISSUE_EVENTS].filter(isPlain)

/** What starts it, by what an event happens to, as the kit's marks show it. */
const TRIGGERS = { time: 'time', pullRequest: 'pullRequests', branch: 'branch', issue: 'issues' } as const satisfies Record<
  Start,
  AutomationTrigger
>

/** It runs as something happens, not at a time. */
export const comesIn = (schedule: HeardSchedule): boolean => isKnownSchedule(schedule) && !isTimed(schedule)

/** What starts it, as the kit's marks show it: a time, or what an event happens to. One it doesn't know, a time. */
export const triggerOf = (schedule: HeardSchedule): AutomationTrigger => TRIGGERS[startedBy(schedule)]

/** Its runs can be reviews: at a time, of each new pull request; as something happens to a pull request, of that one. On the default branch or an issue, only a task. */
export const reviewsOn = (schedule: HeardSchedule): boolean => !comesIn(schedule) || triggerOf(schedule) === 'pullRequests'

/** A review's choices hold, of which pull requests it reviews and whether again on new pushes: at a time, or as each opens. */
export const scopedOn = (schedule: HeardSchedule): boolean => !comesIn(schedule) || schedule.every === 'pullRequestOpened'

/** What each run does once on a schedule: a review where it can be one, with its choices where they hold; else a new one's task. */
export const workOn = (schedule: Schedule, work: AutomationWork): AutomationWork =>
  work.kind !== 'review' ? work : !reviewsOn(schedule) ? FIRST_WORK : scopedOn(schedule) ? work : { kind: 'review' }

/** What an event's schedule says beside its kind: its label and its filters. */
const saidOf = (schedule: HeardSchedule) => JSON.stringify([labelOf(schedule), filtersOf(schedule)])

/**
 * One schedule is the other: the same days, in any order, at the same time, the same day of every month, the same minute of every
 * hour, or the same event, with the same label and filters. Two this window doesn't know it can't tell apart, so it takes them as the same.
 */
export const sameSchedule = (a: HeardSchedule, b: HeardSchedule): boolean => {
  if (!isKnownSchedule(a) || !isKnownSchedule(b) || !isTimed(a) || !isTimed(b)) return a.every === b.every && saidOf(a) === saidOf(b)
  if (a.every === 'hour') return b.every === 'hour' && a.minute === b.minute
  if (b.every === 'hour') return false
  if (a.every === 'month') return b.every === 'month' && a.at === b.at && JSON.stringify(a.on) === JSON.stringify(b.on)
  if (b.every === 'month') return false
  const days = (days: ReadonlyArray<Weekday>) => [...new Set(days)].toSorted((x, y) => x - y).join()
  return a.at === b.at && days(a.days) === days(b.days)
}

/** The value of the choice a schedule is: a preset's, an event's, or its own time. */
export const whenValueOf = (schedule: HeardSchedule): string =>
  isKnownSchedule(schedule) && !isTimed(schedule)
    ? schedule.every
    : (PRESETS.find((choice) => sameSchedule(choice.schedule, schedule))?.value ?? 'own')

/** When it runs, in words: as the menu says a preset (Every night at 2:00), or else as the coordinator says it; one it doesn't know, as a newer kind. */
export const whenWords = (schedule: HeardSchedule): string =>
  isKnownSchedule(schedule)
    ? (PRESETS.find((choice) => sameSchedule(choice.schedule, schedule))?.label ?? scheduleWords(schedule))
    : text.unknownSchedule

/** What can start it, each with its choices: the times, with the one it is on where it is none of them; and each event, under what it happens to. */
export const whenStarts = (schedule: HeardSchedule): ReadonlyArray<AutomationStart> => {
  const eventsOf = (subject: EventSubject): AutomationStart => ({
    value: subject,
    label: text.starts[subject],
    choices: EVENTS[subject].map((every) => ({ value: every, label: text.events[every], ...(isPlain(every) ? {} : { asks: 'label' }) })),
  })
  return [
    {
      value: 'time',
      label: text.starts.time,
      timed: true,
      choices: [
        ...PRESETS.map(({ value, label }) => ({ value, label })),
        ...(whenValueOf(schedule) === 'own' ? [{ value: 'own', label: whenWords(schedule) }] : []),
      ],
    },
    eventsOf('pullRequest'),
    eventsOf('branch'),
    eventsOf('issue'),
  ]
}

const matchOf = (value: FilterMatch): AutomationMatch => ({
  value,
  label: text.matches[value],
  ...(value === 'matches' ? { pattern: text.pattern } : {}),
})

const FILTER_CHOICES = FILTER_MATCHES.map(matchOf)

/** How the label an issue comes to have can be compared. */
export const LABEL_CHOICES = LABEL_MATCHES.map(matchOf)

/** Why what a filter or a label is compared with won't do: a pattern that doesn't read as one. */
export const wrongOf = ({ match, value }: AutomationLabel): string | undefined =>
  match === 'matches' && patternOf(value.trim()) === null ? text.badPattern : undefined

const filterOf = Schema.decodeUnknownOption(EventFilter)

/** What narrows the event it runs on, and what one can be, each change the schedule again: nothing for a time. */
export const onlyOf = (schedule: Schedule, change: (schedule: Schedule) => void): AutomationOnly | undefined =>
  isTimed(schedule)
    ? undefined
    : {
        filters: filtersOf(schedule),
        fields: fieldsOf(schedule.every).map((value: FilterField) => ({ value, label: text.fields[value] })),
        matches: FILTER_CHOICES,
        most: FILTERS_MOST,
        onChange: (filters: ReadonlyArray<AutomationFilter>) =>
          change(
            narrowed(
              schedule,
              filters.flatMap((filter) => Option.toArray(filterOf(filter))),
            ),
          ),
      }

/** Its definition as the window sends it back, whole: none on a schedule it doesn't know, which a change would put another in place of. */
export const knownDefinition = (definition: HeardAutomationDefinition): AutomationDefinition | null => {
  const { schedule } = definition
  return isKnownSchedule(schedule) ? { ...definition, schedule } : null
}

/** The schedule a choice is: a preset's; an event's, narrowed as the one it is on where it can be; or the one it is on. */
export const scheduleOf = (value: string, current: Schedule): Schedule => {
  const event = PLAIN.find((every) => every === value)
  return event === undefined
    ? (PRESETS.find((choice) => choice.value === value)?.schedule ?? current)
    : narrowed({ every: event }, filtersOf(current))
}

/** The schedule a start begins on: a new automation's time, or the first of its events. */
export const firstOf = (start: string): Schedule =>
  start === 'pullRequest' || start === 'branch' || start === 'issue' ? { every: EVENTS[start][0] } : FIRST_SCHEDULE

/** Days and a time to start "Another time…" from: the schedule's own, or every weekday at 9:00 (at its time, for a monthly one) for one every hour or on an event. */
export const timeOf = (schedule: Schedule): { readonly days: ReadonlyArray<number>; readonly at: string } =>
  schedule.every === 'week'
    ? { days: schedule.days, at: schedule.at }
    : { days: WEEKDAYS, at: schedule.every === 'month' ? schedule.at : '09:00' }

/** A day of the month and a time to start "Monthly…" from: the schedule's own, or the first Monday at 9:00 (at its time, for a weekly one). */
export const monthOf = (schedule: Schedule): AutomationMonth =>
  schedule.every === 'month'
    ? { on: schedule.on, at: schedule.at }
    : { on: { weekday: 1, nth: 1 }, at: schedule.every === 'week' ? schedule.at : '09:00' }

const isNth = (nth: number): nth is Nth => nth === 1 || nth === 2 || nth === 3 || nth === 4 || nth === -1

/** A schedule from a day of the month, or the nth weekday of it, and a time of the person's own. */
export const monthlyOf = (month: AutomationMonth, current: Schedule): Schedule => {
  const { on } = month
  if ('day' in on)
    return on.day === -1 || (Number.isInteger(on.day) && on.day >= 1 && on.day <= 31)
      ? { every: 'month', on: { day: on.day }, at: month.at }
      : current
  return isWeekday(on.weekday) && isNth(on.nth) ? { every: 'month', on: { weekday: on.weekday, nth: on.nth }, at: month.at } : current
}

/** What a monthly day some months lack says where the schedule is set: "A month without a 31st runs on its last day." */
export const whenNoteOf = (schedule: HeardSchedule): string | undefined =>
  isKnownSchedule(schedule) && shortMonthsApply(schedule) && schedule.every === 'month' && 'day' in schedule.on
    ? automationCardText.shortMonth(schedule.on.day)
    : undefined

const isWeekday = (day: number): day is Weekday => Number.isInteger(day) && day >= 1 && day <= 7

/** A schedule from days and a time of the person's own. */
export const weeklyOf = (time: { readonly days: ReadonlyArray<number>; readonly at: string }): Schedule => ({
  every: 'week',
  days: time.days.filter(isWeekday),
  at: time.at,
})

/** The ISO day of a date, 1 for Monday. */
const isoDay = (at: Date) => ((at.getDay() + 6) % 7) + 1

/**
 * When a schedule comes next after `now`, in this computer's zone, as the
 * window works it out where the runtime hasn't said: for a card not turned
 * on yet. The runtime staggers a run a few minutes after it; this is the
 * time its rule says.
 */
export const nextSlot = (schedule: TimedSchedule, now: Date = new Date()): Date => {
  if (schedule.every === 'hour') {
    const at = new Date(now)
    at.setSeconds(0, 0)
    at.setMinutes(schedule.minute)
    if (at <= now) at.setHours(at.getHours() + 1)
    return at
  }
  const [hours = 0, minutes = 0] = schedule.at.split(':').map(Number)
  if (schedule.every === 'month') {
    const { on } = schedule
    for (let ahead = 0; ahead <= 1; ahead++) {
      const first = new Date(now.getFullYear(), now.getMonth() + ahead, 1, hours, minutes)
      const last = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate()
      const day =
        'day' in on
          ? on.day === -1
            ? last
            : Math.min(on.day, last)
          : on.nth === -1
            ? last - ((isoDay(new Date(first.getFullYear(), first.getMonth(), last)) - on.weekday + 7) % 7)
            : 1 + ((on.weekday - isoDay(first) + 7) % 7) + (on.nth - 1) * 7
      const at = new Date(first.getFullYear(), first.getMonth(), day, hours, minutes)
      if (at > now) return at
    }
    return now
  }
  for (let ahead = 0; ahead <= 7; ahead++) {
    const at = new Date(now)
    at.setDate(at.getDate() + ahead)
    at.setHours(hours, minutes, 0, 0)
    if (at > now && schedule.days.includes(isoDay(at) as Weekday)) return at
  }
  return now
}

/**
 * The next run once the schedule changes, shown before the runtime says it: the
 * date the new schedule gives, where the old one gave a date and the schedule
 * is another. Where nothing was due (paused), nothing is.
 */
export const nextAtAfter = (nextAt: string | null, before: HeardSchedule, after: HeardSchedule, now: Date = new Date()): string | null =>
  nextAt === null || sameSchedule(before, after) || !isKnownSchedule(after)
    ? nextAt
    : // One on an event has no time of its own to come.
      isTimed(after)
      ? nextSlot(after, now).toISOString()
      : null

/* ---- times, as a clock says them --------------------------------------------------------- */

/** A time on a 24-hour clock, as the schedules say it: 9:00, 22:30. */
const clockOf = (at: Date) => `${at.getHours()}:${String(at.getMinutes()).padStart(2, '0')}`

const DAY = 24 * 60 * 60 * 1000

const dayOf = (at: Date) => {
  const day = new Date(at)
  day.setHours(0, 0, 0, 0)
  return day
}

/** How many days `at` is after `now`'s day: 0 today, 1 tomorrow, -1 yesterday. */
const daysFrom = (now: Date, at: Date) => Math.round((dayOf(at).getTime() - dayOf(now).getTime()) / DAY)

/** A day ahead: today, tonight, tomorrow, a day of the week, or the date. */
const dayAhead = (at: Date, now: Date) => {
  const days = daysFrom(now, at)
  if (days === 0) return { kind: at.getHours() >= 18 ? ('tonight' as const) : ('today' as const) }
  if (days === 1 && at.getHours() < 5) return { kind: 'tonight' as const }
  if (days === 1) return { kind: 'tomorrow' as const }
  if (days > 1 && days < 7) return { kind: 'weekday' as const, day: at.toLocaleDateString(datesIn, { weekday: 'long' }) }
  return { kind: 'date' as const, date: at.toLocaleDateString(datesIn, { day: 'numeric', month: 'short' }) }
}

/** When it runs next, read in a sentence: tomorrow at 9:00, tonight at 2:00, on Friday at 16:00. */
export const nextWords = (iso: string | Date, now: Date = new Date()): string => {
  const at = new Date(iso)
  return text.nextAt(dayAhead(at, now), clockOf(at))
}

/** When it runs next, as a card says it at its right: Next tomorrow 9:00. */
export const nextShort = (iso: string, now: Date = new Date()): string => {
  const at = new Date(iso)
  return text.next(dayAhead(at, now), clockOf(at))
}

/** When a run was: Today 9:00, Yesterday 9:00, Mon 2:00, or the date. */
export const runAt = (iso: string, now: Date = new Date()): string => {
  const at = new Date(iso)
  const days = daysFrom(now, at)
  if (days === 0) return text.ranToday(clockOf(at))
  if (days === -1) return text.ranYesterday(clockOf(at))
  const day =
    days < 0 && days > -7
      ? at.toLocaleDateString(datesIn, { weekday: 'short' })
      : at.toLocaleDateString(datesIn, { day: 'numeric', month: 'short' })
  return text.ranOn(day, clockOf(at))
}

/* ---- what came of a run ----------------------------------------------------------------- */

/** A run's state, as the kit's marks take it. */
export const runStateOf = (state: AutomationRun['state']): AutomationRunState => {
  switch (state) {
    case 'starting':
      return AutomationRunState.Starting
    case 'running':
      return AutomationRunState.Running
    case 'made':
      return AutomationRunState.Made
    case 'nothing':
      return AutomationRunState.Nothing
    case 'failed':
      return AutomationRunState.Failed
    case 'missed':
      return AutomationRunState.Missed
    case 'skipped':
      return AutomationRunState.Skipped
  }
}

/** What came of a run, in a line: what it made, what it found, why it was skipped, missed or failed. */
export const runWords = (run: AutomationRun): string => {
  const what = run.subject ?? run.task?.title ?? null
  switch (run.state) {
    case 'made':
      // A review run's listing has no task of its own: it says what its reviews don't.
      // A run that went to another plan says so after what it made.
      return what === null ? (run.reason ?? text.made) : run.reason === null ? what : `${what} · ${run.reason}`
    case 'nothing':
      return run.reason ?? text.nothing
    case 'failed':
      return run.reason ?? text.failed
    case 'missed':
      return run.reason ?? text.missed
    case 'skipped':
      return run.reason ?? text.skipped
    case 'running':
      if (run.task?.needsYou) return what === null ? text.needsYou : text.needsYouOn(what)
      return what === null ? text.running : text.runningOn(what)
    case 'starting':
      return text.starting
  }
}

/** A run as the kit's marks show it. */
export const markOf = (run: AutomationRun, now: Date = new Date()) => ({
  id: run.id,
  state: live(run) && run.task?.needsYou ? AutomationRunState.NeedsYou : runStateOf(run.state),
  at: runAt(run.at, now),
  words: runWords(run),
})

/* ---- where it stands -------------------------------------------------------------------- */

const live = (run: AutomationRun | undefined) => run?.state === 'running' || run?.state === 'starting'

/** A run remains under way even after a later scheduled slot was skipped. */
export const activeRun = (runs: ReadonlyArray<AutomationRun>) => runs.find(live)

/** When a run under way started: its time today, or its day. */
const since = (run: AutomationRun, now: Date) => (daysFrom(now, new Date(run.at)) === 0 ? clockOf(new Date(run.at)) : runAt(run.at, now))

export interface Standing {
  readonly tone: AutomationTone
  /** Its chip shows the pause. */
  readonly paused: boolean
  /** In a few words, at a card's right. */
  readonly words: string
  /** In a line, under its name on its page, with a dot. */
  readonly status: string
  readonly dot: 'on' | 'off' | 'yours'
}

/** Where an automation stands: proposed, paused by itself or the person, all paused, running, or when it runs next. */
export const standingOf = (one: HeardAutomationSummary, allPaused: boolean, now: Date = new Date()): Standing => {
  if (one.state === 'proposed') return { tone: 'quiet', paused: false, words: text.proposed, status: text.proposed, dot: 'off' }
  if (one.state === 'paused' && one.pausedBy === 'itself')
    return { tone: 'yours', paused: true, words: text.pausedItself, status: text.pausedItself, dot: 'yours' }
  if (one.state !== 'on') return { tone: 'paused', paused: true, words: text.paused, status: text.paused, dot: 'off' }
  if (allPaused) return { tone: 'paused', paused: true, words: text.paused, status: text.allPaused, dot: 'off' }
  const last = activeRun(one.latest)
  if (last !== undefined && live(last)) {
    if (last.task?.needsYou) return { tone: 'yours', paused: false, words: text.needsYou, status: text.needsYou, dot: 'yours' }
    const words = text.runningSince(since(last, now))
    return { tone: 'live', paused: false, words, status: words, dot: 'on' }
  }
  if (one.nextAt !== null)
    return {
      tone: 'quiet',
      paused: false,
      words: nextShort(one.nextAt, now),
      status: text.runsNext(dayAhead(new Date(one.nextAt), now), clockOf(new Date(one.nextAt))),
      dot: 'on',
    }
  if (comesIn(one.schedule)) return { tone: 'quiet', paused: false, words: text.watching, status: text.watching, dot: 'on' }
  return { tone: 'quiet', paused: false, words: text.on, status: text.on, dot: 'on' }
}

/** The one that paused itself first; the rest as the runtime lists them. */
export const inOrder = (all: ReadonlyArray<HeardAutomationSummary>): ReadonlyArray<HeardAutomationSummary> =>
  all
    .filter((one) => one.state !== 'deleted')
    .toSorted((a, b) => Number(b.pausedBy === 'itself' && b.state === 'paused') - Number(a.pausedBy === 'itself' && a.state === 'paused'))

/** Some automation paused itself, and waits on the person to say what to do. */
export const needsYou = (all: ReadonlyArray<HeardAutomationSummary>): boolean =>
  all.some((one) => (one.state === 'paused' && one.pausedBy === 'itself') || activeRun(one.latest)?.task?.needsYou === true)

/* ---- what each run does and ends in -------------------------------------------------------- */

/** What a task of its own can end in. */
const TASK_ENDS: ReadonlyArray<AutomationChoice> = [
  { value: 'none', label: text.endNone },
  { value: 'draft', label: text.endDraft },
  { value: 'ready', label: text.endReady },
]

/** A review, as the Ends in menu says it: of each new pull request at a time, of the one it happened to as something happens. */
const reviewEnd = (schedule: HeardSchedule): AutomationChoice => ({
  value: 'review',
  label: comesIn(schedule) ? text.endReviewIt : text.endReview,
})

/** What the Ends in menu offers on a schedule: a review only where a run can be one. */
export const endsFor = (schedule: HeardSchedule): ReadonlyArray<AutomationChoice> => [
  ...TASK_ENDS,
  ...(reviewsOn(schedule) ? [reviewEnd(schedule)] : []),
]

/** The Ends in menu's value for what each run does. */
export const endsValueOf = (work: AutomationWork): string => (work.kind === 'review' ? 'review' : (work.end ?? 'none'))

/** What each run does, from a choice of the menu: a review, or a task ending as chosen, its reviewer kept. */
export const workOf = (value: string, work: AutomationWork): AutomationWork =>
  value === 'review'
    ? work.kind === 'review'
      ? work
      : { kind: 'review' }
    : { kind: 'task', review: work.kind === 'task' ? work.review : null, end: value === 'draft' || value === 'ready' ? value : null }

/** What a run ends in, in words, on its schedule. */
export const endsWords = (work: AutomationWork, schedule: HeardSchedule): string =>
  work.kind === 'review' ? reviewEnd(schedule).label : (TASK_ENDS.find((end) => end.value === endsValueOf(work))?.label ?? text.endNone)

/** The same agent, model and effort. */
export const sameStep = (a: AutomationStep | null, b: AutomationStep | null): boolean =>
  a === null || b === null ? a === b : a.agentId === b.agentId && a.model === b.model && (a.effort ?? null) === (b.effort ?? null)

/* ---- its limits ------------------------------------------------------------------------- */

/** How long a run may work, as Stops after offers it, in minutes. */
export const MINUTES = [15, 30, 45, 90, 120] as const

/** Stops after's choices, with the one it is on where it is none of them. */
export const minuteChoices = (minutes: number) =>
  [...new Set([...MINUTES, minutes])].toSorted((a, b) => a - b).map((n) => ({ value: String(n), label: text.minutes(n) }))

/** If the computer is asleep's choices. */
export const LATE = [
  { value: 'once', label: text.lateOnce },
  { value: 'skip', label: text.lateSkip },
] as const

export const REVIEW_SCOPE = [
  { value: 'all', label: text.reviewEvery },
  { value: 'requested', label: text.reviewRequested },
] as const

/** A run that makes a change ends in a pull request: at most five of them open. */
export const endsInPullRequest = (work: AutomationWork) => work.kind === 'task' && work.end !== null

/** Its limits, each named, then said, as the card's "Its limits" folds them out. */
export const limitWords = (definition: HeardAutomationDefinition): ReadonlyArray<readonly [string, string]> => [
  ...(definition.work.kind === 'review' && scopedOn(definition.schedule)
    ? ([
        [text.reviewScope, REVIEW_SCOPE[definition.work.reviewRequested ? 1 : 0].label],
        [text.newPushes, definition.work.newPushes ? text.newPushesOn : text.newPushesOff],
      ] as const)
    : []),
  [text.allowEverything, definition.allowEverything ? text.allowEverythingOn : text.allowEverythingOff],
  [text.stopsAfter, text.minutes(definition.minutes)],
  // One that runs as something happens finds what happened while the computer slept once it wakes.
  ...(comesIn(definition.schedule) ? [] : [[text.asleep, definition.late === 'once' ? text.lateOnce : text.lateSkip] as const]),
  [text.places, text.placesWords],
  [text.fails, text.failsWords],
  ...(endsInPullRequest(definition.work) ? [[text.pullRequests, text.pullRequestsWords] as const] : []),
]

/* ---- to start from ------------------------------------------------------------------------ */

/** One the tab offers while there are none: a new automation, filled in, for the person to change or keep. */
export interface Starter {
  readonly id: string
  readonly name: string
  readonly prompt: string
  readonly schedule: Schedule
  readonly work: AutomationWork
}

export const STARTERS: ReadonlyArray<Starter> = [
  {
    id: 'dependencies',
    ...text.starters.dependencies,
    schedule: { every: 'week', days: EVERY_DAY, at: '02:00' },
    work: { kind: 'task', review: null, end: 'draft' },
  },
  {
    id: 'reviews',
    ...text.starters.reviews,
    schedule: { every: 'pullRequestOpened' },
    work: { kind: 'review', reviewRequested: true },
  },
  {
    id: 'checks',
    ...text.starters.checks,
    schedule: { every: 'branchChecksFailed' },
    work: { kind: 'task', review: null, end: 'draft' },
  },
  {
    id: 'bugs',
    name: text.starters.bugs.name,
    prompt: text.starters.bugs.prompt,
    schedule: labelledOf({ match: 'is', value: text.starters.bugs.label }),
    work: { kind: 'task', review: null, end: 'draft' },
  },
  {
    id: 'issues',
    ...text.starters.issues,
    schedule: { every: 'week', days: WEEKDAYS, at: '09:00' },
    work: { kind: 'task', review: null, end: null },
  },
]
