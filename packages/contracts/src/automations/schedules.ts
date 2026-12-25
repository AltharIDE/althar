import { words } from '@althar/words'
import { Schema, SchemaGetter } from 'effect'

import { OpenUnion } from '../versions/open'
import { EventFilter, type FilterField, FILTERS_MOST, LABEL_MATCHES, patternOf } from './filters'

/*
 * When an automation runs (docs/plans/automations.md, "Schedules" and
 * "Events"): on some days of the week at a time, on a day of the month or the
 * nth weekday of it at a time, or every hour at a minute, never more often
 * than once an hour; or not at a time, as something happens
 * on the project's code host or tracker: a pull request opens, its checks
 * fail, the default branch moves, an issue is assigned. The runtime works out
 * a time's slots in the computer's zone of the moment, and looks for what
 * happened every few minutes; the window says it in words. Both read the same
 * shape, so the card, the page and the coordinator say it the same way. A
 * workspace sends and takes only the kinds it knows; a client reads one a
 * newer workspace has as `unknown` (`HeardSchedule`), so a kind can be added:
 * each event is a kind of its own for that. An event can be narrowed by filters
 * on what it happened to (filters.ts), said with it as one schedule.
 */

/** A day of the week, as ISO numbers it: 1 is Monday, 7 is Sunday. */
export const Weekday = Schema.Literals([1, 2, 3, 4, 5, 6, 7])
export type Weekday = typeof Weekday.Type

/** A time of day on a 24-hour clock: 09:00, 22:30. */
export const TimeOfDay = Schema.String.check(Schema.isPattern(/^([01]\d|2[0-3]):[0-5]\d$/))

/** Which of the month's weekdays: the first to the fourth, or the last (-1). */
export const Nth = Schema.Literals([1, 2, 3, 4, -1])
export type Nth = typeof Nth.Type

/**
 * The day a monthly schedule falls on: a day of the month (1 to 31, or -1 for
 * the last), or the nth weekday of it. A day the month doesn't have, the 31st
 * in April, is its last day.
 */
export const MonthDay = Schema.Union([
  Schema.Struct({ day: Schema.Int.check(Schema.makeFilter((day: number) => day === -1 || (day >= 1 && day <= 31))) }),
  Schema.Struct({ weekday: Weekday, nth: Nth }),
])
export type MonthDay = typeof MonthDay.Type

/** What happens to a pull request, the default branch or an issue that an automation can run on, each a kind of its own. */
export const PULL_REQUEST_EVENTS = [
  /** One opens, ready for review, by anyone but the person. */
  'pullRequestOpened',
  /** One comes to ask for the person's review. */
  'reviewRequested',
  /** One gets new commits: its head moves. */
  'pullRequestPushed',
  /** One's checks fail, at its head. */
  'checksFailed',
  /** One comes to conflict with its target branch. */
  'pullRequestConflicted',
  /** One's reviews come to approve it. */
  'pullRequestApproved',
  /** One's reviews come to ask for changes. */
  'changesRequested',
  /** Someone but the person comments on one. */
  'pullRequestCommented',
  /** Someone mentions the person in a comment on one. */
  'mentioned',
  /** One merges. */
  'pullRequestMerged',
  /** One closes without merging. */
  'pullRequestClosed',
] as const

export const BRANCH_EVENTS = [
  /** The default branch gets new commits. */
  'branchPushed',
  /** The default branch's checks fail, at its head. */
  'branchChecksFailed',
] as const

export const ISSUE_EVENTS = [
  /** An issue opens on the project's tracker. */
  'issueOpened',
  /** An issue comes to be assigned to the person. */
  'issueAssigned',
  /** An issue comes to have a label, named with it. */
  'issueLabeled',
] as const

/** Something an automation can run on. */
export type AutomationEvent = (typeof PULL_REQUEST_EVENTS)[number] | (typeof BRANCH_EVENTS)[number] | (typeof ISSUE_EVENTS)[number]

/** What an event happens to: a pull request, the default branch, or an issue. */
export type EventSubject = 'pullRequest' | 'branch' | 'issue'

/** A label as an issue's tracker names it: Bug, needs triage. */
const Label = Schema.String.check(Schema.isPattern(/\S/), Schema.isMaxLength(100))

/** What each event can be narrowed by: what a look knows of each thing it is so of. A branch's new commits, by nothing. */
export const EVENT_FIELDS = {
  pullRequestOpened: ['title', 'author', 'source', 'target'],
  reviewRequested: ['title', 'author', 'source', 'target'],
  pullRequestPushed: ['title', 'author', 'source', 'target'],
  checksFailed: ['title', 'author', 'source', 'target', 'check'],
  pullRequestConflicted: ['title', 'author', 'source', 'target'],
  pullRequestApproved: ['title', 'author', 'source', 'target'],
  changesRequested: ['title', 'author', 'source', 'target'],
  pullRequestCommented: ['comment', 'commenter', 'title', 'author', 'source', 'target'],
  mentioned: ['comment', 'commenter', 'title', 'author', 'source', 'target'],
  pullRequestMerged: ['title', 'author', 'source', 'target'],
  pullRequestClosed: ['title', 'author', 'source', 'target'],
  branchPushed: [],
  branchChecksFailed: ['check'],
  issueOpened: ['title', 'label'],
  issueAssigned: ['title', 'label'],
  issueLabeled: ['title'],
} as const satisfies Record<AutomationEvent, ReadonlyArray<FilterField>>

