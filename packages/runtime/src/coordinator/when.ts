import { Schema } from 'effect'

/* When an automation runs, as the coordinator says it: on days of the week at a time, on a day of the month or the nth weekday of it at a time, or every hour at a minute past. */
export const DAY_NAMES = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'] as const
export const NTH_NAMES = ['first', 'second', 'third', 'fourth', 'last'] as const
export const When = Schema.Struct({
  days: Schema.optional(Schema.Array(Schema.Literals(DAY_NAMES))),
  at: Schema.optional(Schema.String),
  every_hour_at: Schema.optional(Schema.Int),
  day_of_month: Schema.optional(Schema.Int),
  nth_weekday: Schema.optional(Schema.Struct({ nth: Schema.Literals(NTH_NAMES), weekday: Schema.Literals(DAY_NAMES) })),
})

/** What the coordinator is told when what it said isn't a schedule. */
export const WHEN_REFUSED =
  'Say when as days and a time, such as days ["monday", "friday"] and at "09:00" (leave days out for every day); as every_hour_at, the minutes past the hour; or monthly, as day_of_month (1 to 31, or -1 for the last day) or nth_weekday ({ nth: "first", weekday: "monday" }, nth first to fourth or last) with at, and no days. Only one of them.'

/** What it said as a schedule, still to be decoded (null where it said more than one way, a monthly one with days of the week or two monthly ones, which is ambiguous). */
export const askedSchedule = (when: typeof When.Type): unknown => {
  const at = /^\d:/.test(when.at ?? '') ? `0${when.at ?? ''}` : (when.at ?? '')
  const kinds = [when.every_hour_at, when.day_of_month, when.nth_weekday].filter((one) => one !== undefined).length
  if (kinds > 1 || (kinds === 1 && when.days !== undefined)) return null
  if (when.every_hour_at !== undefined) return { every: 'hour', minute: when.every_hour_at }
  if (when.day_of_month !== undefined) return { every: 'month', on: { day: when.day_of_month }, at }
  if (when.nth_weekday !== undefined) {
    const { nth, weekday } = when.nth_weekday
    return { every: 'month', on: { weekday: DAY_NAMES.indexOf(weekday) + 1, nth: nth === 'last' ? -1 : NTH_NAMES.indexOf(nth) + 1 }, at }
  }
  return { every: 'week', days: (when.days ?? DAY_NAMES).map((day) => DAY_NAMES.indexOf(day) + 1), at }
}

const nthWeekday = { nth: { type: 'string', enum: [...NTH_NAMES] }, weekday: { type: 'string', enum: [...DAY_NAMES] } } as const

/** The tool input for a new automation's when, with what each part says. */
export const WHEN_INPUT = {
  type: 'object',
  description:
    "Days and a time; or monthly, a day of the month or the nth weekday of it, and a time; or every hour at a minute past. One kind only. A day a month doesn't have, the 31st in April, runs on its last day.",
  properties: {
    days: {
      type: 'array',
      items: { type: 'string', enum: [...DAY_NAMES] },
      description: 'The days it runs; every day when left out.',
    },
    at: { type: 'string', description: 'The time it runs on those days, on a 24-hour clock: "09:00".' },
    every_hour_at: {
      type: 'integer',
      minimum: 0,
      maximum: 59,
      description: 'Instead of days and a time: every hour, at these minutes past.',
    },
    day_of_month: {
      type: 'integer',
      minimum: -1,
      maximum: 31,
      description: 'Monthly, on this day of the month, at the time in at: 1 to 31, or -1 for the last day of the month. No days.',
    },
    nth_weekday: {
      type: 'object',
      description:
        'Monthly, on the first, second, third, fourth or last weekday of the month, at the time in at: "the second Tuesday". No days.',
      properties: nthWeekday,
      required: ['nth', 'weekday'],
    },
  },
} as const

/** The same for a change to an automation's when. */
export const WHEN_CHANGE_INPUT = {
  type: 'object',
  properties: {
    days: { type: 'array', items: { type: 'string', enum: [...DAY_NAMES] } },
    at: { type: 'string' },
    every_hour_at: { type: 'integer', minimum: 0, maximum: 59 },
    day_of_month: { type: 'integer', minimum: -1, maximum: 31 },
    nth_weekday: { type: 'object', properties: nthWeekday, required: ['nth', 'weekday'] },
  },
} as const
