import { Schema } from 'effect'

import { OpenUnion } from '../versions/open'

/*
 * When an automation runs (docs/plans/automations.md, "Schedules"): on some
 * days of the week at a time, or every hour at a minute. Never more often
 * than once an hour. The runtime works out its slots in the computer's zone of the
 * moment; the window says it in words. Both read the same shape, so the card,
 * the page and the coordinator say it the same way. A home sends and takes
 * only the kinds it knows; a client reads one a newer home has as `unknown`
 * (`HeardSchedule`), so a kind can be added.
 *
 * One kind doesn't repeat: once, on a date at a time (docs/decisions/scheduling.md,
 * "Automations").
 */

/** A day the calendar has: not 30 February. */
const isDate = (at: string) => {
  const day = at.slice(0, 10)
  const read = new Date(`${day}T00:00:00Z`)
  return !Number.isNaN(read.getTime()) && read.toISOString().startsWith(day)
}

/** A local date and time to the minute, on a 24-hour clock: 2026-12-04T09:00. */
export const LocalDateTime = Schema.String.check(
  Schema.isPattern(/^2\d{3}-\d{2}-\d{2}T([01]\d|2[0-3]):[0-5]\d$/),
  Schema.makeFilter(isDate, { expected: 'a day the calendar has' }),
)

/** A day of the week, as ISO numbers it: 1 is Monday, 7 is Sunday. */
export const Weekday = Schema.Literals([1, 2, 3, 4, 5, 6, 7])
export type Weekday = typeof Weekday.Type

/** A time of day on a 24-hour clock: 09:00, 22:30. */
export const TimeOfDay = Schema.String.check(Schema.isPattern(/^([01]\d|2[0-3]):[0-5]\d$/))

export const Schedule = Schema.Union([
  /** On the days named, at the time, where the computer is. */
  Schema.Struct({ every: Schema.Literal('week'), days: Schema.Array(Weekday).check(Schema.isMinLength(1)), at: TimeOfDay }),
  /** Every hour, at the minute past. */
  Schema.Struct({ every: Schema.Literal('hour'), minute: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 59 })) }),
  /** One time only, on the date at the time, where the computer is: it never repeats. */
  Schema.Struct({ every: Schema.Literal('once'), at: LocalDateTime }),
])
export type Schedule = typeof Schedule.Type

/**
 * A schedule as a client reads it from its home: one of a kind a newer home
 * has and this client doesn't know is `unknown`, which it says in words of its
 * own and never sends back. A home sends a `Schedule`, never `unknown`.
 */
export const HeardSchedule = OpenUnion('every', Schedule.members, 'unknown')
export type HeardSchedule = typeof HeardSchedule.Type

/** Whether a client knows the schedule it read. */
export const isKnownSchedule = (schedule: HeardSchedule): schedule is Schedule => schedule.every !== 'unknown'

const DAYS: Readonly<Record<Weekday, string>> = {
  1: 'Monday',
  2: 'Tuesday',
  3: 'Wednesday',
  4: 'Thursday',
  5: 'Friday',
  6: 'Saturday',
  7: 'Sunday',
}

const MONTHS = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
] as const

/**
 * A one-time schedule in words: "Once, on Friday 4 December at 9:00", with the year where it isn't `thisYear`; `short`
 * where a line has little room: "Once, on Fri 4 Dec at 9:00".
 */
export const onceWords = (at: string, thisYear?: number, short = false) => {
  const date = new Date(`${at.slice(0, 10)}T00:00:00Z`)
  const weekday = DAYS[(((date.getUTCDay() + 6) % 7) + 1) as Weekday]
  const year = thisYear === undefined || thisYear === date.getUTCFullYear() ? '' : ` ${date.getUTCFullYear()}`
  const cut = (name: string) => (short ? name.slice(0, 3) : name)
  return `Once, on ${cut(weekday)} ${date.getUTCDate()} ${cut(MONTHS[date.getUTCMonth()] ?? '')}${year} at ${timeWords(at.slice(11))}`
}

/** Its days in order, each once. */
export const daysOf = (days: ReadonlyArray<Weekday>): ReadonlyArray<Weekday> => [...new Set(days)].toSorted((a, b) => a - b)

const same = (a: ReadonlyArray<Weekday>, b: ReadonlyArray<Weekday>) => a.length === b.length && a.every((day, i) => day === b[i])

/** A time as people say it: 9:00, 22:30. */
export const timeWords = (at: string) => at.replace(/^0(\d)/, '$1')

/** Its days in a few words: every day, every weekday, every Friday, Monday and Thursday. */
export const daysWords = (days: ReadonlyArray<Weekday>) => {
  const sorted = daysOf(days)
  if (sorted.length === 7) return 'Every day'
  if (same(sorted, [1, 2, 3, 4, 5])) return 'Every weekday'
  if (same(sorted, [6, 7])) return 'Every weekend'
  const names = sorted.map((day) => DAYS[day])
  if (names.length === 1) return `Every ${names[0] ?? ''}`
  return `Every ${names.slice(0, -1).join(', ')} and ${names.at(-1) ?? ''}`
}

/** The schedule in words, inside a sentence: "runs every weekday at 9:00", its days' names as they are. */
export const scheduleInLine = (schedule: Schedule) => {
  const words = scheduleWords(schedule)
  return `${words.charAt(0).toLowerCase()}${words.slice(1)}`
}

/** The schedule in words, as the card and the page say it: "Every weekday at 9:00", "Every night at 2:00", "Every hour at :15". */
export const scheduleWords = (schedule: Schedule) => {
  if (schedule.every === 'once') return onceWords(schedule.at)
  if (schedule.every === 'hour') return schedule.minute === 0 ? 'Every hour' : `Every hour at :${String(schedule.minute).padStart(2, '0')}`
  // Every day in the small hours is every night.
  const night = daysOf(schedule.days).length === 7 && schedule.at < '06:00'
  return `${night ? 'Every night' : daysWords(schedule.days)} at ${timeWords(schedule.at)}`
}
