import type { TimedSchedule, Weekday } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { DateTime, Option } from 'effect'

import { localTimeWords } from '../../../src/kit/time/localTime'
import {
  instantOf,
  lastCome,
  localOf,
  nextToCome,
  type Slot,
  slotAfter,
  slotAtOrBefore,
  staggerOf,
  windowOf,
} from '../../../src/kit/time/slots'

/*
 * An automation's slots as the TypeScript works them out, kept for the kit's Rust to work out the same
 * (apps/runtime/crates/kit/tests/slots.rs; docs/plans/native/runtime.md, 4c and 6, task 4: "vectors from kit/time/slots.ts
 * (daylight saving) pass in Rust"). Around every change of offset from 2025 to 2027 in zones that move forward and back,
 * in either hemisphere, by an hour or by half of one, the local times before, in and after the gap or the overlap, and
 * the instants about it, each with a weekly or an hourly schedule: every function of slots.ts, with a stagger and
 * without. Then zones that don't change (one at +05:45, one that gave daylight saving up), UTC, names the TypeScript
 * reads as an offset or can't make a zone of, a spread of times from 2024 to 2028, and the stagger of a spread of ids.
 * The cases come from a seeded generator, so the file is the same every run.
 */

const kept = vectors(new URL('../../../../../apps/runtime/crates/kit/tests/vectors/slots.json', import.meta.url))

/** A small seeded generator (mulberry32): the same cases every run. */
const seeded = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
}
const random = seeded(20_261_220)
const below = (n: number) => Math.floor(random() * n)
const pick = <T>(list: ReadonlyArray<T>): T => list[below(list.length)]!

const MINUTE = 60_000
const HOUR = 60 * MINUTE
const pad = (n: number) => String(n).padStart(2, '0')

/** A slot moved by minutes on the calendar alone. */
const plus = (slot: Slot, minutes: number): Slot => {
  const [date = '', time = ''] = slot.split('T')
  const [year = 0, month = 1, day = 1] = date.split('-').map(Number)
  const [hour = 0, minute = 0] = time.split(':').map(Number)
  const at = new Date(Date.UTC(year, month - 1, day, hour, minute + minutes))
  return `${at.getUTCFullYear()}-${pad(at.getUTCMonth() + 1)}-${pad(at.getUTCDate())}T${pad(at.getUTCHours())}:${pad(at.getUTCMinutes())}`
}

/** A zone's offset at an instant, in minutes; none for a zone the TypeScript can't make. */
const offsetAt = (zone: string, at: number): number | undefined => {
  const zoned = DateTime.makeZoned(at, { timeZone: zone })
  return Option.isSome(zoned) ? DateTime.zonedOffset(zoned.value) / MINUTE : undefined
}

/** Each instant from 2025 to 2027 at which a zone's offset changes, to the minute. */
const transitions = (zone: string): ReadonlyArray<number> => {
  const found: Array<number> = []
  const end = Date.UTC(2028, 0, 1)
  for (let at = Date.UTC(2025, 0, 1); at < end; at += HOUR) {
    if (offsetAt(zone, at) === offsetAt(zone, at + HOUR)) continue
    let [low, high] = [at, at + HOUR]
    while (high - low > MINUTE) {
      const middle = low + Math.floor((high - low) / 2 / MINUTE) * MINUTE
      if (offsetAt(zone, middle) === offsetAt(zone, at)) low = middle
      else high = middle
    }
    found.push(high)
  }
  return found
}

const time = (slot: Slot) => slot.slice(11)
const DAY_SETS: ReadonlyArray<ReadonlyArray<Weekday>> = [[1, 2, 3, 4, 5], [1, 2, 3, 4, 5, 6, 7], [7], [6, 7], [1], [3, 5], [2, 4, 6]]
const TIMES = ['01:30', '02:30', '00:00', '23:59', '01:00', '02:00', '03:00', '09:00', '12:00', '00:30']
const MINUTES = [0, 15, 30, 59, 45]

const weekly = (at: string): TimedSchedule => ({ every: 'week', days: pick(DAY_SETS), at })
const hourly = (): TimedSchedule => ({ every: 'hour', minute: pick(MINUTES) })

/** A stagger: none, the most, or an automation's. */
const stagger = () => pick([0, 4 * MINUTE, staggerOf(`auto_${below(1e9)}`), staggerOf(`auto_${below(1e9)}`)])

/** Every function of slots.ts, for one schedule, local time, instant and stagger in a zone. */
const answers = (zone: string, schedule: TimedSchedule, local: Slot, now: number, late: number) => ({
  instantOf: instantOf(local, zone),
  localOf: localOf(now, zone),
  slotAfter: slotAfter(schedule, local),
  slotAtOrBefore: slotAtOrBefore(schedule, local),
  lastCome: lastCome(schedule, now, zone),
  nextToCome: nextToCome(schedule, now, zone),
  lastComeStaggered: lastCome(schedule, now, zone, late),
  nextToComeStaggered: nextToCome(schedule, now, zone, late),
  windowOf: windowOf(schedule, slotAtOrBefore(schedule, local), zone),
})

