import { Schema } from 'effect'

/* When an automation runs, as the coordinator says it: on days of the week at a time, every hour at a minute past, or once on a date at a time. */
export const DAY_NAMES = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'] as const
export const When = Schema.Struct({
  days: Schema.optional(Schema.Array(Schema.Literals(DAY_NAMES))),
  at: Schema.optional(Schema.String),
  every_hour_at: Schema.optional(Schema.Int),
  once_on: Schema.optional(Schema.String),
})

/** What the coordinator is told when what it said isn't a schedule. */
export const WHEN_REFUSED =
  'Say when as days and a time, such as days ["monday", "friday"] and at "09:00" (leave days out for every day); as every_hour_at, the minutes past the hour; or, once only, as once_on, a date such as "2026-12-04", with at and nothing else.'

/** What it said as a schedule, still to be decoded. Once is a date and a time alone: with days or an hour beside it, it says nothing. */
export const askedSchedule = (when: typeof When.Type): unknown => {
  const at = /^\d:/.test(when.at ?? '') ? `0${when.at ?? ''}` : (when.at ?? '')
  if (when.once_on !== undefined)
    return when.days === undefined && when.every_hour_at === undefined ? { every: 'once', at: `${when.once_on}T${at}` } : null
  if (when.every_hour_at !== undefined) return { every: 'hour', minute: when.every_hour_at }
  return { every: 'week', days: (when.days ?? DAY_NAMES).map((day) => DAY_NAMES.indexOf(day) + 1), at }
}

/** The tool input for a new automation's when, with what each part says. */
export const WHEN_INPUT = {
  type: 'object',
  description: 'Days and a time; every hour at a minute past; or once, a date and a time. One kind only.',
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
    once_on: {
      type: 'string',
      description:
        'Instead of days: once only, on this date where the computer is, such as "2026-12-04", at the time in at. A time still to come.',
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
    once_on: { type: 'string', description: 'Once only, on this date, such as "2026-12-04", with at.' },
  },
} as const