/** The fields an event can be narrowed by. */
export const fieldsOf = (event: AutomationEvent): ReadonlyArray<FilterField> => EVENT_FIELDS[event]

/** Only what holds of every filter runs it: left out, each thing the event is so of. */
const onlyOn = (event: AutomationEvent) =>
  Schema.optional(
    Schema.Array(EventFilter).check(
      Schema.isMaxLength(FILTERS_MOST),
      Schema.makeFilter<ReadonlyArray<EventFilter>>((only) => only.every(({ field }) => fieldsOf(event).includes(field)), {
        expected: `filters on what ${event} can be narrowed by`,
      }),
    ),
  )

/** An event with nothing more to say than what it is, and what narrows it. */
const on = <const E extends Exclude<AutomationEvent, 'issueLabeled'>>(every: E) =>
  Schema.Struct({ every: Schema.Literal(every), only: onlyOn(every) })

export const Schedule = Schema.Union([
  /** On the days named, at the time, where the computer is. */
  Schema.Struct({ every: Schema.Literal('week'), days: Schema.Array(Weekday).check(Schema.isMinLength(1)), at: TimeOfDay }),
  /** On a day of every month, or its nth weekday, at the time. */
  Schema.Struct({ every: Schema.Literal('month'), on: MonthDay, at: TimeOfDay }),
  /** Every hour, at the minute past. */
  Schema.Struct({ every: Schema.Literal('hour'), minute: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 59 })) }),
  /*
   * As something happens after the automation was turned on, found within a few minutes while Althar runs: a run for
   * each time it happens, to each pull request or issue it happens to. What was so already when it was turned on doesn't
   * run it.
   */
  on('pullRequestOpened'),
  on('reviewRequested'),
  on('pullRequestPushed'),
  on('checksFailed'),
  on('pullRequestConflicted'),
  on('pullRequestApproved'),
  on('changesRequested'),
  on('pullRequestCommented'),
  on('mentioned'),
  on('pullRequestMerged'),
  on('pullRequestClosed'),
  on('branchPushed'),
  on('branchChecksFailed'),
  on('issueOpened'),
  on('issueAssigned'),
  /** Its label compared as `match` says: left out, it is the one named. */
  Schema.Struct({
    every: Schema.Literal('issueLabeled'),
    label: Label,
    match: Schema.optional(Schema.Literals(LABEL_MATCHES)),
    only: onlyOn('issueLabeled'),
  }).check(
    Schema.makeFilter<{ readonly label: string; readonly match?: string | undefined }>(
      ({ label, match }) => match !== 'matches' || patternOf(label) !== null,
      { expected: 'a regular expression' },
    ),
  ),
])
export type Schedule = typeof Schedule.Type

/** A schedule at a time: its days and a time, a day of the month and a time, or every hour. */
export type TimedSchedule = Extract<Schedule, { readonly every: 'week' | 'month' | 'hour' }>

/** A schedule on an event. */
export type EventSchedule = Exclude<Schedule, TimedSchedule>

/** Whether a schedule runs at a time, rather than as something comes in. */
export const isTimed = (schedule: Schedule): schedule is TimedSchedule =>
  schedule.every === 'week' || schedule.every === 'month' || schedule.every === 'hour'

/** What an event happens to. */
export const subjectOf = (event: AutomationEvent): EventSubject =>
  (PULL_REQUEST_EVENTS as ReadonlyArray<string>).includes(event)
    ? 'pullRequest'
    : (BRANCH_EVENTS as ReadonlyArray<string>).includes(event)
      ? 'branch'
      : 'issue'

/** What narrows a schedule: nothing, for one at a time, or on every thing its event is so of. */
export const filtersOf = (schedule: HeardSchedule): ReadonlyArray<EventFilter> => ('only' in schedule ? (schedule.only ?? []) : [])

/** An event narrowed by those of the filters it can be narrowed by, in place of its own; any other schedule as it is. */
export const narrowed = (schedule: Schedule, filters: ReadonlyArray<EventFilter>): Schedule => {
  if (isTimed(schedule)) return schedule
  const { only: _, ...event } = schedule
  const only = filters.filter(({ field }) => fieldsOf(schedule.every).includes(field))
  return only.length === 0 ? event : { ...event, only }
}

const NARROWED = {
  match: Schema.optional(Schema.String),
  only: Schema.optional(Schema.Array(Schema.Struct({ field: Schema.String, match: Schema.String }))),
}

const asUnknown = <S extends Schema.Codec<{ readonly match?: string | undefined; readonly only?: ReadonlyArray<unknown> | undefined }>>(
  narrowedBy: S,
) =>
  narrowedBy
    .check(Schema.makeFilter<S['Type']>(({ match, only }) => match !== undefined || only !== undefined, { expected: 'a filter' }))
    .pipe(
      Schema.decodeTo(Schema.Struct({ every: Schema.Literal('unknown') }), {
        decode: SchemaGetter.succeed({ every: 'unknown' as const }),
        encode: SchemaGetter.forbidden(() => '"unknown" is what a client makes of a filter it doesn\'t know, and is never sent'),
      }),
    )