const keep = (name: string, zone: string, schedule: TimedSchedule, local: Slot, now: number) => {
  const late = stagger()
  kept.vector(name, { zone, schedule, local, now, stagger: late }, answers(zone, schedule, local, now, late))
}

const CHANGING = ['Europe/London', 'America/New_York', 'Australia/Sydney', 'Australia/Lord_Howe']
const STEADY = ['Asia/Kathmandu', 'America/Sao_Paulo', 'UTC']
/**
 * Names the TypeScript reads otherwise than as a zone of the database: offsets, ones it can't make (as UTC), a link
 * (EST5EDT, New York's since 2024b), files of the zoneinfo that aren't zones. Not the backward-compatible names, as
 * US/Eastern or Asia/Calcutta: Debian and Ubuntu ship those apart (tzdata-legacy), so the Rust, which reads the system's
 * database on Linux, knows them only where that is installed, while Node's ICU always does. The runtime never keeps a
 * zone's name: it reads the computer's each time, which the system's database names.
 */
const ODD = [
  'Not/AZone',
  '',
  '+05:30',
  '-0330',
  'GMT-03:00',
  'GMT+5',
  'europe/london',
  'Etc/GMT-14',
  'EST5EDT',
  'EST',
  'GMT',
  'Z',
  'Factory',
  'posixrules',
  'localtime',
]

/** An instant from 2024 to 2028, with seconds and milliseconds. */
const anyInstant = () => Date.UTC(2024, 0, 1) + below(5 * 365 * 24 * 60) * MINUTE + below(60_000)

describe('slots as vectors', () => {
  it('keeps what slots.ts answers around each daylight-saving change, and elsewhere', () => {
    for (const zone of CHANGING) {
      const changes = transitions(zone)
      assert.isAtLeast(changes.length, 6, `${zone} changes twice a year`)
      for (const change of changes) {
        const label = `${zone}/${new Date(change).toISOString().slice(0, 16)}Z`
        // The wall clock's last minute before the change, and the minutes about it: before, in the gap or the overlap, after.
        const edge = plus(localOf(change - MINUTE, zone), 1)
        const locals = [-120, -61, -60, -59, -31, -30, -29, -1, 0, 1, 29, 30, 31, 59, 60, 61, 89, 90, 91, 120, 180].map((minutes) =>
          plus(edge, minutes),
        )
        const instants = [-121, -61, -60, -59, -31, -30, -1, 0, 1, 30, 59, 60, 61, 90, 121].map((minutes) => change + minutes * MINUTE)
        // Times of day about the change, and the usual ones.
        const near = [-60, -30, -1, 0, 1, 30, 59, 60].map((minutes) => time(plus(edge, minutes)))
        locals.forEach((local, at) => {
          const now = instants[at % instants.length]! + (at % 3 === 0 ? below(60_000) : 0)
          keep(`${label}/${at}/near`, zone, weekly(pick(near)), local, now)
          keep(`${label}/${at}/usual`, zone, weekly(pick(TIMES)), local, now)
          keep(`${label}/${at}/hourly`, zone, hourly(), local, now)
        })
      }
    }
    for (const zone of [...STEADY, ...ODD, ...CHANGING])
      for (let at = 0; at < (ODD.includes(zone) ? 20 : 60); at++) {
        const now = anyInstant()
        const local = localOf(anyInstant(), 'UTC')
        const schedule = at % 3 === 2 ? hourly() : weekly(at % 3 === 0 ? pick(TIMES) : `${pad(below(24))}:${pad(below(60))}`)
        keep(`${zone === '' ? '(empty)' : zone}/any/${at}`, zone, schedule, local, now)
      }

    // The stagger of a spread of ids: automations', and text whose UTF-16 code units aren't its characters.
    const ids = [
      '',
      'a',
      'auto_0192f0a0000070008000000000000001',
      'é',
      '😀',
      'automation with spaces',
      'x'.repeat(1000),
      ...Array.from({ length: 60 }, () => `auto_${Array.from({ length: 32 }, () => below(16).toString(16)).join('')}`),
    ]
    ids.forEach((id, at) => kept.vector(`stagger/${at}`, id, staggerOf(id)))

    // The local time in words, as a session is told it.
    for (const zone of new Set([
      'Europe/Budapest',
      'Pacific/Kiritimati',
      'America/Los_Angeles',
      ...CHANGING,
      ...STEADY,
      'Not/AZone',
      '+05:30',
    ]))
      for (let at = 0; at < 8; at++) {
        const instant = anyInstant()
        kept.vector(`words/${zone}/${at}`, { at: instant, zone }, localTimeWords(instant, zone))
      }

    kept.kept()
  })
})
