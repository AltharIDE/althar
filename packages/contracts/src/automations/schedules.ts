import { words } from '@althar/words'
import { Schema } from 'effect'

import { OpenUnion } from '../versions/open'

/*
 * When an automation runs (docs/plans/automations.md, "Schedules" and
 * "Events"): on some days of the week at a time, or every hour at a minute,
 * never more often than once an hour; or not at a time, as pull requests come
 * in. The runtime works out a time's slots in the computer's zone of the
 * moment, and looks for new pull requests every few minutes; the window says
 * it in words. Both read the same shape, so the card,
 * the page and the coordinator say it the same way. A workspace sends and takes
 * only the kinds it knows; a client reads one a newer workspace has as `unknown`
 * (`HeardSchedule`), so a kind can be added.
 */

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
  /**
   * Each pull request as it comes in: one that opens, or comes to ask for review, after the automation was turned on,
   * found within a few minutes while Althar runs. Only an automation that reviews pull requests runs so, one review each.
   */
  Schema.Struct({ every: Schema.Literal('pullRequest') }),
])
export type Schedule = typeof Schedule.Type

/** A schedule at a time: its days and a time, or every hour. */
export type TimedSchedule = Exclude<Schedule, { readonly every: 'pullRequest' }>

/** Whether a schedule runs at a time, rather than as something comes in. */
export const isTimed = (schedule: Schedule): schedule is TimedSchedule => schedule.every !== 'pullRequest'

/**
 * A schedule as a client reads it from its home: one of a kind a newer workspace
 * has and this client doesn't know is `unknown`, which it says in words of its
 * own and never sends back. A workspace sends a `Schedule`, never `unknown`.
 */
export const HeardSchedule = OpenUnion('every', Schedule.members, 'unknown')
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

/** The schedule in words, inside a sentence: "runs every weekday at 9:00", its days' names as they are. */
export const scheduleInLine = (schedule: Schedule) => words.errors.work.schedule.inLine(scheduleWords(schedule))

/** The schedule in words, as the card and the page say it: "Every weekday at 9:00", "Every night at 2:00", "Every hour at :15", "When a pull request opens". */
export const scheduleWords = (schedule: Schedule) => {
  const said = words.errors.work.schedule
  if (schedule.every === 'pullRequest') return said.whenAPullRequestOpens
  if (schedule.every === 'hour') return schedule.minute === 0 ? said.everyHour : said.everyHourAt(String(schedule.minute).padStart(2, '0'))
  // Every day in the small hours is every night.
  const night = daysOf(schedule.days).length === 7 && schedule.at < '06:00'
  return said.at(night ? said.everyNight : daysWords(schedule.days), timeWords(schedule.at))
}