/**
 * An event this client knows, narrowed in a way it doesn't: by a field or a match a newer workspace has. Read as a
 * schedule it doesn't know, since said without its filter it would seem to run on more than it does. A labelled one
 * still says its label, which a client that knows the event reads.
 */
const NewlyNarrowed = Schema.Union([
  asUnknown(
    Schema.Struct({
      every: Schema.Literals([...PULL_REQUEST_EVENTS, ...BRANCH_EVENTS, ...ISSUE_EVENTS].filter((event) => event !== 'issueLabeled')),
      ...NARROWED,
    }),
  ),
  asUnknown(Schema.Struct({ every: Schema.Literal('issueLabeled'), label: Label, ...NARROWED })),
])

/**
 * A schedule as a client reads it from its home: one of a kind a newer workspace
 * has and this client doesn't know, or narrowed in a way it doesn't, is `unknown`,
 * which it says in words of its own and never sends back. A workspace sends a
 * `Schedule`, never `unknown`.
 */
export const HeardSchedule = Schema.Union([OpenUnion('every', Schedule.members, 'unknown'), NewlyNarrowed])
export type HeardSchedule = typeof HeardSchedule.Type

/** Whether a client knows the schedule it read. */
export const isKnownSchedule = (schedule: HeardSchedule): schedule is Schedule => schedule.every !== 'unknown'

/** Its days in order, each once. */
export const daysOf = (days: ReadonlyArray<Weekday>): ReadonlyArray<Weekday> => [...new Set(days)].toSorted((a, b) => a - b)

const same = (a: ReadonlyArray<Weekday>, b: ReadonlyArray<Weekday>) => a.length === b.length && a.every((day, i) => day === b[i])

/** A time as people say it: 9:00, 22:30. */
export const timeWords = (at: string) => at.replace(/^0(\d)/, '$1')

/** Its days in a few words: every day, every weekday, every Friday, Monday and Thursday. */
export const daysWords = (days: ReadonlyArray<Weekday>) => {
  const said = words.errors.work.schedule
  const sorted = daysOf(days)
  if (sorted.length === 7) return said.everyDay
  if (same(sorted, [1, 2, 3, 4, 5])) return said.everyWeekday
  if (same(sorted, [6, 7])) return said.everyWeekend
  return said.every(sorted.map((day) => said.days[day]))
}

/** A number as a day of the month says it: 1st, 2nd, 3rd, 11th, 22nd. */
export const ordinal = (n: number) => words.errors.work.schedule.ordinal(n)

/** Which day of the month, in words: "the 1st", "the last day", "the first Monday". */
export const monthDayWords = (on: MonthDay) => {
  const said = words.errors.work.schedule
  return 'weekday' in on
    ? said.theNth(said.nths[on.nth], said.days[on.weekday])
    : on.day === -1
      ? said.theLastDay
      : said.theDay(ordinal(on.day))
}

/** A monthly day the month may not have: the 29th to the 31st, which a shorter month runs on its last day. */
export const shortMonthsApply = (schedule: Schedule) => schedule.every === 'month' && 'day' in schedule.on && schedule.on.day >= 29

/** The schedule in words, inside a sentence: "runs every weekday at 9:00", its days' names as they are. */
export const scheduleInLine = (schedule: Schedule) => words.errors.work.schedule.inLine(scheduleWords(schedule))

/** A filter in words, inside a sentence: its title contains “fix”. */
const filterWords = ({ field, match, value }: EventFilter) => {
  const said = words.errors.work.schedule
  return said.filter(said.fields[field], said.matches[match](value.trim()))
}

/** An event in words: "When a pull request opens, if its title contains “fix”". */
const eventWords = (schedule: EventSchedule) => {
  const said = words.errors.work.schedule
  const event =
    schedule.every === 'issueLabeled' ? said.issueLabeled(schedule.label.trim(), schedule.match ?? 'is') : said.on[schedule.every]
  const only = filtersOf(schedule)
  return only.length === 0 ? event : said.only(event, only.map(filterWords))
}

/** The schedule in words, as the card and the page say it: "Every weekday at 9:00", "Every night at 2:00", "Every hour at :15", "When a pull request opens". */
export const scheduleWords = (schedule: Schedule) => {
  const said = words.errors.work.schedule
  if (!isTimed(schedule)) return eventWords(schedule)
  if (schedule.every === 'month') return said.monthly(monthDayWords(schedule.on), timeWords(schedule.at))
  if (schedule.every === 'hour') return schedule.minute === 0 ? said.everyHour : said.everyHourAt(String(schedule.minute).padStart(2, '0'))
  // Every day in the small hours is every night.
  const night = daysOf(schedule.days).length === 7 && schedule.at < '06:00'
  return said.at(night ? said.everyNight : daysWords(schedule.days), timeWords(schedule.at))
}
